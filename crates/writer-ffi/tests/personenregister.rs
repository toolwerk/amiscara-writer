//! The register of the figures of the wrapper matches what the core computes.

use std::path::Path;

use writer_ffi::{SeriesError, load_figure_register_in};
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
