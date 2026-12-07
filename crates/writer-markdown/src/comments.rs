//! The comments `<!-- -->` of a text, as blocks and inside paragraphs.

use comrak::Arena;
use comrak::nodes::NodeValue;

use crate::parse::tree;
use crate::position::{LineIndex, Pos};

const OPEN: &str = "<!--";
const CLOSE: &str = "-->";

/// The comments `<!-- ... -->` of `text`, ordered by their start and not overlapping. A
/// comment on lines of its own reaches up to and including the next `-->`, without one up
/// to the end of its block (the end of the text, its list item or its quote); text behind
/// `-->` on the same line is no comment, a further comment there reaches up to its own
/// `-->`, also on later lines. A comment inside a paragraph, heading or table is one too. In code
/// a comment is text. `text` may start with a byte order mark and front matter, as for
/// [`crate::blocks`]. Never fails.
#[must_use]
pub fn comments(text: &str) -> Vec<Pos> {
    // Without the mark there is no comment, and long texts need no parse.
    if !text.contains(OPEN) {
        return Vec::new();
    }
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let index = LineIndex::new(body, has_bom);
    let base = index.byte_base();
    let arena = Arena::new();
    let root = tree(&arena, body);
    let mut out = Vec::new();
    for node in root.descendants() {
        let ast = node.data();
        let sp = ast.sourcepos;
        // On a character boundary: comrak counts columns in table cells with `\|` short.
        let start = index
            .pos(index.byte_at(sp.start.line, sp.start.column), 0)
            .bytes
            .start
            - base;
        match &ast.value {
            // Type 2 is the comment `<!--` up to the line with `-->`.
            NodeValue::HtmlBlock(h) if h.block_type == 2 => {
                let whole = index.pos_of(
                    (sp.start.line, sp.start.column),
                    (sp.end.line, sp.end.column),
                );
                let end = (whole.bytes.end - base).max(start);
                let mut at = start;
                while at < end
                    && let Some(found) = body[at..end].find(OPEN)
                {
                    let open = at + found;
                    // `<!-->` and `<!--->` are closed comments already. A further
                    // comment on the closing line of the block reaches up to its own
                    // `-->` behind the block, without one to the end of the block.
                    let close = match body[open + 2..end].find(CLOSE) {
                        Some(c) => open + 2 + c + CLOSE.len(),
                        None if open > start => body[end..]
                            .find(CLOSE)
                            .map_or(end, |c| end + c + CLOSE.len()),
                        None => end,
                    };
                    out.push(index.pos(open, close));
                    at = close;
                }
            }
            NodeValue::HtmlInline(literal) if literal.starts_with(OPEN) => {
                // The literal leaves out the marks of quotes and list items on the
                // following lines; the source holds the `-->` that closed it. In table
                // cells with `\|` the column lies before the comment, so it is searched.
                if let Some(o) = body[start..].find(OPEN)
                    && let Some(c) = body[start + o + 2..].find(CLOSE)
                {
                    let open = start + o;
                    out.push(index.pos(open, open + 2 + c + CLOSE.len()));
                }
            }
            _ => {}
        }
    }
    // comrak moves footnote definitions to the end of the tree.
    out.sort_by_key(|p| p.bytes.start);
    // A comment inside another one (behind the closing line of a block) is part of it.
    let mut last_end = 0;
    out.retain(|p| {
        let keep = p.bytes.start >= last_end;
        if keep {
            last_end = p.bytes.end;
        }
        keep
    });
    out
}

#[cfg(test)]
mod tests {
    use super::comments;

    /// The text of each comment.
    fn found(text: &str) -> Vec<&str> {
        comments(text)
            .into_iter()
            .map(|p| &text[p.bytes.start..p.bytes.end])
            .collect()
    }

    #[test]
    fn a_comment_block_reaches_up_to_its_end_mark() {
        assert_eq!(
            found("Text.\n\n<!-- Notiz -->\n\nWeiter.\n"),
            ["<!-- Notiz -->"]
        );
        assert_eq!(
            found("<!--\nZwei\nZeilen\n-->\nText.\n"),
            ["<!--\nZwei\nZeilen\n-->"]
        );
        assert_eq!(
            found("<!-- a --> danach <!-- b -->\n"),
            ["<!-- a -->", "<!-- b -->"]
        );
        assert_eq!(found("<!-->\n\nText.\n"), ["<!-->"]);
    }

