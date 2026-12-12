//! The courses of the figures in the wrapper match what the core computes.

use writer_ffi::{CourseLineKind, SeriesError, TimelineItemKind, load_figure_courses};
use writer_model::testdaten::reihe_pfad;
use writer_model::{HistoryKind, ItemKind};

fn path_string(path: &std::path::Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

#[test]
fn the_courses_match_the_core() {
    let root = reihe_pfad();
    let core = writer_model::load_series(&root)
        .expect("core")
        .figure_courses();
    let courses = load_figure_courses(path_string(&root)).expect("wrapper");

    assert_eq!(courses.len(), core.len());
    assert!(!courses.is_empty());
    let mut appearances = 0;
    let mut states = 0;
    let mut lines = 0;
    for (course, core_course) in courses.iter().zip(&core) {
        assert_eq!(course.id, core_course.id);
        assert_eq!(course.name, core_course.name);
        assert_eq!(course.books.len(), core_course.books.len());
        for (book, core_book) in course.books.iter().zip(&core_course.books) {
            assert_eq!(book.folder, core_book.folder);
            assert_eq!(book.label, core_book.label);
            assert_eq!(book.date_text, core_book.date_text);
            assert_eq!(book.state_known, core_book.state_known);
            same_appearances(&book.appearances, &core_book.appearances);
            appearances += book.appearances.len();

            assert_eq!(book.states.len(), core_book.states.len());
            for (state, core_state) in book.states.iter().zip(&core_book.states) {
                assert_eq!(state.statement, core_state.statement);
                assert_eq!(state.value, core_state.value);
                assert_eq!(state.certain, core_state.certain);
                assert_eq!(state.changed, core_state.changed);
                assert_eq!(state.start_text, core_state.start_text);
                assert_eq!(state.source, core_state.source);
                assert_eq!(state.line as usize, core_state.line);
                states += 1;
            }
            assert_eq!(book.within.len(), core_book.within.len());
            for (line, core_line) in book.within.iter().zip(&core_book.within) {
                assert_eq!(
                    line.kind == CourseLineKind::At,
                    core_line.kind == HistoryKind::At
                );
                assert_eq!(line.statement, core_line.statement);
                assert_eq!(line.value, core_line.value);
                assert_eq!(line.start_text, core_line.start_text);
                assert_eq!(line.source, core_line.source);
                assert_eq!(line.line as usize, core_line.line);
                lines += 1;
            }
        }
        same_appearances(&course.elsewhere, &core_course.elsewhere);
    }
    // The test series has all of them, so every mapping above ran.
    assert!(appearances > 0 && states > 0 && lines > 0);
    assert!(courses.iter().any(|c| !c.elsewhere.is_empty()));
    assert!(
        courses
            .iter()
            .flat_map(|c| &c.books)
            .flat_map(|b| &b.states)
            .any(|s| s.changed)
    );

    // A chapter names its own file, so a click can open it.
    let bernadette = courses
        .iter()
        .find(|c| c.id == "bernadette")
        .expect("bernadette");
    let first = &bernadette.books[0].appearances[0];
    assert_eq!(first.kind, TimelineItemKind::Chapter);
    assert_eq!(first.book_folder.as_deref(), Some("01-steuerpruefung"));
    assert_eq!(first.chapter_file.as_deref(), Some("00-prolog.md"));
}

fn same_appearances(
    appearances: &[writer_ffi::CourseAppearance],
    core: &[writer_model::CourseAppearance],
) {
    assert_eq!(appearances.len(), core.len());
    for (appearance, core) in appearances.iter().zip(core) {
        assert_eq!(
            appearance.kind == TimelineItemKind::Event,
            core.kind == ItemKind::Event
        );
        assert_eq!(appearance.name, core.name);
        assert_eq!(appearance.date_text, core.date_text);
        assert_eq!(appearance.told_in, core.told_in);
        assert_eq!(
            appearance.book_folder,
            core.place.as_ref().map(|p| p.book.clone())
        );
        assert_eq!(
            appearance.chapter_file,
            core.place.as_ref().and_then(|p| p.chapter.clone())
        );
    }
}

#[test]
fn a_missing_folder_is_an_error() {
    let dir = tempfile::tempdir().expect("temp folder");
    let missing = dir.path().join("fehlt");
    let error = load_figure_courses(path_string(&missing)).expect_err("no folder");
    assert_eq!(error, SeriesError::NotAFolder);
    assert!(!error.to_string().is_empty());

    let error = load_figure_courses(path_string(dir.path())).expect_err("no reihe.yml");
    assert_eq!(error, SeriesError::NoSeriesFile);
}
