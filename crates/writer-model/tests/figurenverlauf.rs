//! The course of a figure through the books: appearances and what holds in each book.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::testdaten::reihe_pfad;
use writer_model::{
    ChapterMention, CourseBook, EntryKind, FigureCourse, HistoryKind, ItemKind, SeriesFolder,
    TrackKind, load_series,
};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

/// The course of every figure, each asked for on its own.
fn all_courses(series: &SeriesFolder) -> Vec<FigureCourse> {
    let figures = series.figure_course(None).figures;
    figures
        .iter()
        .map(|figure| {
            let course = series
                .figure_course(Some(&figure.id))
                .course
                .expect("course");
            assert_eq!(course.id, figure.id);
            assert_eq!(course.name, figure.name);
            assert_eq!(
                course
                    .books
                    .iter()
                    .map(|b| b.appearances.len())
                    .sum::<usize>()
                    + course.elsewhere.len(),
                figure.appearances,
                "{}",
                figure.name
            );
            course
        })
        .collect()
}

fn courses(dir: &TempDir) -> Vec<FigureCourse> {
    all_courses(&load_series(dir.path()).expect("series"))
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
fn states<'a>(course: &'a FigureCourse, book: &CourseBook) -> Vec<(&'a str, &'a str, bool, bool)> {
    book.states
        .iter()
        .map(|s| {
            (
                course.lines[s.named].statement.as_str(),
                course.lines[s.line].value.as_str(),
                s.certain,
                s.changed,
            )
        })
        .collect()
}

/// Kind, statement and value of the lines within `book`.
fn within<'a>(course: &'a FigureCourse, book: &CourseBook) -> Vec<(HistoryKind, &'a str, &'a str)> {
    book.within
        .iter()
        .map(|&at| &course.lines[at])
        .map(|l| (l.kind, l.statement.as_str(), l.value.as_str()))
        .collect()
}

