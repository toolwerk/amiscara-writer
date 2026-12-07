//! The samples of the spike report `docs/spikes/zustaende-kalender.md` and the calendar of
//! a loaded series.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::testdaten::reihe_pfad;
use writer_model::{
    Anchors, Calendar, DateSpan, Severity, StorySpan, StoryTime, load_series, read_calendar,
};

/// Twelve months of 30 days, five extra days after the last, a week of six days.
const OWN: &str = "---
name: Eigener Kalender
zaehlung: { kuerzel: n.Z., erstes_jahr: 1 }
monate:
  - { name: Eins, tage: 30 }
  - { name: Zwei, tage: 30 }
  - { name: Drei, tage: 30 }
  - { name: Vier, tage: 30 }
  - { name: Fünf, tage: 30 }
  - { name: Sechs, tage: 30 }
  - { name: Sieben, tage: 30 }
  - { name: Acht, tage: 30 }
  - { name: Neun, tage: 30 }
  - { name: Zehn, tage: 30 }
  - { name: Elf, tage: 30 }
  - { name: Zwölf, tage: 30 }
zusatztage:
  - { name: Abschluss, nach_monat: 12, anzahl: 5 }
woche:
  tage: [{ name: A }, { name: B }, { name: C }, { name: D }, { name: E }, { name: F }]
  anker: { datum: 2026-01-01, tag: A }
---
";

/// Story times of the series of the spike (`daten/reihe.md`), by month.
fn books() -> Anchors {
    let time = |start: &str, end: &str| StoryTime {
        start: Some(start.to_owned()),
        end: Some(end.to_owned()),
        ..StoryTime::default()
    };
    Anchors::new([
        ("1".to_owned(), time("2026-05", "2026-06")),
        ("2".to_owned(), time("2027-04", "2027-04")),
        ("3".to_owned(), time("2027-10", "2028-07")),
        ("4".to_owned(), time("2029-01", "2029-01")),
        ("6".to_owned(), time("2030-05", "2030-05")),
    ])
}

