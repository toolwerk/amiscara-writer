//! What a scene says about itself in a comment line at its start: messages when loading,
//! dates in the calendar, moving scenes and counting words.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::reorder::{ReorderError, move_scene_in};
use writer_model::{
    Calendar, Scene, SeriesFolder, Severity, StorySpan, load_series, manuscript_text,
    manuscript_words, move_scene_out, read_scenes,
};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

/// A series with the Gregorian calendar and one chapter.
fn series(chapter: &str) -> (TempDir, SeriesFolder) {
    let dir = TempDir::new().expect("temp folder");
    write(dir.path(), "reihe.yml", "titel: Probe\n");
    let book = "band: 1\ntitel: Eins\nerzaehlzeit:\n  beginn: 1488-04\n  ende: 1488-06\n";
    write(dir.path(), "baende/01-eins/band.yml", book);
    write(dir.path(), "baende/01-eins/manuskript/01-hafen.md", chapter);
    let folder = load_series(dir.path()).expect("series");
    (dir, folder)
}

fn scenes(folder: &SeriesFolder) -> &[Scene] {
    &folder.books[0].chapters[0].scenes
}

/// The place each scene of `text` names.
fn places(text: &str) -> Vec<Option<String>> {
    read_scenes(text)
        .into_iter()
        .map(|scene| scene.info.and_then(|info| info.place))
        .collect()
}

#[test]
fn dates_are_read_in_the_calendar_and_errors_name_their_line() {
    let chapter = "---\ntitel: Hafen\n---\n\n<!-- datum: 1488-04-02 -->\nEins.\n\n---\n\n\
        <!-- datum: 1488-05-01; ende: 1488-05-03 -->\nZwei.\n\n---\n\n\
        <!-- ort: Kai; datum: 1488-13-01 -->\nDrei.\n\n---\n\n\
        <!-- ende: Ende Band 1 -->\nVier.\n\n---\n\n\
        <!-- datum: 1488-05-03; ende: 1488-05-01 -->\nFünf.\n\n---\n\nSechs.\n\n---\n\n\
        <!-- datum: 1488-05-01; ende: 1488-05-32 -->\nSieben.\n";
    let (_dir, folder) = series(chapter);
    let calendar = folder.calendar.as_ref().expect("calendar");
    let anchors = folder.anchors();
    let days = |scene: &Scene| match folder.scene_story_span(scene, &anchors) {
        StorySpan::Span(span) => format!(
            "{} - {}",
            calendar.format(span.first),
            calendar.format(span.last)
        ),
        other => format!("{other:?}"),
    };
    let found: Vec<String> = scenes(&folder).iter().map(days).collect();
    assert_eq!(
        found,
        [
            "2. April 1488 - 2. April 1488",
            "1. Mai 1488 - 3. Mai 1488",
            "Unreadable",
            "1. Juni 1488 - 30. Juni 1488",
            "Unreadable",
            "Missing",
            "Unreadable",
        ]
    );
    let messages: Vec<_> = folder
        .messages
        .iter()
        .map(|m| (m.severity, m.line, m.field.as_deref()))
        .collect();
    assert_eq!(
        messages,
        [
            (Severity::Hint, Some(15), Some("datum")),
            (Severity::Hint, Some(34), Some("ende")),
        ]
    );
    let shown = folder.messages[0].to_string();
    assert!(
        shown.starts_with("baende/01-eins/manuskript/01-hafen.md: Zeile 15, Feld `datum`: "),
        "{shown}"
    );
}

#[test]
fn notes_and_scenes_without_a_line_give_no_message() {
    let chapter = "<!-- Datum: 31.13. prüfen -->\nEins.\n\n---\n\n\
        <!-- datum: noch offen -->\nZwei.\n\n---\n\n\
        <!-- TODO: Ort und Datum klären (1488?) -->\nDrei.\n\n---\n\n\
        <!-- ort: ein Ort, den es nicht gibt; perspektive: niemand; laune: 7 -->\nVier.\n\n\
        ---\n\nFünf.\n";
    let (_dir, folder) = series(chapter);
    assert!(folder.messages.is_empty(), "{:?}", folder.messages);
    let anchors = folder.anchors();
    for scene in scenes(&folder) {
        let span = folder.scene_story_span(scene, &anchors);
        assert_eq!(span, StorySpan::Missing);
    }
}

#[test]
fn a_file_with_many_unreadable_dates_has_a_limited_number_of_messages() {
    let scene = "<!-- datum: 1488-13-01; ende: 1488-14-01 -->\nText.\n\n---\n\n";
    let (_dir, folder) = series(&scene.repeat(80));
    assert_eq!(folder.messages.len(), 101);
    assert_eq!(
        folder.messages[100].message,
        "Weitere Meldungen zu dieser Datei werden ausgelassen."
    );
    // The other hints about the file count too.
    let head = "---\ntitel: Hafen\nerzaehlzeit:\n  beginn: 1488-13\n  ende: 1488-14\n---\n";
    for (scenes, messages) in [(48, 98), (49, 100), (50, 101), (80, 101)] {
        let (_dir, folder) = series(&format!("{head}{}", scene.repeat(scenes)));
        assert_eq!(folder.messages.len(), messages, "{scenes}");
        let of_book = |field: &str| field.starts_with("erzaehlzeit");
        let fields = folder.messages.iter().filter_map(|m| m.field.as_deref());
        assert_eq!(fields.filter(|field| of_book(field)).count(), 2);
    }
}

