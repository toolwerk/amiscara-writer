//! The prose of a chapter, as the checks of the text read it, and its whole manuscript
//! text, as the index of mentions reads it.
//!
//! Prose are the paragraphs directly below the document, up to the workshop of the
//! chapter: no headings, quotes, lists, code, comments or front matter, and inside a
//! paragraph no inline code, link target or HTML tag. The manuscript text has the other
//! blocks as well ([`manuscript_spans`]).

use writer_markdown::{BlockKind, blocks, code_blocks, comments, parse};

use crate::workshop::{read_workshop, used_footnotes, workshop_section};

/// Bytes within which inline code, a link target, an HTML tag or the label of a footnote
/// marker must end to be passed over; no search runs to the end of a long paragraph.
pub const MAX_SPAN: usize = 200;

/// Stands for every byte of a chapter that is no prose. It is no blank, so that a
/// forbidden text with blanks is not found where none is written.
pub const MASK: u8 = 0x1f;

/// The chapter `markdown` with everything but its prose replaced by [`MASK`], byte for
/// byte and with its line breaks kept, and the byte ranges of its paragraphs in the
/// order of the file.
#[must_use]
pub fn chapter_prose(markdown: &str) -> (String, Vec<(usize, usize)>) {
    let workshop = read_workshop(markdown);
    let end = workshop.section.map_or(markdown.len(), |s| s.bytes.start);
    let mut paragraphs = Vec::new();
    for block in blocks(markdown) {
        if block.pos.bytes.start >= end {
            break;
        }
        if matches!(block.kind, BlockKind::Paragraph { .. }) {
            paragraphs.push((block.pos.bytes.start, block.pos.bytes.end.min(end)));
        }
    }
    let comments: Vec<_> = workshop
        .comments
        .iter()
        .map(|c| (c.bytes.start, c.bytes.end))
        .collect();
    (only(markdown, &mut paragraphs, &comments), paragraphs)
}

/// The chapter `markdown` with everything but its manuscript text replaced by [`MASK`],
/// byte for byte and with its line breaks kept, and the byte ranges of its blocks in the
/// order of the file.
///
/// Beyond [`chapter_prose`] these are the headings, quotes, lists, tables and footnotes
/// before the workshop and the footnotes in or behind it that the manuscript uses, as
/// [`crate::manuscript_text`] keeps them; code blocks and comments are left out.
#[must_use]
pub fn manuscript_spans(markdown: &str) -> (String, Vec<(usize, usize)>) {
    let section = workshop_section(markdown);
    let end = section.map_or(markdown.len(), |s| s.bytes.start);
    let mut spans: Vec<(usize, usize)> = blocks(markdown)
        .iter()
        .filter(|b| b.pos.bytes.start < end)
        .filter(|b| !matches!(b.kind, BlockKind::Comment | BlockKind::ThematicBreak))
        .map(|b| (b.pos.bytes.start, b.pos.bytes.end.min(end)))
        .collect();
    if section.is_some() {
        spans.extend(used_footnotes(markdown, &parse(markdown), end));
    }
    // A footnote defined inside a quote or list is a block of its own as well.
    let mut spans = joined(spans);
    let hidden = comments(markdown)
        .iter()
        .chain(&code_blocks(markdown))
        .map(|c| (c.bytes.start, c.bytes.end))
        .collect();
    (only(markdown, &mut spans, &joined(hidden)), spans)
}

/// `ranges` by their start, those that overlap as one.
fn joined(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (from, to) in ranges {
        match out.last_mut() {
            Some((_, end)) if from < *end => *end = to.max(*end),
            _ => out.push((from, to)),
        }
    }
    out
}

/// `markdown` with everything but the prose of the ranges `spans` replaced by [`MASK`].
/// Ranges that are none of the text are taken out of `spans`; `hidden` are the comments
/// and code, sorted and not overlapping.
fn only(markdown: &str, spans: &mut Vec<(usize, usize)>, hidden: &[(usize, usize)]) -> String {
    let mut text: Vec<u8> = markdown
        .bytes()
        .map(|b| if b == b'\n' || b == b'\r' { b } else { MASK })
        .collect();
    spans.retain(|&(from, to)| {
        let Some(raw) = markdown.get(from..to) else {
            return false;
        };
        let first = hidden.partition_point(|&(_, stop)| stop <= from);
        let hidden = hidden[first..]
            .iter()
            .take_while(|&&(start, _)| start < to)
            .map(|&(start, stop)| (start.max(from) - from, stop.min(to) - from));
        text[from..to].copy_from_slice(&prose(raw, hidden));
        true
    });
    // Whole characters were masked or copied, so this is still UTF-8.
    String::from_utf8_lossy(&text).into_owned()
}

/// `text` with what stands between the brackets of a wiki-link without a label
/// (`[[Ziel]]`, `[[Ziel#Abschnitt]]`) masked, if the link ends within [`MAX_SPAN`]: the
/// target is written as the entry is named, and another mark there would lead the link
/// nowhere. [`chapter_prose`] keeps it, it is the text shown. `markdown` is the
/// chapter as written, with the same offsets as `text`; a link ends in its paragraph.
#[must_use]
pub fn mask_bare_links(markdown: &str, text: String, paragraphs: &[(usize, usize)]) -> String {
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

/// The end of the search for the end of a span that starts at `at`: at most [`MAX_SPAN`]
/// bytes on, at a character boundary.
fn span_end(raw: &str, at: usize) -> usize {
    let mut end = raw.len().min(at + MAX_SPAN);
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Replaces the bytes `from..to` of `bytes` by [`MASK`], all but line breaks.
fn mask(bytes: &mut [u8], from: usize, to: usize) {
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
    use super::{MASK, manuscript_spans, prose};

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
    fn the_manuscript_has_all_blocks_but_code_and_the_workshop() {
        let text = "---\ntitel: Jost\n---\n\n# Kopf\n\nSatz[^1] <!-- weg --> da.\n\n> Zitat[^2]\n\n- Punkt\n\n```\nCode\n```\n\n[^2]: Vorn\n\n## Werkstatt\n\nNotiz[^3]\n\n[^1]: Unten <!-- auch weg -->\n[^3]: Nie\n";
        let (masked, spans) = manuscript_spans(text);
        assert_eq!(masked.len(), text.len());
        let parts: Vec<_> = spans
            .iter()
            .map(|&(from, to)| masked[from..to].replace(char::from(MASK), "~"))
            .collect();
        assert_eq!(
            parts,
            [
                "# Kopf",
                "Satz~~~~ ~~~~~~~~~~~~ da.",
                "> Zitat~~~~",
                "- Punkt",
                "~~~\n~~~~\n~~~",
                "~~~~: Vorn",
                "~~~~: Unten ~~~~~~~~~~~~~~~~~\n",
            ]
        );
        let kept: String = masked.replace([char::from(MASK), '\n'], "");
        assert_eq!(kept, "# KopfSatz  da.> Zitat- Punkt: Vorn: Unten ");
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
