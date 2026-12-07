use super::{Anchors, Calendar, Day, LAST_YEAR, Precision, read_calendar};
use crate::book::StoryTime;
use crate::diagnostic::{Diagnostic, Severity};

/// Twelve months of 30 days, five extra days after the last, a week of six days, no leap
/// years.
const SIX: &str = "---
name: Sechstagekalender
zaehlung: { kuerzel: n.Z., erstes_jahr: 1 }
monate:
  - { name: Eismond, tage: 30 }
  - { name: Taumond, tage: 30 }
  - { name: Saatmond, tage: 30 }
  - { name: Keimmond, tage: 30 }
  - { name: Blütmond, tage: 30 }
  - { name: Heumond, tage: 30 }
  - { name: Erntemond, tage: 30 }
  - { name: Ährenmond, tage: 30 }
  - { name: Weinmond, tage: 30 }
  - { name: Nebelmond, tage: 30 }
  - { name: Reifmond, tage: 30 }
  - { name: Dunkelmond, tage: 30 }
zusatztage:
  - { name: Tage der Wende, nach_monat: 12, anzahl: 5 }
woche:
  tage:
    - { name: Erstag, auch: [Montag] }
    - { name: Zweitag }
    - { name: Drittag }
    - { name: Viertag }
    - { name: Fünftag }
    - { name: Ruhetag, auch: [Sonntag] }
  anker: { datum: 2026-01-01, tag: Montag }
feiertage:
  - { name: Wendfest, monat: 12, tag: letzter, dauer: 3 }
  - { name: Saatfest, monat: 3, wochentag: Ruhetag, nummer: 2 }
  - { name: Letzter Ruhetag, monat: 1, wochentag: Sonntag, nummer: letzter }
  - name: Lichtfest
    daten: [2026-03-04, 4. Saatmond 2027]
---
Text.
";

fn six() -> Calendar {
    let read = read_calendar(SIX);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    read.value.expect("calendar")
}

fn date(c: &Calendar, text: &str) -> i64 {
    let span = c.parse_date(text, &Anchors::default()).expect(text);
    assert!(span.is_exact(), "{text}");
    span.first
}

/// The calendar `body` as front matter, with only its messages.
fn messages(body: &str) -> Vec<Diagnostic> {
    let read = read_calendar(&format!("---\n{body}---\n"));
    if read.has_errors() {
        assert!(read.value.is_none(), "{body}");
    }
    read.diagnostics
}

/// The one error about `body`, as line, field and message.
fn one_error(body: &str) -> (usize, String, String) {
    let d = messages(body);
    let errors: Vec<_> = d.iter().filter(|x| x.severity == Severity::Error).collect();
    assert_eq!(errors.len(), 1, "{body}\n{d:?}");
    (
        // The line in `body`, behind the opening `---`.
        errors[0].line - 1,
        errors[0].field.clone().unwrap_or_default(),
        errors[0].message.clone(),
    )
}

const MONTHS: &str =
    "name: K\nmonate:\n  - { name: Eins, tage: 30 }\n  - { name: Zwei, tage: 30 }\n";

#[test]
fn gregorian_leap_years_and_weekdays() {
    let g = Calendar::gregorian();
    assert!(!g.is_leap_year(1900));
    assert!(g.is_leap_year(2000));
    assert!(g.is_leap_year(2024));
    assert!(!g.is_leap_year(2027));
    assert_eq!(g.year_length(2024), 366);
    assert_eq!(g.year_length(1900), 365);
    assert_eq!(g.weekday(date(&g, "2026-01-01")), Some("Donnerstag"));
    assert_eq!(g.weekday(date(&g, "2000-02-29")), Some("Dienstag"));
    assert_eq!(g.weekday(date(&g, "7. Mai 1991")), Some("Dienstag"));
    assert_eq!(g.weekday(date(&g, "1. Januar 1")), Some("Montag"));
    assert_eq!(g.weekday(-1), None);
    assert!(g.holidays(2026).expect("year").is_empty());
    assert_eq!(g.abbreviation, "");
    assert_eq!(g.first_year(), 1);
}