    #[test]
    fn a_comment_inside_a_sentence_is_one_too() {
        assert_eq!(found("Text <!-- Notiz --> weiter.\n"), ["<!-- Notiz -->"]);
        assert_eq!(
            found("Text <!-- über\nzwei Zeilen --> weiter.\n"),
            ["<!-- über\nzwei Zeilen -->"]
        );
        assert_eq!(
            found("> Zitat <!-- über\n> zwei --> weiter.\n"),
            ["<!-- über\n> zwei -->"]
        );
        assert_eq!(found("## Titel <!-- x -->\n"), ["<!-- x -->"]);
    }

    #[test]
    fn list_items_and_footnotes() {
        assert_eq!(found("- Punkt\n  <!--\n  Notiz\n"), ["<!--\n  Notiz"]);
        assert_eq!(found("- Punkt <!-- x -->\n"), ["<!-- x -->"]);
        let text = "Text[^1] <!-- a -->\n\n[^1]: Fuß <!-- b -->\n\nEnde <!-- c -->\n";
        assert_eq!(found(text), ["<!-- a -->", "<!-- b -->", "<!-- c -->"]);
    }

    #[test]
    fn comments_in_table_cells_with_escaped_pipes() {
        assert_eq!(
            found("| a |\n|---|\n| x \\| Ä<!-- n --> |\n"),
            ["<!-- n -->"]
        );
        assert_eq!(
            found("| a |\n|---|\n| x \\| \\| y <!-- n --> <!-- m --> |\n"),
            ["<!-- n -->", "<!-- m -->"]
        );
        assert_eq!(found("a\n-|\n\\|Ä<!-->"), ["<!-->"]);
    }

    #[test]
    fn a_second_comment_on_the_closing_line_reaches_to_its_end_mark() {
        let text = "<!-- a --> b <!-- c\nd\n-->\nWeiter <!-- e -->.\n";
        assert_eq!(found(text), ["<!-- a -->", "<!-- c\nd\n-->", "<!-- e -->"]);
        assert_eq!(found("<!-- a --> b <!-- c\nd\n"), ["<!-- a -->", "<!-- c"]);
        // A comment inside the one that reaches behind the block is part of it.
        assert_eq!(
            found("<!-- a --> b <!-- c\nd <!-- e -->\n"),
            ["<!-- a -->", "<!-- c\nd <!-- e -->"]
        );
    }

    #[test]
    fn a_comment_inside_other_html_is_part_of_it() {
        assert!(found("<div>\n<!-- x -->\n</div>\n").is_empty());
    }

    #[test]
    fn an_open_comment_in_a_quote_ends_with_it() {
        assert_eq!(
            found("> <!-- offen\n> noch\n\nDanach.\n"),
            ["<!-- offen\n> noch"]
        );
    }

    #[test]
    fn an_open_comment_reaches_to_the_end_of_its_block() {
        assert_eq!(found("Text.\n\n<!-- offen\nnoch\n"), ["<!-- offen\nnoch"]);
        assert_eq!(found("Text <!-- offen\n"), Vec::<&str>::new());
    }

    #[test]
    fn in_code_a_comment_is_text() {
        assert!(found("```\n<!-- x -->\n```\n").is_empty());
        assert!(found("    <!-- x -->\n").is_empty());
        assert!(found("Text `<!-- x -->` weiter.\n").is_empty());
    }

    #[test]
    fn positions_count_crlf_the_byte_order_mark_and_front_matter() {
        let text = "\u{feff}---\r\ntitel: <!-- x -->\r\n---\r\n\r\nÄ <!-- a -->\r\n\r\n<!--\r\nb\r\n-->\r\n";
        let all = comments(text);
        assert_eq!(found(text), ["<!-- a -->", "<!--\r\nb\r\n-->"]);
        let a = all[0];
        let expected = text[..a.bytes.start]
            .replace("\r\n", "\n")
            .encode_utf16()
            .count();
        assert_eq!(a.editor.start, expected);
        assert_eq!(a.editor.end, expected + "<!-- a -->".len());
        assert_eq!(
            all[1].editor.end - all[1].editor.start,
            "<!--\nb\n-->".len()
        );
    }

    #[test]
    fn without_the_mark_there_is_nothing() {
        assert!(comments("").is_empty());
        assert!(comments("Text --> und <!- nicht.\n").is_empty());
    }
}
