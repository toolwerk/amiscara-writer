//! Loads the test series in `testdaten/reich` as a whole folder.

use std::fs;
use std::path::Path;

use writer_model::testdaten::reihe_pfad;
use writer_model::{EntryKind, LinkSource, Message, Resolution, Severity, load_series};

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
    // And the link to Konrad, whose name two entries have.
    let ambiguous = |m: &&Message| m.message.starts_with("Der Verweis [[");
    let links: Vec<_> = folder.messages.iter().filter(ambiguous).collect();
    assert_eq!(links.len(), 1, "{links:?}");
    let unwanted: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| !contradiction(m) && !ambiguous(m))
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

fn bernadette() -> Resolution {
    Resolution::Entry {
        kind: EntryKind::Figure,
        id: "bernadette".to_owned(),
    }
}

#[test]
fn links_of_the_test_series_lead_to_bernadette() {
    let folder = load_series(&reihe_pfad()).expect("test series");
    // `[[Bernadette von Aktenberg|Bernadette]]` as written in the test series.
    let written = folder
        .links
        .iter()
        .find(|l| l.target == "Bernadette von Aktenberg")
        .expect("link");
    assert_eq!(written.resolved, bernadette());
    for target in [
        "Bernadette von Aktenberg",
        "Bernadette",
        "bernadette",
        "figuren/bernadette",
    ] {
        assert_eq!(folder.resolve_link(target), bernadette(), "{target}");
    }
}

#[test]
fn the_backlinks_of_bernadette_name_chapters_and_entries_with_their_line() {
    let folder = load_series(&reihe_pfad()).expect("test series");
    let entry = folder
        .entries
        .iter()
        .find(|e| e.kind == EntryKind::Figure && e.id == "bernadette")
        .expect("Bernadette");
    let backlinks: Vec<_> = folder
        .backlinks(entry)
        .into_iter()
        .map(|l| (l.from.clone(), l.line))
        .collect();
    let chapter = |file: &str| LinkSource::Chapter {
        book: "01-steuerpruefung".to_owned(),
        file: file.to_owned(),
    };
    let entry = |kind, id: &str| LinkSource::Entry {
        kind,
        id: id.to_owned(),
    };
    assert_eq!(
        backlinks,
        [
            (chapter("00-prolog.md"), 16),
            (chapter("02-kapitel.md"), 13),
            (entry(EntryKind::Figure, "konrad"), 8),
            (entry(EntryKind::Group, "reichsfinanzamt"), 7),
        ]
    );
}

#[test]
fn an_ambiguous_link_is_a_hint_and_a_missing_one_is_not() {
    let folder = load_series(&reihe_pfad()).expect("test series");
    let chapter = Path::new("baende/01-steuerpruefung/manuskript/01-kapitel.md");
    let hints: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| m.path == chapter && m.message.starts_with("Der Verweis"))
        .collect();
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert_eq!(hints[0].severity, Severity::Hint);
    assert_eq!(hints[0].line, Some(13));
    assert_eq!(
        hints[0].message,
        "Der Verweis [[Konrad von Aktenberg]] passt zu mehreren Einträgen: \
         figuren/konrad, lexikon/konrad. Writer zählt ihn bei keinem."
    );
    let konrad = folder
        .links
        .iter()
        .find(|l| l.target == "Konrad von Aktenberg")
        .expect("link to Konrad");
    assert!(matches!(&konrad.resolved, Resolution::Ambiguous(m) if m.len() == 2));
    for kind in [EntryKind::Figure, EntryKind::Term] {
        let entry = folder
            .entries
            .iter()
            .find(|e| e.kind == kind && e.id == "konrad")
            .expect("Konrad");
        assert!(folder.backlinks(entry).is_empty(), "{kind:?}");
    }

    let missing = folder
        .links
        .iter()
        .find(|l| l.target == "Amt der Ämter")
        .expect("link without entry");
    assert_eq!(missing.resolved, Resolution::Missing);
    assert!(
        !folder
            .messages
            .iter()
            .any(|m| m.message.contains("Amt der Ämter"))
    );
}

#[test]
fn chapters_and_books_of_the_test_series_have_their_words() {
    let root = reihe_pfad();
    let folder = load_series(&root).expect("load");
    for book in &folder.books {
        for chapter in &book.chapters {
            let path = root
                .join("baende")
                .join(&book.folder)
                .join("manuskript")
                .join(&chapter.file);
            let text = std::fs::read_to_string(&path).expect("chapter");
            assert!(chapter.words > 0, "{}", path.display());
            assert_eq!(
                chapter.words,
                writer_model::manuscript_words(&text),
                "{}",
                path.display()
            );
            // The whole file has at least the words of its manuscript text.
            assert!(chapter.words <= writer_model::count_words(&text));
        }
        let sum: u64 = book.chapters.iter().map(|c| c.words).sum();
        assert_eq!(book.words(), sum);
    }
}
