//! The cases of `werkstatt-faelle.json`: where the workshop of a chapter starts. The
//! editor surface checks the same file (`editor/src/werkstatt.test.ts`), so that core
//! and editor find the same start.

use writer_model::{manuscript_text, read_workshop};

#[test]
fn core_finds_the_start_of_every_case() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("werkstatt-faelle.json")).expect("Fälle lesbar");
    assert!(cases.len() >= 12);
    for case in &cases {
        let name = case["name"].as_str().expect("name");
        let text = case["text"].as_str().expect("text");
        let expected = case["anfang"]
            .as_u64()
            .map(|a| usize::try_from(a).expect("anfang"));
        let found = read_workshop(text).section.map(|p| p.editor.start);
        assert_eq!(found, expected, "{name}");
    }
}

/// Above the limit on marks the chapter is read in pieces, by the same rule.
#[test]
fn the_manuscript_ends_there_above_the_limit_on_marks_too() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("werkstatt-faelle.json")).expect("Fälle lesbar");
    // Headings are no paragraph, so that a case without one before the workshop stays so.
    let long = "# x\n".repeat(writer_markdown::MAX_MARKS);
    for case in &cases {
        let name = case["name"].as_str().expect("name");
        let text = case["text"].as_str().expect("text");
        let (front, body) = match text
            .strip_prefix("---\n")
            .and_then(|t| t.split_once("\n---\n"))
        {
            Some((front, body)) => (format!("---\n{front}\n---\n"), body),
            None => (String::new(), text.trim_start_matches('\u{feff}')),
        };
        let whole = format!("{front}{long}{body}\nENDE");
        let kept = manuscript_text(&whole).contains("ENDE");
        let open_comment = body.rfind("<!--") > body.rfind("-->");
        assert_eq!(kept, case["anfang"].is_null() && !open_comment, "{name}");
    }
}