#[test]
fn day_numbers_go_both_ways_up_to_the_last_year() {
    for c in [Calendar::gregorian(), six()] {
        for text in [
            "0001-01-01",
            "1-12-30",
            "4-02-28",
            "400-12-30",
            "1991-05-07",
            "2000-02-28",
            "2026-12-30",
            "99999-01-01",
            "999999-12-30",
            "1000000-01-01",
            "1000000-12-30",
        ] {
            let n = date(&c, text);
            let day = c.day(n).expect(text);
            assert_eq!(c.day_number(day), Ok(n), "{text}");
            assert_eq!(c.day(n + 1).map(|d| d.year >= day.year), Ok(true));
        }
        let last = c.parse_date("1000000", &Anchors::default()).expect("year");
        assert_eq!(c.day(last.last).map(|d| d.year), Ok(LAST_YEAR));
        assert!(c.day(last.last + 1).is_err());
        assert!(c.day(-1).is_err());
        assert!(c.day(i64::MAX).is_err());
    }
    let g = Calendar::gregorian();
    // 1. Januar 2001 is day 730 485 since 1. Januar 1 (146 097 days per 400 years).
    assert_eq!(date(&g, "2001-01-01"), 5 * 146_097);
    assert_eq!(
        g.day(date(&g, "2024-02-29")),
        Ok(Day {
            year: 2024,
            section: 1,
            day: 29
        })
    );
}

#[test]
fn forms_of_a_date() {
    let g = Calendar::gregorian();
    let span = |text: &str| g.parse_date(text, &Anchors::default()).expect(text);
    let show = |text: &str| {
        let s = span(text);
        format!("{} bis {}", g.format(s.first), g.format(s.last))
    };
    assert_eq!(show("1989"), "1. Januar 1989 bis 31. Dezember 1989");
    assert_eq!(show("2024-02"), "1. Februar 2024 bis 29. Februar 2024");
    assert_eq!(show("Mai 1991"), "1. Mai 1991 bis 31. Mai 1991");
    assert_eq!(show("mai 1991"), "1. Mai 1991 bis 31. Mai 1991");
    assert_eq!(show(" 7. Mai 1991 "), "7. Mai 1991 bis 7. Mai 1991");
    assert_eq!(show("um 1984"), "1. Januar 1983 bis 31. Dezember 1985");
    assert_eq!(show("um 2026-08"), "1. Juli 2026 bis 30. September 2026");
    assert_eq!(
        show("um Januar 2026"),
        "1. Dezember 2025 bis 28. Februar 2026"
    );
    assert_eq!(
        show("um 2026-01-01"),
        "31. Dezember 2025 bis 2. Januar 2026"
    );
    assert_eq!(show("um 1"), "1. Januar 1 bis 31. Dezember 2");
    assert_eq!(show("um 1-01-01"), "1. Januar 1 bis 2. Januar 1");
    assert_eq!(
        show("um 1000000"),
        "1. Januar 999999 bis 31. Dezember 1000000"
    );
    assert_eq!(span("1989").precision, Precision::Year);
    assert_eq!(span("1989-03").precision, Precision::Month);
    assert_eq!(span("um 1989-03-02").precision, Precision::Day);
    assert!(span("um 1989").about);
    assert!(!span("1989").about);
}

