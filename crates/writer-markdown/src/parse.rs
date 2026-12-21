//! Reading a document with comrak.

use std::borrow::Cow;
use std::collections::HashMap;

use comrak::nodes::{AstNode, NodeValue, Sourcepos, TableAlignment};
use comrak::{Anchorizer, Arena, Options, parse_document};

use crate::model::{Alignment, Footnote, FrontMatter, Heading, Link, LinkKind, Model, Table};
use crate::position::{LineIndex, Pos};

/// The options every part of Writer reads Markdown with, so that a tool that walks the
/// tree itself (the export) reads a text the way the model does.
#[must_use]
pub fn options() -> Options<'static> {
    let mut o = Options::default();
    o.extension.strikethrough = true;
    o.extension.table = true;
    o.extension.autolink = true;
    o.extension.tasklist = true;
    o.extension.footnotes = true;
    o.extension.front_matter_delimiter = Some("---".to_owned());
    o.extension.math_dollars = true;
    o.extension.wikilinks_title_after_pipe = true;
    o.extension.ofm_callouts = true;
    o.extension.header_attributes = true;
    o
}

/// The most table cells a text may give; above, Writer reads its tables as text. Each
/// cell costs some 225 bytes in the tree, so a text at the limit binds about 25 MB, while
/// a few hundred KB of wide tables with short rows would bind gigabytes (#215).
pub const MAX_TABLE_CELLS: usize = 100_000;

/// Whether `text` may give more than [`MAX_TABLE_CELLS`] table cells, and if so the
/// 1-based line of the delimiter row with which the count passes the limit. `None` up to
/// the limit.
///
/// The count is an upper bound and never reads Markdown: each line that could be the
/// delimiter row of a table counts its `|` plus one as columns, times the lines up to the
/// next blank line or the end plus two. Such a line holds, behind blanks, tabs and `>`,
/// only `|`, `-`, `:`, blanks, tabs, vertical tabs and form feeds, with at least one `-`;
/// a line of only `-`, blanks and tabs is left out, comrak reads it as a heading line,
/// thematic break or list and opens no table there. A line is blank if it holds only
/// blanks, tabs and `>`, so that a blank line in a quote ends the table too. Lines end
/// with `\n`, `\r\n` or a single `\r`, as for comrak.
#[must_use]
pub fn too_many_table_cells(text: &str) -> Option<usize> {
    // Each run of lines without a blank one is summed up at its end with two sums over its
    // delimiter rows, so that no line is looked at more than twice and nothing is kept per
    // line: a delimiter row at index `d` with `c` columns in a run that ends at index `end`
    // counts `c * (end - d + 1)`.
    let mut total: usize = 0;
    let mut run: Option<(usize, usize)> = None; // index and byte of its first line
    let (mut columns, mut weighted) = (0u128, 0u128);
    let mut index = 0;
    for (start, line) in Lines::new(text) {
        if is_blank(line) {
            if let Some((first, from)) = run.take()
                && let Some(at) = add_run(text, &mut total, (first, from), index, columns, weighted)
            {
                return Some(at);
            }
            (columns, weighted) = (0, 0);
        } else {
            run.get_or_insert((index, start));
            if let Some(c) = delimiter_columns(line) {
                columns += c as u128;
                weighted += c as u128 * index as u128;
            }
        }
        index += 1;
    }
    let (first, from) = run?;
    add_run(text, &mut total, (first, from), index, columns, weighted)
}

/// Adds the cells of the run of lines from `first` (starting at byte `from`) to `end`
/// (exclusive) to `total`. If they pass [`MAX_TABLE_CELLS`], the 1-based line of the
/// delimiter row with which they do, found by reading the run once more.
fn add_run(
    text: &str,
    total: &mut usize,
    (first, from): (usize, usize),
    end: usize,
    columns: u128,
    weighted: u128,
) -> Option<usize> {
    let cells = columns * (end as u128 + 1) - weighted;
    if (*total as u128) + cells <= MAX_TABLE_CELLS as u128 {
        *total += usize::try_from(cells).unwrap_or(usize::MAX);
        return None;
    }
    for ((_, line), index) in Lines::new(&text[from..]).zip(first..end) {
        if let Some(c) = delimiter_columns(line) {
            *total = total.saturating_add(c.saturating_mul(end - index + 1));
            if *total > MAX_TABLE_CELLS {
                return Some(index + 1);
            }
        }
    }
    None
}

