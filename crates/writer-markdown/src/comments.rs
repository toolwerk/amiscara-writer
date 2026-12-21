//! The comments `<!-- -->` of a text, as blocks and inside paragraphs.

use std::collections::HashMap;
use std::ops::Range;

use comrak::Arena;
use comrak::nodes::{AstNode, ListDelimType, ListType, NodeList, NodeValue};

use crate::parse::tree_in_place;
use crate::position::{LineIndex, Pos};

const OPEN: &str = "<!--";
const CLOSE: &str = "-->";

/// The comments `<!-- ... -->` of `text`, ordered by their start and not overlapping. A
/// comment on lines of its own reaches up to and including the next `-->`, without one up
/// to the end of its block (the end of the text, its list item, its quote or its footnote); text behind
/// `-->` on the same line is no comment, a further comment there reaches up to its own
/// `-->`, also on later lines, but in a footnote no further than its end. Footnotes without
/// a reference count too. A comment inside a paragraph, heading or table is one too. In code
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
    let (found, _) = collect(body, &index);
    found
        .into_iter()
        .map(|f| index.pos(f.open, f.close))
        .collect()
}

/// What to replace in a text to take a comment out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentCut {
    /// The bytes to leave out: the comment, in some cases with the rest of its lines.
    pub bytes: Range<usize>,
    /// What stands there instead; mostly nothing.
    pub insert: String,
}

/// The cuts that take the comments (see [`comments`]) out of `text` so that the rest
/// reads as Markdown as before: paragraphs, headings, breaks and lists stay what they
/// were. Ordered by their start and not overlapping. Never fails.
///
/// - A comment on lines of its own leaves a blank line, as it parts what stands before it
///   from what follows. Its lines go altogether only where a list item follows it
///   directly (the next item behind the end of its own, or a list inside its item), so
///   that a tight list stays tight.
/// - Text behind the `-->` of such a comment on the same line becomes a block of its own,
///   with a blank line before it (if a block precedes it) and behind it (unless a list
///   item follows directly, or a further comment there reaches behind the line).
/// - Between two blocks of one list item the blank line stays, so such a list gets loose.
/// - A comment inside a paragraph that fills its lines goes with these lines, as a blank
///   line would part the paragraph. At the end of a line the blanks before it go too, as
///   two blanks at the end of a line would break the line.
/// - Where the rest of a line would start a block that it did not start before (a
///   heading, a break, a list, a quote or fenced code), a backslash keeps it text.
/// - A comment between two lists of one kind keeps them apart: the items of the second
///   one get the other mark (`*` for `-`, `)` for `.`), each with a cut of its own.
/// - At the end of an item of an inner list before an item of an outer one, the blank
///   lines before the comment go with its lines, so that the outer list stays tight.
/// - A paragraph behind a comment that starts a list item moves up to the mark of the
///   item, so that it stays in the item.
/// - Where only the mark of the first item of a list stays right below a paragraph, a
///   blank line (a cut without bytes) keeps the mark from underlining the paragraph.
/// - For these rules of lists, comment blocks with nothing but comments right behind one
///   another go like one.
#[must_use]
pub fn comment_cuts(text: &str) -> Vec<CommentCut> {
    if !text.contains(OPEN) {
        return Vec::new();
    }
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let index = LineIndex::new(body, has_bom);
    let base = index.byte_base();
    let (found, html) = collect(body, &index);
    let brk = if body.contains("\r\n") {
        "\r\n"
    } else if body.contains('\n') || !body.contains('\r') {
        "\n"
    } else {
        "\r"
    };
    let mut cuts: Vec<CommentCut> = Vec::new();
    // For each cut the paragraph of its comment, if the rest of its line stays.
    let mut paragraphs: Vec<Option<Paragraph>> = Vec::new();
    // Cuts beside those of the comments: marks of list items and blank lines.
    let mut extras: Vec<CommentCut> = Vec::new();
    let mut i = 0;
    while i < found.len() {
        // No cut starts before the end of the one before it.
        let floor = cuts.last().map_or(0, |c| c.bytes.end);
        let first = &found[i];
        let mut next = i + 1;
        let mut paragraph = None;
        let cut = match first.block {
            // A block in the cut before it, behind a comment block whose paragraph moved up.
            Some(b)
                if first.open == html[b].start
                    && found[i..]
                        .iter()
                        .take_while(|f| f.block == Some(b))
                        .all(|f| f.close <= floor) =>
            {
                while next < found.len() && found[next].block == Some(b) {
                    next += 1;
                }
                i = next;
                continue;
            }
            Some(b) if first.open == html[b].start => {
                while next < found.len() && found[next].block == Some(b) {
                    next += 1;
                }
                let (cut, more, behind) =
                    block_cut(body, &html[b], &found[i..next], &found[next..], brk, floor);
                extras.extend(more);
                // Comments behind the `-->` that the cut takes along.
                while next < found.len() && found[next].close <= cut.bytes.end {
                    next += 1;
                }
                if behind {
                    paragraph = Some(Paragraph {
                        line: line_start(body, cut.bytes.end),
                        start: cut.bytes.end,
                        behind: true,
                    });
                }
                cut
            }
            // The start of its block lies in a comment that began before the block.
            Some(_) => CommentCut {
                bytes: first.open..first.close,
                insert: String::new(),
            },
            None => {
                // Comments with nothing but blanks between them go as one.
                let mut close = first.close;
                while next < found.len()
                    && found[next].block.is_none()
                    && is_blank(&body[close..found[next].open])
                {
                    close = found[next].close;
                    next += 1;
                }
                let (cut, lines) = inline_cut(body, first, close, floor);
                if !lines {
                    paragraph = first.paragraph;
                }
                cut
            }
        };
        cuts.push(cut);
        paragraphs.push(paragraph);
        i = next;
    }
    if !extras.is_empty() {
        let mut all: Vec<(CommentCut, Option<Paragraph>)> = cuts
            .into_iter()
            .zip(paragraphs)
            .chain(extras.into_iter().map(|cut| (cut, None)))
            .collect();
        all.sort_by_key(|(cut, _)| (cut.bytes.start, cut.bytes.end));
        // One that lies in a comment goes with it.
        let mut end = 0;
        all.retain(|(cut, _)| {
            let keep = cut.bytes.start >= end;
            if keep {
                end = cut.bytes.end;
            }
            keep
        });
        (cuts, paragraphs) = all.into_iter().unzip();
    }
    keep_text(body, &mut cuts, &paragraphs);
    for cut in &mut cuts {
        cut.bytes = cut.bytes.start + base..cut.bytes.end + base;
    }
    cuts
}

/// A comment with its byte range in the body.
struct Found {
    open: usize,
    close: usize,
    /// The comment block (index into the blocks) it was found in, `None` inside a
    /// paragraph, heading or table.
    block: Option<usize>,
    /// The paragraph or underlined heading it stands in, `None` in a comment block, a
    /// heading with `#` or a table.
    paragraph: Option<Paragraph>,
    /// Whether nothing of its paragraph stands before it on its line.
    after_break: bool,
}

/// The paragraph of a comment.
#[derive(Clone, Copy)]
struct Paragraph {
    /// The byte its first line starts at.
    line: usize,
    /// The byte its text starts at.
    start: usize,
    /// Whether it is the text behind the `-->` of a comment that started in a comment
    /// block before it: its text starts right behind the cut, and what stood before the
    /// cut is no text of it.
    behind: bool,
}

/// A comment block: an HTML block that starts with `<!--`.
struct CommentBlock {
    /// Byte range in the body, from `<!--` to the end of its last line.
    start: usize,
    end: usize,
    /// Whether a block precedes it in its list item, quote, footnote or the document.
    has_prev: bool,
    /// Whether the line behind it starts a list item, see [`ends_item_before_item`].
    before_item: bool,
    /// Whether that item belongs to a list around the list of its own item.
    outer_item: bool,
    /// If it is the first block of a list item and a paragraph follows it, behind
    /// further comment blocks that hold nothing but comments: the end of the last of
    /// these blocks (its own end without them) and where the paragraph starts.
    join: Option<(usize, usize)>,
    /// Whether it is the first block of the first item of a list right below a paragraph.
    below_paragraph: bool,
    /// The cuts that give the items of the list behind it another mark, if it stands
    /// alone between two lists of one kind, see [`other_marks`].
    marks: Vec<CommentCut>,
    /// If its last comment reaches into a paragraph or underlined heading behind it:
    /// the end of the last line of that paragraph and the number of quotes around it.
    into: Option<(usize, usize)>,
}

