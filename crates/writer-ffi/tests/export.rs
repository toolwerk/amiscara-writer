//! The export of the wrapper gives the files of the core and its messages.

use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;

use writer_ffi::{ExportFailure, ManuscriptLayout, export_ebook, export_manuscript};
use writer_model::testdaten::reihe_pfad;

fn root() -> String {
    reihe_pfad().to_str().expect("UTF-8 path").to_owned()
}

#[test]
fn the_manuscript_of_a_book_is_the_file_of_the_core() {
    let author = Some("Ada Autorin".to_owned());
    for (layout, core_layout) in [
        (ManuscriptLayout::NormPage, writer_export::Layout::NormPage),
        (ManuscriptLayout::Standard, writer_export::Layout::Standard),
    ] {
        let file = export_manuscript(
            root(),
            "01-steuerpruefung".into(),
            None,
            layout,
            author.clone(),
        )
        .expect("manuscript");
        let series = writer_model::load_series(&reihe_pfad()).expect("series");
        let options = writer_export::ManuscriptOptions {
            layout: core_layout,
            author: author.clone(),
        };
        let core =
            writer_export::export_book(&series, "01-steuerpruefung", &options).expect("core");
        assert_eq!(file.file_name, "01-steuerpruefung.rtf");
        assert_eq!(file.bytes, core.rtf.into_bytes());
        assert!(file.bytes.starts_with(b"{\\rtf1"));
    }
}

#[test]
fn the_manuscript_of_a_chapter_has_its_own_name() {
    let file = export_manuscript(
        root(),
        "01-steuerpruefung".into(),
        Some("01-kapitel.md".into()),
        ManuscriptLayout::Standard,
        None,
    )
    .expect("chapter");
    assert_eq!(file.file_name, "01-steuerpruefung-01-kapitel.rtf");
    assert!(file.bytes.starts_with(b"{\\rtf1"));
}

#[test]
fn the_ebook_of_a_book_is_an_archive() {
    let file = export_ebook(
        root(),
        "01-steuerpruefung".into(),
        Some("Ada Autorin".into()),
    )
    .expect("e-book");
    assert_eq!(file.file_name, "01-steuerpruefung.epub");
    assert!(file.bytes.starts_with(b"PK"));
    let mut archive = zip::ZipArchive::new(Cursor::new(&file.bytes)).expect("archive");
    let mut package = String::new();
    archive
        .by_name("OEBPS/content.opf")
        .expect("package")
        .read_to_string(&mut package)
        .expect("UTF-8");
    assert!(package.contains(">Ada Autorin</dc:creator>"), "{package}");
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

#[test]
fn a_book_without_chapters_or_text_comes_as_the_text_of_the_core() {
    let dir = tempfile::tempdir().expect("temp");
    write(dir.path(), "reihe.yml", "titel: Die Reihe\n");
    write(dir.path(), "baende/leer/band.yml", "titel: Leer\n");
    write(dir.path(), "baende/still/band.yml", "titel: Still\n");
    write(dir.path(), "baende/still/manuskript/01.md", "");
    let path = dir.path().to_str().expect("UTF-8").to_owned();

    for failure in [
        export_manuscript(
            path.clone(),
            "leer".into(),
            None,
            ManuscriptLayout::NormPage,
            None,
        )
        .expect_err("no chapters"),
        export_ebook(path.clone(), "leer".into(), None).expect_err("no chapters"),
    ] {
        assert!(matches!(failure, ExportFailure::Refused { .. }));
        assert!(failure.to_string().contains("keine Kapitel"), "{failure}");
    }
    for failure in [
        export_manuscript(
            path.clone(),
            "still".into(),
            None,
            ManuscriptLayout::Standard,
            None,
        )
        .expect_err("no text"),
        export_ebook(path, "still".into(), None).expect_err("no text"),
    ] {
        assert!(
            failure.to_string().contains("keinen Manuskripttext"),
            "{failure}"
        );
    }
}

#[test]
fn a_refusal_of_the_core_comes_as_its_text() {
    let unknown = export_manuscript(
        root(),
        "99-fehlt".into(),
        None,
        ManuscriptLayout::NormPage,
        None,
    )
    .expect_err("unknown book");
    assert!(matches!(unknown, ExportFailure::Refused { .. }));
    assert!(unknown.to_string().contains("keinen Band"), "{unknown}");

    let chapter = export_manuscript(
        root(),
        "01-steuerpruefung".into(),
        Some("99-fehlt.md".into()),
        ManuscriptLayout::NormPage,
        None,
    )
    .expect_err("unknown chapter");
    assert!(chapter.to_string().contains("kein Kapitel"), "{chapter}");

    let ebook = export_ebook(root(), "99-fehlt".into(), None).expect_err("unknown book");
    assert!(ebook.to_string().contains("keinen Band"), "{ebook}");
}

#[test]
fn a_folder_without_series_comes_as_the_text_of_the_core() {
    let dir = tempfile::tempdir().expect("temp");
    let path = dir.path().to_str().expect("UTF-8").to_owned();
    let failure = export_ebook(path, "01".into(), None).expect_err("no series");
    assert!(matches!(failure, ExportFailure::Series { .. }));
    assert!(!failure.to_string().is_empty());
}
