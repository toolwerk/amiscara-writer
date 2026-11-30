//! Table of contents between two markers, inserted at the cursor and kept up to date.
//!
//! The list stands between [`TOC_START`] and [`TOC_END`], two HTML comments that no
//! preview shows. Links point at the GFM anchors of the model ([`crate::Heading::anchor`]).
//! All positions given and returned are editor positions (UTF-16 code units, a line
//! break counts as one).

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::parse::{options, parse};
use crate::position::LineIndex;

/// Line that opens the table of contents.
pub const TOC_START: &str = "<!-- toc -->";
/// Line that closes the table of contents.
pub const TOC_END: &str = "<!-- /toc -->";

/// Replace `from..to` (editor positions) with `insert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

/// Brings an existing table of contents up to date.
///
/// `None` if the text has none or it already matches the headings.
#[must_use]
pub fn update(text: &str) -> Option<TextEdit> {
    let blocks = Blocks::read(text);
    let (start, end) = blocks.toc?;
    let fresh = build(text, start, Some((start, end)));
    // The block is built with `\n`; a text with other line breaks is current too.
    if text[start..end].replace("\r\n", "\n").replace('\r', "\n") == fresh {
        return None;
    }
    Some(TextEdit {
        from: editor_of(text, start),
        to: editor_of(text, end),
        insert: fresh,
    })
}

/// Inserts a table of contents at `cursor` (editor position).
///
/// With one in the text already, it is updated instead (`None` if it is current).
/// Inside a block (paragraph, list, code block, ...) the table goes behind the block,
/// on an empty line at the start of that line; blank lines around it are added.
#[must_use]
pub fn insert(text: &str, cursor: usize) -> Option<TextEdit> {
    let blocks = Blocks::read(text);
    if blocks.toc.is_some() {
        return update(text);
    }
    let at = byte_of(text, cursor);
    let point = match blocks.tops.iter().find(|&&(s, e)| s <= at && at <= e) {
        // End of the line of the last character of the block.
        Some(&(_, end)) => {
            let last = text[..end].char_indices().next_back().map_or(0, |(i, _)| i);
            line_end(text, last)
        }
        None => {
            let start = line_start(text, at);
            let end = line_end(text, at);
            if text[start..end].trim().is_empty() {
                start
            } else {
                end
            }
        }
    };
    let (before, after) = text.split_at(point);
    let blank = |s: &str| {
        s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .is_empty()
    };
    let prefix = if blank(before) {
        ""
    } else {
        missing_breaks(trailing_breaks(before))
    };
    let suffix = if blank(after) {
        if starts_with_break(after) { "" } else { "\n" }
    } else {
        missing_breaks(leading_breaks(after))
    };
    let editor = editor_of(text, point);
    Some(TextEdit {
        from: editor,
        to: editor,
        insert: format!("{prefix}{}{suffix}", build(text, point, None)),
    })
}

/// Top-level blocks and the table of contents, as byte ranges of the original text.
struct Blocks {
    /// Start of the line of [`TOC_START`] to the end of the line of [`TOC_END`],
    /// without its line break.
    toc: Option<(usize, usize)>,
    tops: Vec<(usize, usize)>,
}

impl Blocks {
    fn read(text: &str) -> Self {
        let (body, has_bom) = match text.strip_prefix('\u{feff}') {
            Some(rest) => (rest, true),
            None => (text, false),
        };
        let index = LineIndex::new(body, has_bom);
        let arena = Arena::new();
        let root = parse_document(&arena, body, &options());
        let mut tops = Vec::new();
        let mut start = None;
        let mut toc = None;
        for node in root.children() {
            let ast = node.data();
            let sp = ast.sourcepos;
            let range = index
                .pos_of(
                    (sp.start.line, sp.start.column),
                    (sp.end.line, sp.end.column),
                )
                .bytes;
            tops.push((range.start, range.end));
            let NodeValue::HtmlBlock(html) = &ast.value else {
                continue;
            };
            let marker = html.literal.trim();
            match start {
                // Never before a byte order mark, which belongs to no line. A
                // later start before any end wins: an orphaned start marker
                // must not swallow the text up to the next table.
                _ if toc.is_none() && marker == TOC_START => {
                    start = Some(line_start(text, range.start).max(index.byte_base()));
                }
                Some(s) if toc.is_none() && marker == TOC_END => {
                    toc = Some((s, line_end(text, range.start)));
                }
                _ => {}
            }
        }
        Blocks { toc, tops }
    }
}

