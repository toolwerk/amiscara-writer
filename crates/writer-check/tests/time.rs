//! Order of the chapters and jumps in time in small series.

use std::fs;
use std::path::Path;

use writer_check::{
    Finding, FindingKind, MAX_FINDINGS, Origin, ReviewScope, all_findings, check_time,
    check_time_in,
};
use writer_model::{load_series, testdaten};

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

/// A chapter with the story time `time` (empty for none) and the text `text`.
fn chapter(time: &str, text: &str) -> String {
    let time = if time.is_empty() {
        String::new()
    } else {
        format!("erzaehlzeit:\n  beginn: {time}\n")
    };
    format!("---\nnummer: 1\n{time}---\n\n# Titel\n\n{text}\n")
}

/// Book 1 in `2026-01` to `2027-12` with one chapter for each story time and text.
fn series(chapters: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(root.path(), "reihe.yml", "titel: Testreihe\nsprache: de\n");
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\nerzaehlzeit:\n  beginn: 2026-01\n  ende: 2027-12\n",
    );
    for (index, (time, text)) in chapters.iter().enumerate() {
        write(root.path(), &file(index + 1), &chapter(time, text));
    }
    root
}

fn file(number: usize) -> String {
    format!("baende/01-erster/manuskript/{number:02}-kapitel.md")
}

fn findings(root: &Path) -> Vec<Finding> {
    check_time(&load_series(root).expect("series"))
}

/// The messages of `chapters`, all about the last chapter.
fn messages(chapters: &[(&str, &str)]) -> Vec<String> {
    let root = series(chapters);
    let found = findings(root.path());
    for finding in &found {
        assert_eq!(finding.path, Path::new(&file(chapters.len())));
        assert_eq!(finding.suggestion, None);
    }
    found.into_iter().map(|f| f.message).collect()
}

#[test]
fn a_chapter_before_the_one_before_is_found() {
    let root = series(&[("2026-05-20", "Text."), ("2026-05-10", "Text.")]);
    let found = findings(root.path());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, FindingKind::Chronology);
    assert_eq!(found[0].path, Path::new(&file(2)));
    assert_eq!(found[0].line, None);
    assert_eq!(
        found[0].message,
        "Das Kapitel spielt vor dem vorigen Kapitel 01-kapitel.md (2026-05-20)."
    );
}

#[test]
fn vague_dates_that_overlap_are_no_contradiction() {
    for (first, second) in [
        ("2026-05-20", "2026-05"),
        ("2026-05", "2026-05-20"),
        ("2026-05", "2026-05"),
        ("2026-05", "2026"),
    ] {
        assert_eq!(
            messages(&[(first, "Text."), (second, "Text.")]),
            Vec::<String>::new(),
            "{first}, {second}"
        );
    }
}

#[test]
fn a_chapter_outside_its_book_is_found() {
    let root = series(&[("2025-12-31", "Text."), ("2028", "Text.")]);
    let found = findings(root.path());
    let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [FindingKind::StoryFrame, FindingKind::StoryFrame]);
    assert_eq!(
        found[0].message,
        "Das Kapitel spielt außerhalb der Erzählzeit des Bandes (2026-01 bis 2027-12)."
    );
}

#[test]
fn a_book_with_one_date_is_open_to_the_other_side() {
    let root = series(&[("2025-12-31", "Text."), ("2026-05-01", "Text.")]);
    for (time, number, written) in [
        ("beginn: 2026-01-01", 1, "ab 2026-01-01"),
        ("ende: 2025-12-31", 2, "bis 2025-12-31"),
    ] {
        write(
            root.path(),
            "baende/01-erster/band.yml",
            &format!("band: 1\ntitel: Erster\nerzaehlzeit:\n  {time}\n"),
        );
        let found = findings(root.path());
        assert_eq!(found.len(), 1, "{time}");
        assert_eq!(found[0].path, Path::new(&file(number)));
        assert_eq!(
            found[0].message,
            format!("Das Kapitel spielt außerhalb der Erzählzeit des Bandes ({written}).")
        );
    }
}

#[test]
fn a_chapter_without_a_readable_story_time_is_passed_over() {
    // The order goes on from the last chapter with a story time.
    assert_eq!(
        messages(&[
            ("2026-05-20", "Text."),
            ("", "Text."),
            ("irgendwann", "Text."),
            ("2026-05-10", "Text.")
        ]),
        ["Das Kapitel spielt vor dem vorigen Kapitel 01-kapitel.md (2026-05-20)."]
    );
}

