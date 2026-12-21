//! The checks that read the text of the chapters.

use std::path::Path;

use writer_model::{
    BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, SeriesFolder, read_text,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::Finding;
use crate::review::ReviewScope;

/// The findings of `check` on each chapter of `folder`, sorted by path, then by line,
/// keeping the order of `check` at the same line; at most [`MAX_FINDINGS`].
///
/// `check` gets the text of a chapter, the path of its findings and how many it may still
/// return. A chapter that is no ordinary file, too large or no UTF-8 is passed over, and
/// no more than the largest series is read in all; once there are enough findings, no
/// further chapter is read.
pub(crate) fn chapters_findings(
    folder: &SeriesFolder,
    scope: &ReviewScope,
    mut check: impl FnMut(&str, &Path, usize) -> Vec<Finding>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    // Like loading: no more than the largest series in all.
    let mut budget = MAX_SERIES_BYTES;
    'books: for book in &folder.books {
        for chapter in &book.chapters {
            if findings.len() >= MAX_FINDINGS {
                break 'books;
            }
            let path = Path::new(BOOKS)
                .join(&book.folder)
                .join(MANUSCRIPT)
                .join(&chapter.file);
            if !scope.contains(&path) {
                continue;
            }
            // Read the way loading reads: no link on any part of the path, so a folder
            // that became a link since loading is not followed either, and no pipe.
            let Some(text) = read_text(&folder.root, &path, MAX_MARKDOWN_BYTES.min(budget)).ok()
            else {
                continue;
            };
            budget -= text.len() as u64;
            let limit = MAX_FINDINGS - findings.len();
            findings.extend(check(&text, &path, limit));
        }
    }
    // Stable: the findings of a line stay in the order of `check`.
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}