#[test]
fn extra_days_and_abbreviation() {
    let c = six();
    let span = |text: &str| c.parse_date(text, &Anchors::default()).expect(text);
    assert_eq!(
        c.format(date(&c, "3. Tage der Wende 2026")),
        "3. Tage der Wende 2026 n.Z."
    );
    assert_eq!(date(&c, "7. Blütmond 1991 n.Z."), date(&c, "1991-05-07"));
    assert_eq!(span("1991 n.Z."), span("1991"));
    assert_eq!(c.year_length(2026), 365);
    let block = span("Tage der Wende 2026");
    assert_eq!(block.last - block.first, 4);
    // `um` with a month: the extra days between count with it.
    let about = span("um Dunkelmond 2026");
    assert_eq!(c.format(about.first), "1. Reifmond 2026 n.Z.");
    assert_eq!(c.format(about.last), "30. Eismond 2027 n.Z.");
    let about = span("um Eismond 2027");
    assert_eq!(c.format(about.first), "1. Dunkelmond 2026 n.Z.");
    assert!(c.parse_date("1991 n.A.", &Anchors::default()).is_err());
    assert!(
        c.parse_date("31. Blütmond 1991", &Anchors::default())
            .is_err()
    );
}

#[test]
fn wrong_dates_give_a_reason() {
    let g = Calendar::gregorian();
    for (text, part) in [
        ("", "leer"),
        ("   ", "leer"),
        ("um ", "Unbekannte Form"),
        ("2027-02-29", "gibt es nicht"),
        ("31. April 2027", "gibt es nicht"),
        ("0", "vor dem ersten Jahr"),
        ("0-01-01", "vor dem ersten Jahr"),
        ("1000001", "nach 1000000"),
        ("9999999999999999999999", "zu groß"),
        ("2026-01-4294967297", "zu groß"),
        ("4294967297. Mai 2026", "zu groß"),
        ("2026-13", "Einen Monat 13"),
        ("2026-00", "Einen Monat 0"),
        ("2026-1-2-3", "Unbekannte Form"),
        ("2026--01", "Unbekannte Form"),
        ("-5", "Unbekannte Form"),
        ("Brumaire 2027", "Brumaire"),
        ("Mai", "Unbekannte Form"),
        ("7. 2026", "Unbekannte Form"),
        ("Mitte 2026", "Mitte"),
        ("um Band 1", "`um` geht nicht"),
        ("Band 1", "gibt es nicht"),
        ("Band ", "Es fehlt die Nummer"),
        ("Ende Band", "Es fehlt die Nummer"),
        ("Ende 1991", "`Ende`"),
        ("um Ende Band 1", "`um` geht nicht"),
        ("Ende Band 9", "gibt es nicht"),
    ] {
        let e = g
            .parse_date(text, &Anchors::default())
            .expect_err(text)
            .to_string();
        assert!(e.contains(part), "{text:?}: {e}");
    }
}

#[test]
fn books_are_anchors() {
    let g = Calendar::gregorian();
    let time = |start: Option<&str>, end: Option<&str>| StoryTime {
        start: start.map(str::to_owned),
        end: end.map(str::to_owned),
        ..StoryTime::default()
    };
    let anchors = Anchors::new([
        ("1".to_owned(), time(Some("2026-05"), Some("2026-06"))),
        (" 2 ".to_owned(), time(Some("2027-04"), None)),
        ("3".to_owned(), time(Some("Band 1"), Some("April"))),
        ("1".to_owned(), time(Some("1900"), None)),
    ]);
    let start = g.parse_date("Band 1", &anchors).expect("start");
    assert_eq!(g.format(start.first), "1. Mai 2026");
    assert_eq!(start.anchor.as_deref(), Some("Band 1"));
    let end = g.parse_date("Ende Band 1", &anchors).expect("end");
    assert_eq!(g.format(end.last), "30. Juni 2026");
    assert_eq!(end.anchor.as_deref(), Some("Ende Band 1"));
    assert_eq!(
        g.distance(&end, &g.parse_date("Band 2", &anchors).expect("2")),
        (275, 333)
    );
    assert_eq!(
        g.distance(&start, &g.parse_date("Band 1", &anchors).expect("1")),
        (0, 0)
    );
    for (text, part) in [
        ("Ende Band 2", "keine `erzaehlzeit.ende`"),
        ("Band 3", "nicht lesbar"),
        ("Ende Band 3", "Unbekannte Form"),
        ("Band 4", "`band: 4` gibt es nicht"),
    ] {
        let e = g.parse_date(text, &anchors).expect_err(text).0;
        assert!(e.contains(part), "{text}: {e}");
    }
}

