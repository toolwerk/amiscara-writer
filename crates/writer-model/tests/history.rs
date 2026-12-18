//! The history of an entry: the samples S1 to S14 of the spike report
//! `docs/spikes/zustaende-kalender.md` and the messages about unreadable lines.

use writer_model::{
    Anchors, Calendar, EntryKind, EntrySection, HISTORY_SECTION, HistoryKind, HistoryLine,
    HistoryParts, HistoryRow, HistoryRowContent, MAX_HISTORY_LINES, Severity, StoryTime,
    history_line, history_rows, read_calendar, read_entry, read_history, state_at,
};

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
        ("4".to_owned(), time("2029-01", "2029-04")),
        ("6".to_owned(), time("2030-05", "2030-05")),
        ("7".to_owned(), time("2026-05", "2026-08")),
    ])
}

// The figures of the spike (`daten/figuren/a`), the ages written with `am`.

const HILDEGUNDE: &str = "
- ab 1939 | geboren | unbekannt | Figuren.md, Überschrift
- ab 1958 bis 1996 | Beruf | Reichsbescheinigungs-Beamtin | Figuren.md, Beruf
- ab 1973 | Familienstand | geschieden | Figuren.md, Geschieden
- ab 1996 | Status | pensioniert | Figuren.md, Hildegunde
- ab 2024-07 | Status | verstorben | Figuren.md, Status
";

const BRUNHILDE: &str = "
- am 1973 | Alter | 2 | Figuren.md, Hildegunde (Scheidung der Eltern)
- ab 1995 | Wohnort | Antragsburg, Reichszinnstraße 23 | Figuren.md, Wohnort
- am 1996 | Alter | 23 | Figuren.md, Hildegunde (Beginn der Pflege)
- ab 1996 | Eingangstest | bestanden | Figuren.md, Hildegunde
- ab 1996 bis 2024-07 | pflegt | Mutter Hildegunde | Figuren.md, Familie
- am Band 2 | Alter | 53 | Figuren.md, Alter
- ab Band 2 | Beruf | Obersachbearbeiterin Reichsfundbüro, A12 | Figuren.md, Beruf
- am Band 6 | Alter | 51 | Szenenraster Buch 6, Welt-Stand
";

const BERNADETTE: &str = "
- ab 7. Mai 1991 | geboren | Aktenberg | Figuren.md, Alter
- ab 2018 | Magielizenz | Klasse A | Figuren.md, Beruf
- ab Band 1 | Beruf | Reichsfinanzprüferin im Außendienst-Probedienst | Figuren.md, Beruf
- ab Band 2 | Beruf | Reichsfinanzamt, fest angestellt | Szenenraster Buch 1, Ausblick
- am Band 1 | Alter | 35 | Figuren.md, Alter
- am Band 4 | Alter | 38 | Figuren.md, Alter
- am Band 6 | Alter | 35 | Szenenraster Buch 6, Welt-Stand
";

const FINN: &str = "
<!-- Alter ohne Bezugsjahr in Figuren.md; Bezug Band 2 angenommen (erster Auftritt) -->
- am Band 2 | Alter | 24 | Figuren.md, Alter
- ab Band 2 | Herkunft | Dorf im Formularfeld | Figuren.md, Herkunft
- ab Band 2 | Beruf | arbeitslos | Figuren.md, Beruf
- ab um 2026-08 | Antrag Schreiber-Geselle | gestellt | Figuren.md, Beruf (8 Monate vor Band 2)
";

const ZINNOBER: &str = "
- ab 1989 | geboren | unbekannt | Figuren.md, Alter
- ab 2010 bis 2018 | Ausbildung | Lehrling Reichshexenakademie Aktenberg | Figuren.md, Hintergrund
- ab 2018 | Magielizenz | Klasse F | Figuren.md, Hintergrund
- am Band 2 | Alter | 37 | Figuren.md, Alter (Bezug Band 2 angenommen)
";

