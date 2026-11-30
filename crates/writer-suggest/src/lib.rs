//! Suggestion layer of the core (`docs/konzept.md`, section
//! Vorschlagsschicht).
//!
//! Every change the AI proposes (prompt line ⌘K, actions, agents) lands here
//! as a suggestion over the text instead of in the text. A suggestion knows
//! its [`Origin`] and is split into blocks, one per run of changed lines.
//! Blocks are accepted or rejected one by one, per suggestion or all at
//! once. The Markdown file is never touched: suggestions are kept in a file
//! of their own ([`Suggestions::save`], [`Suggestions::load`]) at a place the
//! caller chooses.
//!
//! Positions are UTF-16 code units in the text with `\n` as line end, as the
//! editor counts them.
//!
//! # Flow for the shell
//!
//! 1. Keep one [`Suggestions`] per open document, created with its text or
//!    loaded with [`Suggestions::load`].
//! 2. Hand every new text of the editor to [`Suggestions::update_text`]:
//!    blocks behind an edit move along, blocks in front of it stay, blocks
//!    the human typed into become [`BlockState::Stale`] until their old text
//!    is back.
//! 3. A streamed answer is [`Suggestions::begin`], [`Suggestions::append`]
//!    per chunk and [`Suggestions::finish`]; a finished one is
//!    [`Suggestions::add`].
//! 4. To accept, first fetch the text of the editor (`getText`) and pass it
//!    to [`Suggestions::update_text`], then call one of the `accept_*`
//!    methods and send [`Applied::text`] to the editor as one `replace`. The
//!    undo history lives in the editor, so ⌘Z takes an accept back in one
//!    step; the suggestion does not come back with it.
//!
//! # Provenance
//!
//! Copied from Amiscara Edit
//! (<https://github.com/toolwerk/amiscara-edit>), `crates/edit-suggest`,
//! commit `e793f83921bf6d2112e4925eb064bed02e57cc7e`. References to
//! `docs/...` and to issue numbers in this crate mean that repository.

mod anchor;
mod pos;
mod store;

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use store::FORMAT;

/// Where a suggestion comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    /// The prompt line (⌘K) with the instruction the human typed.
    Prompt { instruction: String },
    /// An action, by its name.
    Action { name: String },
    /// An agent, by its name.
    Agent { name: String },
}

/// Identifies a suggestion within its [`Suggestions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SuggestionId(pub u64);

/// Identifies a block within its [`Suggestions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u64);

/// What can be done with a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockState {
    /// Can be accepted or rejected.
    Open,
    /// The text under the block changed; it can only be rejected and opens
    /// again once its old text is back.
    Stale,
    /// The answer is still coming in; it can only be rejected.
    Streaming,
}

/// A block as the shell shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockView {
    pub id: BlockId,
    pub suggestion: SuggestionId,
    pub origin: Origin,
    /// Range of the old text in the current text, in UTF-16. For a stale
    /// block the place where it was last.
    pub range: Range<usize>,
    /// Text the block replaces.
    pub old: String,
    /// Text the block puts in its place.
    pub new: String,
    pub state: BlockState,
}

/// One replacement of an accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// Range in the text before the accept, in UTF-16.
    pub range: Range<usize>,
    pub insert: String,
}

/// Result of an accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The whole new text, for the editor as one step.
    pub text: String,
    /// The replacements in ascending order, all relative to the text before.
    pub edits: Vec<Edit>,
}

/// Why an operation on the suggestions failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestError {
    /// The range lies behind the text, splits a surrogate pair or is reversed.
    InvalidRange,
    /// The range overlaps a block of another suggestion.
    Overlap,
    /// No suggestion or block with this ID.
    UnknownId,
    /// The block is stale or still streaming, or the suggestion is no longer
    /// streaming.
    NotOpen,
    /// Reading or writing the file of the suggestions failed.
    Io(String),
    /// The file of the suggestions cannot be read as such.
    Corrupt(String),
}

impl fmt::Display for SuggestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRange => f.write_str("Der Bereich liegt nicht im Text."),
            Self::Overlap => f.write_str("Der Bereich überschneidet einen anderen Vorschlag."),
            Self::UnknownId => f.write_str("Diesen Vorschlag gibt es nicht."),
            Self::NotOpen => f.write_str("Der Vorschlag ist veraltet oder noch nicht fertig."),
            Self::Io(error) => write!(f, "Die Vorschläge ließen sich nicht ablegen: {error}"),
            Self::Corrupt(error) => write!(f, "Die Datei der Vorschläge ist beschädigt: {error}"),
        }
    }
}

impl std::error::Error for SuggestError {}

/// SHA-256 of `text`, as lower case hex.
pub fn text_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub id: SuggestionId,
    pub origin: Origin,
    /// Unix seconds.
    pub created: u64,
    pub streaming: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub id: BlockId,
    pub suggestion: SuggestionId,
    /// Bytes in the current text; for a stale block where it was last.
    pub range: Range<usize>,
    pub old: String,
    pub new: String,
    pub stale: bool,
    /// Text in front of and behind the block when it was last in place.
    pub before: String,
    pub after: String,
}

/// The suggestions over one document.
#[derive(Debug, Clone)]
pub struct Suggestions {
    pub(crate) text: String,
    pub(crate) next_id: u64,
    pub(crate) entries: Vec<Entry>,
    pub(crate) blocks: Vec<Block>,
}

