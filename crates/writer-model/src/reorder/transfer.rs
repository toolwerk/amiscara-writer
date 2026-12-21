//! Moving a scene into another chapter, also of another book, and taking changes of
//! several files back.
//!
//! The scene leaves its chapter with the break before it (the first scene with the break
//! after it) and comes into the other chapter with a break written the way that chapter
//! already writes its breaks, else `---`. A footnote defined outside the scene and used
//! only by it goes along and stands at the end of the scene; a footnote the scene shares
//! with the rest of its chapter refuses the move. A footnote whose name the other chapter
//! already uses gets a free name in the moved scene. The last scene of a chapter does not
//! leave it. The other chapter is saved first: if the machine stops in between, the scene
//! stands twice at most, never nowhere.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use writer_core::{Document, OpenDir};
use writer_markdown::{Block, BlockKind, Footnote, blocks, parse};

use super::{
    ExpectedChapter, ReorderError, Stage, check_folder_writable, holds, listed, manuscript_folder,
    one_sentence, open_chapter, save_chapter,
};
use crate::chapter::read_chapter;
use crate::scene::{
    bare_workshop_start, indented_line_start, read_scenes, scene_bodies, workshop_start,
};
use crate::stats::count_words;
use crate::text::{breaks, lines};
use crate::workshop::is_blank;

/// The break written where a chapter has none to copy.
const BREAK: &str = "---";

/// A scene in a chapter file, and what the file must hold for it to move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneAt<'a> {
    /// The folder of the book below `baende`.
    pub book: &'a str,
    /// The file name of the chapter in its folder `manuskript`.
    pub file: &'a str,
    /// From 1. Where the scene comes to, it is the place in the new order; one more than
    /// the chapter has scenes puts it at the end.
    pub scene: u32,
    pub expected: ExpectedChapter<'a>,
}

/// A chapter file Writer changed: its text before and after, as [`Document::text`] gives
/// it. [`take_back_texts`] writes `before` again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextStep {
    pub book: String,
    pub file: String,
    pub before: String,
    pub after: String,
}

/// Moves scene `from` of the chapter `source` to place `to` of the chapter `target` (both
/// from 1, `to` up to one more than `target` has scenes). Returns the new texts of
/// `source` and `target`. Writes nothing.
///
/// # Errors
///
/// [`ReorderError::Changed`] if a chapter has no such scene or place,
/// [`ReorderError::LastScene`] if `source` has only this scene,
/// [`ReorderError::Footnote`] if a footnote of the scene is also used elsewhere in
/// `source`, [`ReorderError::PlannedScene`] if `target` has no scene but the information of
/// one, [`ReorderError::Scenes`] if the chapters would not read as the old ones with
/// the scene moved.
pub fn move_scene_out(
    source: &str,
    from: u32,
    target: &str,
    to: u32,
) -> Result<(String, String), ReorderError> {
    let bodies = scenes(source);
    let index = place_of(from, bodies.len())?;
    if bodies.len() == 1 {
        return Err(ReorderError::LastScene);
    }
    let target_bodies = scenes(target);
    let place = place_of(to, target_bodies.len() + 1)?;
    let scene = bodies[index].clone();

    let notes = footnotes(source, &scene, target)?;
    // Definitions that stay keep the blank lines on the side that stays with them.
    let stay: Vec<Range<usize>> = notes
        .left
        .iter()
        .map(|def| {
            if index == 0 {
                def.start
                    ..def.end + (source[def.end..].len() - source[def.end..].trim_start().len())
            } else {
                block_cut(source, def)
            }
        })
        .collect();
    let stay = merged(stay);
    let scene_cut = scene_cut(source, &bodies, index).ok_or(ReorderError::Scenes)?;
    let mut cuts = difference(&scene_cut, &stay);
    cuts.extend(definition_cuts(source, notes.carried.clone(), &cuts));
    let cuts = merged(cuts);
    let mut new_source = without(source, 0..source.len(), &cuts);
    // What follows a definition that stays does not become part of it.
    for def in stay.iter().rev() {
        let behind = &source[end_of(source, def)..def.end];
        if let Some(line_end) = lines(behind).next()
            && breaks(behind) == 1
            && cuts.iter().any(|cut| cut.start == def.end)
        {
            let gone = without(source, 0..def.end, &cuts).len();
            new_source.insert_str(gone, line_end);
        }
    }

    let mut moved = String::new();
    for piece in difference(&scene, &stay) {
        let piece = relabeled(source, &piece, &notes.renames);
        // Paragraphs around a definition that stays do not grow together.
        let text = moved.trim_end().len();
        let blank = piece.len() - piece.trim_start().len();
        if text > 0 && breaks(&moved[text..]) + breaks(&piece[..blank]) == 1 {
            moved.insert(text, '\n');
        }
        moved.push_str(&piece);
    }
    moved = trimmed(&moved).to_owned();
    for def in &notes.carried {
        moved.push_str("\n\n");
        moved.push_str(&relabeled(source, def, &notes.renames));
    }
    let new_target = inserted(target, &target_bodies, place, &moved);
    // A line prepared for a scene still to be written must not tell about the moved one.
    if target_bodies.is_empty()
        && let Some(info) = read_scenes(&new_target).into_iter().find_map(|s| s.info)
    {
        // The line is the one of `target` if it stands before the place of the scene.
        let same = |(a, b): &(u8, u8)| a == b;
        let kept = new_target.bytes().zip(target.bytes()).take_while(same);
        if info.pos.bytes.end <= kept.count() {
            return Err(ReorderError::PlannedScene);
        }
    }

    // Read again: the other scenes stay as they were, the moved one stands at its place,
    // the chapters read as before, and no word and no footnote reference is lost. Where
    // the definitions of footnotes stand is checked by their references.
    let texts = |text: &str| -> Vec<String> {
        let text = without_definitions(text);
        scene_bodies(&text)
            .into_iter()
            .map(|body| trimmed(&text[body]).to_owned())
            .collect()
    };
    let mut kept = texts(source);
    if kept.len() != bodies.len() {
        return Err(ReorderError::Scenes);
    }
    kept.remove(index);
    let mut wanted = texts(target);
    // As for `source`: a text that reads otherwise without its footnotes is not moved into.
    if wanted.len() != target_bodies.len() {
        return Err(ReorderError::Scenes);
    }
    wanted.insert(place, trimmed(&without_definitions(&moved)).to_owned());
    // All words of the files, also of the workshop: a chapter without text gets its first
    // paragraph before a workshop heading, which only then counts as workshop.
    let words = |a: &str, b: &str| count_words(a) + count_words(b);
    let references = |text: &str| -> usize {
        parse(text)
            .footnotes
            .iter()
            .map(|f| f.references.len())
            .sum()
    };
    let same = texts(&new_source) == kept
        && texts(&new_target) == wanted
        && read_chapter(&new_source) == read_chapter(source)
        && read_chapter(&new_target) == read_chapter(target)
        && words(&new_source, &new_target) == words(source, target)
        && references(&new_source) + references(&new_target)
            == references(source) + references(target);
    if same {
        Ok((new_source, new_target))
    } else {
        Err(ReorderError::Scenes)
    }
}