const ADALBERT: &str = "
<!-- Alter ohne Bezugsjahr; Bezug Band 1 angenommen -->
- am Band 1 | Alter | 88 | Figuren.md, Alter
- ab um 1984 | Aufstehzeit | 5:30 Uhr | Reichsgeschichte und Zeitlinie, Tageszeit (seit 42 Jahren, Bezug 2026)
- ab 1996 | Amt | Direktor der Reichsformulardirektion | Projektübersicht, Lektorat Band 3
- ab 15. Juli 2026 | Vorsitz | Aktenfurt-Untersuchungskommission | Konsistenz-Check Buch 1 zu Buch 2
";

const FAFNIR: &str = "
<!-- Alter ohne Bezugsjahr; Bezug Band 1 angenommen -->
- am Band 1 | Alter | 800 | Figuren.md, Fafnir
- ab um 1826 | Versicherung | keine | Figuren.md, Fafnir (seit 200 Jahren, Bezug 2026)
- ab Band 1 | Wohnort | Höhle Stempelwald-Süd | Projektübersicht, Lektorat Band 2
";

/// The section `Verlauf` of a figure with `history` under a front matter of three lines.
fn section(history: &str) -> EntrySection {
    let text = format!("---\nname: N\n---\n## {HISTORY_SECTION}\n{history}");
    let entry = read_entry(EntryKind::Figure, "x", &text)
        .value
        .expect("entry");
    entry
        .sections
        .into_iter()
        .find(|s| s.title == HISTORY_SECTION)
        .expect("history")
}

/// The lines of `history`, read without a message, in the Gregorian calendar.
fn lines(history: &str) -> Vec<HistoryLine> {
    let read = read_history(&section(history), &Calendar::gregorian(), &books());
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    read.value.expect("history")
}

/// The state at `date` as `(statement, value, certain)`.
fn state(history: &str, date: &str) -> Vec<(String, String, bool)> {
    let on = Calendar::gregorian()
        .parse_date(date, &books())
        .expect("date");
    state_at(&lines(history), &on)
        .into_iter()
        .map(|s| (s.statement, s.value, s.certain))
        .collect()
}

fn holds(statement: &str, value: &str, certain: bool) -> (String, String, bool) {
    (statement.to_owned(), value.to_owned(), certain)
}

#[test]
fn hildegunde() {
    let born = holds("geboren", "unbekannt", true);
    let divorced = holds("Familienstand", "geschieden", true);
    assert_eq!(
        state(HILDEGUNDE, "2024-06"),
        [
            born.clone(),
            divorced.clone(),
            holds("Status", "pensioniert", true)
        ],
        "S1"
    );
    assert_eq!(
        state(HILDEGUNDE, "2024-07"),
        [
            born.clone(),
            divorced.clone(),
            holds("Status", "pensioniert", false),
            holds("Status", "verstorben", false)
        ],
        "S2"
    );
    assert_eq!(
        state(HILDEGUNDE, "1. August 2024"),
        [born, divorced, holds("Status", "verstorben", true)],
        "S3"
    );
}

#[test]
fn brunhilde() {
    let home = holds("Wohnort", "Antragsburg, Reichszinnstraße 23", true);
    let test = holds("Eingangstest", "bestanden", true);
    assert_eq!(
        state(BRUNHILDE, "15. Juni 2024"),
        [
            home.clone(),
            test.clone(),
            holds("pflegt", "Mutter Hildegunde", true)
        ],
        "S4"
    );
    assert_eq!(
        state(BRUNHILDE, "15. Juli 2024"),
        [
            home.clone(),
            test.clone(),
            holds("pflegt", "Mutter Hildegunde", false)
        ],
        "S5"
    );
    assert_eq!(state(BRUNHILDE, "2025-01-01"), [home, test], "S6");
}

#[test]
fn bernadette() {
    let born = holds("geboren", "Aktenberg", true);
    let licence = holds("Magielizenz", "Klasse A", true);
    assert_eq!(
        state(BERNADETTE, "Band 1"),
        [
            born.clone(),
            licence.clone(),
            holds(
                "Beruf",
                "Reichsfinanzprüferin im Außendienst-Probedienst",
                true
            )
        ],
        "S7"
    );
    assert_eq!(
        state(BERNADETTE, "Band 2"),
        [
            born,
            licence,
            holds("Beruf", "Reichsfinanzamt, fest angestellt", true)
        ],
        "S8"
    );
}

