//! The timeline of the wrapper matches what the core computes.

use writer_ffi::{SeriesError, TimelineItemKind, TimelineTrackKind, load_timeline};
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &std::path::Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

#[test]
fn the_timeline_matches_the_core() {
    let root = reihe_pfad();
    let core = writer_model::load_series(&root).expect("core").timeline();
    let timeline = load_timeline(path_string(&root)).expect("wrapper");

    assert_eq!(timeline.slots as usize, core.slots);
    assert_eq!(timeline.tracks.len(), core.tracks.len());
    for (track, core_track) in timeline.tracks.iter().zip(&core.tracks) {
        assert_eq!(track.id, core_track.id);
        assert_eq!(track.name, core_track.name);
    }
    assert_eq!(timeline.tracks[0].kind, TimelineTrackKind::Figure);
    assert_eq!(
        timeline.tracks.last().expect("rest").kind,
        TimelineTrackKind::Rest
    );
    assert!(
        timeline
            .tracks
            .iter()
            .any(|t| t.kind == TimelineTrackKind::Thread)
    );

    assert_eq!(timeline.items.len(), core.items.len());
    for (item, core_item) in timeline.items.iter().zip(&core.items) {
        assert_eq!(item.name, core_item.name);
        assert_eq!(item.first_day, core_item.date.as_ref().map(|d| d.first));
        assert_eq!(item.last_day, core_item.date.as_ref().map(|d| d.last));
        assert_eq!(item.date_text, core_item.date_text);
        assert_eq!(item.told_in, core_item.told_in);
        assert_eq!(item.slot.map(|s| s as usize), core_item.slot);
        assert_eq!(item.scene, core_item.scene);
        assert_eq!(
            (item.slot_part as usize, item.slot_parts as usize),
            (core_item.slot_part, core_item.slot_parts)
        );
        assert_eq!(
            item.tracks.iter().map(|&t| t as usize).collect::<Vec<_>>(),
            core_item.tracks
        );
        assert_eq!(
            item.book_folder,
            core_item.place.as_ref().map(|p| p.book.clone())
        );
        assert_eq!(
            item.chapter_file,
            core_item.place.as_ref().and_then(|p| p.chapter.clone())
        );
    }
    // Every chapter names its own file, so a click can open it.
    let chapters: Vec<_> = timeline
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::Chapter)
        .collect();
    assert_eq!(chapters.len(), 6);
    assert!(
        chapters
            .iter()
            .all(|c| c.book_folder.is_some() && c.chapter_file.is_some())
    );
    assert!(
        timeline
            .items
            .iter()
            .any(|i| i.kind == TimelineItemKind::Event)
    );

    assert_eq!(timeline.books.len(), core.books.len());
    for (book, core_book) in timeline.books.iter().zip(&core.books) {
        assert_eq!(book.folder, core_book.folder);
        assert_eq!(book.label, core_book.label);
        assert_eq!(book.first_slot as usize, core_book.first_slot);
        assert_eq!(book.slots as usize, core_book.slots);
    }
    assert_eq!(timeline.ticks.len(), core.ticks.len());
    for (tick, core_tick) in timeline.ticks.iter().zip(&core.ticks) {
        assert_eq!((tick.day, &tick.label), (core_tick.day, &core_tick.label));
    }
}

#[test]
fn a_scene_names_its_number_and_its_part_of_the_slot() {
    let dir = tempfile::tempdir().expect("temp folder");
    let book = dir.path().join("baende/01-eins");
    std::fs::create_dir_all(book.join("manuskript")).expect("book folder");
    std::fs::write(dir.path().join("reihe.yml"), "titel: R\n").expect("reihe.yml");
    std::fs::write(book.join("band.yml"), "band: 1\ntitel: Eins\n").expect("band.yml");
    std::fs::write(
        book.join("manuskript/01.md"),
        "Eins.\n\n---\n\n<!-- datum: 2026-06-20 -->\nZwei.\n",
    )
    .expect("chapter");
    let timeline = load_timeline(path_string(dir.path())).expect("timeline");
    let scenes: Vec<_> = timeline
        .items
        .iter()
        .map(|i| (i.kind, i.scene, i.slot, i.slot_part, i.slot_parts))
        .collect();
    assert_eq!(
        scenes,
        [
            (TimelineItemKind::Scene, Some(1), Some(0), 0, 2),
            (TimelineItemKind::Scene, Some(2), Some(0), 1, 2),
        ]
    );
    assert_eq!(timeline.items[0].first_day, None);
    assert!(timeline.items[1].first_day.is_some());
}