/// The comments of `body`, ordered by their start and not overlapping, and the comment
/// blocks they were found in.
fn collect(body: &str, index: &LineIndex) -> (Vec<Found>, Vec<CommentBlock>) {
    let arena = Arena::new();
    let root = tree_in_place(&arena, body);
    let mut out = Vec::new();
    let mut html = Vec::new();
    // The paragraph or underlined heading the walk is in: text follows its block, and a
    // block with text holds no further block.
    let mut paragraph: Option<Paragraph> = None;
    // The marks of the lists that are written with another one, by their start.
    let mut written: HashMap<usize, u8> = HashMap::new();
    // The comment blocks that hold nothing but comments, by their start: their index
    // and the sibling before them that is no such block.
    let mut alone_blocks: HashMap<usize, (usize, Option<&AstNode>)> = HashMap::new();
    // Pairs of such blocks (indices) where the second follows the first right away.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    // For each comment block where the paragraph behind it starts, and whether it is the
    // first block of its list item.
    let mut behind: Vec<(Option<usize>, bool)> = Vec::new();
    let mut footnotes = FootnoteBounds::new();
    for node in root.descendants() {
        let ast = node.data();
        let sp = ast.sourcepos;
        // On a character boundary: comrak counts columns in table cells with `\|` short.
        let byte = |line, column| {
            index.pos(index.byte_at(line, column), 0).bytes.start - index.byte_base()
        };
        let start = byte(sp.start.line, sp.start.column);
        match &ast.value {
            // Type 2 is the comment `<!--` up to the line with `-->`.
            NodeValue::HtmlBlock(h) if h.block_type == 2 => {
                // comrak counts the columns behind a tab as on screen, so the block is
                // read from its lines: from the last `<!--` of its first line that starts
                // at or before the column to the end of its last line.
                let node_start = start;
                let first = index.byte_at(sp.start.line, 1);
                let line = &body[first..content_end(body, first)];
                let column = (start - first).min(line.len());
                let start = line
                    .match_indices(OPEN)
                    .map(|(o, _)| o)
                    .take_while(|o| *o <= column)
                    .last()
                    .map_or(start, |o| first + o);
                let end = content_end(body, index.byte_at(sp.end.line, 1)).max(start);
                let (before_item, outer_item) = ends_item_before_item(node);
                let first_of_item =
                    previous_block(node).is_none() && node.parent().is_some_and(is_item);
                let paragraph_behind = next_block(node)
                    .filter(|next| matches!(next.data().value, NodeValue::Paragraph))
                    .map(|next| {
                        let at = next.data().sourcepos.start;
                        byte(at.line, at.column)
                    });
                behind.push((paragraph_behind, first_of_item));
                let below_paragraph = first_of_item
                    && node
                        .parent()
                        .filter(|item| previous_block(item).is_none())
                        .and_then(|item| item.parent())
                        .is_some_and(|list| {
                            previous_block(list).is_some_and(|before| {
                                let before = before.data();
                                matches!(before.value, NodeValue::Paragraph)
                                    && before.sourcepos.end.line + 1
                                        == list.data().sourcepos.start.line
                            })
                        });
                html.push(CommentBlock {
                    start,
                    end,
                    // A footnote right before it is a block before it too, though it parts
                    // no lists (see [`previous_block`]).
                    has_prev: previous_block(node)
                        .is_some_and(|p| !matches!(p.data().value, NodeValue::FrontMatter(_)))
                        || node.previous_sibling().is_some_and(is_footnote),
                    before_item,
                    outer_item,
                    join: None,
                    below_paragraph,
                    marks: Vec::new(),
                    into: None,
                });
                let first_found = out.len();
                let mut at = start;
                while at < end
                    && let Some(found) = body[at..end].find(OPEN)
                {
                    let open = at + found;
                    // `<!-->` and `<!--->` are closed comments already. A further
                    // comment on the closing line of the block reaches up to its own
                    // `-->` behind the block, without one to the end of the block. In a
                    // footnote it reaches no further than the end of the footnote, as a
                    // footnote is kept or left out as a whole.
                    let close = match body[open + 2..end].find(CLOSE) {
                        Some(c) => open + 2 + c + CLOSE.len(),
                        None if open > start => {
                            let limit = footnote_end(node, body, index, end, &mut footnotes)
                                .map_or(body.len(), |e| e.max(end));
                            body[end..limit]
                                .find(CLOSE)
                                .map_or(end, |c| end + c + CLOSE.len())
                        }
                        None => end,
                    };
                    out.push(Found {
                        open,
                        close,
                        block: Some(html.len() - 1),
                        paragraph: None,
                        after_break: false,
                    });
                    at = close;
                }
                // The paragraph its last comment reaches into.
                if let Some(close) = out[first_found..]
                    .last()
                    .map(|last| last.close)
                    .filter(|&close| close > end)
                {
                    html.last_mut().expect("pushed above").into =
                        paragraph_into(node, close, body, index, &byte);
                }
                // Nothing but comments, none of them reaching behind the block.
                let comments = &out[first_found..];
                let alone = comments
                    .last()
                    .is_some_and(|last| last.close <= end && is_blank(&body[last.close..end]))
                    && comments
                        .windows(2)
                        .all(|pair| is_blank(&body[pair[0].close..pair[1].open]));
                if alone {
                    let this = html.len() - 1;
                    // Further such blocks before it do not part two lists either.
                    let previous = previous_block(node);
                    let alone_before = previous.and_then(|p| {
                        let at = p.data().sourcepos.start;
                        matches!(p.data().value, NodeValue::HtmlBlock(_))
                            .then(|| alone_blocks.get(&byte(at.line, at.column)).copied())
                            .flatten()
                    });
                    // Only blank lines may stand between the two: comrak keeps no node for
                    // a link or footnote definition there.
                    let alone_before = alone_before.filter(|(index, _)| {
                        let gap = &body[html[*index].end.min(html[this].start)..html[this].start];
                        is_margin(&gap.replace(['\n', '\r'], ""))
                    });
                    let before = match alone_before {
                        Some((index, before)) => {
                            runs.push((index, this));
                            before
                        }
                        None => previous,
                    };
                    alone_blocks.insert(node_start, (this, before));
                    html[this].marks = other_marks(node, before, body, &byte, &mut written);
                    // With the other mark the second list starts right behind the first
                    // one. In a list item a blank line would loosen the list of the item;
                    // a second list further in than the first needs it, or it would go
                    // into the last item of the first one.
                    let column = |n: Option<&AstNode>| n.map(|n| n.data().sourcepos.start.column);
                    if !html[this].marks.is_empty()
                        && node.ancestors().any(is_item)
                        && column(next_block(node)) <= column(before)
                    {
                        html[this].before_item = true;
                    }
                }
            }
            NodeValue::HtmlInline(literal) if literal.starts_with(OPEN) => {
                // The literal leaves out the marks of quotes and list items on the
                // following lines; the source holds the `-->` that closed it. In table
                // cells with `\|` the column lies before the comment, so it is searched.
                // The literal may hold several comments right behind one another: as
                // many as it closes are searched in the source, each one found, those
                // behind the first one no further than the end of the node.
                let mut after_break = node.previous_sibling().is_none_or(|p| {
                    matches!(p.data().value, NodeValue::SoftBreak | NodeValue::LineBreak)
                });
                // The block the node stands in: a code span ends in it.
                let container = node.ancestors().find(|n| {
                    matches!(
                        n.data().value,
                        NodeValue::Paragraph | NodeValue::Heading(_) | NodeValue::TableCell
                    )
                });
                let in_cell =
                    container.is_some_and(|c| matches!(c.data().value, NodeValue::TableCell));
                let span_end = container.map_or(body.len(), |c| {
                    content_end(body, index.byte_at(c.data().sourcepos.end.line, 1))
                });
                // In a table cell comrak counts each `\|` before the end one column short.
                let mut column = sp.end.column;
                if in_cell {
                    let line = index.byte_at(sp.end.line, 1);
                    loop {
                        let at = index.byte_at(sp.end.line, column).max(line);
                        let next = sp.end.column + body[line..at].matches("\\|").count();
                        if next == column {
                            break;
                        }
                        column = next;
                    }
                }
                let last = byte(sp.end.line, column);
                let node_end = body[last..]
                    .chars()
                    .next()
                    .map_or(last, |c| last + c.len_utf8());
                let limits = (node_end, span_end.max(node_end));
                let mut at = start;
                for number in 0..closed_comments(literal) {
                    let Some((open, close)) = next_comment(body, at, number == 0, limits) else {
                        break;
                    };
                    out.push(Found {
                        open,
                        close,
                        block: None,
                        paragraph,
                        after_break,
                    });
                    after_break = false;
                    at = close;
                }
            }
            value if value.block() => {
                paragraph = match value {
                    NodeValue::Paragraph => true,
                    // The lines above the underline read like those of a paragraph.
                    NodeValue::Heading(heading) => heading.setext,
                    _ => false,
                }
                .then(|| Paragraph {
                    line: index.byte_at(sp.start.line, 1),
                    start,
                    behind: false,
                });
            }
            _ => {}
        }
    }
    // A run of comment blocks with nothing but comments goes like its last block: before
    // a list item, or before the paragraph that moves up to the mark of the item.
    let mut join_from: Vec<usize> = html.iter().map(|block| block.end).collect();
    for &(first, second) in runs.iter().rev() {
        html[first].before_item = html[second].before_item;
        html[first].outer_item = html[second].outer_item;
        behind[first].0 = behind[second].0;
        join_from[first] = join_from[second];
    }
    for ((block, (paragraph_behind, first_of_item)), from) in
        html.iter_mut().zip(behind).zip(join_from)
    {
        if first_of_item {
            block.join = paragraph_behind.map(|join| (from, join));
        }
    }
    // A comment reaching behind its block comes before those found in later nodes.
    out.sort_by_key(|f| f.open);
    // A comment inside another one (behind the closing line of a block) is part of it.
    let mut last_end = 0;
    out.retain(|f| {
        let keep = f.open >= last_end;
        if keep {
            last_end = f.close;
        }
        keep
    });
    (out, html)
}

/// How many comments `<!-- ... -->` stand closed in `literal`, searched as in the body
/// with [`next_comment`].
fn closed_comments(literal: &str) -> usize {
    let mut count = 0;
    let mut at = 0;
    let end = literal.len();
    while let Some((_, close)) = next_comment(literal, at, count == 0, (end, end)) {
        count += 1;
        at = close;
    }
    count
}

/// The next comment `<!-- ... -->` in `text` from byte `at`, as its open and close byte.
/// Unless it is the `first` of an inline node, a `<!--` in a code span or behind a
/// backslash that is not escaped itself stays text: comrak reads some inline comments up
/// to a later `-->`, and what stands between them reads as in the paragraph.
///
/// A comment that is not the first one ends no further than the first byte of `limits`;
/// a code span that starts before it may end behind it, up to the second byte.
fn next_comment(
    text: &str,
    at: usize,
    first: bool,
    (limit, span_limit): (usize, usize),
) -> Option<(usize, usize)> {
    let close_of = |open: usize| {
        let c = text[open + 2..].find(CLOSE)?;
        Some((open, open + 2 + c + CLOSE.len()))
    };
    if first {
        return close_of(at + text[at..].find(OPEN)?);
    }
    let escaped = |j: usize| {
        let before = &text[..j];
        (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
    };
    let mut i = at;
    loop {
        if i >= limit {
            return None;
        }
        let j = i + text[i..limit].find(['`', '<'])?;
        if text[j..].starts_with('`') {
            let run = text[j..].len() - text[j..].trim_start_matches('`').len();
            if escaped(j) {
                i = j + 1;
                continue;
            }
            // A code span ends with a run of as many backticks; without one they are text.
            let mut k = j + run;
            i = loop {
                let Some(found) = text[k..span_limit.max(k)].find('`') else {
                    break j + run;
                };
                let from = k + found;
                let len = text[from..].len() - text[from..].trim_start_matches('`').len();
                if len == run {
                    break from + len;
                }
                k = from + len;
            };
        } else if text[j..].starts_with(OPEN) && !escaped(j) {
            return close_of(j).filter(|&(_, close)| close <= limit);
        } else {
            i = j + 1;
        }
    }
}

/// For each footnote definition, by the byte it starts at: the byte behind its last line
/// and the starts of the lines of further footnotes inside it, in their order.
type FootnoteBounds = HashMap<usize, (usize, Vec<usize>)>;

/// Up to where a comment that starts in block `node` and reaches behind its `end` may
/// reach, if it stands in a footnote definition: the byte behind the last line of the
/// footnote, or the start of the line of a further footnote inside it behind `end`.
/// `bounds` keeps what was read of each footnote, so that it is read once.
fn footnote_end<'a>(
    node: &'a AstNode<'a>,
    body: &str,
    index: &LineIndex,
    end: usize,
    bounds: &mut FootnoteBounds,
) -> Option<usize> {
    let footnote = node.ancestors().find(|n| is_footnote(n))?;
    let sp = footnote.data().sourcepos;
    let key = index.byte_at(sp.start.line, sp.start.column);
    let (last, inner) = bounds.entry(key).or_insert_with(|| {
        let last = content_end(body, index.byte_at(sp.end.line, 1));
        let mut inner: Vec<usize> = footnote
            .descendants()
            .skip(1)
            .filter(|n| is_footnote(n))
            .map(|n| index.byte_at(n.data().sourcepos.start.line, 1))
            .collect();
        inner.sort_unstable();
        (last, inner)
    });
    let next = inner.get(inner.partition_point(|&at| at <= end));
    Some(next.map_or(*last, |&at| at.min(*last)))
}

