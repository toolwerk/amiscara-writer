//! The timeline of a series: tracks, dates and places in the order of publication.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::testdaten::reihe_pfad;
use writer_model::{
    ChapterMention, EntryKind, ItemKind, MAX_SCENE_ITEMS, MAX_SCENE_PLACES, REST_TRACK, Timeline,
    TimelineItem, TrackKind, load_series,
};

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

/// A series with one book, the figures Ada, Bo and Cy, the thread Faden and the chapter
/// `text` with the front matter `head`.
fn series_with_scenes(head: &str, text: &str) -> TempDir {
    let dir = series("titel: R\n");
    let root = dir.path();
    write(root, "baende/01-eins/band.yml", BOOK_1);
    write(
        root,
        "baende/01-eins/manuskript/01.md",
        &format!("---\nkapitel: 1\ntitel: Hafen\n{head}---\n\n{text}"),
    );
    write(
        root,
        "baende/01-eins/manuskript/02.md",
        "---\nkapitel: 2\n---\nEins.\n\n---\n\n<!-- ort: Turm -->\nZwei.\n",
    );
    write(root, "almanach/figuren/ada.md", "---\nname: Ada\n---\n");
    write(root, "almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    write(
        root,
        "almanach/figuren/cy.md",
        "---\nname: Cy\nquelle: [\"Band 1, Kapitel 1\"]\n---\n",
    );
    write(
        root,
        "almanach/straenge/faden.md",
        "---\nname: Faden\n---\n",
    );
    dir
}

const THREE_SCENES: &str = "# Hafen\n\nEins.\n\n---\n\n\
    <!-- perspektive: Bo; ort: Kai; datum: 2026-06-20 -->\nZwei.\n\n---\n\n\
    Drei mit [[Faden]].\n";

#[test]
fn scenes_that_say_something_stand_on_their_own() {
    let dir = series_with_scenes(
        "pov: Ada\nerzaehlzeit:\n  beginn: 2026-06-03\n",
        THREE_SCENES,
    );
    let timeline = timeline(&dir);
    let scenes: Vec<_> = timeline
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Scene)
        .map(|i| {
            (
                i.name.as_str(),
                i.scene,
                i.date_text.as_str(),
                tracks_of(&timeline, i),
                (i.slot, i.slot_part, i.slot_parts),
            )
        })
        .collect();
    assert_eq!(
        scenes,
        [
            (
                "Hafen, Szene 1",
                Some(1),
                "3. Juni 2026",
                vec!["Ada", "Cy"],
                (Some(0), 0, 3)
            ),
            (
                "Hafen, Szene 2",
                Some(2),
                "20. Juni 2026",
                vec!["Bo", "Cy"],
                (Some(0), 1, 3)
            ),
            (
                "Hafen, Szene 3",
                Some(3),
                "3. Juni 2026",
                vec!["Ada", "Cy", "Faden"],
                (Some(0), 2, 3)
            ),
        ]
    );
    let second = item(&timeline, "Hafen, Szene 2");
    assert_eq!(second.told_in, "Band 1, Kapitel 1, Szene 2");
    let place = second.place.as_ref().expect("place");
    assert_eq!(place.chapter.as_deref(), Some("01.md"));

    // The places of the books and chapters stay; a place alone does not split a chapter.
    assert_eq!(timeline.slots, 2);
    let chapter = item(&timeline, "Kapitel 2");
    assert_eq!((chapter.kind, chapter.scene), (ItemKind::Chapter, None));
    assert_eq!(
        (chapter.slot, chapter.slot_part, chapter.slot_parts),
        (Some(1), 0, 1)
    );
}

#[test]
fn a_date_alone_splits_a_chapter_and_the_workshop_counts_for_every_scene() {
    let dir = series_with_scenes(
        "",
        "Eins mit [[Bo]].\n\n---\n\n<!-- ende: 2026-06-20 -->\nZwei.\n\n---\n\n\
         <!-- datum: 2026-13-01 -->\nDrei.\n\n## Werkstatt\n\nMit [[Faden]].\n",
    );
    let timeline = timeline(&dir);
    let scene = |number: u32| item(&timeline, &format!("Hafen, Szene {number}"));
    // Without a story time the chapter has that of its book.
    assert_eq!(scene(1).date_text, "1. Mai 2026 bis 30. Juni 2026");
    assert_eq!(tracks_of(&timeline, scene(1)), ["Bo", "Cy", "Faden"]);
    assert_eq!(scene(2).date_text, "20. Juni 2026");
    assert_eq!(tracks_of(&timeline, scene(2)), ["Cy", "Faden"]);
    // A date that cannot be read is no date, as with a chapter.
    assert_eq!(scene(3).date, None);
    assert_eq!(tracks_of(&timeline, scene(3)), ["Cy", "Faden"]);
}