/// `text` without blank lines before and blanks behind it; the indentation of its first
/// line stays.
fn trimmed(text: &str) -> &str {
    let text = text.trim_end();
    let lead = text.len() - text.trim_start().len();
    let line = text[..lead].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    &text[line..]
}

/// The [`scene_bodies`] of `text` without the blank lines behind them, see [`end_of`].
fn scenes(text: &str) -> Vec<Range<usize>> {
    let mut bodies = scene_bodies(text);
    for body in &mut bodies {
        body.end = end_of(text, body);
    }
    bodies
}

/// Where the block or footnote at `range` of `text` ends without the blank lines behind
/// it: the parser counts them in if a footnote is still empty.
fn end_of(text: &str, range: &Range<usize>) -> usize {
    range.start + text[range.clone()].trim_end().len()
}

/// The index of the number `number` (from 1) among `count`.
fn place_of(number: u32, count: usize) -> Result<usize, ReorderError> {
    usize::try_from(number)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .filter(|&i| i < count)
        .ok_or(ReorderError::Changed)
}

/// What the footnotes of a scene need when it moves.
struct Notes {
    /// Definitions outside the scene that go along, in the order of the text.
    carried: Vec<Range<usize>>,
    /// Definitions within the scene that only other text uses: they stay (for example
    /// footnotes collected at the end of a chapter, which belong to its last scene).
    left: Vec<Range<usize>>,
    /// Places in the source (a reference or the label at the start of a definition) and
    /// what to write there in the moved scene.
    renames: Vec<(Range<usize>, String)>,
}

fn footnotes(source: &str, scene: &Range<usize>, target: &str) -> Result<Notes, ReorderError> {
    let inside = |r: &Range<usize>| r.start >= scene.start && r.end <= scene.end;
    let model = parse(source);
    let taken = labels(target);
    let mut used: BTreeSet<String> = taken.clone();
    used.extend(labels(source));
    let mut notes = Notes {
        carried: Vec::new(),
        left: Vec::new(),
        renames: Vec::new(),
    };
    for note in &model.footnotes {
        let definition = definition_of(source, note);
        let (within, elsewhere): (Vec<Range<usize>>, Vec<Range<usize>>) = note
            .references
            .iter()
            .map(|r| r.bytes.start..r.bytes.end)
            .partition(|r| inside(r));
        let defined_inside = inside(&definition);
        if within.is_empty() {
            if defined_inside && !elsewhere.is_empty() {
                notes.left.push(definition);
            }
            continue;
        }
        if !elsewhere.is_empty() {
            return Err(ReorderError::Footnote(note.label.clone()));
        }
        if !defined_inside {
            notes.carried.push(definition.clone());
        }
        if taken.contains(&note.label.to_lowercase()) {
            let label = free_label(&note.label, &used);
            used.insert(label.to_lowercase());
            let mark = format!("[^{label}]");
            for reference in within {
                notes.renames.push((reference, mark.clone()));
            }
            let head = source[definition.clone()]
                .find(']')
                .map_or(definition.start, |end| definition.start + end + 1);
            notes.renames.push((definition.start..head, mark));
        }
    }
    notes.carried.sort_by_key(|r| r.start);
    Ok(notes)
}

/// Every footnote name written in `text` as `[^name]`, defined or not, in lower case.
fn labels(text: &str) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = parse(text)
        .footnotes
        .iter()
        .map(|note| note.label.to_lowercase())
        .collect();
    let mut rest = text;
    while let Some(start) = rest.find("[^") {
        rest = &rest[start + 2..];
        if let Some(end) = rest.find(']') {
            let label = &rest[..end];
            if !label.is_empty() && !label.contains(char::is_whitespace) {
                found.insert(label.to_lowercase());
            }
        }
    }
    found
}

/// A name for the footnote `label` that is not in `used`: for a number one more than the
/// largest number used, else the name with `-2`, `-3` and so on.
fn free_label(label: &str, used: &BTreeSet<String>) -> String {
    if !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()) {
        let largest = used
            .iter()
            .filter_map(|name| name.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        return (largest.saturating_add(1)).to_string();
    }
    (2u32..)
        .map(|n| format!("{label}-{n}"))
        .find(|name| !used.contains(&name.to_lowercase()))
        .unwrap_or_else(|| label.to_owned())
}

/// The text of `range` of `text` with the places of `renames` in it rewritten.
fn relabeled(text: &str, range: &Range<usize>, renames: &[(Range<usize>, String)]) -> String {
    let mut inside: Vec<&(Range<usize>, String)> = renames
        .iter()
        .filter(|(at, _)| at.start >= range.start && at.end <= range.end)
        .collect();
    inside.sort_by_key(|(at, _)| at.start);
    let mut out = String::with_capacity(range.len());
    let mut copied = range.start;
    for (at, mark) in inside {
        out.push_str(&text[copied..at.start]);
        out.push_str(mark);
        copied = at.end;
    }
    out.push_str(&text[copied..range.end]);
    out
}

/// What leaves the source with scene `index`: the scene and the break before it (for the
/// first scene the break after it), with the blank lines that belong to the break.
fn scene_cut(source: &str, bodies: &[Range<usize>], index: usize) -> Option<Range<usize>> {
    let all = blocks(source);
    let is_break = |i: usize| matches!(all[i].kind, BlockKind::ThematicBreak);
    let body = &bodies[index];
    if index > 0 {
        let brk = (0..all.len())
            .rev()
            .find(|&i| is_break(i) && all[i].pos.bytes.end <= body.start)?;
        let start = brk
            .checked_sub(1)
            .map_or(all[brk].pos.bytes.start, |i| block_end(source, &all[i]));
        Some(start..body.end)
    } else {
        let brk = (0..all.len()).find(|&i| is_break(i) && all[i].pos.bytes.start >= body.end)?;
        let next = all.get(brk + 1)?;
        // The indentation of the next block stays with it.
        Some(body.start..indented_line_start(source, next.pos.bytes.start))
    }
}

