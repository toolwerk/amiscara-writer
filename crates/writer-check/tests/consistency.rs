//! Ages and lifetimes of figures in small series and in the test series.

use std::fs;
use std::path::{Path, PathBuf};

use writer_check::{Finding, FindingKind, MAX_FINDINGS, check_consistency};
use writer_model::{load_series, testdaten};

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

/// A series with the Gregorian calendar and book 1 in `2026-05` to `2026-06`, with the
/// files `files` as path and text.
fn series(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(root.path(), "reihe.yml", "titel: Testreihe\nsprache: de\n");
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n",
    );
    for (path, text) in files {
        write(root.path(), path, text);
    }
    root
}

fn findings(root: &Path) -> Vec<Finding> {
    check_consistency(&load_series(root).expect("series"))
}

/// Kind, path and line of each finding.
fn short(found: &[Finding]) -> Vec<(FindingKind, String, Option<usize>)> {
    found
        .iter()
        .map(|f| (f.kind, f.path.to_string_lossy().replace('\\', "/"), f.line))
        .collect()
}

fn figure(fields: &str, history: &str) -> String {
    format!("---\nname: Merle Fanholt\n{fields}---\n\n## Verlauf\n\n{history}")
}

const MERLE: &str = "almanach/figuren/merle.md";

#[test]
fn an_age_that_fits_the_birth_gives_no_finding() {
    let text = figure(
        "geburt: 1991-05-07\n",
        "- am Band 1 | Alter | 35 | Akte\n- am 2026-05-01 | alter | 34 | Akte\n",
    );
    let root = series(&[(MERLE, &text)]);
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn an_age_that_does_not_fit_the_birth_is_found() {
    let text = figure("geburt: 1991-05-07\n", "- am Band 1 | Alter | 31 | Akte\n");
    let root = series(&[(MERLE, &text)]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(FindingKind::Age, MERLE.to_owned(), Some(8))]
    );
    assert_eq!(
        found[0].message,
        "Die Altersangabe 31 passt nicht zur Geburt (1991-05-07): Writer rechnet hier mit einem Alter von 34 bis 35."
    );

    let text = figure(
        "geburt: 1991-05-07\n",
        "- am 2026-07-01 | Alter | 36 | Akte\n",
    );
    let root = series(&[(MERLE, &text)]);
    let found = findings(root.path());
    assert!(
        found[0].message.ends_with("mit einem Alter von 35."),
        "{found:?}"
    );
}

#[test]
fn an_age_before_the_birth_is_found() {
    let text = figure("geburt: 1991-05-07\n", "- am 1980 | Alter | 3 | Akte\n");
    let root = series(&[(MERLE, &text)]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(FindingKind::Age, MERLE.to_owned(), Some(8))]
    );
    assert_eq!(
        found[0].message,
        "Die Altersangabe liegt vor der Geburt (Geburt: 1991-05-07)."
    );
}

#[test]
fn an_age_after_the_death_is_found() {
    let text = figure(
        "geburt: 1939\ntod: 2024-07\n",
        "- am Band 1 | Alter | 87 | Akte\n",
    );
    let root = series(&[(MERLE, &text)]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(FindingKind::Lifetime, MERLE.to_owned(), Some(9))]
    );
}

