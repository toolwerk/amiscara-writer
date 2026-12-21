//! Order of the chapters and scenes and jumps in time in small series.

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
    let root = series(&[
        ("2025-12-30", "Text."),
        ("2026-01-02", "Text."),
        ("2026-05-01", "Text."),
    ]);
    for (time, number, written) in [
        ("beginn: 2026-01-01", 1, "ab 2026-01-01"),
        ("ende: 2026-04-30", 3, "bis 2026-04-30"),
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

/// The findings of `chapters` with the calendar whose fields are `calendar`.
fn with_calendar(calendar: &str, chapters: &[(&str, &str)]) -> Vec<Finding> {
    let root = series(chapters);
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
    write(
        root.path(),
        "almanach/zeit/kalender.md",
        &format!("---\nname: Eigener\n{calendar}---\n"),
    );
    let folder = load_series(root.path()).expect("series");
    assert!(folder.calendar.is_some(), "{:?}", folder.messages);
    check_time(&folder)
}

/// `count` months of `days` days each.
fn months(count: usize, days: usize) -> String {
    let months: String = (1..=count)
        .map(|n| format!("  - {{ name: Monat{n}, tage: {days} }}\n"))
        .collect();
    format!("monate:\n{months}")
}

#[test]
fn units_follow_the_calendar_of_the_series() {
    // Two months of 80 days and a week of ten: each jump would be a finding with the
    // lengths everybody knows.
    let days: String = (1..=10).map(|n| format!("    - name: Tag{n}\n")).collect();
    let calendar = format!(
        "{}woche:\n  tage:\n{days}  anker: {{ datum: 0001-01-01, tag: Tag1 }}\n",
        months(2, 80)
    );
    let found = with_calendar(
        &calendar,
        &[
            ("0001-01-01", "Text."),
            ("0001-02-01", "Einen Monat später."),
            ("0001-02-26", "Zwei Wochen später."),
            ("0004-02-26", "Drei Jahre später."),
        ],
    );
    assert_eq!(found, Vec::new());
}

#[test]
fn a_leap_day_leaves_room() {
    let calendar = format!(
        "{}schaltregel:\n  tag_am_ende_von_monat: 12\n  teilbar:\n    - {{ durch: 4, schalt: true }}\n",
        months(12, 30)
    );
    // Twelve months of 361 days in all.
    let found = with_calendar(
        &calendar,
        &[
            ("0004-01-01", "Text."),
            ("0005-01-01", "Elf Monate später."),
        ],
    );
    assert_eq!(found, Vec::new());
}

#[test]
fn days_of_no_month_leave_room() {
    let calendar = format!(
        "{}zusatztage:\n  - {{ name: Zwischentage, nach_monat: 2, anzahl: 5 }}\n",
        months(2, 30)
    );
    // Two months and the five days between them.
    let found = with_calendar(
        &calendar,
        &[
            ("0001-02-01", "Text."),
            ("0002-02-01", "Einen Monat später."),
        ],
    );
    assert_eq!(found, Vec::new());
}

#[test]
fn days_between_never_count_below_zero() {
    assert_eq!(
        messages(&[
            ("2026-05-20", "Text."),
            ("2026-05", "Zehn Monate später war es still.")
        ]),
        [
            "Der Text sagt „Zehn Monate später“, zwischen dem vorigen Kapitel und diesem liegen 0 bis 11 Tage."
        ]
    );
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

/// A chapter text of scenes, each with its date (empty for none) and its text.
fn scenes(scenes: &[(&str, &str)]) -> String {
    let scenes: Vec<String> = scenes
        .iter()
        .map(|(date, text)| {
            if date.is_empty() {
                (*text).to_owned()
            } else {
                format!("<!-- datum: {date} -->\n{text}")
            }
        })
        .collect();
    scenes.join("\n\n---\n\n")
}

/// Chapter, line and message of every finding of `chapters`.
fn told(chapters: &[(&str, &str)]) -> Vec<(usize, Option<usize>, String)> {
    let root = series(chapters);
    findings(root.path())
        .into_iter()
        .map(|f| {
            let chapter = (1..=chapters.len()).find(|&n| f.path == Path::new(&file(n)));
            (chapter.expect("chapter"), f.line, f.message)
        })
        .collect()
}

#[test]
fn a_scene_before_the_last_date_is_found_with_its_line() {
    let text = scenes(&[
        ("2026-05-20", "Eins."),
        ("", "Zwei."),
        ("2026-05-10", "Drei."),
        ("2026-05-12", "Vier."),
    ]);
    // Front matter of three lines without a story time.
    assert_eq!(
        told(&[("", &text)]),
        [(
            1,
            Some(16),
            "Die Szene spielt vor der vorigen Szene mit Datum (2026-05-20).".to_owned()
        )]
    );
    for (first, second) in [("2026-05-20", "2026-05"), ("Band 1", "Band 1")] {
        let text = scenes(&[(first, "Eins."), (second, "Zwei.")]);
        assert_eq!(told(&[("", &text)]), [], "{first}, {second}");
    }
}

#[test]
fn the_order_of_scenes_goes_on_in_the_next_chapter() {
    let first = scenes(&[("2026-05-20", "Eins."), ("2026-05-25", "Zwei.")]);
    let second = scenes(&[("", "Eins."), ("2026-05-22", "Zwei.")]);
    // The chapter between says nothing about its time.
    assert_eq!(
        told(&[("", &first), ("", "Text."), ("", &second)]),
        [(
            3,
            Some(11),
            "Die Szene spielt vor der vorigen Szene mit Datum in 01-kapitel.md (2026-05-25)."
                .to_owned()
        )]
    );
    // A chapter counts as a whole if none of its scenes has a date.
    assert_eq!(
        told(&[("2026-05-24", "Text."), ("", &second)]),
        [(
            2,
            Some(11),
            "Die Szene spielt vor dem vorigen Kapitel 01-kapitel.md (2026-05-24).".to_owned()
        )]
    );
    assert_eq!(
        told(&[("2026-05", &first), ("2026-05-22", "Text.")]),
        [(
            2,
            None,
            "Das Kapitel spielt vor der vorigen Szene mit Datum in 01-kapitel.md (2026-05-25)."
                .to_owned()
        )]
    );
}

#[test]
fn a_chapter_told_too_early_has_one_finding_for_its_order() {
    let text = scenes(&[("2026-05-10", "Drei Tage später."), ("2026-05-08", "Zwei.")]);
    let found = told(&[("2026-06-01", "Text."), ("2026-05", &text)]);
    assert_eq!(
        found,
        [
            (
                2,
                None,
                "Das Kapitel spielt vor dem vorigen Kapitel 01-kapitel.md (2026-06-01).".to_owned()
            ),
            (
                2,
                Some(14),
                "Die Szene spielt vor der vorigen Szene mit Datum (2026-05-10).".to_owned()
            ),
        ]
    );
}

#[test]
fn a_scene_outside_its_chapter_is_found() {
    let text = scenes(&[("2026-05-20", "Eins."), ("2026-06-01", "Zwei.")]);
    assert_eq!(
        told(&[("2026-05\n  ende: 2026-05", &text)]),
        [(
            1,
            Some(15),
            "Die Szene spielt außerhalb der Erzählzeit des Kapitels (2026-05).".to_owned()
        )]
    );
    // Only a start: the chapter may go on.
    assert_eq!(told(&[("2026-05", &text)]), []);
    assert_eq!(
        told(&[("2026-05-21", &text)]),
        [(
            1,
            Some(9),
            "Die Szene spielt außerhalb der Erzählzeit des Kapitels (ab 2026-05-21).".to_owned()
        )]
    );
    // Without a story time of the chapter that of the book counts.
    assert_eq!(
        told(&[("", &scenes(&[("1926-05-20", "Eins.")]))]),
        [(
            1,
            Some(7),
            "Die Szene spielt außerhalb der Erzählzeit des Bandes (2026-01 bis 2027-12)."
                .to_owned()
        )]
    );
}

#[test]
fn a_jump_at_the_start_of_a_scene_must_fit_the_scene_before() {
    let jump = "### Am Kai\n\nZehn Monate später stand sie wieder da.";
    let text = |second: &str| scenes(&[("2026-05-10", "Eins."), (second, jump)]);
    assert_eq!(told(&[("", &text("2027-02-10"))]), []);
    assert_eq!(
        told(&[("", &text("2026-07-10"))]),
        [(
            1,
            Some(15),
            "Der Text sagt „Zehn Monate später“, zwischen der vorigen Szene und dieser liegen 61 Tage."
                .to_owned()
        )]
    );
    // Without a date of the scene or of the one right before it, nobody knows.
    assert_eq!(told(&[("2026-05-10", &text(""))]), []);
    let gap = scenes(&[("2026-05-10", "Eins."), ("", "Zwei."), ("2026-07-10", jump)]);
    assert_eq!(told(&[("2026-05-10", &gap)]), []);
}

#[test]
fn a_jump_at_the_start_of_a_chapter_counts_from_the_last_scene() {
    let days = scenes(&[("2026-05-10", "Eins."), ("2026-05-20", "Zwei.")]);
    let jump = "Drei Tage später regnete es.";
    assert_eq!(told(&[("2026-05-10", &days), ("2026-05-23", jump)]), []);
    let between = |text: &str| told(&[("2026-05-10", &days), ("2026-05-13", text)]);
    // Dates against the order have no second finding.
    assert_eq!(between(jump).len(), 1);
    for (first, second, places) in [
        (
            days.as_str(),
            ("2026-05-30", jump.to_owned()),
            "der vorigen Szene und diesem Kapitel",
        ),
        (
            &days,
            ("", scenes(&[("2026-05-30", jump)])),
            "der vorigen Szene und dieser",
        ),
        (
            "Text.",
            ("", scenes(&[("2026-05-20", jump)])),
            "dem vorigen Kapitel und dieser Szene",
        ),
    ] {
        let found = told(&[("2026-05-10", first), (second.0, &second.1)]);
        assert_eq!(found.len(), 1, "{places}");
        assert_eq!(
            found[0].2,
            format!("Der Text sagt „Drei Tage später“, zwischen {places} liegen 10 Tage.")
        );
    }
    // The last scene before has no date: its chapter lasted longer than the date it has.
    let open = scenes(&[("2026-05-10", "Eins."), ("", "Zwei.")]);
    assert_eq!(told(&[("2026-05-10", &open), ("2026-05-30", jump)]), []);
}

#[test]
fn scenes_without_a_readable_date_have_no_finding() {
    for date in [
        "",
        "noch offen",
        "2026-13-40",
        "2026-05-10; ende: 2026-05-01",
    ] {
        let text = scenes(&[
            ("2026-05-20", "Eins."),
            (date, "Zehn Jahre später."),
            ("2026-05-21", "Drei."),
        ]);
        assert_eq!(told(&[("2026-05-20", &text)]), [], "{date}");
    }
}

#[test]
fn a_byte_order_mark_moves_no_scene() {
    let root = series(&[("", "Text.")]);
    let text = scenes(&[
        ("2026-05-10", "Eins."),
        ("2026-05-11", "Zehn Jahre später."),
    ]);
    write(
        root.path(),
        &file(1),
        &format!("\u{feff}{}", chapter("", &text)),
    );
    let lines: Vec<_> = findings(root.path()).iter().map(|f| f.line).collect();
    assert_eq!(lines, [Some(13)]);
}

#[test]
fn a_file_changed_since_loading_gives_no_wrong_place() {
    let text = scenes(&[
        ("2026-05-10", "Eins."),
        ("2026-05-11", "Zehn Jahre später."),
    ]);
    let root = series(&[("", &text)]);
    let folder = load_series(root.path()).expect("series");
    assert_eq!(check_time(&folder).len(), 1);
    for text in [
        "Neu.\n",
        "Neu und etwas länger als vorher.\n\nZehn Jahre später.",
    ] {
        write(root.path(), &file(1), text);
        assert_eq!(check_time(&folder), Vec::new(), "{text}");
    }
}

#[test]
fn a_scope_keeps_the_scene_before_as_measure() {
    let second = scenes(&[
        ("2026-05-10", "Eins."),
        ("2026-05-11", "Zehn Jahre später."),
    ]);
    let root = series(&[
        (
            "",
            &scenes(&[("2026-05-20", "Eins."), ("2026-05-19", "Zwei.")]),
        ),
        ("", &second),
    ]);
    let folder = load_series(root.path()).expect("series");
    let scope = ReviewScope::Chapter {
        book: "01-erster".to_owned(),
        file: "02-kapitel.md".to_owned(),
    };
    let kinds: Vec<_> = check_time_in(&folder, &scope)
        .iter()
        .map(|f| f.kind)
        .collect();
    assert_eq!(kinds, [FindingKind::Chronology, FindingKind::TimeJump]);
}

#[test]
fn a_jump_behind_a_look_back_may_count_from_before_it() {
    let text = scenes(&[
        ("2026-05-20", "Eins."),
        ("2026-05-01", "Zwei."),
        ("2026-05-21", "Einen Tag später."),
    ]);
    assert_eq!(told(&[("", &text)]).len(), 1);
    let first = scenes(&[("2026-05-20", "Eins."), ("2026-05-01", "Zwei.")]);
    assert_eq!(
        told(&[("", &first), ("2026-05-21", "Einen Tag später.")]).len(),
        1
    );
}

#[test]
fn a_look_back_of_several_scenes_or_a_chapter_leaves_the_present() {
    let back = [
        ("2026-05-20", "Eins."),
        ("2026-05-01", "Zwei."),
        ("2026-05-03", "Zwei Tage später."),
    ];
    for (jump, found) in [
        ("Einen Tag später.", 1),
        ("Zwei Wochen später.", 1),
        ("Zehn Jahre später.", 2),
    ] {
        let mut all = back.to_vec();
        all.push(("2026-05-21", jump));
        assert_eq!(told(&[("", &scenes(&all))]).len(), found, "{jump}");
        assert_eq!(
            told(&[("", &scenes(&back)), ("2026-05-21", jump)]).len(),
            found,
            "{jump}"
        );
        assert_eq!(
            told(&[
                ("2026-05-20", "Text."),
                ("2026-05-03", "Text."),
                ("2026-05-21", jump)
            ])
            .len(),
            found,
            "{jump}"
        );
    }
}

#[test]
fn a_vague_date_does_not_hide_the_present() {
    let text = scenes(&[
        ("2026-05-20", "Eins."),
        ("2026-05", "Zwei."),
        ("2026-05-03", "Drei."),
        ("2026-05-21", "Einen Tag später."),
    ]);
    assert_eq!(told(&[("", &text)]), []);
}

#[test]
fn a_scene_out_of_order_has_no_second_finding_for_its_jump() {
    let text = scenes(&[("2026-05-20", "Eins."), ("2026-05-10", "Drei Tage später.")]);
    let root = series(&[("", &text)]);
    let kinds: Vec<_> = findings(root.path()).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [FindingKind::Chronology]);
}

#[test]
fn a_scene_partly_in_its_chapter_is_no_contradiction() {
    let text = scenes(&[("2026-05", "Eins.")]);
    assert_eq!(told(&[("2026-05-10\n  ende: 2026-05-20", &text)]), []);
}

#[test]
fn a_chapter_is_compared_with_the_one_before_also_behind_a_look_back() {
    let first = scenes(&[("2026-05-20", "Eins."), ("2026-05-01", "Zwei.")]);
    let found = told(&[
        ("2026-05-20\n  ende: 2026-05-20", &first),
        ("2026-05-10", "Text."),
    ]);
    let last = found.last().expect("finding");
    assert_eq!(
        (last.0, last.2.as_str()),
        (
            2,
            "Das Kapitel spielt vor dem vorigen Kapitel 01-kapitel.md (2026-05-20)."
        )
    );
}

#[test]
fn the_findings_of_scenes_have_the_kinds_and_origin_of_time() {
    let text = scenes(&[
        ("2026-05-20", "Eins."),
        ("2026-05-10", "Zwei."),
        ("2026-06-10", "Zehn Jahre später."),
    ]);
    let root = series(&[("2026-05\n  ende: 2026-05", &text)]);
    let folder = load_series(root.path()).expect("series");
    let found = all_findings(&folder);
    let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [
            FindingKind::Chronology,
            FindingKind::StoryFrame,
            FindingKind::TimeJump
        ]
    );
    assert!(found.iter().all(|f| f.kind.origin() == Origin::Time));
}

