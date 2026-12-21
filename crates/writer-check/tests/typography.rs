//! The check of quotation marks and dashes, on single chapters and in small series.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use writer_check::{
    Finding, FindingKind, MAX_FINDINGS, check_chapter_typography, check_typography,
};
use writer_model::{Dash, Quotes, Typography, load_series};

const CHAPTER: &str = "baende/01-erster/manuskript/01-eins.md";

fn typography(quotes: Quotes, dash: Dash) -> Typography {
    Typography { quotes, dash }
}

const GERMAN: Typography = Typography {
    quotes: Quotes::German,
    dash: Dash::EnDash,
};

fn check(text: &str, typography: Typography) -> Vec<Finding> {
    check_chapter_typography(text, typography, Path::new(CHAPTER))
}

/// Line, column, old and new text of each finding; the column is read from the message.
fn short(found: &[Finding]) -> Vec<(usize, usize, String, Option<String>)> {
    found
        .iter()
        .map(|f| {
            let column: usize = f
                .message
                .strip_prefix("Spalte ")
                .and_then(|rest| rest.split(':').next())
                .and_then(|n| n.parse().ok())
                .expect("column in the message");
            if let Some(s) = &f.suggestion {
                assert_eq!(s.column, Some(column), "{f}");
                assert_eq!(Some(s.line), f.line, "{f}");
            }
            let old = f.suggestion.as_ref().map_or_else(
                || {
                    f.message
                        .split(' ')
                        .find(|word| word.chars().count() <= 2 && !word.ends_with(':'))
                        .unwrap_or("")
                        .to_owned()
                },
                |s| s.old.clone(),
            );
            (
                f.line.expect("line"),
                column,
                old,
                f.suggestion.as_ref().map(|s| s.new.clone()),
            )
        })
        .collect()
}

fn hit(line: usize, column: usize, old: &str, new: &str) -> (usize, usize, String, Option<String>) {
    (line, column, old.to_owned(), Some(new.to_owned()))
}

#[test]
fn straight_quotes_get_the_marks_of_the_series_by_their_place() {
    let text = "\"Komm\", sagte sie. \"Jetzt.\"\n";
    for (quotes, open, close) in [
        (Quotes::German, "„", "“"),
        (Quotes::French, "»", "«"),
        (Quotes::Swiss, "«", "»"),
    ] {
        let found = check(text, typography(quotes, Dash::Off));
        assert_eq!(
            short(&found),
            vec![
                hit(1, 1, "\"", open),
                hit(1, 6, "\"", close),
                hit(1, 20, "\"", open),
                hit(1, 27, "\"", close),
            ]
        );
        assert!(found.iter().all(|f| f.kind == FindingKind::Quotes));
    }
    let found = check(text, GERMAN);
    assert_eq!(found[0].message, "Spalte 1: Anführungszeichen \" statt „.");
    assert_eq!(
        found[0].suggestion.as_ref().map(|s| s.text()),
        Some("„ statt \" schreiben.".to_owned())
    );
}

#[test]
fn the_marks_of_the_series_are_no_finding() {
    for (text, quotes) in [
        (
            "„Komm“, sagte sie. „Er rief ‚Nein‘ und ging.“ Das war’s.\n",
            Quotes::German,
        ),
        (
            "»Komm«, sagte sie. »Er rief ›Nein‹ und ging.«\n",
            Quotes::French,
        ),
        (
            "«Komm», sagte sie. «Er rief ‹Nein› und ging.»\n",
            Quotes::Swiss,
        ),
        // With blanks inside, the place of a mark of the series is not judged.
        ("« Komm », sagte sie.\n", Quotes::Swiss),
    ] {
        assert_eq!(
            check(text, typography(quotes, Dash::EnDash)),
            Vec::new(),
            "{text}"
        );
    }
}