const CHAPTER: &str = "---\ntitel: Hafen\n---\n\n# Hafen\n\n> Motto\n\n\
    <!-- ort: Kai -->\nEins.\n\n---\n\n\
    <!-- ort: Mole -->\n<!-- Notiz -->\n\nZwei.\n\n---\n\nDrei.\n";

#[test]
fn the_line_moves_with_its_scene_within_the_chapter() {
    let some = |place: &str| Some(place.to_owned());
    assert_eq!(places(CHAPTER), [some("Kai"), some("Mole"), None]);
    let words = manuscript_words(CHAPTER);
    for (from, to, wanted) in [
        (1, 2, [some("Mole"), some("Kai"), None]),
        (1, 3, [some("Mole"), None, some("Kai")]),
        (2, 1, [some("Mole"), some("Kai"), None]),
        (3, 1, [None, some("Kai"), some("Mole")]),
        (2, 3, [some("Kai"), None, some("Mole")]),
    ] {
        let moved = move_scene_in(CHAPTER, from, to).expect("move");
        assert_eq!(places(&moved), wanted, "{from} -> {to}");
        assert_eq!(manuscript_words(&moved), words);
        assert!(moved.starts_with("---\ntitel: Hafen\n---\n\n# Hafen\n\n> Motto\n\n"));
        let back = move_scene_in(&moved, to, from).expect("back");
        assert_eq!(back, CHAPTER, "{from} -> {to}");
    }
}

#[test]
fn a_line_right_below_the_motto_needs_a_blank_line_to_move() {
    let chapter = |blank: &str| {
        format!("# Hafen\n\n> Motto\n{blank}<!-- ort: Kai -->\nEins.\n\n---\n\nZwei.\n")
    };
    assert_eq!(move_scene_in(&chapter(""), 1, 2), Err(ReorderError::Scenes));
    assert!(move_scene_in(&chapter("\n"), 1, 2).is_ok());
}

#[test]
fn the_line_moves_with_its_scene_into_another_chapter() {
    let other = "# Mole\n\n<!-- ort: Turm -->\nVier.\n";
    let some = |place: &str| Some(place.to_owned());
    for (from, left, place) in [
        (1, [some("Mole"), None], "Kai"),
        (2, [some("Kai"), None], "Mole"),
    ] {
        for to in [1, 2] {
            let (source, target) = move_scene_out(CHAPTER, from, other, to).expect("move");
            assert_eq!(places(&source), left, "{from} -> {to}");
            let mut wanted = vec![some("Turm")];
            wanted.insert(to as usize - 1, some(place));
            assert_eq!(places(&target), wanted, "{from} -> {to}");
        }
    }
    // Into a chapter with only a head.
    let (_, target) = move_scene_out(CHAPTER, 1, "# Leer\n", 1).expect("move");
    assert_eq!(target, "# Leer\n\n<!-- ort: Kai -->\nEins.\n");
    let (_, target) = move_scene_out(CHAPTER, 1, "# Leer\n\n<!-- Notiz -->\n", 1).expect("move");
    assert_eq!(places(&target), [some("Kai")]);
    // A line prepared for a scene still to be written does not count for the moved one.
    for from in [1, 3] {
        for place in ["Turm", "Kai"] {
            let planned = format!("# Leer\n\n<!-- ort: {place} -->\n");
            assert_eq!(
                move_scene_out(CHAPTER, from, &planned, 1),
                Err(ReorderError::PlannedScene)
            );
        }
    }
}

#[test]
fn a_date_of_many_blanks_is_not_read() {
    let calendar = Calendar::gregorian();
    let anchors = writer_model::Anchors::default();
    let date = |blanks: usize| format!("7.{}Mai 1488", " ".repeat(blanks));
    assert!(calendar.parse_date(&date(400), &anchors).is_ok());
    let error = calendar
        .parse_date(&date(500), &anchors)
        .expect_err("too long");
    assert_eq!(error.to_string(), "Das Datum ist länger als 500 Zeichen.");
}

#[test]
fn the_line_is_no_manuscript_and_counts_no_words() {
    let without = CHAPTER
        .replace("<!-- ort: Kai -->\n", "")
        .replace("<!-- ort: Mole -->\n<!-- Notiz -->\n\n", "");
    assert_eq!(manuscript_words(CHAPTER), manuscript_words(&without));
    let text = manuscript_text(CHAPTER);
    assert!(!text.contains("ort:") && !text.contains("<!--"), "{text}");
}

#[test]
fn the_calendar_knows_every_form_of_a_date() {
    // Every form has a digit, so none is taken for a note.
    let calendar = Calendar::gregorian();
    let (_dir, folder) = series("Eins.\n");
    for date in [
        "1488",
        "1488-04",
        "7. Mai 1488",
        "um 1488",
        "Band 1",
        "Ende Band 1",
    ] {
        assert!(
            calendar.parse_date(date, &folder.anchors()).is_ok(),
            "{date}"
        );
        let text = format!("<!-- datum: {date} -->\nEins.\n");
        let info = read_scenes(&text).remove(0).info.expect("info");
        assert_eq!(info.story_time.start.as_deref(), Some(date));
    }
}
