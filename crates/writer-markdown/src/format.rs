//! Formatter: unifies bullets, headings, blank lines and tables.
//!
//! The formatter never rewrites the document. Each rule changes only the
//! places it is about, as replacements of byte ranges. Afterwards the
//! structure of the result is compared with the original (comrak's XML
//! without positions, plus the front matter): a rule that would change more
//! than the form is skipped.

use comrak::nodes::{AstNode, ListType, NodeValue, Sourcepos, TableAlignment};
use comrak::{Arena, format_xml, parse_document};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

use crate::parse::options;

/// Character for bullet list items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Bullet {
    /// `-`
    #[default]
    Dash,
    /// `*`
    Star,
    /// `+`
    Plus,
    /// Leave bullets as they are.
    Keep,
}

impl Bullet {
    fn byte(self) -> Option<u8> {
        match self {
            Self::Dash => Some(b'-'),
            Self::Star => Some(b'*'),
            Self::Plus => Some(b'+'),
            Self::Keep => None,
        }
    }
}

/// Style of headings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeadingStyle {
    /// `#` in front, no closing `#`; underlined headings become `#` headings.
    #[default]
    Atx,
    /// Leave headings as they are.
    Keep,
}

/// Rules of the formatter. The default unifies everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatRules {
    pub bullet: Bullet,
    pub headings: HeadingStyle,
    /// Exactly one blank line between top-level blocks, none at the start,
    /// one line break at the end.
    pub blank_lines: bool,
    /// Align the columns of tables.
    pub tables: bool,
}

impl Default for FormatRules {
    fn default() -> Self {
        Self {
            bullet: Bullet::Dash,
            headings: HeadingStyle::Atx,
            blank_lines: true,
            tables: true,
        }
    }
}

/// One rule of the formatter, as reported in [`FormatOutcome::skipped`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatRule {
    Bullets,
    Headings,
    BlankLines,
    Tables,
}

impl FormatRule {
    /// Order in which the rules are applied one by one.
    const ALL: [Self; 4] = [
        Self::Bullets,
        Self::Headings,
        Self::Tables,
        Self::BlankLines,
    ];

    fn enabled(self, rules: &FormatRules) -> bool {
        match self {
            Self::Bullets => rules.bullet != Bullet::Keep,
            Self::Headings => rules.headings != HeadingStyle::Keep,
            Self::BlankLines => rules.blank_lines,
            Self::Tables => rules.tables,
        }
    }
}

/// Result of [`format`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatOutcome {
    /// The formatted text (the original if nothing changed).
    pub text: String,
    /// `text` differs from the original.
    pub changed: bool,
    /// Rules left out because they would have changed the content.
    pub skipped: Vec<FormatRule>,
}

/// Formats `text` after `rules`. Never fails: in the worst case the text
/// comes back unchanged, with the rules that were left out in `skipped`.
#[must_use]
pub fn format(text: &str, rules: &FormatRules) -> FormatOutcome {
    let reference = |body: &str| {
        let before = structure(body);
        move |candidate: &str| structure(candidate) == before
    };
    run(text, rules, reference)
}

/// [`format`] with the check passed in: `keeps(body)` gives a test whether
/// a candidate keeps the content of `body`.
fn run<F: Fn(&str) -> bool>(
    text: &str,
    rules: &FormatRules,
    keeps: impl Fn(&str) -> F,
) -> FormatOutcome {
    let (bom, body) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let enabled: Vec<FormatRule> = FormatRule::ALL
        .into_iter()
        .filter(|r| r.enabled(rules))
        .collect();
    let same = keeps(body);

    let mut skipped = Vec::new();
    let mut result = body.to_owned();
    // Usual case: all rules on one parse, checked once.
    let together = apply(body, rules, &enabled);
    if together.as_deref().is_some_and(&same) {
        if let Some(t) = together {
            result = t;
        }
    } else {
        // Rule by rule, keeping only those that leave the structure as it is.
        for rule in enabled {
            match apply(&result, rules, &[rule]) {
                Some(candidate) if same(&candidate) => result = candidate,
                _ => skipped.push(rule),
            }
        }
    }

    let changed = result != body;
    FormatOutcome {
        text: if changed {
            format!("{bom}{result}")
        } else {
            text.to_owned()
        },
        changed,
        skipped,
    }
}

