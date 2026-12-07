//! The blocks directly below the document, in document order.

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::parse::{options, plain_text};
use crate::position::{LineIndex, Pos};

/// A block directly below the document (not inside a quote, list or footnote).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub pos: Pos,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    /// A paragraph with its plain text (line breaks as spaces, trimmed).
    Paragraph { text: String },
    /// `---`, `***` or `___` on a line of its own.
    ThematicBreak,
    /// A heading, also a setext heading (`Text` with `---` below).
    Heading { level: u8, text: String },
    /// Every other block: quotes, lists, code, tables, footnote definitions, HTML.
    Other,
}

/// Reads the blocks directly below the document. The front matter is not a block.
/// Never fails: whatever is not Markdown is text.
pub fn blocks(text: &str) -> Vec<Block> {
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let index = LineIndex::new(body, has_bom);
    let arena = Arena::new();
    let root = parse_document(&arena, body, &options());
    let mut out: Vec<Block> = root
        .children()
        .filter_map(|node| {
            let ast = node.data();
            let kind = match &ast.value {
                NodeValue::FrontMatter(_) => return None,
                NodeValue::Paragraph => BlockKind::Paragraph {
                    text: plain_text(node),
                },
                NodeValue::ThematicBreak => BlockKind::ThematicBreak,
                NodeValue::Heading(h) => BlockKind::Heading {
                    level: h.level,
                    text: plain_text(node),
                },
                _ => BlockKind::Other,
            };
            let sp = ast.sourcepos;
            Some(Block {
                kind,
                pos: index.pos_of(
                    (sp.start.line, sp.start.column),
                    (sp.end.line, sp.end.column),
                ),
            })
        })
        .collect();
    // comrak moves footnote definitions to the end of the tree.
    out.sort_by_key(|b| b.pos.bytes.start);
    out
}

#[cfg(test)]
mod tests {
    use super::{BlockKind, blocks};

    fn kinds(text: &str) -> Vec<BlockKind> {
        blocks(text).into_iter().map(|b| b.kind).collect()
    }

    fn para(text: &str) -> BlockKind {
        BlockKind::Paragraph {
            text: text.to_owned(),
        }
    }

    #[test]
    fn breaks_inside_quotes_and_lists_are_not_blocks_of_the_document() {
        let text = "> Zitat\n>\n> ---\n\n- Punkt\n\n  ***\n\nText\n";
        assert_eq!(
            kinds(text),
            vec![BlockKind::Other, BlockKind::Other, para("Text")]
        );
    }

    #[test]
    fn a_line_of_dashes_right_below_text_makes_a_heading() {
        assert_eq!(
            kinds("Text\n---\n"),
            vec![BlockKind::Heading {
                level: 2,
                text: "Text".to_owned()
            }]
        );
    }

    #[test]
    fn stars_and_underscores_are_breaks_the_front_matter_is_none() {
        let text = "---\ntitel: A\n---\n\nEins\n\n***\n\nZwei\n\n___\n\nDrei\n";
        assert_eq!(
            kinds(text),
            vec![
                para("Eins"),
                BlockKind::ThematicBreak,
                para("Zwei"),
                BlockKind::ThematicBreak,
                para("Drei"),
            ]
        );
    }

    #[test]
    fn footnote_definitions_stay_in_document_order() {
        let text = "Text[^1]\n\n[^1]: Fußnote\n\n---\n\nWeiter\n";
        assert_eq!(
            kinds(text),
            vec![
                para("Text"),
                BlockKind::Other,
                BlockKind::ThematicBreak,
                para("Weiter"),
            ]
        );
    }

    #[test]
    fn positions_count_crlf_and_the_byte_order_mark() {
        let text = "\u{feff}# Ä\r\n\r\nEins\r\n\r\n---\r\n\r\nZwei\r\n";
        let b = blocks(text);
        assert_eq!(b.len(), 4);
        let zwei = &b[3];
        assert_eq!(&text[zwei.pos.bytes.start..zwei.pos.bytes.end], "Zwei");
        let expected = text[..zwei.pos.bytes.start]
            .replace("\r\n", "\n")
            .encode_utf16()
            .count();
        assert_eq!(zwei.pos.editor.start, expected);
        assert_eq!(zwei.pos.editor.end, expected + 4);
        let rule = &b[2];
        assert_eq!(rule.kind, BlockKind::ThematicBreak);
        assert_eq!(&text[rule.pos.bytes.start..rule.pos.bytes.end], "---");
    }
}
