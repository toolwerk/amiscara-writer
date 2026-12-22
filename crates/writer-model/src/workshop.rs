//! What in a chapter file is workshop and not manuscript.
//!
//! The workshop of a chapter starts where its scenes end (see [`crate::scene`]): at a
//! heading of level 2 starting with "Werkstatt" or "Anmerkungen" after the first
//! paragraph. It reaches to the end of the file. Comments `<!-- -->` are workshop
//! wherever they stand. Export and statistics take only the manuscript text.
//! Footnote and reference definitions in or behind the workshop that the manuscript
//! uses stay part of the manuscript text.
//! Writer only reads the workshop, it never writes it.

use std::ops::Range;

use writer_markdown::{
    Block, BlockKind, CommentCut, Model, Pos, blocks, comment_cuts, comments, marks, parse,
    reference_definitions, starts_html_block, unresolved_labels,
};

use crate::scene::{ends_scenes, span, workshop_start};
use crate::text::lines;

/// The workshop of a chapter.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workshop {
    /// From the start of the heading that opens the workshop to the end of its last
    /// block; `None` without such a heading.
    pub section: Option<Pos>,
    /// The comments outside the section, ordered by their start.
    pub comments: Vec<Pos>,
}

/// Reads the workshop of a chapter file. Never fails.
#[must_use]
pub fn read_workshop(markdown: &str) -> Workshop {
    let section = workshop_section(markdown);
    let comments = comments(markdown)
        .into_iter()
        .filter(|c| section.is_none_or(|s| c.bytes.start < s.bytes.start))
        .collect();
    Workshop { section, comments }
}

/// From the start of the heading that opens the workshop of a chapter file to the end of
/// its last block, as [`Workshop::section`]; `None` without such a heading. Without the
/// comments, which [`read_workshop`] looks for as well. Never fails.
pub(crate) fn workshop_section(markdown: &str) -> Option<Pos> {
    let all = blocks(markdown);
    workshop_start(&all).map(|i| span(all[i].pos, all.last().map_or(all[i].pos, |b| b.pos)))
}

/// The manuscript text of a chapter file: without byte order mark, front matter (with
/// the line break of its closing line), comments and workshop. Everything else stays
/// byte for byte as it is, but for the lines of the comments: these are cut so that the
/// rest reads as Markdown as before, where needed with a backslash before a mark that
/// would start a block (see [`comment_cuts`]). Definitions in or behind the
/// workshop that the manuscript needs stay and follow at the end, each after a blank
/// line: footnote definitions that the text before the workshop or a footnote kept this
/// way refers to, in their order in the file and without comments, then the definitions
/// of the reference links in all of it, as the parser reads them, written anew as
/// `[label]: <target> "title"`. Above [`writer_markdown::MAX_MARKS`], where the text is
/// plain text, the comments are cut as text and nothing is written anew. Never fails.
#[must_use]
pub fn manuscript_text(markdown: &str) -> String {
    let section = workshop_section(markdown);
    let model = parse(markdown);
    let comments = comment_cuts(markdown);
    let mut cut: Vec<CommentCut> = Vec::new();
    let leave_out = |bytes| CommentCut {
        bytes,
        insert: String::new(),
    };
    if markdown.starts_with('\u{feff}') {
        cut.push(leave_out(0..'\u{feff}'.len_utf8()));
    }
    let mut body_start = cut.last().map_or(0, |c| c.bytes.end);
    if let Some(front) = &model.front_matter {
        let end = front.pos.bytes.end;
        let rest = &markdown[end..];
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let brk = ["\r\n", "\n", "\r"]
            .into_iter()
            .find(|b| rest[blanks..].starts_with(b))
            .map_or(0, str::len);
        body_start = end + blanks + brk;
        cut.push(leave_out(front.pos.bytes.start..body_start));
    }
    if writer_markdown::too_many_marks(markdown).is_some() {
        return plain_manuscript(&markdown[body_start..]);
    }
    let Some(section) = section else {
        cut.extend(comments);
        return without(markdown, 0, markdown.len(), cut);
    };
    let start = section.bytes.start;
    cut.extend(comments.iter().filter(|c| c.bytes.start < start).cloned());
    cut.push(leave_out(start..markdown.len()));
    let mut out = without(markdown, 0, markdown.len(), cut);

    let brk = if markdown.contains("\r\n") {
        "\r\n"
    } else if markdown.contains('\n') || !markdown.contains('\r') {
        "\n"
    } else {
        "\r"
    };
    let separate = |out: &mut String| {
        let blank = format!("{brk}{brk}");
        if !out.is_empty() {
            while !out.ends_with(&blank) {
                out.push_str(brk);
            }
        }
    };
    for (from, to) in used_footnotes(markdown, &model, start) {
        separate(&mut out);
        // The cuts that start inside the definition; they do not overlap and are sorted.
        // One that reaches behind it ends with it.
        let first = comments.partition_point(|c| c.bytes.start < from);
        let inside = comments[first..]
            .iter()
            .take_while(|c| c.bytes.start < to)
            .cloned()
            .collect();
        out.push_str(&without(markdown, from, to, inside));
    }
    // What the manuscript and its footnotes refer to without a definition of their own.
    let labels = unresolved_labels(&out);
    for definition in reference_definitions(&markdown[body_start..], &labels) {
        separate(&mut out);
        out.push_str(&definition.replace('\n', brk));
        out.push_str(brk);
    }
    out
}

/// The manuscript text of the body of a chapter file above [`writer_markdown::MAX_MARKS`]:
/// up to the workshop, which starts at the same heading as below the limit
/// ([`plain_workshop_start`]), and without comments, each from `<!--` to its end by
/// [`plain_comments`]. The workshop is looked for first: a `<!--` that is text to Markdown
/// must not take its heading along. All else stays as it is.
fn plain_manuscript(body: &str) -> String {
    let body = &body[..plain_workshop_start(body, WINDOW_MARKS).unwrap_or(body.len())];
    let mut out = String::with_capacity(body.len());
    let mut at = 0;
    for comment in plain_comments(body) {
        out.push_str(&body[at..comment.start]);
        at = comment.end;
    }
    out.push_str(&body[at..]);
    out
}