/// What has to stay the same: the tree without positions and the front matter.
fn structure(body: &str) -> (String, Option<String>) {
    let arena = Arena::new();
    let root = parse_document(&arena, body, &options());
    let mut xml = String::new();
    // Writing into a String does not fail; on error the comparison fails safely.
    if format_xml(root, &options(), &mut xml).is_err() {
        xml.clear();
        xml.push('\u{0}');
    }
    let front = root.children().find_map(|n| match &n.data().value {
        NodeValue::FrontMatter(f) => Some(f.clone()),
        _ => None,
    });
    (xml, front)
}

/// A replacement of `body[start..end]`.
struct Edit {
    start: usize,
    end: usize,
    text: String,
}

/// Applies `rules` on one parse of `body`. `None` if edits overlap.
fn apply(body: &str, rules: &FormatRules, which: &[FormatRule]) -> Option<String> {
    let arena = Arena::new();
    let root = parse_document(&arena, body, &options());
    let lines = Lines::new(body);
    let mut edits = Vec::new();
    for rule in which {
        match rule {
            FormatRule::Bullets => {
                if let Some(target) = rules.bullet.byte() {
                    bullets(root, &lines, target, &mut edits);
                }
            }
            FormatRule::Headings => headings(root, &lines, &mut edits),
            FormatRule::Tables => tables(root, &lines, &mut edits),
            FormatRule::BlankLines => blank_lines(root, &lines, &mut edits),
        }
    }
    edits.sort_by_key(|e| (e.start, e.end));
    if edits.windows(2).any(|w| w[0].end > w[1].start) {
        return None;
    }
    let mut out = String::with_capacity(body.len());
    let mut at = 0;
    for e in &edits {
        out.push_str(body.get(at..e.start)?);
        out.push_str(&e.text);
        at = e.end;
    }
    out.push_str(body.get(at..)?);
    Some(out)
}

/// Lines of the text: start and end of the content (without line break).
struct Lines<'a> {
    body: &'a str,
    starts: Vec<usize>,
    ends: Vec<usize>,
    /// Line break used for inserted lines.
    newline: &'static str,
}

impl<'a> Lines<'a> {
    fn new(body: &'a str) -> Self {
        let bytes = body.as_bytes();
        let (mut starts, mut ends) = (vec![0], Vec::new());
        let mut newline = None;
        let mut i = 0;
        while i < bytes.len() {
            let len = match bytes[i] {
                b'\n' => 1,
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
                b'\r' => 1,
                _ => {
                    i += 1;
                    continue;
                }
            };
            newline.get_or_insert(match &body[i..i + len] {
                "\r\n" => "\r\n",
                "\r" => "\r",
                _ => "\n",
            });
            ends.push(i);
            i += len;
            starts.push(i);
        }
        ends.push(bytes.len());
        Lines {
            body,
            starts,
            ends,
            newline: newline.unwrap_or("\n"),
        }
    }

    fn count(&self) -> usize {
        self.starts.len()
    }

    /// Start of the 1-based `line`.
    fn start(&self, line: usize) -> usize {
        self.starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.body.len())
    }

    /// End of the content of the 1-based `line`.
    fn end(&self, line: usize) -> usize {
        self.ends
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.body.len())
    }

    fn text(&self, line: usize) -> &'a str {
        self.body
            .get(self.start(line)..self.end(line))
            .unwrap_or("")
    }

    /// Only spaces and tabs count as blank, as in Markdown.
    fn is_blank(&self, line: usize) -> bool {
        trim_blank(self.text(line)).is_empty()
    }

    /// Line break after the 1-based `line`. The last line has none: then
    /// the one before it, in a single line the first of the text.
    fn newline_after(&self, line: usize) -> &'a str {
        match (self.ends.get(line.wrapping_sub(1)), self.starts.get(line)) {
            (Some(&end), Some(&next)) => self.body.get(end..next).unwrap_or(self.newline),
            _ if line > 1 => self.newline_after(line - 1),
            _ => self.newline,
        }
    }

    /// Byte offset of a 1-based line and column (column in bytes).
    fn byte(&self, line: usize, column: usize) -> usize {
        (self.start(line) + column.saturating_sub(1)).min(self.end(line))
    }
}

