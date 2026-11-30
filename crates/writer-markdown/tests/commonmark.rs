//! Own CommonMark examples: headings, links, images, lists, block quotes.

mod common;

use common::{bytes, cut};
use writer_markdown::{LinkKind, parse};

#[test]
fn atx_headings_of_all_levels() {
    let text =
        "# Eins\n## Zwei ##\n### Drei\n#### Vier\n##### Fünf\n###### Sechs\n####### Sieben\n";
    let m = parse(text);
    let got: Vec<_> = m
        .headings
        .iter()
        .map(|h| (h.level, h.text.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            (1, "Eins"),
            (2, "Zwei"),
            (3, "Drei"),
            (4, "Vier"),
            (5, "Fünf"),
            (6, "Sechs")
        ]
    );
    assert_eq!(bytes(text, m.headings[1].pos), "## Zwei ##");
    assert_eq!(bytes(text, m.headings[4].pos), "##### Fünf");
}

#[test]
fn setext_heading_spans_both_lines() {
    let text = "Titel\n=====\n\nUnter\n-----\n";
    let m = parse(text);
    assert_eq!(m.headings.len(), 2);
    assert_eq!((m.headings[0].level, m.headings[1].level), (1, 2));
    assert_eq!(bytes(text, m.headings[0].pos), "Titel\n=====");
    assert_eq!(bytes(text, m.headings[1].pos), "Unter\n-----");
}

#[test]
fn heading_text_is_plain_text() {
    let m = parse("# Ein `Code` und *Betonung* mit \\* Escape\n# Mit [Link](x) drin\n");
    assert_eq!(m.headings[0].text, "Ein Code und Betonung mit * Escape");
    assert_eq!(m.headings[1].text, "Mit Link drin");
}

#[test]
fn not_a_heading_without_space_or_when_indented_code() {
    let m = parse("#kein\n\n    # Code\n");
    assert!(m.headings.is_empty());
}

#[test]
fn inline_links_with_title_and_angle_destination() {
    let text = "[a](b \"Titel\") und [c](<d e>) und [f]()\n";
    let m = parse(text);
    assert_eq!(m.links.len(), 3);
    assert_eq!(m.links[0].target, "b");
    assert_eq!(m.links[0].title.as_deref(), Some("Titel"));
    assert_eq!(m.links[0].text, "a");
    assert_eq!(bytes(text, m.links[0].pos), "[a](b \"Titel\")");
    assert_eq!(m.links[1].target, "d e");
    assert_eq!(m.links[1].title, None);
    assert_eq!(bytes(text, m.links[1].pos), "[c](<d e>)");
    assert_eq!(m.links[2].target, "");
}

#[test]
fn reference_links_resolve_to_their_definition() {
    let text = "Siehe [Text][r] und [r] und [kaputt][nix].\n\n[r]: https://example.org/r \"R\"\n";
    let m = parse(text);
    assert_eq!(m.links.len(), 2);
    assert_eq!(m.links[0].target, "https://example.org/r");
    assert_eq!(m.links[0].title.as_deref(), Some("R"));
    assert_eq!(bytes(text, m.links[0].pos), "[Text][r]");
    assert_eq!(bytes(text, m.links[1].pos), "[r]");
}

#[test]
fn images_are_links_of_their_own_kind() {
    let text = "![Alt *Text*](bild.png \"B\")\n";
    let m = parse(text);
    assert_eq!(m.links.len(), 1);
    assert_eq!(m.links[0].kind, LinkKind::Image);
    assert_eq!(m.links[0].text, "Alt Text");
    assert_eq!(m.links[0].target, "bild.png");
    assert_eq!(bytes(text, m.links[0].pos), "![Alt *Text*](bild.png \"B\")");
}

#[test]
fn link_text_across_lines() {
    let text = "Ein [langer\nLinktext](x) hier\n";
    let m = parse(text);
    assert_eq!(bytes(text, m.links[0].pos), "[langer\nLinktext](x)");
    assert_eq!(m.links[0].text, "langer Linktext");
}

#[test]
fn links_in_lists_and_quotes() {
    let text =
        "- eins [a](1)\n  - zwei [b](2)\n1. drei [c](3)\n\n> Zitat [d](4)\n> > tief [e](5)\n";
    let m = parse(text);
    let got: Vec<_> = m
        .links
        .iter()
        .map(|l| (l.target.as_str(), bytes(text, l.pos)))
        .collect();
    assert_eq!(
        got,
        [
            ("1", "[a](1)"),
            ("2", "[b](2)"),
            ("3", "[c](3)"),
            ("4", "[d](4)"),
            ("5", "[e](5)")
        ]
    );
}

#[test]
fn heading_in_a_block_quote_starts_behind_the_marker() {
    let text = "> ## Zitat\n";
    let m = parse(text);
    assert_eq!(bytes(text, m.headings[0].pos), "## Zitat");
}

#[test]
fn umlauts_and_emoji_differ_between_bytes_and_editor_units() {
    let text = "# Grüße 😀 [Äpfel](ö)\n";
    let m = parse(text);
    let l = &m.links[0];
    assert_eq!(bytes(text, l.pos), "[Äpfel](ö)");
    // "# Grüße " is 10 bytes (ü and ß two each), the emoji 4 bytes and 2 units.
    assert_eq!((l.pos.bytes.start, l.pos.bytes.end), (15, 27));
    assert_eq!((l.pos.editor.start, l.pos.editor.end), (11, 21));
}

#[test]
fn code_blocks_hide_their_content() {
    let m = parse("```\n# kein Titel\n[kein](link)\n```\n\n`[auch](nicht)`\n");
    assert!(m.headings.is_empty());
    assert!(m.links.is_empty());
}

#[test]
fn sections_run_to_the_next_heading_of_the_same_or_a_higher_level() {
    let text = "# A\ntext\n## B\nmehr\n### C\nnoch\n## D\nEnde\n# E\nrest\n";
    let m = parse(text);
    let sections: Vec<_> = m
        .headings
        .iter()
        .map(|h| cut(text, h.section.bytes))
        .collect();
    assert_eq!(
        sections[0],
        "# A\ntext\n## B\nmehr\n### C\nnoch\n## D\nEnde\n"
    );
    assert_eq!(sections[1], "## B\nmehr\n### C\nnoch\n");
    assert_eq!(sections[2], "### C\nnoch\n");
    assert_eq!(sections[3], "## D\nEnde\n");
    assert_eq!(sections[4], "# E\nrest\n");
}

#[test]
fn anchors_follow_gfm() {
    let m = parse(
        "# Äpfel & Birnen\n## Äpfel & Birnen\n### Äpfel & Birnen\n# Hallo, Welt!\n# Mit `Code` 2\n# Under_score-dash\n",
    );
    let anchors: Vec<_> = m.headings.iter().map(|h| h.anchor.as_str()).collect();
    assert_eq!(
        anchors,
        [
            "äpfel--birnen",
            "äpfel--birnen-1",
            "äpfel--birnen-2",
            "hallo-welt",
            "mit-code-2",
            "under_score-dash"
        ]
    );
}

#[test]
fn explicit_id_wins_over_the_generated_anchor() {
    let m = parse("# Titel {#eigen}\n# Titel\n");
    assert_eq!(m.headings[0].anchor, "eigen");
    assert_eq!(m.headings[1].anchor, "titel");
    assert_eq!(m.headings[0].text, "Titel");
}

#[test]
fn empty_text_is_an_empty_model() {
    let m = parse("");
    assert!(m.headings.is_empty() && m.links.is_empty() && m.footnotes.is_empty());
    assert!(m.tables.is_empty() && m.front_matter.is_none());
}
