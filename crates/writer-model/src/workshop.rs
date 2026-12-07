//! What in a chapter file is workshop and not manuscript.
//!
//! The workshop of a chapter starts where its scenes end (see [`crate::scene`]): at a
//! heading of level 2 starting with "Werkstatt" or "Anmerkungen" after the first
//! paragraph. It reaches to the end of the file. Comments `<!-- -->` are workshop
//! wherever they stand. Export and statistics take only the manuscript text.
//! Footnote and reference definitions in or behind the workshop that the manuscript
//! uses stay part of the manuscript text.
//! Writer only reads the workshop, it never writes it.

use writer_markdown::{LinkKind, Model, Pos, blocks, comments, hidden_blocks, parse};

use crate::scene::{span, workshop_start};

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
/// the line break of its closing line), comments and workshop. Footnote and reference
/// definitions in or behind the workshop that the text before it uses stay: they follow
/// at the end, each after a blank line, in their order in the file and without
/// comments. Everything else stays byte for byte as it is. Never fails.
#[must_use]
pub fn manuscript_text(markdown: &str) -> String {
    let workshop = read_workshop(markdown);
    let model = parse(markdown);
    let mut cut: Vec<(usize, usize)> = Vec::new();
    if markdown.starts_with('\u{feff}') {
        cut.push((0, '\u{feff}'.len_utf8()));
    }
    if let Some(front) = &model.front_matter {
        let end = front.pos.bytes.end;
        let rest = &markdown[end..];
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let brk = ["\r\n", "\n", "\r"]
            .into_iter()
            .find(|b| rest[blanks..].starts_with(b))
            .map_or(0, str::len);
        cut.push((front.pos.bytes.start, end + blanks + brk));
    }
    cut.extend(
        workshop
            .comments
            .iter()
            .map(|c| (c.bytes.start, c.bytes.end)),
    );
    let kept = match workshop.section {
        Some(section) => {
            cut.push((section.bytes.start, markdown.len()));
            used_definitions(markdown, &model, section.bytes.start)
        }
        None => Vec::new(),
    };
    let mut out = without(markdown, 0, markdown.len(), cut);
    if kept.is_empty() {
        return out;
    }
    let brk = if markdown.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let all = comments(markdown);
    for (start, end) in kept {
        while !(out.is_empty() || out.ends_with(&format!("{brk}{brk}"))) {
            out.push_str(brk);
        }
        let inside = all
            .iter()
            .filter(|c| c.bytes.start >= start && c.bytes.end <= end)
            .map(|c| (c.bytes.start, c.bytes.end))
            .collect();
        out.push_str(&without(markdown, start, end, inside));
        if !out.ends_with(['\n', '\r']) {
            out.push_str(brk);
        }
    }
    out
}

/// `markdown[from..to]` without the ranges in `cut`.
fn without(markdown: &str, from: usize, to: usize, mut cut: Vec<(usize, usize)>) -> String {
    cut.sort_unstable();
    let mut out = String::with_capacity(to - from);
    let mut at = from;
    for (start, end) in cut {
        if start > at {
            out.push_str(&markdown[at..start.min(to)]);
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

/// Byte ranges of the footnote and reference definitions from `start` on that the text
/// before `start` uses, each to the end of its last line, in their order in the file.
fn used_definitions(markdown: &str, model: &Model, start: usize) -> Vec<(usize, usize)> {
    let mut kept: Vec<(usize, usize)> = model
        .footnotes
        .iter()
        .filter(|f| f.definition.bytes.start >= start)
        .filter(|f| f.references.iter().any(|r| r.bytes.start < start))
        .map(|f| {
            (
                f.definition.bytes.start,
                line_end(markdown, f.definition.bytes.end),
            )
        })
        .collect();
    // Labels of the reference links before `start`: `[text][label]`, `[label][]`, `[label]`.
    let labels: Vec<String> = model
        .links
        .iter()
        .filter(|l| matches!(l.kind, LinkKind::Link | LinkKind::Image))
        .filter(|l| l.pos.bytes.start < start)
        .filter_map(|l| reference_label(&markdown[l.pos.bytes.start..l.pos.bytes.end]))
        .collect();
    if !labels.is_empty() {
        let rest = &markdown[start..];
        let hidden = hidden_blocks(rest);
        let mut at = start;
        let mut lines = rest.split_inclusive('\n').enumerate().peekable();
        while let Some((number, line)) = lines.next() {
            let line_start = at;
            at += line.len();
            if hidden.iter().any(|h| h.lines.contains(&(number + 1))) {
                continue;
            }
            let Some(label) = definition_label(line) else {
                continue;
            };
            if !labels.contains(&label) {
                continue;
            }
            // A title may stand on the next line.
            if let Some((_, next)) = lines.peek()
                && next.trim_start().starts_with(['"', '\'', '('])
                && next.starts_with([' ', '\t'])
            {
                at += next.len();
                lines.next();
            }
            kept.push((line_start, at));
        }
    }
    kept.sort_unstable();
    kept.dedup();
    kept
}

/// The end of the line that contains byte `at`, with its line break.
fn line_end(markdown: &str, at: usize) -> usize {
    match markdown[at..].find('\n') {
        Some(i) => at + i + 1,
        None => markdown.len(),
    }
}

/// Labels compare without case and with runs of blanks as one blank.
fn normalize(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The label of a reference link as written, `None` for an inline link or an autolink.
fn reference_label(source: &str) -> Option<String> {
    let source = source.strip_prefix('!').unwrap_or(source);
    if !source.starts_with('[') || !source.ends_with(']') {
        return None;
    }
    let text_end = source.find(']')?;
    let text = &source[1..text_end];
    let rest = &source[text_end + 1..];
    let label = match rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        Some(label) if !label.trim().is_empty() => label,
        _ => text,
    };
    Some(normalize(label))
}

/// The label of a line that starts a reference definition `[label]: …`.
fn definition_label(line: &str) -> Option<String> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = line[indent..].strip_prefix('[')?;
    if rest.starts_with('^') {
        return None;
    }
    let end = rest.find("]:")?;
    let label = &rest[..end];
    (!label.contains(['[', ']']) && !label.trim().is_empty()).then(|| normalize(label))
}

#[cfg(test)]
mod tests {
    use std::fs;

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

    #[test]
    fn definitions_the_manuscript_uses_stay() {
        let text = "Text[^1] und [Ort][a] und ![Bild][B c].\n\n## Anmerkungen\n\n\
                    Notiz[^2] und [b].\n\n[^1]: Fußnote <!-- x -->eins.\n    Weiter.\n\n\
                    [^2]: Nur Werkstatt.\n\n[a]: https://example.org/a\n\n\
                    [b]: https://example.org/b\n[b c]: bild.png\n  \"Titel\"\n";
        assert_eq!(
            manuscript_text(text),
            "Text[^1] und [Ort][a] und ![Bild][B c].\n\n\
             [^1]: Fußnote eins.\n    Weiter.\n\n\
             [a]: https://example.org/a\n\n\
             [b c]: bild.png\n  \"Titel\"\n"
        );
    }

    #[test]
    fn definitions_in_code_or_without_use_go() {
        let text = "Text [a].\n\n## Werkstatt\n\n```\n[a]: x\n```\n";
        assert_eq!(manuscript_text(text), "Text [a].\n\n");
        let text = "Text.\r\n\r\n## Werkstatt\r\n\r\n[^1]: Ohne Verweis.\r\n";
        assert_eq!(manuscript_text(text), "Text.\r\n\r\n");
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
