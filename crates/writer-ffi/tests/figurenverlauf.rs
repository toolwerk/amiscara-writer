//! The course of a figure in the wrapper matches what the core computes.

use std::fs;
use std::path::Path;

use writer_ffi::{
    CourseLineKind, FigureCourses, SeriesError, TimelineItemKind, load_figure_course_at_once_in,
    load_figure_course_in,
};
use writer_index::{EntryRef, MentionDecision, MentionIndex, Places, render_decisions};
use writer_model::testdaten::reihe_pfad;
use writer_model::{EntryKind, HistoryKind, ItemKind};

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

/// The course with the index in a folder of its own, never in the cache of the user.
fn load(
    root: &Path,
    figure: Option<&str>,
    cache: &tempfile::TempDir,
) -> Result<FigureCourses, SeriesError> {
    load_figure_course_in(&path_string(root), figure, Some(cache.path()))
}

#[test]
fn the_courses_match_the_core() {
    let root = reihe_pfad();
    let cache = tempfile::tempdir().expect("cache");
    load(&root, None, &cache).expect("wrapper");
    let mentions = MentionIndex::open(cache.path(), &root)
        .expect("index")
        .certain_names()
        .expect("names");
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
        let core = series.figure_course_with(Some(id), &mentions);
        let courses = load(&root, Some(id), &cache).expect("wrapper");
        assert_eq!(courses.mention_problem, "");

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
    let bernadette = load(&root, Some("bernadette"), &cache)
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
    let root = reihe_pfad();
    let cache = tempfile::tempdir().expect("cache");
    let courses = load(&root, None, &cache).expect("wrapper");
    assert_eq!(courses.figures.len(), 8);
    // Adalbert comes first and takes part in an event.
    assert_eq!(courses.course.expect("course").id, "adalbert");
    let courses = load(&root, Some("gibt-es-nicht"), &cache).expect("wrapper");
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
        assert_eq!(appearance.mentioned_only, core.mentioned_only);
        assert!(!appearance.mentioned_only || appearance.kind == TimelineItemKind::Chapter);
    }
}

#[test]
fn a_missing_folder_is_an_error() {
    let dir = tempfile::tempdir().expect("temp folder");
    let missing = dir.path().join("fehlt");
    let cache = tempfile::tempdir().expect("cache");
    let error = load(&missing, None, &cache).expect_err("no folder");
    assert_eq!(error, SeriesError::NotAFolder);
    assert!(!error.to_string().is_empty());

    let error = load(dir.path(), None, &cache).expect_err("no reihe.yml");
    assert_eq!(error, SeriesError::NoSeriesFile);
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    fs::write(path, text).expect("write");
}

/// "Tann" may mean Greta and Jost Tann: a suggestion in chapter 1, confirmed for Jost in
/// chapter 2; "Greta" in chapter 3 surely means Greta; chapter 4 is told by Jost.
fn series_with_tanns(root: &Path) {
    write(root, "reihe.yml", "titel: Hafen\n");
    write(
        root,
        "almanach/figuren/greta.md",
        "---\nname: Greta Tann\n---\n",
    );
    write(
        root,
        "almanach/figuren/jost.md",
        "---\nname: Jost Tann\n---\n",
    );
    write(root, "baende/band-1/band.yml", "band: 1\ntitel: Eins\n");
    write(root, "baende/band-1/manuskript/01.md", "Tann schwieg.\n");
    write(root, "baende/band-1/manuskript/02.md", "Tann ging.\n");
    write(root, "baende/band-1/manuskript/03.md", "Greta kam.\n");
    write(
        root,
        "baende/band-1/manuskript/04.md",
        "---\npov: Jost Tann\n---\nText.\n",
    );
    let decision = MentionDecision {
        place: Places::new("Tann ging.\n").at(&(0..4)),
        entry: Some(EntryRef {
            kind: EntryKind::Figure,
            id: "jost".to_owned(),
        }),
        file: "baende/band-1/manuskript/02.md".to_owned(),
    };
    write(
        root,
        "pruefung/erwaehnungen.yml",
        &render_decisions(&[decision]),
    );
}

/// Chapter files and `mentioned_only` of the appearances of `figure`.
fn chapters_of(courses: &FigureCourses) -> Vec<(&str, bool)> {
    courses
        .course
        .iter()
        .flat_map(|course| &course.books)
        .flat_map(|book| &book.appearances)
        .map(|a| (a.chapter_file.as_deref().unwrap_or(""), a.mentioned_only))
        .collect()
}

#[test]
fn certain_and_confirmed_mentions_count_suggestions_do_not() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_with_tanns(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let jost = load(dir.path(), Some("jost"), &cache).expect("Jost");
    assert_eq!(jost.mention_problem, "");
    assert_eq!(chapters_of(&jost), [("02.md", true), ("04.md", false)]);
    let greta = load(dir.path(), Some("greta"), &cache).expect("Greta");
    assert_eq!(chapters_of(&greta), [("03.md", true)]);
    let counts: Vec<_> = greta.figures.iter().map(|f| f.appearances).collect();
    assert_eq!(counts, [1, 2]);
}

