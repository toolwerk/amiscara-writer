//! The cases of `werkstatt-faelle.json`: where the workshop of a chapter starts. The
//! editor surface checks the same file (`editor/src/werkstatt.test.ts`), so that core
//! and editor find the same start.

use writer_model::read_workshop;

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
