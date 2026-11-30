//! Keeping the suggestions of a document in a file of their own.
//!
//! The file is JSON with the hash of the text it was saved against. Loaded
//! against the same text, every block keeps its range; against a changed
//! text, every block is searched again as after an edit. Where the file
//! lives is up to the caller (`docs/konzept.md`, section Ablage).

use std::collections::HashSet;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Block, BlockId, Entry, Origin, SuggestError, SuggestionId, Suggestions, anchor};

/// Version of the file format.
pub const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    format: u32,
    text_hash: String,
    next_id: u64,
    suggestions: Vec<StoredSuggestion>,
}

#[derive(Serialize, Deserialize)]
struct StoredSuggestion {
    id: u64,
    origin: Origin,
    /// Unix seconds.
    created: u64,
    blocks: Vec<StoredBlock>,
}

#[derive(Serialize, Deserialize)]
struct StoredBlock {
    id: u64,
    /// Bytes in the text the file was saved against.
    range: Range<usize>,
    old: String,
    new: String,
    stale: bool,
    before: String,
    after: String,
}

fn io_error(error: impl std::fmt::Display) -> SuggestError {
    SuggestError::Io(error.to_string())
}

impl Suggestions {
    /// Writes the suggestions to `path`, replacing the file in one go.
    /// Streaming suggestions are left out, a run does not go on after a
    /// restart. Without suggestions the file is removed. The folder has to
    /// exist.
    pub fn save(&self, path: &Path) -> Result<(), SuggestError> {
        let suggestions: Vec<StoredSuggestion> = self
            .entries
            .iter()
            .filter(|e| !e.streaming)
            .map(|e| StoredSuggestion {
                id: e.id.0,
                origin: e.origin.clone(),
                created: e.created,
                blocks: self
                    .blocks
                    .iter()
                    .filter(|b| b.suggestion == e.id)
                    .map(|b| StoredBlock {
                        id: b.id.0,
                        range: b.range.clone(),
                        old: b.old.clone(),
                        new: b.new.clone(),
                        stale: b.stale,
                        before: b.before.clone(),
                        after: b.after.clone(),
                    })
                    .collect(),
            })
            .collect();
        if suggestions.is_empty() {
            return match std::fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error(error)),
                _ => Ok(()),
            };
        }
        let file = File {
            format: FORMAT,
            text_hash: crate::text_hash(&self.text),
            next_id: self.next_id,
            suggestions,
        };
        let json = serde_json::to_vec_pretty(&file).map_err(io_error)?;
        let folder = match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        let mut temp = tempfile::NamedTempFile::new_in(folder).map_err(io_error)?;
        temp.write_all(&json).map_err(io_error)?;
        temp.as_file().sync_all().map_err(io_error)?;
        temp.persist(path).map_err(|e| io_error(e.error))?;
        Ok(())
    }

    /// Reads the suggestions in `path` over `text`. A missing file means no
    /// suggestions. A file that cannot be read as suggestions stays where it
    /// is and gives [`SuggestError::Corrupt`].
    pub fn load(path: &Path, text: impl Into<String>) -> Result<Self, SuggestError> {
        let text = text.into();
        let json = match std::fs::read(path) {
            Ok(json) => json,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self::new(text));
            }
            Err(error) => return Err(io_error(error)),
        };
        let file: File =
            serde_json::from_slice(&json).map_err(|e| SuggestError::Corrupt(e.to_string()))?;
        if file.format != FORMAT {
            return Err(SuggestError::Corrupt(format!(
                "Format {} ist unbekannt",
                file.format
            )));
        }
        let same = file.text_hash == crate::text_hash(&text);

        let mut ids = HashSet::new();
        let mut max_id = 0;
        let mut entries = Vec::new();
        let mut blocks: Vec<Block> = Vec::new();
        let mut reopened = Vec::new();
        for stored in file.suggestions {
            if !ids.insert(stored.id) {
                return Err(duplicate(stored.id));
            }
            max_id = max_id.max(stored.id);
            let suggestion = SuggestionId(stored.id);
            for b in stored.blocks {
                if !ids.insert(b.id) {
                    return Err(duplicate(b.id));
                }
                max_id = max_id.max(b.id);
                let free = |r: &Range<usize>| {
                    blocks
                        .iter()
                        .filter(|o| !o.stale)
                        .all(|o| !crate::overlaps(&o.range, r))
                };
                let kept = (same && !b.stale && text.get(b.range.clone()) == Some(b.old.as_str()))
                    .then(|| b.range.clone())
                    .filter(free);
                // A stale block opens only where its old text is back with
                // its context, as in `update_text`.
                let found = kept.or_else(|| {
                    let fallback = if b.stale {
                        anchor::Fallback::At(clamp(&text, &b.range))
                    } else {
                        anchor::Fallback::Anywhere
                    };
                    anchor::find(&text, &b.before, &b.old, &b.after, &fallback).filter(free)
                });
                let stale = found.is_none();
                if b.stale && !stale {
                    reopened.push(BlockId(b.id));
                }
                let range = found.unwrap_or_else(|| clamp(&text, &b.range));
                blocks.push(Block {
                    id: BlockId(b.id),
                    suggestion,
                    range,
                    old: b.old,
                    new: b.new,
                    stale,
                    before: b.before,
                    after: b.after,
                });
            }
            entries.push(Entry {
                id: suggestion,
                origin: stored.origin,
                created: stored.created,
                streaming: false,
            });
        }

        let mut suggestions = Self {
            text,
            next_id: file.next_id.max(max_id.saturating_add(1)),
            entries,
            blocks,
        };
        suggestions.drop_empty();
        suggestions.settle(reopened);
        suggestions.refresh_context();
        Ok(suggestions)
    }
}