#[test]
fn finn() {
    assert_eq!(
        state(FINN, "Dezember 2026"),
        [holds("Antrag Schreiber-Geselle", "gestellt", true)],
        "S9"
    );
    assert_eq!(
        state(FINN, "15. August 2026"),
        [holds("Antrag Schreiber-Geselle", "gestellt", false)],
        "S10"
    );
}

#[test]
fn zinnober() {
    let born = holds("geboren", "unbekannt", true);
    let training = "Lehrling Reichshexenakademie Aktenberg";
    assert_eq!(
        state(ZINNOBER, "2015"),
        [born.clone(), holds("Ausbildung", training, true)],
        "S11"
    );
    assert_eq!(
        state(ZINNOBER, "2018"),
        [
            born,
            holds("Ausbildung", training, false),
            holds("Magielizenz", "Klasse F", false)
        ],
        "S12"
    );
}

#[test]
fn adalbert_and_fafnir() {
    assert_eq!(
        state(ADALBERT, "1990"),
        [holds("Aufstehzeit", "5:30 Uhr", true)],
        "S13"
    );
    assert_eq!(
        state(FAFNIR, "Band 1"),
        [
            holds("Versicherung", "keine", true),
            holds("Wohnort", "Höhle Stempelwald-Süd", true)
        ],
        "S14"
    );
}

#[test]
fn a_line_has_its_parts_and_its_line_in_the_file() {
    let read = lines(BRUNHILDE);
    assert_eq!(read.len(), 8);
    let care = &read[4];
    assert_eq!(care.kind, HistoryKind::From);
    assert_eq!(care.start_text, "1996");
    assert_eq!(care.statement, "pflegt");
    assert_eq!(care.value, "Mutter Hildegunde");
    assert_eq!(care.source.as_deref(), Some("Figuren.md, Familie"));
    // Front matter of three lines, the heading, a blank line, four lines before.
    assert_eq!(care.line, 10);
    let g = Calendar::gregorian();
    let end = care.end.as_ref().expect("end");
    assert_eq!(
        end.last,
        g.parse_date("2024-07-31", &books()).expect("date").last
    );

    let age = &read[5];
    assert_eq!(age.kind, HistoryKind::At);
    assert_eq!(age.start.anchor.as_deref(), Some("Band 2"));

    // The source is optional, blanks around the parts do not count.
    let read = lines("*   ab 2020-02  |Beruf|  Köchin  \n- am 2021 | Alter | 3 |  \n");
    assert_eq!(read[0].value, "Köchin");
    assert_eq!(read[0].source, None);
    assert_eq!(read[1].source, None);
}

#[test]
fn free_text_stays_without_a_message() {
    let read = lines(
        "Seit dem Frühjahr 1488 fährt sie als Lotsin.\n\n<!-- Kommentar -->\n| ab | Aussage |\n1. ab 1488 | Beruf | Lotsin\n",
    );
    assert!(read.is_empty(), "{read:?}");

    // Lines in comments and code fences over several lines do not count either.
    let read = lines(
        "<!--\n- ab 1990 | Beruf | Köchin\n-->\n```\n- ab 1990 | Beruf | Köchin\n``\n- ab\n```\n~~~~ text\n- am\n~~~~\n<!-- kurz --> - ab 1 | x | y\n- ab 2000 | Beruf | Koch\n",
    );
    let found: Vec<_> = read.iter().map(|l| (l.line, l.value.as_str())).collect();
    assert_eq!(found, [(17, "Koch")]);
}

/// Messages about `history` as `(line, message)`, and the number of lines read.
fn messages(history: &str) -> (Vec<(usize, String)>, usize) {
    let read = read_history(&section(history), &Calendar::gregorian(), &books());
    assert!(
        read.diagnostics
            .iter()
            .all(|d| d.severity == Severity::Hint),
        "{:?}",
        read.diagnostics
    );
    let found = read.diagnostics.into_iter().map(|d| (d.line, d.message));
    (found.collect(), read.value.expect("history").len())
}

