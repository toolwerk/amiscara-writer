//! The course of a figure through the books: appearances and what holds in each book.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::testdaten::reihe_pfad;
use writer_model::{CourseBook, FigureCourse, HistoryKind, ItemKind, TrackKind, load_series};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

fn courses(dir: &TempDir) -> Vec<FigureCourse> {
    load_series(dir.path()).expect("series").figure_courses()
}

fn course<'a>(courses: &'a [FigureCourse], id: &str) -> &'a FigureCourse {
    courses
        .iter()
        .find(|course| course.id == id)
        .unwrap_or_else(|| panic!("keine Figur {id}"))
}

/// Names of the appearances in `book`.
fn names(book: &CourseBook) -> Vec<&str> {
    book.appearances.iter().map(|a| a.name.as_str()).collect()
}

/// Statement, value, certain and changed of the states in `book`.
fn states(book: &CourseBook) -> Vec<(&str, &str, bool, bool)> {
    book.states
        .iter()
        .map(|s| (s.statement.as_str(), s.value.as_str(), s.certain, s.changed))
        .collect()
}

/// Kind, statement and value of the lines within `book`.
fn within(book: &CourseBook) -> Vec<(HistoryKind, &str, &str)> {
    book.within
        .iter()
        .map(|l| (l.kind, l.statement.as_str(), l.value.as_str()))
        .collect()
}

#[test]
fn every_figure_of_the_test_series_has_a_line_over_all_books() {
    let series = load_series(&reihe_pfad()).expect("series");
    let courses = series.figure_courses();
    let ids: Vec<_> = courses.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "adalbert",
            "bernadette",
            "brunhilde",
            "fafnir",
            "finn",
            "gunhart",
            "hildegunde",
            "konrad"
        ]
    );
    for course in &courses {
        let labels: Vec<_> = course.books.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, ["Band 1", "Band 2", "Band 7"], "{}", course.name);
    }

    let bernadette = course(&courses, "bernadette");
    assert_eq!(bernadette.name, "Bernadette von Aktenberg");
    let [one, two, seven] = bernadette.books.as_slice() else {
        panic!("three books");
    };
    assert_eq!(one.folder, "01-steuerpruefung");
    assert_eq!(one.date_text, "1. Mai 2026 n.A. bis 30. Juni 2026 n.A.");
    assert_eq!(names(one), ["Prolog", "Platzhalter A", "Platzhalter B"]);
    let second = &one.appearances[2];
    assert_eq!(second.kind, ItemKind::Chapter);
    assert_eq!(second.told_in, "Band 1, Kapitel 2");
    assert_eq!(second.slot, Some(2));
    let place = second.place.as_ref().expect("place");
    assert_eq!(place.chapter.as_deref(), Some("02-kapitel.md"));

    // What holds at the start of the book; the ages said about it stand below.
    assert!(one.state_known);
    assert_eq!(
        states(one),
        [
            ("geboren", "Aktenberg", true, false),
            ("Beruf", "Reichsfinanzprüferin", true, false)
        ]
    );
    assert_eq!(
        within(one),
        [
            (HistoryKind::At, "Alter", "35"),
            (HistoryKind::At, "Alter", "31")
        ]
    );
    assert_eq!(one.states[1].start_text, "Band 1");
    assert_eq!(one.states[1].source.as_deref(), Some("Figurendatei"));

    // No appearance in the second book, but a new profession.
    assert!(names(two).is_empty());
    assert_eq!(
        states(two),
        [
            ("geboren", "Aktenberg", true, false),
            ("Beruf", "Reichsfinanzamt, fest angestellt", true, true)
        ]
    );
    assert!(within(two).is_empty());

    // Book 7 plays at the time of book 1: the line `ab Band 1` may not have begun, and
    // the ages said `am Band 1` belong to book 1 only.
    assert_eq!(
        states(seven),
        [
            ("geboren", "Aktenberg", true, false),
            ("Beruf", "Reichsfinanzprüferin", false, true)
        ]
    );
    assert!(within(seven).is_empty());
    assert!(bernadette.elsewhere.is_empty());

    // An event without a source that names a book stands beside the books.
    let adalbert = course(&courses, "adalbert");
    assert!(adalbert.books.iter().all(|b| b.appearances.is_empty()));
    assert_eq!(adalbert.elsewhere.len(), 1);
    assert_eq!(adalbert.elsewhere[0].kind, ItemKind::Event);
    assert_eq!(
        adalbert.elsewhere[0].name,
        "Aktenfurt-Untersuchungskommission"
    );
    assert_eq!(adalbert.elsewhere[0].date_text, "15. Juli 2026 n.A.");
    assert_eq!(
        within(&adalbert.books[0]),
        [(HistoryKind::At, "Alter", "88")]
    );

    // A figure nothing refers to still has its line.
    let konrad = course(&courses, "konrad");
    assert!(konrad.books.iter().all(|b| b.appearances.is_empty()
        && b.state_known
        && b.states.is_empty()
        && b.within.is_empty()));
    assert!(konrad.elsewhere.is_empty());
}