/// The block behind `node`, passing over footnote definitions: the tree holds them where
/// they stand, but they part no lists and paragraphs, as comrak moves them away.
fn next_block<'a>(node: &'a AstNode<'a>) -> Option<&'a AstNode<'a>> {
    std::iter::successors(node.next_sibling(), |n| n.next_sibling()).find(|n| !is_footnote(n))
}

/// The block before `node`, passing over footnote definitions, see [`next_block`].
fn previous_block<'a>(node: &'a AstNode<'a>) -> Option<&'a AstNode<'a>> {
    std::iter::successors(node.previous_sibling(), |n| n.previous_sibling())
        .find(|n| !is_footnote(n))
}

/// Whether `node` is a footnote definition.
fn is_footnote<'a>(node: &'a AstNode<'a>) -> bool {
    matches!(node.data().value, NodeValue::FootnoteDefinition(_))
}

/// Whether `node` is a list item.
fn is_item<'a>(node: &'a AstNode<'a>) -> bool {
    matches!(
        node.data().value,
        NodeValue::Item(_) | NodeValue::TaskItem(_)
    )
}

/// The mark that tells the list `list` from another one of its kind: the character of
/// its bullets or the one behind its numbers.
fn list_mark(list: &NodeList) -> u8 {
    match (list.list_type, list.delimiter) {
        (ListType::Bullet, _) => list.bullet_char,
        (ListType::Ordered, ListDelimType::Paren) => b')',
        (ListType::Ordered, ListDelimType::Period) => b'.',
    }
}

/// The cuts that give the items of the list behind the comment block `node` another
/// mark, if a list of the same kind and mark stands before the block: without the
/// comment the two would be one list. Empty if nothing is to do or no mark is free, or
/// if a mark does not stand where the parser saw it. `before` is the sibling before the
/// block, behind further comment blocks that hold nothing but comments. A mark that
/// would make a break of the line of an item (`* **`) is not free. `written` holds the
/// new marks by the start of their lists, `byte` gives the byte of a line and column.
fn other_marks<'a>(
    node: &'a AstNode<'a>,
    before: Option<&'a AstNode<'a>>,
    body: &str,
    byte: &impl Fn(usize, usize) -> usize,
    written: &mut HashMap<usize, u8>,
) -> Vec<CommentCut> {
    let start = |n: &'a AstNode<'a>| {
        let at = n.data().sourcepos.start;
        byte(at.line, at.column)
    };
    let (Some(before), Some(behind)) = (before, next_block(node)) else {
        return Vec::new();
    };
    let (NodeValue::List(first), NodeValue::List(second)) =
        (&before.data().value, &behind.data().value)
    else {
        return Vec::new();
    };
    let old = list_mark(second);
    let taken = written
        .get(&start(before))
        .copied()
        .unwrap_or(list_mark(first));
    if first.list_type != second.list_type || old != taken {
        return Vec::new();
    }
    // A list right behind the second one stays another list too.
    let next = next_block(behind).and_then(|n| match &n.data().value {
        NodeValue::List(third) if third.list_type == second.list_type => Some(list_mark(third)),
        _ => None,
    });
    let marks: &[u8] = match second.list_type {
        ListType::Bullet => b"-*+",
        ListType::Ordered => b".)",
    };
    // Where the mark of each item stands.
    let mut at_marks = Vec::new();
    for item in behind.children() {
        let mut at = start(item);
        if second.list_type == ListType::Ordered {
            at += body[at..].bytes().take_while(u8::is_ascii_digit).count();
        }
        if body.as_bytes().get(at) != Some(&old) {
            return Vec::new();
        }
        at_marks.push(at);
    }
    let Some(new) = marks.iter().copied().find(|mark| {
        *mark != taken
            && Some(*mark) != next
            && !at_marks.iter().any(|at| {
                let line = &body[at + 1..content_end(body, *at)];
                is_break(&format!("{}{line}", char::from(*mark)))
            })
    }) else {
        return Vec::new();
    };
    let cuts = at_marks
        .into_iter()
        .map(|at| CommentCut {
            bytes: at..at + 1,
            insert: char::from(new).to_string(),
        })
        .collect();
    written.insert(start(behind), new);
    cuts
}

/// Whether the line behind the block `node` starts a list item for sure: the block is
/// the last of a list item, also inside its last list or quote, and the next item of the
/// list follows, or a list follows the block that also starts right below a paragraph.
/// And whether that item belongs to a list around the list of the item of the block.
fn ends_item_before_item<'a>(node: &'a AstNode<'a>) -> (bool, bool) {
    if let Some(next) = next_block(node) {
        // Only below a paragraph the blank line is not needed, and only a list of
        // bullets or one that counts from 1 starts there, if text stands on the line of
        // its first mark: a mark alone would underline the paragraph as a heading.
        let NodeValue::List(list) = &next.data().value else {
            return (false, false);
        };
        let below_paragraph =
            previous_block(node).is_some_and(|p| matches!(p.data().value, NodeValue::Paragraph));
        let text_on_first_line = next.first_child().is_some_and(|item| {
            item.first_child().is_some_and(|b| {
                let block = b.data();
                block.sourcepos.start.line == item.data().sourcepos.start.line
                    && !matches!(block.value, NodeValue::HtmlBlock(_))
            })
        });
        let starts = below_paragraph
            && text_on_first_line
            && (list.list_type == ListType::Bullet || list.start == 1);
        return (starts, false);
    }
    let mut cur = node;
    // The list items left on the way up.
    let mut items = 0;
    loop {
        if next_block(cur).is_some() {
            return (is_item(cur), is_item(cur) && items > 1);
        }
        match cur.parent() {
            Some(p)
                if is_item(p)
                    || matches!(p.data().value, NodeValue::List(_) | NodeValue::BlockQuote) =>
            {
                items += usize::from(is_item(p));
                cur = p;
            }
            _ => return (false, false),
        }
    }
}

/// The cut for the comments of a comment block, `found` in their order, the cuts that
/// go with it (other marks for the list behind it or a blank line before its line) and
/// whether text of a paragraph follows right behind the cut, behind the `-->` of a last
/// comment that reaches behind the block.
fn block_cut(
    body: &str,
    block: &CommentBlock,
    found: &[Found],
    later: &[Found],
    brk: &str,
    floor: usize,
) -> (CommentCut, Vec<CommentCut>, bool) {
    let last = &found[found.len() - 1];
    // The last comment may reach behind the block; then the block has no end of its own.
    let over = last.close > block.end;
    let end = block.end.max(last.close);
    let mut rest = String::new();
    for pair in found.windows(2) {
        rest.push_str(&body[pair[0].close..pair[1].open]);
    }
    if !over {
        rest.push_str(&body[last.close..block.end]);
    }
    let rest = rest.trim_matches([' ', '\t']);
    let line = line_start(body, block.start);
    // What stands before the block on its line: the marks of quotes and blanks, on the
    // first line of a list item or footnote also its mark.
    let before = &body[line.max(floor).min(block.start)..block.start];
    // A blank line inside the same quotes and list items.
    let margin: String = before
        .chars()
        .map(|c| {
            if matches!(c, ' ' | '\t' | '>') {
                c
            } else {
                ' '
            }
        })
        .collect();
    if over {
        // The text behind the `-->` was a paragraph in the chapter, apart from the rest
        // of the first line of the block. It starts right behind the cut, without the
        // blanks and further comments before it, or on the next line of its paragraph
        // if nothing else stands behind the `-->`; `keep_text` keeps it text.
        // Further comments right behind it, with nothing but blanks between them, go too.
        let mut chain = last.close;
        for f in later {
            if !is_blank(&body[chain..f.open]) {
                break;
            }
            chain = f.close;
        }
        let line_end = content_end(body, chain);
        let after = &body[chain..line_end];
        let text = line_end - after.trim_start_matches([' ', '\t']).len();
        let cut_end = match block.into {
            Some((paragraph_end, depth)) if text == line_end && line_end < paragraph_end => {
                next_line_text(body, line_end, depth)
            }
            _ => text,
        };
        let behind = cut_end > text || text < line_end;
        let mut insert = String::new();
        if block.has_prev && (behind || !rest.is_empty()) {
            insert.push_str(brk);
            insert.push_str(&margin);
        }
        if !rest.is_empty() {
            push_text(&mut insert, rest);
            if behind {
                for _ in 0..2 {
                    insert.push_str(brk);
                    insert.push_str(&margin);
                }
            }
        }
        let cut = CommentCut {
            bytes: block.start..cut_end,
            insert,
        };
        return (cut, Vec::new(), behind);
    }
    if rest.is_empty() {
        let mut more = Vec::new();
        let lines = block.has_prev && block.before_item && line >= floor && is_margin(before);
        let bytes = if lines {
            // Before an item of an outer list a blank line would loosen that list.
            let mut start = line;
            while block.outer_item && start > floor {
                let content = start - break_len_before(body, start);
                let blank = line_start(body, content);
                // A line with a further `>` is an empty quote, no blank line.
                let quotes = |text: &str| text.matches('>').count();
                let above = &body[blank..content];
                if blank < floor || !is_margin(above) || quotes(above) > quotes(before) {
                    break;
                }
                start = blank;
            }
            let content = content_end(body, end);
            start..content + break_len(body, content)
        } else if let Some((from, join)) = block.join
            && join > from
            && is_margin(&body[from..join].replace(['\n', '\r'], ""))
        {
            // The paragraph moves up to the mark of the item and so stays in it. A
            // backslash keeps it text where it would read as a break or a task there.
            let text = &body[join..content_end(body, join)];
            let marks = body[line..block.start].trim_start_matches([' ', '\t', '>']);
            let task = ["[ ]", "[x]", "[X]"].iter().any(|box_| {
                text.strip_prefix(box_)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
            });
            if task || is_break(&format!("{marks}{text}")) {
                let cut = CommentCut {
                    bytes: block.start..join,
                    insert: "\\".to_string(),
                };
                return (cut, more, false);
            }
            block.start..join
        } else {
            if block.below_paragraph && !is_margin(before) && line >= floor {
                // The mark alone would not start a list below the paragraph, or would
                // underline it as a heading.
                let margin = &body[line..block.start];
                let margin =
                    &margin[..margin.len() - margin.trim_start_matches([' ', '\t', '>']).len()];
                more.push(CommentCut {
                    bytes: line..line,
                    insert: format!("{}{brk}", margin.trim_end_matches([' ', '\t'])),
                });
            }
            block.start..end
        };
        more.extend(block.marks.iter().cloned());
        let cut = CommentCut {
            bytes,
            insert: String::new(),
        };
        return (cut, more, false);
    }
    let mut insert = String::new();
    if block.has_prev {
        insert.push_str(brk);
        insert.push_str(&margin);
    }
    push_text(&mut insert, rest);
    if !block.before_item {
        insert.push_str(brk);
        insert.push_str(&margin);
    }
    let cut = CommentCut {
        bytes: block.start..end,
        insert,
    };
    (cut, Vec::new(), false)
}