#[test]
fn a_chapter_start_without_text_does_not_reach_into_the_next_scene() {
    let text = scenes(&[("", "`x`"), ("2026-05-20", "Zehn Tage später.")]);
    assert_eq!(told(&[("2026-05-10", "Text."), ("2026-05-11", &text)]), []);
}

#[test]
fn a_paragraph_without_text_does_not_hide_the_jump_of_its_scene() {
    let jump = "[^1]\n\nZehn Jahre später.\n\n[^1]: Fußnote.";
    let found = told(&[(
        "",
        &scenes(&[
            ("2026-05-10", "Eins."),
            ("2026-05-11", jump),
            ("2026-05-11", "`x`"),
            ("", "Zehn Jahre später."),
        ]),
    )]);
    let lines: Vec<_> = found.iter().map(|f| f.1).collect();
    assert_eq!(lines, [Some(15)]);
}

#[test]
fn scenes_return_no_more_than_the_limit() {
    let many: Vec<(&str, &str)> = (0..2 * MAX_FINDINGS + 10)
        .map(|n| match n % 2 {
            0 => ("2026-05-20", "Zehn Jahre später."),
            _ => ("2026-05-10", "Zehn Jahre später."),
        })
        .collect();
    let root = series(&[("", &scenes(&many))]);
    assert_eq!(findings(root.path()).len(), MAX_FINDINGS);
}

#[test]
fn the_test_series_has_no_finding() {
    let folder = load_series(&testdaten::reihe_pfad()).expect("series");
    assert_eq!(check_time(&folder), Vec::new());
}