#[test]
fn age_on_a_leap_day_birthday_rises_the_day_after() {
    let g = Calendar::gregorian();
    let birth = date(&g, "2000-02-29");
    assert_eq!(g.age(birth, date(&g, "2001-02-28")), Ok(0));
    assert_eq!(g.age(birth, date(&g, "2001-03-01")), Ok(1));
    assert_eq!(g.age(birth, date(&g, "2004-02-28")), Ok(3));
    assert_eq!(g.age(birth, date(&g, "2004-02-29")), Ok(4));
    assert_eq!(g.age(birth, birth), Ok(0));
    assert!(g.age(birth, birth - 1).is_err());
}

#[test]
fn ages_spans_and_births() {
    let g = Calendar::gregorian();
    let span = |text: &str| g.parse_date(text, &Anchors::default()).expect(text);
    assert_eq!(g.age_span(&span("1989"), &span("1989")), Ok((0, 0)));
    assert_eq!(g.age_span(&span("1989"), &span("1990")), Ok((0, 1)));
    assert!(g.age_span(&span("1989"), &span("1988")).is_err());
    let birth = g.birth_from_age(24, &span("April 2027")).expect("birth");
    assert_eq!(birth.precision, Precision::Span);
    assert_eq!(
        (g.format(birth.first), g.format(birth.last)),
        ("2. April 2002".to_owned(), "30. April 2003".to_owned())
    );
    assert!(g.birth_from_age(-1, &span("2026")).is_err());
    assert!(g.birth_from_age(i64::MAX, &span("2026")).is_err());
    assert!(g.birth_from_age(2026, &span("2026")).is_err());
    // Only the latest possible birth must lie in the calendar.
    let birth = g.birth_from_age(10, &span("11-01-02")).expect("birth");
    assert_eq!(
        (g.format(birth.first), g.format(birth.last)),
        ("1. Januar 1".to_owned(), "2. Januar 1".to_owned())
    );
    // A leap day back in a year without it is the last day of the month.
    let birth = g.birth_from_age(1, &span("2024-02-29")).expect("birth");
    assert_eq!(g.format(birth.last), "28. Februar 2023");
}

#[test]
fn every_kind_of_holiday() {
    let c = six();
    let shown = |year: i64| -> Vec<(String, String, String)> {
        c.holidays(year)
            .expect("year")
            .into_iter()
            .map(|h| (h.name, c.format(h.first), c.format(h.last)))
            .collect()
    };
    let h =
        |name: &str, first: &str, last: &str| (name.to_owned(), first.to_owned(), last.to_owned());
    // 1. Saatmond 2026 is day 60 after the anchor, a Erstag; the 2nd Ruhetag is the 12th.
    assert_eq!(c.weekday(date(&c, "1. Saatmond 2026")), Some("Erstag"));
    assert_eq!(
        shown(2026),
        vec![
            h(
                "Wendfest",
                "30. Dunkelmond 2026 n.Z.",
                "2. Tage der Wende 2026 n.Z."
            ),
            h(
                "Saatfest",
                "12. Saatmond 2026 n.Z.",
                "12. Saatmond 2026 n.Z."
            ),
            h(
                "Letzter Ruhetag",
                "30. Eismond 2026 n.Z.",
                "30. Eismond 2026 n.Z."
            ),
            h(
                "Lichtfest",
                "4. Saatmond 2026 n.Z.",
                "4. Saatmond 2026 n.Z."
            ),
        ]
    );
    // `daten` holds a day of 2027 but none of 2028.
    let names: Vec<_> = shown(2027).into_iter().map(|x| x.0).collect();
    assert_eq!(
        names,
        ["Wendfest", "Saatfest", "Letzter Ruhetag", "Lichtfest"]
    );
    assert!(shown(2028).iter().all(|x| x.0 != "Lichtfest"));
    assert!(c.holidays(0).is_err());
    assert!(c.holidays(LAST_YEAR + 1).is_err());

    let g = read_calendar(&format!(
        "---\n{}feiertage:\n  - {{ name: Schalttag, monat: 2, tag: 29 }}\n  - {{ name: Steuertag, monat: 2, tag: letzter }}\n  - {{ name: Fünfter Montag, monat: 2, wochentag: Montag, nummer: 5 }}\n---\n",
        include_str!("gregorian.md")
            .trim_start_matches("---\n")
            .split("---")
            .next()
            .expect("fields")
    ))
    .value
    .expect("calendar");
    let names = |year| -> Vec<String> {
        g.holidays(year)
            .expect("year")
            .into_iter()
            .map(|x| format!("{} {}", x.name, g.format(x.first)))
            .collect()
    };
    assert_eq!(
        names(2028),
        ["Schalttag 29. Februar 2028", "Steuertag 29. Februar 2028"]
    );
    assert_eq!(names(2027), ["Steuertag 28. Februar 2027"]);
    // Only a February of 29 days that starts on a Monday has a fifth one.
    assert_eq!(
        names(2016),
        [
            "Schalttag 29. Februar 2016",
            "Steuertag 29. Februar 2016",
            "Fünfter Montag 29. Februar 2016"
        ]
    );
}