#[test]
fn unreadable_lines_are_hints_and_reading_goes_on() {
    for (line, cause) in [
        ("- seit 1990 | Beruf | Köchin", "nicht mit `ab` oder `am`"),
        ("- ab 1990 | Beruf", "getrennt durch `|`"),
        (
            "- ab 1990 | Beruf | Köchin | Quelle | mehr",
            "getrennt durch `|`",
        ),
        ("- ab  | Beruf | Köchin", "Es fehlt das Datum."),
        ("- ab 1990 |  | Köchin", "Es fehlt die Aussage."),
        ("- ab 1990 | Beruf | ", "Es fehlt der Wert."),
        (
            "- am 1990 bis 1991 | Alter | 3",
            "Nach `am` steht kein `bis`.",
        ),
        ("- ab 1990-13 | Beruf | Köchin", "`ab`: `1990-13`"),
        ("- ab 1990 bis morgen | Beruf | Köchin", "`bis`: `morgen`"),
        ("- am Band 9 | Alter | 3", "`am`: `Band 9`"),
        (
            "- ab 1990 bis 1989 | Beruf | Köchin",
            "liegt vor dem Beginn",
        ),
    ] {
        let (found, read) = messages(&format!("{line}\n- ab 2000 | Beruf | Koch\n"));
        assert_eq!(found.len(), 1, "{line}: {found:?}");
        let (at, message) = &found[0];
        assert_eq!(*at, 5, "{line}");
        assert!(
            message.starts_with("Die Verlauf-Zeile ist nicht lesbar"),
            "{message}"
        );
        assert!(message.contains(cause), "{line}: {message}");
        assert_eq!(read, 1, "{line}");
    }
}

#[test]
fn the_same_start_twice_is_a_contradiction() {
    // `Band 2` begins in April 2027; another book or another kind is no contradiction.
    let (found, read) = messages(
        "- ab Band 2 | Beruf | Koch\n- ab 2027-04 | beruf | Bäcker\n- ab Band 1 | Beruf | Lehrling\n- ab 2026-05 | Wohnort | Mole\n- am Band 1 | Alter | 3\n- am Band 1 | alter | 4\n- am Band 7 | Alter | 3\n- ab um 2027-04 | Beruf | Maler\n",
    );
    assert_eq!(read, 8);
    assert_eq!(
        found,
        [
            (
                6,
                "Widerspruch: `beruf` ab `2027-04` steht schon in Zeile 5.".to_owned()
            ),
            (
                10,
                "Widerspruch: `alter` am `Band 1` steht schon in Zeile 9.".to_owned()
            ),
        ]
    );
}

#[test]
fn every_calendar_of_the_series_reads_its_own_dates() {
    let own = read_calendar(
        "---\nname: Eigen\nzaehlung: { kuerzel: n.Z., erstes_jahr: 1 }\nmonate:\n  - { name: Eins, tage: 30 }\n  - { name: Zwei, tage: 30 }\nzusatztage:\n  - { name: Abschluss, nach_monat: 2, anzahl: 5 }\n---\n",
    );
    assert!(own.diagnostics.is_empty(), "{:?}", own.diagnostics);
    let own = own.value.expect("calendar");
    let history = section("- ab 3. Abschluss 12 n.Z. | Amt | Kanzler\n- ab 13 | Amt | Rat\n");
    let read = read_history(&history, &own, &Anchors::default());
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    let lines = read.value.expect("history");
    let on = own.parse_date("12", &Anchors::default()).expect("date");
    let found: Vec<_> = state_at(&lines, &on)
        .into_iter()
        .map(|s| (s.value, s.certain))
        .collect();
    assert_eq!(found, [("Kanzler".to_owned(), false)]);

    // The Gregorian calendar has no extra days.
    let read = read_history(&history, &Calendar::gregorian(), &Anchors::default());
    assert_eq!(read.diagnostics.len(), 1);
}

#[test]
fn a_long_history_is_read_up_to_its_limit() {
    // Every line is compared once, not with every earlier one.
    let mut history = String::new();
    for n in 1..MAX_HISTORY_LINES {
        history.push_str(&format!("- ab {} | a{n} | b\n", 1900 + n % 100));
    }
    history.push_str("- ab 1999 | A999 | c\n- ab 2000 | zu viel | d\n- ab 2001 | auch | e\n");
    let (found, read) = messages(&history);
    assert_eq!(read, MAX_HISTORY_LINES);
    let limit = format!(
        "Der Verlauf hat mehr als {MAX_HISTORY_LINES} Zeilen, Writer liest die übrigen nicht."
    );
    assert_eq!(
        found,
        [
            (
                1004,
                "Widerspruch: `A999` ab `1999` steht schon in Zeile 1003.".to_owned()
            ),
            (1005, limit)
        ]
    );
}

