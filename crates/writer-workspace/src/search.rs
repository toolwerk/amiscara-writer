//! Full-text search over the Markdown files of the workspace.
//!
//! There is no index: every search reads the files anew, spread over
//! all cores, so the result is never stale.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use regex::{Regex, RegexBuilder};

use crate::Workspace;

/// Files larger than this are skipped by the search.
pub(crate) const MAX_FILE_SIZE: u64 = 32 * 1024 * 1024;

pub(crate) const BOM: &[u8] = b"\xEF\xBB\xBF";

/// A full-text search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    /// Text to find, taken literally.
    pub text: String,
    /// `false` (the usual case): upper and lower case are the same.
    pub case_sensitive: bool,
    /// Most hits to return.
    pub limit: usize,
}

/// One place where the text was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// Path relative to the root.
    pub path: PathBuf,
    /// Line number, from 1.
    pub line: usize,
    /// The whole line, without line ending.
    pub line_text: String,
    /// Start of the hit within `line_text`, in UTF-16 code units.
    pub start: usize,
    /// End of the hit within `line_text` (exclusive), in UTF-16 code units.
    pub end: usize,
}

/// Result of a full-text search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResult {
    /// Hits sorted by path, line and start, at most `limit`.
    pub hits: Vec<SearchHit>,
    /// `true` if there were more hits than `limit`.
    pub truncated: bool,
    /// Markdown files not searched: unreadable, not UTF-8, over 32 MiB or
    /// lost to an internal error.
    /// Exact only if `truncated` is `false`; with more hits than `limit`
    /// the search stops early and leaves the remaining files unread.
    pub skipped_files: usize,
}

impl Workspace {
    /// Searches all Markdown files for `query.text`, one hit per place.
    ///
    /// An empty text gives an empty result.
    #[must_use]
    pub fn search(&self, query: &SearchQuery) -> SearchResult {
        self.search_with(query, &HashMap::new())
    }

    /// Like [`Workspace::search`], but for the files in `texts` (paths
    /// relative to the root) the given text stands in for the file on
    /// disk, e.g. the unsaved text of a document open in the editor. Which
    /// files are searched stays the same.
    #[must_use]
    pub fn search_with(
        &self,
        query: &SearchQuery,
        texts: &HashMap<PathBuf, String>,
    ) -> SearchResult {
        if query.text.is_empty() {
            return SearchResult::default();
        }
        let Ok(pattern) = RegexBuilder::new(&regex::escape(&query.text))
            .case_insensitive(!query.case_sensitive)
            .build()
        else {
            // An escaped literal always compiles; only a pattern beyond
            // the size limit fails, and that cannot match a line anyway.
            return SearchResult::default();
        };

        // Copy the list and release the lock before reading files.
        let files = self.markdown_files();
        // Each chunk is a contiguous range of the sorted list, so its own
        // first `limit + 1` hits are all it can add to the overall first
        // `limit + 1`.
        let cap = query.limit.saturating_add(1);
        let root = self.root();
        let parts = in_parallel(&files, |chunk| {
            search_files(root, chunk, texts, &pattern, cap)
        });

        let mut result = SearchResult::default();
        for (hits, skipped) in parts {
            result.hits.extend(hits);
            result.skipped_files += skipped;
        }
        result.hits.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then(a.line.cmp(&b.line))
                .then(a.start.cmp(&b.start))
        });
        if result.hits.len() > query.limit {
            result.hits.truncate(query.limit);
            result.truncated = true;
        }
        result
    }
}

