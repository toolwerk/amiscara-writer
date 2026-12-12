//! Writing prose as RTF in the layout of a manuscript.
//!
//! Measures are twips (a twentieth of a point). Both layouts set a monospaced type of
//! 12 points, ten characters to the inch: a character is 144 twips wide. Every text goes
//! through [`escape`], so that nothing an author writes can end up as an RTF command.

use std::fmt::Write as _;

use crate::prose::{Block, Inline};

/// Width of a character of the manuscript type in twips.
const CHAR: i32 = 144;
/// Indent of a first line, of a quote and of a list item: five characters.
const INDENT: i32 = 5 * CHAR;
/// The largest indent of all lines: quotes and lists nested deeper stay there, so that
/// room for text is left on the line.
const MAX_LEFT: i32 = 6 * INDENT;
/// A4 in twips.
const PAPER: (i32, i32) = (11906, 16838);

/// The layout of a manuscript.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// The standard page: A4, 30 lines of at most 60 characters, one and a half line
    /// spacing.
    #[default]
    NormPage,
    /// The standard manuscript: A4, double line spacing, margins of an inch.
    Standard,
}

/// The measures of a layout in twips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measures {
    pub margin_left: i32,
    pub margin_right: i32,
    pub margin_top: i32,
    pub margin_bottom: i32,
    /// Distance of the header from the top edge.
    pub header: i32,
    /// Height of a line, exactly.
    pub line: i32,
    /// What marks a scene break, centered on a line of its own.
    pub scene_break: &'static str,
    /// Empty lines above the heading of a chapter.
    pub lines_above_chapter: i32,
}

impl Layout {
    /// The measures of the layout. The standard page leaves 8660 by 10900 twips for the
    /// text: room for 60 characters (8640) and 30 lines (10800), not for 61 and 31.
    #[must_use]
    pub fn measures(self) -> Measures {
        match self {
            Self::NormPage => Measures {
                margin_left: 1701,
                margin_right: 1545,
                margin_top: 2835,
                margin_bottom: 3103,
                header: 1701,
                line: 360,
                scene_break: "***",
                lines_above_chapter: 4,
            },
            Self::Standard => Measures {
                margin_left: 1440,
                margin_right: 1440,
                margin_top: 1440,
                margin_bottom: 1440,
                header: 720,
                line: 480,
                scene_break: "#",
                lines_above_chapter: 6,
            },
        }
    }

    /// Width of the text area in twips.
    #[must_use]
    pub fn text_width(self) -> i32 {
        let m = self.measures();
        PAPER.0 - m.margin_left - m.margin_right
    }

    /// Height of the text area in twips.
    #[must_use]
    pub fn text_height(self) -> i32 {
        let m = self.measures();
        PAPER.1 - m.margin_top - m.margin_bottom
    }
}

/// Appends `text` to `out` so that RTF reads it as text: `\`, `{` and `}` masked,
/// characters beyond ASCII as `\uN?` in UTF-16 units, a tab as `\tab`, a line break as a
/// blank; other control characters are left out.
pub fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\tab "),
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => out.push(' '),
            c if c.is_control() => {}
            c if c.is_ascii() => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    // RTF counts the unit as a signed number of 16 bits.
                    let signed = i16::from_ne_bytes(unit.to_ne_bytes());
                    let _ = write!(out, "\\u{signed}?");
                }
            }
        }
    }
}

/// How a paragraph is set.
#[derive(Debug, Clone, Copy, Default)]
struct Para {
    centered: bool,
    bold: bool,
    /// Indent of all lines.
    left: i32,
    /// Indent of the first line on top of `left`, negative for a hanging one.
    first: i32,
    /// Empty lines above.
    lines_above: i32,
    /// Empty lines below.
    lines_below: i32,
}

/// Writes the paragraphs of a manuscript.
pub struct Writer {
    measures: Measures,
    paragraphs: Vec<String>,
    /// The next paragraph of running text gets its first line indented.
    indent_next: bool,
    /// Size of the type in half points.
    size: i32,
    /// Height of a line.
    line: i32,
    /// Inside a footnote: no page breaks, no indents of first lines, no footnotes.
    note: bool,
}

