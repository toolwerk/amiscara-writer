//! The section around a place in the text, for the prompt line (⌘K) and
//! actions without a selection (`docs/konzept.md`, section „Drei Wege der KI
//! ins Dokument“).

use std::ops::Range;

use crate::parse;

/// The section around `cursor`, in editor units (UTF-16, a line break counts
/// as one) like `cursor`:
///
/// - behind a heading: from that heading to the next heading of the same or a
///   higher level, or to the end of the text;
/// - in the front matter: the front matter;
/// - in front of the first heading: from behind the front matter (else the
///   start) to the first heading (else the end of the text).
#[must_use]
pub fn section_at(text: &str, cursor: usize) -> Range<usize> {
    let model = parse(text);
    let end = model
        .headings
        .first()
        .map_or_else(|| utf16_len(text), |h| h.section.editor.start);
    if let Some(heading) = model
        .headings
        .iter()
        .rev()
        .find(|h| h.section.editor.start <= cursor)
    {
        return heading.section.editor.start..heading.section.editor.end;
    }
    let Some(front) = model.front_matter else {
        return 0..end;
    };
    let front = front.pos.editor;
    if cursor <= front.end {
        return front.start..front.end;
    }
    // The line break behind the closing `---` belongs to neither.
    let start = (front.end + 1).min(end);
    start..end.max(start)
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    use super::section_at;

    #[test]
    fn a_heading_reaches_to_the_next_of_the_same_level() {
        let text = "# Eins\nText\n## Zwei\nMehr\n# Drei\nEnde\n";
        // In „Text“: the section of „Eins“ with „Zwei“ below it.
        assert_eq!(section_at(text, 8), 0..25);
        assert_eq!(&text[0..25], "# Eins\nText\n## Zwei\nMehr\n");
        // In „Mehr“: only „Zwei“.
        assert_eq!(section_at(text, 21), 12..25);
        // On the heading itself.
        assert_eq!(section_at(text, 12), 12..25);
        // The last one runs to the end.
        assert_eq!(section_at(text, 30), 25..text.len());
    }

    #[test]
    fn text_in_front_of_the_first_heading() {
        let text = "Vorweg\n\n# Eins\nText\n";
        assert_eq!(section_at(text, 2), 0..8);
        assert_eq!(section_at("Nur Text\n", 3), 0..9);
        assert_eq!(section_at("", 0), 0..0);
    }

    #[test]
    fn front_matter_is_a_section_of_its_own() {
        let text = "---\ntitel: A\n---\nVorweg\n# Eins\n";
        // In the front matter.
        assert_eq!(section_at(text, 5), 0..16);
        assert_eq!(&text[0..16], "---\ntitel: A\n---");
        // Behind it, in front of the first heading.
        assert_eq!(section_at(text, 18), 17..24);
        assert_eq!(&text[17..24], "Vorweg\n");
        // Without anything between the front matter and the first heading.
        let text = "---\na: 1\n---\n# Eins\n";
        assert_eq!(section_at(text, 13), 13..text.len());
    }

    #[test]
    fn counts_in_utf16() {
        let text = "# 👋 Hallo\nÄpfel\n# Zwei\n";
        // "# 👋 Hallo\n" is 11 units, "Äpfel\n" 6.
        assert_eq!(section_at(text, 12), 0..17);
        assert_eq!(section_at(text, 17), 17..24);
    }
}