#[test]
fn marks_of_another_style_are_found_with_the_right_direction() {
    // French marks in a German series.
    let found = check("»Komm«, sagte sie.\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![hit(1, 1, "»", "„"), hit(1, 6, "«", "“")]
    );
    // Swiss direction in a French series.
    let found = check(
        "«Komm», sagte sie.\n",
        typography(Quotes::French, Dash::Off),
    );
    assert_eq!(
        short(&found),
        vec![hit(1, 1, "«", "»"), hit(1, 6, "»", "«")]
    );
    // English marks in a German series: the closing mark of the series opens here.
    let found = check("“Komm”, sagte sie. ‘Nein’, rief er.\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![
            hit(1, 1, "“", "„"),
            hit(1, 6, "”", "“"),
            hit(1, 20, "‘", "‚"),
            hit(1, 25, "’", "‘"),
        ]
    );
}

#[test]
fn nested_and_emphasised_quotes_are_read_by_their_place() {
    let found = check("\"'Nein', rief er\", sagte *\"sie\"*.\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![
            hit(1, 1, "\"", "„"),
            hit(1, 2, "'", "‚"),
            hit(1, 7, "'", "‘"),
            hit(1, 17, "\"", "“"),
            hit(1, 27, "\"", "„"),
            hit(1, 31, "\"", "“"),
        ]
    );
}

#[test]
fn a_mark_between_blanks_has_no_proposal_and_inches_are_no_finding() {
    let found = check("Er sagte \" und schwieg.\n", GERMAN);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].suggestion, None);
    assert_eq!(
        found[0].message,
        "Spalte 10: Anführungszeichen \" passt nicht zur Einstellung der Reihe."
    );
    assert_eq!(check("Ein Brett von 15\" Breite.\n", GERMAN), Vec::new());
    // Inside a quotation the mark behind a digit closes it.
    let found = check("„Um 15\" sagte er.\n", GERMAN);
    assert_eq!(short(&found), vec![hit(1, 7, "\"", "“")]);
}

#[test]
fn a_straight_apostrophe_becomes_a_typographic_one() {
    let found = check("So geht's. Hans' Haus. ‚Wie geht's‘, rief er.\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![
            hit(1, 8, "'", "’"),
            hit(1, 16, "'", "’"),
            hit(1, 33, "'", "’")
        ]
    );
    assert_eq!(found[0].message, "Spalte 8: Gerader Apostroph ' statt ’.");
    // A word that lost its start has an apostrophe, and opens no quotation.
    let found = check(
        "'ne Menge, so 'n Ding. 's ist spät. Hans' Hut, 'raus hier.\n",
        GERMAN,
    );
    assert_eq!(
        short(&found),
        vec![
            hit(1, 1, "'", "’"),
            hit(1, 15, "'", "’"),
            hit(1, 24, "'", "’"),
            hit(1, 41, "'", "’"),
            hit(1, 48, "'", "’"),
        ]
    );
    // The apostrophe of a genitive inside a single quotation stays.
    assert_eq!(
        check("Er rief ‚Hans’ Haus‘ und ‚Max’ Hof‘.\n", GERMAN),
        vec![]
    );
    // A typographic apostrophe is none of the quotation marks.
    assert_eq!(
        check("So geht’s. Hans’ Haus. ’s ist gut.\n", GERMAN),
        vec![]
    );
}

#[test]
fn hyphens_written_for_a_dash_are_found() {
    let text = "Sie kam - spät. Er ging -- und blieb--weg. Ende -\nund – gut.\n";
    let found = check(text, GERMAN);
    assert_eq!(
        short(&found),
        vec![
            hit(1, 9, "-", "–"),
            hit(1, 25, "--", "–"),
            hit(1, 37, "--", "–"),
            hit(1, 49, "-", "–"),
        ]
    );
    assert!(found.iter().all(|f| f.kind == FindingKind::Dash));
    assert_eq!(found[0].message, "Spalte 9: - statt Gedankenstrich –.");
    let found = check(text, typography(Quotes::Off, Dash::EmDash));
    assert_eq!(
        short(&found),
        vec![
            hit(1, 9, "-", "—"),
            hit(1, 25, "--", "—"),
            hit(1, 37, "--", "—"),
            hit(1, 49, "-", "—"),
            hit(2, 5, "–", "—"),
        ]
    );
}