/// The block for the headings outside `toc`. `point` is where the block stands: a
/// single level-1 heading before it counts as title and is left out.
fn build(text: &str, point: usize, toc: Option<(usize, usize)>) -> String {
    let model = parse(text);
    let outside = |start: usize| toc.is_none_or(|(s, e)| start < s || start >= e);
    let headings: Vec<_> = model
        .headings
        .iter()
        .filter(|h| outside(h.pos.bytes.start))
        .collect();
    let titles: Vec<_> = headings
        .iter()
        .filter(|h| h.level == 1 && h.pos.bytes.start < point)
        .collect();
    let title = match titles.as_slice() {
        [only] => Some(only.pos.bytes.start),
        _ => None,
    };
    let listed: Vec<_> = headings
        .into_iter()
        // Without text there is nothing to link to.
        .filter(|h| Some(h.pos.bytes.start) != title && !h.text.is_empty() && !h.anchor.is_empty())
        .collect();
    let lowest = listed.iter().map(|h| h.level).min().unwrap_or(1);

    let mut out = format!("{TOC_START}\n");
    let mut depth: Option<usize> = None;
    for h in listed {
        let wanted = usize::from(h.level - lowest);
        let d = depth.map_or(0, |prev| wanted.min(prev + 1));
        depth = Some(d);
        out.push_str(&"  ".repeat(d));
        out.push_str("- [");
        out.push_str(&escape(&h.text));
        out.push_str("](#");
        out.push_str(&h.anchor);
        out.push_str(")\n");
    }
    out.push_str(TOC_END);
    out
}

/// Link text with every character escaped that could end the link or start markup.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '[' | ']' | '*' | '_' | '`' | '<' | '&' | '~' | '$'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn is_break(b: u8) -> bool {
    b == b'\n' || b == b'\r'
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find(['\n', '\r']).map_or(text.len(), |i| at + i)
}

/// Line breaks at the end of `text` (`\r\n` counts once).
fn trailing_breaks(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i = bytes.len();
    let mut count = 0;
    while i > 0 && is_break(bytes[i - 1]) {
        if bytes[i - 1] == b'\n' && i > 1 && bytes[i - 2] == b'\r' {
            i -= 1;
        }
        i -= 1;
        count += 1;
    }
    count
}

/// Line breaks at the start of `text` (`\r\n` counts once).
fn leading_breaks(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut count = 0;
    while i < bytes.len() && is_break(bytes[i]) {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            i += 1;
        }
        i += 1;
        count += 1;
    }
    count
}

fn starts_with_break(text: &str) -> bool {
    text.bytes().next().is_some_and(is_break)
}

/// Line breaks to add so that `have` become a blank line.
fn missing_breaks(have: usize) -> &'static str {
    match have {
        0 => "\n\n",
        1 => "\n",
        _ => "",
    }
}

/// Editor position of a byte offset.
fn editor_of(text: &str, byte: usize) -> usize {
    let mut units = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if i >= byte {
            break;
        }
        if c == '\r' && chars.peek().is_some_and(|&(_, n)| n == '\n') {
            continue;
        }
        units += c.len_utf16();
    }
    units
}