/// The most line breaks and ASCII punctuation marks a text may hold together; above,
/// Writer reads it as plain text. Each of them costs at most some 750 bytes in the tree,
/// so a text at the limit binds about 75 MB, while 4 MB of short lines or of `*a* `
/// would bind more than a gigabyte (#272). Ordinary prose holds about one per 16 bytes,
/// so the limit lies near 1.6 MB of it.
pub const MAX_MARKS: usize = 100_000;

/// Whether `text` holds more than [`MAX_MARKS`] line breaks and ASCII punctuation marks,
/// and if so the 1-based line of the mark with which the count passes the limit. `None`
/// up to the limit.
///
/// A line break is `\n`, `\r\n` or a single `\r` and counts once; it belongs to the line
/// it ends. Every byte for which `u8::is_ascii_punctuation` holds counts too: all that
/// comrak reads as markup starts with a line or such a mark. So does a `w` behind a `w`:
/// looking for `www.`, comrak keeps a node for each of a run of them.
#[must_use]
pub fn too_many_marks(text: &str) -> Option<usize> {
    let before = &text[..marks(text).nth(MAX_MARKS)?];
    let open = !before.is_empty() && !before.ends_with(['\n', '\r']);
    Some(Lines::new(before).count() + usize::from(!open))
}

/// Where the marks of `text` stand that [`too_many_marks`] counts, in bytes; for `\r\n`
/// the `\r`.
pub fn marks(text: &str) -> impl Iterator<Item = usize> {
    let mut before = 0;
    text.bytes().enumerate().filter_map(move |(at, b)| {
        let counts = match b {
            b'\n' => before != b'\r',
            b'\r' => true,
            b'w' => before == b'w',
            _ => b.is_ascii_punctuation(),
        };
        before = b;
        counts.then_some(at)
    })
}

/// [`options`] for reading `text`: without tables if `text` may give more than
/// [`MAX_TABLE_CELLS`] cells ([`too_many_table_cells`]).
#[must_use]
pub fn options_for(text: &str) -> Options<'static> {
    let mut o = options();
    limit_tables(&mut o, text);
    o
}

/// Switches tables off in `options` if `text` may give too many cells.
fn limit_tables(options: &mut Options<'_>, text: &str) {
    if too_many_table_cells(text).is_some() {
        options.extension.table = false;
    }
}

/// The lines of a text with the byte each starts at, without their line breaks `\n`,
/// `\r\n` or `\r`. A text that ends with a line break has no empty line behind it.
struct Lines<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = (usize, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let start = self.at;
        let rest = self.text.get(start..).filter(|r| !r.is_empty())?;
        let (len, brk) = match rest.find(['\n', '\r']) {
            Some(i) if rest[i..].starts_with("\r\n") => (i, 2),
            Some(i) => (i, 1),
            None => (rest.len(), 0),
        };
        self.at = start + len + brk;
        Some((start, &rest[..len]))
    }
}

/// Whether a line holds only blanks, tabs and `>`.
fn is_blank(line: &str) -> bool {
    line.bytes().all(|b| matches!(b, b' ' | b'\t' | b'>'))
}

/// The columns, `|` plus one, if `line` could be the delimiter row of a table. comrak
/// takes vertical tab and form feed as blanks there too, and they keep a line of `-` from
/// being a heading line, so they count.
fn delimiter_columns(line: &str) -> Option<usize> {
    let rest = line.trim_start_matches([' ', '\t', '>']);
    let only = rest
        .bytes()
        .all(|b| matches!(b, b'|' | b'-' | b':' | b' ' | b'\t' | 0x0b | 0x0c));
    let dashes_only = rest.bytes().all(|b| matches!(b, b'-' | b' ' | b'\t'));
    (only && rest.contains('-') && !dashes_only)
        .then(|| rest.bytes().filter(|&b| b == b'|').count() + 1)
}

/// The tree of `body` as comrak reads it, with [`trim_closing_line`] applied first. Line
/// numbers and the columns up to the closing `---` stay those of `body`.
pub(crate) fn tree<'a>(arena: &'a Arena<'a>, body: &str) -> &'a AstNode<'a> {
    tree_with(arena, body, &options())
}

/// [`tree`] with the footnote definitions where they stand, also those without a
/// reference, instead of at the end of the tree or left out.
pub(crate) fn tree_in_place<'a>(arena: &'a Arena<'a>, body: &str) -> &'a AstNode<'a> {
    let mut options = options();
    options.parse.leave_footnote_definitions = true;
    tree_with(arena, body, &options)
}