/// Runs `work` over `files` split into contiguous chunks, one thread per
/// core, and returns what each chunk found together with the number of
/// files it skipped, in the order of the chunks.
///
/// A thread that panicked handled none of its files reliably: all files
/// of its chunk count as skipped instead of hiding the gap.
pub(crate) fn in_parallel<T: Send>(
    files: &[PathBuf],
    work: impl Fn(&[PathBuf]) -> (Vec<T>, usize) + Sync,
) -> Vec<(Vec<T>, usize)> {
    if files.is_empty() {
        return Vec::new();
    }
    let threads = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(files.len());
    let chunk_size = files.len().div_ceil(threads);
    let work = &work;
    thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| (scope.spawn(move || work(chunk)), chunk.len()))
            .collect();
        handles
            .into_iter()
            .map(|(handle, len)| handle.join().unwrap_or((Vec::new(), len)))
            .collect()
    })
}

/// Searches `files` in order and stops after `cap` hits.
fn search_files(
    root: &Path,
    files: &[PathBuf],
    texts: &HashMap<PathBuf, String>,
    pattern: &Regex,
    cap: usize,
) -> (Vec<SearchHit>, usize) {
    let mut hits = Vec::new();
    let mut skipped = 0;
    for rel in files {
        if hits.len() >= cap {
            break;
        }
        if let Some(text) = texts.get(rel) {
            search_text(rel, text, pattern, cap, &mut hits);
            continue;
        }
        let Some(text) = read_text(&root.join(rel)) else {
            skipped += 1;
            continue;
        };
        search_text(rel, &text, pattern, cap, &mut hits);
    }
    (hits, skipped)
}

/// Reads a file as UTF-8 without BOM; `None` if unreadable, too large or
/// not UTF-8.
pub(crate) fn read_text(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE_SIZE {
        return None;
    }
    let mut bytes = fs::read(path).ok()?;
    if bytes.starts_with(BOM) {
        bytes.drain(..BOM.len());
    }
    String::from_utf8(bytes).ok()
}