#[test]
fn a_statement_is_one_whatever_its_case_and_order() {
    // Lines out of order, the second spelt in other case.
    let history = "- ab 2010 | beruf | B\n- ab 2000 | Beruf | A\n";
    assert_eq!(state(history, "2005"), [holds("beruf", "A", true)]);
    assert_eq!(state(history, "2015"), [holds("beruf", "B", true)]);
    // The spelling of the first line counts, not that of the line that holds.
    let history = "- ab 2000 | Beruf | A\n- ab 2010 | beruf | B\n";
    assert_eq!(state(history, "2015"), [holds("Beruf", "B", true)]);
}

#[test]
fn an_end_at_the_book_asked_for_is_certain() {
    // `Band 2` begins in April 2027; the end at the same book holds through it.
    let history = "- ab 2020 bis Band 2 | Amt | Rat\n";
    assert_eq!(state(history, "Band 2"), [holds("Amt", "Rat", true)]);
    // At the month only, the end may lie before the end of the month.
    assert_eq!(state(history, "2027-04"), [holds("Amt", "Rat", false)]);
}

#[test]
fn a_line_that_ended_before_is_not_given_as_the_one_before() {
    let history = "- ab 2000 bis 2010 | Amt | Rat\n- ab um 2015 | Amt | Kanzler\n";
    assert_eq!(state(history, "2014"), [holds("Amt", "Kanzler", false)]);
    assert_eq!(state(history, "2017"), [holds("Amt", "Kanzler", true)]);
}

#[test]
fn a_date_first_and_then_its_book_is_a_contradiction() {
    let (found, read) = messages("- ab 2027-04 | Beruf | Koch\n- ab Band 2 | beruf | Bäcker\n");
    assert_eq!(read, 2);
    assert_eq!(
        found,
        [(
            6,
            "Widerspruch: `beruf` ab `Band 2` steht schon in Zeile 5.".to_owned()
        )]
    );
}

#[test]
fn comments_follow_the_rule_of_the_sections() {
    // `<!-->` and `<!--->` close themselves, as they do for headings.
    let read = lines("<!-->\n- ab 2000 | Beruf | Koch\n<!--->\n- ab 2010 | Beruf | Wirt\n");
    let found: Vec<_> = read.iter().map(|l| l.value.as_str()).collect();
    assert_eq!(found, ["Koch", "Wirt"]);
    // Inline code with backticks opens no fence.
    let read = lines("```a`b\n- ab 2000 | Beruf | Koch\n");
    assert_eq!(read.len(), 1);
    // A comment in a list item reaches to `-->`, also beyond the end of the item.
    let read = lines(
        "- <!--\n  - ab 2000 | Beruf | Koch\n  -->\n- ab 2010 | Beruf | Wirt\n  <!--\n- ab 2020 | Beruf | Fischer\n  -->\n- ab 2030 | Beruf | Lotse\n  <!--\n- ab 2040 | Beruf | Wirt\n",
    );
    let found: Vec<_> = read.iter().map(|l| l.value.as_str()).collect();
    assert_eq!(found, ["Wirt", "Lotse"]);
}

fn parts(
    kind: HistoryKind,
    start: &str,
    end: Option<&str>,
    statement: &str,
    value: &str,
    source: Option<&str>,
) -> HistoryParts {
    HistoryParts {
        kind,
        start: start.to_owned(),
        end: end.map(str::to_owned),
        statement: statement.to_owned(),
        value: value.to_owned(),
        source: source.map(str::to_owned),
    }
}