/// Cuts spaces and tabs at both ends; other Unicode spaces are text in Markdown.
fn trim_blank(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

fn is_bullet_list(node: &AstNode<'_>) -> bool {
    matches!(&node.data().value, NodeValue::List(l) if l.list_type == ListType::Bullet)
}

fn bullets<'a>(root: &'a AstNode<'a>, lines: &Lines<'_>, target: u8, edits: &mut Vec<Edit>) {
    let bytes = lines.body.as_bytes();
    for node in root.descendants() {
        let current = match &node.data().value {
            NodeValue::List(l) if l.list_type == ListType::Bullet => l.bullet_char,
            _ => continue,
        };
        if current == target {
            continue;
        }
        // Lists that only differ in their bullet would merge.
        if node.previous_sibling().is_some_and(is_bullet_list)
            || node.next_sibling().is_some_and(is_bullet_list)
        {
            continue;
        }
        let mut markers = Vec::new();
        for item in node.children() {
            let sp = item.data().sourcepos;
            let mut at = lines.byte(sp.start.line, sp.start.column);
            while at < bytes.len() && matches!(bytes[at], b' ' | b'\t') {
                at += 1;
            }
            if bytes.get(at) != Some(&current) {
                markers.clear();
                break;
            }
            markers.push(at);
        }
        for at in markers {
            edits.push(Edit {
                start: at,
                end: at + 1,
                text: char::from(target).to_string(),
            });
        }
    }
}

fn headings<'a>(root: &'a AstNode<'a>, lines: &Lines<'_>, edits: &mut Vec<Edit>) {
    for node in root.descendants() {
        let (level, setext, closed) = match &node.data().value {
            NodeValue::Heading(h) => (h.level, h.setext, h.closed),
            _ => continue,
        };
        let sp = node.data().sourcepos;
        if setext {
            let top_level = node
                .parent()
                .is_some_and(|p| matches!(p.data().value, NodeValue::Document));
            if !top_level || sp.end.line != sp.start.line + 1 {
                continue;
            }
            let content = trim_blank(lines.text(sp.start.line));
            // A closing `#` would be cut off as closing sequence.
            if content.is_empty() || content.ends_with('#') {
                continue;
            }
            edits.push(Edit {
                start: lines.start(sp.start.line),
                end: lines.end(sp.end.line),
                text: format!("{} {content}", "#".repeat(usize::from(level))),
            });
        } else if closed {
            let start = lines.byte(sp.start.line, sp.start.column);
            let end = lines.end(sp.start.line);
            let line = &lines.body[start..end];
            let trimmed = line.trim_end_matches([' ', '\t']);
            let before = trimmed.trim_end_matches('#');
            if before.len() == trimmed.len() || !before.ends_with([' ', '\t']) {
                continue;
            }
            let keep = before.trim_end_matches([' ', '\t']).len();
            edits.push(Edit {
                start: start + keep,
                end,
                text: String::new(),
            });
        }
    }
}

/// East Asian wide ranges counted as 2, the same as the table editor of the
/// editor surface (`editor/src/table/model.ts`, `cellWidth`).
const WIDE: [(u32, u32); 8] = [
    (0x1100, 0x115f),
    (0x2e80, 0xa4cf),
    (0xac00, 0xd7a3),
    (0xf900, 0xfaff),
    (0xfe30, 0xfe4f),
    (0xff00, 0xff60),
    (0xffe0, 0xffe6),
    (0x20000, 0x3fffd),
];

/// Width of a cell in columns of a fixed-width font: each grapheme counts
/// 1, emoji in picture form and East Asian wide characters count 2 (rules
/// of the table editor, `editor/README.md`, section Tabellen).
fn width(text: &str) -> usize {
    text.graphemes(true)
        .map(|g| {
            let code = g.chars().next().map_or(0, u32::from);
            let wide = WIDE.iter().any(|&(lo, hi)| (lo..=hi).contains(&code))
                || g.chars().any(emoji_presentation)
                || g.chars()
                    .zip(g.chars().skip(1))
                    .any(|(c, next)| next == '\u{fe0f}' && extended_pictographic(c));
            if wide { 2 } else { 1 }
        })
        .sum()
}