impl Suggestions {
    /// No suggestions over `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            next_id: 1,
            entries: Vec::new(),
            blocks: Vec::new(),
        }
    }

    /// The text the suggestions refer to.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// All blocks in the order of the text.
    pub fn blocks(&self) -> Vec<BlockView> {
        let mut blocks: Vec<&Block> = self.blocks.iter().collect();
        blocks.sort_by_key(|b| (b.range.start, b.range.end, b.id));
        blocks
            .into_iter()
            .filter_map(|b| {
                let entry = self.entry(b.suggestion)?;
                Some(BlockView {
                    id: b.id,
                    suggestion: b.suggestion,
                    origin: entry.origin.clone(),
                    range: pos::range_to_utf16(&self.text, &b.range),
                    old: b.old.clone(),
                    new: b.new.clone(),
                    state: self.state(b),
                })
            })
            .collect()
    }

    /// Starts a suggestion for `range` (UTF-16) whose new text comes in by
    /// [`Suggestions::append`]. Until [`Suggestions::finish`] it is one
    /// streaming block with empty new text.
    pub fn begin(
        &mut self,
        range: Range<usize>,
        origin: Origin,
    ) -> Result<SuggestionId, SuggestError> {
        let range = pos::range_to_bytes(&self.text, &range).ok_or(SuggestError::InvalidRange)?;
        if self.blocks.iter().any(|b| overlaps(&b.range, &range)) {
            return Err(SuggestError::Overlap);
        }
        let id = SuggestionId(self.take_id());
        let block = Block {
            id: BlockId(self.take_id()),
            suggestion: id,
            old: self.text[range.clone()].to_owned(),
            new: String::new(),
            stale: false,
            before: anchor::before(&self.text, range.start),
            after: anchor::after(&self.text, range.end),
            range,
        };
        self.entries.push(Entry {
            id,
            origin,
            created: now(),
            streaming: true,
        });
        self.blocks.push(block);
        Ok(id)
    }

    /// Adds `chunk` to the new text of a streaming suggestion.
    pub fn append(&mut self, id: SuggestionId, chunk: &str) -> Result<(), SuggestError> {
        if !self.entry(id).ok_or(SuggestError::UnknownId)?.streaming {
            return Err(SuggestError::NotOpen);
        }
        let block = self
            .blocks
            .iter_mut()
            .find(|b| b.suggestion == id)
            .ok_or(SuggestError::UnknownId)?;
        block.new.push_str(chunk);
        Ok(())
    }

    /// Replaces the new text of a streaming suggestion, e.g. by the final
    /// answer when the pieces held more than it.
    pub fn replace_streamed(&mut self, id: SuggestionId, new: &str) -> Result<(), SuggestError> {
        if !self.entry(id).ok_or(SuggestError::UnknownId)?.streaming {
            return Err(SuggestError::NotOpen);
        }
        let block = self
            .blocks
            .iter_mut()
            .find(|b| b.suggestion == id)
            .ok_or(SuggestError::UnknownId)?;
        new.clone_into(&mut block.new);
        Ok(())
    }

    /// Ends a streaming suggestion and splits it into one block per run of
    /// changed lines. A suggestion that changes nothing goes away; a stale
    /// one stays one stale block.
    pub fn finish(&mut self, id: SuggestionId) -> Result<(), SuggestError> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or(SuggestError::UnknownId)?;
        if !entry.streaming {
            return Err(SuggestError::NotOpen);
        }
        entry.streaming = false;
        let Some(at) = self.blocks.iter().position(|b| b.suggestion == id) else {
            self.drop_empty();
            return Ok(());
        };
        let block = self.blocks.remove(at);
        if block.old == block.new {
            self.drop_empty();
            return Ok(());
        }
        if block.stale {
            self.blocks.push(block);
            return Ok(());
        }
        for mut split in self.split(block) {
            // A run can end up as an insertion right where another
            // suggestion inserts; their order would be open.
            split.stale = self.blocks.iter().any(|o| overlaps(&o.range, &split.range));
            self.blocks.push(split);
        }
        self.drop_empty();
        Ok(())
    }

    /// `block` as one block per run of changed lines. A block that is one
    /// run already comes back as it is.
    pub(crate) fn split(&mut self, block: Block) -> Vec<Block> {
        let runs = line_runs(&block.old, &block.new);
        if let [(old, new)] = runs.as_slice()
            && *old == (0..block.old.len())
            && *new == (0..block.new.len())
        {
            return vec![block];
        }
        runs.into_iter()
            .map(|(old, new)| {
                let range = block.range.start + old.start..block.range.start + old.end;
                Block {
                    id: BlockId(self.take_id()),
                    suggestion: block.suggestion,
                    old: block.old[old].to_owned(),
                    new: block.new[new].to_owned(),
                    stale: false,
                    before: anchor::before(&self.text, range.start),
                    after: anchor::after(&self.text, range.end),
                    range,
                }
            })
            .collect()
    }

    /// Restores the rules after the text or the blocks changed: stale
    /// blocks whose old text is back where they were open again, blocks
    /// open again (these and `reopened`) are split into runs of changed
    /// lines, and of two open blocks at one place the later one is stale.
    pub(crate) fn settle(&mut self, mut reopened: Vec<BlockId>) {
        for i in 0..self.blocks.len() {
            let block = &self.blocks[i];
            if !block.stale {
                continue;
            }
            let fallback = anchor::Fallback::At(block.range.clone());
            let found = anchor::find(
                &self.text,
                &block.before,
                &block.old,
                &block.after,
                &fallback,
            )
            .filter(|r| {
                self.blocks
                    .iter()
                    .all(|o| o.stale || !overlaps(&o.range, r))
            });
            if let Some(range) = found {
                let block = &mut self.blocks[i];
                block.range = range;
                block.stale = false;
                reopened.push(block.id);
            }
        }
        self.split_reopened(&reopened);
        let mut open: Vec<usize> = (0..self.blocks.len())
            .filter(|&i| !self.blocks[i].stale)
            .collect();
        open.sort_by_key(|&i| (self.blocks[i].range.start, self.blocks[i].range.end));
        let mut kept: Vec<usize> = Vec::new();
        for i in open {
            if kept
                .iter()
                .any(|&j| overlaps(&self.blocks[j].range, &self.blocks[i].range))
            {
                self.blocks[i].stale = true;
            } else {
                kept.push(i);
            }
        }
    }

    /// Splits the blocks with the IDs `ids` that are open again into runs of
    /// changed lines, as [`Suggestions::finish`] would have.
    pub(crate) fn split_reopened(&mut self, ids: &[BlockId]) {
        let blocks = std::mem::take(&mut self.blocks);
        for block in blocks {
            if ids.contains(&block.id) && self.state(&block) == BlockState::Open {
                let split = self.split(block);
                self.blocks.extend(split);
            } else {
                self.blocks.push(block);
            }
        }
    }

    /// A finished suggestion: replace `range` (UTF-16) with `new`.
    pub fn add(
        &mut self,
        range: Range<usize>,
        new: &str,
        origin: Origin,
    ) -> Result<SuggestionId, SuggestError> {
        let id = self.begin(range, origin)?;
        self.append(id, new)?;
        self.finish(id)?;
        Ok(id)
    }

    /// Takes the current text of the editor. Blocks in front of the change
    /// stay, blocks behind it move along, blocks it touches are searched
    /// again and become stale if they are not found exactly once. Stale
    /// blocks open again once their old text is back.
    pub fn update_text(&mut self, new: impl Into<String>) {
        let new = new.into();
        let Some(change) = anchor::Change::between(&self.text, &new) else {
            return;
        };
        let mut placed: Vec<usize> = Vec::new();
        // Blocks to search again, and where their old text alone may do.
        let mut lost: Vec<(usize, anchor::Fallback)> = Vec::new();
        for (i, block) in self.blocks.iter_mut().enumerate() {
            let range = block.range.clone();
            if block.stale {
                // Open again only once the old text is back at its place.
                block.range = change.map_range(&range);
                lost.push((i, anchor::Fallback::At(block.range.clone())));
            } else if change.old_end <= range.start {
                let start = range.start - change.old_end + change.new_end;
                block.range = start..start + range.len();
                placed.push(i);
            } else if change.start >= range.end {
                placed.push(i);
            } else {
                // Typed into the block: it stays where it was or is stale.
                // Only a change reaching over its edges may have moved it
                // elsewhere.
                let inside = range.start <= change.start && change.old_end <= range.end;
                block.range = change.map_range(&range);
                let fallback = if inside {
                    anchor::Fallback::At(block.range.clone())
                } else {
                    anchor::Fallback::Anywhere
                };
                lost.push((i, fallback));
            }
        }
        // Deleting the text between two insertions puts them at one place.
        placed.sort_by_key(|&i| (self.blocks[i].range.start, self.blocks[i].range.end));
        let mut kept: Vec<usize> = Vec::new();
        for i in placed {
            if kept
                .iter()
                .any(|&j| overlaps(&self.blocks[j].range, &self.blocks[i].range))
            {
                let at = self.blocks[i].range.clone();
                lost.push((i, anchor::Fallback::At(at)));
            } else {
                kept.push(i);
            }
        }
        let mut reopened = Vec::new();
        for (i, fallback) in lost {
            let block = &self.blocks[i];
            let found = anchor::find(&new, &block.before, &block.old, &block.after, &fallback)
                .filter(|r| kept.iter().all(|&j| !overlaps(&self.blocks[j].range, r)));
            let block = &mut self.blocks[i];
            match found {
                Some(range) => {
                    if block.stale {
                        reopened.push(block.id);
                    }
                    block.range = range;
                    block.stale = false;
                    kept.push(i);
                }
                None => block.stale = true,
            }
        }
        self.text = new;
        self.settle(reopened);
        self.refresh_context();
    }

    /// Accepts one open block.
    pub fn accept_block(&mut self, id: BlockId) -> Result<Applied, SuggestError> {
        let block = self
            .blocks
            .iter()
            .find(|b| b.id == id)
            .ok_or(SuggestError::UnknownId)?;
        if self.state(block) != BlockState::Open {
            return Err(SuggestError::NotOpen);
        }
        Ok(self.accept(&BTreeSet::from([id])))
    }

    /// Accepts the open blocks of one suggestion.
    pub fn accept_suggestion(&mut self, id: SuggestionId) -> Result<Applied, SuggestError> {
        self.entry(id).ok_or(SuggestError::UnknownId)?;
        let ids = self
            .blocks
            .iter()
            .filter(|b| b.suggestion == id && self.state(b) == BlockState::Open)
            .map(|b| b.id)
            .collect();
        Ok(self.accept(&ids))
    }

    /// Accepts all open blocks.
    pub fn accept_all(&mut self) -> Applied {
        let ids = self
            .blocks
            .iter()
            .filter(|b| self.state(b) == BlockState::Open)
            .map(|b| b.id)
            .collect();
        self.accept(&ids)
    }

    /// Rejects one block of any state.
    pub fn reject_block(&mut self, id: BlockId) -> Result<(), SuggestError> {
        let at = self
            .blocks
            .iter()
            .position(|b| b.id == id)
            .ok_or(SuggestError::UnknownId)?;
        self.blocks.remove(at);
        self.drop_empty();
        Ok(())
    }

    /// Rejects a suggestion with all its blocks, also while it streams.
    pub fn reject_suggestion(&mut self, id: SuggestionId) -> Result<(), SuggestError> {
        self.entry(id).ok_or(SuggestError::UnknownId)?;
        self.blocks.retain(|b| b.suggestion != id);
        self.entries.retain(|e| e.id != id);
        Ok(())
    }

    /// Rejects every suggestion.
    pub fn reject_all(&mut self) {
        self.blocks.clear();
        self.entries.clear();
    }

    fn accept(&mut self, ids: &BTreeSet<BlockId>) -> Applied {
        let mut chosen: Vec<Block> = Vec::new();
        let mut rest: Vec<Block> = Vec::new();
        for block in self.blocks.drain(..) {
            if ids.contains(&block.id) {
                chosen.push(block);
            } else {
                rest.push(block);
            }
        }
        chosen.sort_by_key(|b| (b.range.start, b.range.end));

        let old_text = std::mem::take(&mut self.text);
        let mut text = String::with_capacity(old_text.len());
        let mut edits = Vec::with_capacity(chosen.len());
        let mut at = 0;
        for block in &chosen {
            text.push_str(&old_text[at..block.range.start]);
            text.push_str(&block.new);
            at = block.range.end;
            edits.push(Edit {
                range: pos::range_to_utf16(&old_text, &block.range),
                insert: block.new.clone(),
            });
        }
        text.push_str(&old_text[at..]);

        // Where a position of the old text lies in the new one. An accepted
        // block counts as in front if it ends at or before the position, so
        // an insertion right at the start of a block goes in front of it. A
        // position inside an accepted block (only stale blocks have one) goes
        // to its start, or to its end with `to_end`.
        let map = |at: usize, to_end: bool| -> usize {
            let mut shift: isize = 0;
            for c in &chosen {
                if c.range.end <= at {
                    shift += c.new.len() as isize - c.range.len() as isize;
                } else if c.range.start < at {
                    let start = c.range.start.saturating_add_signed(shift);
                    return if to_end { start + c.new.len() } else { start };
                }
            }
            at.saturating_add_signed(shift)
        };
        for block in &mut rest {
            if block.stale {
                let start = map(block.range.start, false);
                block.range = start..map(block.range.end, true).max(start);
            } else {
                let start = map(block.range.start, false);
                block.range = start..start + block.range.len();
            }
        }

        self.blocks = rest;
        self.text = text.clone();
        self.settle(Vec::new());
        self.drop_empty();
        self.refresh_context();
        Applied { text, edits }
    }

    pub(crate) fn state(&self, block: &Block) -> BlockState {
        if block.stale {
            BlockState::Stale
        } else if self.entry(block.suggestion).is_some_and(|e| e.streaming) {
            BlockState::Streaming
        } else {
            BlockState::Open
        }
    }

    fn entry(&self, id: SuggestionId) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Removes suggestions without blocks.
    pub(crate) fn drop_empty(&mut self) {
        let blocks = &self.blocks;
        self.entries
            .retain(|e| blocks.iter().any(|b| b.suggestion == e.id));
    }

    /// Takes the context of every block in place from the current text.
    pub(crate) fn refresh_context(&mut self) {
        for block in self.blocks.iter_mut().filter(|b| !b.stale) {
            block.before = anchor::before(&self.text, block.range.start);
            block.after = anchor::after(&self.text, block.range.end);
        }
    }
}

