//! Loads the test series in `testdaten/reich` as a whole folder.

use std::fs;
use std::path::Path;

use writer_model::testdaten::reihe_pfad;
use writer_model::{EntryKind, Message, Severity, load_series};

#[test]
fn the_test_series_loads_without_errors() {
    let root = reihe_pfad();
    let folder = load_series(&root).expect("test series");

    // Only gaps and the contradiction of the ages of Bernadette are wanted in the test
    // series.
    let contradiction = |m: &&Message| {
        m.path == Path::new("almanach/figuren/bernadette.md")
            && m.message.starts_with("Widerspruch:")
    };
    let contradictions: Vec<_> = folder.messages.iter().filter(contradiction).collect();
    assert_eq!(contradictions.len(), 1, "{contradictions:?}");
    assert_eq!(contradictions[0].severity, Severity::Hint);
    assert!(contradictions[0].message.contains("`Alter` am `Band 1`"));
    let unwanted: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| !contradiction(m))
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
fn the_state_of_a_figure_in_a_book() {
    let folder = load_series(&reihe_pfad()).expect("test series");
    let bernadette = folder
        .entries
        .iter()
        .find(|e| e.kind == EntryKind::Figure && e.id == "bernadette")
        .expect("Bernadette");
    let state = folder.state(bernadette, "Band 2").expect("state");
    let job = state
        .iter()
        .find(|s| s.statement == "Beruf")
        .expect("Beruf");
    assert_eq!(
        (job.value.as_str(), job.certain),
        ("Reichsfinanzamt, fest angestellt", true)
    );
    assert_eq!(job.start_text, "Band 2");
    assert!(folder.history(bernadette).expect("history").len() == 6);
    assert!(folder.state(bernadette, "Band 9").is_err());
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
