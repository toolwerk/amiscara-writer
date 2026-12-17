//! Prose as XHTML for an e-book.
//!
//! [`body`] writes the blocks of a chapter as what stands in the `body` of its file. A
//! footnote becomes a mark at its place and a note at the end of the chapter, each a link
//! to the other, counted from 1 in every chapter. Text is never taken as markup: [`escape`]
//! masks what XML reads and leaves out what XML does not allow.

use crate::prose::{Block, Inline};

/// Appends `text` to `out` as the text of an XML element or the value of an attribute in
/// double quotes. Characters XML 1.0 does not allow or discourages (control characters
/// other than tab and line breaks, U+FFFE, U+FFFF) are left out, so that no text of a
/// chapter can make the file one that no reader opens.
pub fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ if allowed(c) => out.push(c),
            _ => {}
        }
    }
}

/// Whether [`escape`] lets `c` through: not a control character other than tab and line
/// breaks, not U+FFFE and not U+FFFF.
#[must_use]
pub fn allowed(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
        || !matches!(
            c,
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{fffe}' | '\u{ffff}'
        )
}

/// [`escape`] as a new text.
#[must_use]
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape(text, &mut out);
    out
}

/// The text of `inlines` without markup; a footnote is not part of it.
#[must_use]
pub fn plain(inlines: &[Inline]) -> String {
    fn walk(inlines: &[Inline], out: &mut String) {
        for inline in inlines {
            match inline {
                Inline::Text(text) | Inline::Code(text) => out.push_str(text),
                Inline::Emphasis(inner) | Inline::Strong(inner) | Inline::Strike(inner) => {
                    walk(inner, out);
                }
                Inline::LineBreak => out.push(' '),
                Inline::Footnote(_) => {}
            }
        }
    }
    let mut out = String::new();
    walk(inlines, &mut out);
    out
}

/// What stands in the `body` of the file of a chapter: `heading` as its heading of level
/// 1 if there is one, then `blocks`, then the footnotes of the chapter.
#[must_use]
pub fn body(heading: Option<&str>, blocks: &[Block]) -> String {
    let mut writer = Writer {
        out: String::new(),
        notes: Vec::new(),
    };
    if let Some(heading) = heading {
        writer.out.push_str("<h1>");
        escape(heading, &mut writer.out);
        writer.out.push_str("</h1>\n");
    }
    writer.blocks(blocks);
    writer.finish()
}

struct Writer {
    out: String,
    /// The footnotes of the chapter so far, each as the XHTML of its `aside`.
    notes: Vec<String>,
}