#[test]
fn the_appearances_are_the_items_on_the_track_of_the_figure() {
    let series = load_series(&reihe_pfad()).expect("series");
    let timeline = series.timeline();
    for course in series.figure_courses() {
        let track = timeline
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Figure && t.id == course.id);
        let mut on_track: Vec<&str> = timeline
            .items
            .iter()
            .filter(|item| track.is_some_and(|track| item.tracks.contains(&track)))
            .map(|item| item.name.as_str())
            .collect();
        let mut shown: Vec<&str> = course
            .books
            .iter()
            .flat_map(|b| &b.appearances)
            .chain(&course.elsewhere)
            .map(|a| a.name.as_str())
            .collect();
        on_track.sort_unstable();
        shown.sort_unstable();
        assert_eq!(shown, on_track, "{}", course.name);
    }
}

const BOOK_1: &str = "band: 1\ntitel: Eins\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n";
const BOOK_2: &str = "band: 2\ntitel: Zwei\nerzaehlzeit:\n  beginn: 2027-01\n  ende: 2027-03\n";

fn small_series() -> TempDir {
    let dir = TempDir::new().expect("temp folder");
    let root = dir.path();
    write(root, "reihe.yml", "titel: R\n");
    write(root, "baende/01-eins/band.yml", BOOK_1);
    write(
        root,
        "baende/01-eins/manuskript/01.md",
        "---\ntitel: Anfang\nkapitel: 1\npov: Ada\n---\nText.\n",
    );
    write(
        root,
        "baende/01-eins/manuskript/02.md",
        "---\ntitel: Mitte\nkapitel: 2\n---\nText mit [[Ada]] und [[Bo]].\n",
    );
    write(root, "baende/02-zwei/band.yml", BOOK_2);
    write(
        root,
        "baende/02-zwei/manuskript/01.md",
        "---\ntitel: Wiedersehen\nkapitel: 1\n---\nText mit [[Ada]].\n",
    );
    // No story time, no chapters.
    write(root, "baende/03-leer/band.yml", "band: 3\ntitel: Drei\n");
    write(
        root,
        "almanach/figuren/ada.md",
        "---\nname: Ada\n---\n\n## Verlauf\n\n\
         - ab 2020 | Wohnort | Hafen | Kirchenbuch\n\
         - ab 2026-06-10 | Wohnort | Turm\n\
         - ab 2026-06-10 bis 2026-12 | Amt | Lotsin\n\
         - am 2026-05-03 | Alter | 30\n\
         - ab Band 2 | Beruf | Wärterin\n\
         - am Ende Band 2 | Alter | 31\n\
         - am 2030 | Alter | 34\n\
         - ohne Form\n",
    );
    write(root, "almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    write(
        root,
        "almanach/ereignisse/fund.md",
        "---\nname: Fund\ndatum: 2026-05-10\nbeteiligte: [Ada]\nquelle: [\"Band 1, Kapitel 1\"]\n---\n",
    );
    write(
        root,
        "almanach/ereignisse/rat.md",
        "---\nname: Rat\nbeteiligte: [Ada, Bo]\nquelle: [\"Band 2\"]\n---\n",
    );
    write(
        root,
        "almanach/ereignisse/sage.md",
        "---\nname: Sage\nbeteiligte: [Ada]\nquelle: [\"Band 3\"]\n---\n",
    );
    write(
        root,
        "almanach/ereignisse/traum.md",
        "---\nname: Traum\nbeteiligte: [Ada]\nquelle: [\"mündlich\"]\n---\n",
    );
    dir
}

#[test]
fn appearances_stand_in_their_book_in_the_order_of_the_chapters() {
    let courses = courses(&small_series());
    let ada = course(&courses, "ada");
    let [one, two, three] = ada.books.as_slice() else {
        panic!("three books");
    };
    // The event stands behind the chapter that tells it.
    assert_eq!(names(one), ["Anfang", "Fund", "Mitte"]);
    assert_eq!(
        one.appearances
            .iter()
            .map(|a| (a.kind, a.slot))
            .collect::<Vec<_>>(),
        [
            (ItemKind::Chapter, Some(0)),
            (ItemKind::Event, Some(0)),
            (ItemKind::Chapter, Some(1))
        ]
    );
    // A source with a book only stands at its first chapter, behind it.
    assert_eq!(names(two), ["Wiedersehen", "Rat"]);
    assert_eq!(two.appearances[1].told_in, "Band 2");
    // A book without chapters keeps the event that names it; it has no slot.
    assert_eq!(names(three), ["Sage"]);
    assert_eq!(three.appearances[0].slot, None);
    // A source that names no book leads beside the books.
    assert_eq!(
        ada.elsewhere
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>(),
        ["Traum"]
    );

    let bo = course(&courses, "bo");
    assert_eq!(names(&bo.books[0]), ["Mitte"]);
    assert_eq!(names(&bo.books[1]), ["Rat"]);
    assert!(bo.elsewhere.is_empty());
}