#[test]
fn hyphens_that_are_no_dash_stay() {
    for text in [
        "Ein- und Ausgang, Robben-Volk, minus -5 Grad, 10–12 Uhr.\n",
        "Text davor.\n\n- Punkt eins\n- Punkt zwei\n",
        "Text davor.\n\n---\n\nText danach --- und so.\n",
        "Eine Zeile\n-- so beginnt keine Zeile mit einem Strich.\n",
        "Nicht \\- hier und nicht \\-- da.\n",
        "Ein Wort\u{feff} bleibt.\n",
    ] {
        assert_eq!(
            check(text, typography(Quotes::German, Dash::EmDash)),
            Vec::new(),
            "{text}"
        );
    }
}

fn miss(line: usize, column: usize, old: &str) -> (usize, usize, String, Option<String>) {
    (line, column, old.to_owned(), None)
}

#[test]
fn single_marks_without_a_clear_place_have_no_proposal() {
    // Between blanks, the place is unclear.
    assert_eq!(
        short(&check("Er sagte ' nichts.\n", GERMAN)),
        vec![miss(1, 10, "'")]
    );
    // Closing behind no letter and with no single quotation open: no apostrophe either.
    assert_eq!(
        short(&check("Er sagte (so)' nichts.\n", GERMAN)),
        vec![miss(1, 14, "'")]
    );
    // A single mark of another style between blanks.
    assert_eq!(
        short(&check("Er sagte \u{2039} nichts.\n", GERMAN)),
        vec![miss(1, 10, "\u{2039}")]
    );
}

#[test]
fn a_dash_in_an_address_is_no_finding() {
    assert_eq!(
        check(
            "Siehe https://x.de/a\u{2014}b und www.x.de/c\u{2014}d hier.\n",
            GERMAN
        ),
        Vec::new()
    );
    // The same dash in a word is found.
    assert_eq!(
        short(&check("Siehe x.de/a\u{2014}b hier.\n", GERMAN)),
        vec![miss(1, 13, "\u{2014}")]
    );
}

#[test]
fn the_other_dash_is_found() {
    // In a series with en dashes every em dash is a finding; only one between blanks has
    // a proposal.
    let found = check("Sie kam — spät. Wort—Wort.\n", GERMAN);
    assert_eq!(found.len(), 2);
    assert_eq!(short(&found)[0], hit(1, 9, "—", "–"));
    assert_eq!(found[1].suggestion, None);
    assert_eq!(
        found[1].message,
        "Spalte 21: Strich — passt nicht zur Einstellung der Reihe."
    );
    // In a series with em dashes an en dash without blanks is the dash of a range.
    let found = check(
        "– So begann es – und 10–12 mal.\n",
        typography(Quotes::Off, Dash::EmDash),
    );
    assert_eq!(
        short(&found),
        vec![hit(1, 1, "–", "—"), hit(1, 16, "–", "—")]
    );
}

#[test]
fn front_matter_code_links_and_everything_but_prose_stay_out() {
    let text = concat!(
        "---\n",
        "titel: \"Eins\" - und 'zwei' -- drei\n",
        "---\n",
        "\n",
        "# Eine \"Überschrift\" - hier\n",
        "\n",
        "Code `\"a\" - 'b' -- c` und [Text](http://x.de/a--b \"Titel\") bleiben.\n",
        "\n",
        "```\n\"Code\" - block -- hier\n```\n",
        "\n",
        "    \"eingerückt\" - als Code\n",
        "\n",
        "> \"Zitat\" - hier\n",
        "\n",
        "- \"Liste\" - hier\n",
        "\n",
        "Ein <span title=\"x\">Wort</span> und <!-- \"Kommentar\" - hier --> Ende.\n",
        "\n",
        "Adresse https://x.de/a--b'c und www.x.de/a--b bleiben, [[figuren/o'neil--x|Neil]] auch.\n",
        "\n",
        "Fußnote[^a--b] bleibt.\n",
        "\n",
        "## Werkstatt\n",
        "\n",
        "\"Notiz\" - hier -- und da.\n",
    );
    assert_eq!(check(text, GERMAN), Vec::new());
}

