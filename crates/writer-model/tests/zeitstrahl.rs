//! The timeline of a series: tracks, dates and places in the order of publication.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::testdaten::reihe_pfad;
use writer_model::{ItemKind, REST_TRACK, Timeline, TimelineItem, TrackKind, load_series};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

fn series(reihe: &str) -> TempDir {
    let dir = TempDir::new().expect("temp folder");
    write(dir.path(), "reihe.yml", reihe);
    dir
}

fn timeline(dir: &TempDir) -> Timeline {
    load_series(dir.path()).expect("series").timeline()
}

fn item<'a>(timeline: &'a Timeline, name: &str) -> &'a TimelineItem {
    timeline
        .items
        .iter()
        .find(|item| item.name == name)
        .unwrap_or_else(|| panic!("kein Eintrag {name}"))
}

/// The names of the tracks `item` lies on.
fn tracks_of<'a>(timeline: &'a Timeline, item: &TimelineItem) -> Vec<&'a str> {
    item.tracks
        .iter()
        .map(|&at| timeline.tracks[at].name.as_str())
        .collect()
}

#[test]
fn the_test_series_has_tracks_per_figure_and_thread() {
    let timeline = load_series(&reihe_pfad()).expect("series").timeline();
    let tracks: Vec<_> = timeline
        .tracks
        .iter()
        .map(|t| (t.kind, t.id.as_str()))
        .collect();
    assert_eq!(
        tracks,
        [
            (TrackKind::Figure, "adalbert"),
            (TrackKind::Figure, "bernadette"),
            (TrackKind::Figure, "brunhilde"),
            (TrackKind::Figure, "fafnir"),
            (TrackKind::Figure, "finn"),
            (TrackKind::Figure, "gunhart"),
            (TrackKind::Thread, "fundsache-ring"),
            (TrackKind::Rest, ""),
        ]
    );
    assert_eq!(timeline.tracks.last().expect("rest").name, REST_TRACK);

    assert_eq!(timeline.slots, 6);
    let books: Vec<_> = timeline
        .books
        .iter()
        .map(|b| (b.label.as_str(), b.first_slot, b.slots))
        .collect();
    assert_eq!(
        books,
        [("Band 1", 0, 3), ("Band 2", 3, 2), ("Band 7", 5, 1)]
    );

    // Chapters first, in the order of the books, each in its slot.
    let chapters: Vec<_> = timeline
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Chapter)
        .collect();
    assert_eq!(chapters.len(), 6);
    for (slot, chapter) in chapters.iter().enumerate() {
        assert_eq!(chapter.slot, Some(slot), "{}", chapter.name);
    }

    // `pov`, a link and the source of the figure all lead to the same track once.
    let b = item(&timeline, "Platzhalter B");
    assert_eq!(
        tracks_of(&timeline, b),
        ["Bernadette von Aktenberg", "Fafnir der Unversicherte"]
    );
    assert_eq!(b.told_in, "Band 1, Kapitel 2");
    assert_eq!(b.date_text, "1. Juni 2026 n.A. bis 30. Juni 2026 n.A.");
    let place = b.place.as_ref().expect("place");
    assert_eq!(place.book, "01-steuerpruefung");
    assert_eq!(place.chapter.as_deref(), Some("02-kapitel.md"));

    // The prolog has no `pov`; the link and the source put it on the track.
    let prolog = item(&timeline, "Prolog");
    assert_eq!(tracks_of(&timeline, prolog), ["Bernadette von Aktenberg"]);
    assert_eq!(prolog.told_in, "Band 1, Prolog");

    // The source of the thread names the chapter.
    let c = item(&timeline, "Platzhalter C");
    assert_eq!(
        tracks_of(&timeline, c),
        ["Brunhilde Stempelfroh", "Fundsache Ring"]
    );

    // An event lies on the tracks of its participants, without a source it has no slot.
    let commission = item(&timeline, "Aktenfurt-Untersuchungskommission");
    assert_eq!(commission.kind, ItemKind::Event);
    assert_eq!(tracks_of(&timeline, commission), ["Adalbert von Aktenberg"]);
    assert_eq!(commission.date_text, "15. Juli 2026 n.A.");
    assert_eq!(commission.slot, None);
    assert_eq!(commission.place, None);
    assert_eq!(commission.told_in, "");

    // An event without participants and thread lies on the rest.
    let feast = item(&timeline, "Stempelfest");
    assert_eq!(tracks_of(&timeline, feast), [REST_TRACK]);

    let ticks: Vec<_> = timeline.ticks.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(ticks, ["2026 n.A.", "2027 n.A."]);
    let first = timeline
        .items
        .iter()
        .filter_map(|i| i.date.as_ref())
        .map(|d| d.first)
        .min()
        .expect("dates");
    assert_eq!(
        timeline.ticks[0].day, first,
        "the first mark is the first day"
    );
    assert!(timeline.ticks[1].day > first);
}

const BOOK_1: &str = "band: 1\ntitel: Eins\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n";

