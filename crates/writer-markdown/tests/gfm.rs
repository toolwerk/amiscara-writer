//! Own GFM examples: tables, autolinks, footnotes, wikilinks and front matter.

mod common;

use common::{bytes, cut};
use writer_markdown::{Alignment, LinkKind, parse};

fn cells<'a>(text: &'a str, t: &writer_markdown::Table) -> Vec<Vec<&'a str>> {
    t.rows
        .iter()
        .map(|row| row.iter().map(|c| bytes(text, *c)).collect())
        .collect()
}

#[test]
fn table_with_alignment_and_cells() {
    let text =
        "| Name | Wert | Mitte |\n|:-----|-----:|:-----:|\n| Äpfel | 1 | x |\n| b |  | z |\n";
    let m = parse(text);
    assert_eq!(m.tables.len(), 1);
    let t = &m.tables[0];
    assert_eq!(
        t.alignments,
        [Alignment::Left, Alignment::Right, Alignment::Center]
    );
    assert_eq!(bytes(text, t.pos), text.trim_end());
    assert_eq!(
        cells(text, t),
        [
            vec!["Name", "Wert", "Mitte"],
            vec!["Äpfel", "1", "x"],
            vec!["b", "", "z"]
        ]
    );
}

#[test]
fn empty_cell_is_an_empty_range_inside_the_row() {
    let text = "| a | b |\n|---|---|\n|   | y |\n";
    let m = parse(text);
    let empty = m.tables[0].rows[1][0];
    assert_eq!(empty.bytes.start, empty.bytes.end);
    let row = text.find("|   |").expect("row");
    assert!(empty.bytes.start > row && empty.bytes.start <= row + 4);
}

#[test]
fn table_without_outer_pipes() {
    let text = "a | b\n--|--\n1 | 2\n";
    let m = parse(text);
    assert_eq!(cells(text, &m.tables[0]), [vec!["a", "b"], vec!["1", "2"]]);
}

#[test]
fn escaped_pipe_stays_in_its_cell() {
    let text = "| a | b |\n|---|---|\n| x \\| y | z |\n";
    let m = parse(text);
    assert_eq!(cells(text, &m.tables[0])[1], ["x \\| y", "z"]);
}

#[test]
fn table_in_a_block_quote() {
    let text = "> | a | b |\n> |---|---|\n> | 1 | 2 |\n";
    let m = parse(text);
    assert_eq!(cells(text, &m.tables[0]), [vec!["a", "b"], vec!["1", "2"]]);
    assert_eq!(
        bytes(text, m.tables[0].pos),
        "| a | b |\n> |---|---|\n> | 1 | 2 |"
    );
}

#[test]
fn two_tables_in_document_order() {
    let text = "| a |\n|---|\n| 1 |\n\nText\n\n| b |\n|---|\n| 2 |\n";
    let m = parse(text);
    assert_eq!(m.tables.len(), 2);
    assert_eq!(cells(text, &m.tables[1])[0], ["b"]);
}

#[test]
fn autolinks() {
    let text =
        "www.beispiel.de und https://example.org/pfad und <https://spitz.de> und foo@bar.de\n";
    let m = parse(text);
    let got: Vec<_> = m
        .links
        .iter()
        .map(|l| (l.target.as_str(), bytes(text, l.pos)))
        .collect();
    assert_eq!(
        got,
        [
            ("http://www.beispiel.de", "www.beispiel.de"),
            ("https://example.org/pfad", "https://example.org/pfad"),
            ("https://spitz.de", "<https://spitz.de>"),
            ("mailto:foo@bar.de", "foo@bar.de"),
        ]
    );
    assert!(m.links.iter().all(|l| l.kind == LinkKind::Link));
}

#[test]
fn footnote_with_several_references_and_a_long_definition() {
    let text = "Eins[^a], zwei[^b] und wieder eins[^a].\n\n[^a]: Erste Zeile\n    zweite Zeile.\n\n[^b]: Kurz\n";
    let m = parse(text);
    assert_eq!(m.footnotes.len(), 2);
    let a = &m.footnotes[0];
    assert_eq!(a.label, "a");
    assert_eq!(
        bytes(text, a.definition),
        "[^a]: Erste Zeile\n    zweite Zeile."
    );
    let refs: Vec<_> = a.references.iter().map(|r| bytes(text, *r)).collect();
    assert_eq!(refs, ["[^a]", "[^a]"]);
    assert_eq!(m.footnotes[1].label, "b");
    assert_eq!(bytes(text, m.footnotes[1].definition), "[^b]: Kurz");
    assert_eq!(m.footnotes[1].references.len(), 1);
}

#[test]
fn of_two_definitions_with_one_label_the_first_takes_the_references() {
    let text = "Text[^a] und[^a].\n\n[^a]: Erste.\n\n[^a]: Zweite.\n";
    let m = parse(text);
    let first = m
        .footnotes
        .iter()
        .position(|f| bytes(text, f.definition) == "[^a]: Erste.");
    let first = first.expect("erste Definition");
    assert_eq!(m.footnotes[first].references.len(), 2);
    for (i, f) in m.footnotes.iter().enumerate() {
        if i != first {
            assert!(f.references.is_empty(), "{:?}", bytes(text, f.definition));
        }
    }
}

#[test]
fn footnote_without_reference_is_not_seen() {
    let m = parse("Text.\n\n[^lose]: Niemand verweist darauf.\n");
    assert!(m.footnotes.is_empty());
}

#[test]
fn reference_without_definition_is_not_a_footnote() {
    let m = parse("Text[^fehlt].\n");
    assert!(m.footnotes.is_empty());
}

