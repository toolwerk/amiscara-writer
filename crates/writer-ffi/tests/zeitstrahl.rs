//! The timeline of the wrapper matches what the core computes.

use std::path::Path;

use writer_ffi::{
    SeriesError, SeriesTimeline, TimelineItemKind, TimelineTrackKind, load_timeline,
    load_timeline_at_once_in, load_timeline_in,
};
use writer_index::MentionIndex;
use writer_model::ChapterMention;
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

/// The timeline with the index in a folder of its own, never in the cache of the user.
fn load_in(root: &Path, cache: &tempfile::TempDir) -> Result<SeriesTimeline, SeriesError> {
    load_timeline_in(&path_string(root), Some(cache.path()))
}

/// The certain mentions the index in `cache` holds for the series in `root`.
fn mentions(root: &Path, cache: &Path) -> Vec<ChapterMention> {
    let index = MentionIndex::open(cache, root).expect("index");
    index.certain_names().expect("names")
}

/// The timeline leaves the wiki-links of the index out, as loading reads them already; with
/// them it would be the same.
#[test]
fn the_links_of_the_index_change_nothing_on_the_timeline() {
    let root = reihe_pfad();
    let cache = tempfile::tempdir().expect("cache");
    load_in(&root, &cache).expect("wrapper");
    let index = MentionIndex::open(cache.path(), &root).expect("index");
    let names = index.certain_names().expect("names");
    let places = index.certain_places().expect("places");
    assert!(places.len() > names.len(), "the series has links");
    let folder = writer_model::load_series(&root).expect("core");
    let timeline = folder.timeline_with(&names);
    assert_eq!(timeline, folder.timeline_with(&places));
}

#[test]
fn the_timeline_matches_the_core() {
    let root = reihe_pfad();
    let cache = tempfile::tempdir().expect("cache");
    let timeline = load_in(&root, &cache).expect("wrapper");
    assert_eq!(timeline.mention_problem, "");
    let mentions = mentions(&root, cache.path());
    assert!(!mentions.is_empty());
    let core = writer_model::load_series(&root)
        .expect("core")
        .timeline_with(&mentions);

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
            item.mentioned_only
                .iter()
                .map(|&t| t as usize)
                .collect::<Vec<_>>(),
            core_item.mentioned_only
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
    let cache = tempfile::tempdir().expect("cache");
    let timeline = load_in(dir.path(), &cache).expect("timeline");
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

/// A series with the figure Bo, named in the only chapter without a link.
fn series_naming_bo(dir: &Path) {
    let book = dir.join("baende/01-eins");
    std::fs::create_dir_all(book.join("manuskript")).expect("book folder");
    std::fs::create_dir_all(dir.join("almanach/figuren")).expect("almanac");
    std::fs::write(dir.join("reihe.yml"), "titel: R\n").expect("reihe.yml");
    std::fs::write(book.join("band.yml"), "band: 1\ntitel: Eins\n").expect("band.yml");
    std::fs::write(book.join("manuskript/01.md"), "Bo kam.\n").expect("chapter");
    std::fs::write(dir.join("almanach/figuren/bo.md"), "---\nname: Bo\n---\n").expect("bo");
}

#[test]
fn a_chapter_that_names_a_figure_lies_on_its_track_as_only_mentioned() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let timeline = load_in(dir.path(), &cache).expect("timeline");
    assert_eq!(timeline.mention_problem, "");
    let names: Vec<_> = timeline.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Bo"]);
    assert_eq!(timeline.items[0].tracks, [0]);
    assert_eq!(timeline.items[0].mentioned_only, [0]);
}

#[test]
fn an_index_that_cannot_be_used_leaves_the_mentions_out_and_says_why() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    // The index must not lie in the series.
    let inside = dir.path().join("cache");
    let timeline = load_timeline_in(&path_string(dir.path()), Some(&inside)).expect("timeline");
    assert!(!timeline.mention_problem.is_empty());
    assert_eq!(timeline.tracks[0].kind, TimelineTrackKind::Rest);
    assert!(timeline.items[0].mentioned_only.is_empty());
    assert!(!inside.exists());

    let timeline = load_timeline_in(&path_string(dir.path()), None).expect("timeline");
    assert_eq!(
        timeline.mention_problem,
        "Das System nennt keinen Ordner für den Index."
    );
}