fn small_series() -> TempDir {
    let dir = series("titel: R\n");
    let root = dir.path();
    write(root, "baende/01-eins/band.yml", BOOK_1);
    write(
        root,
        "baende/01-eins/manuskript/01.md",
        "---\ntitel: Anfang\nkapitel: 1\npov: Ada\n---\nText.\n",
    );
    write(
        root,
        "baende/01-eins/manuskript/02.md",
        "---\nkapitel: 2\nerzaehlzeit:\n  beginn: 2026-06-03\n---\nText mit [[Faden]].\n",
    );
    write(root, "baende/02-zwei/band.yml", "band: 2\ntitel: Zwei\n");
    write(
        root,
        "baende/02-zwei/manuskript/01.md",
        "---\nkapitel: Epilog\n---\nText.\n",
    );
    write(root, "baende/03-leer/band.yml", "band: 3\ntitel: Drei\n");
    write(root, "almanach/figuren/ada.md", "---\nname: Ada\n---\n");
    write(root, "almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    write(
        root,
        "almanach/straenge/faden.md",
        "---\nname: Faden\n---\n\nBeginnt mit [[Fund]].\n",
    );
    write(
        root,
        "almanach/ereignisse/fund.md",
        "---\nname: Fund\ndatum: 2026-05-10\nende: 2026-05-12\nbeteiligte: [Ada, Niemand]\nquelle: [\"Band 2\", \"Band 1, Kapitel 2\"]\n---\n",
    );
    write(
        root,
        "almanach/ereignisse/rat.md",
        "---\nname: Rat\nbeteiligte: [Bo]\nquelle: [\"Band 2\"]\n---\n\nGehört zu [[Faden]].\n",
    );
    write(
        root,
        "almanach/ereignisse/sage.md",
        "---\nname: Sage\ndatum: 2026-05-20\nquelle: [\"mündlich\", \"Band 3\"]\n---\n",
    );
    write(
        root,
        "almanach/ereignisse/zug.md",
        "---\nname: Zug\nquelle: [\"Band 3\", \"Band 2\"]\n---\n",
    );
    dir
}

#[test]
fn chapters_take_the_story_time_of_their_book_and_their_own_first() {
    let timeline = timeline(&small_series());
    assert_eq!(
        item(&timeline, "Anfang").date_text,
        "1. Mai 2026 bis 30. Juni 2026"
    );
    let second = item(&timeline, "Kapitel 2");
    assert_eq!(second.date_text, "3. Juni 2026");
    assert_eq!(second.told_in, "Band 1, Kapitel 2");
    // Neither the chapter nor its book has a story time.
    let epilogue = item(&timeline, "Epilog");
    assert_eq!(epilogue.date, None);
    assert_eq!(epilogue.date_text, "");
    assert_eq!(epilogue.told_in, "Band 2, Epilog");
    assert_eq!(tracks_of(&timeline, epilogue), [REST_TRACK]);
}

#[test]
fn events_stand_at_their_source_and_on_their_threads() {
    let timeline = timeline(&small_series());
    assert_eq!(timeline.slots, 3);

    // The source with a chapter counts before the one with a book only; the thread links
    // to the event; a participant without an entry gives no track.
    let find = item(&timeline, "Fund");
    assert_eq!(find.told_in, "Band 1, Kapitel 2");
    assert_eq!(find.slot, Some(1));
    assert_eq!(find.date_text, "10. Mai 2026 bis 12. Mai 2026");
    assert_eq!(tracks_of(&timeline, find), ["Ada", "Faden"]);

    // A source with a book only stands at its first chapter; the event links to the thread.
    let council = item(&timeline, "Rat");
    assert_eq!(council.slot, Some(2));
    assert_eq!(council.date, None);
    assert_eq!(tracks_of(&timeline, council), ["Bo", "Faden"]);
    let place = council.place.as_ref().expect("place");
    assert_eq!(
        (place.book.as_str(), place.chapter.as_deref()),
        ("02-zwei", None)
    );

    // A book without chapters has no slot.
    let saga = item(&timeline, "Sage");
    assert_eq!(saga.told_in, "Band 3");
    assert_eq!(saga.slot, None);
    assert!(saga.place.is_some());

    // A link in a chapter puts it on the track of the thread.
    assert_eq!(
        tracks_of(&timeline, item(&timeline, "Kapitel 2")),
        ["Faden"]
    );

    // A book with chapters counts before one without, whatever the order of the sources.
    let both = item(&timeline, "Zug");
    assert_eq!(both.told_in, "Band 2");
    assert_eq!(both.slot, Some(2));

    let empty = &timeline.books[2];
    assert_eq!(
        (empty.label.as_str(), empty.first_slot, empty.slots),
        ("Band 3", 3, 0)
    );
}

#[test]
fn without_a_calendar_nothing_has_a_date() {
    let dir = small_series();
    write(dir.path(), "reihe.yml", "titel: R\nkalender: fehlt.md\n");
    let timeline = timeline(&dir);
    assert!(
        timeline
            .items
            .iter()
            .all(|i| i.date.is_none() && i.date_text.is_empty())
    );
    assert!(timeline.ticks.is_empty());
    // Tracks and slots need no calendar.
    assert_eq!(item(&timeline, "Fund").slot, Some(1));
    assert_eq!(tracks_of(&timeline, item(&timeline, "Anfang")), ["Ada"]);
}

#[test]
fn an_empty_series_has_an_empty_timeline() {
    let timeline = timeline(&series("titel: R\n"));
    assert_eq!(timeline, Timeline::default());
}

#[test]
fn many_years_get_few_marks() {
    let dir = series("titel: R\n");
    write(
        dir.path(),
        "almanach/ereignisse/lang.md",
        "---\nname: Lang\ndatum: 1000\nende: 2000\n---\n",
    );
    let timeline = timeline(&dir);
    assert!(
        timeline.ticks.len() <= writer_model::MAX_TICKS,
        "{}",
        timeline.ticks.len()
    );
    assert!(timeline.ticks.len() >= 6);
    assert_eq!(timeline.ticks[0].label, "1000");
    assert!(timeline.ticks.windows(2).all(|w| w[0].day < w[1].day));
}