#[test]
fn a_perspective_that_is_no_figure_gives_no_track() {
    let text = "<!-- perspektive: niemand -->\nEins.\n\n---\n\nZwei.\n";
    let dir = series_with_scenes("pov: Ada\n", text);
    let timeline = timeline(&dir);
    let tracks = |name| tracks_of(&timeline, item(&timeline, name));
    assert_eq!(tracks("Hafen, Szene 1"), ["Cy"]);
    assert_eq!(tracks("Hafen, Szene 2"), ["Ada", "Cy"]);
}

#[test]
fn a_chapter_with_one_scene_stays_one_item_with_what_the_scene_says() {
    let text = "<!-- perspektive: Bo; datum: 2026-06-20 -->\nEins.\n";
    let dir = series_with_scenes("pov: Ada\nerzaehlzeit:\n  beginn: 2026-06-03\n", text);
    let timeline = timeline(&dir);
    let chapter = item(&timeline, "Hafen");
    assert_eq!((chapter.kind, chapter.scene), (ItemKind::Chapter, None));
    assert_eq!(chapter.date_text, "20. Juni 2026");
    assert_eq!(tracks_of(&timeline, chapter), ["Bo", "Cy"]);
    assert_eq!(chapter.told_in, "Band 1, Kapitel 1");
}

#[test]
fn too_many_scenes_leave_their_chapter_one_item() {
    let scene = "<!-- perspektive: Bo -->\nText.\n\n---\n\n";
    for (count, split) in [(MAX_SCENE_ITEMS, true), (MAX_SCENE_ITEMS + 1, false)] {
        let timeline = timeline(&series_with_scenes("pov: Ada\n", &scene.repeat(count)));
        let of_first = timeline.items.iter().filter(|i| i.slot == Some(0));
        assert_eq!(of_first.count(), if split { count } else { 1 });
        if !split {
            let chapter = item(&timeline, "Hafen");
            assert_eq!(chapter.kind, ItemKind::Chapter);
            assert_eq!(tracks_of(&timeline, chapter), ["Ada", "Bo", "Cy"]);
        }
    }
}

#[test]
fn scenes_of_all_chapters_have_a_limit_on_the_tracks() {
    // A scene on no track counts as one on the rest.
    for (info, track) in [("perspektive: Bo", "Bo"), ("datum: 2026-06-20", REST_TRACK)] {
        let scene = format!("<!-- {info} -->\nText.\n\n---\n\n");
        let dir = series_with_scenes("", &scene.repeat(MAX_SCENE_ITEMS));
        let mut folder = load_series(dir.path()).expect("series");
        // Every scene lies on one track; the source of Cy names the first chapter only.
        folder.entries.retain(|entry| entry.id != "cy");
        let chapters = &mut folder.books[0].chapters;
        let chapter = chapters[0].clone();
        let most = MAX_SCENE_PLACES / MAX_SCENE_ITEMS;
        *chapters = vec![chapter; most + 1];
        let timeline = folder.timeline();
        let last = |item: &&TimelineItem| item.slot == Some(most);
        assert_eq!(timeline.items.len(), MAX_SCENE_PLACES + 1);
        let last: Vec<_> = timeline.items.iter().filter(last).collect();
        assert_eq!((last.len(), last[0].kind), (1, ItemKind::Chapter));
        assert_eq!(tracks_of(&timeline, last[0]), [track]);
    }
}

#[test]
fn tracks_of_the_whole_chapter_count_for_every_scene() {
    let scene = "<!-- perspektive: Bo -->\nText.\n\n---\n\n";
    let dir = series_with_scenes("pov: Ada\n", &scene.repeat(MAX_SCENE_ITEMS));
    write(
        dir.path(),
        "baende/01-eins/manuskript/02.md",
        &scene.repeat(2),
    );
    // Every scene lies on its own track and on those of all figures with a source.
    let most = MAX_SCENE_PLACES / MAX_SCENE_ITEMS - 1;
    for (figures, split) in [(most, true), (most + 1, false)] {
        let mut folder = load_series(dir.path()).expect("series");
        let at = folder.entries.iter().position(|entry| entry.id == "cy");
        let figure = folder.entries[at.expect("Cy")].clone();
        for number in 1..figures {
            let mut other = figure.clone();
            other.id = format!("cy{number}");
            folder.entries.push(other);
        }
        let timeline = folder.timeline();
        let items = |slot| timeline.items.iter().filter(move |i| i.slot == Some(slot));
        assert_eq!(items(0).count(), if split { MAX_SCENE_ITEMS } else { 1 });
        // What a chapter does not take is left for the next one.
        assert_eq!(items(1).count(), if split { 1 } else { 2 });
        if !split {
            let chapter = item(&timeline, "Hafen");
            assert_eq!(tracks_of(&timeline, chapter)[..3], ["Ada", "Bo", "Cy"]);
            assert_eq!(chapter.tracks.len(), figures + 2);
        }
    }
}