fn duplicate(id: u64) -> SuggestError {
    SuggestError::Corrupt(format!("ID {id} kommt doppelt vor"))
}

/// `range` cut to `text` and its char boundaries.
fn clamp(text: &str, range: &Range<usize>) -> Range<usize> {
    let floor = |mut at: usize| {
        at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let start = floor(range.start);
    start..floor(range.end).max(start)
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)]
mod tests {
    use super::*;
    use crate::BlockState;

    fn origin() -> Origin {
        Origin::Agent {
            name: "Lektor".into(),
        }
    }

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().expect("temp dir")
    }

    #[test]
    fn missing_file_gives_no_suggestions() {
        let dir = folder();
        let s = Suggestions::load(&dir.path().join("fehlt.json"), "Text").expect("load");
        assert!(s.blocks().is_empty());
        assert_eq!(s.text(), "Text");
    }

    #[test]
    fn same_text_keeps_every_block_and_origin() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let text = "Eins.\nZwei.\nDrei.\n";
        let mut s = Suggestions::new(text);
        s.add(
            0..5,
            "Uno.",
            Origin::Prompt {
                instruction: "Italienisch".into(),
            },
        )
        .expect("add");
        s.add(
            12..17,
            "Tres.",
            Origin::Action {
                name: "Übersetzen".into(),
            },
        )
        .expect("add");
        s.save(&path).expect("save");

        let loaded = Suggestions::load(&path, text).expect("load");
        assert_eq!(loaded.blocks(), s.blocks());
        let origins: Vec<Origin> = loaded.blocks().into_iter().map(|b| b.origin).collect();
        assert_eq!(
            origins,
            [
                Origin::Prompt {
                    instruction: "Italienisch".into()
                },
                Origin::Action {
                    name: "Übersetzen".into()
                }
            ]
        );
    }

    #[test]
    fn ids_go_on_after_loading() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let mut s = Suggestions::new("a b c");
        s.add(0..1, "A", origin()).expect("add");
        s.save(&path).expect("save");
        let mut loaded = Suggestions::load(&path, "a b c").expect("load");
        let id = loaded.add(4..5, "C", origin()).expect("add");
        let known: Vec<u64> = s
            .blocks()
            .iter()
            .flat_map(|b| [b.id.0, b.suggestion.0])
            .collect();
        assert!(!known.contains(&id.0));
    }

    #[test]
    fn changed_text_places_blocks_again_or_marks_them_stale() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let text = "Der Hund bellt.\nDie Katze schläft.\n";
        let mut s = Suggestions::new(text);
        s.add(0..15, "Der Hund schweigt.", origin()).expect("add");
        s.add(16..34, "Die Katze döst.", origin()).expect("add");
        s.save(&path).expect("save");

        let changed = "Vorweg.\nDer Hund bellt.\nDie Katze schlief.\n";
        let loaded = Suggestions::load(&path, changed).expect("load");
        let blocks = loaded.blocks();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].state, BlockState::Open);
        assert_eq!(blocks[0].range, 8..23);
        assert_eq!(blocks[1].state, BlockState::Stale);
    }

    #[test]
    fn stale_block_from_the_file_opens_when_its_text_is_back() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let mut s = Suggestions::new("alt und gut");
        s.add(0..3, "neu", origin()).expect("add");
        s.update_text("aXlt und gut");
        assert_eq!(s.blocks()[0].state, BlockState::Stale);
        s.save(&path).expect("save");

        let loaded = Suggestions::load(&path, "aXlt und gut").expect("load");
        assert_eq!(loaded.blocks()[0].state, BlockState::Stale);
        let loaded = Suggestions::load(&path, "alt und gut").expect("load");
        assert_eq!(loaded.blocks()[0].state, BlockState::Open);
        assert_eq!(loaded.blocks()[0].range, 0..3);
    }

    #[test]
    fn streaming_suggestions_are_left_out() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let mut s = Suggestions::new("eins zwei");
        s.add(0..4, "one", origin()).expect("add");
        let running = s.begin(5..9, origin()).expect("begin");
        s.append(running, "two").expect("append");
        s.save(&path).expect("save");

        let loaded = Suggestions::load(&path, "eins zwei").expect("load");
        assert_eq!(loaded.blocks().len(), 1);
        assert_eq!(loaded.blocks()[0].new, "one");
    }

    #[test]
    fn no_suggestions_remove_the_file() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let mut s = Suggestions::new("eins");
        s.add(0..4, "one", origin()).expect("add");
        s.save(&path).expect("save");
        assert!(path.exists());
        s.reject_all();
        s.save(&path).expect("save");
        assert!(!path.exists());
        s.save(&path).expect("save without file");
    }

    #[test]
    fn missing_folder_is_an_io_error() {
        let dir = folder();
        let path = dir.path().join("fehlt").join("s.json");
        let mut s = Suggestions::new("eins");
        s.add(0..4, "one", origin()).expect("add");
        assert!(matches!(s.save(&path), Err(SuggestError::Io(_))));
        assert!(!dir.path().join("fehlt").exists());
    }

    #[test]
    fn broken_json_is_corrupt_and_stays() {
        let dir = folder();
        let path = dir.path().join("s.json");
        std::fs::write(&path, "{ kaputt").expect("write");
        assert!(matches!(
            Suggestions::load(&path, "x"),
            Err(SuggestError::Corrupt(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "{ kaputt");
    }

    #[test]
    fn unknown_format_is_corrupt() {
        let dir = folder();
        let path = dir.path().join("s.json");
        std::fs::write(
            &path,
            r#"{"format":2,"text_hash":"","next_id":1,"suggestions":[]}"#,
        )
        .expect("write");
        assert!(matches!(
            Suggestions::load(&path, "x"),
            Err(SuggestError::Corrupt(_))
        ));
        assert!(path.exists());
    }

    #[test]
    fn duplicate_ids_are_corrupt() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let block = r#"{"id":1,"range":{"start":0,"end":1},"old":"x","new":"y","stale":false,"before":"","after":""}"#;
        std::fs::write(
            &path,
            format!(
                r#"{{"format":1,"text_hash":"","next_id":2,"suggestions":[{{"id":1,"origin":{{"kind":"agent","name":"a"}},"created":0,"blocks":[{block}]}}]}}"#
            ),
        )
        .expect("write");
        assert!(matches!(
            Suggestions::load(&path, "x"),
            Err(SuggestError::Corrupt(_))
        ));
    }

    #[test]
    fn origin_and_time_are_in_the_file() {
        let dir = folder();
        let path = dir.path().join("s.json");
        let mut s = Suggestions::new("eins");
        s.add(
            0..4,
            "one",
            Origin::Prompt {
                instruction: "Englisch".into(),
            },
        )
        .expect("add");
        s.save(&path).expect("save");
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
        let stored = &json["suggestions"][0];
        assert_eq!(json["format"], 1);
        assert_eq!(json["text_hash"], crate::text_hash("eins"));
        assert_eq!(stored["origin"]["kind"], "prompt");
        assert_eq!(stored["origin"]["instruction"], "Englisch");
        assert!(
            stored["created"]
                .as_u64()
                .is_some_and(|t| t > 1_700_000_000)
        );
    }

    #[test]
    fn markdown_file_stays_byte_for_byte() {
        let dir = folder();
        let markdown = dir.path().join("notiz.md");
        let bytes = "# Titel\r\n\r\nText mit Ümlaut und 😀.\r\n".as_bytes();
        std::fs::write(&markdown, bytes).expect("write");
        let text = std::fs::read_to_string(&markdown)
            .expect("read")
            .replace("\r\n", "\n");

        let path = dir.path().join("vorschlaege.json");
        let mut s = Suggestions::new(text.clone());
        s.add(9..13, "Inhalt", origin()).expect("add");
        s.save(&path).expect("save");
        let mut loaded = Suggestions::load(&path, text).expect("load");
        let applied = loaded.accept_all();
        assert!(applied.text.contains("Inhalt mit Ümlaut"));
        loaded.save(&path).expect("save");

        assert_eq!(std::fs::read(&markdown).expect("read"), bytes);
    }

    #[test]
    fn clamp_keeps_char_boundaries() {
        assert_eq!(clamp("aä", &(2..9)), 1..3);
        assert_eq!(clamp("ab", &(5..1)), 2..2);
    }
}