fn tree_with<'a>(arena: &'a Arena<'a>, body: &str, options: &Options) -> &'a AstNode<'a> {
    // The callers have passed over one byte order mark already, comrak passes over one more.
    let open = fields_start_behind(body, 1);
    let trimmed = trim_behind(body, open);
    // Above the limit only the front matter is read, the rest is plain text.
    let trimmed = if too_many_marks(&trimmed).is_some() {
        Cow::Borrowed(&trimmed[..front_matter_end(&trimmed, open)])
    } else {
        trimmed
    };
    let mut options = options.clone();
    limit_tables(&mut options, &trimmed);
    parse_document(arena, &trimmed, &options)
}

/// The byte behind the closing line `---` of the front matter of `markdown` whose fields
/// start at byte `open`, with its line break; 0 without front matter or if it is not
/// closed.
fn front_matter_end(markdown: &str, open: Option<usize>) -> usize {
    open.and_then(|open| closing_line(markdown, open))
        .map_or(0, |(at, line)| at + line.len())
}

/// The closing line of the front matter whose fields start at byte `open`: where it
/// starts, and the line with its line break. As for comrak it is the first `---` behind
/// the line that follows the opening one, but blanks and tabs may follow it.
fn closing_line(markdown: &str, open: usize) -> Option<(usize, &str)> {
    let mut at = open;
    for (number, line) in markdown[open..].split_inclusive('\n').enumerate() {
        if number > 0 && without_break(line).trim_end_matches([' ', '\t']) == "---" {
            return Some((at, line));
        }
        at += line.len();
    }
    None
}

/// `line` without the line break `\n` or `\r\n` at its end.
fn without_break(line: &str) -> &str {
    line.strip_suffix("\r\n")
        .or_else(|| line.strip_suffix('\n'))
        .unwrap_or(line)
}

/// `markdown` without the blanks and tabs behind the closing line `---` of its front
/// matter, which comrak does not accept. As for comrak, the closing line is the first
/// `---` behind the line that follows the opening one; the opening line is the one
/// [`fields_start`] finds.
pub fn trim_closing_line(markdown: &str) -> Cow<'_, str> {
    trim_behind(markdown, fields_start(markdown))
}

/// [`trim_closing_line`] for front matter whose fields start at byte `open`.
fn trim_behind(markdown: &str, open: Option<usize>) -> Cow<'_, str> {
    let Some((at, line)) = open.and_then(|open| closing_line(markdown, open)) else {
        return Cow::Borrowed(markdown);
    };
    let content = without_break(line);
    if content == "---" {
        return Cow::Borrowed(markdown);
    }
    Cow::Owned([&markdown[..at + 3], &markdown[at + content.len()..]].concat())
}

/// Where the line behind the opening line `---` of a file starts, in bytes. The opening
/// line has nothing behind `---` and stands at the start, behind at most two byte order
/// marks: [`parse`] and comrak each pass over one.
#[must_use]
pub fn fields_start(markdown: &str) -> Option<usize> {
    fields_start_behind(markdown, 2)
}

/// [`fields_start`] behind at most `marks` byte order marks.
fn fields_start_behind(markdown: &str, marks: usize) -> Option<usize> {
    let mut text = markdown;
    for _ in 0..marks {
        text = text.strip_prefix('\u{feff}').unwrap_or(text);
    }
    let rest = text.strip_prefix("---")?;
    let brk = ["\n", "\r\n"].into_iter().find(|b| rest.starts_with(b))?;
    Some(markdown.len() - text.len() + 3 + brk.len())
}

