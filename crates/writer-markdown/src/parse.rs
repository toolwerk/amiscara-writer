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
    let trimmed = trim_behind(body, fields_start_behind(body, 1));
    parse_document(arena, &trimmed, options)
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
    let Some(open) = open else {
        return Cow::Borrowed(markdown);
    };
    let mut at = open;
    for (number, line) in markdown[open..].split_inclusive('\n').enumerate() {
        let content = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        if number > 0 && content.trim_end_matches([' ', '\t']) == "---" {
            if content == "---" {
                break;
            }
            let (kept, behind) = (&markdown[..at + 3], &markdown[at + content.len()..]);
            return Cow::Owned([kept, behind].concat());
        }
        at += line.len();
    }
    Cow::Borrowed(markdown)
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
