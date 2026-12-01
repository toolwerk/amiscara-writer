//! The outline of the wrapper matches what the core loads.

use writer_ffi::{SeriesError, Severity, load_series};
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &std::path::Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

#[test]
fn the_outline_matches_the_core() {
    let root = reihe_pfad();
    let core = writer_model::load_series(&root).expect("core");
    let outline = load_series(path_string(&root)).expect("wrapper");

    assert_eq!(
        outline.title,
        core.series.as_ref().map(|series| series.title.clone())
    );
    assert!(outline.title.as_deref().is_some_and(|t| !t.is_empty()));

    assert_eq!(outline.books.len(), core.books.len());
    for (book, folder) in outline.books.iter().zip(&core.books) {
        assert_eq!(book.folder, folder.folder);
        let core_book = folder.book.as_ref().expect("band.yml");
        assert_eq!(book.number, core_book.number);
        assert_eq!(book.title.as_deref(), Some(core_book.title.as_str()));
        assert_eq!(book.status, core_book.status.clone().map(Into::into));

        assert_eq!(book.chapters.len(), folder.chapters.len());
        for (chapter, file) in book.chapters.iter().zip(&folder.chapters) {
            assert_eq!(chapter.file, file.file);
            assert_eq!(chapter.number, file.chapter.number);
            assert_eq!(chapter.title, file.chapter.title);
            assert_eq!(chapter.stage, file.chapter.stage.map(Into::into));
        }
    }
    let shape: Vec<_> = outline
        .books
        .iter()
        .map(|b| (b.folder.as_str(), b.chapters.len()))
        .collect();
    assert_eq!(
        shape,
        [
            ("01-steuerpruefung", 3),
            ("02-ring-und-fundbuero", 2),
            ("07-heldenquest", 1)
        ]
    );

    assert_eq!(outline.messages.len(), core.messages.len());
    for (message, core_message) in outline.messages.iter().zip(&core.messages) {
        assert_eq!(message.text, core_message.to_string());
        assert_eq!(message.severity, core_message.severity.into());
        assert_eq!(message.line, core_message.line.map(|line| line as u64));
        assert_eq!(
            std::path::Path::new(&message.path),
            core_message.path.as_path()
        );
    }
    assert!(
        outline
            .messages
            .iter()
            .all(|m| m.severity != Severity::Error)
    );
}

#[test]
fn a_missing_path_is_not_a_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("fehlt");
    let err = load_series(path_string(&missing)).expect_err("no folder");
    assert_eq!(err, SeriesError::NotAFolder);
    assert_eq!(
        err.to_string(),
        writer_model::LoadError::NotAFolder.to_string()
    );
}

#[test]
fn an_empty_folder_has_no_series_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let err = load_series(path_string(dir.path())).expect_err("no reihe.yml");
    assert_eq!(err, SeriesError::NoSeriesFile);
    assert_eq!(
        err.to_string(),
        writer_model::LoadError::NoSeriesFile.to_string()
    );
}

#[test]
fn a_read_error_keeps_the_reason() {
    let core = writer_model::LoadError::Read("kaputt".to_owned());
    let err = SeriesError::from(core.clone());
    assert_eq!(
        err,
        SeriesError::Read {
            reason: "kaputt".to_owned()
        }
    );
    assert_eq!(err.to_string(), core.to_string());
}