#[test]
fn a_jump_in_time_must_fit_the_dates() {
    let jump = "Zehn Monate später stand sie wieder am Kai.";
    assert_eq!(
        messages(&[("2026-05-10", "Text."), ("2027-03-10", jump)]),
        Vec::<String>::new()
    );
    let root = series(&[("2026-05-10", "Text."), ("2026-07-10", jump)]);
    let found = findings(root.path());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, FindingKind::TimeJump);
    // Front matter, blank line, heading, blank line.
    assert_eq!(found[0].line, Some(9));
    assert_eq!(
        found[0].message,
        "Der Text sagt „Zehn Monate später“, zwischen dem vorigen Kapitel und diesem liegen 61 Tage."
    );
    // Vague dates leave room.
    assert_eq!(
        messages(&[("2026-05", "Text."), ("2026-07", jump)]),
        [
            "Der Text sagt „Zehn Monate später“, zwischen dem vorigen Kapitel und diesem liegen 31 bis 91 Tage."
        ]
    );
    assert_eq!(
        messages(&[("2026", "Text."), ("2027", jump)]),
        Vec::<String>::new()
    );
}

#[test]
fn digits_and_words_count_the_same_with_one_unit_of_room() {
    for jump in ["Drei Tage danach regnete es.", "3 Tage danach regnete es."] {
        for (day, found) in [("11", 1), ("12", 0), ("13", 0), ("14", 0), ("15", 1)] {
            let date = format!("2026-05-{day}");
            assert_eq!(
                messages(&[("2026-05-10", "Text."), (&date, jump)]).len(),
                found,
                "{jump} {day}"
            );
        }
    }
    assert_eq!(
        messages(&[
            ("2026-05-10", "Text."),
            ("2026-05-11", "Drei Tage danach regnete es.")
        ]),
        ["Der Text sagt „Drei Tage danach“, zwischen dem vorigen Kapitel und diesem liegt 1 Tag."]
    );
}

#[test]
fn only_the_start_of_the_first_paragraph_counts() {
    for text in [
        "Es war Mai. Zehn Jahre später war alles anders.",
        "Es war Mai.\n\nZehn Jahre später war alles anders.",
        "„Zehn Jahre später“, sagte er.",
        "> Zehn Jahre später\n\nEs war Mai.",
    ] {
        assert_eq!(
            messages(&[("2026-05-10", "Text."), ("2026-05-11", text)]),
            Vec::<String>::new(),
            "{text}"
        );
    }
    // A comment is no text for the reader.
    assert_eq!(
        messages(&[
            ("2026-05-10", "Text."),
            (
                "2026-05-11",
                "<!-- prüfen -->\n\nZehn Jahre später war es still."
            )
        ])
        .len(),
        1
    );
}

#[test]
fn a_jump_needs_the_date_of_the_chapter_right_before() {
    // The text counts from a chapter whose date Writer does not know.
    assert_eq!(
        messages(&[
            ("2026-05-10", "Text."),
            ("", "Text."),
            ("2026-09-10", "Drei Tage später regnete es.")
        ]),
        Vec::<String>::new()
    );
    assert_eq!(
        messages(&[("2026-05-10", "Drei Tage später regnete es.")]),
        Vec::<String>::new()
    );
}

#[test]
fn a_chapter_out_of_order_has_no_second_finding_for_its_jump() {
    let root = series(&[
        ("2026-05-20", "Text."),
        ("2026-05-01", "Drei Tage später regnete es."),
    ]);
    let kinds: Vec<_> = findings(root.path()).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [FindingKind::Chronology]);
}

#[test]
fn chapters_with_the_same_anchor_are_the_same_time() {
    assert_eq!(
        messages(&[
            ("Band 1", "Text."),
            ("Band 1", "Hundert Jahre später regnete es.")
        ]),
        Vec::<String>::new()
    );
}