/// Byte offset of an editor position; behind the text: its end.
fn byte_of(text: &str, editor: usize) -> usize {
    let mut units = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if units >= editor {
            return i;
        }
        if c == '\r' && chars.peek().is_some_and(|&(_, n)| n == '\n') {
            continue;
        }
        units += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::{TOC_END, TOC_START, TextEdit, byte_of, editor_of, insert, update};

    fn apply(text: &str, edit: &TextEdit) -> String {
        let from = byte_of(text, edit.from);
        let to = byte_of(text, edit.to);
        format!("{}{}{}", &text[..from], edit.insert, &text[to..])
    }

    fn inserted(text: &str, cursor: usize) -> String {
        let edit = insert(text, cursor).expect("edit");
        apply(text, &edit)
    }

    #[test]
    fn inserts_on_empty_line() {
        let text = "## Eins\n\n\n## Zwei\n";
        assert_eq!(
            inserted(text, 9),
            "## Eins\n\n<!-- toc -->\n- [Eins](#eins)\n- [Zwei](#zwei)\n<!-- /toc -->\n\n## Zwei\n"
        );
    }

    #[test]
    fn inserts_behind_paragraph() {
        let text = "Ein Absatz\nüber zwei Zeilen.\n\n## A\n";
        let out = inserted(text, 3);
        assert_eq!(
            out,
            "Ein Absatz\nüber zwei Zeilen.\n\n<!-- toc -->\n- [A](#a)\n<!-- /toc -->\n\n## A\n"
        );
    }

    #[test]
    fn inserts_behind_list_and_code_block() {
        let list = "- a\n\n- b\n\n## A\n";
        assert!(inserted(list, 4).starts_with("- a\n\n- b\n\n<!-- toc -->"));
        let code = "```\n\n# kein Titel\n```\n## A\n";
        let out = inserted(code, 4);
        assert!(
            out.starts_with("```\n\n# kein Titel\n```\n\n<!-- toc -->\n- [A](#a)\n"),
            "{out}"
        );
        assert!(out.ends_with("<!-- /toc -->\n\n## A\n"), "{out}");
    }

    #[test]
    fn inserts_at_start_and_end() {
        assert_eq!(
            inserted("## A", 0),
            "## A\n\n<!-- toc -->\n- [A](#a)\n<!-- /toc -->\n"
        );
        assert_eq!(inserted("", 0), format!("{TOC_START}\n{TOC_END}\n"));
        // Behind the text: at the end.
        assert_eq!(
            inserted("## A\n", 99),
            "## A\n\n<!-- toc -->\n- [A](#a)\n<!-- /toc -->\n"
        );
    }

    #[test]
    fn existing_toc_is_updated_not_doubled() {
        let text = "<!-- toc -->\n- [Alt](#alt)\n<!-- /toc -->\n\n## Neu\n";
        let edit = insert(text, text.len()).expect("edit");
        assert_eq!(
            apply(text, &edit),
            "<!-- toc -->\n- [Neu](#neu)\n<!-- /toc -->\n\n## Neu\n"
        );
        assert_eq!(edit, update(text).expect("edit"));
    }

    #[test]
    fn current_toc_gives_none() {
        let text = "<!-- toc -->\n- [Neu](#neu)\n<!-- /toc -->\n\n## Neu\n";
        assert_eq!(update(text), None);
        assert_eq!(insert(text, 0), None);
    }

    #[test]
    fn current_toc_with_crlf_gives_none() {
        let text = "<!-- toc -->\r\n- [A](#a)\r\n<!-- /toc -->\r\n\r\n## A\r\n";
        assert_eq!(update(text), None);
    }

    #[test]
    fn no_markers_gives_no_update() {
        assert_eq!(update("## A\n"), None);
        // Opening marker without the closing one.
        assert_eq!(update("<!-- toc -->\n\n## A\n"), None);
    }

    #[test]
    fn markers_in_code_block_are_ignored() {
        let text = "```\n<!-- toc -->\n<!-- /toc -->\n```\n\n## A\n";
        assert_eq!(update(text), None);
    }

    #[test]
    fn headings_in_code_and_front_matter_do_not_count() {
        let text = "---\ntitel: x\n---\n\n<!-- toc -->\n<!-- /toc -->\n\n```\n## Code\n```\n\nSetext\n------\n";
        let out = apply(text, &update(text).expect("edit"));
        assert!(
            out.contains("<!-- toc -->\n- [Setext](#setext)\n<!-- /toc -->"),
            "{out}"
        );
    }

    #[test]
    fn single_title_before_is_left_out() {
        let text = "# Titel\n\n<!-- toc -->\n<!-- /toc -->\n\n## A\n### B\n";
        let out = apply(text, &update(text).expect("edit"));
        assert!(
            out.contains("<!-- toc -->\n- [A](#a)\n  - [B](#b)\n<!-- /toc -->"),
            "{out}"
        );
        // Only one level-1 heading before the table: title, even with more behind it.
        let two = "# Eins\n\n<!-- toc -->\n<!-- /toc -->\n\n# Zwei\n";
        let out = apply(two, &update(two).expect("edit"));
        assert!(
            out.contains("<!-- toc -->\n- [Zwei](#zwei)\n<!-- /toc -->"),
            "{out}"
        );
        // Two before the table: no title.
        let both = "# Eins\n# Zwei\n\n<!-- toc -->\n<!-- /toc -->\n";
        let out = apply(both, &update(both).expect("edit"));
        assert!(out.contains("- [Eins](#eins)\n- [Zwei](#zwei)"), "{out}");
        // A title behind the table counts as heading.
        let behind = "<!-- toc -->\n<!-- /toc -->\n\n# Titel\n## A\n";
        let out = apply(behind, &update(behind).expect("edit"));
        assert!(out.contains("- [Titel](#titel)\n  - [A](#a)"), "{out}");
    }

    #[test]
    fn level_jumps_nest_one_step() {
        let text = "<!-- toc -->\n<!-- /toc -->\n\n## A\n##### B\n### C\n## D\n";
        let out = apply(text, &update(text).expect("edit"));
        assert!(
            out.contains("- [A](#a)\n  - [B](#b)\n  - [C](#c)\n- [D](#d)\n"),
            "{out}"
        );
    }

    #[test]
    fn link_text_is_escaped() {
        let text = "<!-- toc -->\n<!-- /toc -->\n\n## [x] und \\ und `a_b`\n";
        let out = apply(text, &update(text).expect("edit"));
        assert!(out.contains("- [\\[x\\] und \\\\ und a\\_b]("), "{out}");
    }

    #[test]
    fn html_and_entities_are_escaped_empty_anchor_left_out() {
        let text = "<!-- toc -->\n<!-- /toc -->\n\n## `<x>` &amp; y\n##\n## !\n";
        let out = apply(text, &update(text).expect("edit"));
        assert!(
            out.contains("<!-- toc -->\n- [\\<x> \\& y](#x--y)\n- [!](#-1)\n<!-- /toc -->"),
            "{out}"
        );
    }

    #[test]
    fn orphaned_start_marker_keeps_text() {
        let text = "<!-- toc -->\n\n## A\n\nWichtiger Text\n";
        let once = inserted(text, text.len());
        assert!(
            once.contains("Wichtiger Text\n\n<!-- toc -->\n- [A](#a)\n<!-- /toc -->"),
            "{once}"
        );
        // The new table is current; nothing between the orphan and it is replaced.
        assert_eq!(update(&once), None);
        let edited = once.replace("## A", "## B");
        let out = apply(&edited, &update(&edited).expect("edit"));
        assert!(
            out.starts_with("<!-- toc -->\n\n## B\n\nWichtiger Text\n"),
            "{out}"
        );
        assert!(out.contains("- [B](#b)"), "{out}");
    }

    #[test]
    fn headings_without_text_are_left_out() {
        let text = "<!-- toc -->\n<!-- /toc -->\n\n##\n\n##\n\n## \\~a\\~ \\$x\\$\n";
        let out = apply(text, &update(text).expect("edit"));
        assert!(
            out.contains("<!-- toc -->\n- [\\~a\\~ \\$x\\$](#a-x)\n<!-- /toc -->"),
            "{out}"
        );
    }

    #[test]
    fn byte_order_mark_stays() {
        let text = "\u{feff}<!-- toc -->\n<!-- /toc -->\n\n## A\n";
        let out = apply(text, &update(text).expect("edit"));
        assert_eq!(
            out,
            "\u{feff}<!-- toc -->\n- [A](#a)\n<!-- /toc -->\n\n## A\n"
        );
        assert_eq!(
            inserted("\u{feff}", 1),
            "\u{feff}<!-- toc -->\n<!-- /toc -->\n"
        );
    }

    #[test]
    fn anchors_follow_gfm() {
        let text = "<!-- toc -->\n<!-- /toc -->\n\n## Überschrift mit **fett** und `code`\n## Was ist neu?\n## Was ist neu?\n## Emoji 🎉 hier\n";
        let out = apply(text, &update(text).expect("edit"));
        for anchor in [
            "(#überschrift-mit-fett-und-code)",
            "(#was-ist-neu)",
            "(#was-ist-neu-1)",
            "(#emoji--hier)",
        ] {
            assert!(out.contains(anchor), "{anchor} fehlt in {out}");
        }
    }

    #[test]
    fn positions_are_editor_units() {
        let text = "🎉\r\n\r\n<!-- toc -->\r\n<!-- /toc -->\r\n\r\n## A\r\n";
        let edit = update(text).expect("edit");
        // 🎉 is two units, each line break one.
        assert_eq!(edit.from, 4);
        assert_eq!(edit.to, 4 + TOC_START.len() + 1 + TOC_END.len());
        assert_eq!(
            editor_of(text, text.len()),
            2 + 1 + 1 + 12 + 1 + 13 + 1 + 1 + 4 + 1
        );
        assert_eq!(byte_of(text, 4), "🎉\r\n\r\n".len());
    }
}