#[test]
fn the_calendar_of_the_test_series_reads() {
    let text =
        std::fs::read_to_string(crate::testdaten::reihe_pfad().join("almanach/zeit/kalender.md"))
            .expect("calendar");
    let read = read_calendar(&text);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    let c = read.value.expect("calendar");
    assert_eq!(c.name, "Gregorianisch n.A.");
    assert_eq!(c.abbreviation, "n.A.");
    let g = Calendar::gregorian();
    for text in ["2026-01-01", "1991-05-07", "2024-02-29"] {
        assert_eq!(date(&c, text), date(&g, text));
        assert_eq!(c.weekday(date(&c, text)), g.weekday(date(&g, text)));
    }
    let names: Vec<_> = c
        .holidays(2028)
        .expect("year")
        .into_iter()
        .map(|h| format!("{} {}", h.name, c.format(h.first)))
        .collect();
    assert_eq!(names[0], "Steuertag 29. Februar 2028 n.A.");
    assert_eq!(names.len(), 6);
}

#[test]
fn without_week_there_is_no_weekday() {
    let read = read_calendar(&format!("---\n{MONTHS}---\n"));
    let c = read.value.expect("calendar");
    assert_eq!(c.weekday(0), None);
    assert_eq!(c.year_length(5), 60);
    assert!(!c.is_leap_year(4));
    assert_eq!(c.abbreviation, "");
}