/// The block at `range` with the blank lines before it.
fn block_cut(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].trim_end().len();
    start..range.end
}

/// Where `block` of `text` ends without the blank lines behind it, see [`end_of`].
fn block_end(text: &str, block: &Block) -> usize {
    end_of(text, &(block.pos.bytes.start..block.pos.bytes.end))
}

/// Where the definition of `note` stands in `text`, without the blank lines behind it.
fn definition_of(text: &str, note: &Footnote) -> Range<usize> {
    let bytes = note.definition.bytes.start..note.definition.bytes.end;
    bytes.start..end_of(text, &bytes)
}

/// The definition of a footnote at `range` (or several in a row) with the blank lines
/// before it. If the next line that stays is not blank, one line end before them stays, so
/// that the text around does not grow together: a paragraph right above `---` would become
/// a heading. Within a list of definitions without blank lines none is needed. `next` is
/// the byte the text goes on at: the end of `range` or of what else is cut right behind it.
fn definition_cut(text: &str, range: &Range<usize>, next: usize) -> Range<usize> {
    let mut cut = block_cut(text, range);
    // The first line of each is the rest of the line the text or the definition ends in.
    let mut above = lines(&text[cut.start..range.start]);
    let first = above.next().filter(|line| line.ends_with(['\n', '\r']));
    let after_blank = above
        .next()
        .is_some_and(|line| line.ends_with(['\n', '\r']));
    let below = lines(&text[next..]).nth(1);
    if let (Some(first), Some(below)) = (first, below)
        && !is_blank(below)
        && (after_blank || !below.trim_start().starts_with("[^"))
    {
        cut.start += first.len();
    }
    cut
}

/// `range` without `holes` (in order, not overlapping), as the pieces left.
fn difference(range: &Range<usize>, holes: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = range.start;
    for hole in holes {
        let (from, to) = (hole.start.max(range.start), hole.end.min(range.end));
        if from >= to {
            continue;
        }
        if from > start {
            pieces.push(start..from);
        }
        start = start.max(to);
    }
    if start < range.end {
        pieces.push(start..range.end);
    }
    pieces
}

/// What to cut out of `text` for its footnotes defined at `definitions`, besides `cuts`.
/// Those in a row are cut out as one, so that the text left does not tell how many there
/// were.
fn definition_cuts(
    text: &str,
    mut definitions: Vec<Range<usize>>,
    cuts: &[Range<usize>],
) -> Vec<Range<usize>> {
    definitions.sort_by_key(|def| def.start);
    let mut rows: Vec<Range<usize>> = Vec::new();
    for def in definitions {
        match rows.last_mut() {
            Some(row) if def.start <= row.end || is_blank(&text[row.end..def.start]) => {
                row.end = row.end.max(def.end);
            }
            _ => rows.push(def),
        }
    }
    let next = |end: usize| {
        cuts.iter()
            .find(|cut| cut.start <= end && end < cut.end)
            .map_or(end, |cut| cut.end)
    };
    rows.iter()
        .map(|row| definition_cut(text, row, next(row.end)))
        .collect()
}

/// `text` without the definitions of its footnotes.
fn without_definitions(text: &str) -> String {
    let definitions = parse(text)
        .footnotes
        .iter()
        .map(|note| definition_of(text, note))
        .collect();
    without(
        text,
        0..text.len(),
        &merged(definition_cuts(text, definitions, &[])),
    )
}

/// `cuts` in order, overlapping ones joined.
fn merged(mut cuts: Vec<Range<usize>>) -> Vec<Range<usize>> {
    cuts.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(cuts.len());
    for cut in cuts {
        match out.last_mut() {
            Some(last) if cut.start <= last.end => last.end = last.end.max(cut.end),
            _ => out.push(cut),
        }
    }
    out
}

/// The text of `range` of `text` without what `cuts` (in order, not overlapping) take.
fn without(text: &str, range: Range<usize>, cuts: &[Range<usize>]) -> String {
    let mut out = String::with_capacity(range.len());
    let mut copied = range.start;
    for cut in cuts {
        let (start, end) = (cut.start.max(range.start), cut.end.min(range.end));
        if start >= end {
            continue;
        }
        if start > copied {
            out.push_str(&text[copied..start]);
        }
        copied = copied.max(end);
    }
    if copied < range.end {
        out.push_str(&text[copied..range.end]);
    }
    out
}

/// `target` with `scene` at place `place` of its scenes `bodies`.
fn inserted(target: &str, bodies: &[Range<usize>], place: usize, scene: &str) -> String {
    let all = blocks(target);
    let end = workshop_start(&all)
        .or_else(|| {
            bodies
                .is_empty()
                .then(|| bare_workshop_start(&all))
                .flatten()
        })
        .unwrap_or(all.len());
    let brk = all[..end]
        .iter()
        .find(|b| matches!(b.kind, BlockKind::ThematicBreak))
        .map_or(BREAK, |b| target[b.pos.bytes.start..b.pos.bytes.end].trim());
    let (at, piece) = if let Some(next) = bodies.get(place) {
        (next.start, format!("{scene}\n\n{brk}\n\n"))
    } else if let Some(last) = bodies.last() {
        (
            end_before_notes(target, &all, last),
            format!("\n\n{brk}\n\n{scene}"),
        )
    } else if let Some(last) = end.checked_sub(1) {
        (block_end(target, &all[last]), format!("\n\n{scene}"))
    } else if let Some(first) = all.first() {
        (first.pos.bytes.start, format!("{scene}\n\n"))
    } else {
        let head = target.trim_end();
        let gap = if head.is_empty() { "" } else { "\n\n" };
        return format!("{head}{gap}{scene}\n");
    };
    let mut out = String::with_capacity(target.len() + piece.len());
    out.push_str(&target[..at]);
    out.push_str(&piece);
    out.push_str(&target[at..]);
    out
}

