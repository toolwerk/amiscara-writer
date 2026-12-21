//! The manuscript text of a chapter as a tree of blocks and inlines.
//!
//! The tree holds what a manuscript shows and nothing of Markdown itself: links and
//! wiki-links are their text, images, embeds and HTML are left out, a footnote stands
//! where the text refers to it. Never fails: whatever is not Markdown is text.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use comrak::nodes::{AstNode, ListType, NodeValue};
use comrak::{Arena, parse_document};

/// How deep blocks and inlines may be nested. What lies deeper becomes plain text, so
/// that a text with thousands of nested quotes cannot exhaust the stack.
const MAX_DEPTH: usize = 32;

/// The text of a chapter, block by block. A block that would show nothing (a quote of
/// an image only, a heading without text, an empty list, table or code block) is not
/// part of it: prose without blocks has nothing to print.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prose {
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A heading of level 1 to 6.
    Heading {
        level: u8,
        text: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    /// A thematic break (`---`, `***`, `___`): the scene changes.
    SceneBreak,
    /// A quote, also a callout.
    Quote(Vec<Block>),
    /// A list; `start` is the number of the first item of an ordered list.
    List {
        ordered: bool,
        start: usize,
        items: Vec<Vec<Block>>,
    },
    /// A code block, line breaks as written, without the last one.
    Code(String),
    /// A table: rows of cells, the header row first.
    Table(Vec<Vec<Vec<Inline>>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strike(Vec<Inline>),
    Code(String),
    /// A hard line break.
    LineBreak,
    /// A footnote, at the place of the first reference to it. Further references to the
    /// same footnote and a reference inside a footnote are left out, so that a text
    /// cannot multiply its footnotes.
    Footnote(Vec<Block>),
}

/// Reads the manuscript text of a chapter (`writer_model::manuscript_text`), which has no
/// front matter: a `---` on its first line is a scene break. Above
/// [`writer_markdown::MAX_MARKS`] it is plain text: a single paragraph of its lines that
/// are not blank, trimmed and set apart by a blank, none if there are none.
#[must_use]
pub fn read_prose(manuscript: &str) -> Prose {
    if writer_markdown::too_many_marks(manuscript).is_some() {
        return plain_prose(manuscript);
    }
    let mut options = writer_markdown::options_for(manuscript);
    options.extension.front_matter_delimiter = None;
    let arena = Arena::new();
    let root = parse_document(&arena, manuscript, &options);
    let mut footnotes = HashMap::new();
    for node in root.children() {
        if let NodeValue::FootnoteDefinition(d) = &node.data().value {
            footnotes.entry(d.name.to_lowercase()).or_insert(node);
        }
    }
    let reader = Reader {
        footnotes,
        used: RefCell::new(HashSet::new()),
    };
    Prose {
        blocks: reader.blocks(root, 0, false),
    }
}

/// [`read_prose`] above the limit. One paragraph, so that nothing is held per line.
pub(crate) fn plain_prose(manuscript: &str) -> Prose {
    let mut text = String::with_capacity(manuscript.len());
    for line in manuscript.split(['\n', '\r']) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
    }
    let blocks = if text.is_empty() {
        Vec::new()
    } else {
        vec![Block::Paragraph(vec![Inline::Text(text)])]
    };
    Prose { blocks }
}

struct Reader<'a> {
    /// The footnote definitions by their label in lower case.
    footnotes: HashMap<String, &'a AstNode<'a>>,
    /// The labels of the footnotes that stand in the text already.
    used: RefCell<HashSet<String>>,
}

impl<'a> Reader<'a> {
    /// The blocks below `parent`. `in_note` says that they are part of a footnote.
    fn blocks(&self, parent: &'a AstNode<'a>, depth: usize, in_note: bool) -> Vec<Block> {
        let mut out = Vec::new();
        for node in parent.children() {
            self.block(node, depth, in_note, &mut out);
        }
        out
    }