#[test]
fn errors_name_line_and_field() {
    for (body, line, field, part) in [
        (
            "monate:\n  - { name: A, tage: 1 }\n",
            1,
            "name",
            "Pflichtfeld",
        ),
        ("name: K\n", 1, "monate", "Pflichtfeld"),
        ("name: K\nmonate: []\n", 2, "monate", "Mindestens ein Monat"),
        ("name: K\nmonate: Mai\n", 2, "monate", "Eine Liste"),
        ("name: K\nmonate:\n  - Mai\n", 3, "monate[0]", "Felder"),
        (
            "name: K\nmonate:\n  - { name: Mai }\n",
            3,
            "monate[0].tage",
            "Pflichtfeld",
        ),
        (
            "name: K\nmonate:\n  - { name: Mai, tage: 0 }\n",
            3,
            "monate[0].tage",
            "1 bis 100000",
        ),
        (
            "name: K\nmonate:\n  - { name: Mai, tage: 100001 }\n",
            3,
            "monate[0].tage",
            "1 bis 100000",
        ),
        (
            "name: K\nmonate:\n  - { tage: 3 }\n",
            3,
            "monate[0].name",
            "Pflichtfeld",
        ),
        (
            &format!("{MONTHS}zaehlung: {{ erstes_jahr: 0 }}\n"),
            5,
            "zaehlung.erstes_jahr",
            "1 bis 1000000",
        ),
        (
            &format!("{MONTHS}zaehlung: {{ erstes_jahr: 1000001 }}\n"),
            5,
            "zaehlung.erstes_jahr",
            "1 bis 1000000",
        ),
        (
            &format!("{MONTHS}zusatztage:\n  - {{ name: X, nach_monat: 3, anzahl: 1 }}\n"),
            6,
            "zusatztage[0].nach_monat",
            "1 bis 2",
        ),
        (
            &format!("{MONTHS}zusatztage:\n  - {{ name: X, nach_monat: 1, anzahl: 0 }}\n"),
            6,
            "zusatztage[0].anzahl",
            "1 bis 100000",
        ),
        (
            &format!(
                "{MONTHS}schaltregel:\n  teilbar: [{{ durch: 4, schalt: true }}]\n  tag_am_ende_von_monat: 3\n"
            ),
            7,
            "schaltregel.tag_am_ende_von_monat",
            "1 bis 2",
        ),
        (
            &format!(
                "{MONTHS}schaltregel:\n  teilbar: [{{ durch: 0, schalt: true }}]\n  tag_am_ende_von_monat: 1\n"
            ),
            6,
            "schaltregel.teilbar[0].durch",
            "1 bis 10000",
        ),
        (
            &format!(
                "{MONTHS}schaltregel:\n  teilbar: [{{ durch: 4 }}]\n  tag_am_ende_von_monat: 1\n"
            ),
            6,
            "schaltregel.teilbar[0].schalt",
            "Pflichtfeld",
        ),
        (
            &format!(
                "{MONTHS}schaltregel:\n  teilbar:\n    - {{ durch: 9973, schalt: true }}\n    - {{ durch: 2, schalt: false }}\n  tag_am_ende_von_monat: 1\n"
            ),
            6,
            "schaltregel.teilbar",
            "kleinste gemeinsame Vielfache",
        ),
        (
            &format!("{MONTHS}woche:\n  tage: []\n  anker: {{ datum: 1-01-01, tag: A }}\n"),
            6,
            "woche.tage",
            "Mindestens einen Wochentag",
        ),
        (
            &format!("{MONTHS}woche:\n  tage: [{{ name: A }}]\n"),
            // The line of the first field of the table.
            6,
            "woche.anker",
            "Pflichtfeld",
        ),
        (
            &format!(
                "{MONTHS}woche:\n  tage: [{{ name: A }}]\n  anker: {{ datum: 1-03-01, tag: A }}\n"
            ),
            7,
            "woche.anker.datum",
            "Einen Monat 3",
        ),
        (
            &format!(
                "{MONTHS}woche:\n  tage: [{{ name: A }}]\n  anker: {{ datum: 1-02, tag: A }}\n"
            ),
            7,
            "woche.anker.datum",
            "genauer Tag",
        ),
        (
            &format!(
                "{MONTHS}woche:\n  tage: [{{ name: A }}]\n  anker: {{ datum: 1-02-01, tag: B }}\n"
            ),
            7,
            "woche.anker.tag",
            "`B`",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 3, tag: 1 }}\n"),
            6,
            "feiertage[0].monat",
            "1 bis 2",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1, tag: 31 }}\n"),
            6,
            "feiertage[0].tag",
            "1 bis 30 oder `letzter`",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1, tag: erster }}\n"),
            6,
            "feiertage[0].tag",
            "`erster`",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1 }}\n"),
            6,
            "feiertage[0].tag",
            "Pflichtfeld",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1, tag: 1, dauer: 367 }}\n"),
            6,
            "feiertage[0].dauer",
            "1 bis 366",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, tag: 1 }}\n"),
            6,
            "feiertage[0].monat",
            "Pflichtfeld",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ monat: 1, tag: 1 }}\n"),
            6,
            "feiertage[0].name",
            "Pflichtfeld",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1, wochentag: A, nummer: 1 }}\n"),
            6,
            "feiertage[0].wochentag",
            "braucht eine Woche",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1, tag: 1, nummer: 1 }}\n"),
            6,
            "feiertage[0].nummer",
            "genau eine Form",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, monat: 1, daten: [1-01-01] }}\n"),
            6,
            "feiertage[0].monat",
            "genau eine Form",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, daten: [1-01-01, 1-02] }}\n"),
            6,
            "feiertage[0].daten",
            "kein genauer Tag",
        ),
        (
            &format!("{MONTHS}feiertage:\n  - {{ name: F, daten: [1-01-31] }}\n"),
            6,
            "feiertage[0].daten",
            "gibt es nicht",
        ),
    ] {
        let (l, f, m) = one_error(body);
        assert_eq!((l, f.as_str()), (line, field), "{body}: {m}");
        assert!(m.contains(part), "{body}: {m}");
    }
}