#[test]
fn an_index_that_cannot_be_used_leaves_the_mentions_out_and_says_why() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_with_tanns(dir.path());
    // The index must not lie in the series.
    let inside = dir.path().join("cache");
    let courses = load_figure_course_in(&path_string(dir.path()), Some("jost"), Some(&inside))
        .expect("course");
    assert!(!courses.mention_problem.is_empty());
    // What is written down stays.
    assert_eq!(chapters_of(&courses), [("04.md", false)]);
    assert!(!inside.exists());

    let courses =
        load_figure_course_in(&path_string(dir.path()), Some("jost"), None).expect("course");
    assert_eq!(
        courses.mention_problem,
        "Das System nennt keinen Ordner für den Index."
    );
    assert_eq!(chapters_of(&courses), [("04.md", false)]);
}

/// While another program writes the index, the course comes with the mentions of the last
/// finished update and pending (#382, replaces decision 3 of #372).
#[test]
fn a_build_of_another_program_leaves_the_course_pending() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_with_tanns(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let jost = load(dir.path(), Some("jost"), &cache).expect("Jost");
    assert_eq!(chapters_of(&jost), [("02.md", true), ("04.md", false)]);
    write(dir.path(), "baende/band-1/manuskript/05.md", "Jost kam.\n");
    let file = MentionIndex::open(cache.path(), dir.path())
        .expect("index")
        .path()
        .to_owned();
    let other = rusqlite::Connection::open(&file).expect("second connection");
    other
        .execute_batch("BEGIN EXCLUSIVE; DELETE FROM chapter;")
        .expect("lock");

    let at_once =
        load_figure_course_at_once_in(&path_string(dir.path()), Some("jost"), Some(cache.path()))
            .expect("at once while locked");
    assert!(at_once.mentions_pending);
    assert_eq!(at_once.mention_problem, "");
    assert_eq!(chapters_of(&at_once), [("02.md", true), ("04.md", false)]);
    let waited = load(dir.path(), Some("jost"), &cache).expect("waiting while locked");
    assert!(waited.mentions_pending);
    assert_eq!(chapters_of(&waited), [("02.md", true), ("04.md", false)]);
    other.execute_batch("ROLLBACK").expect("rollback");

    let later = load(dir.path(), Some("jost"), &cache).expect("later");
    assert!(!later.mentions_pending);
    assert_eq!(
        chapters_of(&later),
        [("02.md", true), ("04.md", false), ("05.md", true)]
    );
}

/// After a change of the almanac the course comes at once with the old mentions and
/// pending, without reading a chapter; the waiting load brings the new ones. A figure that
/// is gone leaves no trace.
#[test]
fn after_a_change_of_the_almanac_the_course_comes_at_once() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_with_tanns(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(dir.path());
    let before = load(dir.path(), Some("jost"), &cache).expect("Jost");
    let mentioned: Vec<_> = chapters_of(&before)
        .into_iter()
        .filter(|(_, only)| *only)
        .collect();
    assert!(!mentioned.is_empty(), "Jost is only mentioned somewhere");
    write(dir.path(), "baende/band-1/manuskript/05.md", "Jo kam.\n");
    write(
        dir.path(),
        "almanach/figuren/jost.md",
        "---\nname: Jost Tann\naliase: [Jo]\n---\n",
    );
    fs::remove_file(dir.path().join("almanach/figuren/greta.md")).expect("greta gone");

    let at_once =
        load_figure_course_at_once_in(&path, Some("jost"), Some(cache.path())).expect("at once");
    assert!(at_once.mentions_pending);
    assert_eq!(at_once.mention_problem, "");
    assert!(at_once.figures.iter().all(|f| f.id != "greta"));
    assert!(!chapters_of(&at_once).contains(&("05.md", true)));
    // The last state of the mentions stays until the index is rebuilt.
    assert!(
        mentioned
            .iter()
            .all(|chapter| chapters_of(&at_once).contains(chapter))
    );
    let index = MentionIndex::open(cache.path(), dir.path()).expect("index");
    assert!(
        !index
            .is_current(&writer_model::load_series(dir.path()).expect("series"))
            .expect("current")
    );

    let waited = load(dir.path(), Some("jost"), &cache).expect("waiting");
    assert!(!waited.mentions_pending);
    assert!(chapters_of(&waited).contains(&("05.md", true)));
    let again =
        load_figure_course_at_once_in(&path, Some("jost"), Some(cache.path())).expect("again");
    assert!(!again.mentions_pending);
    assert_eq!(chapters_of(&again), chapters_of(&waited));
}