/// Close to the Unicode property `Extended_Pictographic`: the blocks of
/// symbols and emoji plus the single symbols outside them.
fn extended_pictographic(c: char) -> bool {
    matches!(u32::from(c),
        0xa9 | 0xae | 0x203c | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x2199 | 0x21a9..=0x21aa
        | 0x231a..=0x231b | 0x2328 | 0x2388 | 0x23cf | 0x23e9..=0x23f3 | 0x23f8..=0x23fa
        | 0x24c2 | 0x25aa..=0x25ab | 0x25b6 | 0x25c0 | 0x25fb..=0x25fe | 0x2600..=0x27bf
        | 0x2934..=0x2935 | 0x2b05..=0x2b07 | 0x2b1b..=0x2b1c | 0x2b50 | 0x2b55 | 0x3030
        | 0x303d | 0x3297 | 0x3299 | 0x1f000..=0x1faff | 0x1fc00..=0x1fffd)
}

/// Close to `Emoji_Presentation`: pictographs a fixed-width font shows two
/// columns wide by default, and the regional indicators of flags.
fn emoji_presentation(c: char) -> bool {
    matches!(u32::from(c), 0x1f1e6..=0x1f1ff)
        || (extended_pictographic(c) && UnicodeWidthChar::width(c) == Some(2))
}

fn pad(text: &str, width_: usize, align: TableAlignment) -> String {
    let gap = width_.saturating_sub(width(text));
    let lead = match align {
        TableAlignment::Right => gap,
        TableAlignment::Center => gap / 2,
        _ => 0,
    };
    format!("{}{text}{}", " ".repeat(lead), " ".repeat(gap - lead))
}

fn delimiter(width_: usize, align: TableAlignment) -> String {
    match align {
        TableAlignment::Left => format!(":{}", "-".repeat(width_ - 1)),
        TableAlignment::Right => format!("{}:", "-".repeat(width_ - 1)),
        TableAlignment::Center => format!(":{}:", "-".repeat(width_ - 2)),
        TableAlignment::None => "-".repeat(width_),
    }
}

fn cell<'s>(row: &[&'s str], c: usize) -> &'s str {
    row.get(c).copied().unwrap_or("")
}

/// Raw text of a cell, trimmed; padding cells of short rows are empty.
fn cell_text<'b>(lines: &Lines<'b>, sp: Sourcepos) -> Option<&'b str> {
    if sp.start.line == 0 || sp.start.line != sp.end.line {
        return None;
    }
    let start = lines.byte(sp.start.line, sp.start.column);
    let end = (lines.byte(sp.end.line, sp.end.column) + 1).min(lines.end(sp.end.line));
    let text = trim_blank(lines.body.get(start..end.max(start))?);
    Some(if text == "|" { "" } else { text })
}

fn tables<'a>(root: &'a AstNode<'a>, lines: &Lines<'_>, edits: &mut Vec<Edit>) {
    for node in root.children() {
        let alignments = match &node.data().value {
            NodeValue::Table(t) => t.alignments.clone(),
            _ => continue,
        };
        let sp = node.data().sourcepos;
        if sp.start.column != 1 {
            continue;
        }
        if let Some(new) = table_lines(node, lines, &alignments) {
            for (line, text) in new {
                if lines.text(line) != text {
                    edits.push(Edit {
                        start: lines.start(line),
                        end: lines.end(line),
                        text,
                    });
                }
            }
        }
    }
}

