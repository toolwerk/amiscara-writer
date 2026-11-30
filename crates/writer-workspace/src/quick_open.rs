//! Quick open: fuzzy matching of the query against the paths of the
//! Markdown files.

use std::path::PathBuf;

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::Workspace;

/// A Markdown file found by quick open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickOpenHit {
    /// Path relative to the root.
    pub path: PathBuf,
    /// Higher is better. Only comparable within one query.
    pub score: u32,
}

impl Workspace {
    /// Finds Markdown files whose relative path matches `query` fuzzily
    /// (letters in order, gaps allowed), best hit first, at most `limit`.
    ///
    /// Words separated by spaces must all match; characters such as `!`,
    /// `^`, `$` and `'` have no special meaning.
    /// A query in lower case ignores case, one with capitals respects it.
    /// Ties go to the shorter path, then by path. An empty query lists
    /// all Markdown files by path.
    #[must_use]
    pub fn quick_open(&self, query: &str, limit: usize) -> Vec<QuickOpenHit> {
        let state = self.state();
        let files = state.markdown();
        if query.trim().is_empty() {
            return files
                .iter()
                .take(limit)
                .map(|path| QuickOpenHit {
                    path: path.clone(),
                    score: 0,
                })
                .collect();
        }

        let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
        let pattern = Pattern::new(
            query,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        let mut buf = Vec::new();
        let mut hits: Vec<(QuickOpenHit, usize)> = files
            .iter()
            .filter_map(|path| {
                let text = path.to_string_lossy();
                let score = pattern.score(Utf32Str::new(&text, &mut buf), &mut matcher)?;
                let len = text.chars().count();
                Some((
                    QuickOpenHit {
                        path: path.clone(),
                        score,
                    },
                    len,
                ))
            })
            .collect();
        hits.sort_by(|(a, a_len), (b, b_len)| {
            b.score
                .cmp(&a.score)
                .then_with(|| a_len.cmp(b_len))
                .then_with(|| a.path.cmp(&b.path))
        });
        hits.truncate(limit);
        hits.into_iter().map(|(hit, _)| hit).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::test_support::TempDir;

    fn paths(hits: &[QuickOpenHit]) -> Vec<&Path> {
        hits.iter().map(|hit| hit.path.as_path()).collect()
    }

    fn sample(name: &str) -> TempDir {
        let dir = TempDir::new(&format!("quick-open-{name}"));
        for name in [
            "Kapitel 1.md",
            "Kapitel 2.md",
            "Kapitel 10.md",
            "Kapitel 100.md",
            "archiv/Kapitel 10 alt.md",
            "kalender/plan 2010.md",
            "bild-kap10.png",
        ] {
            dir.write(name, "");
        }
        dir
    }

    #[test]
    fn fuzzy_query_finds_best_file_first() {
        let dir = sample("fuzzy");
        let ws = Workspace::open(dir.path()).expect("open");
        let hits = ws.quick_open("kap10", 10);
        assert_eq!(hits[0].path, Path::new("Kapitel 10.md"), "{hits:?}");
        assert!(paths(&hits).contains(&Path::new("Kapitel 100.md")));
        assert!(paths(&hits).contains(&Path::new("archiv/Kapitel 10 alt.md")));
        assert!(!paths(&hits).contains(&Path::new("Kapitel 2.md")));
        assert!(
            !paths(&hits).contains(&Path::new("bild-kap10.png")),
            "only Markdown files"
        );
        assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    }

    #[test]
    fn capitals_respect_case() {
        let dir = sample("case");
        let ws = Workspace::open(dir.path()).expect("open");
        assert!(ws.quick_open("KAP", 10).is_empty());
        assert_eq!(ws.quick_open("Kap", 10).len(), 5);
    }

    #[test]
    fn empty_query_lists_by_path_up_to_limit() {
        let dir = sample("empty");
        let ws = Workspace::open(dir.path()).expect("open");
        let hits = ws.quick_open("  ", 3);
        assert_eq!(
            paths(&hits),
            [
                Path::new("Kapitel 1.md"),
                Path::new("Kapitel 10.md"),
                Path::new("Kapitel 100.md")
            ]
        );
    }

    #[test]
    fn special_characters_are_plain() {
        let dir = sample("plain");
        dir.write("!wichtig.md", "");
        let ws = Workspace::open(dir.path()).expect("open");
        let hits = ws.quick_open("!wich", 10);
        assert_eq!(paths(&hits), [Path::new("!wichtig.md")]);
    }

    #[test]
    fn limit_cuts_hits() {
        let dir = sample("limit");
        let ws = Workspace::open(dir.path()).expect("open");
        assert_eq!(ws.quick_open("md", 2).len(), 2);
    }
}
