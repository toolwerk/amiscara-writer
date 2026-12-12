//! The course of a figure in the wrapper matches what the core computes.

use writer_ffi::{CourseLineKind, SeriesError, TimelineItemKind, load_figure_course};
use writer_model::testdaten::reihe_pfad;
use writer_model::{HistoryKind, ItemKind};

fn path_string(path: &std::path::Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

#[test]
fn the_courses_match_the_core() {
    let root = reihe_pfad();
    let series = writer_model::load_series(&root).expect("core");
    let ids: Vec<String> = series
        .figure_course(None)
        .figures
        .into_iter()
        .map(|f| f.id)
        .collect();
    assert!(!ids.is_empty());

    let mut appearances = 0;
    let mut states = 0;
    let mut within = 0;
    let mut elsewhere = 0;
    let mut changed = false;
    for id in &ids {
        let core = series.figure_course(Some(id));
        let courses = load_figure_course(path_string(&root), Some(id.clone())).expect("wrapper");

        assert_eq!(courses.figures.len(), core.figures.len());
        for (figure, core_figure) in courses.figures.iter().zip(&core.figures) {
            assert_eq!(figure.id, core_figure.id);
            assert_eq!(figure.name, core_figure.name);
            assert_eq!(figure.appearances as usize, core_figure.appearances);
        }

        let course = courses.course.expect("course");
        let core_course = core.course.expect("core course");
        assert_eq!(&course.id, id);
        assert_eq!(course.id, core_course.id);
        assert_eq!(course.name, core_course.name);

        assert_eq!(course.lines.len(), core_course.lines.len());
        for (line, core_line) in course.lines.iter().zip(&core_course.lines) {
            assert_eq!(
                line.kind == CourseLineKind::At,
                core_line.kind == HistoryKind::At
            );
            assert_eq!(line.statement, core_line.statement);
            assert_eq!(line.value, core_line.value);
            assert_eq!(line.start_text, core_line.start_text);
            assert_eq!(line.source, core_line.source);
            assert_eq!(line.line as usize, core_line.line);
        }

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
                assert_eq!(state.line as usize, core_state.line);
                assert_eq!(state.named as usize, core_state.named);
                assert_eq!(state.certain, core_state.certain);
                assert_eq!(state.changed, core_state.changed);
                // Every index leads to a line the wrapper passed on.
                assert!((state.line as usize) < course.lines.len());
                assert!((state.named as usize) < course.lines.len());
                changed |= state.changed;
                states += 1;
            }
            assert_eq!(
                book.within
                    .iter()
                    .map(|&at| at as usize)
                    .collect::<Vec<_>>(),
                core_book.within
            );
            assert!(
                book.within
                    .iter()
                    .all(|&at| (at as usize) < course.lines.len())
            );
            within += book.within.len();
        }
        same_appearances(&course.elsewhere, &core_course.elsewhere);
        elsewhere += course.elsewhere.len();
    }
    // The test series has all of them, so every mapping above ran.
    assert!(appearances > 0 && states > 0 && within > 0 && elsewhere > 0 && changed);

    // A chapter names its own file, so a click can open it.
    let bernadette = load_figure_course(path_string(&root), Some("bernadette".to_owned()))
        .expect("wrapper")
        .course
        .expect("course");
    let first = &bernadette.books[0].appearances[0];
    assert_eq!(first.kind, TimelineItemKind::Chapter);
    assert_eq!(first.book_folder.as_deref(), Some("01-steuerpruefung"));
    assert_eq!(first.chapter_file.as_deref(), Some("00-prolog.md"));
}

#[test]
fn without_a_figure_the_first_with_an_appearance_is_shown() {
    let root = path_string(&reihe_pfad());
    let courses = load_figure_course(root.clone(), None).expect("wrapper");
    assert_eq!(courses.figures.len(), 8);
    // Adalbert comes first and takes part in an event.
    assert_eq!(courses.course.expect("course").id, "adalbert");
    let courses = load_figure_course(root, Some("gibt-es-nicht".to_owned())).expect("wrapper");
    assert_eq!(courses.course.expect("course").id, "adalbert");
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
    let error = load_figure_course(path_string(&missing), None).expect_err("no folder");
    assert_eq!(error, SeriesError::NotAFolder);
    assert!(!error.to_string().is_empty());

    let error = load_figure_course(path_string(dir.path()), None).expect_err("no reihe.yml");
    assert_eq!(error, SeriesError::NoSeriesFile);
}