/// Whether two ranges overlap. Touching is fine, but two insertions at the
/// same place would leave their order open.
pub(crate) fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    if a.is_empty() && b.is_empty() {
        return a.start == b.start;
    }
    a.start < b.end && b.start < a.end
}

/// The runs of changed lines between `old` and `new`, as byte ranges in both.
fn line_runs(old: &str, new: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let diff = similar::TextDiff::from_lines(old, new);
    let offsets = |len: usize, slice: &dyn Fn(usize) -> usize| {
        let mut offsets = Vec::with_capacity(len + 1);
        let mut at = 0;
        offsets.push(0);
        for i in 0..len {
            at += slice(i);
            offsets.push(at);
        }
        offsets
    };
    let old_at = offsets(diff.old_len(), &|i| diff.old_slice(i).map_or(0, str::len));
    let new_at = offsets(diff.new_len(), &|i| diff.new_slice(i).map_or(0, str::len));

    let mut runs = Vec::new();
    let mut run: Option<(Range<usize>, Range<usize>)> = None;
    for op in diff.ops() {
        if op.tag() == similar::DiffTag::Equal {
            runs.extend(run.take());
            continue;
        }
        let (o, n) = (op.old_range(), op.new_range());
        run = Some(match run.take() {
            Some((ro, rn)) => (ro.start..o.end, rn.start..n.end),
            None => (o, n),
        });
    }
    runs.extend(run);
    runs.into_iter()
        .map(|(o, n)| {
            (
                old_at[o.start]..old_at[o.end],
                new_at[n.start]..new_at[n.end],
            )
        })
        .collect()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)]