impl Writer {
    #[must_use]
    pub fn new(layout: Layout) -> Self {
        let measures = layout.measures();
        Self {
            measures,
            paragraphs: Vec::new(),
            indent_next: false,
            size: 24,
            line: measures.line,
            note: false,
        }
    }

    /// What follows starts on a new page and, as the first of its part, has no indent.
    /// The break ends the last paragraph (`\page`): programs that read only a part of
    /// RTF know it, unlike a break as a property of the next paragraph.
    pub fn start_page(&mut self) {
        if let Some(last) = self.paragraphs.last_mut() {
            last.push_str("\\page");
        }
        self.indent_next = false;
    }

    /// A page with `lines` centered, the first one bold, below a third of the page.
    pub fn title_page(&mut self, lines: &[&str]) {
        for (i, line) in lines.iter().enumerate() {
            let mut text = String::new();
            escape(line, &mut text);
            self.push(
                Para {
                    centered: true,
                    bold: i == 0,
                    lines_above: if i == 0 { 8 } else { 1 },
                    ..Para::default()
                },
                &text,
            );
        }
        self.indent_next = false;
    }

    /// The heading of a chapter from plain text.
    pub fn chapter_heading(&mut self, title: &str) {
        let mut text = String::new();
        escape(title, &mut text);
        self.heading(1, &text, 0);
    }

    pub fn blocks(&mut self, blocks: &[Block]) {
        self.blocks_at(blocks, 0);
    }

    fn blocks_at(&mut self, blocks: &[Block], left: i32) {
        for block in blocks {
            self.block(block, left);
        }
    }

    fn block(&mut self, block: &Block, left: i32) {
        match block {
            Block::Heading { level, text } => {
                let text = self.inlines(text);
                self.heading(*level, &text, left);
            }
            Block::Paragraph(text) => {
                let text = self.inlines(text);
                let first = if self.indent_next && left == 0 && !self.note {
                    INDENT
                } else {
                    0
                };
                self.push(
                    Para {
                        left,
                        first,
                        ..Para::default()
                    },
                    &text,
                );
                self.indent_next = true;
            }
            Block::SceneBreak => {
                let mut text = String::new();
                escape(self.measures.scene_break, &mut text);
                self.push(
                    Para {
                        centered: true,
                        ..Para::default()
                    },
                    &text,
                );
                self.indent_next = false;
            }
            Block::Quote(inner) => {
                self.indent_next = false;
                self.blocks_at(inner, left + INDENT);
                self.indent_next = false;
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                for (i, item) in items.iter().enumerate() {
                    let marker = if *ordered {
                        format!("{}.", start.saturating_add(i))
                    } else {
                        "-".to_owned()
                    };
                    self.item(&marker, item, left + INDENT);
                }
                self.indent_next = false;
            }
            Block::Code(code) => {
                let mut text = String::new();
                for (i, line) in code.lines().enumerate() {
                    if i > 0 {
                        text.push_str("\\line ");
                    }
                    escape(line, &mut text);
                }
                self.push(
                    Para {
                        left,
                        ..Para::default()
                    },
                    &text,
                );
                self.indent_next = false;
            }
            Block::Table(rows) => {
                for row in rows {
                    let cells: Vec<String> = row.iter().map(|cell| self.inlines(cell)).collect();
                    self.push(
                        Para {
                            left,
                            ..Para::default()
                        },
                        &cells.join("\\tab "),
                    );
                }
                self.indent_next = false;
            }
        }
    }

    /// A list item: its first paragraph hangs behind `marker`, everything else is
    /// indented to `left`.
    fn item(&mut self, marker: &str, blocks: &[Block], left: i32) {
        let mut rest = blocks;
        let mut text = String::new();
        escape(marker, &mut text);
        text.push_str("\\tab ");
        if let Some((Block::Paragraph(first), tail)) = blocks.split_first() {
            text.push_str(&self.inlines(first));
            rest = tail;
        }
        self.push(
            Para {
                left,
                first: -INDENT,
                ..Para::default()
            },
            &text,
        );
        self.indent_next = false;
        self.blocks_at(rest, left);
    }