/// The comments of a text that is read without Markdown, in bytes: each reaches from
/// `<!--` to the next `-->` or to the end of the text, wherever it stands.
pub(crate) fn plain_comments(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text[from..].find("<!--")?;
        let behind = start + "<!--".len();
        from = text[behind..]
            .find("-->")
            .map_or(text.len(), |i| behind + i + "-->".len());
        Some(start..from)
    })
}

/// The most marks [`plain_workshop_start`] reads as Markdown at once, some 15 MB.
const WINDOW_MARKS: usize = 20_000;

/// Where the workshop of a text above the limit on marks starts, in bytes: at the heading
/// [`workshop_start`] finds, read as Markdown piece by piece with at most `window` marks
/// each, so that the memory stays bounded.
///
/// Each piece ends behind a line. All its blocks but the last are complete, and the next
/// piece starts with the last one unless that is complete too. Only a block that fills a
/// piece of its own is not read as a whole: a paragraph that starts like the heading of a
/// workshop then counts as one, code and HTML are passed over up to where they end, and
/// any other block is read on behind it by [`behind_cut`]. A reference in the heading may
/// be defined anywhere, so its text counts without looking for the definition.
fn plain_workshop_start(text: &str, window: usize) -> Option<usize> {
    let mut seen_paragraph = false;
    let mut at = 0;
    // Whether `at` is on a line of a paragraph that started before it.
    let mut inside = false;
    while at < text.len() {
        let piece = Piece::new(text, at, window);
        let found = piece.blocks();
        let Some(((last_at, last), before)) = found.split_last() else {
            // Nothing but blank lines and definitions.
            (at, inside) = (piece.end, false);
            continue;
        };
        let last_at = *last_at;
        let last_line = line_start(text, at + last.pos.bytes.end.saturating_sub(1));
        // Where code or HTML ends, wherever the piece does.
        let known = matches!(last.kind, BlockKind::Comment | BlockKind::Other)
            .then(|| behind_fence(text, last_at).or_else(|| behind_html(text, last_at)))
            .flatten();
        let complete = piece.end == text.len()
            || known.is_some()
            || match last.kind {
                BlockKind::Heading { .. } | BlockKind::ThematicBreak => true,
                BlockKind::Paragraph { .. } => last_line < piece.last_line,
                // A list may go on behind blank lines.
                BlockKind::Comment | BlockKind::Other => false,
            };
        let whole = if complete { &found[..] } else { before };
        for (start, block) in whole {
            // The rest of a paragraph, maybe with a line of `-` below, whose start was
            // looked at before.
            let rest = inside && *start == at && !text[at..].trim_start().starts_with('#');
            match &block.kind {
                BlockKind::Paragraph { .. } => seen_paragraph = true,
                BlockKind::Heading { level: 2, text }
                    if seen_paragraph && !rest && opens_workshop(text) =>
                {
                    return Some(*start);
                }
                _ => {}
            }
        }
        if complete {
            // Behind it, not behind the piece: definitions there may belong to a paragraph
            // that goes on.
            let end = known.unwrap_or_else(|| line_end(text, last_line));
            (at, inside) = (end, false);
        } else if last_at > at {
            (at, inside) = (last_at, false);
        } else if let BlockKind::Paragraph { text: words } = &last.kind {
            if seen_paragraph && !inside && opens_workshop(words) {
                return Some(at);
            }
            seen_paragraph = true;
            inside = true;
            // With its last line, so that a line behind it is not taken for a new start.
            at = if piece.last_line > at {
                piece.last_line
            } else {
                piece.end
            };
        } else {
            (at, inside) = (behind_cut(text, at, piece.end), false);
        }
    }
    None
}

/// Where to read on behind a list, footnote, quote or table from the line at byte `block`
/// on that goes on at the line at byte `at`: in a list item or footnote a line of three
/// "`" may close a code block and must not open one. Such lines are indented.
fn behind_cut(text: &str, block: usize, mut at: usize) -> usize {
    let first = text[block..].trim_start();
    let item = first.starts_with(['-', '+', '*'])
        || first.starts_with("[^")
        || first.starts_with(|c: char| c.is_ascii_digit());
    for line in lines(&text[at..]) {
        let indented = line.starts_with("  ") || line.starts_with('\t');
        if !(item && (is_blank(line) || indented)) {
            break;
        }
        at += line.len();
    }
    at
}

/// Whether a line holds only blanks and tabs, as Markdown counts blank lines.
pub(crate) fn is_blank(line: &str) -> bool {
    line.bytes()
        .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

/// If the block that starts with the line at byte `at` is HTML: where the line behind its
/// last one starts, by the ends CommonMark gives the kinds of HTML blocks. Their starts are
/// those of [`starts_html_block`].
fn behind_html(text: &str, at: usize) -> Option<usize> {
    let first = lines(&text[at..]).next()?;
    let html = first.trim_start_matches(' ');
    if !starts_html_block(html.trim_end_matches(['\n', '\r'])) || first.len() - html.len() > 3 {
        return None;
    }
    let tag = html[1..].to_ascii_lowercase();
    let raw = ["pre", "script", "style", "textarea"].iter().any(|name| {
        tag.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(|c: char| c == '>' || c.is_ascii_whitespace()))
    });
    let ends: &[&str] = if raw {
        &["</pre>", "</script>", "</style>", "</textarea>"]
    } else if tag.starts_with("!--") {
        &["-->"]
    } else if tag.starts_with('?') {
        &["?>"]
    } else if tag.starts_with("![cdata[") {
        &["]]>"]
    } else if tag.starts_with('!') {
        &[">"]
    } else {
        // Up to a blank line.
        &[]
    };
    let mut end = at;
    for line in lines(&text[at..]) {
        if ends.is_empty() && is_blank(line) {
            break;
        }
        end += line.len();
        let low = line.to_ascii_lowercase();
        if ends.iter().any(|mark| low.contains(mark)) {
            break;
        }
    }
    Some(end)
}