#[test]
fn every_figure_of_the_test_series_has_a_line_over_all_books() {
    let series = load_series(&reihe_pfad()).expect("series");
    let courses = all_courses(&series);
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
        states(bernadette, one),
        [
            ("geboren", "Aktenberg", true, false),
            ("Beruf", "Reichsfinanzprüferin", true, false)
        ]
    );
    assert_eq!(
        within(bernadette, one),
        [
            (HistoryKind::At, "Alter", "35"),
            (HistoryKind::At, "Alter", "31")
        ]
    );
    let profession = &bernadette.lines[one.states[1].line];
    assert_eq!(profession.start_text, "Band 1");
    assert_eq!(profession.source.as_deref(), Some("Figurendatei"));
    assert_eq!(profession.line, 21);

    // No appearance in the second book, but a new profession.
    assert!(names(two).is_empty());
    assert_eq!(
        states(bernadette, two),
        [
            ("geboren", "Aktenberg", true, false),
            ("Beruf", "Reichsfinanzamt, fest angestellt", true, true)
        ]
    );
    assert!(within(bernadette, two).is_empty());

    // Book 7 plays at the time of book 1: the line `ab Band 1` may not have begun, and
    // the ages said `am Band 1` belong to book 1 only.
    assert_eq!(
        states(bernadette, seven),
        [
            ("geboren", "Aktenberg", true, false),
            ("Beruf", "Reichsfinanzprüferin", false, true)
        ]
    );
    assert!(within(bernadette, seven).is_empty());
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
        within(adalbert, &adalbert.books[0]),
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
    for course in all_courses(&series) {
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
    assert_eq!(states(ada, one), [("Wohnort", "Hafen", true, false)]);
    // What begins within the book stands below, with what is said about a day in it. A
    // line that cannot be read is left out.
    assert_eq!(
        within(ada, one),
        [
            (HistoryKind::From, "Wohnort", "Turm"),
            (HistoryKind::From, "Amt", "Lotsin"),
            (HistoryKind::At, "Alter", "30")
        ]
    );
    assert_eq!(ada.lines[one.within[0]].start_text, "2026-06-10");
    assert_eq!(ada.lines[one.within[0]].source, None);

    // The office has ended, the home has changed, the profession is new.
    assert_eq!(
        states(ada, two),
        [
            ("Wohnort", "Turm", true, true),
            ("Beruf", "Wärterin", true, true)
        ]
    );
    assert_eq!(ada.lines[two.states[0].line].start_text, "2026-06-10");
    // The statement is spelt as in its first line.
    assert_eq!(ada.lines[two.states[0].named].value, "Hafen");
    // Every readable line is there once, in the order of the file.
    assert_eq!(ada.lines.len(), 7);
    assert!(ada.lines.windows(2).all(|w| w[0].line < w[1].line));
    // `ab Band 2` is a state already; `am Ende Band 2` falls into the book.
    assert_eq!(within(ada, two), [(HistoryKind::At, "Alter", "31")]);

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
        states(ada, &ada.books[0]),
        [
            ("Wohnort", "Hafen", true, false),
            ("Beruf", "Lotsin", true, false)
        ]
    );
    assert!(!ada.books[1].state_known);
    assert!(!ada.books[2].state_known);
    assert_eq!(
        states(ada, &ada.books[3]),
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

/// A series with one figure `ada` whose history is `lines`, and the given `band.yml` files.
fn series_with(books: &[(&str, &str)], lines: &str) -> TempDir {
    let dir = TempDir::new().expect("temp folder");
    let root = dir.path();
    write(root, "reihe.yml", "titel: R\n");
    for (folder, yml) in books {
        write(root, &format!("baende/{folder}/band.yml"), yml);
    }
    write(
        root,
        "almanach/figuren/ada.md",
        &format!("---\nname: Ada\n---\n\n## Verlauf\n\n{lines}"),
    );
    dir
}

#[test]
fn a_book_without_a_number_counts_with_its_whole_story_time() {
    let dir = series_with(
        &[(
            "01-ohne",
            "titel: Ohne\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n",
        )],
        "- ab 2020 | Wohnort | Hafen\n\
         - ab 2026-06-10 | Wohnort | Turm\n\
         - am 2026-05-03 | Alter | 30\n",
    );
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    let book = &ada.books[0];
    assert_eq!(book.label, "01-ohne");
    assert!(book.state_known);
    // Over the whole story time the line of June may have begun: both are given, none
    // for sure, and both are states, so none stands within the book again.
    assert_eq!(
        states(ada, book),
        [
            ("Wohnort", "Hafen", false, false),
            ("Wohnort", "Turm", false, false)
        ]
    );
    assert_eq!(within(ada, book), [(HistoryKind::At, "Alter", "30")]);
}

#[test]
fn a_date_in_the_calendar_falls_into_every_book_that_plays_then() {
    let dir = series_with(
        &[
            ("01-eins", BOOK_1),
            (
                "02-neben",
                "band: 2\ntitel: Neben\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-08\n",
            ),
        ],
        "- am 2026-05-03 | Alter | 30\n\
         - am Band 1 | Laune | gut\n\
         - am Ende Band 2 | Laune | schlecht\n\
         - am 2026-07-01 | Ort | See\n",
    );
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    // The date in the calendar stands at both books, a date written as a book at that
    // book only.
    assert_eq!(
        within(ada, &ada.books[0]),
        [
            (HistoryKind::At, "Alter", "30"),
            (HistoryKind::At, "Laune", "gut")
        ]
    );
    assert_eq!(
        within(ada, &ada.books[1]),
        [
            (HistoryKind::At, "Alter", "30"),
            (HistoryKind::At, "Laune", "schlecht"),
            (HistoryKind::At, "Ort", "See")
        ]
    );
}

#[test]
fn a_book_whose_start_cannot_be_read_counts_with_its_whole_story_time() {
    // Only an end: `Band 1` cannot be read, the story time can.
    let dir = series_with(
        &[(
            "01-eins",
            "band: 1\ntitel: Eins\nerzaehlzeit:\n  ende: 2026-06\n",
        )],
        "- ab 2020 | Wohnort | Hafen\n- am 2026-06-03 | Alter | 30\n",
    );
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    let book = &ada.books[0];
    assert!(book.state_known);
    assert_eq!(book.date_text, "1. Juni 2026 bis 30. Juni 2026");
    assert_eq!(states(ada, book), [("Wohnort", "Hafen", true, false)]);
    assert_eq!(within(ada, book), [(HistoryKind::At, "Alter", "30")]);
}

#[test]
fn of_two_books_with_the_same_number_only_the_first_owns_it() {
    let dir = series_with(
        &[
            ("01-eins", BOOK_1),
            (
                "02-auch-eins",
                "band: 1\ntitel: Auch\nerzaehlzeit:\n  beginn: 2028-01\n  ende: 2028-02\n",
            ),
        ],
        "- ab Band 1 | Beruf | Lotsin\n\
         - am Ende Band 1 | Alter | 31\n\
         - ab 2027 | Beruf | Wärterin\n",
    );
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    assert_eq!(
        states(ada, &ada.books[0]),
        [("Beruf", "Lotsin", true, false)]
    );
    assert_eq!(
        within(ada, &ada.books[0]),
        [(HistoryKind::At, "Alter", "31")]
    );
    // The second book shows what holds in its own story time, and no line written for
    // `Band 1` falls into it.
    assert_eq!(
        ada.books[1].date_text,
        "1. Januar 2028 bis 29. Februar 2028"
    );
    assert_eq!(
        states(ada, &ada.books[1]),
        [("Beruf", "Wärterin", true, true)]
    );
    assert!(within(ada, &ada.books[1]).is_empty());
}

#[test]
fn the_figure_asked_for_is_shown_or_the_first_with_an_appearance() {
    let series = load_series(small_series().path()).expect("series");
    let shown = |figure: Option<&str>| {
        let courses = series.figure_course(figure);
        let figures: Vec<_> = courses
            .figures
            .iter()
            .map(|f| (f.id.clone(), f.appearances))
            .collect();
        assert_eq!(figures, [("ada".to_owned(), 7), ("bo".to_owned(), 2)]);
        courses.course.expect("course").id
    };
    assert_eq!(shown(None), "ada");
    assert_eq!(shown(Some("bo")), "bo");
    // A figure that is gone gives way to the first with an appearance.
    assert_eq!(shown(Some("weg")), "ada");

    // Without any appearance the first figure is shown.
    let dir = TempDir::new().expect("temp folder");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(
        dir.path(),
        "almanach/figuren/ada.md",
        "---\nname: Ada\n---\n",
    );
    write(dir.path(), "almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    write(
        dir.path(),
        "baende/01-eins/manuskript/01.md",
        "---\nkapitel: 1\npov: Bo\n---\nText.\n",
    );
    let series = load_series(dir.path()).expect("series");
    assert_eq!(series.figure_course(None).course.expect("course").id, "bo");
    fs::remove_dir_all(dir.path().join("baende")).expect("remove");
    let series = load_series(dir.path()).expect("series");
    assert_eq!(series.figure_course(None).course.expect("course").id, "ada");
}

#[test]
fn many_books_do_not_repeat_the_text_of_the_history() {
    let books: Vec<(String, String)> = (1..=40)
        .map(|n| {
            (
                format!("{n:02}-band"),
                format!(
                    "band: {n}\ntitel: T\nerzaehlzeit:\n  beginn: {}\n",
                    2000 + n
                ),
            )
        })
        .collect();
    let books: Vec<(&str, &str)> = books
        .iter()
        .map(|(f, y)| (f.as_str(), y.as_str()))
        .collect();
    let lines: String = (0..50)
        .map(|n| format!("- ab 1990 | Aussage {n} | Wert\n"))
        .collect();
    let dir = series_with(&books, &lines);
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    assert_eq!(ada.lines.len(), 50);
    assert_eq!(ada.books.len(), 40);
    // Every book refers to the same 50 lines.
    for book in &ada.books {
        assert_eq!(book.states.len(), 50, "{}", book.label);
        assert!(
            book.states
                .iter()
                .all(|s| s.line == s.named && s.certain && !s.changed)
        );
        assert!(book.within.is_empty());
    }
}

#[test]
fn a_statement_written_in_another_case_is_no_change() {
    let dir = series_with(
        &[("01-eins", BOOK_1), ("02-zwei", BOOK_2)],
        "- ab 2020 | Wohnort | Hafen\n\
         - ab 2026-12 | wohnort | Hafen\n\
         - ab 2026-12 | BERUF | Lotsin\n",
    );
    let courses = courses(&dir);
    let ada = course(&courses, "ada");
    assert_eq!(
        states(ada, &ada.books[0]),
        [("Wohnort", "Hafen", true, false)]
    );
    // The same statement in another case and with the same value is no change; a new
    // statement is.
    assert_eq!(
        states(ada, &ada.books[1]),
        [
            ("Wohnort", "Hafen", true, false),
            ("BERUF", "Lotsin", true, true)
        ]
    );
}

#[test]
fn a_chapter_counts_once_however_many_scenes_stand_on_the_timeline() {
    let dir = series_with(&[("01-eins", "band: 1\ntitel: Eins\n")], "");
    write(
        dir.path(),
        "baende/01-eins/manuskript/01.md",
        "---\ntitel: Hafen\npov: Bo\n---\n\nEins.\n\n---\n\n\
         <!-- perspektive: Ada; datum: 2026-06-20 -->\nZwei.\n\n---\n\n\
         <!-- perspektive: Ada -->\nDrei.\n",
    );
    write(dir.path(), "almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    let courses = courses(&dir);
    for id in ["ada", "bo"] {
        let book = &course(&courses, id).books[0];
        assert_eq!(names(book), ["Hafen"], "{id}");
        assert_eq!(book.appearances[0].kind, ItemKind::Chapter);
    }
}

fn mention(book: &str, chapter: &str, kind: EntryKind, id: &str) -> ChapterMention {
    ChapterMention {
        book: book.to_owned(),
        chapter: chapter.to_owned(),
        line: 6,
        kind,
        id: id.to_owned(),
    }
}

/// Name and `mentioned_only` of the appearances in `book`.
fn marked(book: &CourseBook) -> Vec<(&str, bool)> {
    book.appearances
        .iter()
        .map(|a| (a.name.as_str(), a.mentioned_only))
        .collect()
}

#[test]
fn a_chapter_that_only_mentions_the_figure_is_an_appearance_marked_as_such() {
    let dir = small_series();
    let folder = load_series(dir.path()).expect("series");
    let mentions = [
        // Only mentioned.
        mention("02-zwei", "01.md", EntryKind::Figure, "bo"),
        // Written down and mentioned: one appearance, not only mentioned.
        mention("01-eins", "02.md", EntryKind::Figure, "bo"),
        mention("01-eins", "01.md", EntryKind::Figure, "ada"),
    ];
    let courses = folder.figure_course_with(Some("bo"), &mentions);
    let bo = courses.course.expect("Bo");
    assert_eq!(marked(&bo.books[0]), [("Mitte", false)]);
    // The chapter stands before the event of the book, like any appearance.
    assert_eq!(
        marked(&bo.books[1]),
        [("Wiedersehen", true), ("Rat", false)]
    );
    let count = courses.figures.iter().find(|f| f.id == "bo").expect("Bo");
    assert_eq!(count.appearances, 3);

    let ada = folder
        .figure_course_with(Some("ada"), &mentions)
        .course
        .expect("Ada");
    assert_eq!(
        marked(&ada.books[0]),
        [("Anfang", false), ("Fund", false), ("Mitte", false)]
    );
    // The chapter only mentions Bo; Ada stands there with a link and stays a real appearance.
    assert_eq!(
        marked(&ada.books[1]),
        [("Wiedersehen", false), ("Rat", false)]
    );
}

#[test]
fn mentions_of_other_kinds_or_chapters_change_nothing_on_the_course() {
    let dir = small_series();
    let folder = load_series(dir.path()).expect("series");
    let plain = folder.figure_course(Some("bo"));
    let ignored = folder.figure_course_with(
        Some("bo"),
        &[
            mention("02-zwei", "fehlt.md", EntryKind::Figure, "bo"),
            mention("02-zwei", "01.md", EntryKind::Place, "bo"),
            mention("02-zwei", "01.md", EntryKind::Figure, "niemand"),
        ],
    );
    assert_eq!(ignored, plain);
    assert!(
        plain
            .course
            .iter()
            .flat_map(|c| &c.books)
            .flat_map(|b| &b.appearances)
            .all(|a| !a.mentioned_only)
    );
}
