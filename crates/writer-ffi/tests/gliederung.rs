//! The outline of the wrapper matches what the core loads.

use writer_ffi::{DashStyle, QuoteStyle, SeriesError, SeriesTypography, Severity, load_series};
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
        assert_eq!(book.story_start, core_book.story_time.start);
        assert_eq!(book.story_end, core_book.story_time.end);

        assert_eq!(book.chapters.len(), folder.chapters.len());
        for (chapter, file) in book.chapters.iter().zip(&folder.chapters) {
            assert_eq!(chapter.file, file.file);
            assert_eq!(chapter.number, file.chapter.number);
            assert_eq!(chapter.title, file.chapter.title);
            assert_eq!(chapter.stage, file.chapter.stage.map(Into::into));
            assert_eq!(chapter.scenes.len(), file.scenes.len());
            for (scene, core_scene) in chapter.scenes.iter().zip(&file.scenes) {
                assert_eq!(scene.number, core_scene.number);
                assert_eq!(scene.opening, core_scene.opening_text);
                let mark = u64::from(file.byte_order_mark);
                assert_eq!(scene.cursor + mark, core_scene.opening.editor.start as u64);
            }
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
    let scenes: Vec<_> = outline.books[0]
        .chapters
        .iter()
        .map(|c| c.scenes.len())
        .collect();
    assert_eq!(scenes, [1, 2, 2]);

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
fn the_outline_carries_the_typography_of_the_series() {
    let outline = load_series(path_string(&reihe_pfad())).expect("wrapper");
    assert_eq!(
        outline.typography,
        SeriesTypography {
            quotes: QuoteStyle::German,
            dash: DashStyle::EnDash,
        }
    );
}

#[test]
fn a_series_file_with_errors_turns_typography_off() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("reihe.yml"), "titel: [kaputt\n").expect("write");
    let outline = load_series(path_string(dir.path())).expect("wrapper");
    assert_eq!(outline.title, None);
    assert_eq!(
        outline.typography,
        SeriesTypography {
            quotes: QuoteStyle::Off,
            dash: DashStyle::Off,
        }
    );
}

#[test]
fn every_typography_value_is_passed_on() {
    use writer_model::{Dash, Quotes, Typography};
    let cases = [
        (Quotes::Off, QuoteStyle::Off, Dash::Off, DashStyle::Off),
        (
            Quotes::German,
            QuoteStyle::German,
            Dash::EnDash,
            DashStyle::EnDash,
        ),
        (
            Quotes::French,
            QuoteStyle::French,
            Dash::EmDash,
            DashStyle::EmDash,
        ),
        (Quotes::Swiss, QuoteStyle::Swiss, Dash::Off, DashStyle::Off),
    ];
    for (quotes, quote_style, dash, dash_style) in cases {
        assert_eq!(
            SeriesTypography::from(Typography { quotes, dash }),
            SeriesTypography {
                quotes: quote_style,
                dash: dash_style,
            }
        );
    }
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

/// The app loads a chapter without its byte order mark; the cursor of a scene must point
/// at the same place in that text, while the core counts the mark as one unit.
#[test]
fn scene_cursors_count_the_text_without_a_byte_order_mark() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    std::fs::write(root.join("reihe.yml"), "titel: Reihe\n").expect("write");
    let manuscript = root.join("baende/01-band/manuskript");
    std::fs::create_dir_all(&manuscript).expect("folders");
    std::fs::write(root.join("baende/01-band/band.yml"), "titel: Band\n").expect("write");
    let body = "# Ä\r\n\r\nEins.\r\n\r\n---\r\n\r\nZwei 😀.\r\n\r\n***\r\n\r\nDrei.\r\n";
    std::fs::write(manuscript.join("mit.md"), format!("\u{feff}{body}")).expect("write");
    std::fs::write(manuscript.join("ohne.md"), body).expect("write");

    let outline = load_series(path_string(root)).expect("wrapper");
    let chapters = &outline.books[0].chapters;
    assert_eq!(chapters.len(), 2);
    // What the editor sees: line breaks as one unit, UTF-16, no byte order mark.
    let editor_text: Vec<u16> = body.replace("\r\n", "\n").encode_utf16().collect();
    for chapter in chapters {
        let cursors: Vec<u64> = chapter.scenes.iter().map(|s| s.cursor).collect();
        let expected: Vec<u64> = ["Eins.", "Zwei", "Drei."]
            .iter()
            .map(|word| {
                let needle: Vec<u16> = word.encode_utf16().collect();
                editor_text
                    .windows(needle.len())
                    .position(|w| w == needle.as_slice())
                    .expect("word") as u64
            })
            .collect();
        assert_eq!(cursors, expected, "{}", chapter.file);
    }
}

#[test]
fn a_book_carries_its_story_time_and_a_chapter_its_last_change() {
    use std::time::{Duration, SystemTime};

    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    std::fs::write(root.join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
    let book = root.join("baende").join("01-band");
    let manuscript = book.join("manuskript");
    std::fs::create_dir_all(&manuscript).expect("folders");
    std::fs::write(
        book.join("band.yml"),
        "titel: Der Band\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n",
    )
    .expect("band.yml");
    let open_book = root.join("baende").join("02-offen");
    std::fs::create_dir_all(open_book.join("manuskript")).expect("folders");
    std::fs::write(open_book.join("band.yml"), "titel: Offen\n").expect("band.yml");

    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let new = old + Duration::from_secs(86_400);
    for (name, time) in [("01.md", old), ("02.md", new)] {
        let path = manuscript.join(name);
        std::fs::write(&path, "Ein Satz.\n").expect("chapter");
        std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_modified(time)
            .expect("set time");
    }

    let outline = load_series(path_string(root)).expect("wrapper");
    let first = &outline.books[0];
    assert_eq!(first.story_start.as_deref(), Some("2026-05"));
    assert_eq!(first.story_end.as_deref(), Some("2026-06"));
    let times: Vec<_> = first.chapters.iter().map(|c| c.modified).collect();
    assert_eq!(times, [Some(old), Some(new)]);

    let second = &outline.books[1];
    assert_eq!(second.story_start, None);
    assert_eq!(second.story_end, None);
}
