//! Find and replace over the Markdown files of the workspace.
//!
//! First [`Workspace::preview_replace`] lists every place with its new
//! text and changes nothing. Then [`Workspace::replace`] changes only the
//! places chosen from that preview, and only in files that are still as
//! they were at the preview. The text of each file before replacing is
//! kept in memory until the workspace is dropped, so
//! [`Workspace::undo_replace`] takes back one file in one step.
//!
//! A pattern matches within one line, never across lines. The regular
//! expressions are those of the `regex` crate: groups, named groups and
//! classes, but no look-around and no back references, so a search never
//! hangs on large files.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use regex::{Captures, Regex, RegexBuilder};
use writer_core::{Document, DocumentError};

use crate::Workspace;
use crate::search::{BOM, MAX_FILE_SIZE, in_parallel, utf16_len};

/// A find and replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceQuery {
    /// What to find: a regular expression with `regex`, otherwise taken
    /// literally.
    pub pattern: String,
    /// `true`: `pattern` is a regular expression and `replacement` may
    /// use its groups (`$1`, `${name}`, `$$` for a dollar sign). Note
    /// that `$1a` means the group `1a`: `${1}a` puts an `a` after group 1.
    pub regex: bool,
    /// `false` (the usual case): upper and lower case are the same.
    pub case_sensitive: bool,
    /// The new text; without `regex` taken literally.
    pub replacement: String,
    /// Most places in the preview.
    pub limit: usize,
}

/// One place to replace, as shown in the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceHit {
    /// Number of the place within its file, from 0 in the order of the
    /// text; [`ReplaceSelection::hits`] refers to it.
    pub index: usize,
    /// Line number, from 1.
    pub line: usize,
    /// The whole line, without line ending.
    pub line_text: String,
    /// Start of the place within `line_text`, in UTF-16 code units.
    pub start: usize,
    /// End of the place within `line_text` (exclusive), in UTF-16 code units.
    pub end: usize,
    /// The text that takes its place, groups filled in.
    pub replacement: String,
}

/// The places of one file in the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReplacePreview {
    /// Path relative to the root.
    pub path: PathBuf,
    /// Hash of the file as read for the preview; [`Workspace::replace`]
    /// leaves the file alone if it no longer matches.
    pub content_hash: u64,
    /// Places in the order of the text.
    pub hits: Vec<ReplaceHit>,
}

/// Result of [`Workspace::preview_replace`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplacePreview {
    /// Files with at least one place, sorted by path, at most `limit`
    /// places in all.
    pub files: Vec<FileReplacePreview>,
    /// `true` if there were more places than `limit`. The places left
    /// out are not shown and so never replaced.
    pub truncated: bool,
    /// Markdown files not read: unreadable, not UTF-8, over 32 MiB or
    /// lost to an internal error. Exact only if `truncated` is `false`.
    pub skipped_files: usize,
    /// [`ReplaceQuery::fingerprint`] of the query of this preview.
    pub query_hash: u64,
}

/// The places of one file to replace, taken from the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceSelection {
    /// Path relative to the root, as in [`FileReplacePreview::path`].
    pub path: PathBuf,
    /// [`FileReplacePreview::content_hash`] of the preview.
    pub content_hash: u64,
    /// [`ReplacePreview::query_hash`] of the preview; [`Workspace::replace`]
    /// leaves the file alone if its query differs.
    pub query_hash: u64,
    /// [`ReplaceHit::index`] of the places to replace.
    pub hits: Vec<usize>,
}

/// What happened to one file in [`Workspace::replace`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceOutcome {
    /// Path relative to the root, as in the selection.
    pub path: PathBuf,
    /// Number of places replaced, or why the file was left alone.
    pub result: Result<usize, ReplaceError>,
}

/// Error of find and replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceError {
    /// The pattern is no valid regular expression; the message of the
    /// `regex` crate says why.
    Pattern(String),
    /// The path is no Markdown file of the workspace.
    NotInWorkspace,
    /// The file changed since the preview; it was left alone.
    ChangedSincePreview,
    /// The query differs from the one of the preview (pattern,
    /// replacement or options); the file was left alone.
    QueryChanged,
    /// There is no replacing to take back for this file.
    NothingToUndo,
    /// The file changed from outside since it was replaced; it was left
    /// alone.
    ChangedOnDisk,
    /// The file could not be read or written.
    Document(String),
}

