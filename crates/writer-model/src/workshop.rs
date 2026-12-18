//! What in a chapter file is workshop and not manuscript.
//!
//! The workshop of a chapter starts where its scenes end (see [`crate::scene`]): at a
//! heading of level 2 starting with "Werkstatt" or "Anmerkungen" after the first
//! paragraph. It reaches to the end of the file. Comments `<!-- -->` are workshop
//! wherever they stand. Export and statistics take only the manuscript text.
//! Footnote and reference definitions in or behind the workshop that the manuscript
//! uses stay part of the manuscript text.
//! Writer only reads the workshop, it never writes it.

use writer_markdown::{
    CommentCut, Model, Pos, blocks, comment_cuts, comments, parse, reference_definitions,
    unresolved_labels,
};

use crate::scene::{span, workshop_start};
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
    let all = blocks(markdown);
    let section =
        workshop_start(&all).map(|i| span(all[i].pos, all.last().map_or(all[i].pos, |b| b.pos)));
    let comments = comments(markdown)
        .into_iter()
        .filter(|c| section.is_none_or(|s| c.bytes.start < s.bytes.start))
        .collect();
    Workshop { section, comments }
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
/// plain text, see [`plain_manuscript`]. Never fails.
#[must_use]
pub fn manuscript_text(markdown: &str) -> String {
    let workshop = read_workshop(markdown);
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
    let Some(section) = workshop.section else {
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

/// The manuscript text of the body of a chapter file above [`writer_markdown::MAX_MARKS`],
/// read without Markdown. Rather too much than too little is left out, so that no note
/// of the author gets into an export or the statistics:
///
/// - The workshop starts at the first line that may be a heading of level 2 whose text,
///   behind all that is no letter or digit, starts with "Werkstatt" or "Anmerkungen" in
///   any case, no matter whether a paragraph stands before it. Such a heading is a line
///   starting with `##` and then blank space or its end, or a line followed by a line of
///   only `-`; blank space of any kind before, behind and between counts.
/// - A comment reaches from `<!--` to the next `-->` or to the end.
///
/// Lines end with `\n`, `\r\n` or a single `\r`. All else stays as it is.
fn plain_manuscript(body: &str) -> String {
    let end = plain_workshop_start(body).unwrap_or(body.len());
    let mut out = String::with_capacity(end);
    let mut rest = &body[..end];
    while let Some(open) = rest.find("<!--") {
        out.push_str(&rest[..open]);
        rest = rest[open + 4..]
            .find("-->")
            .map_or("", |close| &rest[open + 4 + close + 3..]);
    }
    out.push_str(rest);
    out
}

/// Where the workshop of [`plain_manuscript`] starts in `body`, in bytes.
fn plain_workshop_start(body: &str) -> Option<usize> {
    let mut at = 0;
    let mut rows = lines(body).peekable();
    while let Some(line) = rows.next() {
        let text = content(line).trim();
        let hashes = text.len() - text.trim_start_matches('#').len();
        let behind = &text[hashes..];
        let heading =
            if hashes == 2 && (behind.is_empty() || behind.starts_with(char::is_whitespace)) {
                Some(behind)
            } else if rows.peek().is_some_and(|next| is_underline(content(next))) {
                Some(text)
            } else {
                None
            };
        if let Some(heading) = heading {
            let words = heading
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            if words.starts_with("werkstatt") || words.starts_with("anmerkungen") {
                return Some(at);
            }
        }
        at += line.len();
    }
    None
}

/// `line` without its line break.
fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// Whether `line` holds only `-`, at least one, with blank space around and between.
fn is_underline(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    marks.next() == Some('-') && marks.all(|c| c == '-')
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
fn used_footnotes(markdown: &str, model: &Model, start: usize) -> Vec<(usize, usize)> {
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

    use writer_markdown::{BlockKind, blocks, comments};

    use super::{manuscript_text, read_workshop};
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
        // A heading of another level or text opens no workshop.
        let text = format!("{lines}### Werkstatt\n#Werkstatt\nWerkstatt\n");
        assert_eq!(manuscript_text(&text), text);
        // Any heading of level 2 that may open it does, however it is written.
        for heading in [
            "Werkstatt\n---",
            "WERKSTATT\n  - - -  ",
            "## **Werkstatt**",
            "## [Anmerkungen](x.md)",
            "\u{a0}##\u{2003}`werkstatt`",
            "\t## Werkstatt ##",
        ] {
            let text = format!("Eins.\n{lines}{heading}\nGeheim.\n");
            let kept = &text[..text.find(heading).expect("heading")];
            assert_eq!(manuscript_text(&text), kept, "{heading:?}");
        }
        // Lines may end with a single `\r`.
        let lines = "x\r".repeat(writer_markdown::MAX_MARKS);
        let text = format!("Eins.\r{lines}Werkstatt\r---\rGeheim.\r");
        assert_eq!(manuscript_text(&text), format!("Eins.\r{lines}"));
        let text = format!("Eins.\r\n{lines}## Werkstatt\r\nGeheim.\r\n");
        assert_eq!(manuscript_text(&text), format!("Eins.\r\n{lines}"));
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
                BlockKind::Other => "other",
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