    fn block(&self, node: &'a AstNode<'a>, depth: usize, in_note: bool, out: &mut Vec<Block>) {
        let value = &node.data().value;
        let flat = |out: &mut Vec<Block>| {
            let text = plain(node);
            if !text.is_empty() {
                out.push(Block::Paragraph(vec![Inline::Text(text)]));
            }
        };
        match value {
            NodeValue::FootnoteDefinition(_)
            | NodeValue::HtmlBlock(_)
            | NodeValue::FrontMatter(_) => {}
            NodeValue::Paragraph => {
                let text = self.inlines(node, depth, in_note);
                if !text.is_empty() {
                    out.push(Block::Paragraph(text));
                }
            }
            NodeValue::Heading(h) => {
                let text = self.inlines(node, depth, in_note);
                if !text.is_empty() {
                    out.push(Block::Heading {
                        level: h.level,
                        text,
                    });
                }
            }
            NodeValue::ThematicBreak => out.push(Block::SceneBreak),
            NodeValue::CodeBlock(code) => {
                let text = code.literal.strip_suffix('\n').unwrap_or(&code.literal);
                if !text.trim().is_empty() {
                    out.push(Block::Code(text.to_owned()));
                }
            }
            _ if depth >= MAX_DEPTH => flat(out),
            NodeValue::BlockQuote
            | NodeValue::MultilineBlockQuote(_)
            | NodeValue::Alert(_)
            | NodeValue::Callout(_) => {
                let inner = self.blocks(node, depth + 1, in_note);
                if !inner.is_empty() {
                    out.push(Block::Quote(inner));
                }
            }
            NodeValue::List(list) => {
                let items: Vec<Vec<Block>> = node
                    .children()
                    .map(|item| self.blocks(item, depth + 1, in_note))
                    .collect();
                if items.iter().any(|item| !item.is_empty()) {
                    out.push(Block::List {
                        ordered: list.list_type == ListType::Ordered,
                        start: list.start,
                        items,
                    });
                }
            }
            NodeValue::Table(_) => {
                let rows: Vec<Vec<Vec<Inline>>> = node
                    .children()
                    .map(|row| {
                        row.children()
                            .map(|cell| self.inlines(cell, depth, in_note))
                            .collect()
                    })
                    .collect();
                if rows.iter().flatten().any(|cell| !cell.is_empty()) {
                    out.push(Block::Table(rows));
                }
            }
            // Any other block: its blocks, or its text as a paragraph.
            _ => {
                if node.children().any(|c| c.data().value.block()) {
                    for child in node.children() {
                        self.block(child, depth + 1, in_note, out);
                    }
                } else {
                    let text = self.inlines(node, depth, in_note);
                    if !text.is_empty() {
                        out.push(Block::Paragraph(text));
                    }
                }
            }
        }
    }

    /// The inlines below `parent`, neighbouring texts joined; none if they show nothing,
    /// as the blank that is left between two images.
    fn inlines(&self, parent: &'a AstNode<'a>, depth: usize, in_note: bool) -> Vec<Inline> {
        let mut out = Vec::new();
        for node in parent.children() {
            self.inline(node, depth, in_note, &mut out);
        }
        let shows = out.iter().any(|inline| match inline {
            Inline::Text(text) | Inline::Code(text) => !text.trim().is_empty(),
            Inline::LineBreak => false,
            Inline::Emphasis(_) | Inline::Strong(_) | Inline::Strike(_) | Inline::Footnote(_) => {
                true
            }
        });
        if !shows {
            out.clear();
        }
        out
    }