/// New text per line of a table; `None` if the table is left alone.
fn table_lines<'a>(
    node: &'a AstNode<'a>,
    lines: &Lines<'_>,
    alignments: &[TableAlignment],
) -> Option<Vec<(usize, String)>> {
    let cols = alignments.len().max(1);
    let mut rows: Vec<(usize, Vec<&str>)> = Vec::new();
    for row in node.children() {
        let sp = row.data().sourcepos;
        if sp.start.line != sp.end.line {
            return None;
        }
        let mut cells = Vec::new();
        let mut last_end = lines.start(sp.start.line);
        for cell in row.children() {
            let csp = cell.data().sourcepos;
            if csp.start.line != sp.start.line {
                return None;
            }
            cells.push(cell_text(lines, csp)?);
            last_end = last_end
                .max((lines.byte(csp.end.line, csp.end.column) + 1).min(lines.end(csp.end.line)));
        }
        if cells.len() > cols {
            return None;
        }
        // Cells beyond the header are dropped by the parser: never lose them.
        let rest = lines.body.get(last_end..lines.end(sp.start.line))?;
        if !trim_blank(trim_blank(rest).trim_start_matches('|')).is_empty() {
            return None;
        }
        rows.push((sp.start.line, cells));
    }
    let (header_line, _) = rows.first()?;
    let delimiter_line = header_line + 1;
    if rows.iter().any(|(l, _)| *l == delimiter_line) {
        return None;
    }

    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            rows.iter()
                .map(|(_, r)| width(cell(r, c)))
                .max()
                .unwrap_or(0)
                .max(3)
        })
        .collect();
    let render = |r: &[&str]| {
        let mut line = String::from("|");
        for (c, w) in widths.iter().enumerate() {
            let align = alignments.get(c).copied().unwrap_or(TableAlignment::None);
            line.push(' ');
            line.push_str(&pad(cell(r, c), *w, align));
            line.push_str(" |");
        }
        line
    };

    let mut out = Vec::new();
    for (i, (line, cells)) in rows.iter().enumerate() {
        out.push((*line, render(cells)));
        if i == 0 {
            let mut delim = String::from("|");
            for (c, w) in widths.iter().enumerate() {
                let align = alignments.get(c).copied().unwrap_or(TableAlignment::None);
                delim.push(' ');
                delim.push_str(&delimiter(*w, align));
                delim.push_str(" |");
            }
            out.push((delimiter_line, delim));
        }
    }
    Some(out)
}

/// Kind of a top-level block, as far as blank lines care.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    FrontMatter,
    /// HTML or code: blank lines and line breaks belong to the text.
    Literal,
    Other,
}

