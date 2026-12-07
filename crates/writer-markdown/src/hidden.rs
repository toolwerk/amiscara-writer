//! The lines of a text that lie in a comment block or a fenced code block.

use std::ops::RangeInclusive;

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::parse::options;

/// The lines of `text` that lie in a comment block `<!-- -->` or a fenced code block, as
/// the other functions of this crate read them: 1-based, inclusive, ordered by their first
/// line. Opening and closing lines count. A block in a list item or quote ends with it at
/// the latest. `text` has no front matter: a first line `---` opens none.
#[must_use]
pub fn hidden_lines(text: &str) -> Vec<RangeInclusive<usize>> {
    // Without these marks there is neither, and long texts need no parse.
    if !["<!--", "```", "~~~"]
        .iter()
        .any(|mark| text.contains(mark))
    {
        return Vec::new();
    }
    let mut o = options();
    o.extension.front_matter_delimiter = None;
    let arena = Arena::new();
    let root = parse_document(&arena, text, &o);
    let mut out: Vec<RangeInclusive<usize>> = root
        .descendants()
        .filter_map(|node| {
            let ast = node.data();
            let hidden = match &ast.value {
                // Type 2 is the comment `<!--` up to `-->`.
                NodeValue::HtmlBlock(h) => h.block_type == 2,
                NodeValue::CodeBlock(c) => c.fenced,
                _ => false,
            };
            let (start, end) = (ast.sourcepos.start.line, ast.sourcepos.end.line);
            hidden.then_some(start..=end.max(start))
        })
        .collect();
    // comrak moves footnote definitions to the end of the tree.
    out.sort_by_key(|r| *r.start());
    out
}

#[cfg(test)]
mod tests {
    use super::hidden_lines;

    /// First and last line of each block.
    fn hidden(text: &str) -> Vec<(usize, usize)> {
        hidden_lines(text)
            .into_iter()
            .map(|r| (*r.start(), *r.end()))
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
}
