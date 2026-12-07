//! Blanks and tabs behind the closing line `---` still end the front matter, in the
//! outline, the lint rules and the formatter alike, and the positions stay those of the
//! text as written.

use writer_markdown::{FormatRules, LintRule, LintRules, format, lint, parse, trim_closing_line};

const BLANKS: &str = "---\ntitel: A\n--- \t \n# Kapitel\nText\n";
const CLEAN: &str = "---\ntitel: A\n---\n# Kapitel\nText\n";

#[test]
fn outline_ends_the_front_matter_at_a_closing_line_with_blanks() {
    let model = parse(BLANKS);
    let front = model.front_matter.expect("front matter");
    assert_eq!(front.text, "titel: A");
    assert_eq!(
        &BLANKS[front.pos.bytes.start..front.pos.bytes.end],
        "---\ntitel: A\n---"
    );
    assert_eq!(
        &BLANKS[front.content.bytes.start..front.content.bytes.end],
        "titel: A"
    );
    let headings: Vec<_> = model.headings.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(headings, ["Kapitel"]);
    let kapitel = &model.headings[0];
    assert_eq!(
        &BLANKS[kapitel.pos.bytes.start..kapitel.pos.bytes.end],
        "# Kapitel"
    );
    assert_eq!(kapitel.pos.editor.start, BLANKS.find('#').expect("in text"));
    assert_eq!(
        &BLANKS[kapitel.section.bytes.start..kapitel.section.bytes.end],
        "# Kapitel\nText\n"
    );
}

#[test]
fn closing_line_with_crlf_and_blanks() {
    let text = "---\r\ntitel: A\r\n---  \r\n# Kapitel\r\n";
    let model = parse(text);
    assert_eq!(model.front_matter.expect("front matter").text, "titel: A");
    assert_eq!(model.headings.len(), 1);
    assert_eq!(
        &text[model.headings[0].pos.bytes.start..model.headings[0].pos.bytes.end],
        "# Kapitel"
    );
}

#[test]
fn lint_reads_the_same_blocks_as_without_blanks() {
    let rules = LintRules::default();
    let found = |text: &str| -> Vec<(LintRule, usize)> {
        lint(text, &rules)
            .into_iter()
            .filter(|h| !matches!(h.rule, LintRule::NoTrailingSpaces | LintRule::NoHardTabs))
            .map(|h| (h.rule, text[..h.pos.bytes.start].lines().count()))
            .collect()
    };
    assert_eq!(found(BLANKS), found(CLEAN));
    // Only the blanks themselves are reported, on the closing line.
    let closing = BLANKS.find("--- ").expect("in text");
    assert!(
        lint(BLANKS, &rules)
            .iter()
            .filter(|h| h.pos.bytes.start < closing + 6)
            .all(|h| matches!(h.rule, LintRule::NoTrailingSpaces | LintRule::NoHardTabs))
    );
}

#[test]
fn format_keeps_the_front_matter_and_its_closing_line() {
    let out = format(BLANKS, &FormatRules::default());
    assert_eq!(out.text, "---\ntitel: A\n--- \t \n# Kapitel\n\nText\n");
    assert_eq!(
        format(CLEAN, &FormatRules::default()).text,
        "---\ntitel: A\n---\n# Kapitel\n\nText\n"
    );
}

#[test]
fn trimming_leaves_other_lines_alone() {
    assert_eq!(trim_closing_line(BLANKS), CLEAN);
    for text in [
        CLEAN,
        "# Ohne\n---  \n",
        "--- \ntitel: A\n---  \n",
        "---\n---  \n",
        "Text\n---\ntitel: A\n---  \n",
    ] {
        assert_eq!(trim_closing_line(text), text, "{text:?}");
    }
    assert_eq!(
        trim_closing_line("\u{feff}---\ntitel: A\n---\t\nText\n"),
        "\u{feff}---\ntitel: A\n---\nText\n"
    );
}