fn blank_lines<'a>(root: &'a AstNode<'a>, lines: &Lines<'_>, edits: &mut Vec<Edit>) {
    let Some(first_text) = (1..=lines.count()).find(|&l| !lines.is_blank(l)) else {
        // Only blank lines: nothing is left.
        if !lines.body.is_empty() {
            edits.push(Edit {
                start: 0,
                end: lines.body.len(),
                text: String::new(),
            });
        }
        return;
    };
    let last_text = (1..=lines.count())
        .rev()
        .find(|&l| !lines.is_blank(l))
        .unwrap_or(first_text);

    if first_text > 1 {
        edits.push(Edit {
            start: 0,
            end: lines.start(first_text),
            text: String::new(),
        });
    }
    // Footnote definitions sit at the end of the tree: sort by position.
    let mut blocks: Vec<(Sourcepos, Kind)> = root
        .children()
        .map(|n| {
            let data = n.data();
            let kind = match data.value {
                NodeValue::FrontMatter(_) => Kind::FrontMatter,
                NodeValue::HtmlBlock(_) | NodeValue::CodeBlock(_) => Kind::Literal,
                _ => Kind::Other,
            };
            (data.sourcepos, kind)
        })
        .filter(|(sp, _)| sp.start.line > 0)
        .collect();
    blocks.sort_by_key(|(sp, _)| (sp.start.line, sp.start.column));

    let tail = lines.end(last_text);
    let nl = lines.newline_after(last_text);
    // The end of front matter, and a missing last line break after HTML or
    // code, belong to their text: then the end stays as it is.
    let last = blocks
        .iter()
        .max_by_key(|(sp, _)| sp.end.line)
        .map(|(_, k)| *k);
    let keep_end = match last {
        Some(Kind::FrontMatter) => true,
        Some(Kind::Literal) => tail == lines.body.len(),
        _ => false,
    };
    if !keep_end && &lines.body[tail..] != nl {
        edits.push(Edit {
            start: tail,
            end: lines.body.len(),
            text: nl.to_owned(),
        });
    }

    for pair in blocks.windows(2) {
        let ((a, kind), (b, _)) = (pair[0], pair[1]);
        let front = kind == Kind::FrontMatter;
        if front || b.start.line > last_text {
            continue;
        }
        // comrak counts a blank line after a list to the list: end at its
        // last line with text.
        let mut a_end = a.end.line;
        while a_end > a.start.line && lines.is_blank(a_end) {
            a_end -= 1;
        }
        let nl = lines.newline_after(a_end);
        let (gap_start, gap_end) = (a_end + 1, b.start.line);
        if gap_start > gap_end {
            continue;
        }
        if gap_start == gap_end {
            // No blank line between the blocks.
            edits.push(Edit {
                start: lines.start(b.start.line),
                end: lines.start(b.start.line),
                text: nl.to_owned(),
            });
            continue;
        }
        if !(gap_start..gap_end).all(|l| lines.is_blank(l)) {
            continue;
        }
        if gap_end - gap_start == 1 && lines.text(gap_start).is_empty() {
            continue;
        }
        edits.push(Edit {
            start: lines.start(gap_start),
            end: lines.start(gap_end),
            text: nl.to_owned(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Bullet, FormatRule, FormatRules, HeadingStyle, format};

    fn fmt(text: &str) -> String {
        format(text, &FormatRules::default()).text
    }

    const NONE: FormatRules = FormatRules {
        bullet: Bullet::Keep,
        headings: HeadingStyle::Keep,
        blank_lines: false,
        tables: false,
    };

    #[test]
    fn bullets_become_dashes() {
        assert_eq!(fmt("* a\n* b\n  + c\n"), "- a\n- b\n  - c\n");
        let star = FormatRules {
            bullet: Bullet::Star,
            ..NONE
        };
        assert_eq!(format("- a\n- b\n", &star).text, "* a\n* b\n");
    }

    #[test]
    fn bullets_in_quotes_and_with_tasks() {
        assert_eq!(fmt("> * a\n> * [ ] b\n"), "> - a\n> - [ ] b\n");
    }

    #[test]
    fn neighbouring_lists_stay_apart() {
        let text = "- a\n\n* b\n";
        let out = format(text, &FormatRules::default());
        assert_eq!(out.text, text);
        assert!(out.skipped.is_empty());
    }

    #[test]
    fn ordered_lists_stay() {
        assert_eq!(fmt("1. a\n3. b\n5) c\n"), "1. a\n3. b\n\n5) c\n");
    }

    #[test]
    fn setext_becomes_atx() {
        assert_eq!(
            fmt("Titel\n=====\n\nText\n\nUnter\n---\n"),
            "# Titel\n\nText\n\n## Unter\n"
        );
    }

    #[test]
    fn closing_hashes_go() {
        assert_eq!(fmt("## Titel ##\n"), "## Titel\n");
        assert_eq!(fmt("- ## In Liste ###  \n"), "- ## In Liste\n");
        // `#` without a space before is text.
        assert_eq!(fmt("# C#\n"), "# C#\n");
    }

    #[test]
    fn multi_line_setext_and_setext_in_quote_stay() {
        let text = "Zwei\nZeilen\n=====\n";
        assert_eq!(fmt(text), text);
        let quote = "> Titel\n> =====\n";
        assert_eq!(fmt(quote), quote);
    }

    #[test]
    fn blank_lines_are_unified() {
        assert_eq!(
            fmt("\n\n# A\nText\n\n\n\n- x\n\n\n"),
            "# A\n\nText\n\n- x\n"
        );
        assert_eq!(fmt("Text"), "Text\n");
        assert_eq!(fmt(""), "");
        assert_eq!(fmt("\n\n"), "");
    }

    #[test]
    fn blank_lines_in_code_html_and_lists_stay() {
        let code = "```\na\n\n\n\nb\n```\n";
        assert_eq!(fmt(code), code);
        let html = "<div>\n\n\n\n</div>\n";
        let out = format(html, &FormatRules::default());
        assert!(out.skipped.is_empty() || out.text == html, "{out:?}");
        let loose = "- a\n\n- b\n";
        assert_eq!(fmt(loose), loose);
    }

    #[test]
    fn reference_definitions_between_blocks_stay() {
        let text = "Text [x]\n\n[x]: https://example.org\n\n\n\nMehr\n";
        let out = fmt(text);
        assert!(out.contains("[x]: https://example.org"), "{out}");
        assert!(out.contains("Text [x]"), "{out}");
    }

    #[test]
    fn front_matter_stays() {
        let text = "---\ntitel: A\n\n\nliste:\n  * x\n---\n\nText\n";
        assert_eq!(fmt(text), text);
    }

    #[test]
    fn tables_are_aligned() {
        let text = "| a | bb |\n|:-|-:|\n| ccc | d |\n";
        assert_eq!(fmt(text), "| a   |  bb |\n| :-- | --: |\n| ccc |   d |\n");
        let center = "|x|\n|:-:|\n|abcde|\n";
        assert_eq!(fmt(center), "|   x   |\n| :---: |\n| abcde |\n");
    }

    #[test]
    fn tables_with_umlauts_emoji_and_escaped_pipes() {
        assert_eq!(
            fmt("| Ä | 😀 |\n|-|-|\n| a \\| b | x |\n"),
            "| Ä      | 😀  |\n| ------ | --- |\n| a \\| b | x   |\n"
        );
    }

    #[test]
    fn short_rows_are_filled_and_long_rows_keep_the_table() {
        assert_eq!(
            fmt("| a | b |\n|---|---|\n| c |\n"),
            "| a   | b   |\n| --- | --- |\n| c   |     |\n"
        );
        let long = "| a |\n|---|\n| b | zu viel |\n";
        assert_eq!(fmt(long), long);
    }

    #[test]
    fn table_in_quote_stays() {
        let text = "> | a | b |\n> |-|-|\n";
        assert_eq!(fmt(text), text);
    }

    #[test]
    fn keep_rules_change_nothing() {
        let text = "Titel\n===\n\n\n* a\n\n|a|\n|-|\n## B ##\n";
        let out = format(text, &NONE);
        assert_eq!(out.text, text);
        assert!(!out.changed);
    }

    #[test]
    fn each_rule_alone() {
        let text = "Titel\n===\n\n\n* a\n";
        let b = format(
            text,
            &FormatRules {
                bullet: Bullet::Plus,
                ..NONE
            },
        );
        assert_eq!(b.text, "Titel\n===\n\n\n+ a\n");
        let h = format(
            text,
            &FormatRules {
                headings: HeadingStyle::Atx,
                ..NONE
            },
        );
        assert_eq!(h.text, "# Titel\n\n\n* a\n");
        let l = format(
            text,
            &FormatRules {
                blank_lines: true,
                ..NONE
            },
        );
        assert_eq!(l.text, "Titel\n===\n\n* a\n");
    }

    #[test]
    fn second_run_changes_nothing() {
        let text = "Titel\n=\n* a\n  * b\n\n\n|x|y|\n|-|-|\n|1|22|\n### C ###\n";
        let once = fmt(text);
        let twice = format(&once, &FormatRules::default());
        assert!(!twice.changed, "{once:?} -> {:?}", twice.text);
    }

    #[test]
    fn crlf_and_bom_stay() {
        assert_eq!(
            fmt("\u{feff}* a\r\n* b\r\n\r\n\r\nText\r\n"),
            "\u{feff}- a\r\n- b\r\n\r\nText\r\n"
        );
    }

    #[test]
    fn blank_line_with_spaces_after_a_list_counts_once() {
        for (text, want) in [
            ("- a\n   \nText\n", "- a\n\nText\n"),
            ("- a\n\t\n# H\n", "- a\n\n# H\n"),
        ] {
            let once = fmt(text);
            assert_eq!(once, want);
            assert!(!format(&once, &FormatRules::default()).changed, "{once:?}");
        }
    }

    #[test]
    fn unicode_spaces_are_text() {
        for text in ["Text\n\u{a0}\n", "\u{a0}\nText\n"] {
            let out = format(text, &FormatRules::default());
            assert!(out.skipped.is_empty(), "{text:?} {out:?}");
        }
        let table = format("| \u{a0}a | b |\n|-|-|\n", &FormatRules::default());
        assert!(table.skipped.is_empty(), "{table:?}");
        assert_eq!(table.text, "| \u{a0}a  | b   |\n| --- | --- |\n");
    }

    #[test]
    fn inserted_line_breaks_follow_their_neighbours() {
        let out = fmt("\r\n- b\nÄ ö");
        assert_eq!(out, "- b\nÄ ö\n");
        assert!(!format(&out, &FormatRules::default()).changed);
    }

    #[test]
    fn widths_match_the_table_editor() {
        // U+303F counts 2, a zero-width space counts as one grapheme.
        assert_eq!(
            fmt("| \u{303f} | \u{200b} |\n|-|-|\n"),
            "| \u{303f}  | \u{200b}   |\n| --- | --- |\n"
        );
    }

    #[test]
    fn widths_follow_graphemes_like_the_table_editor() {
        for (cell, width) in [
            ("किताब", 3),
            ("กำ", 1),
            ("\u{fe10}", 1),
            ("\u{a960}", 1),
            ("\u{1b000}", 1),
            ("#\u{fe0f}\u{20e3}", 1),
            ("\u{1f1e9}", 2),
            ("\u{1f1e9}\u{1f1ea}", 2),
            ("😀", 2),
            ("✔", 1),
            ("✔\u{fe0f}", 2),
            ("©", 1),
            ("中文", 4),
            ("⌚", 2),
            ("☺", 1),
            ("☺\u{fe0f}", 2),
            ("👍🏽", 2),
            ("👨\u{200d}👩\u{200d}👧", 2),
        ] {
            assert_eq!(super::width(cell), width, "{cell:?}");
        }
    }

    #[test]
    fn end_of_html_code_and_front_matter_stays() {
        for text in [
            "Text\n\n\n<!-- c -->",
            "Text\n\n\n<div>\nx</div>",
            "---\nx: 1\n---\n\n\n",
        ] {
            let out = format(text, &FormatRules::default());
            assert!(out.skipped.is_empty(), "{text:?} {out:?}");
        }
        assert_eq!(fmt("Text\n\n\n<!-- c -->"), "Text\n\n<!-- c -->");
        assert_eq!(fmt("Text\n\n\n<!-- c -->\n\n"), "Text\n\n<!-- c -->\n");
    }

    #[test]
    fn closed_heading_keeps_unicode_spaces() {
        let out = format("## Titel\u{a0} ##\nUnter\n===\n", &FormatRules::default());
        assert!(out.skipped.is_empty(), "{out:?}");
        assert_eq!(out.text, "## Titel\u{a0}\n\n# Unter\n");
    }

    #[test]
    fn heading_ending_in_hash_stays_underlined() {
        let text = "Titel #\n=====\n";
        let out = format(text, &FormatRules::default());
        assert_eq!(out.text, text);
        assert!(out.skipped.is_empty());
    }

    #[test]
    fn rule_that_would_change_the_content_is_skipped() {
        // A check that rejects every result with `#` headings stands in for
        // a heading rule that would change the content.
        let text = "* a\n\n\nTitel\n===\n";
        let keeps = |_: &str| |candidate: &str| !candidate.contains("# Titel");
        let out = super::run(text, &FormatRules::default(), keeps);
        assert_eq!(out.text, "- a\n\nTitel\n===\n");
        assert_eq!(out.skipped, [FormatRule::Headings]);
        assert!(out.changed);
    }

    #[test]
    fn unclosed_code_block_at_the_end_keeps_its_last_line() {
        let out = format("* a\n\n```\nx", &FormatRules::default());
        assert_eq!(out.text, "- a\n\n```\nx");
        assert!(out.skipped.is_empty());
    }

    #[test]
    fn unchanged_text_is_returned_as_is() {
        let text = "# A\n\n- b\n";
        let out = fmt(text);
        assert_eq!(out, text);
    }
}