impl Writer {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            self.block(block);
        }
    }

    fn block(&mut self, block: &Block) {
        match block {
            Block::Heading { level, text } => {
                let level = (*level).clamp(1, 6);
                self.out.push_str(&format!("<h{level}>"));
                self.inlines(text);
                self.out.push_str(&format!("</h{level}>\n"));
            }
            Block::Paragraph(text) => {
                self.out.push_str("<p>");
                self.inlines(text);
                self.out.push_str("</p>\n");
            }
            Block::SceneBreak => self.out.push_str("<p class=\"scene\">* * *</p>\n"),
            Block::Quote(inner) => {
                self.out.push_str("<blockquote>\n");
                self.blocks(inner);
                self.out.push_str("</blockquote>\n");
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                let tag = if *ordered { "ol" } else { "ul" };
                if *ordered && *start != 1 {
                    self.out.push_str(&format!("<ol start=\"{start}\">\n"));
                } else {
                    self.out.push_str(&format!("<{tag}>\n"));
                }
                for item in items {
                    self.out.push_str("<li>");
                    // A single paragraph stands in its item without a paragraph of its
                    // own, so that the item has no space above and below.
                    if let [Block::Paragraph(text)] = item.as_slice() {
                        self.inlines(text);
                    } else if !item.is_empty() {
                        self.out.push('\n');
                        self.blocks(item);
                    }
                    self.out.push_str("</li>\n");
                }
                self.out.push_str(&format!("</{tag}>\n"));
            }
            Block::Code(code) => {
                self.out.push_str("<pre><code>");
                escape(code, &mut self.out);
                self.out.push_str("</code></pre>\n");
            }
            Block::Table(rows) => self.table(rows),
        }
    }

    /// A table; its first row is the header.
    fn table(&mut self, rows: &[Vec<Vec<Inline>>]) {
        self.out.push_str("<table>\n");
        for (index, row) in rows.iter().enumerate() {
            let cell = if index == 0 { "th" } else { "td" };
            match index {
                0 => self.out.push_str("<thead>\n"),
                1 => self.out.push_str("<tbody>\n"),
                _ => {}
            }
            self.out.push_str("<tr>");
            for text in row {
                self.out.push_str(&format!("<{cell}>"));
                self.inlines(text);
                self.out.push_str(&format!("</{cell}>"));
            }
            self.out.push_str("</tr>\n");
            if index == 0 {
                self.out.push_str("</thead>\n");
            }
        }
        if rows.len() > 1 {
            self.out.push_str("</tbody>\n");
        }
        self.out.push_str("</table>\n");
    }

    fn inlines(&mut self, inlines: &[Inline]) {
        for inline in inlines {
            match inline {
                Inline::Text(text) => escape(text, &mut self.out),
                Inline::Emphasis(inner) => self.wrapped("em", inner),
                Inline::Strong(inner) => self.wrapped("strong", inner),
                Inline::Strike(inner) => self.wrapped("s", inner),
                Inline::Code(code) => {
                    self.out.push_str("<code>");
                    escape(code, &mut self.out);
                    self.out.push_str("</code>");
                }
                Inline::LineBreak => self.out.push_str("<br/>"),
                Inline::Footnote(note) => self.footnote(note),
            }
        }
    }

    fn wrapped(&mut self, tag: &str, inner: &[Inline]) {
        self.out.push_str(&format!("<{tag}>"));
        self.inlines(inner);
        self.out.push_str(&format!("</{tag}>"));
    }

    /// The mark of a footnote at its place; the note itself is kept for the end of the
    /// chapter. Prose has no footnote inside a footnote.
    fn footnote(&mut self, note: &[Block]) {
        let number = self.notes.len() + 1;
        self.out.push_str(&format!(
            "<sup><a epub:type=\"noteref\" role=\"doc-noteref\" id=\"fnref-{number}\" \
             href=\"#fn-{number}\">{number}</a></sup>"
        ));
        let back = format!("<a role=\"doc-backlink\" href=\"#fnref-{number}\">{number}</a>");
        let text = std::mem::take(&mut self.out);
        self.out.push_str(&format!(
            "<aside epub:type=\"footnote\" role=\"doc-footnote\" id=\"fn-{number}\">\n"
        ));
        // The number that leads back stands in the first paragraph of the note.
        let rest = match note.split_first() {
            Some((Block::Paragraph(first), rest)) => {
                self.out.push_str(&format!("<p>{back} "));
                self.inlines(first);
                self.out.push_str("</p>\n");
                rest
            }
            _ => {
                self.out.push_str(&format!("<p>{back}</p>\n"));
                note
            }
        };
        self.blocks(rest);
        self.out.push_str("</aside>\n");
        let aside = std::mem::replace(&mut self.out, text);
        self.notes.push(aside);
    }

    fn finish(mut self) -> String {
        if !self.notes.is_empty() {
            self.out
                .push_str("<section epub:type=\"footnotes\" class=\"footnotes\">\n");
            for note in &self.notes {
                self.out.push_str(note);
            }
            self.out.push_str("</section>\n");
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::{body, escaped, plain};
    use crate::prose::{Block, read_prose};

    fn xhtml(markdown: &str) -> String {
        body(None, &read_prose(markdown).blocks)
    }

    #[test]
    fn text_is_masked_and_what_xml_does_not_allow_is_left_out() {
        assert_eq!(
            escaped("a < b & c > \"d\" 'e'"),
            "a &lt; b &amp; c &gt; &quot;d&quot; 'e'"
        );
        assert_eq!(
            escaped("a\u{0}b\u{1b}c\u{7f}d\u{85}e\u{fffe}f\u{ffff}g\th\ni"),
            "abcdefg\th\ni"
        );
        assert_eq!(escaped("]]> &amp; <!--"), "]]&gt; &amp;amp; &lt;!--");
    }

    #[test]
    fn markup_in_a_chapter_stays_text() {
        assert_eq!(
            xhtml("Ein \\<script>alert(1)\\</script> & `<b>` hier.\n"),
            "<p>Ein &lt;script&gt;alert(1)&lt;/script&gt; &amp; <code>&lt;b&gt;</code> hier.</p>\n"
        );
        assert_eq!(
            xhtml("```\n</code></pre><h1>x</h1>\n```\n"),
            "<pre><code>&lt;/code&gt;&lt;/pre&gt;&lt;h1&gt;x&lt;/h1&gt;</code></pre>\n"
        );
    }

    #[test]
    fn headings_paragraphs_scene_breaks_and_inlines() {
        assert_eq!(
            xhtml(
                "# Titel\n\nEin *kursives* und **fettes** ~~altes~~ Wort.  \nNeu.\n\n---\n\n## Unter\n"
            ),
            "<h1>Titel</h1>\n\
             <p>Ein <em>kursives</em> und <strong>fettes</strong> <s>altes</s> Wort.<br/>Neu.</p>\n\
             <p class=\"scene\">* * *</p>\n\
             <h2>Unter</h2>\n"
        );
    }

    #[test]
    fn the_title_of_a_chapter_is_its_heading() {
        assert_eq!(
            body(Some("A & B"), &read_prose("Text.\n").blocks),
            "<h1>A &amp; B</h1>\n<p>Text.</p>\n"
        );
    }

    #[test]
    fn quotes_lists_and_tables() {
        assert_eq!(
            xhtml(
                "> Zitat\n\n3. Drei\n4. Vier\n\n- Eins\n\n  Zwei\n\n| A | B |\n|---|---|\n| 1 | 2 |\n"
            ),
            "<blockquote>\n<p>Zitat</p>\n</blockquote>\n\
             <ol start=\"3\">\n<li>Drei</li>\n<li>Vier</li>\n</ol>\n\
             <ul>\n<li>\n<p>Eins</p>\n<p>Zwei</p>\n</li>\n</ul>\n\
             <table>\n<thead>\n<tr><th>A</th><th>B</th></tr>\n</thead>\n\
             <tbody>\n<tr><td>1</td><td>2</td></tr>\n</tbody>\n</table>\n"
        );
        // A table of a header only has no body, an empty item stays an item.
        assert_eq!(
            xhtml("| A |\n|---|\n"),
            "<table>\n<thead>\n<tr><th>A</th></tr>\n</thead>\n</table>\n"
        );
        assert_eq!(
            xhtml("1. Eins\n2.\n"),
            "<ol>\n<li>Eins</li>\n<li></li>\n</ol>\n"
        );
    }

    #[test]
    fn footnotes_are_counted_and_linked_both_ways() {
        assert_eq!(
            xhtml(
                "Eins[^a] und zwei[^b].\n\n[^a]: Die *erste*.\n\n    Zweiter Absatz.\n\n[^b]: > Zitat\n"
            ),
            "<p>Eins<sup><a epub:type=\"noteref\" role=\"doc-noteref\" id=\"fnref-1\" \
             href=\"#fn-1\">1</a></sup> und zwei<sup><a epub:type=\"noteref\" \
             role=\"doc-noteref\" id=\"fnref-2\" href=\"#fn-2\">2</a></sup>.</p>\n\
             <section epub:type=\"footnotes\" class=\"footnotes\">\n\
             <aside epub:type=\"footnote\" role=\"doc-footnote\" id=\"fn-1\">\n\
             <p><a role=\"doc-backlink\" href=\"#fnref-1\">1</a> Die <em>erste</em>.</p>\n\
             <p>Zweiter Absatz.</p>\n\
             </aside>\n\
             <aside epub:type=\"footnote\" role=\"doc-footnote\" id=\"fn-2\">\n\
             <p><a role=\"doc-backlink\" href=\"#fnref-2\">2</a></p>\n\
             <blockquote>\n<p>Zitat</p>\n</blockquote>\n\
             </aside>\n\
             </section>\n"
        );
    }

    #[test]
    fn a_heading_level_outside_one_to_six_is_bounded() {
        let block = Block::Heading {
            level: 9,
            text: read_prose("x\n")
                .blocks
                .into_iter()
                .find_map(|b| match b {
                    Block::Paragraph(text) => Some(text),
                    _ => None,
                })
                .expect("text"),
        };
        assert_eq!(body(None, &[block]), "<h6>x</h6>\n");
    }

    #[test]
    fn plain_text_has_no_markup_and_no_footnote() {
        let prose = read_prose("# Der *lange* `Weg`[^1] heim\n\n[^1]: Note.\n");
        let Some(Block::Heading { text, .. }) = prose.blocks.first() else {
            panic!("heading");
        };
        assert_eq!(plain(text), "Der lange Weg heim");
    }
}