/// Reads a document. Never fails: whatever is not Markdown is text.
pub fn parse(text: &str) -> Model {
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let index = LineIndex::new(body, has_bom);
    let arena = Arena::new();
    let root = tree(&arena, body);
    let pos = |sp: Sourcepos| {
        index.pos_of(
            (sp.start.line, sp.start.column),
            (sp.end.line, sp.end.column),
        )
    };

    let mut model = Model::default();
    let mut anchorizer = Anchorizer::new();
    let mut footnotes: Vec<Footnote> = Vec::new();
    let mut references: Vec<(String, Pos)> = Vec::new();

    for node in root.descendants() {
        let ast = node.data();
        match &ast.value {
            NodeValue::Heading(h) => {
                let text = plain_text(node);
                let anchor = match ast.attrs.as_ref().and_then(|a| a.id.clone()) {
                    Some(id) => id,
                    None => anchorizer.anchorize(&text),
                };
                model.headings.push(Heading {
                    level: h.level,
                    text,
                    anchor,
                    pos: pos(ast.sourcepos),
                    section: pos(ast.sourcepos),
                });
            }
            NodeValue::Link(l) => {
                model
                    .links
                    .push(link(LinkKind::Link, l, node, pos(ast.sourcepos)))
            }
            NodeValue::Image(l) => {
                model
                    .links
                    .push(link(LinkKind::Image, l, node, pos(ast.sourcepos)))
            }
            NodeValue::WikiLink(w) => model.links.push(Link {
                kind: if w.embed {
                    LinkKind::Embed
                } else {
                    LinkKind::WikiLink
                },
                target: w.url.clone(),
                title: None,
                text: plain_text(node),
                pos: pos(ast.sourcepos),
            }),
            NodeValue::FootnoteDefinition(d) => footnotes.push(Footnote {
                label: d.name.clone(),
                definition: pos(ast.sourcepos),
                references: Vec::new(),
            }),
            NodeValue::FootnoteReference(r) => {
                references.push((r.name.clone(), pos(ast.sourcepos)));
            }
            NodeValue::Table(t) => model.tables.push(Table {
                pos: pos(ast.sourcepos),
                alignments: t.alignments.iter().map(alignment).collect(),
                rows: node
                    .children()
                    .map(|row| {
                        row.children()
                            .map(|cell| cell_pos(&index, cell.data().sourcepos))
                            .collect()
                    })
                    .collect(),
            }),
            NodeValue::FrontMatter(_) => {
                model.front_matter = front_matter(&index, pos(ast.sourcepos));
            }
            _ => {}
        }
    }

    // The first definition of a label takes its references, as before with a search.
    let mut by_label: HashMap<&str, usize> = HashMap::with_capacity(footnotes.len());
    for (i, f) in footnotes.iter().enumerate() {
        by_label.entry(f.label.as_str()).or_insert(i);
    }
    let found: Vec<(usize, Pos)> = references
        .into_iter()
        .filter_map(|(label, at)| by_label.get(label.as_str()).map(|&i| (i, at)))
        .collect();
    drop(by_label);
    for (i, at) in found {
        footnotes[i].references.push(at);
    }
    model.footnotes = footnotes;
    // comrak moves footnote definitions to the end of the tree.
    model.links.sort_by_key(|l| l.pos.bytes.start);
    model.footnotes.sort_by_key(|f| f.definition.bytes.start);
    add_sections(&mut model.headings, &index);
    model
}

fn link<'a>(kind: LinkKind, l: &comrak::nodes::NodeLink, node: &'a AstNode<'a>, pos: Pos) -> Link {
    Link {
        kind,
        target: l.url.clone(),
        title: (!l.title.is_empty()).then(|| l.title.clone()),
        text: plain_text(node),
        pos,
    }
}

fn alignment(a: &TableAlignment) -> Alignment {
    match a {
        TableAlignment::None => Alignment::None,
        TableAlignment::Left => Alignment::Left,
        TableAlignment::Center => Alignment::Center,
        TableAlignment::Right => Alignment::Right,
    }
}