#[test]
fn the_target_of_a_wiki_link_without_a_label_is_left_alone() {
    let text =
        "Bei [[O'Neil]] und [[merle#Kindheit - Jugend]], \"[[Jost]]\" und [[x|O'Neil - da]].\n";
    assert_eq!(
        short(&check(text, GERMAN)),
        vec![
            hit(1, 49, "\"", "„"),
            hit(1, 58, "\"", "“"),
            hit(1, 69, "'", "’"),
            hit(1, 75, "-", "–"),
        ]
    );
}

#[test]
fn a_wiki_link_ends_in_its_paragraph() {
    let text = "Er sah [[ nichts.\n\n\"Komm\", sagte er [[Merle]].\n";
    assert_eq!(
        short(&check(text, GERMAN)),
        vec![hit(3, 1, "\"", "„"), hit(3, 6, "\"", "“")]
    );
}

#[test]
fn the_text_of_a_link_is_prose() {
    let found = check("Siehe [das \"Buch\"](http://x.de/\"a\") hier.\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![hit(1, 12, "\"", "„"), hit(1, 17, "\"", "“")]
    );
}

#[test]
fn lines_and_columns_count_characters_in_every_kind_of_line_break() {
    for eol in ["\n", "\r\n", "\r"] {
        let text = format!("# Titel{eol}{eol}Äöü „gut“ und{eol}schön \"so\" - ja.{eol}");
        let found = check(&text, GERMAN);
        assert_eq!(
            short(&found),
            vec![
                hit(4, 7, "\"", "„"),
                hit(4, 10, "\"", "“"),
                hit(4, 12, "-", "–"),
            ],
            "{eol:?}"
        );
    }
    // Behind masked text of several bytes the column still counts characters.
    let found = check("Ein `äöü` und \"so\".\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![hit(1, 15, "\"", "„"), hit(1, 18, "\"", "“")]
    );
}

#[test]
fn a_byte_order_mark_is_no_column() {
    let found = check("\u{feff}\"\"Komm\" - sagte sie.\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![
            hit(1, 1, "\"", "„"),
            hit(1, 2, "\"", "„"),
            hit(1, 7, "\"", "“"),
            hit(1, 9, "-", "–"),
        ]
    );
    let found = check("\u{feff}---\ntitel: Eins\n---\n\n\"Komm\".\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![hit(5, 1, "\"", "„"), hit(5, 6, "\"", "“")]
    );
}

#[test]
fn a_backslash_escapes_one_character() {
    assert_eq!(check("Ein \\\"Wort\\\" und \\'so\\'.\n", GERMAN), vec![]);
    // An escaped backslash escapes nothing.
    let found = check("Ein \\\\\"Wort\".\n", GERMAN);
    assert_eq!(
        short(&found),
        vec![hit(1, 7, "\"", "“"), hit(1, 12, "\"", "“")]
    );
}

#[test]
fn what_is_off_is_not_checked() {
    let text = "\"Komm\" - sagte sie.\n";
    assert_eq!(check(text, Typography::default()), Vec::new());
    let found = check(text, typography(Quotes::German, Dash::Off));
    assert!(found.iter().all(|f| f.kind == FindingKind::Quotes));
    assert_eq!(found.len(), 2);
    let found = check(text, typography(Quotes::Off, Dash::EnDash));
    assert_eq!(short(&found), vec![hit(1, 8, "-", "–")]);
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

fn series(typography: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(
        root.path(),
        "reihe.yml",
        &format!("titel: Testreihe\n{typography}"),
    );
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\n",
    );
    for (path, text) in files {
        write(root.path(), path, text);
    }
    root
}