#[test]
fn errors_of_weekday_holidays() {
    let week = "woche:\n  tage: [{ name: A }, { name: B }]\n  anker: { datum: 1-01-01, tag: A }\n";
    for (holiday, field, part) in [
        (
            "{ name: F, monat: 1, wochentag: C, nummer: 1 }",
            "feiertage[0].wochentag",
            "`C`",
        ),
        (
            "{ name: F, monat: 1, wochentag: A, nummer: 6 }",
            "feiertage[0].nummer",
            "1 bis 5",
        ),
        (
            "{ name: F, monat: 1, wochentag: A }",
            "feiertage[0].nummer",
            "Pflichtfeld",
        ),
        (
            "{ name: F, monat: 1, wochentag: A, nummer: 1, tag: 2 }",
            "feiertage[0].tag",
            "genau eine Form",
        ),
    ] {
        let (l, f, m) = one_error(&format!("{MONTHS}{week}feiertage:\n  - {holiday}\n"));
        assert_eq!((l, f.as_str()), (9, field), "{holiday}: {m}");
        assert!(m.contains(part), "{holiday}: {m}");
    }
}

#[test]
fn limits_are_errors() {
    let many = |n: usize, item: &str| -> String {
        (0..n).map(|i| item.replace('#', &i.to_string())).collect()
    };
    let months = many(1_001, "  - { name: M#, tage: 1 }\n");
    let (l, f, m) = one_error(&format!("name: K\nmonate:\n{months}"));
    assert_eq!((l, f.as_str()), (2, "monate"), "{m}");
    assert!(m.contains("Höchstens 1000 Monate"), "{m}");
    let (_, _, m) = one_error(&format!(
        "{MONTHS}zusatztage:\n{}",
        many(1_001, "  - { name: Z#, nach_monat: 1, anzahl: 1 }\n")
    ));
    assert!(m.contains("Höchstens 1000 Blöcke"), "{m}");
    let ok = read_calendar(&format!(
        "---\nname: K\nmonate:\n{}---\n",
        many(1_000, "  - { name: M#, tage: 100000 }\n"),
    ));
    let c = ok.value.expect("largest calendar");
    // Every year has 100 000 000 days; the last day of the last year still has a number.
    let last = c.parse_date("1000000", &Anchors::default()).expect("year");
    assert_eq!(last.last, 1_000_000 * 100_000_000 - 1);
    assert_eq!(c.day(last.last).map(|d| d.year), Ok(LAST_YEAR));
}