/// On the first opening the index is empty: the timeline comes at once without mentions and
/// says they are pending; the waiting load brings them, and from then on the timeline at
/// once is the same.
#[test]
fn an_empty_index_gives_the_timeline_at_once_and_the_mentions_follow() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(dir.path());

    let first = load_timeline_at_once_in(&path, Some(cache.path())).expect("at once");
    assert!(first.mentions_pending);
    assert_eq!(first.mention_problem, "");
    assert_eq!(first.tracks[0].kind, TimelineTrackKind::Rest);
    assert!(first.items[0].mentioned_only.is_empty());
    assert!(
        MentionIndex::open(cache.path(), dir.path())
            .expect("index")
            .is_empty()
            .expect("empty"),
        "the timeline at once reads no chapter into the index"
    );

    let full = load_in(dir.path(), &cache).expect("waiting");
    assert!(!full.mentions_pending);
    assert_eq!(full.items[0].mentioned_only, [0]);

    let again = load_timeline_at_once_in(&path, Some(cache.path())).expect("at once again");
    assert_eq!(again, full);

    // A filled index that is out of date is brought up to date before the timeline comes.
    std::fs::write(
        dir.path().join("baende/01-eins/manuskript/02.md"),
        "Bo ging.\n",
    )
    .expect("second chapter");
    let later = load_timeline_at_once_in(&path, Some(cache.path())).expect("at once later");
    assert!(!later.mentions_pending);
    let mentioned: Vec<_> = later
        .items
        .iter()
        .filter(|item| item.mentioned_only == [0])
        .filter_map(|item| item.chapter_file.as_deref())
        .collect();
    assert_eq!(mentioned, ["01.md", "02.md"]);
}

/// A series without chapters has nothing to wait for, and an index that cannot be used is
/// not pending either: the timeline says why the mentions are missing.
#[test]
fn the_timeline_at_once_is_pending_only_for_an_empty_index_of_chapters() {
    let dir = tempfile::tempdir().expect("temp folder");
    std::fs::write(dir.path().join("reihe.yml"), "titel: R\n").expect("reihe.yml");
    let cache = tempfile::tempdir().expect("cache");
    let bare = load_timeline_at_once_in(&path_string(dir.path()), Some(cache.path()))
        .expect("no chapters");
    assert!(!bare.mentions_pending);
    assert_eq!(bare.mention_problem, "");

    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let inside = dir.path().join("cache");
    let timeline =
        load_timeline_at_once_in(&path_string(dir.path()), Some(&inside)).expect("timeline");
    assert!(!timeline.mentions_pending);
    assert!(!timeline.mention_problem.is_empty());
    assert!(!inside.exists());

    let timeline = load_timeline_at_once_in(&path_string(dir.path()), None).expect("timeline");
    assert!(!timeline.mentions_pending);
    assert_eq!(
        timeline.mention_problem,
        "Das System nennt keinen Ordner für den Index."
    );
}

/// An index that opens but cannot be read is not pending: the timeline says why the
/// mentions are missing instead of promising them.
#[test]
fn an_index_that_cannot_be_read_is_not_pending() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let file = MentionIndex::open(cache.path(), dir.path())
        .expect("index")
        .path()
        .to_owned();
    rusqlite::Connection::open(&file)
        .expect("database")
        .execute_batch("DROP TABLE chapter")
        .expect("drop");

    let timeline =
        load_timeline_at_once_in(&path_string(dir.path()), Some(cache.path())).expect("timeline");
    assert!(!timeline.mentions_pending);
    assert!(!timeline.mention_problem.is_empty());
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

    let cache = tempfile::tempdir().expect("cache");
    let began = std::time::Instant::now();
    let timeline = load_in(&root, &cache).expect("timeline");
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