const SET: &str = "typografie:\n  anfuehrungszeichen: deutsch\n  gedankenstrich: halbgeviert\n";

#[test]
fn the_chapters_of_a_series_are_checked_with_its_rules() {
    let second = "baende/01-erster/manuskript/02-zwei.md";
    let files = [
        (second, "Sie kam - spät.\n"),
        (CHAPTER, "Erste Zeile.\n\"Komm\" - sagte sie.\n"),
        // Only chapters are checked.
        (
            "almanach/orte/hafen.md",
            "---\nname: Hafen\n---\n\n\"Ort\" - hier.\n",
        ),
    ];
    let root = series(SET, &files);
    let found = check_typography(&load_series(root.path()).expect("series"));
    let places: Vec<_> = found
        .iter()
        .map(|f| (f.path.to_string_lossy().into_owned(), f.line, f.kind))
        .collect();
    assert_eq!(
        places,
        vec![
            (CHAPTER.to_owned(), Some(2), FindingKind::Quotes),
            (CHAPTER.to_owned(), Some(2), FindingKind::Quotes),
            (CHAPTER.to_owned(), Some(2), FindingKind::Dash),
            (second.to_owned(), Some(1), FindingKind::Dash),
        ]
    );
    // Without rules, and without a readable `reihe.yml`, nothing is found.
    let root = series("", &files);
    assert_eq!(
        check_typography(&load_series(root.path()).expect("series")),
        Vec::new()
    );
    let root = series("typografie:\n  anfuehrungszeichen: aus\n", &files);
    assert_eq!(
        check_typography(&load_series(root.path()).expect("series")),
        Vec::new()
    );
}

#[test]
fn the_check_stops_at_the_limit_and_reads_a_large_paragraph_in_linear_time() {
    let text = "\"a\" ".repeat(MAX_FINDINGS);
    assert_eq!(check(&text, GERMAN).len(), MAX_FINDINGS);
    let root = series(
        SET,
        &[
            (CHAPTER, &text),
            ("baende/01-erster/manuskript/02-zwei.md", &text),
        ],
    );
    let found = check_typography(&load_series(root.path()).expect("series"));
    assert_eq!(found.len(), MAX_FINDINGS);
    // Nothing here is a finding, so all of it is read: long runs of hyphens, quotes in
    // one endless word, apostrophes, and marks of the series.
    for part in ["-", "„a“ ", "a’b", "x\\\"", "https://a--b'c ", "ab-cd "] {
        // At most 3 MB, and below the limit on marks, above which nothing would be checked.
        let marks = part.bytes().filter(u8::is_ascii_punctuation).count();
        let most = (writer_markdown::MAX_MARKS - 1)
            .checked_div(marks)
            .unwrap_or(usize::MAX);
        // A letter before it keeps a run of hyphens from being a break.
        let first = if part == "-" { "a" } else { "" };
        let text = first.to_owned() + &part.repeat(most.min(3 * 1024 * 1024 / part.len()));
        assert_eq!(writer_markdown::too_many_marks(&text), None, "{part}");
        let start = Instant::now();
        let found = check(&text, GERMAN);
        assert_eq!(found, Vec::new(), "{part}");
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{part}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn the_test_series_has_no_findings() {
    let root = writer_model::testdaten::reihe_pfad();
    let folder = load_series(&root).expect("series");
    assert!(
        folder
            .series
            .as_ref()
            .is_some_and(|s| s.typography.quotes == Quotes::German)
    );
    let found = check_typography(&folder);
    assert_eq!(found, Vec::new());
}