/// Text of a node and everything below it, without markup.
pub(crate) fn plain_text<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for child in node.descendants() {
        match &child.data().value {
            NodeValue::Text(t) => out.push_str(t),
            NodeValue::Code(c) => out.push_str(&c.literal),
            NodeValue::Math(m) => out.push_str(&m.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// Cell without blanks at its edges.
fn cell_pos(index: &LineIndex<'_>, sp: Sourcepos) -> Pos {
    let whole = index.pos_of(
        (sp.start.line, sp.start.column),
        (sp.end.line, sp.end.column),
    );
    let body = index.body();
    let base = index.byte_base();
    let (start, end) = (whole.bytes.start - base, whole.bytes.end - base);
    let cell = &body[start..end];
    let lead = cell.len() - cell.trim_start().len();
    let trimmed = cell.trim();
    // comrak pads short rows with cells that point at the closing pipe.
    if trimmed.is_empty() || trimmed == "|" {
        index.pos(start, start)
    } else {
        index.pos(start + lead, start + lead + trimmed.len())
    }
}

fn front_matter(index: &LineIndex<'_>, whole: Pos) -> Option<FrontMatter> {
    let base = index.byte_base();
    let body = index.body();
    let (start, end) = (whole.bytes.start - base, whole.bytes.end - base);
    let block = body.get(start..end)?;
    let first_end = block.find(['\n', '\r'])?;
    let after_first = first_end
        + if block[first_end..].starts_with("\r\n") {
            2
        } else {
            1
        };
    let last_start = block.rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let content_end = if last_start <= after_first {
        after_first
    } else {
        // Cut the line break before the closing delimiter.
        let mut e = last_start - 1;
        if block[..last_start].ends_with("\r\n") {
            e -= 1;
        }
        e.max(after_first)
    };
    Some(FrontMatter {
        pos: index.pos(start, end),
        content: index.pos(start + after_first, start + content_end),
        text: block[after_first..content_end].to_owned(),
    })
}

fn add_sections(headings: &mut [Heading], index: &LineIndex<'_>) {
    let base = index.byte_base();
    let total = index.body().len();
    for i in 0..headings.len() {
        let level = headings[i].level;
        let start = headings[i].pos.bytes.start - base;
        let end = headings[i + 1..]
            .iter()
            .find(|h| h.level <= level)
            .map_or(total, |h| index.line_start(h.pos.bytes.start - base));
        headings[i].section = index.pos(start, end.max(start));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_MARKS, MAX_TABLE_CELLS, options_for, parse, too_many_marks, too_many_table_cells,
    };

    #[test]
    fn counts_line_breaks_and_punctuation_up_to_the_limit() {
        let at_limit = "x\n".repeat(MAX_MARKS);
        assert_eq!(too_many_marks(&at_limit), None);
        assert_eq!(too_many_marks(&format!("{at_limit}x")), None);
        // The mark beyond the limit stands on the line behind the last counted break.
        assert_eq!(
            too_many_marks(&format!("{at_limit}x.")),
            Some(MAX_MARKS + 1)
        );
        // `\r\n` is one break, a single `\r` one too.
        assert_eq!(too_many_marks(&"x\r\n".repeat(MAX_MARKS)), None);
        let mixed = format!(
            "{}{}",
            "x\r".repeat(MAX_MARKS / 2),
            "x\r\n".repeat(MAX_MARKS / 2)
        );
        assert_eq!(too_many_marks(&mixed), None);
        assert_eq!(too_many_marks(&format!("{mixed}\n")), Some(MAX_MARKS + 1));
        // Punctuation on a single line counts as well, letters and other bytes do not.
        assert_eq!(too_many_marks(&"*a* ".repeat(MAX_MARKS / 2)), None);
        assert_eq!(too_many_marks(&"*a* ".repeat(MAX_MARKS / 2 + 1)), Some(1));
        assert_eq!(too_many_marks(&"aä\t „“ ".repeat(MAX_MARKS)), None);
    }

    #[test]
    fn a_text_beyond_the_limit_keeps_only_its_front_matter() {
        let body = format!("# Kapitel\n\n[a](b) *x*\n\n{}", "x\n".repeat(MAX_MARKS));
        let text = format!("---\ntitel: T\n---\n{body}");
        let model = parse(&text);
        assert!(model.front_matter.is_some());
        assert!(model.headings.is_empty());
        assert!(model.links.is_empty());
        // Blanks behind the closing line, a byte order mark and `\r\n` change nothing.
        let text = format!("\u{feff}---\ntitel: T\n--- \t\n{body}").replace('\n', "\r\n");
        assert!(parse(&text).front_matter.is_some());
        let model = parse(&body);
        assert!(model.front_matter.is_none());
        assert!(model.headings.is_empty());
        // Up to the limit it is Markdown.
        let below = format!(
            "---\ntitel: T\n---\n# Kapitel\n\n{}",
            "x\n".repeat(MAX_MARKS / 2)
        );
        assert_eq!(parse(&below).headings.len(), 1);
    }

    #[test]
    fn formatting_a_text_beyond_the_limit_changes_nothing() {
        let text = format!("# Kapitel\n\n\n\n* a\n{}", "x\n".repeat(MAX_MARKS));
        let rules = crate::FormatRules::default();
        assert!(!crate::format(&text, &rules).changed);
        let below = format!("# Kapitel\n\n\n\n* a\n{}", "x\n".repeat(10));
        assert!(crate::format(&below, &rules).changed);
    }

    /// A table of `columns` columns and `rows` rows of one cell each.
    fn table(columns: usize, rows: usize, brk: &str) -> String {
        let mut t = format!("|{}{brk}", "a|".repeat(columns));
        t.push_str(&format!("|{}{brk}", "-|".repeat(columns)));
        for _ in 0..rows {
            t.push_str(&format!("x{brk}"));
        }
        t
    }

    #[test]
    fn small_tables_stay_tables() {
        let text = format!("# Kapitel\n\n{}\nText\n", table(3, 4, "\n"));
        assert_eq!(too_many_table_cells(&text), None);
        assert!(options_for(&text).extension.table);
        assert_eq!(parse(&text).tables.len(), 1);
    }

    #[test]
    fn counts_up_to_the_limit_and_names_the_line_beyond() {
        // `|-|-|-|` counts 5 columns (4 `|` plus one), times (rows + 2).
        let rows = MAX_TABLE_CELLS / 5 - 2;
        let at_limit = table(3, rows, "\n");
        assert_eq!(too_many_table_cells(&at_limit), None);
        let beyond = format!("{at_limit}\n# Mehr\n\n{}", table(3, 0, "\n"));
        // The second delimiter row: lines of the first table, the blank, heading, blank,
        // header row.
        assert_eq!(too_many_table_cells(&beyond), Some(rows + 2 + 4 + 1));
        assert!(!options_for(&beyond).extension.table);
        assert!(parse(&beyond).tables.is_empty());
    }

    #[test]
    fn wide_tables_with_short_rows_are_read_as_text() {
        let mut text = String::from("# Kapitel\n\n");
        for _ in 0..25 {
            text.push_str(&table(1000, 500, "\n"));
            text.push('\n');
        }
        // Below the limit on marks: it is the limit on cells that counts.
        assert_eq!(too_many_marks(&text), None);
        assert_eq!(too_many_table_cells(&text), Some(4));
        assert!(parse(&text).tables.is_empty());
    }

    #[test]
    fn a_line_of_dashes_alone_opens_no_table() {
        let rows = "x\n".repeat(MAX_TABLE_CELLS);
        for line in ["---", "-", "- -", "-\t-", " --- "] {
            let text = format!("---\ntitel: T\n---\na\n{line}\n{rows}");
            assert_eq!(too_many_table_cells(&text), None, "{line:?}");
        }
    }

    #[test]
    fn delimiter_rows_without_bar_or_with_odd_blanks_count() {
        let rows = "x\n".repeat(MAX_TABLE_CELLS);
        for line in [":-", "-:", ":-:", "\u{b}-", "-\u{c}", "> :-"] {
            let text = format!("a\n{line}\n{rows}");
            assert_eq!(too_many_table_cells(&text), Some(2), "{line:?}");
        }
        // A vertical tab in each cell of a wide delimiter row.
        let mut text = format!("|{}\n|{}\n", "a|".repeat(1000), "-\u{b}|".repeat(1000));
        text.push_str(&"x\n".repeat(500));
        assert_eq!(too_many_table_cells(&text), Some(2));
        assert!(parse(&text).tables.is_empty());
    }

    #[test]
    fn many_delimiter_rows_before_a_long_line_are_counted_once() {
        let mut text = String::from("a\n");
        text.push_str(&":-\n".repeat(400));
        text.push_str(&" ".repeat(4 * 1024 * 1024));
        text.push_str("x\n");
        let start = std::time::Instant::now();
        assert_eq!(too_many_table_cells(&text), None);
        // Reading the long line again for each delimiter row took seconds in a debug build.
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn every_line_break_counts() {
        for brk in ["\r\n", "\r"] {
            let text = table(99, 1000, brk);
            assert_eq!(too_many_table_cells(&text), Some(2), "{brk:?}");
        }
    }

    #[test]
    fn a_blank_line_in_a_quote_ends_the_table() {
        let rows = MAX_TABLE_CELLS / 100;
        let mut text = String::from("> |a|\n> |-|\n> x\n>\n");
        for _ in 0..rows {
            text.push_str("> y\n");
        }
        assert_eq!(too_many_table_cells(&text), None);
        let mut text = String::from("> |a|\n> |-|\n");
        for _ in 0..MAX_TABLE_CELLS / 2 {
            text.push_str("> y\n");
        }
        assert_eq!(too_many_table_cells(&text), Some(2));
    }
}