    fn inline(&self, node: &'a AstNode<'a>, depth: usize, in_note: bool, out: &mut Vec<Inline>) {
        let below = |out: &mut Vec<Inline>| {
            for child in node.children() {
                self.inline(child, depth + 1, in_note, out);
            }
        };
        let nested = |wrap: fn(Vec<Inline>) -> Inline, out: &mut Vec<Inline>| {
            let inner = self.inlines(node, depth + 1, in_note);
            if !inner.is_empty() {
                out.push(wrap(inner));
            }
        };
        match &node.data().value {
            NodeValue::Text(text) => push_text(out, text),
            NodeValue::SoftBreak => push_text(out, " "),
            NodeValue::LineBreak => out.push(Inline::LineBreak),
            NodeValue::Code(code) => out.push(Inline::Code(code.literal.clone())),
            NodeValue::Math(math) => push_text(out, &math.literal),
            NodeValue::EscapedTag(text) => push_text(out, text),
            NodeValue::HtmlInline(_) | NodeValue::Raw(_) | NodeValue::Image(_) => {}
            NodeValue::WikiLink(link) if link.embed => {}
            NodeValue::FootnoteReference(reference) => {
                if in_note {
                    return;
                }
                let label = reference.name.to_lowercase();
                match self.footnotes.get(&label) {
                    Some(definition) => {
                        if self.used.borrow_mut().insert(label) {
                            let note = self.blocks(definition, 0, true);
                            // A footnote that shows nothing gets no mark.
                            if !note.is_empty() {
                                out.push(Inline::Footnote(note));
                            }
                        }
                    }
                    None => push_text(out, &format!("[^{}]", reference.name)),
                }
            }
            _ if depth >= MAX_DEPTH => push_text(out, &plain(node)),
            NodeValue::Emph => nested(Inline::Emphasis, out),
            NodeValue::Strong => nested(Inline::Strong, out),
            NodeValue::Strikethrough => nested(Inline::Strike, out),
            NodeValue::WikiLink(link) => {
                if node.first_child().is_some() {
                    below(out);
                } else {
                    push_text(out, &link.url);
                }
            }
            // Links and everything else: what stands in them.
            _ => below(out),
        }
    }
}

/// Adds `text` to `out`, to its last text if there is one.
fn push_text(out: &mut Vec<Inline>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text(last)) = out.last_mut() {
        last.push_str(text);
    } else {
        out.push(Inline::Text(text.to_owned()));
    }
}