/// Whether the text of a heading of level 2 above the limit on marks opens the workshop:
/// as [`ends_scenes`], but passing over what is left of references at its start whose
/// definitions are not known here.
fn opens_workshop(heading: &str) -> bool {
    let mut text = heading.trim_start();
    while let Some(rest) = text.strip_prefix("[^") {
        let Some((_, behind)) = rest.split_once(']') else {
            break;
        };
        text = behind.trim_start();
    }
    ends_scenes(text.trim_start_matches(['!', '[']))
}

/// The lines of a text from one on that are read as Markdown at once.
struct Piece<'a> {
    text: &'a str,
    /// Where it starts, where its last line starts and where that line ends.
    start: usize,
    last_line: usize,
    end: usize,
    /// Where reading stops: `end`, or within a first line of too many marks.
    read_to: usize,
}

impl<'a> Piece<'a> {
    fn new(text: &'a str, start: usize, window: usize) -> Self {
        let mut piece = Self {
            text,
            start,
            last_line: start,
            end: start,
            read_to: start,
        };
        let mut count = 0;
        for line in lines(&text[start..]) {
            let before = count;
            count += marks(line).count();
            if count > window && piece.end > start {
                break;
            }
            piece.last_line = piece.end;
            piece.end += line.len();
            piece.read_to = piece.end;
            if let Some(at) = marks(line).nth(window - before) {
                piece.read_to = piece.last_line + at;
                break;
            }
        }
        piece
    }

    /// Its blocks, each with the start of its first line in the whole text, and with
    /// positions from the start of the piece on.
    fn blocks(&self) -> Vec<(usize, Block)> {
        // Behind a line break a first line `---` opens no front matter.
        let read = format!("\n{}", &self.text[self.start..self.read_to]);
        blocks(&read)
            .into_iter()
            .map(|mut block| {
                block.pos.bytes.start -= 1;
                block.pos.bytes.end -= 1;
                let start = line_start(self.text, self.start + block.pos.bytes.start);
                (start, block)
            })
            .collect()
    }
}

/// The start of the line that holds byte `at` of `text`.
fn line_start(text: &str, at: usize) -> usize {
    text.as_bytes()[..at]
        .iter()
        .rposition(|b| matches!(b, b'\n' | b'\r'))
        .map_or(0, |i| i + 1)
}

/// If the line at byte `at` opens a fenced code block directly below the document: where
/// the line behind its closing line starts, or the end of the text.
fn behind_fence(text: &str, at: usize) -> Option<usize> {
    let run = |line: &str| {
        let fence = line.trim_start_matches(' ');
        let mark = fence.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let behind = fence.trim_start_matches(mark);
        // `~` may stand behind an opening line, "`" may not: that is code in a sentence.
        if mark == '`' && behind.contains('`') {
            return None;
        }
        let length = fence.len() - behind.len();
        (length >= 3 && line.len() - fence.len() <= 3).then(|| (mark, length, is_blank(behind)))
    };
    let mut rows = lines(&text[at..]);
    let first = rows.next()?;
    let (mark, length, _) = run(first)?;
    let mut end = at + first.len();
    for line in rows {
        end += line.len();
        if run(line).is_some_and(|(m, l, bare)| m == mark && l >= length && bare) {
            break;
        }
    }
    Some(end)
}

/// `markdown[from..to]` with the ranges in `cut` replaced by what they insert. A cut that
/// starts inside another one inserts nothing.
fn without(markdown: &str, from: usize, to: usize, mut cut: Vec<CommentCut>) -> String {
    cut.sort_unstable_by_key(|c| (c.bytes.start, c.bytes.end));
    let mut out = String::with_capacity(to - from);
    let mut at = from;
    for c in cut {
        let (start, end) = (c.bytes.start, c.bytes.end);
        if start > at {
            out.push_str(&markdown[at..start.min(to)]);
        }
        if start >= at && start < to {
            out.push_str(&c.insert);
        }
        at = at.max(end);
        if at >= to {
            return out;
        }
    }
    if at < to {
        out.push_str(&markdown[at..to]);
    }
    out
}

/// Byte ranges, each to the end of its last line with the line break, of the footnote
/// definitions from `start` on that the text before `start` refers to, directly or
/// through other such definitions, in their order in the file.
pub(crate) fn used_footnotes(markdown: &str, model: &Model, start: usize) -> Vec<(usize, usize)> {
    // The definitions from `start` on, ordered by their start (as in the model).
    let late: Vec<(usize, usize)> = model
        .footnotes
        .iter()
        .filter(|f| f.definition.bytes.start >= start)
        .map(|f| {
            (
                f.definition.bytes.start,
                line_end(markdown, f.definition.bytes.end),
            )
        })
        .collect();
    let first_late = model.footnotes.len() - late.len();
    // The late definition a reference stands in, if any.
    let owner = |at: usize| {
        let i = late.partition_point(|d| d.0 <= at);
        (i > 0 && at < late[i - 1].1).then(|| i - 1)
    };
    // For each late definition the late definitions it refers to.
    let mut refers: Vec<Vec<usize>> = vec![Vec::new(); late.len()];
    let mut queue: Vec<usize> = Vec::new();
    for (i, f) in model.footnotes[first_late..].iter().enumerate() {
        for r in &f.references {
            if r.bytes.start < start {
                queue.push(i);
            } else if let Some(o) = owner(r.bytes.start) {
                refers[o].push(i);
            }
        }
    }
    let mut kept = vec![false; late.len()];
    while let Some(i) = queue.pop() {
        if !kept[i] {
            kept[i] = true;
            queue.extend(refers[i].iter().copied());
        }
    }
    late.into_iter()
        .zip(kept)
        .filter_map(|(range, keep)| keep.then_some(range))
        .collect()
}

