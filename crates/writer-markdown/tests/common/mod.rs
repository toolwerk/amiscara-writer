#![allow(dead_code)]

use writer_markdown::{Model, Pos, Span};

/// The text a byte range points at.
pub fn cut(text: &str, span: Span) -> &str {
    &text[span.start..span.end]
}

/// The text of a position, byte range.
pub fn bytes(text: &str, pos: Pos) -> &str {
    cut(text, pos.bytes)
}

/// The text of a position, as the editor surface counts it (UTF-16, any line break is `\n`).
pub fn editor(text: &str, pos: Pos) -> String {
    let units: Vec<u16> = normalize(text).encode_utf16().collect();
    String::from_utf16(&units[pos.editor.start..pos.editor.end]).expect("valid UTF-16 range")
}

pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Every position of a model.
pub fn all_positions(m: &Model) -> Vec<Pos> {
    let mut out = Vec::new();
    for h in &m.headings {
        out.push(h.pos);
        out.push(h.section);
    }
    out.extend(m.links.iter().map(|l| l.pos));
    for f in &m.footnotes {
        out.push(f.definition);
        out.extend(f.references.iter().copied());
    }
    for t in &m.tables {
        out.push(t.pos);
        out.extend(t.rows.iter().flatten().copied());
    }
    if let Some(f) = &m.front_matter {
        out.push(f.pos);
        out.push(f.content);
    }
    out
}

/// A text with `\n`, `\r\n`, `\r` and a byte order mark in front.
pub fn variants(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for eol in ["\n", "\r\n", "\r"] {
        let t = text.replace('\n', eol);
        out.push(format!("\u{feff}{t}"));
        out.push(t);
    }
    out
}