    fn heading(&mut self, level: u8, text: &str, left: i32) {
        let above = if level == 1 && left == 0 && !self.note {
            self.measures.lines_above_chapter
        } else {
            1
        };
        self.push(
            Para {
                bold: true,
                left,
                lines_above: above,
                lines_below: 1,
                ..Para::default()
            },
            text,
        );
        self.indent_next = false;
    }

    /// The RTF of `inlines`.
    fn inlines(&mut self, inlines: &[Inline]) -> String {
        let mut out = String::new();
        self.inlines_into(inlines, &mut out);
        out
    }

    fn inlines_into(&mut self, inlines: &[Inline], out: &mut String) {
        for inline in inlines {
            match inline {
                Inline::Text(text) | Inline::Code(text) => escape(text, out),
                Inline::LineBreak => out.push_str("\\line "),
                Inline::Emphasis(inner) => self.group("\\i ", inner, out),
                Inline::Strong(inner) => self.group("\\b ", inner, out),
                Inline::Strike(inner) => self.group("\\strike ", inner, out),
                Inline::Footnote(blocks) => {
                    if !self.note {
                        self.footnote(blocks, out);
                    }
                }
            }
        }
    }

    fn group(&mut self, command: &str, inner: &[Inline], out: &mut String) {
        out.push('{');
        out.push_str(command);
        self.inlines_into(inner, out);
        out.push('}');
    }

    /// A footnote with its mark: single-spaced in 10 points at the foot of the page.
    fn footnote(&mut self, blocks: &[Block], out: &mut String) {
        let mut note = Self {
            measures: self.measures,
            paragraphs: Vec::new(),
            indent_next: false,
            size: 20,
            line: 240,
            note: true,
        };
        note.blocks(blocks);
        out.push_str("{\\super\\chftn}{\\footnote ");
        for (i, paragraph) in note.paragraphs.iter().enumerate() {
            if i > 0 {
                out.push_str("\\par ");
            }
            out.push_str(paragraph);
        }
        out.push('}');
    }

    /// Adds a paragraph with the RTF `text`.
    fn push(&mut self, para: Para, text: &str) {
        let mut out = String::from("\\pard\\plain\\f0");
        let _ = write!(
            out,
            "\\fs{}\\sl-{}\\slmult0\\nowidctlpar",
            self.size, self.line
        );
        out.push_str(if para.centered { "\\qc" } else { "\\ql" });
        if para.left != 0 {
            let _ = write!(out, "\\li{}", para.left.min(MAX_LEFT));
        }
        if para.first != 0 {
            let _ = write!(out, "\\fi{}", para.first);
        }
        if para.lines_above != 0 {
            let _ = write!(out, "\\sb{}", para.lines_above * self.line);
        }
        if para.lines_below != 0 {
            let _ = write!(out, "\\sa{}", para.lines_below * self.line);
        }
        if para.bold {
            out.push_str("\\b");
        }
        out.push(' ');
        if self.note && self.paragraphs.is_empty() {
            out.push_str("{\\super\\chftn} ");
        }
        out.push_str(text);
        self.paragraphs.push(out);
    }

