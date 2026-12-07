//! Positions for the editor surface point at the same text as the byte positions.

mod common;

use common::{all_positions, bytes, editor, normalize, variants};
use writer_markdown::parse;

const SAMPLES: &[&str] = &[
    "---\ntitle: Grüße 😀\ntags: [a, b]\n---\n# Äpfel 😀 & Birnen\n\nText mit [Link](https://example.org \"Titel\") und ![Bild 😀](bild.png).\n\n## Zweiter Abschnitt\n\nEin Satz[^1] mit Fußnote und [[Seite#Anker|Alias]] sowie ![[Einbettung.png]].\n\n| Name | Wert |\n|:-----|-----:|\n| Äpfel 😀 | 1 |\n| leer |  |\n\n[^1]: Die Fußnote\n    läuft über zwei Zeilen.\n\nSetext 😀\n=========\n\n> ## Im Zitat [x](y)\n\nwww.beispiel.de und <https://example.org>\n",
    "# Nur eine Überschrift",
    "\n\n# Leerzeilen davor\n\n\n",
    "---\n\n---\n# Leere Front Matter\n",
    "---\ntitel: Grüße 😀\n--- \t\n# Schließende Zeile mit Leerraum\n\n[Link](a)\n",
    "Absatz[^a] und [^b]\n\n[^a]: eins\n[^b]: zwei\n\n- Liste mit [Link](a)\n- noch ein [Link](b)\n",
];

#[test]
fn editor_positions_point_at_the_same_text() {
    for sample in SAMPLES {
        for text in variants(sample) {
            let model = parse(&text);
            let positions = all_positions(&model);
            assert!(!positions.is_empty(), "no positions in {text:?}");
            for pos in positions {
                assert_eq!(
                    editor(&text, pos),
                    normalize(bytes(&text, pos)),
                    "in {text:?} at {pos:?}"
                );
            }
        }
    }
}

#[test]
fn positions_stay_inside_the_text() {
    for sample in SAMPLES {
        for text in variants(sample) {
            let units = normalize(&text).encode_utf16().count();
            for pos in all_positions(&parse(&text)) {
                assert!(pos.bytes.start <= pos.bytes.end && pos.bytes.end <= text.len());
                assert!(pos.editor.start <= pos.editor.end);
                assert!(pos.editor.end <= units);
            }
        }
    }
}

#[test]
fn editor_counts_utf16_and_crlf_as_one() {
    // "ä" is two bytes, the emoji four bytes and two UTF-16 units, CRLF two bytes and one unit.
    let text = "ä😀\r\n# Ü\r\n";
    let model = parse(text);
    let h = &model.headings[0];
    assert_eq!((h.pos.bytes.start, h.pos.bytes.end), (8, 12));
    assert_eq!((h.pos.editor.start, h.pos.editor.end), (4, 7));
}

#[test]
fn byte_order_mark_counts_as_one_unit_and_three_bytes() {
    let model = parse("\u{feff}# A\n");
    let h = &model.headings[0];
    assert_eq!((h.pos.bytes.start, h.pos.bytes.end), (3, 6));
    assert_eq!((h.pos.editor.start, h.pos.editor.end), (1, 4));
}

#[test]
fn lone_carriage_returns_are_line_breaks() {
    let model = parse("a\r# B\r## C\r");
    assert_eq!(model.headings.len(), 2);
    assert_eq!(bytes("a\r# B\r## C\r", model.headings[1].pos), "## C");
}