/// Where the scene `body` of `text` ends without the definitions of footnotes standing
/// last in it (collected at the end of the chapter), which stay at the end.
fn end_before_notes(text: &str, all: &[Block], body: &Range<usize>) -> usize {
    let definitions: BTreeSet<usize> = parse(text)
        .footnotes
        .iter()
        .map(|note| note.definition.bytes.start)
        .collect();
    let inside: Vec<&Block> = all
        .iter()
        .filter(|b| b.pos.bytes.start >= body.start && block_end(text, b) <= body.end)
        .collect();
    let notes = inside
        .iter()
        .rev()
        .take_while(|b| definitions.contains(&b.pos.bytes.start))
        .count();
    if notes == 0 || notes == inside.len() {
        return body.end;
    }
    block_end(text, inside[inside.len() - notes - 1])
}

/// Moves scene `from.scene` of the chapter `from` to place `to.scene` of the chapter `to`
/// in the series at `root`, if both files hold what their `expected` says. Saves `to`
/// first, then `from`. Returns what changed in that order, for [`take_back_texts`].
///
/// # Errors
///
/// See [`move_scene_out`] and [`ReorderError`]; [`ReorderError::Changed`] also if both
/// name the same chapter. Only [`ReorderError::Partial`] leaves anything changed: then
/// the scene stands in both chapters.
pub fn move_scene_to(
    root: &Path,
    from: SceneAt<'_>,
    to: SceneAt<'_>,
) -> Result<Vec<TextStep>, ReorderError> {
    move_scene_to_with(root, from, to, &mut |_| {})
}

/// [`move_scene_to`], calling `between` at [`Stage::Listed`], [`Stage::Planned`] and
/// [`Stage::Saved`] (the other chapter saved); for tests.
///
/// # Errors
///
/// As [`move_scene_to`].
#[doc(hidden)]
pub fn move_scene_to_with(
    root: &Path,
    from: SceneAt<'_>,
    to: SceneAt<'_>,
    between: &mut dyn FnMut(Stage),
) -> Result<Vec<TextStep>, ReorderError> {
    if from.book == to.book && from.file == to.file {
        return Err(ReorderError::Changed);
    }
    let source_dir = manuscript_folder(root, from.book)?;
    listed(&source_dir, from.file)?;
    let target_dir = manuscript_folder(root, to.book)?;
    listed(&target_dir, to.file)?;
    between(Stage::Listed);
    let source_doc = open_chapter(&source_dir, from.file)?;
    let source = source_doc.text();
    let target_doc = open_chapter(&target_dir, to.file)?;
    let target = target_doc.text();
    if !holds(&source, from.expected) || !holds(&target, to.expected) {
        return Err(ReorderError::Changed);
    }
    let (new_source, new_target) = move_scene_out(&source, from.scene, &target, to.scene)?;

    between(Stage::Planned);
    check_folder_writable(&target_dir)?;
    check_folder_writable(&source_dir)?;
    save_chapter(&target_dir, to.file, &target_doc, &new_target)?;
    between(Stage::Saved);
    if let Err(cause) = save_chapter(&source_dir, from.file, &source_doc, &new_source) {
        return Err(
            match save_chapter(&target_dir, to.file, &target_doc, &target) {
                Ok(()) => cause,
                Err(_) => ReorderError::Partial {
                    reason: one_sentence(&cause),
                    files: vec![named(to.book, to.file), named(from.book, from.file)],
                },
            },
        );
    }
    Ok(vec![
        TextStep {
            book: to.book.to_owned(),
            file: to.file.to_owned(),
            before: target,
            after: new_target,
        },
        TextStep {
            book: from.book.to_owned(),
            file: from.file.to_owned(),
            before: source,
            after: new_source,
        },
    ])
}

/// A chapter file with its book, for messages that name files of several books.
fn named(book: &str, file: &str) -> String {
    format!("{file} (Band {book})")
}