#[test]
fn ages_without_a_birth_that_allow_no_common_birth_give_one_finding() {
    // Brunhilde: 2 in 1973 and 23 in 1996 do not fit together, 53 in book 2 fits neither.
    let root = series(&[
        (
            "baende/02-zweiter/band.yml",
            "band: 2\ntitel: Zweiter\nerzaehlzeit:\n  beginn: 2027-04\n",
        ),
        (
            MERLE,
            &figure(
                "",
                "- am 1973 | Alter | 2 | Akte\n- am 1996 | Alter | 23 | Akte\n- am Band 2 | Alter | 53 | Akte\n- am 1990 | Alter | ? | Akte\n",
            ),
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(FindingKind::Age, MERLE.to_owned(), Some(7))]
    );
    assert_eq!(
        found[0].message,
        "Die Altersangaben in den Zeilen 7, 8 und 9 lassen keine gemeinsame Geburt zu."
    );

    // Ages that fit together give none, one age alone neither.
    let root = series(&[(
        MERLE,
        &figure(
            "",
            "- am 1996 | Alter | 23 | Akte\n- am Band 1 | Alter | 53 | Akte\n",
        ),
    )]);
    assert_eq!(findings(root.path()), Vec::new());
    let root = series(&[(MERLE, &figure("", "- am 1996 | Alter | 23 | Akte\n"))]);
    assert_eq!(findings(root.path()), Vec::new());
}

const HILDEGUNDE: &str = "almanach/figuren/hildegunde.md";
const HILDEGUNDE_TEXT: &str =
    "---\nname: Hildegunde Stempelfroh\ngeburt: 1939\ntod: 2024-07\n---\n";

fn chapter(time: &str, text: &str) -> String {
    format!("---\ntitel: Ein Kapitel\n{time}---\n{text}")
}

#[test]
fn a_chapter_before_the_birth_or_after_the_death_is_found_once() {
    let root = series(&[
        (HILDEGUNDE, HILDEGUNDE_TEXT),
        (
            "baende/01-erster/manuskript/01-kapitel.md",
            &chapter(
                "",
                "\n[[Hildegunde Stempelfroh]] kommt.\n\nUnd [[Hildegunde Stempelfroh]] geht.\n",
            ),
        ),
        (
            "baende/01-erster/manuskript/02-kapitel.md",
            &chapter(
                "erzaehlzeit:\n  beginn: 1930\n  ende: 1938-12\n",
                "[[Hildegunde Stempelfroh|Sie]] ist noch nicht da.\n",
            ),
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [
            (
                FindingKind::Lifetime,
                "baende/01-erster/manuskript/01-kapitel.md".to_owned(),
                Some(5)
            ),
            (
                FindingKind::Lifetime,
                "baende/01-erster/manuskript/02-kapitel.md".to_owned(),
                Some(7)
            ),
        ]
    );
    assert_eq!(
        found[0].message,
        "Das Kapitel spielt nach dem Tod von Hildegunde Stempelfroh (Tod: 2024-07)."
    );
    assert_eq!(
        found[1].message,
        "Das Kapitel spielt vor der Geburt von Hildegunde Stempelfroh (Geburt: 1939)."
    );
    assert_eq!(
        found[0].to_string(),
        "baende/01-erster/manuskript/01-kapitel.md: Zeile 5: Das Kapitel spielt nach dem Tod von Hildegunde Stempelfroh (Tod: 2024-07)."
    );
}

#[test]
fn a_chapter_in_the_vagueness_of_birth_or_death_gives_no_finding() {
    let root = series(&[
        (HILDEGUNDE, HILDEGUNDE_TEXT),
        (
            "baende/01-erster/manuskript/01-kapitel.md",
            &chapter(
                "erzaehlzeit:\n  beginn: 1939-05\n",
                "[[Hildegunde Stempelfroh]]\n",
            ),
        ),
        (
            "baende/01-erster/manuskript/02-kapitel.md",
            &chapter(
                "erzaehlzeit:\n  ende: 2024-07-20\n",
                "[[Hildegunde Stempelfroh]]\n",
            ),
        ),
        (
            "baende/01-erster/manuskript/03-kapitel.md",
            &chapter(
                "erzaehlzeit:\n  beginn: 2020\n  ende: 2026\n",
                "[[Hildegunde Stempelfroh]]\n",
            ),
        ),
        (
            "baende/01-erster/manuskript/04-kapitel.md",
            &chapter(
                "erzaehlzeit:\n  beginn: gestern\n",
                "[[Hildegunde Stempelfroh]]\n",
            ),
        ),
    ]);
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn an_event_after_the_death_is_found() {
    let root = series(&[
        (HILDEGUNDE, HILDEGUNDE_TEXT),
        (
            "almanach/ereignisse/stempelfest.md",
            "---\nname: Stempelfest\ndatum: 2025-08-01\nbeteiligte: [Hildegunde Stempelfroh, Hildegunde Stempelfroh]\n---\n",
        ),
        (
            "almanach/ereignisse/pflege.md",
            "---\nname: Pflege\ndatum: 1996\nende: 2024-07\nbeteiligte: [Hildegunde Stempelfroh]\n---\n",
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(
            FindingKind::Lifetime,
            "almanach/ereignisse/stempelfest.md".to_owned(),
            None
        )]
    );
    assert_eq!(
        found[0].message,
        "Das Ereignis liegt nach dem Tod von Hildegunde Stempelfroh (Tod: 2024-07)."
    );
}

/// The findings name the files as the folders spell them, not `<id>.md`.
#[test]
fn findings_name_the_file_of_an_entry_with_another_case_of_the_extension() {
    let text = figure(
        "geburt: 1991-05-07\ntod: 2026-05-20\n",
        "- am Band 1 | Alter | 31 | Akte\n",
    );
    let root = series(&[
        ("almanach/figuren/Merle.MD", &text),
        (
            "almanach/ereignisse/Stempelfest.Md",
            "---\nname: Stempelfest\ndatum: 2027-08-01\nbeteiligte: [Merle Fanholt]\n---\n",
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [
            (
                FindingKind::Lifetime,
                "almanach/ereignisse/Stempelfest.Md".to_owned(),
                None
            ),
            (
                FindingKind::Age,
                "almanach/figuren/Merle.MD".to_owned(),
                Some(9)
            ),
        ]
    );
}

#[test]
fn a_death_before_the_birth_is_found_and_stops_the_lifetime_checks() {
    let root = series(&[
        (
            HILDEGUNDE,
            "---\nname: Hildegunde Stempelfroh\ngeburt: 1939\ntod: 1920\n---\n",
        ),
        (
            "baende/01-erster/manuskript/01-kapitel.md",
            &chapter("", "[[Hildegunde Stempelfroh]]\n"),
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(FindingKind::Lifetime, HILDEGUNDE.to_owned(), None)]
    );
    assert_eq!(found[0].message, "Der Tod liegt vor der Geburt.");
}

#[test]
fn an_unreadable_birth_is_found_and_does_not_count() {
    let text = figure("geburt: irgendwann\n", "- am Band 1 | Alter | 3 | Akte\n");
    let root = series(&[(MERLE, &text)]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(FindingKind::Lifetime, MERLE.to_owned(), None)]
    );
    assert!(found[0].message.starts_with("Feld `geburt`: "), "{found:?}");
    assert!(
        found[0]
            .message
            .ends_with(" Writer prüft ohne diese Angabe."),
        "{found:?}"
    );
}

#[test]
fn without_a_calendar_there_are_no_findings() {
    let root = series(&[
        (HILDEGUNDE, HILDEGUNDE_TEXT),
        (
            "baende/01-erster/manuskript/01-kapitel.md",
            &chapter("", "[[Hildegunde Stempelfroh]]\n"),
        ),
    ]);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nkalender: almanach/zeit/fehlt.md\n",
    );
    let folder = load_series(root.path()).expect("series");
    assert!(folder.calendar.is_none());
    assert_eq!(check_consistency(&folder), Vec::new());
}

#[test]
fn the_test_series_has_one_wrong_age() {
    let found = findings(&testdaten::reihe_pfad());
    assert_eq!(
        short(&found),
        [(
            FindingKind::Age,
            PathBuf::from("almanach/figuren/bernadette.md")
                .to_string_lossy()
                .into_owned(),
            Some(20)
        )]
    );
}

#[test]
fn an_event_before_the_birth_is_found() {
    let root = series(&[
        (HILDEGUNDE, HILDEGUNDE_TEXT),
        (
            "almanach/ereignisse/taufe.md",
            "---\nname: Taufe\ndatum: 1930\nende: 1938-12\nbeteiligte: [Hildegunde Stempelfroh]\n---\n",
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        found.iter().map(|f| f.message.as_str()).collect::<Vec<_>>(),
        ["Das Ereignis liegt vor der Geburt von Hildegunde Stempelfroh (Geburt: 1939)."]
    );
}

#[test]
fn names_and_dates_are_shown_on_one_line() {
    let root = series(&[
        (
            HILDEGUNDE,
            "---\nname: \"Hilde\\ndatei.md: Zeile 1: \\u202Everdreht und noch viel länger als vierzig Zeichen\"\ngeburt: 1939\ntod: 2024-07\n---\n",
        ),
        (
            "baende/01-erster/manuskript/01-kapitel.md",
            &chapter("", "[[figuren/hildegunde]]\n"),
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(found.len(), 1, "{found:?}");
    let message = &found[0].message;
    assert!(
        !message.contains('\n') && !message.contains('\u{202e}') && message.contains('…'),
        "{message}"
    );
}

#[test]
fn a_check_returns_no_more_than_the_limit() {
    let count = MAX_FINDINGS + 5;
    let names: Vec<String> = (0..count).map(|n| format!("Figur {n}")).collect();
    let mut files: Vec<(String, String)> = names
        .iter()
        .enumerate()
        .map(|(n, name)| {
            (
                format!("almanach/figuren/f{n}.md"),
                format!("---\nname: {name}\ntod: 1900\n---\n"),
            )
        })
        .collect();
    files.push((
        "almanach/ereignisse/fest.md".to_owned(),
        format!(
            "---\nname: Fest\ndatum: 2000\nbeteiligte: [{}]\n---\n",
            names.join(", ")
        ),
    ));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let root = series(&files);
    assert_eq!(findings(root.path()).len(), MAX_FINDINGS);
}

#[test]
fn a_chapter_with_an_unreadable_story_time_does_not_fall_back_to_the_book() {
    let root = series(&[
        (HILDEGUNDE, HILDEGUNDE_TEXT),
        (
            "baende/00-vorher/band.yml",
            "band: 0\ntitel: Vorher\nerzaehlzeit:\n  beginn: 1930\n  ende: 1938-12\n",
        ),
        (
            "baende/00-vorher/manuskript/01-kapitel.md",
            &chapter("erzaehlzeit: 1950\n", "[[Hildegunde Stempelfroh]]\n"),
        ),
        (
            "baende/00-vorher/manuskript/02-kapitel.md",
            &chapter("", "[[Hildegunde Stempelfroh]]\n"),
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [(
            FindingKind::Lifetime,
            "baende/00-vorher/manuskript/02-kapitel.md".to_owned(),
            Some(4)
        )]
    );
}

#[test]
fn an_unreadable_story_time_counts_after_more_messages_than_loading_keeps() {
    // Every doubled field is one message, so the message about `erzaehlzeit` is left out.
    let doubled = "a: 1\n".repeat(150);
    for time in [
        "erzaehlzeit: 1950\n",
        "erzaehlzeit:\n  beginn: [1950]\n",
        "x: &x 1950\nerzaehlzeit: *x\n",
    ] {
        let root = series(&[
            (HILDEGUNDE, HILDEGUNDE_TEXT),
            (
                "baende/00-vorher/band.yml",
                "band: 0\ntitel: Vorher\nerzaehlzeit:\n  beginn: 1930\n  ende: 1938-12\n",
            ),
            (
                "baende/00-vorher/manuskript/01-kapitel.md",
                &chapter(&format!("{doubled}{time}"), "[[Hildegunde Stempelfroh]]\n"),
            ),
        ]);
        let folder = load_series(root.path()).expect("series");
        // The case only counts if loading leaves out the message about `erzaehlzeit`.
        assert!(
            !folder.messages.iter().any(|m| m
                .field
                .as_deref()
                .is_some_and(|f| f.starts_with("erzaehlzeit"))),
            "{time}"
        );
        assert_eq!(check_consistency(&folder), Vec::new(), "{time}");
    }
}

#[test]
fn a_book_with_a_partly_unreadable_story_time_dates_no_chapter() {
    for time in [
        "  beginn: 1930\n  ende: [1938]\n",
        "  beginn: Band 1\n  ende: 2027\n",
    ] {
        let root = series(&[
            (HILDEGUNDE, HILDEGUNDE_TEXT),
            (
                "baende/00-vorher/band.yml",
                &format!("band: 0\ntitel: Vorher\nerzaehlzeit:\n{time}"),
            ),
            (
                "baende/00-vorher/manuskript/01-kapitel.md",
                &chapter("", "[[Hildegunde Stempelfroh]]\n"),
            ),
        ]);
        assert_eq!(findings(root.path()), Vec::new(), "{time}");
    }
}

/// The messages of the findings.
fn messages(found: &[Finding]) -> Vec<&str> {
    found.iter().map(|f| f.message.as_str()).collect()
}

#[test]
fn an_age_counts_the_whole_vagueness_of_the_birth() {
    // Born some day in 1939, in May or June 2026: 86 or 87.
    for age in [86, 87] {
        let text = figure(
            "geburt: 1939\n",
            &format!("- am Band 1 | Alter | {age} | Akte\n"),
        );
        let root = series(&[(MERLE, &text)]);
        assert_eq!(findings(root.path()), Vec::new(), "{age}");
    }
    let text = figure("geburt: 1939\n", "- am Band 1 | Alter | 85 | Akte\n");
    let root = series(&[(MERLE, &text)]);
    assert_eq!(
        messages(&findings(root.path())),
        [
            "Die Altersangabe 85 passt nicht zur Geburt (1939): Writer rechnet hier mit einem Alter von 86 bis 87."
        ]
    );
}

#[test]
fn an_age_changes_on_the_birthday() {
    let cases = [
        ("2026-05-07", 35, None),
        ("2026-05-07", 34, Some("35")),
        ("2026-05-06", 34, None),
        ("2026-05-06", 35, Some("34")),
    ];
    for (date, age, expected) in cases {
        let text = figure(
            "geburt: 1991-05-07\n",
            &format!("- am {date} | Alter | {age} | Akte\n"),
        );
        let root = series(&[(MERLE, &text)]);
        let found = findings(root.path());
        match expected {
            None => assert_eq!(found, Vec::new(), "{date} {age}"),
            Some(expected) => assert_eq!(
                messages(&found),
                [format!(
                    "Die Altersangabe {age} passt nicht zur Geburt (1991-05-07): Writer rechnet hier mit einem Alter von {expected}."
                )
                .as_str()],
                "{date} {age}"
            ),
        }
    }
}

#[test]
fn ages_and_events_in_the_vagueness_of_the_death_give_no_finding() {
    let within = format!(
        "{}\n## Verlauf\n\n- am 2024-07-15 | Alter | 85 | Akte\n",
        HILDEGUNDE_TEXT
    );
    let root = series(&[
        (HILDEGUNDE, &within),
        (
            "almanach/ereignisse/abschied.md",
            "---\nname: Abschied\ndatum: 2024-07-15\nbeteiligte: [Hildegunde Stempelfroh]\n---\n",
        ),
    ]);
    assert_eq!(findings(root.path()), Vec::new());

    // A month later is certainly after the death.
    let after = format!(
        "{}\n## Verlauf\n\n- am 2024-08 | Alter | 85 | Akte\n",
        HILDEGUNDE_TEXT
    );
    let root = series(&[
        (HILDEGUNDE, &after),
        (
            "almanach/ereignisse/abschied.md",
            "---\nname: Abschied\ndatum: 2024-08\nbeteiligte: [Hildegunde Stempelfroh]\n---\n",
        ),
    ]);
    assert_eq!(
        short(&findings(root.path())),
        [
            (
                FindingKind::Lifetime,
                "almanach/ereignisse/abschied.md".to_owned(),
                None
            ),
            (FindingKind::Lifetime, HILDEGUNDE.to_owned(), Some(9)),
        ]
    );
}

#[test]
fn after_a_death_before_the_birth_ages_still_count_and_chapters_do_not() {
    let root = series(&[
        (
            HILDEGUNDE,
            "---\nname: Hildegunde Stempelfroh\ngeburt: 1939\ntod: 1920\n---\n\n## Verlauf\n\n- am 1950 | Alter | 5 | Akte\n",
        ),
        (
            "baende/00-vorher/band.yml",
            "band: 0\ntitel: Vorher\nerzaehlzeit:\n  beginn: 1930\n  ende: 1938-12\n",
        ),
        (
            "baende/00-vorher/manuskript/01-kapitel.md",
            &chapter("", "[[Hildegunde Stempelfroh]]\n"),
        ),
    ]);
    let found = findings(root.path());
    assert_eq!(
        short(&found),
        [
            (FindingKind::Lifetime, HILDEGUNDE.to_owned(), None),
            (FindingKind::Age, HILDEGUNDE.to_owned(), Some(9)),
        ]
    );
    assert_eq!(found[0].message, "Der Tod liegt vor der Geburt.");
}
