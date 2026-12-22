//! The register of the figures of the wrapper matches what the core computes.

use std::path::Path;

use writer_ffi::{SeriesError, load_figure_register_at_once_in, load_figure_register_in};
use writer_index::MentionIndex;
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

#[test]
fn the_register_matches_the_core() {
    let root = reihe_pfad();
    let cache = tempfile::tempdir().expect("cache");
    let register =
        load_figure_register_in(&path_string(&root), Some(cache.path())).expect("wrapper");
    assert_eq!(register.mention_problem, "");

    let index = MentionIndex::open(cache.path(), &root).expect("index");
    let mentions = index.certain_places().expect("places");
    let core = writer_model::load_series(&root)
        .expect("core")
        .figure_register(&mentions);

    assert_eq!(register.figures.len(), core.figures.len());
    assert!(register.figures.iter().any(|f| !f.books.is_empty()));
    for (wrapped, figure) in register.figures.iter().zip(&core.figures) {
        assert_eq!(wrapped.id, figure.id);
        assert_eq!(wrapped.name, figure.name);
        assert_eq!(wrapped.life, figure.life);
        assert_eq!(wrapped.mentions as usize, figure.mentions);
        assert_eq!(wrapped.books.len(), figure.books.len());
        for (b, book) in wrapped.books.iter().zip(&figure.books) {
            assert_eq!(b.folder, book.folder);
            assert_eq!(b.label, book.label);
            assert_eq!(b.title, book.title);
            let chapters: Vec<_> = b
                .chapters
                .iter()
                .map(|c| (c.file.as_str(), c.name.as_str(), c.mentions as usize))
                .collect();
            let expected: Vec<_> = book
                .chapters
                .iter()
                .map(|c| (c.file.as_str(), c.name.as_str(), c.mentions))
                .collect();
            assert_eq!(chapters, expected);
        }
    }
}

#[test]
fn without_an_index_the_figures_stand_without_books() {
    let register = load_figure_register_in(&path_string(&reihe_pfad()), None).expect("wrapper");
    assert!(!register.mention_problem.is_empty());
    assert!(!register.figures.is_empty());
    assert!(
        register
            .figures
            .iter()
            .all(|f| f.books.is_empty() && f.mentions == 0)
    );
}

#[test]
fn a_missing_folder_is_an_error() {
    let dir = tempfile::tempdir().expect("dir");
    let missing = dir.path().join("fehlt");
    let result: Result<_, SeriesError> = load_figure_register_in(&path_string(&missing), None);
    assert!(result.is_err());
}

/// While another program writes the index, the register comes with the mentions of the
/// last finished update and pending: at once without waiting, and after the time the index
/// waits with waiting. Afterwards it is up to date.
#[test]
fn a_build_of_another_program_leaves_the_register_pending() {
    let root = reihe_pfad();
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(&root);
    let full = load_figure_register_in(&path, Some(cache.path())).expect("register");
    assert!(!full.mentions_pending);
    let file = MentionIndex::open(cache.path(), &root)
        .expect("index")
        .path()
        .to_owned();
    // A second update would change nothing; the meta row makes it rebuild everything.
    let other = rusqlite::Connection::open(&file).expect("second connection");
    other
        .execute_batch("DELETE FROM meta; BEGIN EXCLUSIVE; DELETE FROM chapter;")
        .expect("lock");

    let started = std::time::Instant::now();
    let at_once = load_figure_register_at_once_in(&path, Some(cache.path())).expect("at once");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert!(at_once.mentions_pending);
    assert_eq!(at_once.mention_problem, "");
    assert_eq!(at_once.figures, full.figures);

    let waited = load_figure_register_in(&path, Some(cache.path())).expect("waiting");
    assert!(waited.mentions_pending);
    assert_eq!(waited.figures, full.figures);

    other.execute_batch("ROLLBACK").expect("rollback");
    // Without the row of the names the index is not current: the waiting load rebuilds it.
    let later = load_figure_register_in(&path, Some(cache.path())).expect("later");
    assert!(!later.mentions_pending);
    assert_eq!(later.figures, full.figures);
}

/// After a change of the almanac the register at once comes with the old mentions and
/// pending; the waiting load brings the new ones.
#[test]
fn after_a_change_of_the_almanac_the_register_comes_at_once() {
    let dir = tempfile::tempdir().expect("temp folder");
    let root = dir.path();
    let write = |file: &str, text: &str| {
        let file = root.join(file);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("folders");
        std::fs::write(file, text).expect("write");
    };
    write("reihe.yml", "titel: R\n");
    write("baende/01-eins/band.yml", "band: 1\ntitel: Eins\n");
    write("baende/01-eins/manuskript/01.md", "Bo kam.\n");
    write("baende/01-eins/manuskript/02.md", "Bobo ging.\n");
    write("almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(root);
    let chapters = |register: &writer_ffi::FigureRegister| -> Vec<String> {
        register.figures[0]
            .books
            .iter()
            .flat_map(|book| book.chapters.iter().map(|c| c.file.clone()))
            .collect()
    };
    let first = load_figure_register_in(&path, Some(cache.path())).expect("register");
    assert_eq!(chapters(&first), ["01.md"]);
    write(
        "almanach/figuren/bo.md",
        "---\nname: Bo\naliase: [Bobo]\n---\n",
    );

    let at_once = load_figure_register_at_once_in(&path, Some(cache.path())).expect("at once");
    assert!(at_once.mentions_pending);
    assert_eq!(chapters(&at_once), ["01.md"]);
    let full = load_figure_register_in(&path, Some(cache.path())).expect("waiting");
    assert!(!full.mentions_pending);
    assert_eq!(chapters(&full), ["01.md", "02.md"]);
    let again = load_figure_register_at_once_in(&path, Some(cache.path())).expect("again");
    assert!(!again.mentions_pending);
}
