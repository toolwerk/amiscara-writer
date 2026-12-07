//! What in a chapter file is workshop and not manuscript.
//!
//! The workshop of a chapter starts where its scenes end (see [`crate::scene`]): at a
//! heading of level 2 starting with "Werkstatt" or "Anmerkungen" after the first
//! paragraph. It reaches to the end of the file. Comments `<!-- -->` are workshop
//! wherever they stand. Export and statistics take only the manuscript text.
//! Writer only reads the workshop, it never writes it.

use writer_markdown::{Pos, blocks, comments, parse};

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
/// the line break of its closing line), comments and workshop. Everything else stays
/// byte for byte as it is. Never fails.
#[must_use]
pub fn manuscript_text(markdown: &str) -> String {
    let workshop = read_workshop(markdown);
    let mut cut: Vec<(usize, usize)> = Vec::new();
    if markdown.starts_with('\u{feff}') {
        cut.push((0, '\u{feff}'.len_utf8()));
    }
    if let Some(front) = parse(markdown).front_matter {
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
    if let Some(section) = workshop.section {
        cut.push((section.bytes.start, markdown.len()));
    }
    cut.sort_unstable();
    let mut out = String::with_capacity(markdown.len());
    let mut at = 0;
    for (start, end) in cut {
        if start > at {
            out.push_str(&markdown[at..start]);
        }
        at = at.max(end);
    }
    if at < markdown.len() {
        out.push_str(&markdown[at..]);
    }
    out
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
