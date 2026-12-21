//! The prose of a chapter, as the checks of the text read it.
//!
//! Prose are the paragraphs directly below the document, up to the workshop of the
//! chapter: no headings, quotes, lists, code, comments or front matter, and inside a
//! paragraph no inline code, link target or HTML tag.

use std::path::Path;

use writer_markdown::{BlockKind, blocks};
use writer_model::{
    BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, SeriesFolder, read_text, read_workshop,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::Finding;
use crate::review::ReviewScope;

/// Bytes within which inline code, a link target, an HTML tag or the label of a footnote
/// marker must end to be passed over; no search runs to the end of a long paragraph.
pub(crate) const MAX_SPAN: usize = 200;

/// Stands for every byte of a chapter that is no prose. It is no blank, so that a
/// forbidden text with blanks is not found where none is written.
pub(crate) const MASK: u8 = 0x1f;

/// The chapter `markdown` with everything but its prose replaced by [`MASK`], byte for
/// byte and with its line breaks kept, and the byte ranges of its paragraphs in the
/// order of the file.
pub(crate) fn chapter_prose(markdown: &str) -> (String, Vec<(usize, usize)>) {
    let workshop = read_workshop(markdown);
    let end = workshop.section.map_or(markdown.len(), |s| s.bytes.start);
    let mut text: Vec<u8> = markdown
        .bytes()
        .map(|b| if b == b'\n' || b == b'\r' { b } else { MASK })
        .collect();
    let mut paragraphs = Vec::new();
    for block in blocks(markdown) {
        if block.pos.bytes.start >= end {
            break;
        }
        if !matches!(block.kind, BlockKind::Paragraph { .. }) {
            continue;
        }
        let (from, to) = (block.pos.bytes.start, block.pos.bytes.end.min(end));
        let Some(raw) = markdown.get(from..to) else {
            continue;
        };
        // The comments are sorted and do not overlap.
        let first = workshop.comments.partition_point(|c| c.bytes.end <= from);
        let hidden = workshop.comments[first..]
            .iter()
            .map(|c| (c.bytes.start, c.bytes.end))
            .take_while(|&(start, _)| start < to)
            .map(|(start, stop)| (start.max(from) - from, stop.min(to) - from));
        text[from..to].copy_from_slice(&prose(raw, hidden));
        paragraphs.push((from, to));
    }
    // Whole characters were masked or copied, so this is still UTF-8.
    (String::from_utf8_lossy(&text).into_owned(), paragraphs)
}

/// `text` with what stands between the brackets of a wiki-link without a label
/// (`[[Ziel]]`, `[[Ziel#Abschnitt]]`) masked, if the link ends within [`MAX_SPAN`]: the
/// target is written as the entry is named, and another mark there would lead the link
/// nowhere. [`chapter_prose`] keeps it, it is the text shown. `markdown` is the
/// chapter as written, with the same offsets as `text`; a link ends in its paragraph.
pub(crate) fn mask_bare_links(
    markdown: &str,
    text: String,
    paragraphs: &[(usize, usize)],
) -> String {
    let mut bytes = text.into_bytes();
    for &(from, to) in paragraphs {
        mask_bare_links_in(markdown, &mut bytes, from, to);
    }
    // Whole characters were masked, so this is still UTF-8.
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Masks the wiki-links without a label in the paragraph `from..to` of `markdown`.
fn mask_bare_links_in(markdown: &str, bytes: &mut [u8], from: usize, to: usize) {
    let mut at = from;
    while let Some(open) = markdown[at..to].find("[[").map(|i| at + i + 2) {
        at = open;
        // A link that does not stand in the prose was masked as a whole.
        if bytes[open - 2] != b'[' {
            continue;
        }
        let end = span_end(markdown, open).min(to);
        let Some(close) = markdown[open..end].find("]]").map(|i| open + i) else {
            continue;
        };
        if !markdown[open..close].contains('|') {
            mask(bytes, open, close);
        }
        at = close + 2;
    }
}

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

/// The end of the search for the end of a span that starts at `at`: at most [`MAX_SPAN`]
/// bytes on, at a character boundary.
pub(crate) fn span_end(raw: &str, at: usize) -> usize {
    let mut end = raw.len().min(at + MAX_SPAN);
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Replaces the bytes `from..to` of `bytes` by [`MASK`], all but line breaks.
pub(crate) fn mask(bytes: &mut [u8], from: usize, to: usize) {
    for b in &mut bytes[from..to] {
        if *b != b'\n' && *b != b'\r' {
            *b = MASK;
        }
    }
}

/// The bytes of `raw` with everything that is no prose replaced by [`MASK`], byte for
/// byte, so that offsets and line breaks stay: the ranges `hidden` (comments), the target
/// of a wiki-link with a label (`[[Ziel|`), embedded files (`![[bild.png]]`), footnote
/// markers (`[^1]`), inline code, the target of a link (`](ziel)`) and HTML tags, each
/// only if it ends within [`MAX_SPAN`].
fn prose(raw: &str, hidden: impl Iterator<Item = (usize, usize)>) -> Vec<u8> {
    let mut bytes = raw.as_bytes().to_vec();
    for (from, to) in hidden {
        mask(&mut bytes[..], from, to);
    }
    // What a comment holds opens and closes nothing.
    let without_comments = String::from_utf8_lossy(&bytes).into_owned();
    let raw = without_comments.as_str();
    let mut at = 0;
    while let Some(open) = raw[at..].find("[[").map(|i| at + i + 2) {
        at = open;
        let Some(close) = raw[open..span_end(raw, open)].find("]]").map(|i| open + i) else {
            continue;
        };
        if raw[..open - 2].ends_with('!') {
            mask(&mut bytes[..], open, close);
        } else if let Some(pipe) = raw[open..close].find('|') {
            mask(&mut bytes[..], open, open + pipe + 1);
        }
        at = close + 2;
    }
    at = 0;
    while let Some(open) = raw[at..].find("[^").map(|i| at + i) {
        at = open + 2;
        let close = raw[at..span_end(raw, at)]
            .find(|c: char| c == ']' || c.is_whitespace())
            .map(|i| at + i)
            .filter(|&i| raw[i..].starts_with(']'));
        if let Some(close) = close {
            mask(&mut bytes[..], open, close + 1);
            at = close + 1;
        }
    }
    at = 0;
    while let Some(open) = raw[at..].find('`').map(|i| at + i) {
        let ticks = raw[open..].bytes().take_while(|b| *b == b'`').count();
        at = open + ticks;
        if let Some(close) = raw[at..span_end(raw, at)].find(&raw[open..at]) {
            at += close + ticks;
            mask(&mut bytes[..], open, at);
        }
    }
    at = 0;
    while let Some(open) = raw[at..].find("](").map(|i| at + i + 2) {
        at = open;
        if let Some(close) = raw[at..span_end(raw, at)].find(')') {
            at += close;
            mask(&mut bytes[..], open, at);
        }
    }
    at = 0;
    while let Some(open) = raw[at..].find('<').map(|i| at + i) {
        at = open + 1;
        if raw[at..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
            && let Some(close) = raw[at..span_end(raw, at)].find('>')
        {
            at += close + 1;
            mask(&mut bytes[..], open, at);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::{MASK, prose};

    /// The prose of `raw` with a `~` for each masked byte.
    fn masked(raw: &str, hidden: Option<(usize, usize)>) -> String {
        let bytes = prose(raw, hidden.into_iter());
        assert_eq!(bytes.len(), raw.len());
        String::from_utf8(bytes)
            .expect("UTF-8")
            .replace(char::from(MASK), "~")
    }

    #[test]
    fn what_is_no_prose_is_masked_byte_for_byte() {
        let raw = "Bei [[figuren/merle|Merle]] und [[Jost]].[^1] Ende <!-- x\ny --> hier [^ offen]";
        let hidden = raw.find("<!--").expect("comment");
        let stop = raw.find("-->").expect("end") + 3;
        assert_eq!(
            masked(raw, Some((hidden, stop))),
            "Bei [[~~~~~~~~~~~~~~Merle]] und [[Jost]].~~~~ Ende ~~~~~~\n~~~~~ hier [^ offen]"
        );
    }

    #[test]
    fn characters_of_several_bytes_are_masked_byte_for_byte() {
        let raw = "[[Übergröße|Tür]] <!--ä-->";
        let text = masked(raw, Some((raw.len() - 9, raw.len())));
        assert_eq!(text, "[[~~~~~~~~~~~~~Tür]] ~~~~~~~~~");
    }

    #[test]
    fn code_link_targets_tags_and_embedded_files_are_no_prose() {
        assert_eq!(
            masked("Mit `a b` und ``c ` d`` und ` offen.", None),
            "Mit ~~~~~ und ~~~~~~~~~ und ` offen."
        );
        assert_eq!(
            masked(
                "Ein [Wort](http://x.de/y) und ![[bild.png]] hier ](offen",
                None
            ),
            "Ein [Wort](~~~~~~~~~~~~~) und ![[~~~~~~~~]] hier ](offen"
        );
        assert_eq!(
            masked("Ein <span class=\"x\">Wort</span>, 3 < 4 und <offen", None),
            "Ein ~~~~~~~~~~~~~~~~Wort~~~~~~~, 3 < 4 und <offen"
        );
        // Not found within the span: it stays text.
        let long = format!("`{}`", "ä".repeat(200));
        assert_eq!(masked(&long, None), long);
    }
}