/// The text of `node` and everything below it without markup, breaks as blanks.
fn plain<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for child in node.descendants() {
        match &child.data().value {
            NodeValue::Text(t) => out.push_str(t),
            NodeValue::Code(c) => out.push_str(&c.literal),
            NodeValue::CodeBlock(c) => out.push_str(&c.literal),
            NodeValue::Math(m) => out.push_str(&m.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            NodeValue::Paragraph | NodeValue::Heading(_) if !out.is_empty() => out.push(' '),
            _ => {}
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Block, Inline, plain_prose, read_prose};

    fn text(s: &str) -> Inline {
        Inline::Text(s.to_owned())
    }

    fn para(s: &str) -> Block {
        Block::Paragraph(vec![text(s)])
    }

    #[test]
    fn plain_prose_is_one_paragraph_of_trimmed_lines() {
        assert_eq!(
            plain_prose("\n  Eins \r\n\r\nzwei\r*drei*\t\n").blocks,
            vec![para("Eins zwei *drei*")]
        );
        assert_eq!(plain_prose(" \n\r\n\t").blocks, Vec::new());
    }

    #[test]
    fn headings_paragraphs_and_scene_breaks() {
        let prose = read_prose("# Titel\n\nEins\nzwei.\n\n---\n\nDrei.\n");
        assert_eq!(
            prose.blocks,
            vec![
                Block::Heading {
                    level: 1,
                    text: vec![text("Titel")]
                },
                para("Eins zwei."),
                Block::SceneBreak,
                para("Drei."),
            ]
        );
    }

    #[test]
    fn a_rule_on_the_first_line_is_a_scene_break_and_no_front_matter() {
        let prose = read_prose("---\n\nEins.\n\n---\n\nZwei.\n");
        assert_eq!(
            prose.blocks,
            vec![
                Block::SceneBreak,
                para("Eins."),
                Block::SceneBreak,
                para("Zwei.")
            ]
        );
    }

    #[test]
    fn emphasis_strong_strike_code_and_hard_breaks() {
        let prose = read_prose("Ein *kursives* und **fettes** ~~altes~~ `Wort`.  \nNeu.\n");
        assert_eq!(
            prose.blocks,
            vec![Block::Paragraph(vec![
                text("Ein "),
                Inline::Emphasis(vec![text("kursives")]),
                text(" und "),
                Inline::Strong(vec![text("fettes")]),
                text(" "),
                Inline::Strike(vec![text("altes")]),
                text(" "),
                Inline::Code("Wort".to_owned()),
                text("."),
                Inline::LineBreak,
                text("Neu."),
            ])]
        );
    }

    #[test]
    fn links_are_their_text_images_embeds_and_html_are_left_out() {
        let prose = read_prose(
            "Zu [[Konrad von Aktenberg]], [[Amt|dem Amt]] und [der Seite](https://example.org). \
             Bild ![Karte](karte.png) und ![[karte.png]] <span>hier</span>.\n\n<div>Block</div>\n",
        );
        assert_eq!(
            prose.blocks,
            vec![para(
                "Zu Konrad von Aktenberg, dem Amt und der Seite. Bild  und  hier."
            )]
        );
    }

    #[test]
    fn a_footnote_stands_at_its_reference() {
        let prose = read_prose("Text[^1] und[^x].\n\n[^1]: Die *Note*.\n\n    Zweiter Absatz.\n");
        assert_eq!(
            prose.blocks,
            vec![Block::Paragraph(vec![
                text("Text"),
                Inline::Footnote(vec![
                    Block::Paragraph(vec![
                        text("Die "),
                        Inline::Emphasis(vec![text("Note")]),
                        text(".")
                    ]),
                    para("Zweiter Absatz."),
                ]),
                text(" und[^x]."),
            ])]
        );
    }

    #[test]
    fn a_footnote_in_a_footnote_is_left_out() {
        let prose = read_prose("A[^1] B[^2].\n\n[^1]: Eins[^2].\n\n[^2]: Zwei[^1].\n");
        assert_eq!(
            prose.blocks,
            vec![Block::Paragraph(vec![
                text("A"),
                Inline::Footnote(vec![para("Eins.")]),
                text(" B"),
                Inline::Footnote(vec![para("Zwei.")]),
                text("."),
            ])]
        );
    }

    #[test]
    fn a_footnote_stands_only_at_its_first_reference() {
        let prose = read_prose("A[^1] B[^1] C[^1].\n\n[^1]: Eins.\n");
        assert_eq!(
            prose.blocks,
            vec![Block::Paragraph(vec![
                text("A"),
                Inline::Footnote(vec![para("Eins.")]),
                text(" B C."),
            ])]
        );
    }

    #[test]
    fn quotes_lists_code_and_tables() {
        let prose = read_prose(
            "> Zitat\n\n3. Drei\n4. Vier\n\n- [ ] Offen\n\n```\na\n  b\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        );
        assert_eq!(
            prose.blocks,
            vec![
                Block::Quote(vec![para("Zitat")]),
                Block::List {
                    ordered: true,
                    start: 3,
                    items: vec![vec![para("Drei")], vec![para("Vier")]],
                },
                Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![vec![para("Offen")]],
                },
                Block::Code("a\n  b".to_owned()),
                Block::Table(vec![
                    vec![vec![text("A")], vec![text("B")]],
                    vec![vec![text("1")], vec![text("2")]],
                ]),
            ]
        );
    }

    #[test]
    fn blocks_that_show_nothing_are_no_blocks() {
        for nothing in [
            ">\n",
            "> ![Bild](x.png)\n",
            "> <div>x</div>\n",
            "# \n",
            "```\n```\n",
            "-\n-\n",
            "- ![Bild](x.png)\n",
            "| |\n|---|\n| |\n",
            "![[karte.png]]\n",
            "![a](a.png)\n![b](b.png)\n",
            "# ![a](a.png) ![b](b.png)\n",
            "*![a](a.png) ![b](b.png)*  \n<br>\n",
        ] {
            assert_eq!(read_prose(nothing).blocks, vec![], "{nothing:?}");
        }
        // A footnote that shows nothing gets no mark.
        assert_eq!(
            read_prose("Text[^1].\n\n[^1]: ![Bild](x.png)\n").blocks,
            vec![para("Text.")]
        );
        // An empty item among others stays, so that the numbers stay.
        let prose = read_prose("1. Eins\n2.\n3. Drei\n");
        assert_eq!(
            prose.blocks,
            vec![Block::List {
                ordered: true,
                start: 1,
                items: vec![vec![para("Eins")], vec![], vec![para("Drei")]],
            }]
        );
    }

    #[test]
    fn deep_nesting_becomes_text_and_does_not_overflow() {
        let deep = format!("{}Tief.\n", "> ".repeat(20_000));
        let prose = read_prose(&deep);
        let mut depth = 0;
        let mut blocks = &prose.blocks;
        while let Some(Block::Quote(inner)) = blocks.first() {
            depth += 1;
            blocks = inner;
        }
        assert_eq!(depth, 32);
        assert_eq!(blocks, &vec![para("Tief.")]);
    }
}