#[test]
fn a_link_counts_for_the_scene_around_its_line() {
    let dir = series_with_scenes(
        "",
        "Eins.\n\nWeiter.\n\nMit [[Bo]].\n\n---\n\n- [[Faden]]\n\n---\n\n\
         <!-- ende: 2026-06-20 -->\nZwei.\n\n- Liste\n- [[Ada]]\n",
    );
    let timeline = timeline(&dir);
    let tracks = |name| tracks_of(&timeline, item(&timeline, name));
    // The list between the breaks is no scene, so its link counts for the whole chapter.
    assert_eq!(tracks("Hafen, Szene 1"), ["Bo", "Cy", "Faden"]);
    assert_eq!(tracks("Hafen, Szene 2"), ["Ada", "Cy", "Faden"]);
}

#[test]
fn a_scene_does_not_repeat_a_long_title() {
    let title = "ä".repeat(10_000);
    let dir = series_with_scenes("", "Eins.\n\n---\n\n<!-- datum: 2026-06-20 -->\nZwei.\n");
    let path = "baende/01-eins/manuskript/01.md";
    let text = fs::read_to_string(dir.path().join(path)).expect("chapter");
    write(dir.path(), path, &text.replace("Hafen", &title));
    let timeline = timeline(&dir);
    let name = &timeline.items[1].name;
    assert_eq!(*name, format!("{}…, Szene 2", "ä".repeat(200)));
    write(
        dir.path(),
        path,
        &text.replace("kapitel: 1", &format!("kapitel: {title}")),
    );
    let told_in = &self::timeline(&dir).items[1].told_in;
    assert!(told_in.starts_with("Band 1, ä") && told_in.ends_with("ä…, Szene 2"));
    assert_eq!(told_in.chars().count(), 200 + "…, Szene 2".chars().count());
}

fn mention(book: &str, chapter: &str, line: usize, kind: EntryKind, id: &str) -> ChapterMention {
    ChapterMention {
        book: book.to_owned(),
        chapter: chapter.to_owned(),
        line,
        kind,
        id: id.to_owned(),
    }
}

/// The names of the tracks `item` lies on only through a mention.
fn mentioned_of<'a>(timeline: &'a Timeline, item: &TimelineItem) -> Vec<&'a str> {
    item.mentioned_only
        .iter()
        .map(|&at| timeline.tracks[at].name.as_str())
        .collect()
}

#[test]
fn a_chapter_that_only_mentions_a_figure_lies_on_its_track() {
    let dir = small_series();
    let folder = load_series(dir.path()).expect("series");
    let timeline = folder.timeline_with(&[
        mention("02-zwei", "01.md", 4, EntryKind::Figure, "bo"),
        mention("02-zwei", "01.md", 4, EntryKind::Figure, "bo"),
        // Written down and mentioned: one track, not only mentioned.
        mention("01-eins", "01.md", 6, EntryKind::Figure, "ada"),
        mention("01-eins", "02.md", 6, EntryKind::Thread, "faden"),
    ]);
    let epilog = item(&timeline, "Epilog");
    assert_eq!(tracks_of(&timeline, epilog), ["Bo"]);
    assert_eq!(mentioned_of(&timeline, epilog), ["Bo"]);
    let start = item(&timeline, "Anfang");
    assert_eq!(tracks_of(&timeline, start), ["Ada"]);
    assert!(start.mentioned_only.is_empty());
    let second = item(&timeline, "Kapitel 2");
    assert_eq!(tracks_of(&timeline, second), ["Faden"]);
    assert!(second.mentioned_only.is_empty());
    // Events have no mentions.
    assert!(
        timeline
            .items
            .iter()
            .filter(|i| i.kind == ItemKind::Event)
            .all(|i| i.mentioned_only.is_empty())
    );
}

#[test]
fn a_mention_takes_a_chapter_off_the_rest_track() {
    let dir = series("titel: R\n");
    let root = dir.path();
    write(root, "baende/01-eins/band.yml", BOOK_1);
    write(
        root,
        "baende/01-eins/manuskript/01.md",
        "---\nkapitel: 1\n---\nBo kam.\n",
    );
    write(root, "almanach/figuren/bo.md", "---\nname: Bo\n---\n");
    let folder = load_series(root).expect("series");
    assert_eq!(
        folder.timeline().tracks.last().expect("rest").name,
        REST_TRACK
    );
    let timeline = folder.timeline_with(&[mention("01-eins", "01.md", 4, EntryKind::Figure, "bo")]);
    let names: Vec<_> = timeline.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Bo"]);
    assert_eq!(timeline.items[0].mentioned_only, [0]);
}