#[test]
fn a_missing_folder_is_an_error_with_text() {
    let dir = tempfile::tempdir().expect("temp folder");
    let missing = dir.path().join("fehlt");
    let error = load_timeline(path_string(&missing)).expect_err("no folder");
    assert_eq!(error, SeriesError::NotAFolder);
    assert!(!error.to_string().is_empty());

    let error = load_timeline(path_string(dir.path())).expect_err("no reihe.yml");
    assert_eq!(error, SeriesError::NoSeriesFile);
}

/// Measures the timeline of a large generated series: one book with 2,000
/// chapters and 20,000 events on the same day without anyone taking part, so
/// they all lie on one track. Runs only on request:
/// `ZEITSTRAHL_ORDNER=<folder> cargo test -p writer-ffi --test zeitstrahl -- --ignored --nocapture`.
/// With `ZEITSTRAHL_ORDNER` the series stays in that folder, to open it in the app.
#[test]
#[ignore = "measurement, runs only on request"]
fn a_large_series_loads_its_timeline() {
    const CHAPTERS: usize = 2_000;
    const EVENTS: usize = 20_000;
    let temp = tempfile::tempdir().expect("temp folder");
    let root = match std::env::var_os("ZEITSTRAHL_ORDNER") {
        Some(folder) => std::path::PathBuf::from(folder),
        None => temp.path().to_path_buf(),
    };
    let book = root.join("baende/01-grosser-band/manuskript");
    let events = root.join("almanach/ereignisse");
    std::fs::create_dir_all(&book).expect("book folder");
    std::fs::create_dir_all(&events).expect("events folder");
    std::fs::write(root.join("reihe.yml"), "titel: Große Reihe\n").expect("reihe.yml");
    std::fs::write(
        root.join("baende/01-grosser-band/band.yml"),
        "band: 1\ntitel: Großer Band\n",
    )
    .expect("band.yml");
    for chapter in 1..=CHAPTERS {
        std::fs::write(
            book.join(format!("{chapter:04}-kapitel.md")),
            format!(
                "---\ntitel: Kapitel {chapter}\nerzaehlzeit:\n  beginn: 1488-04-01\n  ende: 1488-04-02\n---\nText.\n"
            ),
        )
        .expect("chapter");
    }
    for event in 1..=EVENTS {
        std::fs::write(
            events.join(format!("{event:05}-ereignis.md")),
            format!("---\nname: Ereignis {event}\ndatum: 1488-04-01\n---\n"),
        )
        .expect("event");
    }

    let began = std::time::Instant::now();
    let timeline = load_timeline(path_string(&root)).expect("timeline");
    let elapsed = began.elapsed();
    println!(
        "Zeitstrahl: {} Einträge auf {} Spuren in {:.2} s geladen ({})",
        timeline.items.len(),
        timeline.tracks.len(),
        elapsed.as_secs_f64(),
        root.display()
    );
    assert_eq!(timeline.items.len(), CHAPTERS + EVENTS);
    assert_eq!(timeline.slots as usize, CHAPTERS);
    // Every event has a date and lies on the one track for items without
    // anyone taking part, so the measurement really fills one track.
    let events: Vec<_> = timeline
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::Event)
        .collect();
    assert_eq!(events.len(), EVENTS);
    assert!(events.iter().all(|e| e.first_day.is_some()));
    assert!(events.iter().all(|e| e.tracks.len() == 1));
    assert_eq!(timeline.tracks.len(), 1);
}