/// The end of the line that contains byte `at`, behind its line break.
fn line_end(markdown: &str, at: usize) -> usize {
    let rest = &markdown[at..];
    match rest.find(['\n', '\r']) {
        Some(i) if rest[i..].starts_with("\r\n") => at + i + 2,
        Some(i) => at + i + 1,
        None => markdown.len(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use writer_markdown::{BlockKind, blocks, comments, marks};

    use super::{line_start, manuscript_text, plain_workshop_start, read_workshop};
    use crate::scene::workshop_start;
    use crate::testdaten::reihe_pfad;

    #[test]
    fn the_section_reaches_from_the_heading_to_the_end() {
        let text = "# T\n\nText <!-- a -->.\n\n## Werkstatt\n\n- Notiz <!-- b -->\n";
        let w = read_workshop(text);
        let s = w.section.expect("section");
        assert_eq!(
            &text[s.bytes.start..s.bytes.end],
            "## Werkstatt\n\n- Notiz <!-- b -->"
        );
        assert_eq!(w.comments.len(), 1);
        assert_eq!(&text[w.comments[0].bytes.start..][..10], "<!-- a -->");
    }

    #[test]
    fn beyond_the_limit_on_marks_comments_and_workshop_stay_out_too() {
        let lines = "x\n".repeat(writer_markdown::MAX_MARKS);
        let text = format!(
            "---\ntitel: A\n---\n# T\n\nEins <!-- a --> zwei <!--\nNotiz\n--> drei.\n\n{lines}  ## *Werkstatt* intern\n\nGeheim.\n"
        );
        assert_eq!(
            manuscript_text(&text),
            format!("# T\n\nEins  zwei  drei.\n\n{lines}")
        );
        // An open comment reaches to the end.
        let text = format!("Eins.\n{lines}<!-- offen\nGeheim.\n");
        assert_eq!(manuscript_text(&text), format!("Eins.\n{lines}"));
    }

    /// Below and above the limit on marks the same heading opens the workshop.
    #[test]
    fn beyond_the_limit_on_marks_the_same_heading_opens_the_workshop() {
        let long = "x\n".repeat(writer_markdown::MAX_MARKS);
        let fence = format!("```\n{long}\n## Werkstatt\n```\n");
        // The paragraph ends the list, which would hold an indented heading.
        let list = format!("{}\nZwei.\n", "- x\n".repeat(writer_markdown::MAX_MARKS));
        let line = "*a* ".repeat(writer_markdown::MAX_MARKS);
        let definitions = "[^9]: x\n\n".repeat(writer_markdown::MAX_MARKS / 4);
        for (heading, opens) in [
            ("## Werkstatt", true),
            ("  ## *Werkstatt* intern", true),
            ("## **WERKSTATT**", true),
            ("## [Anmerkungen](x.md)", true),
            ("## `Werkstatt`", true),
            ("## <b>Werkstatt</b>", true),
            ("## \u{a0}Werkstatt ##", true),
            ("## Werk*statt*", true),
            ("## &#87;erkstatt", true),
            ("## Werk<!-- -->statt", true),
            ("Werkstatt\n---", true),
            ("Werkstatt\nund Notizen\n  -----  ", true),
            ("# Mehr\nWerkstatt\n---", true),
            ("***\n## Werkstatt", true),
            ("---\n## Werkstatt\n---", true),
            ("```\nx\n```\n## Werkstatt", true),
            ("- a\n  ```\n  b\n\n## Werkstatt", true),
            ("## Zurück in die Werkstatt", false),
            ("In der\nWerkstatt\n---", false),
            ("### Werkstatt", false),
            ("#Werkstatt", false),
            ("Werkstatt\n===", false),
            ("Werkstatt\n- - -", false),
            ("Werkstatt\n\n---", false),
            ("    ## Werkstatt", false),
            ("> ## Werkstatt", false),
            ("```\n\n## Werkstatt\n\n```", false),
            ("~~~~\n~~~\n\n## Werkstatt\n\n~~~~", false),
        ] {
            for filler in ["", &long, &fence, &list, &line, &definitions] {
                for brk in ["\n", "\r\n", "\r"] {
                    // The kinds of line breaks with one filler are enough.
                    if brk != "\n" && filler != long.as_str() {
                        continue;
                    }
                    let before = format!("Eins.\n\n{filler}\n\n").replace('\n', brk);
                    let behind = format!("{heading}\n\nGeheim.\n").replace('\n', brk);
                    let text = format!("{before}{behind}");
                    assert_eq!(
                        writer_markdown::too_many_marks(&text).is_some(),
                        !filler.is_empty()
                    );
                    let found = manuscript_text(&text);
                    let name = &filler[..filler.len().min(6)];
                    assert_eq!(
                        found.contains("Geheim"),
                        !opens,
                        "{heading:?} behind {name:?} with {brk:?}"
                    );
                    if opens && !filler.is_empty() {
                        assert!(found.starts_with(&before), "{heading:?} behind {name:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn beyond_the_limit_on_marks_the_workshop_is_found_at_the_edges() {
        let long = "x\n".repeat(writer_markdown::MAX_MARKS);
        // Right below a paragraph of any length `##` opens it, a line of `-` makes the
        // whole paragraph a heading, wherever the pieces end.
        for more in 0..4 {
            let long = format!("{}{long}", "x\n".repeat(more));
            assert_eq!(
                manuscript_text(&format!("{long}## Werkstatt\nGeheim.\n")),
                long
            );
            let text = format!("{long}Werkstatt\n---\nZwei.\n");
            assert!(manuscript_text(&text) == text);
        }
        // As below the limit it needs a paragraph before it.
        let text = format!("# T\n\n## Werkstatt\n\n{long}");
        assert!(manuscript_text(&text) == text);
        // The definition of a reference may stand anywhere.
        for heading in ["## [Werkstatt]", "## [Werkstatt][a]", "## [^1]Werkstatt"] {
            let text = format!("Eins.\n\n{heading}\n\n{long}\n[Werkstatt]: x\n[a]: x\n[^1]: x\n");
            assert_eq!(manuscript_text(&text), "Eins.\n\n", "{heading}");
        }
        // A heading of too many marks of its own.
        let marks = "*a* ".repeat(writer_markdown::MAX_MARKS);
        for heading in [
            format!("## Werkstatt {marks}"),
            format!("Werkstatt\n{long}---"),
        ] {
            let text = format!("Eins.\n\n{heading}\n\nGeheim.\n");
            assert!(manuscript_text(&text) == "Eins.\n\n");
        }
    }

    /// Texts put together from lines at random, read in pieces that end anywhere: as long
    /// as every block fits a piece, the workshop starts where it does for the whole text.
    #[test]
    fn read_in_pieces_the_workshop_starts_at_the_same_heading() {
        let lines = [
            "Text\n",
            "Werkstatt\n",
            "## Werkstatt\n",
            "  ## Werkstatt\n",
            "\n",
            "\n",
            "\n",
            "---\n",
            "```\n",
            "~~~\n",
            "- a\n",
            "  b\n",
            "  ```\n",
            "1. c\n",
            "> z\n",
            "# H\n",
            "***\n",
            "    code\n",
            "|a|b|\n",
            "|-|-|\n",
            "[^1]: n\n",
            "[a]: b\n",
            "===\n",
            "<div>\n",
            "<pre>\n",
            "</pre>\n",
            "<!--\n",
            "-->\n",
            "Text[^1] <!--\n",
            "<?x\n",
            "?>\n",
        ];
        let count = |text: &str| marks(text).count();
        let mut random: u64 = 88_172_645_463_325_252;
        let (mut compared, mut found) = (0, 0);
        for _ in 0..500 {
            let mut text = String::from("Eins.\n\n");
            for _ in 0..40 {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                let pick = usize::try_from(random >> 40).expect("small") % lines.len();
                text.push_str(lines[pick]);
            }
            let all = blocks(&text);
            let start = |i: usize| line_start(&text, all[i].pos.bytes.start);
            let whole = workshop_start(&all).map(start);
            // Two blocks beside each other with all between them fit a piece.
            let fits = (0..all.len())
                .map(|i| {
                    let end = if i + 2 < all.len() {
                        start(i + 2)
                    } else {
                        text.len()
                    };
                    count(&text[start(i)..end])
                })
                .max()
                .expect("a block");
            for window in fits..count(&text) {
                assert_eq!(
                    plain_workshop_start(&text, window),
                    whole,
                    "{window} {text:?}"
                );
                compared += 1;
            }
            found += usize::from(whole.is_some());
        }
        assert!(compared > 1000 && found > 100, "{compared} {found}");
    }

    /// Blocks longer than a piece: what they hold opens no workshop, the heading behind
    /// them does, wherever the pieces end.
    #[test]
    fn blocks_longer_than_a_piece_hide_what_they_hold() {
        let x = "x\n".repeat(30);
        let inner = format!("{x}\n```\n\n## Werkstatt\n\n{x}");
        for block in [
            x.clone(),
            format!("{x}Werkstatt\n---\n"),
            format!("{x}# H\n{x}## Zwei\n"),
            format!("~~~\n{inner}~~~\n"),
            format!("<!--\n{inner}-->\n"),
            format!("<pre>\n{inner}</pre>\n"),
            format!("  <SCRIPT x>\n{inner}</script>\n"),
            format!("<?php\n{inner}?>\n"),
            format!("<!X\n{inner}>\n"),
            format!("<![CDATA[\n{inner}]]>\n"),
            format!("<div>\n{x}```\n## Werkstatt\n{x}\n"),
            "- x\n".repeat(30),
            format!("- x\n\n  ```\n{}  ```\n\n", "  x\n\n".repeat(30)),
            format!(
                "1. x\n\n   ```\n{}   ```\n\n",
                "   ## Werkstatt\n\n".repeat(30)
            ),
            format!("* x\n\n  ```\n{}  ```\n\n", "\t## Werkstatt\n\n".repeat(30)),
            format!("+ x\n\n  ```\n{}  ```\n\n", "  ## Werkstatt\n\n".repeat(30)),
            format!("````\n{x}```\n## Werkstatt\n{x}````\n"),
            format!("```\n{x}``` x\n## Werkstatt\n{x}```\n"),
            format!("~~~\n{x}    ~~~\n## Werkstatt\n{x}~~~\n"),
            format!("```a``` {x}"),
            "> ## Werkstatt\n".repeat(30),
            "x! ".repeat(30) + "\n",
            "```a``` | b\n-|-\nc|d\n".to_owned(),
            "<b>a</b> | b\n-|-\nc|d\n".to_owned(),
            "<div>\nA\n\u{a0}\n## Werkstatt\n\n".to_owned(),
            format!("{}  ## Werkstatt\n", "> x\n".repeat(30)),
            format!("|a|b|\n|-|-|\n{}", "|c|d|\n".repeat(30)),
        ] {
            // A paragraph may be the first one itself.
            for before in 0..12 {
                let first = if block.starts_with('x') && !block.contains("---") {
                    ""
                } else {
                    "Eins.\n\n"
                };
                let before = format!("{first}{}", "***\n".repeat(before));
                for behind in ["## Werkstatt\n", "Zwei.\n\nWerkstatt\n---\n", "### Drei\n"] {
                    let text = format!("{before}{block}{behind}\nGeheim.\n");
                    let all = blocks(&text);
                    let whole =
                        workshop_start(&all).map(|i| line_start(&text, all[i].pos.bytes.start));
                    for window in 4..40 {
                        let found = plain_workshop_start(&text, window);
                        assert_eq!(found, whole, "{window} {text:?}");
                    }
                }
            }
        }
    }

    /// `<!--` that is text to Markdown reaches to the next `-->` in the text above the
    /// limit, but not into the workshop.
    #[test]
    fn beyond_the_limit_on_marks_no_comment_takes_the_heading_of_the_workshop_along() {
        let long = "x\n".repeat(writer_markdown::MAX_MARKS);
        for open in ["Eins <!-- offen.", "Eins `<!--` zwei.", "Eins \\<!-- zwei."] {
            let text = format!("{long}\n{open}\n\n## Werkstatt\n\nNotiz <!-- alt --> GEHEIM.\n");
            let found = manuscript_text(&text);
            assert!(!found.contains("GEHEIM"), "{open}");
            assert!(found.starts_with(&long) && found.contains("Eins"), "{open}");
        }
    }

    #[test]
    fn before_the_first_paragraph_there_is_no_workshop() {
        let w = read_workshop("# T\n\n## Anmerkungen\n\nText.\n");
        assert_eq!(w.section, None);
        assert!(w.comments.is_empty());
    }

    #[test]
    fn the_manuscript_text_leaves_out_front_matter_comments_and_workshop() {
        let text = "\u{feff}---\r\ntitel: A\r\n---  \r\n\r\n# T\r\n\r\nEins <!-- a --> zwei.\r\n\r\n\
                    <!--\r\nNotiz\r\n-->\r\n\r\nDrei.\r\n\r\n## Werkstatt\r\n\r\nNotiz.\r\n";
        assert_eq!(
            manuscript_text(text),
            "\r\n# T\r\n\r\nEins  zwei.\r\n\r\n\r\n\r\nDrei.\r\n\r\n"
        );
        assert_eq!(manuscript_text(""), "");
        assert_eq!(manuscript_text("Nur Text.\n"), "Nur Text.\n");
    }

    /// The kinds of the blocks of `text`, short: paragraph, heading, break, other.
    fn kinds(text: &str) -> Vec<&'static str> {
        blocks(text)
            .into_iter()
            .map(|b| match b.kind {
                BlockKind::Paragraph { .. } => "p",
                BlockKind::Heading { .. } => "h",
                BlockKind::ThematicBreak => "hr",
                BlockKind::Comment | BlockKind::Other => "other",
            })
            .collect()
    }

    #[test]
    fn text_behind_a_comment_stays_a_paragraph_before_a_break() {
        let text = "Letzter Satz.\n<!-- x --> y\n---\n\nWeiter.\n";
        let manuscript = manuscript_text(text);
        assert_eq!(manuscript, "Letzter Satz.\n\ny\n\n---\n\nWeiter.\n");
        assert_eq!(kinds(&manuscript), ["p", "p", "hr", "p"]);
        // Cutting only the comment would make a heading of both lines.
        assert_eq!(kinds("Letzter Satz.\n y\n---\n"), ["h"]);
    }

    #[test]
    fn a_comment_between_two_paragraphs_keeps_them_apart() {
        let manuscript = manuscript_text("Eins.\n<!-- Notiz -->\nZwei.\n");
        assert_eq!(manuscript, "Eins.\n\nZwei.\n");
        assert_eq!(kinds(&manuscript), ["p", "p"]);
        let manuscript = manuscript_text("Eins.\n\n<!--\nNotiz\n-->\n\nZwei.\n");
        assert_eq!(manuscript, "Eins.\n\n\n\nZwei.\n");
        assert_eq!(kinds(&manuscript), ["p", "p"]);
    }

    #[test]
    fn comments_around_footnotes_stay_out_of_the_manuscript() {
        // Two comments right behind one another in a sentence.
        assert_eq!(
            manuscript_text("Text[^1]<!-----> <!-- x --> weiter.\n\n[^1]: F.\n"),
            "Text[^1] weiter.\n\n[^1]: F.\n"
        );
        // A comment in a footnote without a reference.
        assert_eq!(
            manuscript_text("[^1]: <!--\n\n<!-- x -->[^1]\n"),
            "[^1]: \n\n\n[^1]\n\n"
        );
        // An open comment in a kept footnote behind the workshop ends with the footnote,
        // the `-->` in the next one stays text.
        assert_eq!(
            manuscript_text(
                "Text[^1] und [^2]\n\n## Werkstatt\n\n[^1]: Eins.\n    <!-- a --> b <!-- c\n[^2]: Zwei --> d\n",
            ),
            "Text[^1] und [^2]\n\n[^1]: Eins.\n    \n    b\n    \n\n[^2]: Zwei --> d\n"
        );
    }

    #[test]
    fn text_behind_a_comment_that_reaches_behind_its_block_reads_as_in_the_chapter() {
        // Chapter, manuscript text and the kinds of its blocks: as in the chapter, the
        // text behind the `-->` is a paragraph.
        for (chapter, expected, kinds_expected) in [
            ("<!-- a --> <!-- b\n--> # T\n", "\\# T\n", &["p"][..]),
            ("<!-- a --> <!-- b\n--> - x\n", "\\- x\n", &["p"]),
            ("<!-- a --> <!-- b\nc -->    Text\n", "Text\n", &["p"]),
            (
                "<!-- a --> <!-- b\nc --> <!-- d --> # T\n",
                "\\# T\n",
                &["p"],
            ),
            (
                "<!-- a --> --- <!-- b\nc --> <!-- d -->\n",
                "\\---\n",
                &["p"],
            ),
            (
                "<!-- a --> 1986 <!-- b\nc -->. Jahr\n",
                "1986\n\n. Jahr\n",
                &["p", "p"],
            ),
            ("<!-- x --><!-- a\nb --><!--\n", "\\<!--\n", &["p"]),
            ("<!-- a --> <!-- b\r\nc --> # T\r\n", "\\# T\r\n", &["p"]),
            (
                "Text.\n\n<!-- a --> <!-- b\nc --> Weiter\nzwei\n",
                "Text.\n\n\nWeiter\nzwei\n",
                &["p", "p"],
            ),
            // The comment takes the first line of the paragraph: its next line is the first.
            ("<!-- x --><!-- a\nb -->\n---\n", "\\---\n", &["p"]),
            ("<!-- x --><!-- a\nb -->\n    code?\n", "code?\n", &["p"]),
            ("<!-- x --><!-- a\nb -->\n2. x\n", "2\\. x\n", &["p"]),
            ("<!-- x --><!-- a\r\nb -->\r\n---\r\n", "\\---\r\n", &["p"]),
            (
                "<!-- a --> <!-- b\nc --> <!-- d\ne --> # T\n",
                "\\# T\n",
                &["p"],
            ),
            (
                "<!-- x --><!-- a\nb -->\n2. x\ndrei\n",
                "2\\. x\ndrei\n",
                &["p"],
            ),
        ] {
            let manuscript = manuscript_text(chapter);
            assert_eq!(manuscript, expected, "{chapter:?}");
            assert_eq!(kinds(&manuscript), kinds_expected, "{chapter:?}");
            assert!(comments(&manuscript).is_empty(), "{chapter:?}");
        }
        // In a quote and a list item.
        assert_eq!(
            manuscript_text("> <!-- a --> <!-- b\n> c --> # T\n"),
            "> \\# T\n"
        );
        assert_eq!(
            manuscript_text("- <!-- a --> <!-- b\n  c --> # T\n"),
            "- \\# T\n"
        );
        // A footnote right before the block: the text behind it gets a blank line before
        // it and starts no comment.
        let manuscript = manuscript_text("[^1]: a <!-- B\n<!-- x --> # C --> D\n");
        assert_eq!(manuscript, "[^1]: a <!-- B\n\n\\# C --> D\n\n");
        assert!(comments(&manuscript).is_empty(), "{manuscript:?}");
    }

    #[test]
    fn a_comment_inside_a_paragraph_or_list_keeps_their_shape() {
        // A line with nothing but the comment would part the paragraph.
        assert_eq!(
            manuscript_text("Eins\n     <!-- x -->\nzwei.\n"),
            "Eins\nzwei.\n"
        );
        // Two blanks at the end of a line would break the line.
        assert_eq!(
            manuscript_text("Eins  <!-- x -->\nzwei.\n"),
            "Eins\nzwei.\n"
        );
        // A blank line between the items would loosen the list.
        assert_eq!(
            manuscript_text("Text.\n\n- a\n  <!-- x -->\n- b\n\n## Werkstatt\n\n<!-- y --> z\n"),
            "Text.\n\n- a\n- b\n\n"
        );
    }

    #[test]
    fn the_rest_of_a_line_reads_as_in_the_chapter() {
        // Each chapter reads as paragraphs only, and so does its manuscript text.
        for (chapter, expected) in [
            ("Eins\n--- <!-- x -->\n", "Eins\n\\---\n"),
            (
                "Eins.\n\n---  <!-- Szenenwechsel -->\n\nZwei.\n",
                "Eins.\n\n\\---\n\nZwei.\n",
            ),
            ("*<!-- x -->\n", "\\*\n"),
            ("1986<!-- x -->. Jahr\n", "1986\\. Jahr\n"),
            ("#<!-- x --> Titel\n", "\\# Titel\n"),
            ("*<!-- x --> <!--*\n", "\\* <!--*\n"),
            ("Eins\n    > <!-- x -->\nzwei.\n", "Eins\n    >\nzwei.\n"),
        ] {
            let manuscript = manuscript_text(chapter);
            assert_eq!(manuscript, expected);
            assert_eq!(kinds(&manuscript), kinds(chapter), "{chapter:?}");
            assert!(kinds(chapter).iter().all(|k| *k == "p"), "{chapter:?}");
            assert!(
                read_workshop(&manuscript).comments.is_empty(),
                "{chapter:?}"
            );
        }
        // Text behind a comment on lines of its own is a paragraph, whatever it starts with.
        for (chapter, expected) in [
            ("<!-- x --> # Titel\n", "\\# Titel\n\n"),
            ("<!-- x --> - a\n", "\\- a\n\n"),
        ] {
            let manuscript = manuscript_text(chapter);
            assert_eq!(manuscript, expected);
            assert_eq!(kinds(&manuscript), ["p"], "{chapter:?}");
        }
    }

    #[test]
    fn lists_keep_their_shape_at_their_edges() {
        // Two lists stay two lists, the second one with the other mark.
        assert_eq!(
            manuscript_text("Text.\n\n1. a\n2. b\n<!-- x -->\n1. c\n"),
            "Text.\n\n1. a\n2. b\n\n1) c\n"
        );
        // The blank line before the comment goes with it, the outer list stays tight.
        assert_eq!(
            manuscript_text("- a\n  - b\n\n    <!-- x -->\n- c\n"),
            "- a\n  - b\n- c\n"
        );
        // The text stays in its list item.
        assert_eq!(manuscript_text("- <!-- x -->\n\n  text\n"), "- text\n");
        // The mark of an empty item does not underline the paragraph above it.
        let manuscript = manuscript_text("Eins\n- <!-- x -->\n");
        assert_eq!(manuscript, "Eins\n\n- \n");
        assert_eq!(kinds(&manuscript), ["p", "other"]);
        // A kept footnote with two lists.
        assert_eq!(
            manuscript_text(
                "T[^1].\n\n## Werkstatt\n\n[^1]: Eins.\n\n    - a\n    <!-- x -->\n    - b\n"
            ),
            "T[^1].\n\n[^1]: Eins.\n\n    - a\n    \n    * b\n"
        );
    }

    #[test]
    fn a_kept_footnote_loses_the_lines_of_its_comments() {
        let text = "Text[^1].\n\n## Werkstatt\n\n[^1]: Eins.\n    <!-- x --> zwei\n    drei.\n";
        assert_eq!(
            manuscript_text(text),
            "Text[^1].\n\n[^1]: Eins.\n    \n    zwei\n    \n    drei.\n"
        );
    }

    #[test]
    fn a_comment_that_reaches_behind_a_kept_footnote_ends_with_it() {
        let text =
            "Text[^1].\n\n## Werkstatt\n\n[^1]: Eins.\n    <!-- a --> b <!-- c\n\nNotiz --> d\n";
        assert_eq!(
            manuscript_text(text),
            "Text[^1].\n\n[^1]: Eins.\n    \n    b\n    \n"
        );
    }

    #[test]
    fn definitions_the_manuscript_uses_stay() {
        let text = "Text[^1], [Ort][a], [b], [c][], ![Bild][B c].\n\n## Anmerkungen\n\n\
                    Notiz[^2] und [d].\n\n[^1]: Fußnote <!-- x -->eins.\n    Weiter.\n\n\
                    [^2]: Nur Werkstatt.\n\n[a]: https://example.org/a\n\n\
                    [b]: <https://example.org/b> \"B\"\n> [c]: http://zitat\n\n\
                    [b c]:\n  bild.png\n  \"Titel\"\n\n[d]: http://nur-werkstatt\n";
        assert_eq!(
            manuscript_text(text),
            "Text[^1], [Ort][a], [b], [c][], ![Bild][B c].\n\n\
             [^1]: Fußnote eins.\n    Weiter.\n\n\
             [a]: <https://example.org/a>\n\n[b]: <https://example.org/b> \"B\"\n\n\
             [c]: <http://zitat>\n\n[B c]: <bild.png> \"Titel\"\n"
        );
    }

    #[test]
    fn footnotes_keep_what_they_refer_to() {
        let text = "Text[^1].\n\n## Werkstatt\n\n[^1]: Siehe [a] und [^2].\n\n\
                    [^2]: Zwei.\n\n[^3]: Frei[^1].\n\n[a]: http://x\n";
        assert_eq!(
            manuscript_text(text),
            "Text[^1].\n\n[^1]: Siehe [a] und [^2].\n\n[^2]: Zwei.\n\n[a]: <http://x>\n"
        );
    }

    #[test]
    fn a_note_behind_a_kept_footnote_keeps_nothing() {
        let text = "Text[^1].\n\n## Werkstatt\n\n[^1]: Eins.\n\nNotiz[^2].\n\n[^2]: Zwei.\n";
        assert_eq!(manuscript_text(text), "Text[^1].\n\n[^1]: Eins.\n");
    }

    #[test]
    fn a_label_over_two_lines_keeps_the_line_breaks_of_the_file() {
        let text = "Text [Hafen][von\r\nSalzburg].\r\n\r\n## Werkstatt\r\n\r\n\
                    [von Salzburg]: https://example.org/s\r\n";
        assert_eq!(
            manuscript_text(text),
            "Text [Hafen][von\r\nSalzburg].\r\n\r\n\
             [von\r\nSalzburg]: <https://example.org/s>\r\n"
        );
    }

    #[test]
    fn only_what_the_parser_reads_as_a_definition_stays() {
        // A definition before the workshop wins over a note that looks like one.
        let text = "Text [Ort].\n\n[Ort]: http://x\n\n## Werkstatt\n\n[Ort]: Name noch prüfen\n";
        assert_eq!(manuscript_text(text), "Text [Ort].\n\n[Ort]: http://x\n\n");
        // A line in a paragraph or in code is no definition.
        let text = "Text [a].\n\n## Werkstatt\n\nNotiz:\n[a]: http://falsch\n\n\
                    ```\n[a]: http://code\n```\n\n[a]: http://richtig\n";
        assert_eq!(
            manuscript_text(text),
            "Text [a].\n\n[a]: <http://richtig>\n"
        );
        // Without a definition nothing comes along.
        let text = "Text [a] und [^9].\n\n## Werkstatt\n\n```\n[a]: x\n```\n";
        assert_eq!(manuscript_text(text), "Text [a] und [^9].\n\n");
    }

    #[test]
    fn kept_definitions_use_the_line_breaks_of_the_file() {
        let text = "Text[^1] [a].\r\n\r\n## Werkstatt\r\n\r\n[^1]: Fuß.\r\n\r\n\
                    [a]: http://x \"zwei\r\nZeilen\"\r\n";
        assert_eq!(
            manuscript_text(text),
            "Text[^1] [a].\r\n\r\n[^1]: Fuß.\r\n\r\n[a]: <http://x> \"zwei\r\nZeilen\"\r\n"
        );
        let text = "Text[^1].\r\r## Werkstatt\r\r[^1]: Fuß.\rNotiz.\r\rMehr.\r";
        assert_eq!(manuscript_text(text), "Text[^1].\r\r[^1]: Fuß.\rNotiz.\r");
    }

    #[test]
    fn the_manuscript_text_of_the_test_series() {
        let path = reihe_pfad().join("baende/01-steuerpruefung/manuskript/01-kapitel.md");
        let text = fs::read_to_string(path).expect("Kapitel lesbar");
        let manuscript = manuscript_text(&text);
        assert!(!manuscript.contains("## Werkstatt"), "{manuscript}");
        assert!(!manuscript.contains("titel:"), "{manuscript}");
        assert!(manuscript.starts_with("\n# Platzhalter A"), "{manuscript}");
        assert!(
            manuscript.contains("[^1]: Platzhalter für eine Fußnote der Testreihe."),
            "{manuscript}"
        );
    }
}