fn search_text(rel: &Path, text: &str, pattern: &Regex, cap: usize, hits: &mut Vec<SearchHit>) {
    for (index, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut last_byte = 0;
        let mut last_utf16 = 0;
        for found in pattern.find_iter(line) {
            if hits.len() >= cap {
                return;
            }
            let start = last_utf16 + utf16_len(&line[last_byte..found.start()]);
            let end = start + utf16_len(found.as_str());
            last_byte = found.end();
            last_utf16 = end;
            hits.push(SearchHit {
                path: rel.to_path_buf(),
                line: index + 1,
                line_text: line.to_owned(),
                start,
                end,
            });
        }
    }
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn query(text: &str) -> SearchQuery {
        SearchQuery {
            text: text.to_owned(),
            case_sensitive: false,
            limit: 100,
        }
    }

    #[test]
    fn finds_without_case_with_file_line_and_place() {
        let dir = TempDir::new("search-case");
        dir.write("b.md", "Erste Zeile\nNachdenken über Dinge\n");
        dir.write("a/c.md", "ÜBER alles, über alles\n");
        dir.write("ignoriert.txt", "über\n");
        let ws = Workspace::open(dir.path()).expect("open");

        let result = ws.search(&query("ÜBER"));
        let found: Vec<_> = result
            .hits
            .iter()
            .map(|h| {
                (
                    h.path.to_string_lossy().into_owned(),
                    h.line,
                    h.start,
                    h.end,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("a/c.md".to_owned(), 1, 0, 4),
                ("a/c.md".to_owned(), 1, 12, 16),
                ("b.md".to_owned(), 2, 11, 15),
            ]
        );
        assert_eq!(result.hits[2].line_text, "Nachdenken über Dinge");
        assert!(!result.truncated);
        assert_eq!(result.skipped_files, 0);
    }

    #[test]
    fn given_texts_stand_in_for_the_files() {
        let dir = TempDir::new("search-texts");
        dir.write("a.md", "Alt auf der Platte\n");
        dir.write("b.md", "Alt auch hier\n");
        dir.write("c.txt", "Alt\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let texts = HashMap::from([
            (PathBuf::from("a.md"), "Neu\nim Editor Alt\n".to_owned()),
            // Not searched: only the files of the workspace count.
            (PathBuf::from("c.txt"), "Alt\n".to_owned()),
        ]);
        let result = ws.search_with(&query("alt"), &texts);
        let found: Vec<_> = result
            .hits
            .iter()
            .map(|h| {
                (
                    h.path.to_string_lossy().into_owned(),
                    h.line,
                    h.line_text.clone(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("a.md".to_owned(), 2, "im Editor Alt".to_owned()),
                ("b.md".to_owned(), 1, "Alt auch hier".to_owned()),
            ]
        );
    }

    #[test]
    fn case_sensitive_respects_case() {
        let dir = TempDir::new("search-sensitive");
        dir.write("a.md", "Wort wort WORT\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let result = ws.search(&SearchQuery {
            case_sensitive: true,
            ..query("wort")
        });
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.hits[0].start, 5);
    }

    #[test]
    fn text_is_literal() {
        let dir = TempDir::new("search-literal");
        dir.write("a.md", "a.b axb [x]\n");
        let ws = Workspace::open(dir.path()).expect("open");
        assert_eq!(ws.search(&query("a.b")).hits.len(), 1);
        assert_eq!(ws.search(&query("[x]")).hits[0].start, 8);
    }

    #[test]
    fn places_count_utf16_units_after_emoji_and_umlaut() {
        let dir = TempDir::new("search-utf16");
        // 😀 is two UTF-16 units, ä is one (but two bytes in UTF-8).
        dir.write("a.md", "😀ä Ziel\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let hit = &ws.search(&query("ziel")).hits[0];
        assert_eq!((hit.start, hit.end), (4, 8));
    }

    #[test]
    fn crlf_and_bom_are_removed() {
        let dir = TempDir::new("search-crlf");
        dir.write("a.md", b"\xEF\xBB\xBFZiel am Anfang\r\nzweite Ziel\r\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let result = ws.search(&query("ziel"));
        assert_eq!(result.hits.len(), 2);
        assert_eq!(result.hits[0].start, 0);
        assert_eq!(result.hits[0].line_text, "Ziel am Anfang");
        assert_eq!(result.hits[1].line, 2);
        assert_eq!(result.hits[1].line_text, "zweite Ziel");
    }

    #[test]
    fn latin1_file_is_skipped() {
        let dir = TempDir::new("search-latin1");
        // "Grüße" in ISO-8859-1.
        dir.write("latin1.md", b"Gr\xfc\xdfe\n");
        dir.write("utf8.md", "Grüße\n");
        let ws = Workspace::open(dir.path()).expect("open");
        let result = ws.search(&query("gr"));
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.skipped_files, 1);
    }

    #[test]
    fn limit_truncates_in_order() {
        let dir = TempDir::new("search-limit");
        for i in 0..20 {
            dir.write(&format!("{i:02}.md"), "x x\n");
        }
        let ws = Workspace::open(dir.path()).expect("open");
        let result = ws.search(&SearchQuery {
            limit: 5,
            ..query("x")
        });
        assert!(result.truncated);
        let found: Vec<_> = result
            .hits
            .iter()
            .map(|h| (h.path.to_string_lossy().into_owned(), h.start))
            .collect();
        assert_eq!(
            found,
            [
                ("00.md".to_owned(), 0),
                ("00.md".to_owned(), 2),
                ("01.md".to_owned(), 0),
                ("01.md".to_owned(), 2),
                ("02.md".to_owned(), 0),
            ]
        );

        let exact = ws.search(&SearchQuery {
            limit: 40,
            ..query("x")
        });
        assert_eq!(exact.hits.len(), 40);
        assert!(!exact.truncated);
    }

    #[test]
    fn empty_text_gives_empty_result() {
        let dir = TempDir::new("search-empty");
        dir.write("a.md", "Text\n");
        let ws = Workspace::open(dir.path()).expect("open");
        assert_eq!(ws.search(&query("")), SearchResult::default());
    }
}