impl fmt::Display for ReplaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pattern(message) => {
                write!(f, "Der reguläre Ausdruck ist ungültig: {message}")
            }
            Self::NotInWorkspace => {
                f.write_str("Die Datei ist keine Markdown-Datei des Arbeitsbereichs.")
            }
            Self::ChangedSincePreview => {
                f.write_str("Die Datei wurde seit der Vorschau geändert und bleibt unverändert.")
            }
            Self::QueryChanged => f.write_str(
                "Suchmuster, Ersatz oder Optionen wurden seit der Vorschau geändert, die Datei bleibt unverändert.",
            ),
            Self::NothingToUndo => {
                f.write_str("Für diese Datei gibt es kein Ersetzen zum Zurücknehmen.")
            }
            Self::ChangedOnDisk => {
                f.write_str("Die Datei wurde inzwischen von außen geändert und bleibt unverändert.")
            }
            Self::Document(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReplaceError {}

/// The text of a file before replacing, kept for [`Workspace::undo_replace`].
#[derive(Debug)]
pub(crate) struct UndoEntry {
    /// The document as saved by the replacing; saving through it notices
    /// a change from outside since then.
    document: Document,
    /// Its text before replacing, with `\n`.
    text: String,
}

/// A compiled [`ReplaceQuery`].
struct Matcher<'q> {
    regex: Regex,
    /// Fill in groups (`regex: true`) or take `replacement` literally.
    expand: bool,
    replacement: &'q str,
}

/// One place found by [`Matcher::each`].
struct Found<'t, 'c> {
    /// Line index, from 0.
    line: usize,
    line_text: &'t str,
    /// Byte offset of `line_text` within the whole text.
    line_offset: usize,
    captures: &'c Captures<'t>,
}

impl<'q> Matcher<'q> {
    /// `None` for an empty pattern, which finds nothing.
    fn new(query: &'q ReplaceQuery) -> Result<Option<Self>, ReplaceError> {
        if query.pattern.is_empty() {
            return Ok(None);
        }
        let source = if query.regex {
            query.pattern.clone()
        } else {
            regex::escape(&query.pattern)
        };
        let regex = RegexBuilder::new(&source)
            .case_insensitive(!query.case_sensitive)
            .build()
            .map_err(|e| ReplaceError::Pattern(e.to_string()))?;
        Ok(Some(Self {
            regex,
            expand: query.regex,
            replacement: &query.replacement,
        }))
    }

    fn replacement(&self, captures: &Captures<'_>) -> String {
        if self.expand {
            let mut text = String::new();
            captures.expand(self.replacement, &mut text);
            text
        } else {
            self.replacement.to_owned()
        }
    }

    /// Calls `found` for every place in `text` (with `\n`), line by line
    /// in order, until it returns `false`. Empty places count, e.g. for `^`.
    /// A final line ending ends the last line and starts none: `^` and `$`
    /// add nothing behind it.
    fn each<'t>(&self, text: &'t str, mut found: impl FnMut(Found<'t, '_>) -> bool) {
        let body = text.strip_suffix('\n').unwrap_or(text);
        let mut line_offset = 0;
        for (line, line_text) in body.split('\n').enumerate() {
            for captures in self.regex.captures_iter(line_text) {
                let place = Found {
                    line,
                    line_text,
                    line_offset,
                    captures: &captures,
                };
                if !found(place) {
                    return;
                }
            }
            line_offset += line_text.len() + 1;
        }
    }

    /// The places of `text`, at most `cap`.
    fn hits(&self, text: &str, cap: usize) -> Vec<ReplaceHit> {
        let mut hits: Vec<ReplaceHit> = Vec::new();
        // Position of the last place in bytes and UTF-16 units, so a long
        // line is not counted from its start for every place.
        let mut last = (usize::MAX, 0, 0);
        self.each(text, |place| {
            if hits.len() >= cap {
                return false;
            }
            let Some(whole) = place.captures.get(0) else {
                return true;
            };
            let (last_byte, last_utf16) = if last.0 == place.line {
                (last.1, last.2)
            } else {
                (0, 0)
            };
            let start = last_utf16 + utf16_len(&place.line_text[last_byte..whole.start()]);
            let end = start + utf16_len(whole.as_str());
            last = (place.line, whole.end(), end);
            hits.push(ReplaceHit {
                index: hits.len(),
                line: place.line + 1,
                line_text: place.line_text.to_owned(),
                start,
                end,
                replacement: self.replacement(place.captures),
            });
            true
        });
        hits
    }

    /// Replaces the places numbered `selected` in `text`.
    fn apply(&self, text: &str, selected: &HashSet<usize>) -> (String, usize) {
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        let mut index = 0;
        let mut count = 0;
        self.each(text, |place| {
            if selected.contains(&index)
                && let Some(whole) = place.captures.get(0)
            {
                let start = place.line_offset + whole.start();
                out.push_str(&text[copied..start]);
                out.push_str(&self.replacement(place.captures));
                copied = place.line_offset + whole.end();
                count += 1;
            }
            index += 1;
            true
        });
        out.push_str(&text[copied..]);
        (out, count)
    }
}