#[test]
fn unknown_fields_are_hints_and_keep_the_calendar() {
    let read = read_calendar(&format!(
        "---\n{MONTHS}farbe: blau\nzaehlung: {{ kuerzel: x, ab: 3 }}\n---\n"
    ));
    let fields: Vec<_> = read
        .diagnostics
        .iter()
        .map(|d| (d.severity, d.line, d.field.clone().unwrap_or_default()))
        .collect();
    assert_eq!(
        fields,
        [
            (Severity::Hint, 6, "farbe".to_owned()),
            (Severity::Hint, 7, "zaehlung.ab".to_owned())
        ]
    );
    assert_eq!(read.value.expect("calendar").abbreviation, "x");
}

#[test]
fn file_without_front_matter_or_with_bad_yaml() {
    let read = read_calendar("# Kalender\n");
    assert!(read.value.is_none());
    assert_eq!(read.diagnostics.len(), 1);
    assert!(read.diagnostics[0].message.contains("kein Front Matter"));
    let read = read_calendar("---\nname: K\nmonate: [\n---\n");
    assert!(read.value.is_none());
    assert!(read.diagnostics[0].line >= 3, "{:?}", read.diagnostics);
    let read = read_calendar("---\n---\n");
    assert!(read.value.is_none());
    assert!(read.has_errors());
}

#[test]
fn a_leap_day_at_the_end_of_the_year_counts_on_the_first_day_of_the_next() {
    let c = read_calendar(&format!(
        "---\n{MONTHS}schaltregel:\n  teilbar: [{{ durch: 4, schalt: true }}]\n  tag_am_ende_von_monat: 2\n---\n"
    ))
    .value
    .expect("calendar");
    let birth = date(&c, "4-02-31");
    assert_eq!(c.age(birth, date(&c, "5-02-30")), Ok(0));
    assert_eq!(c.age(birth, date(&c, "6-01-01")), Ok(1));
    assert_eq!(c.age(birth, date(&c, "6-02-30")), Ok(1));
    assert_eq!(c.age(birth, date(&c, "8-02-30")), Ok(3));
    assert_eq!(c.age(birth, date(&c, "8-02-31")), Ok(4));
}

#[test]
fn a_count_that_starts_later() {
    let c = read_calendar(&format!(
        "---\n{MONTHS}zaehlung: {{ erstes_jahr: 1000 }}\nschaltregel:\n  teilbar: [{{ durch: 4, schalt: true }}]\n  tag_am_ende_von_monat: 2\n---\n"
    ))
    .value
    .expect("calendar");
    assert_eq!(date(&c, "1000-01-01"), 0);
    assert_eq!(c.day(0).map(|d| d.year), Ok(1000));
    // 1000 is a leap year: 61 days, 1001 to 1003 have 60.
    assert_eq!(date(&c, "1001-01-01"), 61);
    assert_eq!(date(&c, "1004-02-31"), 61 + 3 * 60 + 60);
    for text in [
        "1000-02-31",
        "1003-02-30",
        "1004-01-01",
        "1004-02-31",
        "999999-02-30",
    ] {
        let n = date(&c, text);
        assert_eq!(c.day(n).and_then(|d| c.day_number(d)), Ok(n), "{text}");
    }
    assert!(c.parse_date("1001-02-31", &Anchors::default()).is_err());
    let e = c
        .parse_date("999", &Anchors::default())
        .expect_err("before");
    assert!(e.0.contains("vor dem ersten Jahr der Zählung, 1000"), "{e}");
    assert!(c.day(-1).is_err());
}

#[test]
fn a_holiday_past_the_last_day_ends_on_it() {
    let c = read_calendar(&format!(
        "---\n{MONTHS}feiertage:\n  - {{ name: Wende, monat: 2, tag: letzter, dauer: 3 }}\n---\n"
    ))
    .value
    .expect("calendar");
    let h = c.holidays(LAST_YEAR).expect("year");
    assert_eq!(c.format(h[0].last), "30. Zwei 1000000");
    let h = c.holidays(LAST_YEAR - 1).expect("year");
    assert_eq!(c.format(h[0].last), "2. Eins 1000000");
}