#[test]
fn mentions_of_what_the_timeline_does_not_know_change_nothing() {
    let dir = small_series();
    let folder = load_series(dir.path()).expect("series");
    let plain = folder.timeline();
    assert_eq!(plain, folder.timeline_with(&[]));
    let ignored = folder.timeline_with(&[
        mention("02-zwei", "fehlt.md", 1, EntryKind::Figure, "bo"),
        mention("09-fehlt", "01.md", 1, EntryKind::Figure, "bo"),
        mention("02-zwei", "01.md", 4, EntryKind::Figure, "niemand"),
        mention("02-zwei", "01.md", 4, EntryKind::Place, "bo"),
        mention("02-zwei", "01.md", 4, EntryKind::Event, "fund"),
    ]);
    assert_eq!(ignored, plain);
}

#[test]
fn a_mention_counts_for_the_scene_around_its_line() {
    // Lines: 6 `Eins.`, 8 the break, 11 `Zwei.`.
    let dir = series_with_scenes("", "Eins.\n\n---\n\n<!-- datum: 2026-06-20 -->\nZwei.\n");
    let folder = load_series(dir.path()).expect("series");
    let path = ("01-eins", "01.md");
    let timeline = folder.timeline_with(&[
        mention(path.0, path.1, 6, EntryKind::Figure, "bo"),
        mention(path.0, path.1, 11, EntryKind::Figure, "ada"),
        mention(path.0, path.1, 8, EntryKind::Thread, "faden"),
        // Cy has a source for the whole chapter.
        mention(path.0, path.1, 11, EntryKind::Figure, "cy"),
    ]);
    let one = item(&timeline, "Hafen, Szene 1");
    let two = item(&timeline, "Hafen, Szene 2");
    assert_eq!(tracks_of(&timeline, one), ["Bo", "Cy", "Faden"]);
    assert_eq!(mentioned_of(&timeline, one), ["Bo", "Faden"]);
    assert_eq!(tracks_of(&timeline, two), ["Ada", "Cy", "Faden"]);
    assert_eq!(mentioned_of(&timeline, two), ["Ada", "Faden"]);
}

#[test]
fn mentions_count_for_the_limit_and_stay_when_scenes_join() {
    let scene = "<!-- perspektive: Bo -->\nText.\n\n---\n\n";
    let dir = series_with_scenes("", &scene.repeat(MAX_SCENE_ITEMS));
    // Every scene lies on Bo and mentions as many figures, together `MAX_SCENE_PLACES`
    // places, or one figure more.
    let most = MAX_SCENE_PLACES / MAX_SCENE_ITEMS - 1;
    for (figures, split) in [(most, true), (most + 1, false)] {
        let mut folder = load_series(dir.path()).expect("series");
        folder.entries.retain(|entry| entry.id != "cy");
        let at = folder.entries.iter().position(|entry| entry.id == "ada");
        let figure = folder.entries[at.expect("Ada")].clone();
        for number in 1..figures {
            let mut other = figure.clone();
            other.id = format!("ada{number}");
            folder.entries.push(other);
        }
        let ids: Vec<String> = folder
            .entries
            .iter()
            .filter(|entry| entry.id.starts_with("ada"))
            .map(|entry| entry.id.clone())
            .collect();
        assert_eq!(ids.len(), figures);
        let lines: Vec<usize> = folder.books[0].chapters[0]
            .scenes
            .iter()
            .map(|scene| scene.last_line)
            .collect();
        let mentions: Vec<_> = lines
            .iter()
            .flat_map(|&line| {
                ids.iter()
                    .map(move |id| mention("01-eins", "01.md", line, EntryKind::Figure, id))
            })
            .collect();
        let timeline = folder.timeline_with(&mentions);
        let items: Vec<_> = timeline
            .items
            .iter()
            .filter(|i| i.slot == Some(0))
            .collect();
        if split {
            assert_eq!(items.len(), MAX_SCENE_ITEMS);
            assert!(items.iter().all(|i| i.mentioned_only.len() == figures));
        } else {
            // Joined into one item, the chapter keeps every mention of its scenes.
            assert_eq!((items.len(), items[0].kind), (1, ItemKind::Chapter));
            assert_eq!(items[0].mentioned_only.len(), figures);
            assert_eq!(items[0].tracks.len(), figures + 1);
            assert!(tracks_of(&timeline, items[0]).contains(&"Bo"));
        }
    }
}