impl ReplaceQuery {
    /// Fingerprint of everything that decides the places and their new
    /// text: pattern, replacement, `regex` and `case_sensitive`, not
    /// `limit`. Ties a [`ReplaceSelection`] to the query of its preview.
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.pattern.hash(&mut hasher);
        self.replacement.hash(&mut hasher);
        self.regex.hash(&mut hasher);
        self.case_sensitive.hash(&mut hasher);
        hasher.finish()
    }

    /// Replaces the places numbered `hits` (as in [`ReplaceHit::index`])
    /// in `text` and returns the new text with the number of places
    /// replaced. `text` uses `\n` as line ending, like the text of an
    /// open document; numbers without a place are ignored.
    ///
    /// # Errors
    ///
    /// [`ReplaceError::Pattern`] if the pattern is invalid.
    pub fn apply(&self, text: &str, hits: &[usize]) -> Result<(String, usize), ReplaceError> {
        match Matcher::new(self)? {
            Some(matcher) => Ok(matcher.apply(text, &hits.iter().copied().collect())),
            None => Ok((text.to_owned(), 0)),
        }
    }
}

impl Workspace {
    /// Lists every place of `query` in the Markdown files with its new
    /// text, without changing a file.
    ///
    /// Files are read like the full-text search does: UTF-8 up to
    /// 32 MiB, others count in `skipped_files`. An empty pattern gives an
    /// empty preview.
    ///
    /// # Errors
    ///
    /// [`ReplaceError::Pattern`] if the pattern is invalid.
    pub fn preview_replace(&self, query: &ReplaceQuery) -> Result<ReplacePreview, ReplaceError> {
        let Some(matcher) = Matcher::new(query)? else {
            return Ok(ReplacePreview::default());
        };
        let files = self.markdown_files();
        // As in the search: a chunk can add at most its own first
        // `limit + 1` places to the overall first `limit + 1`.
        let cap = query.limit.saturating_add(1);
        let root = self.root();
        let parts = in_parallel(&files, |chunk| preview_files(root, chunk, &matcher, cap));

        let mut found = Vec::new();
        let mut preview = ReplacePreview {
            query_hash: query.fingerprint(),
            ..ReplacePreview::default()
        };
        for (files, skipped) in parts {
            found.extend(files);
            preview.skipped_files += skipped;
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        let mut room = query.limit;
        for mut file in found {
            if room == 0 {
                preview.truncated = true;
                break;
            }
            if file.hits.len() > room {
                file.hits.truncate(room);
                preview.truncated = true;
            }
            room -= file.hits.len();
            preview.files.push(file);
        }
        Ok(preview)
    }

    /// Replaces the chosen places of a preview made with the same
    /// `query`, file by file in the order of `selections`.
    ///
    /// A file that changed since the preview is left alone and reported
    /// as [`ReplaceError::ChangedSincePreview`], a selection from a
    /// preview with another query as [`ReplaceError::QueryChanged`]. A selection without
    /// places writes nothing, and so does one whose new text equals the
    /// old (the number of places is reported all the same, but there is
    /// nothing to take back). The text before replacing is kept for
    /// [`Workspace::undo_replace`], replacing an older one of that file.
    /// An empty pattern gives an empty list.
    ///
    /// # Errors
    ///
    /// [`ReplaceError::Pattern`] if the pattern is invalid; everything
    /// else is reported per file in [`ReplaceOutcome::result`].
    pub fn replace(
        &self,
        query: &ReplaceQuery,
        selections: &[ReplaceSelection],
    ) -> Result<Vec<ReplaceOutcome>, ReplaceError> {
        let Some(matcher) = Matcher::new(query)? else {
            return Ok(Vec::new());
        };
        let files: HashSet<PathBuf> = self.markdown_files().into_iter().collect();
        let query_hash = query.fingerprint();
        Ok(selections
            .iter()
            .map(|selection| ReplaceOutcome {
                path: selection.path.clone(),
                result: if selection.query_hash == query_hash {
                    self.replace_file(&matcher, &files, selection)
                } else {
                    Err(ReplaceError::QueryChanged)
                },
            })
            .collect())
    }

    fn replace_file(
        &self,
        matcher: &Matcher<'_>,
        files: &HashSet<PathBuf>,
        selection: &ReplaceSelection,
    ) -> Result<usize, ReplaceError> {
        if !files.contains(&selection.path) {
            return Err(ReplaceError::NotInWorkspace);
        }
        if selection.hits.is_empty() {
            return Ok(0);
        }
        let path = self.root().join(&selection.path);
        // Open first, then compare: a change between the two makes the
        // hash differ or lets the save below notice it.
        let document = Document::open(&path).map_err(document_error)?;
        let bytes =
            fs::read(&path).map_err(|e| document_error(DocumentError::Read(e.to_string())))?;
        if hash(&bytes) != selection.content_hash {
            return Err(ReplaceError::ChangedSincePreview);
        }
        let old = document.text();
        let (new, count) = matcher.apply(&old, &selection.hits.iter().copied().collect());
        if new == old {
            return Ok(count);
        }
        document.save(&new, false).map_err(document_error)?;
        self.undo().insert(
            selection.path.clone(),
            UndoEntry {
                document,
                text: old,
            },
        );
        Ok(count)
    }

    /// Takes back the last replacing in `path` (relative to the root):
    /// the file gets its text from before, in its encoding, byte order
    /// mark and line ending. A file whose line endings were mixed keeps
    /// the one line ending the replacing gave it.
    ///
    /// # Errors
    ///
    /// [`ReplaceError::NothingToUndo`] if there is nothing to take back,
    /// [`ReplaceError::ChangedOnDisk`] if the file changed since the
    /// replacing (it stays as it is, and there is nothing to take back
    /// any more), [`ReplaceError::Document`] if writing fails (it can be
    /// tried again).
    pub fn undo_replace(&self, path: &Path) -> Result<(), ReplaceError> {
        let entry = self
            .undo()
            .remove(path)
            .ok_or(ReplaceError::NothingToUndo)?;
        // Write without holding the lock.
        match entry.document.save(&entry.text, false) {
            Ok(()) => Ok(()),
            Err(DocumentError::ChangedOnDisk) => Err(ReplaceError::ChangedOnDisk),
            Err(e) => {
                // Keep a newer replacing made meanwhile.
                self.undo().entry(path.to_path_buf()).or_insert(entry);
                Err(document_error(e))
            }
        }
    }

    /// Files whose last replacing can be taken back, relative to the
    /// root and sorted.
    #[must_use]
    pub fn undoable_replacements(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.undo().keys().cloned().collect();
        paths.sort();
        paths
    }
}

/// Previews `files` in order and stops after `cap` places.
fn preview_files(
    root: &Path,
    files: &[PathBuf],
    matcher: &Matcher<'_>,
    cap: usize,
) -> (Vec<FileReplacePreview>, usize) {
    let mut found = Vec::new();
    let mut count = 0;
    let mut skipped = 0;
    for rel in files {
        if count >= cap {
            break;
        }
        let Some((content_hash, text)) = read_file(&root.join(rel)) else {
            skipped += 1;
            continue;
        };
        let hits = matcher.hits(&text, cap - count);
        if hits.is_empty() {
            continue;
        }
        count += hits.len();
        found.push(FileReplacePreview {
            path: rel.clone(),
            content_hash,
            hits,
        });
    }
    (found, skipped)
}

/// Reads a file as UTF-8 and returns the hash of its bytes with the text
/// as [`Document::text`] gives it: without BOM, `\r\n` and `\r` as `\n`.
/// `None` if unreadable, too large or not UTF-8.
pub(crate) fn read_file(path: &Path) -> Option<(u64, String)> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE_SIZE {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let content_hash = hash(&bytes);
    let body = bytes.strip_prefix(BOM).unwrap_or(&bytes);
    let text = std::str::from_utf8(body).ok()?;
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    };
    Some((content_hash, text))
}

pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

fn document_error(error: DocumentError) -> ReplaceError {
    match error {
        DocumentError::ChangedOnDisk => ReplaceError::ChangedOnDisk,
        other => ReplaceError::Document(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn query(pattern: &str, replacement: &str) -> ReplaceQuery {
        ReplaceQuery {
            pattern: pattern.to_owned(),
            regex: true,
            case_sensitive: false,
            replacement: replacement.to_owned(),
            limit: 100,
        }
    }

    fn literal(pattern: &str, replacement: &str) -> ReplaceQuery {
        ReplaceQuery {
            regex: false,
            ..query(pattern, replacement)
        }
    }

    /// Selects every place of the preview.
    fn select_all(preview: &ReplacePreview) -> Vec<ReplaceSelection> {
        preview
            .files
            .iter()
            .map(|file| ReplaceSelection {
                path: file.path.clone(),
                content_hash: file.content_hash,
                query_hash: preview.query_hash,
                hits: file.hits.iter().map(|hit| hit.index).collect(),
            })
            .collect()
    }

    /// Previews `query` and replaces every place.
    fn replace_all(ws: &Workspace, query: &ReplaceQuery) -> Vec<ReplaceOutcome> {
        let preview = ws.preview_replace(query).expect("preview");
        ws.replace(query, &select_all(&preview)).expect("replace")
    }

    fn read(dir: &TempDir, rel: &str) -> Vec<u8> {
        fs::read(dir.path().join(rel)).expect("read")
    }

    fn read_str(dir: &TempDir, rel: &str) -> String {
        String::from_utf8(read(dir, rel)).expect("utf-8")
    }

    #[test]
    fn groups_swap_words_over_two_files() {
        let dir = TempDir::new("replace-groups");
        dir.write("a.md", "Frank Meier und\nAnna Schulz\n");
        dir.write("sub/b.md", "Max Muster\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = query(r"(\w+) (\w+)", "$2 $1");

        let preview = ws.preview_replace(&q).expect("preview");
        let paths: Vec<_> = preview.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(paths, [PathBuf::from("a.md"), PathBuf::from("sub/b.md")]);
        let first = &preview.files[0].hits[0];
        assert_eq!(
            (first.index, first.line, first.start, first.end),
            (0, 1, 0, 11)
        );
        assert_eq!(first.line_text, "Frank Meier und");
        assert_eq!(first.replacement, "Meier Frank");
        assert_eq!(preview.files[0].hits[1].replacement, "Schulz Anna");
        // The preview changes nothing.
        assert_eq!(read_str(&dir, "a.md"), "Frank Meier und\nAnna Schulz\n");

        let outcomes = ws.replace(&q, &select_all(&preview)).expect("replace");
        assert_eq!(
            outcomes
                .iter()
                .map(|o| o.result.clone())
                .collect::<Vec<_>>(),
            [Ok(2), Ok(1)]
        );
        assert_eq!(read_str(&dir, "a.md"), "Meier Frank und\nSchulz Anna\n");
        assert_eq!(read_str(&dir, "sub/b.md"), "Muster Max\n");
        assert_eq!(
            ws.undoable_replacements(),
            [PathBuf::from("a.md"), PathBuf::from("sub/b.md")]
        );
    }

    #[test]
    fn named_group_and_dollar() {
        let dir = TempDir::new("replace-named");
        dir.write("a.md", "Preis 12 Euro\n");
        let ws = Workspace::open(dir.path()).expect("open");
        replace_all(&ws, &query(r"(?<betrag>\d+) Euro", "$$${betrag}"));
        assert_eq!(read_str(&dir, "a.md"), "Preis $12\n");
    }

    #[test]
    fn group_followed_by_letter_needs_braces() {
        let text = "x\n";
        // `$1a` is the group named `1a`, which does not exist: empty.
        let (plain, _) = query("(x)", "$1a").apply(text, &[0]).expect("apply");
        assert_eq!(plain, "\n");
        let (braced, _) = query("(x)", "${1}a").apply(text, &[0]).expect("apply");
        assert_eq!(braced, "xa\n");
    }

    #[test]
    fn literal_pattern_and_replacement() {
        let dir = TempDir::new("replace-literal");
        dir.write("a.md", "a.b axb\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let outcomes = replace_all(&ws, &literal("a.b", "$1"));
        assert_eq!(outcomes[0].result, Ok(1));
        assert_eq!(read_str(&dir, "a.md"), "$1 axb\n");
    }

    #[test]
    fn case_sensitive_respects_case() {
        let dir = TempDir::new("replace-case");
        dir.write("a.md", "Wort wort WORT\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let insensitive = ws.preview_replace(&literal("wort", "x")).expect("preview");
        assert_eq!(insensitive.files[0].hits.len(), 3);
        replace_all(
            &ws,
            &ReplaceQuery {
                case_sensitive: true,
                ..literal("wort", "x")
            },
        );
        assert_eq!(read_str(&dir, "a.md"), "Wort x WORT\n");
    }

    #[test]
    fn places_count_utf16_units_after_emoji() {
        let dir = TempDir::new("replace-utf16");
        // 😀 is two UTF-16 units, ä is one (but two bytes in UTF-8).
        dir.write("a.md", "😀ä Ziel und Ziel\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let preview = ws
            .preview_replace(&literal("ziel", "Weg"))
            .expect("preview");
        let places: Vec<_> = preview.files[0]
            .hits
            .iter()
            .map(|h| (h.start, h.end))
            .collect();
        assert_eq!(places, [(4, 8), (13, 17)]);
        replace_all(&ws, &literal("ziel", "Weg"));
        assert_eq!(read_str(&dir, "a.md"), "😀ä Weg und Weg\n");
    }

    #[test]
    fn crlf_and_bom_stay_outside_the_place() {
        let dir = TempDir::new("replace-crlf");
        dir.write(
            "a.md",
            b"\xEF\xBB\xBFerste Zeile\r\nZiel hier\r\nletzte\r\n",
        );
        let ws = Workspace::open(dir.path()).expect("open");
        let preview = ws
            .preview_replace(&literal("ziel", "Weg"))
            .expect("preview");
        assert_eq!(preview.files[0].hits[0].line, 2);
        assert_eq!(preview.files[0].hits[0].line_text, "Ziel hier");
        replace_all(&ws, &literal("ziel", "Weg"));
        assert_eq!(
            read(&dir, "a.md"),
            b"\xEF\xBB\xBFerste Zeile\r\nWeg hier\r\nletzte\r\n"
        );
    }

    #[test]
    fn mixed_line_endings_become_one() {
        let dir = TempDir::new("replace-mixed");
        dir.write("a.md", "eins\r\nzwei\r\ndrei\nvier\r");
        let ws = Workspace::open(dir.path()).expect("open");
        let preview = ws.preview_replace(&literal("vier", "4")).expect("preview");
        // A lone `\r` ends a line, as in the document.
        assert_eq!(preview.files[0].hits[0].line, 4);
        replace_all(&ws, &literal("vier", "4"));
        assert_eq!(read_str(&dir, "a.md"), "eins\r\nzwei\r\ndrei\r\n4\r\n");
    }

    #[test]
    fn only_selected_places_are_replaced() {
        let dir = TempDir::new("replace-partial");
        dir.write("a.md", "x x\nx\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = literal("x", "y");
        let preview = ws.preview_replace(&q).expect("preview");
        let file = &preview.files[0];
        assert_eq!(file.hits.len(), 3);
        let outcomes = ws
            .replace(
                &q,
                &[ReplaceSelection {
                    path: file.path.clone(),
                    content_hash: file.content_hash,
                    query_hash: q.fingerprint(),
                    hits: vec![0, 2, 99],
                }],
            )
            .expect("replace");
        assert_eq!(outcomes[0].result, Ok(2));
        assert_eq!(read_str(&dir, "a.md"), "y x\ny\n");
    }

    #[test]
    fn empty_selection_writes_nothing() {
        let dir = TempDir::new("replace-none");
        dir.write("a.md", "x\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = literal("x", "y");
        let preview = ws.preview_replace(&q).expect("preview");
        let outcomes = ws
            .replace(
                &q,
                &[ReplaceSelection {
                    path: PathBuf::from("a.md"),
                    content_hash: preview.files[0].content_hash,
                    query_hash: q.fingerprint(),
                    hits: Vec::new(),
                }],
            )
            .expect("replace");
        assert_eq!(outcomes[0].result, Ok(0));
        assert_eq!(read_str(&dir, "a.md"), "x\n");
        assert!(ws.undoable_replacements().is_empty());
    }

    #[test]
    fn file_changed_since_preview_is_left_alone() {
        let dir = TempDir::new("replace-changed");
        dir.write("a.md", "x\n");
        dir.write("b.md", "x\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = literal("x", "y");
        let preview = ws.preview_replace(&q).expect("preview");
        dir.write("a.md", "x von außen\n");

        let outcomes = ws.replace(&q, &select_all(&preview)).expect("replace");
        assert_eq!(outcomes[0].path, Path::new("a.md"));
        assert_eq!(outcomes[0].result, Err(ReplaceError::ChangedSincePreview));
        assert_eq!(outcomes[1].result, Ok(1));
        assert_eq!(read_str(&dir, "a.md"), "x von außen\n");
        assert_eq!(read_str(&dir, "b.md"), "y\n");
        assert_eq!(ws.undoable_replacements(), [PathBuf::from("b.md")]);
    }

    #[test]
    fn selection_of_another_query_is_refused() {
        let dir = TempDir::new("replace-query-changed");
        dir.write("a.md", "x\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let preview = ws.preview_replace(&literal("x", "y")).expect("preview");
        let selections = select_all(&preview);
        for other in [
            literal("x", "z"),
            query("x", "y"),
            ReplaceQuery {
                case_sensitive: true,
                ..literal("x", "y")
            },
        ] {
            let outcomes = ws.replace(&other, &selections).expect("replace");
            assert_eq!(outcomes[0].result, Err(ReplaceError::QueryChanged));
        }
        assert_eq!(read_str(&dir, "a.md"), "x\n");
        // Another limit is the same query.
        let wider = ReplaceQuery {
            limit: 5,
            ..literal("x", "y")
        };
        let outcomes = ws.replace(&wider, &selections).expect("replace");
        assert_eq!(outcomes[0].result, Ok(1));
    }

    #[test]
    fn paths_outside_the_workspace_are_refused() {
        let dir = TempDir::new("replace-outside");
        dir.write("a/a.md", "x\n");
        dir.write("a/notiz.txt", "x\n");
        let ws = Workspace::open(dir.path().join("a")).expect("open");
        let q = literal("x", "y");
        let selection = |path: &str| ReplaceSelection {
            path: PathBuf::from(path),
            content_hash: hash(b"x\n"),
            query_hash: q.fingerprint(),
            hits: vec![0],
        };
        dir.write("x.md", "x\n");
        let outcomes = ws
            .replace(&q, &[selection("../x.md"), selection("notiz.txt")])
            .expect("replace");
        for outcome in outcomes {
            assert_eq!(outcome.result, Err(ReplaceError::NotInWorkspace));
        }
        assert_eq!(read_str(&dir, "x.md"), "x\n");
        assert_eq!(read_str(&dir, "a/notiz.txt"), "x\n");
    }

    #[test]
    fn undo_restores_bytes_once() {
        let dir = TempDir::new("replace-undo");
        let original = b"\xEF\xBB\xBF# Titel\r\nAlter Name hier\r\n";
        dir.write("a.md", original);
        let ws = Workspace::open(dir.path()).expect("open");
        replace_all(&ws, &literal("alter name", "Neuer Name"));
        assert_ne!(read(&dir, "a.md"), original);

        ws.undo_replace(Path::new("a.md")).expect("undo");
        assert_eq!(read(&dir, "a.md"), original);
        assert!(ws.undoable_replacements().is_empty());
        assert_eq!(
            ws.undo_replace(Path::new("a.md")),
            Err(ReplaceError::NothingToUndo)
        );
    }

    #[test]
    fn undo_after_change_from_outside_is_refused() {
        let dir = TempDir::new("replace-undo-changed");
        dir.write("a.md", "x\n");
        let ws = Workspace::open(dir.path()).expect("open");
        replace_all(&ws, &literal("x", "y"));
        dir.write("a.md", "fremd\n");

        assert_eq!(
            ws.undo_replace(Path::new("a.md")),
            Err(ReplaceError::ChangedOnDisk)
        );
        assert_eq!(read_str(&dir, "a.md"), "fremd\n");
        assert!(ws.undoable_replacements().is_empty());
    }

    #[test]
    fn invalid_pattern_is_reported() {
        let dir = TempDir::new("replace-invalid");
        dir.write("a.md", "x\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = query("(", "x");
        assert!(matches!(
            ws.preview_replace(&q),
            Err(ReplaceError::Pattern(_))
        ));
        assert!(matches!(ws.replace(&q, &[]), Err(ReplaceError::Pattern(_))));
        assert!(matches!(q.apply("x", &[0]), Err(ReplaceError::Pattern(_))));
        // A literal `(` is fine.
        assert_eq!(
            ws.preview_replace(&literal("(", "x"))
                .expect("preview")
                .files
                .len(),
            0
        );
    }

    #[test]
    fn empty_pattern_finds_nothing() {
        let dir = TempDir::new("replace-empty");
        dir.write("a.md", "x\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = query("", "y");
        assert_eq!(ws.preview_replace(&q), Ok(ReplacePreview::default()));
        let selection = ReplaceSelection {
            path: PathBuf::from("a.md"),
            content_hash: hash(b"x\n"),
            query_hash: q.fingerprint(),
            hits: vec![0],
        };
        assert_eq!(ws.replace(&q, &[selection]), Ok(Vec::new()));
        assert_eq!(read_str(&dir, "a.md"), "x\n");
    }

    #[test]
    fn limit_truncates_in_order() {
        let dir = TempDir::new("replace-limit");
        for i in 0..10 {
            dir.write(&format!("{i:02}.md"), "x x\n");
        }
        let ws = Workspace::open(dir.path()).expect("open");
        let q = ReplaceQuery {
            limit: 5,
            ..literal("x", "y")
        };
        let preview = ws.preview_replace(&q).expect("preview");
        assert!(preview.truncated);
        let found: Vec<_> = preview
            .files
            .iter()
            .map(|f| (f.path.to_string_lossy().into_owned(), f.hits.len()))
            .collect();
        assert_eq!(
            found,
            [
                ("00.md".to_owned(), 2),
                ("01.md".to_owned(), 2),
                ("02.md".to_owned(), 1),
            ]
        );
        // Places beyond the limit stay as they are.
        ws.replace(&q, &select_all(&preview)).expect("replace");
        assert_eq!(read_str(&dir, "02.md"), "y x\n");
        assert_eq!(read_str(&dir, "03.md"), "x x\n");

        // 15 places are left: one in 02.md, two in each of the seven others.
        let exact = ws
            .preview_replace(&ReplaceQuery {
                limit: 15,
                ..literal("x", "y")
            })
            .expect("preview");
        assert!(!exact.truncated);
    }

    #[test]
    fn empty_place_at_line_start() {
        let dir = TempDir::new("replace-caret");
        dir.write("a.md", "eins\nzwei\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let q = query("^", "> ");
        let preview = ws.preview_replace(&q).expect("preview");
        let hit = &preview.files[0].hits[0];
        assert_eq!((hit.start, hit.end), (0, 0));
        // No place behind the final line ending.
        assert_eq!(preview.files[0].hits.len(), 2);
        replace_all(&ws, &q);
        assert_eq!(read_str(&dir, "a.md"), "> eins\n> zwei\n");

        replace_all(&ws, &query("$", "!"));
        assert_eq!(read_str(&dir, "a.md"), "> eins!\n> zwei!\n");
        // A last line without line ending and an empty file are lines.
        let (text, count) = query("^", "> ").apply("a\n\nb", &[0, 1, 2]).expect("apply");
        assert_eq!((text.as_str(), count), ("> a\n> \n> b", 3));
        let (text, _) = query("^", "> ").apply("", &[0]).expect("apply");
        assert_eq!(text, "> ");
    }

    #[test]
    fn latin1_file_is_skipped() {
        let dir = TempDir::new("replace-latin1");
        // "Grüße" in ISO-8859-1.
        dir.write("latin1.md", b"Gr\xfc\xdfe\n");
        dir.write("utf8.md", "Grüße\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let preview = ws.preview_replace(&literal("gr", "Gr")).expect("preview");
        assert_eq!(preview.files.len(), 1);
        assert_eq!(preview.files[0].path, Path::new("utf8.md"));
        assert_eq!(preview.skipped_files, 1);
    }

    #[test]
    fn apply_works_on_open_text() {
        let q = query(r"\[\[([^\]]+)\]\]", "[$1]($1.md)");
        let (text, count) = q.apply("a [[x]]\n[[y]] b", &[1]).expect("apply");
        assert_eq!(text, "a [[x]]\n[y](y.md) b");
        assert_eq!(count, 1);
    }

    #[test]
    fn errors_read_in_german() {
        assert_eq!(
            ReplaceError::ChangedSincePreview.to_string(),
            "Die Datei wurde seit der Vorschau geändert und bleibt unverändert."
        );
    }
}
