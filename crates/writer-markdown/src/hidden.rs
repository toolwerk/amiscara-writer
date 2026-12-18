//! The lines of a text that lie in a comment block or a fenced code block.

use std::ops::RangeInclusive;

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::parse::{options_for, too_many_marks};

/// A comment block `<!-- -->` or a fenced code block of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenBlock {
    /// 1-based and inclusive, with the opening and closing lines.
    pub lines: RangeInclusive<usize>,
    /// A comment that its list item, quote or the end of the text ended before a `-->`.
    pub open_comment: bool,
}

/// The comment blocks `<!-- -->` and fenced code blocks of `text`, as the other functions
/// of this crate read them, ordered by their first line. A block in a list item or quote
/// ends with it at the latest. `text` has no front matter: a first line `---` opens none.
/// None above [`crate::MAX_MARKS`], where the text is plain text.
#[must_use]
pub fn hidden_blocks(text: &str) -> Vec<HiddenBlock> {
    // Without these marks there is neither, and long texts need no parse.
    if !["<!--", "```", "~~~"]
        .iter()
        .any(|mark| text.contains(mark))
    {
        return Vec::new();
    }
    // Above the limit the text is plain text, without blocks.
    if too_many_marks(text).is_some() {
        return Vec::new();
    }
    let mut o = options_for(text);
    o.extension.front_matter_delimiter = None;
    let arena = Arena::new();
    let root = parse_document(&arena, text, &o);
    let mut out: Vec<HiddenBlock> = root
        .descendants()
        .filter_map(|node| {
            let ast = node.data();
            let open_comment = match &ast.value {
                // Type 2 is the comment `<!--` up to `-->`.
                NodeValue::HtmlBlock(h) if h.block_type == 2 => !h.literal.contains("-->"),
                NodeValue::CodeBlock(c) if c.fenced => false,
                _ => return None,
            };
            let (start, end) = (ast.sourcepos.start.line, ast.sourcepos.end.line);
            Some(HiddenBlock {
                lines: start..=end.max(start),
                open_comment,
            })
        })
        .collect();
    // comrak moves footnote definitions to the end of the tree.
    out.sort_by_key(|b| *b.lines.start());
    out
}

#[cfg(test)]
mod tests {
    use super::hidden_blocks;

    /// First and last line of each block.
    fn hidden(text: &str) -> Vec<(usize, usize)> {
        hidden_blocks(text)
            .into_iter()
            .map(|b| (*b.lines.start(), *b.lines.end()))
            .collect()
    }

    #[test]
    fn comments_and_fences() {
        assert_eq!(hidden("Text\n<!--\n## A\n-->\nB\n"), [(2, 4)]);
        assert_eq!(hidden("<!-- x -->\n```\n## A\n```\n"), [(1, 1), (2, 4)]);
        assert_eq!(hidden("<!--\n## A\n"), [(1, 2)]);
        assert_eq!(hidden("    <!--\n## A\n"), []);
        assert_eq!(hidden("Text <!--\n## A\n-->\n"), []);
        assert_eq!(hidden("    code\n<div>\n## A\n"), []);
    }

    #[test]
    fn a_block_in_a_list_item_ends_with_it() {
        assert_eq!(hidden("- Punkt\n  <!--\n## A\n-->\n"), [(2, 2)]);
        assert_eq!(hidden("- ```\n## A\n```\n"), [(1, 1), (3, 3)]);
        assert_eq!(hidden("> <!--\n## A\n"), [(1, 1)]);
    }

    #[test]
    fn a_first_line_rule_opens_no_front_matter() {
        assert_eq!(hidden("---\n```\nx\n```\n---\n"), [(2, 4)]);
    }

    #[test]
    fn blocks_in_footnotes_keep_the_order_of_the_text() {
        let text = "Text[^1]\n\n[^1]: Fuß\n\n    ```\n    x\n    ```\n\n<!--\nA\n-->\n";
        assert_eq!(hidden(text), [(5, 7), (9, 11)]);
    }

    #[test]
    fn open_comments_are_marked() {
        let open: Vec<_> = hidden_blocks("- <!--\n## A\n<!-- x -->\n```\n")
            .into_iter()
            .map(|b| b.open_comment)
            .collect();
        assert_eq!(open, [true, false, false]);
    }
}