#[test]
fn wikilinks_and_embeds() {
    let text = "[[Seite]] [[Seite#Anker|Alias]] ![[Bild.png]]\n";
    let m = parse(text);
    let got: Vec<_> = m
        .links
        .iter()
        .map(|l| {
            (
                l.kind,
                l.target.as_str(),
                l.text.as_str(),
                bytes(text, l.pos),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (LinkKind::WikiLink, "Seite", "Seite", "[[Seite]]"),
            (
                LinkKind::WikiLink,
                "Seite#Anker",
                "Alias",
                "[[Seite#Anker|Alias]]"
            ),
            (LinkKind::Embed, "Bild.png", "Bild.png", "![[Bild.png]]"),
        ]
    );
}

#[test]
fn front_matter() {
    let text = "---\ntitle: Grüße\ntags: [a]\n---\n# Titel\n";
    let m = parse(text);
    let f = m.front_matter.expect("front matter");
    assert_eq!(bytes(text, f.pos), "---\ntitle: Grüße\ntags: [a]\n---");
    assert_eq!(bytes(text, f.content), "title: Grüße\ntags: [a]");
    assert_eq!(f.text, "title: Grüße\ntags: [a]");
    assert_eq!(m.headings.len(), 1);
}

#[test]
fn front_matter_may_be_empty() {
    let text = "---\n\n---\n# Titel\n";
    let f = parse(text).front_matter.expect("front matter");
    assert_eq!(bytes(text, f.pos), "---\n\n---");
    assert_eq!(f.content.bytes.start, f.content.bytes.end);
    assert_eq!(f.text, "");
}

#[test]
fn front_matter_with_byte_order_mark_and_crlf() {
    let text = "\u{feff}---\r\ntitle: x\r\n---\r\nText\r\n";
    let f = parse(text).front_matter.expect("front matter");
    assert_eq!(f.pos.bytes.start, 3);
    assert_eq!(bytes(text, f.pos), "---\r\ntitle: x\r\n---");
    assert_eq!(bytes(text, f.content), "title: x");
    assert_eq!(f.text, "title: x");
    assert_eq!(f.pos.editor.start, 1);
}

#[test]
fn no_front_matter() {
    assert!(parse("# Titel\n").front_matter.is_none());
    assert!(
        parse("---\ntitle: nie geschlossen\n")
            .front_matter
            .is_none()
    );
    // Only at the very start of the document.
    let text = "Text\n\n---\na: b\n---\n";
    assert!(parse(text).front_matter.is_none());
}

#[test]
fn heading_directly_after_front_matter_keeps_its_place() {
    let text = "---\na: 1\n---\n# H\n";
    let m = parse(text);
    assert_eq!(cut(text, m.headings[0].pos.bytes), "# H");
}

#[test]
fn short_rows_are_padded_with_empty_cells() {
    let text = "| a | b |\n|---|---|\n| 😀 |\n";
    let m = parse(text);
    assert_eq!(cells(text, &m.tables[0])[1], ["😀", ""]);
}

#[test]
fn links_and_footnotes_come_in_document_order() {
    let text = "# A\n\n[^1]: def [l](u)\n\ntext[^1] [m](v)\n";
    let m = parse(text);
    let targets: Vec<_> = m.links.iter().map(|l| l.target.as_str()).collect();
    assert_eq!(targets, ["u", "v"]);
}

#[test]
fn section_ends_at_the_line_of_a_quoted_heading() {
    let text = "# A\n> # B\n";
    let m = parse(text);
    assert_eq!(cut(text, m.headings[0].section.bytes), "# A\n");
}

/// Both arrangements in a chapter: definitions right under their paragraph
/// and as a block before the rule and the notes, which name a footnote of
/// another chapter without defining it.
const FOOTNOTES_IN_A_CHAPTER: &str = "# Kapitel\n\nDer Wagen hielt.[^1] Niemand stieg aus.\n\n[^1]: Am Rand des Weges.\n\nDie Tür blieb zu.[^k3a] Dann ging sie auf.[^2]\n\nSpäter regnete es.\n\n[^k3a]: Eine Notiz\n    mit eingerückter Folgezeile.\n\n[^2]: Zweite Fußnote.\n\n---\n\n## Anmerkungen\n\nSiehe auch [^9] im ersten Kapitel.\n";

#[test]
fn footnotes_in_both_arrangements_of_a_chapter() {
    let text = FOOTNOTES_IN_A_CHAPTER;
    let m = parse(text);
    let labels: Vec<_> = m.footnotes.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(labels, ["1", "k3a", "2"]);
    let definitions: Vec<_> = m
        .footnotes
        .iter()
        .map(|f| bytes(text, f.definition))
        .collect();
    assert_eq!(
        definitions,
        [
            "[^1]: Am Rand des Weges.",
            "[^k3a]: Eine Notiz\n    mit eingerückter Folgezeile.",
            "[^2]: Zweite Fußnote.",
        ]
    );
    for f in &m.footnotes {
        let refs: Vec<_> = f.references.iter().map(|r| bytes(text, *r)).collect();
        assert_eq!(refs, [format!("[^{}]", f.label)]);
    }
}

#[test]
fn formatting_keeps_the_footnote_lines() {
    let text = FOOTNOTES_IN_A_CHAPTER;
    let out = writer_markdown::format(text, &writer_markdown::FormatRules::default());
    assert!(out.skipped.is_empty());
    assert!(!out.changed);
    assert_eq!(out.text, text);
}