/// Takes `steps` back: if every file holds exactly its `after`, writes `before` into them,
/// the last step first. If a save fails, the files already written get their `after`
/// again.
///
/// # Errors
///
/// [`ReorderError::ChangedOnDisk`] if a file holds something else, then nothing is
/// written; otherwise see [`ReorderError`]. Only [`ReorderError::Partial`] leaves
/// anything changed.
pub fn take_back_texts(root: &Path, steps: &[TextStep]) -> Result<(), ReorderError> {
    let mut open: Vec<(OpenDir, Document, &TextStep)> = Vec::with_capacity(steps.len());
    for step in steps {
        let dir = manuscript_folder(root, &step.book)?;
        listed(&dir, &step.file).map_err(|e| match e {
            ReorderError::Changed => ReorderError::ChangedOnDisk(step.file.clone()),
            other => other,
        })?;
        let document = open_chapter(&dir, &step.file)?;
        if document.text() != step.after {
            return Err(ReorderError::ChangedOnDisk(step.file.clone()));
        }
        open.push((dir, document, step));
    }
    for (dir, _, _) in &open {
        check_folder_writable(dir)?;
    }
    let mut written: Vec<&(OpenDir, Document, &TextStep)> = Vec::new();
    for entry in open.iter().rev() {
        let (dir, document, step) = entry;
        if let Err(cause) = save_chapter(dir, &step.file, document, &step.before) {
            let mut left: Vec<String> = written
                .iter()
                .rev()
                .filter(|(dir, document, step)| {
                    save_chapter(dir, &step.file, document, &step.after).is_err()
                })
                .map(|(_, _, step)| named(&step.book, &step.file))
                .collect();
            return Err(if left.is_empty() {
                cause
            } else {
                left.sort();
                ReorderError::Partial {
                    reason: one_sentence(&cause),
                    files: left,
                }
            });
        }
        written.push(entry);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use writer_markdown::{BlockKind, blocks};

    use super::{ReorderError, move_scene_out};
    use crate::reorder::move_scene_in;
    use crate::scene::scene_bodies;

    const SOURCE: &str = "---\ntitel: Quelle\n---\n# Flutmarke\n\n> Motto\n\nEins.\n\n---\n\nZwei.\n\n---\n\nDrei.\n\n## Werkstatt\n\n- Notiz\n";
    const TARGET: &str = "# Abschied\n\nHafen.\n\n***\n\nLetztes Mal.\n\n## Werkstatt\n\n- Rest\n";

    fn out(from: u32, to: u32) -> (String, String) {
        move_scene_out(SOURCE, from, TARGET, to).expect("move")
    }

    #[test]
    fn a_middle_scene_leaves_with_the_break_before_it() {
        let (source, _) = out(2, 1);
        assert_eq!(
            source,
            "---\ntitel: Quelle\n---\n# Flutmarke\n\n> Motto\n\nEins.\n\n---\n\nDrei.\n\n## Werkstatt\n\n- Notiz\n"
        );
    }

    #[test]
    fn the_first_scene_leaves_with_the_break_after_it_and_the_head_stays() {
        let (source, _) = out(1, 1);
        assert_eq!(
            source,
            "---\ntitel: Quelle\n---\n# Flutmarke\n\n> Motto\n\nZwei.\n\n---\n\nDrei.\n\n## Werkstatt\n\n- Notiz\n"
        );
    }

    #[test]
    fn the_last_scene_leaves_before_the_workshop() {
        let (source, _) = out(3, 1);
        assert_eq!(
            source,
            "---\ntitel: Quelle\n---\n# Flutmarke\n\n> Motto\n\nEins.\n\n---\n\nZwei.\n\n## Werkstatt\n\n- Notiz\n"
        );
    }

    #[test]
    fn the_scene_comes_in_with_the_break_of_the_other_chapter() {
        assert_eq!(
            out(2, 1).1,
            "# Abschied\n\nZwei.\n\n***\n\nHafen.\n\n***\n\nLetztes Mal.\n\n## Werkstatt\n\n- Rest\n"
        );
        assert_eq!(
            out(2, 2).1,
            "# Abschied\n\nHafen.\n\n***\n\nZwei.\n\n***\n\nLetztes Mal.\n\n## Werkstatt\n\n- Rest\n"
        );
        // At the end, before the workshop.
        assert_eq!(
            out(2, 3).1,
            "# Abschied\n\nHafen.\n\n***\n\nLetztes Mal.\n\n***\n\nZwei.\n\n## Werkstatt\n\n- Rest\n"
        );
    }

    #[test]
    fn without_a_break_in_the_other_chapter_it_gets_the_usual_one() {
        let (_, target) = move_scene_out(SOURCE, 2, "# Kurz\n\nNur eine.\n", 2).expect("move");
        assert_eq!(target, "# Kurz\n\nNur eine.\n\n---\n\nZwei.\n");
        let (_, empty) = move_scene_out(SOURCE, 2, "# Leer\n", 1).expect("move");
        assert_eq!(empty, "# Leer\n\nZwei.\n");
    }

    #[test]
    fn the_last_scene_of_a_chapter_does_not_leave_and_places_must_exist() {
        assert_eq!(
            move_scene_out("Allein.\n", 1, TARGET, 1),
            Err(ReorderError::LastScene)
        );
        assert_eq!(
            move_scene_out(SOURCE, 4, TARGET, 1),
            Err(ReorderError::Changed)
        );
        assert_eq!(
            move_scene_out(SOURCE, 1, TARGET, 4),
            Err(ReorderError::Changed)
        );
        assert_eq!(
            move_scene_out(SOURCE, 0, TARGET, 1),
            Err(ReorderError::Changed)
        );
    }

    #[test]
    fn a_footnote_in_the_scene_goes_along() {
        let source = "Eins.\n\n---\n\nZwei.[^a]\n\n[^a]: Notiz.\n\n---\n\nDrei.\n";
        let (rest, target) = move_scene_out(source, 2, TARGET, 3).expect("move");
        assert_eq!(rest, "Eins.\n\n---\n\nDrei.\n");
        assert!(target.contains("***\n\nZwei.[^a]\n\n[^a]: Notiz.\n\n## Werkstatt"));
    }

    #[test]
    fn a_collected_footnote_used_only_here_goes_to_the_end_of_the_scene() {
        let source =
            "Eins.[^1]\n\n---\n\nZwei.[^2]\n\n---\n\nDrei.\n\n[^1]: Erste.\n\n[^2]: Zweite.\n";
        let (rest, target) = move_scene_out(source, 2, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Eins.[^1]\n\n---\n\nDrei.\n\n[^1]: Erste.\n");
        assert_eq!(target, "Hier.\n\n---\n\nZwei.[^2]\n\n[^2]: Zweite.\n");
    }

    #[test]
    fn a_footnote_shared_with_another_scene_refuses_the_move() {
        let source = "Eins.[^1]\n\n---\n\nZwei.[^1]\n\n---\n\nDrei.\n\n[^1]: Geteilt.\n";
        assert_eq!(
            move_scene_out(source, 2, TARGET, 1),
            Err(ReorderError::Footnote("1".into()))
        );
        // Used in the scene and defined in it, but used by another one too.
        let defined = "Eins.[^x]\n\n---\n\nZwei.[^x]\n\n[^x]: Hier.\n";
        assert_eq!(
            move_scene_out(defined, 2, TARGET, 1),
            Err(ReorderError::Footnote("x".into()))
        );
    }

    #[test]
    fn footnotes_collected_in_the_last_scene_stay_unless_it_uses_them() {
        let source =
            "Eins.[^1]\n\n---\n\nZwei.\n\n---\n\nDrei.[^2]\n\n[^1]: Erste.\n\n[^2]: Zweite.\n";
        let (rest, target) = move_scene_out(source, 3, "Hier.\n", 1).expect("move");
        assert_eq!(rest, "Eins.[^1]\n\n---\n\nZwei.\n\n[^1]: Erste.\n");
        assert_eq!(target, "Drei.[^2]\n\n[^2]: Zweite.\n\n---\n\nHier.\n");
        // The first scene: the definition keeps the blank lines after it.
        let first = "Zwei.\n\n[^1]: Erste.\n\n---\n\nEins.[^1]\n";
        let (rest, target) = move_scene_out(first, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "[^1]: Erste.\n\nEins.[^1]\n");
        assert_eq!(target, "Hier.\n\n---\n\nZwei.\n");
    }

    #[test]
    fn into_a_chapter_without_scenes_it_comes_before_the_workshop() {
        let (_, target) =
            move_scene_out(SOURCE, 2, "# T\n\n## Werkstatt\n\n- x\n", 1).expect("move");
        assert_eq!(target, "# T\n\nZwei.\n\n## Werkstatt\n\n- x\n");
        let (_, only) = move_scene_out(SOURCE, 2, "## Werkstatt\n\n- x\n", 1).expect("move");
        assert_eq!(only, "Zwei.\n\n## Werkstatt\n\n- x\n");
    }

    #[test]
    fn a_workshop_heading_before_the_text_does_not_hide_the_breaks() {
        let target = "## Werkstatt\n\nHafen.\n\n***\n\nLetztes Mal.\n";
        let (_, moved) = move_scene_out(SOURCE, 2, target, 3).expect("move");
        assert_eq!(
            moved,
            "## Werkstatt\n\nHafen.\n\n***\n\nLetztes Mal.\n\n***\n\nZwei.\n"
        );
    }

    #[test]
    fn at_the_end_the_scene_comes_before_collected_footnotes() {
        let target = "Hier.[^1]\n\n---\n\nDa.\n\n[^1]: Note.\n";
        let (_, moved) = move_scene_out(SOURCE, 2, target, 3).expect("move");
        assert_eq!(
            moved,
            "Hier.[^1]\n\n---\n\nDa.\n\n---\n\nZwei.\n\n[^1]: Note.\n"
        );
    }

    #[test]
    fn a_footnote_right_above_a_break_does_not_stop_the_move() {
        let target = "Hier.[^1]\n\n[^1]: Note.\n---\n\nDa.\n";
        for (to, wanted) in [
            (1, "Zwei.\n\n---\n\nHier.[^1]\n\n[^1]: Note.\n---\n\nDa.\n"),
            (3, "Hier.[^1]\n\n[^1]: Note.\n---\n\nDa.\n\n---\n\nZwei.\n"),
        ] {
            let (rest, moved) = move_scene_out(SOURCE, 2, target, to).expect("move");
            assert_eq!(moved, wanted);
            assert!(rest.contains("Eins.\n\n---\n\nDrei."));
            // Also with the line ends of Windows.
            let crlf = |text: &str| text.replace('\n', "\r\n");
            let (_, moved) = move_scene_out(&crlf(SOURCE), 2, &crlf(target), to).expect("move");
            assert_eq!(moved.replace("\r\n", "\n"), wanted);
        }
    }

    #[test]
    fn a_footnote_taken_from_right_above_a_break_leaves_a_blank_line() {
        let source = "Eins.[^1]\n\n---\n\nZwei.\n\n[^1]: Note.\n---\n\nDrei.\n";
        let (rest, target) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.\n\n---\n\nDrei.\n");
        assert_eq!(target, "Hier.\n\n---\n\nEins.[^1]\n\n[^1]: Note.\n");
        // The line end that stays is a whole one, also as Windows writes it.
        let (rest, _) =
            move_scene_out(&source.replace('\n', "\r\n"), 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.\r\n\r\n---\r\n\r\nDrei.\r\n");
    }

    #[test]
    fn footnotes_collected_without_blank_lines_can_go_one_by_one() {
        let source = "Eins.[^1]\n\n---\n\nZwei.[^2]\n\n---\n\nDrei.[^3]\n\n[^1]: A.\n[^2]: B.\n[^3]: C.\n\nEnde.\n";
        for (from, wanted) in [
            (
                1,
                "Zwei.[^2]\n\n---\n\nDrei.[^3]\n\n[^2]: B.\n[^3]: C.\n\nEnde.\n",
            ),
            (
                2,
                "Eins.[^1]\n\n---\n\nDrei.[^3]\n\n[^1]: A.\n[^3]: C.\n\nEnde.\n",
            ),
        ] {
            let (rest, _) = move_scene_out(source, from, "Hier.\n", 2).expect("move");
            assert_eq!(rest, wanted);
        }
        // Two at once.
        let source = "Eins.[^1][^2]\n\n---\n\nZwei.\n\n[^1]: A.\n[^2]: B.\n\nEnde.\n";
        let (rest, _) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.\n\nEnde.\n");
    }

    #[test]
    fn a_footnote_taken_from_before_a_blank_line_leaves_no_second_one() {
        let source = "Eins.[^1]\n\n---\n\nZwei.\n\n[^1]: Note.\n\n---\n\nDrei.\n";
        let (rest, _) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.\n\n---\n\nDrei.\n");
    }

    #[test]
    fn an_empty_footnote_is_in_nobodys_way() {
        let target = "Hier.[^1]\n\n[^1]:\n\n---\n\nDa.\n";
        for (to, wanted) in [
            (1, "Eins.\n\n---\n\nHier.[^1]\n\n[^1]:\n\n---\n\nDa.\n"),
            (2, "Hier.[^1]\n\n[^1]:\n\n---\n\nEins.\n\n---\n\nDa.\n"),
            (3, "Hier.[^1]\n\n[^1]:\n\n---\n\nDa.\n\n---\n\nEins.\n"),
        ] {
            let moved = move_scene_out("Eins.\n\n---\n\nZwei.\n", 1, target, to).expect("move");
            assert_eq!(moved, ("Zwei.\n".to_owned(), wanted.to_owned()));
        }
        // It goes along and leaves the blank line before the workshop.
        let source = "Hier.[^1]\n\n---\n\nDa.\n\n[^1]:\n\n## Werkstatt\n\n- x\n";
        let (rest, moved) = move_scene_out(source, 1, "Dort.\n", 2).expect("move");
        assert_eq!(rest, "Da.\n\n## Werkstatt\n\n- x\n");
        assert_eq!(moved, "Dort.\n\n---\n\nHier.[^1]\n\n[^1]:\n");
    }

    #[test]
    fn an_empty_footnote_at_the_edge_of_a_scene_keeps_its_blank_lines() {
        // It stays and the workshop does not stick to it.
        let source = "Eins.[^1]\n\n---\n\nZwei.\n\n---\n\nDrei.\n\n[^1]:\n\n## Werkstatt\n\n- x\n";
        let (rest, _) = move_scene_out(source, 3, "Hier.\n", 2).expect("move");
        assert_eq!(
            rest,
            "Eins.[^1]\n\n---\n\nZwei.\n\n[^1]:\n\n## Werkstatt\n\n- x\n"
        );
        let alone =
            "Eins.[^1]\n\n---\n\n### Zwischen\n\n---\n\nDrei.\n\n[^1]:\n\n## Werkstatt\n\n- x\n";
        let (rest, _) = move_scene_out(alone, 2, "Hier.\n", 2).expect("move");
        assert_eq!(
            rest,
            "Eins.[^1]\n\n---\n\n### Zwischen\n\n[^1]:\n\n## Werkstatt\n\n- x\n"
        );
        // It goes along.
        let used = "Eins.\n\n---\n\nZwei.[^1]\n\n[^1]:\n\n## Werkstatt\n\n- x\n";
        let (rest, moved) = move_scene_out(used, 2, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Eins.\n\n## Werkstatt\n\n- x\n");
        assert_eq!(moved, "Hier.\n\n---\n\nZwei.[^1]\n\n[^1]:\n");
        // It ends the scene before the one that leaves.
        let before = "Eins.[^1]\n\n[^1]:\n\n---\n\nZwei.\n";
        let (rest, _) = move_scene_out(before, 2, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Eins.[^1]\n\n[^1]:\n");
    }

    #[test]
    fn footnotes_with_text_between_them_are_no_row() {
        let source = "A.[^1]\n\n[^1]: X.\n\n---\n\nB.[^2]\n\n[^2]: Y.\n\n---\n\nC.\n";
        let (rest, moved) = move_scene_out(source, 3, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "A.[^1]\n\n[^1]: X.\n\n---\n\nB.[^2]\n\n[^2]: Y.\n");
        assert_eq!(moved, "Hier.\n\n---\n\nC.\n");
    }

    #[test]
    fn a_footnote_between_text_and_a_break_without_blank_lines_stays_in_place() {
        let target = "Hier.[^1]\n[^1]: X.\n---\n\nDa.\n";
        let (_, moved) = move_scene_out(SOURCE, 2, target, 3).expect("move");
        assert_eq!(moved, "Hier.[^1]\n[^1]: X.\n---\n\nDa.\n\n---\n\nZwei.\n");
    }

    #[test]
    fn a_middle_footnote_of_a_row_right_below_text_leaves_no_blank_line() {
        let source = "Eins.[^2]\n\n---\n\nZwei.[^1][^3]\n[^1]: A.\n[^2]: B.\n[^3]: C.\n";
        let (rest, _) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.[^1][^3]\n[^1]: A.\n[^3]: C.\n");
    }

    #[test]
    fn a_footnote_taken_together_with_the_break_below_it_leaves_no_blank_line() {
        let source = "Eins.\n\n[^1]: Note.\n***\n\nZwei.[^1]\n\n***\n\nDrei.\n";
        let (rest, _) = move_scene_out(source, 2, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Eins.\n\n***\n\nDrei.\n");
    }

    #[test]
    fn paragraphs_around_a_footnote_that_stays_do_not_grow_together() {
        let source = "Noch.\n[^a]: Dritte.\n\nMehr.\n\n---\n\nZwei.[^a]\n";
        let (rest, moved) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "[^a]: Dritte.\n\nZwei.[^a]\n");
        assert_eq!(moved, "Hier.\n\n---\n\nNoch.\n\nMehr.\n");
    }

    #[test]
    fn a_table_behind_a_footnote_that_stays_does_not_become_part_of_it() {
        for mark in ["---", "***"] {
            for gap in ["\n", ""] {
                let source = format!(
                    "Eins.\n\n[^1]: Note.\n{mark}\n{gap}| a | b |\n|---|---|\n| 1 | 2 |\n\n{mark}\n\nZwei.[^1]\n"
                );
                let (rest, moved) = move_scene_out(&source, 1, "Hier.\n", 2).expect("move");
                assert_eq!(
                    rest,
                    format!(
                        "[^1]: Note.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n{mark}\n\nZwei.[^1]\n"
                    )
                );
                assert_eq!(moved, "Hier.\n\n---\n\nEins.\n");
            }
        }
    }

    #[test]
    fn text_right_below_an_empty_footnote_that_stays_keeps_apart() {
        let source = "Eins.[^1]\n\n---\n\nZwei.\n\n[^1]:\nMehr.\n";
        let (_, moved) = move_scene_out(source, 2, "Hier.\n", 2).expect("move");
        assert_eq!(moved, "Hier.\n\n---\n\nZwei.\n\nMehr.\n");
    }

    #[test]
    fn at_the_end_the_scene_comes_before_an_empty_footnote() {
        let target = "Hier.[^1]\n\n[^1]:\n\n## Werkstatt\n\n- x\n";
        let (_, moved) = move_scene_out("Eins.\n\n---\n\nZwei.\n", 2, target, 2).expect("move");
        assert_eq!(
            moved,
            "Hier.[^1]\n\n---\n\nZwei.\n\n[^1]:\n\n## Werkstatt\n\n- x\n"
        );
    }

    #[test]
    fn a_footnote_of_an_indented_row_leaves_no_blank_line() {
        let source = "Eins.[^2]\n\n---\n\nZwei.[^1][^3]\n\n [^1]: A.\n [^2]: B.\n [^3]: C.\n";
        let (rest, _) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.[^1][^3]\n\n [^1]: A.\n [^3]: C.\n");
        let source = "Eins.[^1]\n\n---\n\nZwei.[^2]\n\n [^1]: A.\n [^2]: B.\n";
        let (rest, _) = move_scene_out(source, 1, "Hier.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.[^2]\n\n [^2]: B.\n");
    }

    #[test]
    fn into_a_chapter_with_only_an_empty_footnote_or_break_it_leaves_no_gap() {
        let (_, moved) = move_scene_out("Eins.\n\n---\n\nZwei.\n", 2, "---\n\n", 1).expect("move");
        assert!(moved.starts_with("---\n\nZwei."), "{moved:?}");
    }

    #[test]
    fn a_footnote_name_the_other_chapter_has_gets_a_free_one() {
        let source = "Eins.\n\n---\n\nZwei.[^1] und[^Note]\n\n[^1]: Mit.\n\n[^note]: Auch.\n";
        let target =
            "Hier.[^1][^note][^3]\n\n[^1]: Schon da.\n\n[^note]: Auch da.\n\n[^3]: Drei.\n";
        let (rest, moved) = move_scene_out(source, 2, target, 2).expect("move");
        assert_eq!(rest, "Eins.\n");
        assert_eq!(
            moved,
            "Hier.[^1][^note][^3]\n\n---\n\nZwei.[^4] und[^note-2]\n\n[^4]: Mit.\n\n[^note-2]: Auch.\n\n[^1]: Schon da.\n\n[^note]: Auch da.\n\n[^3]: Drei.\n"
        );
    }

    #[test]
    fn a_scene_with_a_heading_does_not_become_the_first_of_the_rest() {
        let source = "Eins.\n\n---\n\n### Später\n\nZwei.\n";
        assert_eq!(
            move_scene_out(source, 1, TARGET, 1),
            Err(ReorderError::Scenes)
        );
    }

    #[test]
    fn an_indented_block_keeps_its_indentation_between_chapters() {
        // A scene before an indented one of the target: both keep what they had.
        let target = "Eins.\n\n---\n\n    eingerückt\n\nText.\n";
        let (rest, moved) = move_scene_out("Hier.\n\n---\n\nWeg.\n", 2, target, 2).expect("move");
        assert_eq!(rest, "Hier.\n");
        assert_eq!(
            moved,
            "Eins.\n\n---\n\nWeg.\n\n---\n\n    eingerückt\n\nText.\n"
        );

        // An indented scene goes into another chapter with its indentation.
        let source = "Hier.\n\n---\n\n    eingerückt\n\nText.\n\n---\n\nDanach.\n";
        let (rest, moved) = move_scene_out(source, 2, "Eins.\n", 2).expect("move");
        assert_eq!(rest, "Hier.\n\n---\n\nDanach.\n");
        assert_eq!(moved, "Eins.\n\n---\n\n    eingerückt\n\nText.\n");
        // As the first scene its block would join the head of the chapter.
        assert_eq!(
            move_scene_out(source, 2, "Eins.\n", 1),
            Err(ReorderError::Scenes)
        );

        // The first scene goes, the next one keeps a small indentation, also with CRLF.
        let (rest, _) = move_scene_out("Eins.\n\n---\n\n  Zwei.\n\n---\n\nDrei.\n", 1, "A.\n", 2)
            .expect("move");
        assert_eq!(rest, "  Zwei.\n\n---\n\nDrei.\n");
        let (rest, _) = move_scene_out(
            "Eins.\r\n\r\n---\r\n\r\n  <!-- ort: W -->\r\nZwei.\r\n",
            1,
            "A.\n",
            2,
        )
        .expect("move");
        assert_eq!(rest, "  <!-- ort: W -->\r\nZwei.\r\n");

        // A first scene indented by a few blanks takes them along.
        let (rest, moved) =
            move_scene_out("  Eins.\n\n---\n\nZwei.\n", 1, "A.\n", 2).expect("move");
        assert_eq!(rest, "Zwei.\n");
        assert_eq!(moved, "A.\n\n---\n\n  Eins.\n");

        // Indented with a tab.
        let source = "Hier.\n\n---\n\n\teingerückt\n\nText.\n";
        let (rest, moved) = move_scene_out(source, 2, "Eins.\n", 2).expect("move");
        assert_eq!(rest, "Hier.\n");
        assert_eq!(moved, "Eins.\n\n---\n\n\teingerückt\n\nText.\n");

        // Before the first paragraph an indented block belongs to the head of the chapter
        // and stays there.
        let (rest, moved) =
            move_scene_out("\teingerückt\n\nText.\n\n---\n\nZwei.\n", 1, "Eins.\n", 2)
                .expect("move");
        assert_eq!(rest, "\teingerückt\n\nZwei.\n");
        assert_eq!(moved, "Eins.\n\n---\n\nText.\n");
    }

    /// Chapters built from pieces that stand close to each other in every way; the same
    /// ones on every run.
    struct Pieces(u64);

    impl Pieces {
        fn below(&mut self, n: usize) -> usize {
            // xorshift64
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 >> 33).expect("fits") % n
        }

        fn chapter(&mut self) -> String {
            const PIECES: [&str; 27] = [
                "Text.",
                "Mehr Text.[^1]",
                "Noch einer.[^2] und[^1]",
                "Wort[^a]",
                "[^1]: Note.",
                "[^2]: Zweite.",
                "[^a]: Dritte[^1].",
                "[^A]: Doppelt.",
                "[^1]:",
                "[^1]: Note\n    mit zweitem Absatz.",
                "[^2]:\n    - Liste",
                "---",
                "---",
                "---",
                "***",
                "- - -",
                "===",
                "# Titel",
                "### Zwischen",
                "## Werkstatt",
                "<!-- Notiz -->",
                "<!-- ort: Hafen; datum: 1488-04-02 -->",
                "<!-- offen",
                "- Punkt[^2]",
                "> Zitat[^1]",
                "```\n---\n[^1]: Code\n```",
                "    eingerückt",
            ];
            const GAPS: [&str; 6] = ["\n", "\n", "\n\n", "\n\n", "\n\n\n", "\n \n"];
            let mut text = String::new();
            for _ in 0..=self.below(11) {
                text.push_str(PIECES[self.below(PIECES.len())]);
                text.push_str(GAPS[self.below(GAPS.len())]);
            }
            if self.below(8) == 0 {
                text = text.replace('\n', "\r\n");
            }
            text
        }
    }

    #[test]
    fn scenes_of_built_chapters_move_or_are_refused_without_a_panic() {
        let mut pieces = Pieces(0x777);
        // Text between two blocks may go, but never so that they grow together.
        let texts = |text: &str| {
            let count =
                |is: fn(&BlockKind) -> bool| blocks(text).iter().filter(|b| is(&b.kind)).count();
            [
                count(|kind| matches!(kind, BlockKind::Paragraph { .. })),
                count(|kind| matches!(kind, BlockKind::Heading { .. })),
            ]
        };
        let sum = |a: &str, b: &str| {
            let (a, b) = (texts(a), texts(b));
            [a[0] + b[0], a[1] + b[1]]
        };
        let (mut moved, mut refused) = (0, 0);
        let mut count = |result: Result<(), ReorderError>| match result {
            Ok(()) => moved += 1,
            Err(_) => refused += 1,
        };
        for _ in 0..10_000 {
            let (source, target) = (pieces.chapter(), pieces.chapter());
            let scenes = |text: &str| u32::try_from(scene_bodies(text).len()).expect("few");
            for from in 1..=scenes(&source) {
                for to in 1..=scenes(&target) + 1 {
                    let moved = move_scene_out(&source, from, &target, to);
                    if let Ok((new_source, new_target)) = &moved {
                        assert_eq!(
                            sum(new_source, new_target),
                            sum(&source, &target),
                            "{source:?} {from} {target:?} {to}"
                        );
                    }
                    count(moved.map(drop));
                }
                for to in 1..=scenes(&source) {
                    let moved = move_scene_in(&source, from, to);
                    if let Ok(new_source) = &moved {
                        assert_eq!(texts(new_source), texts(&source), "{source:?} {from} {to}");
                    }
                    count(moved.map(drop));
                }
            }
        }
        // Both ways out are taken often, else the pieces no longer say anything.
        assert!(moved > 500 && refused > 500, "{moved} moved, {refused} not");
    }
}