fn span(c: &Calendar, text: &str) -> DateSpan {
    c.parse_date(text, &books())
        .unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn age(c: &Calendar, birth: &str, on: &str) -> (i64, i64) {
    c.age_span(&span(c, birth), &span(c, on)).expect("age")
}

/// Age at `on` of someone `years` old at `then`.
fn age_from(c: &Calendar, years: i64, then: &str, on: &str) -> (i64, i64) {
    let birth = c.birth_from_age(years, &span(c, then)).expect("birth");
    c.age_span(&birth, &span(c, on)).expect("age")
}

fn own() -> Calendar {
    let read = read_calendar(OWN);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    read.value.expect("calendar")
}

#[test]
fn ages_of_the_spike() {
    let g = Calendar::gregorian();
    assert_eq!(age(&g, "7. Mai 1991", "Band 1"), (34, 35), "A1");
    assert_eq!(age(&g, "7. Mai 1991", "1. Juni 2026"), (35, 35), "A2");
    assert_eq!(age(&g, "7. Mai 1991", "Band 4"), (37, 37), "A3");
    assert_eq!(age(&g, "7. Mai 1991", "Band 6"), (38, 39), "A4");
    assert_eq!(age(&g, "1989", "Band 2"), (37, 38), "A5");
    assert_eq!(age(&g, "1939", "2024-07"), (84, 85), "A6");
    let finn = g.birth_from_age(24, &span(&g, "Band 2")).expect("birth");
    assert_eq!(
        (g.format(finn.first), g.format(finn.last)),
        ("2. April 2002".to_owned(), "30. April 2003".to_owned()),
        "A7"
    );
    assert_eq!(age_from(&g, 24, "Band 2", "Band 3"), (24, 25), "A7");
    let fafnir = g.birth_from_age(800, &span(&g, "Band 1")).expect("birth");
    assert_eq!(
        (g.format(fafnir.first), g.format(fafnir.last)),
        ("2. Mai 1225".to_owned(), "31. Mai 1226".to_owned()),
        "A8"
    );
    assert_eq!(age_from(&g, 800, "Band 1", "Band 6"), (803, 805), "A8");
    assert_eq!(age_from(&g, 88, "Band 1", "Band 3"), (89, 90), "A9");
}

#[test]
fn ages_in_an_own_calendar() {
    let c = own();
    assert_eq!(age(&c, "7. Fünf 1991", "Band 1"), (34, 35), "A1 R");
    assert_eq!(age(&c, "7. Fünf 1991 n.Z.", "Band 4"), (37, 37), "A3 R");
    assert_eq!(age_from(&c, 800, "Band 1", "Band 6"), (803, 805), "A8 R");
    assert_eq!(c.weekday(span(&c, "2026-01-07").first), Some("A"));
}

#[test]
fn distances_of_the_spike() {
    let g = Calendar::gregorian();
    let distance = |c: &Calendar, a: &str, b: &str| c.distance(&span(c, a), &span(c, b));
    assert_eq!(distance(&g, "Ende Band 1", "Band 2"), (275, 333), "B1");
    assert_eq!(distance(&g, "Ende Band 2", "Band 3"), (154, 213), "B2");
    assert_eq!(distance(&g, "Ende Band 3", "Band 4"), (154, 214), "B3");
    assert_eq!(distance(&g, "Band 1", "Band 6"), (1431, 1491), "B4");
    assert_eq!(
        distance(&own(), "Ende Band 1", "Band 2"),
        (276, 334),
        "B1 R"
    );
    assert_eq!(distance(&g, "Band 2", "Band 2"), (0, 0));
}

#[test]
fn the_test_series_loads_its_calendar_without_a_message() {
    let folder = load_series(&reihe_pfad()).expect("series");
    // Gaps and contradictions in the history and the ambiguous link to Konrad are wanted
    // in the test series.
    let other: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| {
            !m.message.starts_with("Lücke")
                && !m.message.starts_with("Widerspruch:")
                && !m
                    .message
                    .starts_with("Der Verweis [[Konrad von Aktenberg]]")
        })
        .collect();
    assert!(other.is_empty(), "{other:?}");
    let calendar = folder.calendar.as_ref().expect("calendar");
    assert_eq!(calendar.name, "Gregorianisch n.A.");
    // A1 with the story time of the test series.
    let birth = folder.date("7. Mai 1991").expect("birth");
    let on = folder.date("Band 1").expect("Band 1");
    assert_eq!(calendar.age_span(&birth, &on), Ok((34, 35)));
    let gap = calendar.distance(
        &folder.date("Ende Band 1").expect("end"),
        &folder.date("Band 2").expect("Band 2"),
    );
    assert_eq!(gap, (275, 333), "B1");
    assert!(folder.date("Band 3").is_err());
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

fn series(reihe: &str) -> TempDir {
    let dir = TempDir::new().expect("temp folder");
    write(dir.path(), "reihe.yml", reihe);
    dir
}

/// Path, severity, field and message of every message.
fn messages(dir: &TempDir) -> Vec<(String, Severity, Option<String>, String)> {
    load_series(dir.path())
        .expect("series")
        .messages
        .into_iter()
        .map(|m| {
            let path = m.path.to_str().expect("utf-8").replace('\\', "/");
            (path, m.severity, m.field, m.message)
        })
        .collect()
}

#[test]
fn without_kalender_the_gregorian_calendar_applies() {
    let dir = series("titel: R\n");
    let folder = load_series(dir.path()).expect("series");
    assert_eq!(folder.calendar, Some(Calendar::gregorian()));
    assert!(folder.messages.is_empty());
}

#[test]
fn a_missing_calendar_file_is_an_error_and_no_calendar() {
    let dir = series("titel: R\nkalender: almanach/zeit/kalender.md\n");
    let folder = load_series(dir.path()).expect("series");
    assert_eq!(folder.calendar, None);
    let e = folder.date("2026").expect_err("no calendar");
    assert!(e.0.contains("keinen lesbaren Kalender"), "{e}");
    assert_eq!(
        messages(&dir),
        [(
            "almanach/zeit/kalender.md".to_owned(),
            Severity::Error,
            None,
            "Die Kalenderdatei fehlt, Writer rechnet ohne Kalender.".to_owned()
        )]
    );
}

#[test]
fn a_calendar_with_errors_is_no_calendar() {
    let dir = series("titel: R\nkalender: zeit.md\n");
    write(dir.path(), "zeit.md", "---\nname: K\nmonate: []\n---\n");
    let folder = load_series(dir.path()).expect("series");
    assert_eq!(folder.calendar, None);
    let found: Vec<_> = folder
        .messages
        .iter()
        .map(|m| (m.path.to_str().expect("utf-8"), m.severity, m.line))
        .collect();
    assert_eq!(found, [("zeit.md", Severity::Error, Some(3))]);
}

#[test]
fn a_refused_kalender_or_unreadable_reihe_gives_no_calendar() {
    let dir = series("titel: R\nkalender: ../k.md\n");
    let folder = load_series(dir.path()).expect("series");
    assert_eq!(folder.calendar, None);
    assert_eq!(folder.messages.len(), 1, "{:?}", folder.messages);

    let dir = series("titel: [\n");
    let folder = load_series(dir.path()).expect("series");
    assert_eq!(folder.calendar, None);
    assert_eq!(folder.messages.len(), 1, "{:?}", folder.messages);
}

#[test]
fn an_own_calendar_and_story_times_it_cannot_read() {
    let dir = series("titel: R\nkalender: almanach/zeit/kalender.md\n");
    let root = dir.path();
    write(root, "almanach/zeit/kalender.md", OWN);
    write(
        root,
        "baende/01/band.yml",
        "band: 1\ntitel: B\nerzaehlzeit:\n  beginn: 31. Fünf 2026\n  ende: Ende Band 1\n",
    );
    write(
        root,
        "baende/01/manuskript/a.md",
        "---\nerzaehlzeit:\n  beginn: 3. Abschluss 2026\n  ende: Band 1\n---\n",
    );
    write(
        root,
        "baende/02/band.yml",
        "band: 2\ntitel: C\nerzaehlzeit:\n  beginn: Mai 2026\n  ende: \"2027\"\n",
    );
    write(
        root,
        "baende/03/band.yml",
        "band: 3\ntitel: D\nerzaehlzeit:\n  beginn: Ende Band 4\n",
    );
    write(
        root,
        "baende/04/band.yml",
        "band: 4\ntitel: E\nerzaehlzeit:\n  ende: \"2027\"\n",
    );
    let folder = load_series(root).expect("series");
    assert_eq!(
        folder.calendar.as_ref().map(|c| c.name.as_str()),
        Some("Eigener Kalender")
    );
    let found = messages(&dir);
    let fields: Vec<_> = found
        .iter()
        .map(|(p, s, f, _)| (p.as_str(), *s, f.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        fields,
        [
            ("baende/01/band.yml", Severity::Hint, "erzaehlzeit.beginn"),
            ("baende/01/band.yml", Severity::Hint, "erzaehlzeit.ende"),
            (
                "baende/01/manuskript/a.md",
                Severity::Hint,
                "erzaehlzeit.ende"
            ),
            ("baende/02/band.yml", Severity::Hint, "erzaehlzeit.beginn"),
            ("baende/03/band.yml", Severity::Hint, "erzaehlzeit.beginn"),
        ],
        "{found:?}"
    );
    assert!(
        found[0].3.starts_with("Feld `erzaehlzeit.beginn`: "),
        "{}",
        found[0].3
    );
    assert!(
        found[0].3.contains("Den 31. Fünf 2026 n.Z. gibt es nicht"),
        "{}",
        found[0].3
    );
    assert!(found[3].3.contains("`Mai`"), "{}", found[3].3);
    assert!(
        found[4].3.contains("kein `Band <n>` erlaubt"),
        "{}",
        found[4].3
    );
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_to_the_calendar_is_not_followed() {
    use std::os::unix::fs::symlink;

    let outside = TempDir::new().expect("temp folder");
    write(outside.path(), "kalender.md", OWN);
    for (reihe, link, file) in [
        (
            "almanach/zeit/kalender.md",
            "almanach/zeit",
            "almanach/zeit",
        ),
        ("almanach/zeit/kalender.md", "almanach", "almanach"),
        ("zeit/kalender.md", "zeit/kalender.md", "zeit/kalender.md"),
    ] {
        let dir = series(&format!("titel: R\nkalender: {reihe}\n"));
        let target = if file.ends_with(".md") {
            outside.path().join("kalender.md")
        } else {
            outside.path().to_owned()
        };
        let place = dir.path().join(link);
        fs::create_dir_all(place.parent().expect("parent")).expect("folder");
        if link == "almanach" {
            // `almanach/zeit/kalender.md` behind the link.
            write(outside.path(), "zeit/kalender.md", OWN);
        }
        symlink(&target, &place).expect("link");
        let folder = load_series(dir.path()).expect("series");
        assert_eq!(folder.calendar, None, "{link}");
        let errors: Vec<_> = messages(&dir)
            .into_iter()
            .filter(|m| m.1 == Severity::Error)
            .collect();
        assert_eq!(
            errors,
            [(
                file.to_owned(),
                Severity::Error,
                None,
                "Verknüpfung, Writer folgt ihr nicht.".to_owned()
            )],
            "{link}"
        );
    }
}

#[test]
fn a_file_on_the_way_to_the_calendar_means_it_is_missing() {
    let dir = series("titel: R\nkalender: zeit/kalender.md\n");
    write(dir.path(), "zeit", "keine Ordner\n");
    assert_eq!(load_series(dir.path()).expect("series").calendar, None);
    let found = messages(&dir);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "zeit/kalender.md");
    assert!(found[0].3.contains("fehlt"), "{}", found[0].3);
}

#[test]
fn the_story_time_of_a_book_or_chapter_is_a_span_missing_or_unreadable() {
    let dir = series("titel: R\n");
    let root = dir.path();
    write(
        root,
        "baende/01/band.yml",
        "band: 1\ntitel: B\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n",
    );
    write(root, "baende/02/band.yml", "band: 2\ntitel: C\n");
    write(
        root,
        "baende/03/band.yml",
        "band: 3\ntitel: D\nerzaehlzeit:\n  beginn: Band 1\n",
    );
    let chapters = [
        ("", "missing"),
        ("erzaehlzeit:\n", "missing"),
        ("erzaehlzeit: {}\n", "missing"),
        ("erzaehlzeit:\n  beginn: \"\"\n", "missing"),
        ("erzaehlzeit:\n  beginn: 2026-05-02\n", "span"),
        ("erzaehlzeit:\n  ende: Band 1\n", "span"),
        ("erzaehlzeit:\n  beginn: 2026\n  ende: 2027\n", "span"),
        ("erzaehlzeit: 1950\n", "unreadable"),
        ("erzaehlzeit: [1950]\n", "unreadable"),
        (
            "erzaehlzeit:\n  beginn: 2026\n  ende: [2027]\n",
            "unreadable",
        ),
        (
            "erzaehlzeit:\n  beginn: gestern\n  ende: 2027\n",
            "unreadable",
        ),
        ("erzaehlzeit:\n  beginn: 2027\n  ende: 2026\n", "unreadable"),
        ("a: &a 2026\nerzaehlzeit:\n  beginn: *a\n", "unreadable"),
        ("erzaehlzeit: beginn: 1950\n", "unreadable"),
        ("erzaehlzeit:\n  [a]: 1950\n", "unreadable"),
        ("erzaehlzeit:\n  beginn: 1950: x\n", "unreadable"),
        ("randnotiz: a: b\n", "missing"),
        // Of two equal fields the first counts, also if it is empty.
        ("erzaehlzeit:\n  beginn:\n  beginn: 2026\n", "missing"),
        ("erzaehlzeit:\nerzaehlzeit:\n  beginn: 2026\n", "missing"),
        (
            "erzaehlzeit:\n  beginn: 2026-05-02\n  beginn: 2027\n",
            "span",
        ),
    ];
    for (index, (time, _)) in chapters.iter().enumerate() {
        write(
            root,
            &format!("baende/01/manuskript/{index:02}.md"),
            &format!("---\n{time}---\n"),
        );
    }
    let folder = load_series(root).expect("series");
    let anchors = folder.anchors();
    let kind = |time: &StorySpan| match time {
        StorySpan::Missing => "missing",
        StorySpan::Unreadable => "unreadable",
        StorySpan::Span(_) => "span",
    };
    let books: Vec<_> = folder
        .books
        .iter()
        .map(|b| kind(&folder.book_story_span(b, &anchors)))
        .collect();
    assert_eq!(books, ["span", "missing", "unreadable"]);
    for (chapter, (time, expected)) in folder.books[0].chapters.iter().zip(chapters) {
        let found = folder.chapter_story_span(chapter, &anchors);
        assert_eq!(kind(&found), expected, "{time:?}");
    }
    assert_eq!(folder.books[0].chapters.len(), chapters.len());
    let doubled = folder.books[0].chapters.last().expect("chapter");
    assert_eq!(
        folder.chapter_story_span(doubled, &anchors),
        StorySpan::Span(folder.date("2026-05-02").expect("date"))
    );
    let StorySpan::Span(whole) = folder.book_story_span(&folder.books[0], &anchors) else {
        panic!("no span");
    };
    let may = folder.date("2026-05").expect("date");
    let june = folder.date("2026-06").expect("date");
    assert_eq!((whole.first, whole.last), (may.first, june.last));
}

#[test]
fn a_book_with_an_unreadable_story_time_dates_nothing_with_its_readable_half() {
    for time in [
        "  beginn: 2026\n  ende: [2027]\n",
        "  beginn: 2026\n  ende: gestern\n",
        "  beginn: 2026\n  ende: Band 2\n",
        "  beginn: 2027\n  ende: 2026\n",
        "  [a]: 1\n  beginn: 2026\n",
    ] {
        let dir = series("titel: R\n");
        write(
            dir.path(),
            "baende/01/band.yml",
            &format!("band: 1\ntitel: B\nerzaehlzeit:\n{time}"),
        );
        let folder = load_series(dir.path()).expect("series");
        let error = folder.date("Band 1").expect_err(time);
        assert!(error.0.contains("nicht lesbar"), "{time}: {}", error.0);
    }
}