#[test]
fn rows_hold_the_list_lines_with_their_index_and_skip_free_text() {
    let text = "Vorweg ein Satz.\n\n- ab 1488 | Beruf | Lotsin\n* ab um März 1488 bis 1490 | Nebenamt | Lotsin | Hafenbuch, Blatt 3\n- 1490 Wärterin\n<!--\n- ab 1500 | Alt | x\n-->\n- am Band 1 | Alter | um die dreißig\r\n1. nummeriert\n";
    let rows = history_rows(text);
    assert_eq!(
        rows,
        vec![
            HistoryRow {
                index: 2,
                text: "ab 1488 | Beruf | Lotsin".to_owned(),
                content: HistoryRowContent::Parts(parts(
                    HistoryKind::From,
                    "1488",
                    None,
                    "Beruf",
                    "Lotsin",
                    None
                ))
            },
            HistoryRow {
                index: 3,
                text: "ab um März 1488 bis 1490 | Nebenamt | Lotsin | Hafenbuch, Blatt 3"
                    .to_owned(),
                content: HistoryRowContent::Parts(parts(
                    HistoryKind::From,
                    "um März 1488",
                    Some("1490"),
                    "Nebenamt",
                    "Lotsin",
                    Some("Hafenbuch, Blatt 3")
                )),
            },
            HistoryRow {
                index: 4,
                text: "1490 Wärterin".to_owned(),
                content: HistoryRowContent::Unreadable {
                    reason: "Sie beginnt nicht mit `ab` oder `am`.".to_owned(),
                },
            },
            HistoryRow {
                index: 8,
                text: "am Band 1 | Alter | um die dreißig".to_owned(),
                content: HistoryRowContent::Parts(parts(
                    HistoryKind::At,
                    "Band 1",
                    None,
                    "Alter",
                    "um die dreißig",
                    None
                ))
            },
        ]
    );
}

#[test]
fn rows_stop_at_the_limit() {
    let text = "- ab 1 | A | b\n".repeat(MAX_HISTORY_LINES + 5);
    assert_eq!(history_rows(&text).len(), MAX_HISTORY_LINES);
}

#[test]
fn a_written_line_reads_back_as_its_parts() {
    for written in [
        parts(HistoryKind::From, "1488", None, "Beruf", "Lotsin", None),
        parts(
            HistoryKind::From,
            "um März 1488",
            Some("1490"),
            "Nebenamt",
            "Lotsin",
            Some("Hafenbuch, Blatt 3"),
        ),
        parts(
            HistoryKind::At,
            "Band 1",
            None,
            "Alter",
            "um die dreißig",
            Some("Band 1, Kapitel 2"),
        ),
    ] {
        let line = history_line(&written).expect("line");
        let rows = history_rows(&line);
        assert_eq!(
            rows,
            vec![HistoryRow {
                index: 0,
                text: line.trim_start_matches("- ").to_owned(),
                content: HistoryRowContent::Parts(written.clone())
            }],
            "{line}"
        );
    }
    assert_eq!(
        history_line(&parts(
            HistoryKind::From,
            " 1488 ",
            Some(" "),
            " Beruf ",
            " Lotsin ",
            Some("")
        ))
        .as_deref(),
        Ok("- ab 1488 | Beruf | Lotsin")
    );
}

#[test]
fn a_line_that_would_not_read_back_is_refused() {
    let refused = |p: HistoryParts| history_line(&p).expect_err("refused");
    assert_eq!(
        refused(parts(HistoryKind::From, "", None, "A", "b", None)),
        "Es fehlt das Datum."
    );
    assert_eq!(
        refused(parts(HistoryKind::From, "1", None, " ", "b", None)),
        "Es fehlt die Aussage."
    );
    assert_eq!(
        refused(parts(HistoryKind::From, "1", None, "A", "", None)),
        "Es fehlt der Wert."
    );
    assert_eq!(
        refused(parts(HistoryKind::At, "1", Some("2"), "A", "b", None)),
        "Nach `am` steht kein `bis`."
    );
    assert!(
        refused(parts(HistoryKind::From, "1", None, "A|B", "b", None)).starts_with("Aussage darf")
    );
    assert!(
        refused(parts(HistoryKind::From, "1", None, "A", "b", Some("x\ny")))
            .starts_with("Quelle darf")
    );
    assert!(refused(parts(HistoryKind::From, "1 bis 2", None, "A", "b", None)).contains("Bis"));
    assert!(
        refused(parts(
            HistoryKind::From,
            "1488 bis",
            Some("1490"),
            "A",
            "b",
            None
        ))
        .contains("Bis")
    );
}