/// Appends `rest` to `insert` as text: a backslash goes before a mark that would start
/// a block, see [`block_mark`].
fn push_text(insert: &mut String, rest: &str) {
    match block_mark(rest) {
        Some(mark) => {
            insert.push_str(&rest[..mark]);
            insert.push('\\');
            insert.push_str(&rest[mark..]);
        }
        None => insert.push_str(rest),
    }
}

/// The paragraph or underlined heading behind comment block `node` that a comment
/// closing at byte `close` reaches into: the end of its last line and the number of
/// quotes around it. `byte` gives the byte of a line and column.
fn paragraph_into<'a>(
    node: &'a AstNode<'a>,
    close: usize,
    body: &str,
    index: &LineIndex,
    byte: &impl Fn(usize, usize) -> usize,
) -> Option<(usize, usize)> {
    let start_of = |n: &AstNode| {
        let at = n.data().sourcepos.start;
        byte(at.line, at.column)
    };
    let line_end = |n: &AstNode| content_end(body, index.byte_at(n.data().sourcepos.end.line, 1));
    let into = std::iter::successors(next_block(node), |n| next_block(n))
        .take_while(|n| start_of(n) <= close)
        .find(|n| {
            let reads_on = match &n.data().value {
                NodeValue::Paragraph => true,
                NodeValue::Heading(heading) => heading.setext,
                _ => false,
            };
            reads_on && line_end(n) > close
        })?;
    let depth = node
        .ancestors()
        .filter(|n| matches!(n.data().value, NodeValue::BlockQuote))
        .count();
    Some((line_end(into), depth))
}

/// Where the text of the line behind the one that ends at `line_end` starts: past the
/// marks of the `depth` quotes it stands in and the blanks. A further `>` is text.
fn next_line_text(body: &str, line_end: usize, depth: usize) -> usize {
    let mut at = line_end + break_len(body, line_end);
    let mut quotes = 0;
    while let Some(c) = body[at..].chars().next() {
        match c {
            ' ' | '\t' => {}
            '>' if quotes < depth => quotes += 1,
            _ => break,
        }
        at += 1;
    }
    at
}

/// The cut for the comments from `first` up to `close` inside a paragraph, heading or
/// table, and whether it takes their lines altogether.
fn inline_cut(body: &str, first: &Found, close: usize, floor: usize) -> (CommentCut, bool) {
    let open = first.open;
    let line = line_start(body, open);
    let content = content_end(body, close);
    let before = &body[line.max(floor).min(open)..open];
    // A `>` before it may be text of the paragraph, on an indented line.
    let lines =
        is_blank(&body[close..content]) && line >= floor && is_margin(before) && first.after_break;
    let bytes = if !is_blank(&body[close..content]) {
        open..close
    } else if lines {
        // Nothing else stands on its lines.
        line..content + break_len(body, content)
    } else {
        let kept = before.trim_end_matches([' ', '\t']);
        // A backslash at the end of a line would break the line, one blank keeps it text.
        let blank = usize::from(kept.ends_with('\\') && kept.len() < before.len());
        open - before.len() + kept.len() + blank..close
    };
    let cut = CommentCut {
        bytes,
        insert: String::new(),
    };
    (cut, lines)
}

/// Keeps the rest of a line of a paragraph text where the cuts would make it start a
/// block: a backslash goes before its mark, into the cut next to it. `paragraphs` holds
/// for each cut the paragraph of its comment, `None` where no rest stays or matters.
fn keep_text(body: &str, cuts: &mut [CommentCut], paragraphs: &[Option<Paragraph>]) {
    let mut i = 0;
    while i < cuts.len() {
        let Some(paragraph) = paragraphs[i] else {
            i += 1;
            continue;
        };
        // The cuts of one line: each starts on the line the one before it ends on.
        let mut last = i;
        let mut line_end = content_end(body, cuts[i].bytes.end);
        while last + 1 < cuts.len()
            && paragraphs[last + 1].is_some()
            && cuts[last + 1].bytes.start <= line_end
        {
            last += 1;
            if cuts[last].bytes.end > line_end {
                line_end = content_end(body, cuts[last].bytes.end);
            }
        }
        let first_start = cuts[i].bytes.start;
        let floor = if i == 0 { 0 } else { cuts[i - 1].bytes.end };
        let line = line_start(body, first_start).max(floor).min(first_start);
        // Where the text of the paragraph starts on this line.
        let text = if paragraph.behind {
            first_start
        } else if line_start(body, first_start) == paragraph.line {
            paragraph.start.clamp(line, first_start)
        } else {
            let margin = &body[line..first_start];
            line + margin.len() - margin.trim_start_matches([' ', '\t', '>']).len()
        };
        // What stays of the line, as ranges of the body.
        let mut pieces: Vec<Range<usize>> = Vec::with_capacity(last - i + 2);
        pieces.push(text..first_start);
        for k in i..last {
            pieces.push(cuts[k].bytes.end..cuts[k + 1].bytes.start);
        }
        pieces.push(cuts[last].bytes.end..line_end);
        let after: String = pieces.iter().map(|p| &body[p.clone()]).collect();
        let before = &body[text..content_end(body, text)];
        if let Some(mut mark) = block_mark(&after)
            && (paragraph.behind || block_mark(before).is_none())
        {
            for (n, piece) in pieces.iter().enumerate() {
                if mark >= piece.len() {
                    mark -= piece.len();
                    continue;
                }
                let at = piece.start + mark;
                if n == 0 {
                    let cut = &mut cuts[i];
                    cut.insert = format!("\\{}{}", &body[at..cut.bytes.start], cut.insert);
                    cut.bytes.start = at;
                } else {
                    let cut = &mut cuts[i + n - 1];
                    cut.insert.push_str(&body[cut.bytes.end..at]);
                    cut.insert.push('\\');
                    cut.bytes.end = at;
                }
                break;
            }
        }
        i = last + 1;
    }
}

/// Where a backslash keeps `line` text, if it would start a block as it stands: the
/// byte of the mark of a heading, break, underline, list item, quote, fence, HTML block
/// or comment. For a numbered item this is the mark behind the number.
fn block_mark(line: &str) -> Option<usize> {
    let text = line.trim_start_matches([' ', '\t']);
    let at = line.len() - text.len();
    let text = text.trim_end_matches([' ', '\t']);
    let first = text.chars().next()?;
    let ends = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    let run = text.len() - text.trim_start_matches(first).len();
    let only = |marks: &[char]| {
        marks.contains(&first) && text.chars().all(|c| c == first || matches!(c, ' ' | '\t'))
    };
    let is_mark = match first {
        '#' => run <= 6 && ends(&text[run..]),
        '>' => true,
        // A list item, a break or the underline of a heading.
        '-' | '*' => {
            ends(&text[1..]) || only(&['-', '*']) && (run == text.len() || marks(text) >= 3)
        }
        '+' => ends(&text[1..]),
        '_' => only(&['_']) && marks(text) >= 3,
        '=' => run == text.len(),
        // Behind the backticks of a fence no further one stands.
        '`' => run >= 3 && !text[run..].contains('`'),
        '~' => run >= 3,
        '<' => starts_html_block(text),
        '0'..='9' => {
            let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let rest = &text[digits..];
            return (digits <= 9 && rest.starts_with(['.', ')']) && ends(&rest[1..]))
                .then_some(at + digits);
        }
        _ => false,
    };
    is_mark.then_some(at)
}

/// Whether `text`, a line without blanks at its start, starts an HTML block or a comment
/// where a paragraph could start: a comment, `<?`, `<!` with a letter, CDATA, one of the
/// tags of HTML blocks, or any other tag alone on the line.
#[must_use]
pub fn starts_html_block(text: &str) -> bool {
    const BLOCK_TAGS: &[&str] = &[
        "address",
        "article",
        "aside",
        "base",
        "basefont",
        "blockquote",
        "body",
        "caption",
        "center",
        "col",
        "colgroup",
        "dd",
        "details",
        "dialog",
        "dir",
        "div",
        "dl",
        "dt",
        "fieldset",
        "figcaption",
        "figure",
        "footer",
        "form",
        "frame",
        "frameset",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "head",
        "header",
        "hr",
        "html",
        "iframe",
        "legend",
        "li",
        "link",
        "main",
        "menu",
        "menuitem",
        "nav",
        "noframes",
        "ol",
        "optgroup",
        "option",
        "p",
        "param",
        "search",
        "section",
        "summary",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "title",
        "tr",
        "track",
        "ul",
    ];
    const RAW_TAGS: &[&str] = &["pre", "script", "style", "textarea"];
    let Some(rest) = text.strip_prefix('<') else {
        return false;
    };
    if rest.starts_with("!--") || rest.starts_with('?') || rest.starts_with("![CDATA[") {
        return true;
    }
    if let Some(after) = rest.strip_prefix('!') {
        return after.starts_with(|c: char| c.is_ascii_alphabetic());
    }
    let closing = rest.starts_with('/');
    let name_start = &rest[usize::from(closing)..];
    if !name_start.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return false;
    }
    let name_len = name_start
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(name_start.len());
    let name = name_start[..name_len].to_ascii_lowercase();
    let behind = &name_start[name_len..];
    let ends =
        behind.is_empty() || behind.starts_with([' ', '\t', '>']) || behind.starts_with("/>");
    if ends
        && (BLOCK_TAGS.contains(&name.as_str()) || !closing && RAW_TAGS.contains(&name.as_str()))
    {
        return true;
    }
    // Any other tag starts a block only alone on its line; an autolink is no tag. Its
    // end is the first `>` outside quoted values.
    if !ends {
        return false;
    }
    let mut quote = None;
    for (i, c) in behind.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '<') => return false,
            (None, '>') => return is_blank(&behind[i + 1..]),
            _ => {}
        }
    }
    false
}

/// Whether `line` reads as a break: three or more of one of `-`, `*` and `_`, with
/// nothing but blanks between them.
fn is_break(line: &str) -> bool {
    let text = line.trim_matches([' ', '\t']);
    text.chars().next().is_some_and(|first| {
        matches!(first, '-' | '*' | '_')
            && marks(text) >= 3
            && text.chars().all(|c| c == first || matches!(c, ' ' | '\t'))
    })
}

/// The number of characters of `text` that are no blanks.
fn marks(text: &str) -> usize {
    text.chars().filter(|c| !matches!(c, ' ' | '\t')).count()
}

/// Only blanks and tabs, on one line.
fn is_blank(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t'))
}

/// Only blanks, tabs and the marks of quotes: what stands before the text of a line that
/// continues a quote or list item.
fn is_margin(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t' | '>'))
}

