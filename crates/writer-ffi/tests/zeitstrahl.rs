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
fn a_missing_folder_is_an_error_with_text() {
    let dir = tempfile::tempdir().expect("temp folder");
    let missing = dir.path().join("fehlt");
    let error = load_timeline(path_string(&missing)).expect_err("no folder");
    assert_eq!(error, SeriesError::NotAFolder);
    assert!(!error.to_string().is_empty());

    let error = load_timeline(path_string(dir.path())).expect_err("no reihe.yml");
    assert_eq!(error, SeriesError::NoSeriesFile);
}