#[test]
fn the_state_is_that_at_the_start_of_the_book_and_changes_are_marked() {
    let courses = courses(&small_series());
    let ada = course(&courses, "ada");
    let [one, two, three] = ada.books.as_slice() else {
        panic!("three books");
    };
    assert_eq!(one.date_text, "1. Mai 2026 bis 30. Juni 2026");
    assert!(one.state_known);
    assert_eq!(states(one), [("Wohnort", "Hafen", true, false)]);
    // What begins within the book stands below, with what is said about a day in it. A
    // line that cannot be read is left out.
    assert_eq!(
        within(one),
        [
            (HistoryKind::From, "Wohnort", "Turm"),
            (HistoryKind::From, "Amt", "Lotsin"),
            (HistoryKind::At, "Alter", "30")
        ]
    );
    assert_eq!(one.within[0].start_text, "2026-06-10");
    assert_eq!(one.within[0].source, None);

    // The office has ended, the home has changed, the profession is new.
    assert_eq!(
        states(two),
        [
            ("Wohnort", "Turm", true, true),
            ("Beruf", "Wärterin", true, true)
        ]
    );
    assert_eq!(two.states[0].start_text, "2026-06-10");
    // `ab Band 2` is a state already; `am Ende Band 2` falls into the book.
    assert_eq!(within(two), [(HistoryKind::At, "Alter", "31")]);

    // Without a story time Writer cannot say what holds.
    assert!(!three.state_known);
    assert_eq!(three.date_text, "");
    assert!(three.states.is_empty() && three.within.is_empty());

    // No history: known, but empty.
    let bo = course(&courses, "bo");
    assert!(bo.books[0].state_known);
    assert!(bo.books[0].states.is_empty() && bo.books[0].within.is_empty());
}

#[test]
fn a_book_without_a_known_state_is_skipped_for_the_change() {
    let dir = small_series();
    let root = dir.path();
    // Book 2 loses its story time, a fourth book follows.
    write(root, "baende/02-zwei/band.yml", "band: 2\ntitel: Zwei\n");
    write(
        root,
        "baende/04-vier/band.yml",
        "band: 4\ntitel: Vier\nerzaehlzeit:\n  beginn: 2028\n",
    );
    write(
        root,
        "almanach/figuren/ada.md",
        "---\nname: Ada\n---\n\n## Verlauf\n\n\
         - ab 2020 | Wohnort | Hafen\n\
         - ab 2027 | Wohnort | Turm\n\
         - ab 2020 | Beruf | Lotsin\n",
    );
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    assert_eq!(
        states(&ada.books[0]),
        [
            ("Wohnort", "Hafen", true, false),
            ("Beruf", "Lotsin", true, false)
        ]
    );
    assert!(!ada.books[1].state_known);
    assert!(!ada.books[2].state_known);
    assert_eq!(
        states(&ada.books[3]),
        [
            ("Wohnort", "Turm", true, true),
            ("Beruf", "Lotsin", true, false)
        ]
    );
}

#[test]
fn without_a_calendar_the_appearances_stay_and_no_state_is_known() {
    let dir = small_series();
    write(dir.path(), "reihe.yml", "titel: R\nkalender: fehlt.md\n");
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    assert_eq!(names(&ada.books[0]), ["Anfang", "Fund", "Mitte"]);
    for book in &ada.books {
        assert!(!book.state_known, "{}", book.label);
        assert!(book.states.is_empty() && book.within.is_empty());
        assert_eq!(book.date_text, "");
    }
}

#[test]
fn a_series_without_figures_has_no_courses() {
    let dir = TempDir::new().expect("temp folder");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/01-eins/band.yml", BOOK_1);
    assert!(courses(&dir).is_empty());

    // A figure in a series without books has a line without books.
    write(
        dir.path(),
        "almanach/figuren/ada.md",
        "---\nname: Ada\n---\n",
    );
    fs::remove_dir_all(dir.path().join("baende")).expect("remove");
    let courses = courses(&dir);
    assert_eq!(courses.len(), 1);
    assert!(courses[0].books.is_empty() && courses[0].elsewhere.is_empty());
}