#[test]
fn books_are_not_compared_with_each_other() {
    let root = series(&[("2026-05-20", "Text.")]);
    write(
        root.path(),
        "baende/02-zweiter/band.yml",
        "band: 2\ntitel: Zweiter\nerzaehlzeit:\n  beginn: 1990\n",
    );
    write(
        root.path(),
        "baende/02-zweiter/manuskript/01-kapitel.md",
        &chapter("1990-05", "Drei Tage später regnete es."),
    );
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn units_follow_the_calendar_of_the_series() {
    let root = series(&[
        ("0001-01-01", "Text."),
        ("0001-02-01", "Einen Monat später."),
        ("0001-02-21", "Zwei Wochen später."),
    ]);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nkalender: almanach/zeit/kalender.md\n",
    );
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\n",
    );
    // Months of 80 days and a week of ten.
    let days: Vec<String> = (1..=10).map(|n| format!("    - name: Tag{n}\n")).collect();
    write(
        root.path(),
        "almanach/zeit/kalender.md",
        &format!(
            "---\nname: Lang\nmonate:\n  - {{ name: Eins, tage: 80 }}\n  - {{ name: Zwei, tage: 80 }}\nwoche:\n  tage:\n{}  anker: {{ datum: 0001-01-01, tag: Tag1 }}\n---\n",
            days.concat()
        ),
    );
    let folder = load_series(root.path()).expect("series");
    assert!(folder.calendar.is_some(), "{:?}", folder.messages);
    assert_eq!(check_time(&folder), Vec::new());
}

#[test]
fn leap_days_and_days_of_no_month_leave_room() {
    let root = series(&[
        ("0004-01-01", "Text."),
        ("0005-01-01", "Elf Monate später."),
    ]);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nkalender: almanach/zeit/kalender.md\n",
    );
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\n",
    );
    let months: String = (1..=12)
        .map(|n| format!("  - {{ name: Monat{n}, tage: 30 }}\n"))
        .collect();
    write(
        root.path(),
        "almanach/zeit/kalender.md",
        &format!(
            "---\nname: Gleich\nmonate:\n{months}schaltregel:\n  tag_am_ende_von_monat: 12\n  teilbar:\n    - {{ durch: 4, schalt: true }}\n---\n"
        ),
    );
    let folder = load_series(root.path()).expect("series");
    let calendar = folder.calendar.as_ref().expect("calendar");
    assert_eq!(calendar.year_length(4), 361);
    assert_eq!(check_time(&folder), Vec::new());
}

#[test]
fn blanks_of_the_text_do_not_reach_the_message() {
    let text = format!("Zehn{}Jahre\nspäter war es still.", "\u{a0}".repeat(5000));
    assert_eq!(
        messages(&[("2026-05-10", "Text."), ("2026-05-11", &text)]),
        ["Der Text sagt „Zehn Jahre später“, zwischen dem vorigen Kapitel und diesem liegt 1 Tag."]
    );
}

#[test]
fn without_a_calendar_there_are_no_findings() {
    let root = series(&[("2026-05-20", "Text."), ("2026-05-10", "Text.")]);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nkalender: almanach/zeit/fehlt.md\n",
    );
    let folder = load_series(root.path()).expect("series");
    assert!(folder.calendar.is_none());
    assert_eq!(check_time(&folder), Vec::new());
}

#[test]
fn a_scope_keeps_the_chapter_before_as_measure() {
    let root = series(&[
        ("2026-05-20", "Text."),
        ("2026-05-10", "Text."),
        ("2026-05-11", "Zehn Monate später."),
    ]);
    let folder = load_series(root.path()).expect("series");
    for (number, kind) in [(2, FindingKind::Chronology), (3, FindingKind::TimeJump)] {
        let scope = ReviewScope::Chapter {
            book: "01-erster".to_owned(),
            file: format!("{number:02}-kapitel.md"),
        };
        let kinds: Vec<_> = check_time_in(&folder, &scope)
            .iter()
            .map(|f| f.kind)
            .collect();
        assert_eq!(kinds, [kind]);
    }
}

#[test]
fn a_check_returns_no_more_than_the_limit() {
    // Alternating: every second chapter plays before the one before it.
    let chapters: Vec<(&str, &str)> = (0..2 * MAX_FINDINGS + 10)
        .map(|n| {
            (
                if n % 2 == 0 {
                    "2026-05-20"
                } else {
                    "2026-05-10"
                },
                "Text.",
            )
        })
        .collect();
    let root = series(&chapters);
    assert_eq!(findings(root.path()).len(), MAX_FINDINGS);
}

#[test]
fn the_findings_stand_in_the_list_with_their_origin() {
    let root = series(&[("2026-05-20", "Text."), ("2026-05-10", "Text.")]);
    let folder = load_series(root.path()).expect("series");
    let origins: Vec<_> = all_findings(&folder)
        .iter()
        .map(|f| f.kind.origin())
        .collect();
    assert_eq!(origins, [Origin::Time]);
}

#[test]
fn the_test_series_has_no_finding() {
    let folder = load_series(&testdaten::reihe_pfad()).expect("series");
    assert_eq!(check_time(&folder), Vec::new());
}
