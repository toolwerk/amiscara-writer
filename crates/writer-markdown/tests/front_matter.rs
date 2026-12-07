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
    // The closing line belongs to the front matter: nothing is reported up to its end,
    // not even its blanks.
    let closing_end = BLANKS.find("# Kapitel").expect("in text");
    let early: Vec<_> = lint(BLANKS, &rules)
        .into_iter()
        .filter(|h| h.pos.bytes.start < closing_end)
        .collect();
    assert!(early.is_empty(), "{early:?}");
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
        // Only the first closing line counts.
        "---\na: 1\n---\nText\n--- \n",
    ] {
        assert_eq!(trim_closing_line(text), text, "{text:?}");
    }
    assert_eq!(
        trim_closing_line("\u{feff}---\ntitel: A\n---\t\nText\n"),
        "\u{feff}---\ntitel: A\n---\nText\n"
    );
}

#[test]
fn byte_order_marks_are_counted_as_the_parser_counts_them() {
    // Behind two marks the front matter still opens, behind three it does not.
    assert_eq!(
        trim_closing_line("\u{feff}\u{feff}---\na: 1\n---  \n"),
        "\u{feff}\u{feff}---\na: 1\n---\n"
    );
    let three = "\u{feff}\u{feff}\u{feff}---\na: 1\n---  \n";
    assert_eq!(trim_closing_line(three), three);
    // With three marks the text is a setext heading whose underline keeps its blanks.
    let model = parse(three);
    assert!(model.front_matter.is_none());
    let heading = &model.headings[0];
    assert_eq!(heading.pos.bytes.end, three.len() - 1);
}