/// While another program writes the index, the timeline at once comes without waiting, with
/// the mentions of the last finished update and pending; afterwards it is up to date.
#[test]
fn a_build_of_another_program_leaves_the_timeline_at_once_pending() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(dir.path());
    let full = load_in(dir.path(), &cache).expect("waiting");
    assert_eq!(full.items[0].mentioned_only, [0]);
    std::fs::write(
        dir.path().join("baende/01-eins/manuskript/02.md"),
        "Bo ging.\n",
    )
    .expect("second chapter");
    let file = MentionIndex::open(cache.path(), dir.path())
        .expect("index")
        .path()
        .to_owned();
    let other = rusqlite::Connection::open(&file).expect("second connection");
    other
        .execute_batch("BEGIN EXCLUSIVE; DELETE FROM chapter;")
        .expect("lock");

    let started = std::time::Instant::now();
    let pending = load_timeline_at_once_in(&path, Some(cache.path())).expect("at once");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert!(pending.mentions_pending);
    assert_eq!(pending.mention_problem, "");
    let mentioned: Vec<_> = pending
        .items
        .iter()
        .filter(|item| item.mentioned_only == [0])
        .filter_map(|item| item.chapter_file.as_deref())
        .collect();
    assert_eq!(
        mentioned,
        ["01.md"],
        "the state of the last finished update"
    );

    other.execute_batch("ROLLBACK").expect("rollback");
    let later = load_timeline_at_once_in(&path, Some(cache.path())).expect("at once later");
    assert!(!later.mentions_pending);
    let mentioned: Vec<_> = later
        .items
        .iter()
        .filter(|item| item.mentioned_only == [0])
        .filter_map(|item| item.chapter_file.as_deref())
        .collect();
    assert_eq!(mentioned, ["01.md", "02.md"]);
}

/// An index from before the write-ahead log that another program holds alone cannot even be
/// read: the timeline comes without mentions but pending, not with an error.
#[test]
fn an_old_index_held_by_another_program_is_pending() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(dir.path());
    load_in(dir.path(), &cache).expect("waiting");
    let file = MentionIndex::open(cache.path(), dir.path())
        .expect("index")
        .path()
        .to_owned();
    let other = rusqlite::Connection::open(&file).expect("second connection");
    let mode: String = other
        .query_row("PRAGMA journal_mode = DELETE", [], |row| row.get(0))
        .expect("journal mode");
    assert_eq!(mode, "delete");
    other
        .execute_batch("BEGIN EXCLUSIVE; DELETE FROM chapter;")
        .expect("lock");

    let timeline = load_timeline_at_once_in(&path, Some(cache.path())).expect("timeline");
    assert!(timeline.mentions_pending);
    assert_eq!(timeline.mention_problem, "");
    assert!(timeline.items[0].mentioned_only.is_empty());
    other.execute_batch("ROLLBACK").expect("rollback");
}

/// After a change of the almanac the index is not current: the timeline at once comes with
/// the old mentions and pending, without reading a chapter; the waiting load brings the
/// new ones, and from then on the timeline at once is current again.
#[test]
fn after_a_change_of_the_almanac_the_timeline_comes_at_once() {
    let dir = tempfile::tempdir().expect("temp folder");
    series_naming_bo(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let path = path_string(dir.path());
    load_in(dir.path(), &cache).expect("waiting");
    std::fs::write(
        dir.path().join("baende/01-eins/manuskript/02.md"),
        "Bobo ging.\n",
    )
    .expect("second chapter");
    std::fs::write(
        dir.path().join("almanach/figuren/bo.md"),
        "---\nname: Bo\naliase: [Bobo]\n---\n",
    )
    .expect("alias");
    let mentioned = |timeline: &SeriesTimeline| -> Vec<String> {
        timeline
            .items
            .iter()
            .filter(|item| item.mentioned_only == [0])
            .filter_map(|item| item.chapter_file.clone())
            .collect()
    };

    let pending = load_timeline_at_once_in(&path, Some(cache.path())).expect("at once");
    assert!(pending.mentions_pending);
    assert_eq!(pending.mention_problem, "");
    assert_eq!(mentioned(&pending), ["01.md"]);
    let index = MentionIndex::open(cache.path(), dir.path()).expect("index");
    let folder = writer_model::load_series(dir.path()).expect("series");
    assert!(
        !index.is_current(&folder).expect("current"),
        "no chapter read"
    );

    let full = load_in(dir.path(), &cache).expect("waiting");
    assert!(!full.mentions_pending);
    assert_eq!(mentioned(&full), ["01.md", "02.md"]);
    let again = load_timeline_at_once_in(&path, Some(cache.path())).expect("again");
    assert_eq!(again, full);
}