mod tests {
    use super::*;

    fn agent() -> Origin {
        Origin::Agent {
            name: "Lektor".into(),
        }
    }

    fn ranges(s: &Suggestions) -> Vec<Range<usize>> {
        s.blocks().into_iter().map(|b| b.range).collect()
    }

    fn states(s: &Suggestions) -> Vec<BlockState> {
        s.blocks().into_iter().map(|b| b.state).collect()
    }

    #[test]
    fn text_hash_is_sha256_hex() {
        assert_eq!(
            text_hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn begin_rejects_invalid_ranges() {
        let mut s = Suggestions::new("a😀b");
        assert_eq!(s.begin(0..9, agent()), Err(SuggestError::InvalidRange));
        assert_eq!(s.begin(2..3, agent()), Err(SuggestError::InvalidRange));
        let reversed = 3..1;
        assert_eq!(s.begin(reversed, agent()), Err(SuggestError::InvalidRange));
        assert!(s.blocks().is_empty());
    }

    #[test]
    fn begin_rejects_overlaps_but_allows_touching() {
        let mut s = Suggestions::new("eins zwei drei");
        s.add(5..9, "two", agent()).expect("add");
        assert_eq!(s.begin(3..6, agent()), Err(SuggestError::Overlap));
        assert_eq!(s.begin(6..7, agent()), Err(SuggestError::Overlap));
        s.add(0..5, "one ", agent()).expect("touching in front");
        s.add(9..14, " three", agent()).expect("touching behind");
        assert_eq!(s.blocks().len(), 3);
    }

    #[test]
    fn two_insertions_at_the_same_place_overlap() {
        let mut s = Suggestions::new("eins");
        s.add(4..4, "!", agent()).expect("add");
        assert_eq!(s.begin(4..4, agent()), Err(SuggestError::Overlap));
    }

    #[test]
    fn streaming_is_one_block_until_finished() {
        let text = "Eins.\nZwei.\nDrei.\n";
        let mut s = Suggestions::new(text);
        let id = s.begin(0..18, agent()).expect("begin");
        let blocks = s.blocks();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].state, BlockState::Streaming);
        assert_eq!(blocks[0].new, "");
        assert_eq!(blocks[0].old, text);

        s.append(id, "Uno.\nZwei.\n").expect("append");
        s.append(id, "Tres.\n").expect("append");
        assert_eq!(s.blocks()[0].new, "Uno.\nZwei.\nTres.\n");
        assert_eq!(s.accept_block(blocks[0].id), Err(SuggestError::NotOpen));

        s.finish(id).expect("finish");
        let blocks = s.blocks();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].range, 0..6);
        assert_eq!(blocks[0].new, "Uno.\n");
        assert_eq!(blocks[1].range, 12..18);
        assert_eq!(blocks[1].new, "Tres.\n");
        assert!(blocks.iter().all(|b| b.state == BlockState::Open));
        assert!(
            blocks
                .iter()
                .all(|b| b.suggestion == id && b.origin == agent())
        );
    }

    #[test]
    fn neighbouring_changed_lines_are_one_block() {
        let mut s = Suggestions::new("Ein Absatz,\nzwei Zeilen.\n\nRest.\n");
        s.add(0..25, "Ein Satz,\nzwei Worte.\n", agent())
            .expect("add");
        let blocks = s.blocks();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].old, "Ein Absatz,\nzwei Zeilen.\n");
    }

    #[test]
    fn suggestion_without_change_goes_away() {
        let mut s = Suggestions::new("gleich");
        let id = s.add(0..6, "gleich", agent()).expect("add");
        assert!(s.blocks().is_empty());
        assert_eq!(s.reject_suggestion(id), Err(SuggestError::UnknownId));
    }

    #[test]
    fn append_and_finish_need_a_streaming_suggestion() {
        let mut s = Suggestions::new("eins");
        assert_eq!(
            s.append(SuggestionId(99), "x"),
            Err(SuggestError::UnknownId)
        );
        assert_eq!(s.finish(SuggestionId(99)), Err(SuggestError::UnknownId));
        let id = s.add(0..4, "one", agent()).expect("add");
        assert_eq!(s.append(id, "x"), Err(SuggestError::NotOpen));
        assert_eq!(s.finish(id), Err(SuggestError::NotOpen));
    }

    #[test]
    fn typing_in_front_moves_the_block() {
        let mut s = Suggestions::new("Hallo Welt.");
        s.add(6..10, "Erde", agent()).expect("add");
        s.update_text("Na, Hallo Welt.");
        assert_eq!(ranges(&s), [10..14]);
        assert_eq!(states(&s), [BlockState::Open]);
        s.update_text("Hallo Welt.");
        assert_eq!(ranges(&s), [6..10]);
    }

    #[test]
    fn typing_right_at_the_start_moves_the_block() {
        let mut s = Suggestions::new("Hallo Welt.");
        s.add(6..10, "Erde", agent()).expect("add");
        s.update_text("Hallo schöne Welt.");
        assert_eq!(ranges(&s), [13..17]);
        assert_eq!(states(&s), [BlockState::Open]);
    }

    #[test]
    fn typing_behind_keeps_the_block() {
        let mut s = Suggestions::new("Hallo Welt.");
        s.add(0..5, "Servus", agent()).expect("add");
        s.update_text("Hallo Welt. Und mehr.");
        assert_eq!(ranges(&s), [0..5]);
        s.update_text("Hallo, Welt.");
        assert_eq!(ranges(&s), [0..5]);
        assert_eq!(states(&s), [BlockState::Open]);
    }

    #[test]
    fn typing_into_makes_the_block_stale_until_the_text_is_back() {
        let mut s = Suggestions::new("Der Hund bellt laut.");
        s.add(4..14, "Die Katze miaut", agent()).expect("add");
        s.update_text("Der Hund bexllt laut.");
        assert_eq!(states(&s), [BlockState::Stale]);
        assert!(
            s.accept_block(s.blocks()[0].id) == Err(SuggestError::NotOpen),
            "stale blocks cannot be accepted"
        );
        s.update_text("Vorweg. Der Hund bexllt laut.");
        assert_eq!(states(&s), [BlockState::Stale]);
        s.update_text("Vorweg. Der Hund bellt laut.");
        assert_eq!(states(&s), [BlockState::Open]);
        assert_eq!(ranges(&s), [12..22]);
    }

    #[test]
    fn moved_text_is_found_again() {
        let mut s = Suggestions::new("A eins.\nB zwei.\n");
        s.add(10..14, "two", agent()).expect("add");
        // Swapping the lines touches the block; its text is still there once.
        s.update_text("B zwei.\nA eins.\n");
        assert_eq!(states(&s), [BlockState::Open]);
        assert_eq!(ranges(&s), [2..6]);
    }

    #[test]
    fn same_text_changes_nothing() {
        let mut s = Suggestions::new("eins");
        s.add(0..4, "one", agent()).expect("add");
        let before = s.blocks();
        s.update_text("eins");
        assert_eq!(s.blocks(), before);
    }

    #[test]
    fn positions_count_emoji_as_two_units() {
        let mut s = Suggestions::new("😀 Welt");
        s.add(3..7, "Erde", agent()).expect("add");
        assert_eq!(s.blocks()[0].old, "Welt");
        s.update_text("😀😀 Welt");
        assert_eq!(ranges(&s), [5..9]);
        let applied = s.accept_all();
        assert_eq!(applied.text, "😀😀 Erde");
        assert_eq!(
            applied.edits,
            [Edit {
                range: 5..9,
                insert: "Erde".into()
            }]
        );
    }

    #[test]
    fn stale_streaming_suggestion_stays_one_stale_block() {
        let mut s = Suggestions::new("Eins.\nZwei.\n");
        let id = s.begin(0..12, agent()).expect("begin");
        s.append(id, "Uno.\nZwei.\n").expect("append");
        s.update_text("EiXns.\nZwei.\n");
        s.finish(id).expect("finish");
        assert_eq!(states(&s), [BlockState::Stale]);
        assert_eq!(s.blocks()[0].new, "Uno.\nZwei.\n");
        s.update_text("Eins.\nZwei.\n");
        assert_eq!(states(&s), [BlockState::Open]);
    }

    #[test]
    fn accept_block_applies_one_block_and_moves_the_rest() {
        let mut s = Suggestions::new("Eins.\nZwei.\nDrei.\n");
        let id = s.add(0..18, "Uno.\nZwei.\nTres.\n", agent()).expect("add");
        let first = s.blocks()[0].id;
        let applied = s.accept_block(first).expect("accept");
        assert_eq!(applied.text, "Uno.\nZwei.\nDrei.\n");
        assert_eq!(s.text(), applied.text);
        assert_eq!(ranges(&s), [11..17]);
        assert_eq!(s.blocks()[0].suggestion, id);
        assert_eq!(s.accept_block(first), Err(SuggestError::UnknownId));
    }

    #[test]
    fn accept_suggestion_applies_all_its_blocks_in_one_text() {
        let mut s = Suggestions::new("Eins.\nZwei.\nDrei.\nVier.\n");
        let id = s.add(0..18, "Uno.\nZwei.\nTres.\n", agent()).expect("add");
        let other = s.add(18..24, "Four.\n", agent()).expect("add");
        let applied = s.accept_suggestion(id).expect("accept");
        assert_eq!(applied.text, "Uno.\nZwei.\nTres.\nVier.\n");
        assert_eq!(
            applied.edits,
            [
                Edit {
                    range: 0..6,
                    insert: "Uno.\n".into()
                },
                Edit {
                    range: 12..18,
                    insert: "Tres.\n".into()
                }
            ]
        );
        let rest = s.blocks();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].suggestion, other);
        assert_eq!(rest[0].range, 17..23);
        assert_eq!(s.accept_suggestion(id), Err(SuggestError::UnknownId));
    }

    #[test]
    fn accept_all_takes_only_open_blocks() {
        let mut s = Suggestions::new("eins zwei drei");
        s.add(0..4, "one", agent()).expect("add");
        s.add(10..14, "three", agent()).expect("add");
        let running = s.begin(5..9, agent()).expect("begin");
        s.append(running, "two").expect("append");
        let applied = s.accept_all();
        assert_eq!(applied.text, "one zwei three");
        assert_eq!(applied.edits.len(), 2);
        assert_eq!(states(&s), [BlockState::Streaming]);
        assert_eq!(ranges(&s), [4..8]);
        s.finish(running).expect("finish");
        assert_eq!(s.accept_all().text, "one two three");
    }

    #[test]
    fn insertion_in_front_of_a_block_moves_it() {
        let mut s = Suggestions::new("Welt");
        s.add(0..0, "Hallo ", agent()).expect("add");
        s.add(0..4, "Erde", agent()).expect("add");
        let insertion = s.blocks()[0].id;
        assert_eq!(s.blocks()[0].range, 0..0);
        let applied = s.accept_block(insertion).expect("accept");
        assert_eq!(applied.text, "Hallo Welt");
        assert_eq!(ranges(&s), [6..10]);
        assert_eq!(s.accept_all().text, "Hallo Erde");
    }

    #[test]
    fn accept_without_open_blocks_keeps_the_text() {
        let mut s = Suggestions::new("eins");
        let applied = s.accept_all();
        assert_eq!(applied.text, "eins");
        assert!(applied.edits.is_empty());

        let id = s.begin(0..4, agent()).expect("begin");
        let applied = s.accept_suggestion(id).expect("accept");
        assert_eq!(applied.text, "eins");
        assert!(applied.edits.is_empty());
        assert_eq!(states(&s), [BlockState::Streaming]);
    }

    #[test]
    fn accept_keeps_stale_blocks() {
        let mut s = Suggestions::new("Der Hund bellt. Die Katze schläft.");
        s.add(4..8, "Wolf", agent()).expect("add");
        s.add(20..25, "Maus", agent()).expect("add");
        s.update_text("Der Hund bellt. Die Kaxtze schläft.");
        assert_eq!(states(&s), [BlockState::Open, BlockState::Stale]);
        let applied = s.accept_all();
        assert_eq!(applied.text, "Der Wolf bellt. Die Kaxtze schläft.");
        assert_eq!(states(&s), [BlockState::Stale]);
        s.update_text("Der Wolf bellt. Die Katze schläft.");
        assert_eq!(states(&s), [BlockState::Open]);
        assert_eq!(s.accept_all().text, "Der Wolf bellt. Die Maus schläft.");
    }

    #[test]
    fn reject_removes_blocks_of_any_state() {
        let mut s = Suggestions::new("Eins.\nZwei.\nDrei.\n");
        let id = s.add(0..18, "Uno.\nZwei.\nTres.\n", agent()).expect("add");
        let first = s.blocks()[0].id;
        s.reject_block(first).expect("reject");
        assert_eq!(s.blocks().len(), 1);
        assert_eq!(s.reject_block(first), Err(SuggestError::UnknownId));
        s.reject_suggestion(id).expect("reject");
        assert!(s.blocks().is_empty());
        assert_eq!(s.text(), "Eins.\nZwei.\nDrei.\n");

        let running = s.begin(0..5, agent()).expect("begin");
        s.add(12..17, "Tres.", agent()).expect("add");
        s.update_text("Eins.\nZwei.\nDrxei.\n");
        assert_eq!(states(&s), [BlockState::Streaming, BlockState::Stale]);
        s.reject_all();
        assert!(s.blocks().is_empty());
        assert_eq!(s.append(running, "x"), Err(SuggestError::UnknownId));
    }

    #[test]
    fn rejecting_the_last_block_removes_the_suggestion() {
        let mut s = Suggestions::new("eins");
        let id = s.add(0..4, "one", agent()).expect("add");
        s.reject_block(s.blocks()[0].id).expect("reject");
        assert_eq!(s.accept_suggestion(id), Err(SuggestError::UnknownId));
    }

    #[test]
    fn typing_into_stays_stale_even_if_the_old_text_is_elsewhere() {
        let mut s = Suggestions::new("Der Hund bellt. Der Hund bellt.");
        s.add(4..14, "Katze miaut", agent()).expect("add");
        s.update_text("Der Hund bexllt. Der Hund bellt.");
        assert_eq!(states(&s), [BlockState::Stale]);
        s.update_text("Der Hund bellt. Der Hund bellt.");
        assert_eq!(states(&s), [BlockState::Open]);
        assert_eq!(ranges(&s), [4..14]);
    }

    #[test]
    fn stale_block_does_not_open_on_its_old_text_elsewhere() {
        let mut s = Suggestions::new("alt x");
        s.add(0..3, "neu", agent()).expect("add");
        s.update_text("aXlt x");
        s.update_text("aXlt x alt");
        assert_eq!(states(&s), [BlockState::Stale]);
    }

    #[test]
    fn insertions_pushed_together_do_not_both_stay_open() {
        let mut s = Suggestions::new("abc def");
        s.add(0..0, "X", agent()).expect("add");
        s.add(3..3, "Y", agent()).expect("add");
        s.update_text(" def");
        assert_eq!(states(&s), [BlockState::Open, BlockState::Stale]);
        assert_eq!(s.accept_all().edits.len(), 1);
    }

    #[test]
    fn finish_does_not_insert_where_another_suggestion_inserts() {
        let mut s = Suggestions::new("Eins.\nZwei.\n");
        s.add(6..6, "Neu A.\n", agent()).expect("add");
        s.add(0..6, "Eins.\nNeu B.\n", agent()).expect("add");
        let open: Vec<BlockState> = states(&s);
        assert_eq!(open.iter().filter(|&&st| st == BlockState::Open).count(), 1);
    }

    #[test]
    fn reopened_stale_suggestion_is_split_into_runs() {
        let mut s = Suggestions::new("Eins.\nZwei.\nDrei.\n");
        let id = s.begin(0..18, agent()).expect("begin");
        s.append(id, "Uno.\nZwei.\nTres.\n").expect("append");
        s.update_text("EiXns.\nZwei.\nDrei.\n");
        s.finish(id).expect("finish");
        assert_eq!(states(&s), [BlockState::Stale]);
        s.update_text("Eins.\nZwei.\nDrei.\n");
        assert_eq!(states(&s), [BlockState::Open, BlockState::Open]);
        assert_eq!(ranges(&s), [0..6, 12..18]);
    }

    #[test]
    fn accept_does_not_leave_two_insertions_at_one_place() {
        let mut s = Suggestions::new("aXb");
        s.add(1..1, "1", agent()).expect("add");
        s.add(1..2, "", agent()).expect("add");
        s.add(2..2, "2", agent()).expect("add");
        let delete = s
            .blocks()
            .into_iter()
            .find(|b| b.old == "X")
            .expect("block")
            .id;
        s.accept_block(delete).expect("accept");
        assert_eq!(states(&s), [BlockState::Open, BlockState::Stale]);
    }

    #[test]
    fn reopened_split_does_not_insert_where_another_suggestion_inserts() {
        let mut s = Suggestions::new("Eins.\nZwei.\n");
        s.add(6..6, "Neu A.\n", agent()).expect("add");
        let id = s.begin(0..6, agent()).expect("begin");
        s.append(id, "Eins.\nNeu B.\n").expect("append");
        s.update_text("EiXns.\nZwei.\n");
        s.finish(id).expect("finish");
        s.update_text("Eins.\nZwei.\n");
        let open = states(&s)
            .into_iter()
            .filter(|&st| st == BlockState::Open)
            .count();
        assert_eq!(open, 1);
    }

    #[test]
    fn typing_into_a_repeated_section_does_not_jump_to_its_twin() {
        let line = "x".repeat(44);
        let text = format!("{line}\nZiel\n{line}\nZiel\n{line}\n");
        let mut s = Suggestions::new(text.clone());
        s.add(45..49, "Ort", agent()).expect("add");
        s.update_text(text.replacen("Ziel", "Zxiel", 1));
        assert_eq!(states(&s), [BlockState::Stale]);
        s.update_text(text);
        assert_eq!(states(&s), [BlockState::Open]);
        assert_eq!(ranges(&s), [45..49]);
    }

    /// Random edits, suggestions, accepts and rejects keep the rules: no
    /// panic, the text under every open block is its old text, open blocks
    /// do not overlap, and the edits of an accept give its text.
    #[test]
    fn random_steps_keep_the_rules() {
        let pieces = ["a", "b", "ä", "😀", "\n", "ab\n", ""];
        for seed in 0..300u64 {
            let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let mut next = |n: usize| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 33) as usize % n.max(1)
            };
            let mut s = Suggestions::new("ab\nab\näb\n");
            for _ in 0..30 {
                let chars: Vec<char> = s.text().chars().collect();
                let from = next(chars.len() + 1);
                let to = (from + next(4)).min(chars.len());
                let insert = pieces[next(pieces.len())];
                match next(5) {
                    0 | 1 => {
                        let text: String = chars[..from]
                            .iter()
                            .chain(insert.chars().collect::<Vec<_>>().iter())
                            .chain(chars[to..].iter())
                            .collect();
                        s.update_text(text);
                    }
                    2 => {
                        let head: String = chars[..from].iter().collect();
                        let part: String = chars[from..to].iter().collect();
                        let start = head.encode_utf16().count();
                        let end = start + part.encode_utf16().count();
                        let _ = s.add(start..end, &format!("{insert}\n"), agent());
                    }
                    3 => {
                        let before = s.text().to_owned();
                        let applied = match s.blocks().first() {
                            Some(b) if next(2) == 0 => s.accept_block(b.id).unwrap_or(Applied {
                                text: before.clone(),
                                edits: Vec::new(),
                            }),
                            _ => s.accept_all(),
                        };
                        let mut units: Vec<u16> = before.encode_utf16().collect();
                        for edit in applied.edits.iter().rev() {
                            units.splice(edit.range.clone(), edit.insert.encode_utf16());
                        }
                        assert_eq!(String::from_utf16(&units).ok(), Some(applied.text));
                    }
                    _ => {
                        if let Some(b) = s.blocks().last() {
                            s.reject_block(b.id).expect("reject");
                        }
                    }
                }
                let text: Vec<u16> = s.text().encode_utf16().collect();
                let open: Vec<BlockView> = s
                    .blocks()
                    .into_iter()
                    .filter(|b| b.state != BlockState::Stale)
                    .collect();
                for (i, b) in open.iter().enumerate() {
                    let under = String::from_utf16(&text[b.range.clone()]).ok();
                    assert_eq!(under.as_deref(), Some(b.old.as_str()), "seed {seed}");
                    for o in &open[i + 1..] {
                        assert!(!overlaps(&b.range, &o.range), "seed {seed}");
                    }
                }
            }
        }
    }

    #[test]
    fn accept_around_a_stale_block_keeps_its_place() {
        let mut s = Suggestions::new("Der Hund, die Katze und der Vogel.");
        s.add(4..8, "Wolfshund", agent()).expect("add");
        s.add(14..19, "Maus", agent()).expect("add");
        s.add(28..33, "Ader", agent()).expect("add");
        s.update_text("Der Hund, die Kaxtze und der Vogel.");
        assert_eq!(
            states(&s),
            [BlockState::Open, BlockState::Stale, BlockState::Open]
        );
        s.accept_all();
        assert_eq!(s.text(), "Der Wolfshund, die Kaxtze und der Ader.");
        assert_eq!(ranges(&s), [19..25]);
        s.update_text("Der Wolfshund, die Katze und der Ader.");
        assert_eq!(states(&s), [BlockState::Open]);
        assert_eq!(s.accept_all().text, "Der Wolfshund, die Maus und der Ader.");
    }

    #[test]
    fn origins_are_kept_per_suggestion() {
        let mut s = Suggestions::new("eins zwei drei");
        s.add(
            0..4,
            "one",
            Origin::Prompt {
                instruction: "Englisch".into(),
            },
        )
        .expect("add");
        s.add(
            5..9,
            "two",
            Origin::Action {
                name: "Übersetzen".into(),
            },
        )
        .expect("add");
        s.add(10..14, "three", agent()).expect("add");
        let origins: Vec<Origin> = s.blocks().into_iter().map(|b| b.origin).collect();
        assert_eq!(
            origins,
            [
                Origin::Prompt {
                    instruction: "Englisch".into()
                },
                Origin::Action {
                    name: "Übersetzen".into()
                },
                agent()
            ]
        );
    }
}

#[cfg(test)]
mod replace_streamed_tests {
    use super::{Origin, SuggestError, Suggestions};

    #[test]
    fn only_a_streaming_suggestion_takes_a_new_text() {
        let mut doc = Suggestions::new("Alt\n");
        let origin = Origin::Prompt {
            instruction: "x".to_owned(),
        };
        let id = doc.begin(0..3, origin).expect("begin");
        doc.append(id, "Vorrede. Neu").expect("append");
        doc.replace_streamed(id, "Neu").expect("replace");
        assert_eq!(doc.blocks()[0].new, "Neu");
        doc.finish(id).expect("finish");
        assert_eq!(doc.replace_streamed(id, "x"), Err(SuggestError::NotOpen));
    }
}