    /// The whole file. `header` stands right-aligned at the top of every page, before
    /// the page number; with `title_page` the first page has no header.
    #[must_use]
    pub fn finish(self, header: &str, title_page: bool) -> String {
        let m = self.measures;
        let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1\n");
        out.push_str("{\\fonttbl{\\f0\\fmodern\\fprq1\\fcharset0 Courier New;}}\n");
        let _ = writeln!(
            out,
            "\\paperw{}\\paperh{}\\margl{}\\margr{}\\margt{}\\margb{}\\headery{}\\footery{}",
            PAPER.0,
            PAPER.1,
            m.margin_left,
            m.margin_right,
            m.margin_top,
            m.margin_bottom,
            m.header,
            m.header
        );
        out.push_str("\\hyphauto0\\ftnbj");
        if title_page {
            out.push_str("\\titlepg");
        }
        out.push('\n');
        out.push_str("{\\header\\pard\\plain\\f0\\fs24\\qr ");
        escape(header, &mut out);
        out.push_str(" / {\\field{\\*\\fldinst PAGE}{\\fldrslt 1}}\\par}\n");
        for paragraph in &self.paragraphs {
            out.push_str(paragraph);
            out.push_str("\\par\n");
        }
        out.push_str("}\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{CHAR, Layout, Writer, escape};
    use crate::prose::read_prose;

    fn escaped(text: &str) -> String {
        let mut out = String::new();
        escape(text, &mut out);
        out
    }

    fn body(markdown: &str, layout: Layout) -> String {
        let mut writer = Writer::new(layout);
        writer.blocks(&read_prose(markdown).blocks);
        writer.paragraphs.join("\n")
    }

    #[test]
    fn the_standard_page_has_room_for_30_lines_of_60_characters_and_no_more() {
        let layout = Layout::NormPage;
        let line = layout.measures().line;
        assert_eq!(line, 360);
        assert!(layout.text_width() >= 60 * CHAR);
        assert!(layout.text_width() < 61 * CHAR);
        assert!(layout.text_height() >= 30 * line);
        assert!(layout.text_height() < 31 * line);
    }

    #[test]
    fn the_standard_manuscript_is_double_spaced_with_margins_of_an_inch() {
        let m = Layout::Standard.measures();
        assert_eq!(m.line, 480);
        assert_eq!(
            (m.margin_left, m.margin_right, m.margin_top, m.margin_bottom),
            (1440, 1440, 1440, 1440)
        );
    }

    #[test]
    fn text_cannot_become_a_command() {
        assert_eq!(escaped(r"a\b{c}d"), r"a\\b\{c\}d");
        assert_eq!(escaped("a\tb\nc\u{0}\u{7f}d"), "a\\tab b cd");
    }

    #[test]
    fn characters_beyond_ascii_are_utf16_units() {
        assert_eq!(escaped("ä„“–"), "\\u228?\\u8222?\\u8220?\\u8211?");
        // U+FFFD is 65533 and counts as a negative number, U+1F600 is a surrogate pair.
        assert_eq!(escaped("\u{fffd}"), "\\u-3?");
        assert_eq!(escaped("\u{1f600}"), "\\u-10179?\\u-8704?");
    }

    #[test]
    fn the_first_paragraph_has_no_indent_the_next_ones_have() {
        let rtf = body(
            "# T\n\nEins.\n\nZwei.\n\n---\n\nDrei.\n\nVier.\n",
            Layout::NormPage,
        );
        let lines: Vec<&str> = rtf.lines().collect();
        assert_eq!(lines.len(), 6);
        assert!(lines[0].contains("\\sb1440\\sa360\\b T"), "{}", lines[0]);
        assert!(!lines[1].contains("\\fi"), "{}", lines[1]);
        assert!(lines[2].ends_with("\\fi720 Zwei."), "{}", lines[2]);
        assert!(lines[3].ends_with("\\qc ***"), "{}", lines[3]);
        assert!(!lines[4].contains("\\fi"), "{}", lines[4]);
        assert!(lines[5].ends_with("\\fi720 Vier."), "{}", lines[5]);
    }

    #[test]
    fn the_layouts_differ_in_line_height_and_scene_break() {
        let norm = body("Eins.\n\n---\n\nZwei.\n", Layout::NormPage);
        let standard = body("Eins.\n\n---\n\nZwei.\n", Layout::Standard);
        assert!(norm.contains("\\sl-360\\slmult0"));
        assert!(standard.contains("\\sl-480\\slmult0"));
        assert!(standard.contains("\\qc #"));
    }

    #[test]
    fn emphasis_and_footnotes() {
        let rtf = body(
            "Ein *kursives* **Wort**[^1].\n\n[^1]: Note {a}.\n\n    Mehr.\n",
            Layout::NormPage,
        );
        assert!(rtf.contains("Ein {\\i kursives} {\\b Wort}"), "{rtf}");
        assert!(
            rtf.contains(
                "{\\super\\chftn}{\\footnote \\pard\\plain\\f0\\fs20\\sl-240\\slmult0\\nowidctlpar\\ql \
                 {\\super\\chftn} Note \\{a\\}.\\par \\pard\\plain\\f0\\fs20\\sl-240\\slmult0\\nowidctlpar\\ql Mehr.}."
            ),
            "{rtf}"
        );
    }

    #[test]
    fn code_in_a_sentence_strike_and_hard_breaks() {
        let rtf = body(
            "Der Befehl `a\\b {c}` ist ~~alt~~ neu.  \nZweite Zeile.\n",
            Layout::NormPage,
        );
        assert!(
            rtf.ends_with(" Der Befehl a\\\\b \\{c\\} ist {\\strike alt} neu.\\line Zweite Zeile."),
            "{rtf}"
        );
    }

    #[test]
    fn quotes_lists_code_and_tables() {
        let rtf = body(
            "> Zitat\n\n2. Zwei\n\n   Weiter\n3. Drei\n\n- Punkt\n\n```\na {\n  b\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
            Layout::NormPage,
        );
        let lines: Vec<&str> = rtf.lines().collect();
        assert!(lines[0].ends_with("\\li720 Zitat"), "{}", lines[0]);
        assert!(
            lines[1].ends_with("\\li720\\fi-720 2.\\tab Zwei"),
            "{}",
            lines[1]
        );
        assert!(lines[2].ends_with("\\li720 Weiter"), "{}", lines[2]);
        assert!(lines[3].ends_with("\\fi-720 3.\\tab Drei"), "{}", lines[3]);
        assert!(lines[4].ends_with("\\fi-720 -\\tab Punkt"), "{}", lines[4]);
        assert!(lines[5].ends_with(" a \\{\\line   b"), "{}", lines[5]);
        assert!(lines[6].ends_with(" A\\tab B"), "{}", lines[6]);
        assert!(lines[7].ends_with(" 1\\tab 2"), "{}", lines[7]);
    }

    #[test]
    fn deep_nesting_keeps_room_for_text_and_a_heading_in_a_quote_is_no_chapter() {
        let rtf = body(&format!("{}Tief.\n", "> ".repeat(20)), Layout::NormPage);
        assert!(rtf.ends_with("\\li4320 Tief."), "{rtf}");
        let rtf = body("> # Im Zitat\n", Layout::NormPage);
        assert!(rtf.ends_with("\\li720\\sb360\\sa360\\b Im Zitat"), "{rtf}");
    }

    #[test]
    fn the_file_has_header_page_number_and_balanced_braces() {
        let mut writer = Writer::new(Layout::Standard);
        writer.title_page(&["Titel {1}", "Reihe"]);
        writer.start_page();
        writer.blocks(&read_prose("Text[^1].\n\n[^1]: Note.\n").blocks);
        let rtf = writer.finish("A. Autor / Titel {1}", true);
        assert!(rtf.starts_with("{\\rtf1\\ansi"));
        assert!(rtf.contains("\\margl1440\\margr1440\\margt1440\\margb1440"));
        assert!(rtf.contains("\\titlepg"));
        assert!(rtf.contains(
            "{\\header\\pard\\plain\\f0\\fs24\\qr A. Autor / Titel \\{1\\} / {\\field{\\*\\fldinst PAGE}{\\fldrslt 1}}\\par}"
        ));
        assert!(rtf.contains("Reihe\\page\\par\n"), "{rtf}");
        let mut depth = 0i32;
        let mut chars = rtf.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    assert!(depth >= 0);
                }
                _ => {}
            }
        }
        assert_eq!(depth, 0);
    }
}