/// The start of the line that contains byte `at`.
fn line_start(body: &str, at: usize) -> usize {
    body[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

/// The end of the line that contains byte `at`, before its line break.
fn content_end(body: &str, at: usize) -> usize {
    body[at..].find(['\n', '\r']).map_or(body.len(), |i| at + i)
}

/// The length of the line break that ends at byte `at`, 0 if none ends there.
fn break_len_before(body: &str, at: usize) -> usize {
    let before = &body[..at];
    if before.ends_with("\r\n") {
        2
    } else {
        usize::from(before.ends_with(['\n', '\r']))
    }
}

/// The length of the line break at byte `at`, 0 if none stands there.
fn break_len(body: &str, at: usize) -> usize {
    let rest = &body[at..];
    if rest.starts_with("\r\n") {
        2
    } else {
        usize::from(rest.starts_with(['\n', '\r']))
    }
}

#[cfg(test)]
mod tests {
    use super::{comment_cuts, comments};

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

    /// `text` with the cuts applied.
    fn cut(text: &str) -> String {
        let mut out = String::new();
        let mut at = 0;
        for c in comment_cuts(text) {
            assert!(c.bytes.start >= at, "overlap in {text:?}");
            out.push_str(&text[at..c.bytes.start]);
            out.push_str(&c.insert);
            at = c.bytes.end;
        }
        out.push_str(&text[at..]);
        out
    }

    #[test]
    fn a_comment_on_a_line_of_its_own_leaves_a_blank_line() {
        assert_eq!(cut("Eins.\n<!-- x -->\nZwei.\n"), "Eins.\n\nZwei.\n");
        assert_eq!(
            cut("Eins.\n\n<!--\nNotiz\n-->\n\nZwei.\n"),
            "Eins.\n\n\n\nZwei.\n"
        );
        assert_eq!(cut("> a\n> <!-- x -->\n> b\n"), "> a\n> \n> b\n");
        assert_eq!(cut("> a\n> <!-- x -->\nb\n"), "> a\n> \nb\n");
        assert_eq!(cut("- a\n  <!-- x -->\n  b\n"), "- a\n  \n  b\n");
        assert_eq!(cut("Text.\n\n<!-- offen\nnoch\n"), "Text.\n\n\n");
        assert_eq!(cut("<!-- x -->"), "");
    }

    #[test]
    fn at_the_end_of_a_list_item_before_the_next_one_its_lines_go() {
        assert_eq!(cut("- a\n  <!-- x -->\n- b\n"), "- a\n- b\n");
        assert_eq!(
            cut("1. a\r\n   <!--\r\n   x\r\n   -->\r\n2. b\r\n"),
            "1. a\r\n2. b\r\n"
        );
        assert_eq!(
            cut("- a\n  - b\n    <!-- x -->\n- c\n"),
            "- a\n  - b\n- c\n"
        );
        assert_eq!(cut("> - a\n>   <!-- x -->\n> - b\n"), "> - a\n> - b\n");
        assert_eq!(cut("- a\n  <!-- x -->\n  - b\n- c\n"), "- a\n  - b\n- c\n");
        // A mark alone on its line would underline the paragraph as a heading.
        assert_eq!(
            cut("- a\n  <!-- x -->\n  -\n    b\n"),
            "- a\n  \n  -\n    b\n"
        );
        assert_eq!(
            cut("- a\n  <!-- x -->\n  - <!-- y -->\n"),
            "- a\n  \n  - \n"
        );
        assert_eq!(cut("Text\n<!-- x --> y\n-\n  b\n"), "Text\n\ny\n\n-\n  b\n");
        // Behind a list the blank line and another mark keep the two lists apart.
        assert_eq!(cut("-\n<!-- x -->\n  - b\n"), "-\n\n  * b\n");
        // A list that counts from 2 does not start right below a paragraph.
        assert_eq!(cut("- a\n  <!-- x -->\n  2. b\n"), "- a\n  \n  2. b\n");
        // The only block of an item keeps the line with the mark of the item.
        assert_eq!(cut("- <!-- x -->\n- b\n"), "- \n- b\n");
        // After the last item a blank line stays.
        assert_eq!(cut("- a\n  <!-- x -->\n\nText.\n"), "- a\n  \n\nText.\n");
    }

    #[test]
    fn text_behind_a_comment_block_becomes_a_block_of_its_own() {
        assert_eq!(
            cut("Letzter Satz.\n<!-- x --> y\n---\n"),
            "Letzter Satz.\n\ny\n\n---\n"
        );
        assert_eq!(cut("<!-- x --> y\n---\n"), "y\n\n---\n");
        assert_eq!(
            cut("a\r\n<!-- x --> y <!-- z -->\r\nb\r\n"),
            "a\r\n\r\ny\r\n\r\nb\r\n"
        );
        assert_eq!(
            cut("> a\n> <!-- x --> y\n> ---\n"),
            "> a\n> \n> y\n> \n> ---\n"
        );
        assert_eq!(cut("- <!-- x --> y\n  z\n"), "- y\n  \n  z\n");
        assert_eq!(cut("- <!-- x --> y\n- b\n"), "- y\n- b\n");
        assert_eq!(cut("a\r<!-- x --> y\rb\r"), "a\r\ry\r\rb\r");
    }

    #[test]
    fn a_comment_that_fills_its_lines_inside_a_paragraph_goes_with_them() {
        assert_eq!(cut("Eins\n     <!-- x -->\nzwei.\n"), "Eins\nzwei.\n");
        assert_eq!(
            cut("Eins\n     <!-- x\n y --> <!-- z -->  \nzwei.\n"),
            "Eins\nzwei.\n"
        );
        assert_eq!(
            cut("> Eins\n>      <!-- x -->\n> zwei.\n"),
            "> Eins\n> zwei.\n"
        );
        assert_eq!(cut("Eins\n     <!-- x -->"), "Eins\n");
        assert_eq!(cut("Eins\n     <!-- x --> zwei.\n"), "Eins\n      zwei.\n");
    }

    #[test]
    fn at_the_end_of_a_line_the_blanks_before_a_comment_go() {
        assert_eq!(cut("Eins  <!-- x -->\nzwei.\n"), "Eins\nzwei.\n");
        assert_eq!(cut("Eins <!-- x -->  \nzwei.\n"), "Eins  \nzwei.\n");
        assert_eq!(cut("Eins <!-- x --> zwei.\n"), "Eins  zwei.\n");
        assert_eq!(cut("# Titel <!-- x -->\n"), "# Titel\n");
        assert_eq!(cut("Eins\\\\  <!-- x -->\nzwei.\n"), "Eins\\\\ \nzwei.\n");
        assert_eq!(
            cut("| a |\n|---|\n| b <!-- x --> |\n"),
            "| a |\n|---|\n| b  |\n"
        );
    }

    #[test]
    fn the_rest_of_a_line_that_would_start_a_block_stays_text() {
        // An underline or a break.
        assert_eq!(cut("Eins\n--- <!-- x -->\n"), "Eins\n\\---\n");
        assert_eq!(cut("Eins\n=== <!-- x -->\nzwei\n"), "Eins\n\\===\nzwei\n");
        assert_eq!(
            cut("Eins.\n\n---  <!-- Szenenwechsel -->\n\nZwei.\n"),
            "Eins.\n\n\\---\n\nZwei.\n"
        );
        assert_eq!(cut("**<!-- x -->*\n"), "\\***\n");
        // A list item, numbered or not, and a heading.
        assert_eq!(cut("*<!-- x -->\n"), "\\*\n");
        assert_eq!(cut("1986<!-- x -->. Jahr\n"), "1986\\. Jahr\n");
        assert_eq!(cut("1986<!-- a\nb -->) Jahr\n"), "1986\\) Jahr\n");
        assert_eq!(cut("#<!-- x --> Titel\n"), "\\# Titel\n");
        assert_eq!(cut("Eins\r\n-<!-- x --> zwei\r\n"), "Eins\r\n\\- zwei\r\n");
        assert_eq!(cut("``<!-- x -->` a\n"), "\\``` a\n");
        // A line with a further backtick was no fence before.
        assert_eq!(cut("Eins\n``` <!-- ` -->\nzwei\n"), "Eins\n\\```\nzwei\n");
        assert_eq!(cut("```<!-- x -->`\nzwei\n"), "\\````\nzwei\n");
        assert_eq!(cut("~~<!-- x -->~\nzwei\n"), "\\~~~\nzwei\n");
        // The other marks of a list item and of a break, and an underline.
        assert_eq!(cut("+<!-- x --> a\n"), "\\+ a\n");
        assert_eq!(cut("__<!-- x -->_\n"), "\\___\n");
        assert_eq!(cut("Eins\n-<!-- x -->-\n"), "Eins\n\\--\n");
        assert_eq!(cut("Eins\n--<!-- x --> -\n"), "Eins\n\\-- -\n");
        assert_eq!(cut("Eins\n=<!-- x -->=\n"), "Eins\n\\==\n");
        // Six marks start a heading, seven do not.
        assert_eq!(cut("#####<!-- x --># T\n"), "\\###### T\n");
        assert_eq!(cut("######<!-- x --># T\n"), "####### T\n");
        // The lines of a heading above its underline.
        assert_eq!(
            cut("Eins\n-<!-- x --> zwei\n===\n"),
            "Eins\n\\- zwei\n===\n"
        );
        assert_eq!(
            cut("Eins\n--- <!-- x -->\nzwei\n---\n"),
            "Eins\n\\---\nzwei\n---\n"
        );
        // No comment starts behind the cut.
        assert_eq!(cut("*<!-- x --> <!--*\n"), "\\* <!--*\n");
        assert!(comments("\\* <!--*\n").is_empty());
        // Inside a quote, a list item and a footnote.
        assert_eq!(cut("> Eins\n> --- <!-- x -->\n"), "> Eins\n> \\---\n");
        assert_eq!(cut("- --- <!-- x -->\n"), "- \\---\n");
        assert_eq!(cut("- a\n  #<!-- x --> b\n"), "- a\n  \\# b\n");
        assert_eq!(
            cut("T[^1].\n\n[^1]: *<!-- x --> a\n"),
            "T[^1].\n\n[^1]: \\* a\n"
        );
        // Two comments on one line.
        assert_eq!(cut("1<!-- a -->9<!-- b -->. x\n"), "19\\. x\n");
        assert_eq!(cut("-<!-- a -->-<!-- b -->-\n"), "\\---\n");
    }

    #[test]
    fn a_line_that_looked_like_a_block_before_gets_no_backslash() {
        // A number other than 1 starts no list inside a paragraph, with or without comment.
        assert_eq!(cut("Eins\n2. b <!-- x -->\n"), "Eins\n2. b\n");
        assert_eq!(cut("# Titel <!-- x -->\n"), "# Titel\n");
        assert_eq!(cut("- a <!-- x -->\n"), "- a\n");
        assert_eq!(cut("Eins - <!-- x --> zwei\n"), "Eins -  zwei\n");
        assert_eq!(cut("a <!-- x --> # b\n"), "a  # b\n");
        assert_eq!(cut("1986 <!-- x -->. Jahr\n"), "1986 . Jahr\n");
        // A comment that goes with its line changes no other line.
        assert_eq!(cut("Eins\n     <!-- x -->\n- zwei\n"), "Eins\n- zwei\n");
        assert_eq!(cut("- a\n  <!-- x -->\n- b\n"), "- a\n- b\n");
    }

    #[test]
    fn text_behind_a_comment_block_that_looks_like_a_block_stays_text() {
        assert_eq!(cut("<!-- x --> # Titel\n"), "\\# Titel\n\n");
        assert_eq!(cut("<!-- x --> - a\n"), "\\- a\n\n");
        assert_eq!(cut("a\n<!-- x --> ---\nb\n"), "a\n\n\\---\n\nb\n");
        assert_eq!(cut("<!-- x --> 1. a\n"), "1\\. a\n\n");
        assert_eq!(cut("<!-- x --> > a\n"), "\\> a\n\n");
        assert_eq!(cut("<!-- a --> # <!-- b --> T\n"), "\\#  T\n\n");
        assert_eq!(cut("> <!-- x --> # T\n"), "> \\# T\n> \n");
    }

    #[test]
    fn a_quote_mark_that_is_text_stays_before_a_comment() {
        assert_eq!(
            cut("Eins\n    > <!-- x -->\nzwei.\n"),
            "Eins\n    >\nzwei.\n"
        );
        assert_eq!(
            cut("- Eins\n      > <!-- x -->\n  zwei.\n"),
            "- Eins\n      >\n  zwei.\n"
        );
        // The mark of a quote goes with the line.
        assert_eq!(
            cut("> Eins\n>     <!-- x -->\n> zwei.\n"),
            "> Eins\n> zwei.\n"
        );
    }

    #[test]
    fn a_comment_between_two_lists_keeps_them_apart() {
        assert_eq!(cut("- a\n<!-- x -->\n- b\n"), "- a\n\n* b\n");
        assert_eq!(
            cut("- a\n- b\n<!-- x -->\n- c\n- d\n"),
            "- a\n- b\n\n* c\n* d\n"
        );
        assert_eq!(cut("* a\n<!-- x -->\n* b\n"), "* a\n\n- b\n");
        assert_eq!(cut("+ a\n\n<!--\nx\n-->\n\n+ b\n"), "+ a\n\n\n\n- b\n");
        // A numbered list starts anew.
        assert_eq!(cut("1. a\n<!-- x -->\n1. b\n"), "1. a\n\n1) b\n");
        assert_eq!(
            cut("1) a\r\n2) b\r\n<!-- x -->\r\n7) c\r\n8) d\r\n"),
            "1) a\r\n2) b\r\n\r\n7. c\r\n8. d\r\n"
        );
        // Three lists in a row: the third differs from what the second one became.
        assert_eq!(
            cut("- a\n<!-- x -->\n- b\n<!-- y -->\n- c\n"),
            "- a\n\n* b\n\n- c\n"
        );
        assert_eq!(
            cut("- a\n<!-- x -->\n- b\n<!-- y -->\n* c\n"),
            "- a\n\n* b\n\n- c\n"
        );
        // A list right behind the second one stays another list.
        assert_eq!(cut("- a\n<!-- x -->\n- b\n* c\n"), "- a\n\n+ b\n* c\n");
        // A mark that would make a break of an item is not free.
        assert_eq!(cut("- a\n<!-- x -->\n- ***\n"), "- a\n\n+ ***\n");
        assert_eq!(cut("- a\n<!-- x -->\n- **\n"), "- a\n\n+ **\n");
        assert_eq!(cut("* a\n<!-- x -->\n* ---\n"), "* a\n\n+ ---\n");
        assert_eq!(cut("- a\n<!-- x -->\n- * *\n"), "- a\n\n+ * *\n");
        assert_eq!(
            cut("+ a\n<!-- x -->\n+ ---\n+ ***\n"),
            "+ a\n\n+ ---\n+ ***\n"
        );
        // Two comments between the lists part them like one.
        assert_eq!(cut("- a\n<!-- x -->\n<!-- y -->\n- b\n"), "- a\n\n\n* b\n");
        assert_eq!(
            cut("1. a\n<!-- x -->\n\n<!--\ny\n-->\n1. b\n"),
            "1. a\n\n\n\n1) b\n"
        );
        // No mark is free: the two become one list, as before.
        assert_eq!(
            cut("1. a\n<!-- x -->\n1. b\n1) c\n"),
            "1. a\n\n1. b\n1) c\n"
        );
        // Inside a quote and a list item, and with tasks.
        assert_eq!(cut("> - a\n> <!-- x -->\n> - b\n"), "> - a\n> \n> * b\n");
        assert_eq!(
            cut("- x\n  - a\n\n  <!-- c -->\n  - b\n"),
            "- x\n  - a\n\n  * b\n"
        );
        // In a list item the lines go, so that the list of the item stays tight.
        assert_eq!(
            cut("- x\n  1. a\n  <!-- c -->\n  1. b\n- y\n"),
            "- x\n  1. a\n  1) b\n- y\n"
        );
        assert_eq!(
            cut("- x\n  - a\n  <!-- c -->\n  <!-- d -->\n  - b\n- y\n"),
            "- x\n  - a\n  * b\n- y\n"
        );
        assert_eq!(
            cut("> - x\n>   - a\n>   <!-- c -->\n>   - b\n"),
            "> - x\n>   - a\n>   * b\n"
        );
        assert_eq!(
            cut("- [ ] a\n<!-- x -->\n- [x] b\n"),
            "- [ ] a\n\n* [x] b\n"
        );
        // The items of the second list keep their own comments.
        assert_eq!(
            cut("- a\n<!-- x -->\n- b <!-- y -->\n- --- <!-- z -->\n"),
            "- a\n\n* b\n* \\---\n"
        );
    }

    #[test]
    fn lists_that_differ_anyway_keep_their_marks() {
        assert_eq!(cut("- a\n<!-- x -->\n* b\n"), "- a\n\n* b\n");
        assert_eq!(cut("- a\n<!-- x -->\n1. b\n"), "- a\n\n1. b\n");
        assert_eq!(cut("1. a\n<!-- x -->\n1) b\n"), "1. a\n\n1) b\n");
        // Text behind the comment parts the lists.
        assert_eq!(cut("- a\n<!-- x --> y\n- b\n"), "- a\n\ny\n\n- b\n");
        // A comment in the item does not part its list.
        assert_eq!(cut("- a\n  <!-- x -->\n- b\n"), "- a\n- b\n");
    }

    #[test]
    fn before_an_item_of_an_outer_list_the_blank_lines_go_with_the_comment() {
        assert_eq!(
            cut("- a\n  - b\n\n    <!-- x -->\n- c\n"),
            "- a\n  - b\n- c\n"
        );
        assert_eq!(
            cut("- a\r\n  - b\r\n\r\n\r\n    <!-- x -->\r\n- c\r\n"),
            "- a\r\n  - b\r\n- c\r\n"
        );
        assert_eq!(
            cut("> - a\n>   - b\n>\n>     <!-- x -->\n> - c\n"),
            "> - a\n>   - b\n> - c\n"
        );
        // An empty quote is no blank line.
        assert_eq!(
            cut("- a\n  - b\n    >\n    <!-- x -->\n- c\n"),
            "- a\n  - b\n    >\n- c\n"
        );
        // Several comment blocks go like one.
        assert_eq!(
            cut("- a\n  - b\n\n    <!-- x -->\n    <!-- y -->\n- c\n"),
            "- a\n  - b\n- c\n"
        );
        assert_eq!(
            cut("- a\n  - b\n\n    <!-- x -->\n\n    <!-- y -->\n- c\n"),
            "- a\n  - b\n- c\n"
        );
        // Before an item of the same list the blank line stays: the list was loose.
        assert_eq!(cut("- a\n\n  <!-- x -->\n- b\n"), "- a\n\n- b\n");
        assert_eq!(
            cut("- a\n  - b\n\n  <!-- x -->\n- c\n"),
            "- a\n  - b\n\n- c\n"
        );
        assert_eq!(
            cut("- a\n  - b\n\n    <!-- x -->\n  - c\n"),
            "- a\n  - b\n\n  - c\n"
        );
    }

    #[test]
    fn text_behind_a_comment_that_starts_a_list_item_stays_in_the_item() {
        assert_eq!(cut("- <!-- x -->\n\n  text\n"), "- text\n");
        assert_eq!(cut("- <!-- x -->\n  text\n"), "- text\n");
        assert_eq!(
            cut("1. <!--\n   x\n   -->\n\n   text\n   more\n2. b\n"),
            "1. text\n   more\n2. b\n"
        );
        assert_eq!(cut("> - <!-- x -->\n>\n>   text\n"), "> - text\n");
        assert_eq!(cut("-\n  <!-- x -->\n\n  text\n"), "-\n  text\n");
        assert_eq!(cut("- <!-- x -->\r\n\r\n  text\r\n"), "- text\r\n");
        // Further comment blocks before the paragraph go with the first one.
        assert_eq!(
            cut("- <!-- x -->\n  <!-- y -->\n\n  text\n- b\n"),
            "- text\n- b\n"
        );
        assert_eq!(
            cut("- <!-- x -->\n\n  <!-- y -->\n\n  text\n- b\n"),
            "- text\n- b\n"
        );
        // A definition before the paragraph stays, and so does the paragraph.
        assert_eq!(
            cut("- <!-- x -->\n\n  [r]: /u\n\n  text [r]\n"),
            "- \n\n  [r]: /u\n\n  text [r]\n"
        );
        // A definition between two comments is no blank line; it stays.
        assert_eq!(
            cut("- <!-- x -->\n\n  [r]: /u\n\n  <!-- y -->\n\n  text [r]\n"),
            "- \n\n  [r]: /u\n\n  \n\n  text [r]\n"
        );
        // One with text of its own stays a block.
        assert_eq!(
            cut("- <!-- x -->\n  <!-- y --> z\n\n  text\n"),
            "- \n  \n  z\n  \n\n  text\n"
        );
        // Text that would read as a break or a task behind the mark stays text.
        assert_eq!(cut("- <!-- x -->\n  --\n"), "- \\--\n");
        assert_eq!(cut("* <!-- x -->\n\n  **\n"), "* \\**\n");
        assert_eq!(cut("> - <!-- x -->\n>\n>   --\n"), "> - \\--\n");
        assert_eq!(cut("- <!-- x -->\n\n  [ ] t\n"), "- \\[ ] t\n");
        assert_eq!(cut("- <!-- x -->\n\n  [x]\n"), "- \\[x]\n");
        assert_eq!(cut("- <!-- x -->\n\n  [x]t\n"), "- [x]t\n");
        // Text on the line of the comment is the first paragraph already.
        assert_eq!(cut("- <!-- x --> y\n\n  text\n"), "- y\n  \n\n  text\n");
        // Another block behind it stays where it is.
        assert_eq!(cut("- <!-- x -->\n  - b\n"), "- \n  - b\n");
        assert_eq!(cut("> - <!-- x -->\n>\n>   - -\n"), "> - \n>\n>   - -\n");
    }

    #[test]
    fn a_mark_left_alone_below_a_paragraph_gets_a_blank_line() {
        assert_eq!(cut("Eins\n- <!-- x -->\n"), "Eins\n\n- \n");
        assert_eq!(cut("Eins\r\n1. <!-- x -->\r\n"), "Eins\r\n\r\n1. \r\n");
        assert_eq!(cut("> Eins\n> - <!-- x -->\n"), "> Eins\n>\n> - \n");
        assert_eq!(cut("- Eins\n  - <!-- x -->\n"), "- Eins\n\n  - \n");
        assert_eq!(cut("Eins\n- <!-- x -->\n  - b\n"), "Eins\n\n- \n  - b\n");
        // With text behind it the mark is not alone.
        assert_eq!(cut("Eins\n- <!-- x -->\n  text\n"), "Eins\n- text\n");
        assert_eq!(cut("Eins\n- <!-- x --> y\n"), "Eins\n- y\n  \n");
        // Behind a blank line and in later items nothing is to do.
        assert_eq!(cut("Eins\n\n- <!-- x -->\n"), "Eins\n\n- \n");
        assert_eq!(cut("Eins\n- a\n- <!-- x -->\n"), "Eins\n- a\n- \n");
    }

    /// The lists of `text` in their order: kind, first number, tight or loose, and the
    /// number of blocks in each item.
    fn lists(text: &str) -> Vec<String> {
        use comrak::nodes::{ListType, NodeValue};
        let arena = comrak::Arena::new();
        crate::parse::tree(&arena, text)
            .descendants()
            .filter_map(|node| match &node.data().value {
                NodeValue::List(list) => {
                    let kind = match list.list_type {
                        ListType::Bullet => "ul".to_string(),
                        ListType::Ordered => format!("ol{}", list.start),
                    };
                    let tight = if list.tight { "tight" } else { "loose" };
                    let items: Vec<String> = node
                        .children()
                        .map(|item| {
                            item.children()
                                .filter(|b| !matches!(b.data().value, NodeValue::HtmlBlock(_)))
                                .count()
                                .to_string()
                        })
                        .collect();
                    Some(format!("{kind} {tight} {}", items.join(",")))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn lists_read_as_in_the_chapter_where_markdown_can_write_them() {
        // Two lists stay two tight lists, and the second one keeps its first number.
        for chapter in [
            "- a\n<!-- x -->\n- b\n",
            "- a\n- b\n<!-- x -->\n- c\n- d\n",
            "1. a\n2. b\n<!-- x -->\n1. c\n",
            "3. a\n<!-- x -->\n7. b\n8. c\n",
            "- a\n<!-- x -->\n- b\n<!-- y -->\n- c\n",
            "- a\n<!-- x -->\n- b\n* c\n",
            "Eins\n- <!-- x -->\n",
            "Eins\n1. <!-- x -->\n",
        ] {
            assert_eq!(lists(&cut(chapter)), lists(chapter), "{chapter:?}");
        }
        assert_eq!(
            lists(&cut("1. a\n2. b\n<!-- x -->\n1. c\n")),
            ["ol1 tight 1,1", "ol1 tight 1"]
        );
        // The outer list stays tight; the inner one was loose by the comment alone.
        let chapter = "- a\n  - b\n\n    <!-- x -->\n- c\n";
        assert_eq!(lists(chapter), ["ul tight 2,1", "ul loose 1"]);
        assert_eq!(lists(&cut(chapter)), ["ul tight 2,1", "ul tight 1"]);
        // The text stays in its item; the item was loose by the comment alone.
        let chapter = "- <!-- x -->\n\n  text\n- b\n";
        assert_eq!(lists(chapter), ["ul loose 1,1"]);
        assert_eq!(lists(&cut(chapter)), ["ul tight 1,1"]);
        assert_eq!(lists("- \n\n  text\n- b\n"), ["ul tight 0", "ul tight 1"]);
        for chapter in [
            "- <!-- x -->\n\n  --\n- b\n",
            "- <!-- x -->\n\n  [ ] t\n- b\n",
        ] {
            assert_eq!(lists(chapter), ["ul loose 1,1"], "{chapter:?}");
            assert_eq!(lists(&cut(chapter)), ["ul tight 1,1"], "{chapter:?}");
        }
        // Two lists in a list item keep the list of the item tight.
        let chapter = "- x\n  1. a\n  <!-- c -->\n  1. b\n- y\n";
        assert_eq!(lists(&cut(chapter)), lists(chapter));
        // Several comment blocks keep the lists as one does.
        for chapter in [
            "- <!-- x -->\n  <!-- y -->\n\n  text\n- b\n",
            "- a\n  - b\n\n    <!-- x -->\n    <!-- y -->\n- c\n",
        ] {
            let tight: Vec<String> = lists(chapter)
                .into_iter()
                .map(|list| list.replace("loose", "tight"))
                .collect();
            assert_eq!(lists(&cut(chapter)), tight, "{chapter:?}");
        }
        // An item that holds a break stays one.
        let chapter = "- a\n<!-- x -->\n- ***\n";
        assert_eq!(lists(&cut(chapter)), lists(chapter));
        // Below a paragraph the list stays a list and the paragraph no heading. Inside
        // an item the blank line loosens the list of that item.
        assert_eq!(lists("Eins\n- \n"), Vec::<String>::new());
        assert_eq!(lists(&cut("Eins\n- <!-- x -->\n")), ["ul tight 0"]);
        let chapter = "- Eins\n  - <!-- x -->\n- b\n";
        assert_eq!(lists(chapter), ["ul tight 2,1", "ul tight 0"]);
        assert_eq!(lists(&cut(chapter)), ["ul loose 2,1", "ul tight 0"]);
    }

    #[test]
    fn cuts_count_the_byte_order_mark_and_do_not_overlap() {
        assert_eq!(
            cut("\u{feff}Ä <!-- a -->\n\n<!-- b --> c\n"),
            "\u{feff}Ä\n\n\nc\n\n"
        );
        // The paragraph the comment reaches into stays apart from the rest of the block.
        let text = "<!-- a --> b <!-- c\nd\n-->\nWeiter <!-- e -->.\n";
        assert_eq!(cut(text), "b\n\nWeiter .\n");
        assert_eq!(cut("<!-- a --> b <!-- c\nd <!-- e -->\n"), "b\n");
        assert!(comment_cuts("Text --> und <!- nicht.\n").is_empty());
    }

    #[test]
    fn cuts_of_mixed_texts_are_ordered_and_leave_no_comment_mark() {
        let pieces = [
            "<!--",
            "-->",
            " ",
            "  ",
            "\n",
            "\n\n",
            "\r\n",
            "Ä",
            "Text",
            "- ",
            "> ",
            "1. ",
            "---",
            "    ",
            "\\",
            "|",
            "# ",
            "[^1]: ",
            "[^1]",
            "`",
            "<!-- x -->",
            "\u{feff}",
        ];
        // A fixed sequence of numbers, the same on every run.
        let mut seed: u32 = 164;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % n
        };
        for _ in 0..3000 {
            let text: String = (0..next(14) + 1)
                .map(|_| pieces[next(pieces.len())])
                .collect();
            let found = comments(&text);
            let cuts = comment_cuts(&text);
            // `cut` checks order and character boundaries.
            let _ = cut(&text);
            for c in &found {
                assert!(
                    cuts.iter()
                        .any(|k| k.bytes.start <= c.bytes.start && c.bytes.end <= k.bytes.end),
                    "comment not cut in {text:?}"
                );
            }
            for k in &cuts {
                assert!(k.bytes.end <= text.len(), "{text:?}");
                assert!(!k.insert.contains("<!--"), "{text:?}");
            }
        }
    }

    #[test]
    fn behind_a_tab_a_comment_block_ends_with_its_line() {
        assert_eq!(found("- a\n\t<!-- x -->\nText danach\n"), ["<!-- x -->"]);
        assert_eq!(
            cut("- a\n\t<!-- x -->\nText danach\n"),
            "- a\n\t\nText danach\n"
        );
        assert_eq!(cut("- a\n\t<!-- x -->\n- b\n"), "- a\n- b\n");
        assert_eq!(cut("> a\n>\t<!-- x -->\n> b\n"), "> a\n>\t\n> b\n");
        assert_eq!(cut("- a\n\t<!-- x --> y\n\tb\n"), "- a\n\t\n\ty\n\t\n\tb\n");
        // A mark in the label of a footnote is not the start of the block.
        assert_eq!(
            found("T[^a<!--b].\n\n[^a<!--b]: <!-- x -->\n    y\n"),
            ["<!-- x -->"]
        );
    }

    #[test]
    fn two_comments_in_one_inline_node_are_found_each() {
        let text = "Text[^1]<!-----> <!-- x --> weiter.\n\n[^1]: F.\n";
        assert_eq!(found(text), ["<!----->", "<!-- x -->"]);
        let out = cut(text);
        assert!(!out.contains("<!--"), "{out:?}");
        // A `<!--` without `-->` in the node is no comment.
        assert_eq!(found("Text <!-- a --> b <!-- c\n"), ["<!-- a -->"]);
        // Code and an escaped mark behind the first one stay text.
        assert_eq!(
            found("Text<!-----> `<!-- c -->` <!-- x --> z\n"),
            ["<!----->", "<!-- x -->"]
        );
        assert_eq!(
            cut("Text<!-----> `<!-- c -->` <!-- x --> z\n"),
            "Text `<!-- c -->`  z\n"
        );
        assert_eq!(
            cut("Text<!-----> \\<!-- x --> b\n"),
            "Text \\<!-- x --> b\n"
        );
        // A closed code span before it or a lone backtick keep the next comment one.
        assert_eq!(
            found("Text<!-- a ---> `a` <!-- g --> z\n"),
            ["<!-- a --->", "<!-- g -->"]
        );
        assert_eq!(
            found("Text<!-- a ---> ``a` <!-- g --> z\n"),
            ["<!-- a --->", "<!-- g -->"]
        );
        // The search for further ones ends with the node.
        let text = "Text<!-----> `a <!-- x --> b` z\n\n    <!-- y -->\n";
        assert_eq!(found(text), ["<!----->"]);
        assert!(cut(text).contains("    <!-- y -->"), "{:?}", cut(text));
        let text =
            "Text<!-----> `a <!-- x --> z\n\nAbsatz ` <!-- n` endet.\n\nViel Text.\n\nEnde -->\n";
        let out = cut(text);
        assert!(out.contains("Viel Text."), "{out:?}");
        assert!(out.contains("Ende -->"), "{out:?}");
        // Over several lines, also in a quote.
        assert_eq!(
            found("Text<!-----> <!-- x\nzwei --> <!-- y --> weiter.\n"),
            ["<!----->", "<!-- x\nzwei -->", "<!-- y -->"]
        );
        assert_eq!(
            cut("> Text<!-----> <!-- x\n> zwei --> <!-- y --> weiter.\n"),
            "> Text weiter.\n"
        );
        // Comments of other nodes on the same line stay where they are.
        let text = "Text<!-----> <!-- x --> <span title=\"<!-- y -->\">s</span> z\n";
        assert!(
            cut(text).contains("title=\"<!-- y -->\""),
            "{:?}",
            cut(text)
        );
        // A code span ends in its paragraph.
        assert_eq!(
            cut("Text<!-----> ` <!-- x --> z\n\nAbsatz mit ` Strich.\n"),
            "Text `  z\n\nAbsatz mit ` Strich.\n"
        );
        // A link of another node on the line keeps its target.
        assert_eq!(
            cut("Text<!-----> <!-- x --> [l](<!-- y -->) z\n"),
            "Text [l](<!-- y -->) z\n"
        );
        // In a heading and a table cell too.
        assert_eq!(
            found("# Kopf <!-----> <!-- x --> z\n"),
            ["<!----->", "<!-- x -->"]
        );
        assert_eq!(
            found("| a |\n|---|\n| <!-----> <!-- x --> b |\n"),
            ["<!----->", "<!-- x -->"]
        );
        assert_eq!(
            found("| a |\n|---|\n| \\| <!-----> <!-- x --> z |\n"),
            ["<!----->", "<!-- x -->"]
        );
        // An escaped backslash escapes nothing.
        assert_eq!(
            found("Text<!-----> \\\\<!-- g --> z\n"),
            ["<!----->", "<!-- g -->"]
        );
        assert_eq!(found("Text<!-----> \\<!-- x --> b\n"), ["<!----->"]);
    }

    #[test]
    fn comments_in_a_footnote_without_reference_are_found() {
        let text = "[^1]: <!--\n\n<!-- x -->[^1]\n";
        assert_eq!(found(text), ["<!--", "<!-- x -->"]);
        let out = cut(text);
        assert!(!out.contains("<!--"), "{out:?}");
        assert_eq!(found("Text.\n\n[^9]: Fuß <!-- b -->\n"), ["<!-- b -->"]);
    }

    #[test]
    fn an_open_comment_in_a_footnote_ends_with_the_footnote() {
        let text = "Text[^1] und [^2]\n\n## Werkstatt\n\n[^1]: Eins.\n    <!-- a --> b <!-- c\n[^2]: Zwei --> d\n";
        assert_eq!(found(text), ["<!-- a -->", "<!-- c"]);
        let out = cut(text);
        assert!(out.contains("[^2]: Zwei --> d"), "{out:?}");
        assert!(!out.contains("<!-- c"), "{out:?}");
        // A footnote beside a comment between two lists counts as on main: comrak moves it
        // away, so it parts no lists and keeps no list loose.
        assert_eq!(
            cut("- a\n\n[^1]: F.\n\n<!-- x -->\n\n- b\n"),
            "- a\n\n[^1]: F.\n\n\n\n* b\n"
        );
        assert_eq!(
            cut("- a\n\n<!-- x -->\n\n[^1]: F.\n\n- b\n"),
            "- a\n\n\n\n[^1]: F.\n\n* b\n"
        );
        assert_eq!(
            cut("- a[^1]\n  <!-- x -->\n  [^1]: F.\n- b\n"),
            "- a[^1]\n  [^1]: F.\n- b\n"
        );
        assert_eq!(
            cut("1. a\n\n<!-- x -->\n\n[^1]: F.\n\n1. b\n"),
            "1. a\n\n\n\n[^1]: F.\n\n1) b\n"
        );
        assert_eq!(
            cut("- a\n  - b\n\n    <!-- x -->\n\n    [^1]: F.\n\n  - c\n"),
            "- a\n  - b\n\n\n    [^1]: F.\n\n  - c\n"
        );
        // A footnote before a comment block is no block before it either.
        assert_eq!(
            cut("- [^1]: F.\n\n  <!-- x -->\n  Text[^1]\n"),
            "- [^1]: F.\n\n  Text[^1]\n"
        );
        assert_eq!(
            cut("Absatz[^1]\n\n[^1]: F.\n<!-- x -->\n- b\n"),
            "Absatz[^1]\n\n[^1]: F.\n- b\n"
        );
        // Two footnotes on one line have bounds of their own.
        let text =
            "[^1]: [^2]: F\n        <!-- a --> b <!-- c\n\n    <!-- e --> f <!-- g\n    G --> d\n";
        assert_eq!(
            found(text),
            ["<!-- a -->", "<!-- c", "<!-- e -->", "<!-- g\n    G -->"]
        );
        // A footnote inside the footnote is the next one too.
        let text = "[^1]: Eins.\n    <!-- a --> b <!-- c\n    [^2]: Zwei --> d\n";
        assert_eq!(found(text), ["<!-- a -->", "<!-- c"]);
        assert!(cut(text).contains("[^2]: Zwei --> d"), "{:?}", cut(text));
        // In the document the comment still reaches up to its `-->` further down.
        assert_eq!(
            found("<!-- a --> b <!-- c\n\nText --> d\n"),
            ["<!-- a -->", "<!-- c\n\nText -->"]
        );
    }

    #[test]
    fn many_open_comments_in_a_footnote_take_no_long() {
        let text = |count: usize| {
            format!(
                "T[^1]\n\n[^1]: Eins.\n{}",
                "    <!-- a --> b <!-- c\n\n".repeat(count)
            )
        };
        assert_eq!(crate::too_many_marks(&text(7_000)), None);
        // Four times the comments take about four times as long, not sixteen times.
        let fastest = |count: usize| {
            let text = text(count);
            (0..3)
                .map(|_| {
                    let start = std::time::Instant::now();
                    assert_eq!(comment_cuts(&text).len(), count);
                    start.elapsed()
                })
                .min()
                .expect("three runs")
        };
        let (few, many) = (fastest(1_750), fastest(7_000));
        assert!(many < few * 8, "{few:?} {many:?}");
    }

    #[test]
    fn text_behind_a_comment_reaching_behind_its_block_stays_a_paragraph() {
        // Blanks before it go, a mark gets one backslash, also behind a further comment.
        assert_eq!(cut("<!-- a --> <!-- b\nc -->   # T\n"), "\\# T\n");
        assert_eq!(cut("<!-- a --> <!-- b\nc --> <!-- d --> # T\n"), "\\# T\n");
        assert_eq!(
            cut("<!-- a --> <!-- b\nc --> <!-- d -->    Text\n"),
            "Text\n"
        );
        assert_eq!(
            cut("<!-- a --> <!-- b\nc --> <!---> <!-- d --> - x\n"),
            "\\- x\n"
        );
        // Further comments over several lines.
        assert_eq!(
            cut("<!-- a --> <!-- b\nc --> <!-- d\ne -->    Text\n"),
            "Text\n"
        );
        assert_eq!(
            cut("<!-- x --><!-- a\nb --> <!-- d\ne -->\n---\n"),
            "\\---\n"
        );
        // Only further comments behind it: the next line is the first.
        assert_eq!(cut("<!-- x --><!-- a\nb --> <!-- c -->\n---\n"), "\\---\n");
        // With several lines following and CRLF.
        assert_eq!(
            cut("<!-- x --><!-- a\r\nb -->\r\n    1986. Jahr\r\nzwei\r\n"),
            "1986\\. Jahr\r\nzwei\r\n"
        );
        assert_eq!(
            cut("> <!-- x --><!-- a\n> b -->\n> 2. eins\n> zwei\n"),
            "> 2\\. eins\n> zwei\n"
        );
        // Apart from the rest of the first line of the block.
        assert_eq!(cut("<!-- a --> x <!-- b\nc --> y\n"), "x\n\ny\n");
        assert_eq!(cut("> <!-- a --> x <!-- b\n> c --> y\n"), "> x\n> \n> y\n");
        // An HTML block or comment would start there.
        assert_eq!(cut("<!-- a --> <!-- b\nc --> <div>\n"), "\\<div>\n");
        assert_eq!(cut("<!-- a --> <!-- b\nc --> <br>\n"), "\\<br>\n");
        assert_eq!(
            cut("<!-- a --> <!-- b\nc --> <a title=\"1>0\">\nWeiter\n"),
            "\\<a title=\"1>0\">\nWeiter\n"
        );
        assert_eq!(
            cut("<!-- a --> <!-- b\nc --> <span title='a<b'>\n"),
            "\\<span title='a<b'>\n"
        );
        assert_eq!(cut("<!-- a --> <!-- b\nc --> 1 < 2\n"), "1 < 2\n");
        // Inline HTML and autolinks stay as they were.
        assert_eq!(
            cut("<!-- a --> <!-- b\nc --> <b>fett</b> Text\n"),
            "<b>fett</b> Text\n"
        );
        assert_eq!(cut("<!-- a --> <b>x</b> <!-- b -->\n"), "<b>x</b>\n\n");
        assert_eq!(
            cut("<!-- a --> <https://x.de> <!-- b -->\n"),
            "<https://x.de>\n\n"
        );
        assert_eq!(cut("- <!-- a --> <i>k</i> Text\n"), "- <i>k</i> Text\n  \n");
        // A `>` of the text on the next line stays, only the marks of the quote go.
        assert_eq!(
            cut("<!-- x --><!-- a\nb -->\n    > zitat?\n"),
            "\\> zitat?\n"
        );
        assert_eq!(
            cut("> <!-- x --><!-- a\n> b -->\n>     > text\n"),
            "> \\> text\n"
        );
        // Nothing behind it and no further line: the cut ends with the comment.
        assert_eq!(cut("<!-- a --> <!-- b\nc -->\n"), "\n");
    }

    #[test]
    fn html_blocks_start_where_commonmark_starts_them() {
        use super::block_mark;
        for line in [
            "<!-- x",
            "<?php",
            "<!DOCTYPE html>",
            "<![CDATA[ x",
            "<div class=\"a\">",
            "</div>",
            "<p/>",
            "<pre>",
            "<script",
            "<textarea x>",
            "<x-y>",
            "</span>",
            "<a title=\"1>0\">",
        ] {
            assert_eq!(block_mark(line), Some(0), "{line:?}");
        }
        for line in [
            "< 2",
            "<! x",
            "</pre>x",
            "<b>x</b>",
            "<https://x.de>",
            "<foo@bar.de>",
            "<a title=\"x\"> y",
            "<1>",
        ] {
            assert_eq!(block_mark(line), None, "{line:?}");
        }
        assert_eq!(block_mark("  <div>"), Some(2));
    }

    #[test]
    fn many_comment_blocks_in_a_row_take_no_long() {
        let text = "<!-- x -->\n".repeat(12_000);
        assert_eq!(crate::too_many_marks(&text), None);
        let start = std::time::Instant::now();
        assert_eq!(cut(&text), "\n".repeat(12_000));
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }
}
