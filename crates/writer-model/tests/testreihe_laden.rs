//! Loads the test series in `testdaten/reich` as a whole folder.

use std::fs;

use writer_model::testdaten::reihe_pfad;
use writer_model::{EntryKind, Severity, load_series};

#[test]
fn the_test_series_loads_without_errors() {
    let root = reihe_pfad();
    let folder = load_series(&root).expect("test series");

    // Only gaps are wanted in the test series.
    let unwanted: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Error || !m.message.starts_with("Lücke"))
        .map(ToString::to_string)
        .collect();
    assert!(unwanted.is_empty(), "{}", unwanted.join("\n"));
    assert!(folder.series.is_some());

    let books: Vec<_> = folder
        .books
        .iter()
        .map(|b| (b.folder.as_str(), b.book.is_some(), b.chapters.len()))
        .collect();
    assert_eq!(
        books,
        [
            ("01-steuerpruefung", true, 3),
            ("02-ring-und-fundbuero", true, 2),
            ("07-heldenquest", true, 1)
        ]
    );

    // Every file of a type folder became an entry.
    for kind in EntryKind::ALL {
        let files = fs::read_dir(root.join("almanach").join(kind.folder()))
            .expect("type folder")
            .map(|item| item.expect("item").path())
            .filter(|path| path.extension().is_some_and(|e| e == "md"))
            .count();
        let entries = folder.entries.iter().filter(|e| e.kind == kind).count();
        assert!(files > 0, "{}", kind.folder());
        assert_eq!(entries, files, "{}", kind.folder());
    }
}

#[test]
fn chapters_of_the_test_series_have_their_scenes() {
    let folder = load_series(&reihe_pfad()).expect("test series");
    let book = folder
        .books
        .iter()
        .find(|b| b.folder == "01-steuerpruefung")
        .expect("book");
    let scenes: Vec<(&str, Vec<&str>)> = book
        .chapters
        .iter()
        .map(|c| {
            let openings = c.scenes.iter().map(|s| s.opening_text.as_str()).collect();
            (c.file.as_str(), openings)
        })
        .collect();
    assert_eq!(scenes[0].0, "00-prolog.md");
    assert_eq!(scenes[0].1.len(), 1);
    assert_eq!(scenes[1].0, "01-kapitel.md");
    assert_eq!(scenes[1].1.len(), 2, "the notes are no third scene");
    assert_eq!(
        scenes[2],
        (
            "02-kapitel.md",
            vec![
                "Die erste Szene besteht nur aus Prüftext und verlinkt…",
                "Die zweite Szene enthält den Genitiv Fafnirs und verweist…",
            ]
        )
    );
}
