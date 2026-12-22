//! The card of an entry at the date of a scene: which date counts in a text of the editor,
//! the age of a figure and what holds after its history.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::{CardAt, DateSpan, Entry, SeriesFolder, StorySpan, card_at, load_series};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

const CHAPTER: &str = "baende/01-band/manuskript/01-kapitel.md";
const OTHER: &str = "baende/02-band/manuskript/01-kapitel.md";

/// Two books, the first 1488, the second without story time; figures for every kind of age.
fn series(calendar: bool) -> TempDir {
    let dir = tempfile::tempdir().expect("temp folder");
    let root = dir.path();
    write(
        root,
        "reihe.yml",
        if calendar {
            "titel: Karten\n"
        } else {
            "titel: Karten\nkalender: fehlt\n"
        },
    );
    write(
        root,
        "baende/01-band/band.yml",
        "band: 1\ntitel: Eins\nerzaehlzeit:\n  beginn: 1488\n",
    );
    write(root, CHAPTER, "---\ntitel: Kapitel\n---\n\nText.\n");
    write(root, "baende/02-band/band.yml", "band: 2\ntitel: Zwei\n");
    write(root, OTHER, "---\ntitel: Kapitel\n---\n\nText.\n");
    write(
        root,
        "almanach/figuren/merle.md",
        "---\nname: Merle Fanholt\ngeburt: 1457-04-02\nalter_angabe: 99\n---\n\n## Verlauf\n\n\
         - ab 1480 | Beruf | Schreiberin\n- ab 1491-06 | Beruf | Rätin\n- ab 1470 | Wohnort | Flutmarke\n",
    );
    write(
        root,
        "almanach/figuren/jost.md",
        "---\nname: Jost Tann\ngeburt: 1457\n---\n",
    );
    write(
        root,
        "almanach/figuren/alte.md",
        "---\nname: Die Alte\ngeburt: 1400\ntod: 1480\n---\n",
    );
    write(
        root,
        "almanach/figuren/kind.md",
        "---\nname: Das Kind\ngeburt: 1500-01-01\n---\n",
    );
    write(
        root,
        "almanach/figuren/wache.md",
        "---\nname: Die Wache\ngeburt: 1450\ntod: Band 1\n---\n",
    );
    write(
        root,
        "almanach/figuren/findling.md",
        "---\nname: Der Findling\ngeburt: Band 1\n---\n",
    );
    write(
        root,
        "almanach/figuren/greta.md",
        "---\nname: Greta Tann\n---\n\n## Verlauf\n\n- ab 1485 | Rang | Gehilfin\n",
    );
    write(root, "almanach/orte/hafen.md", "---\nname: Hafen\n---\n");
    dir
}

fn entry<'a>(folder: &'a SeriesFolder, id: &str) -> &'a Entry {
    folder
        .entries
        .iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("kein Eintrag {id}"))
}

fn date(folder: &SeriesFolder, text: &str) -> DateSpan {
    folder.date(text).expect("date")
}

/// The card of `id` at `on`.
fn card(folder: &SeriesFolder, id: &str, on: &str) -> Option<CardAt> {
    let entry = entry(folder, id);
    let anchors = folder.anchors();
    let history = folder.history_with(entry, &anchors).unwrap_or_default();
    card_at(folder, entry, &history, &date(folder, on), &anchors)
}

fn span(folder: &SeriesFolder, text: &str) -> StorySpan {
    StorySpan::Span(date(folder, text))
}

#[test]
fn the_date_of_a_scene_else_the_chapter_else_the_book() {
    let dir = series(true);
    let folder = load_series(dir.path()).expect("series");
    let anchors = folder.anchors();
    let text = "---\ntitel: Kapitel\nerzaehlzeit:\n  beginn: 1488-04-01\n  ende: 1488-04-30\n---\n\n\
                <!-- datum: 1488-04-02 -->\nMerle am Kai.\n\n---\n\nMerle ohne Datum.\n\n---\n\n\
                <!-- datum: 12 Monde später -->\nMerle unlesbar.\n";
    let dates = folder.text_scene_dates(Path::new(CHAPTER), text, &anchors);
    let at = |word: &str| dates.at(text.find(word).expect("word")).clone();
    let chapter = date(&folder, "1488-04-01")
        .through(&date(&folder, "1488-04-30"))
        .expect("span");
    assert_eq!(dates.chapter, StorySpan::Span(chapter.clone()));
    assert_eq!(at("Merle am Kai"), span(&folder, "1488-04-02"));
    assert_eq!(at("Merle ohne"), StorySpan::Span(chapter.clone()));
    // An unreadable date of a scene does not fall back to the chapter.
    assert_eq!(at("Merle unlesbar"), StorySpan::Unreadable);
    // The front matter belongs to no scene.
    assert_eq!(at("titel"), StorySpan::Span(chapter));

    // Without a story time of its own the chapter has that of its book; the file on disk
    // does not count, only the text.
    let plain = "---\ntitel: Kapitel\n---\n\nMerle.\n";
    let dates = folder.text_scene_dates(Path::new(CHAPTER), plain, &anchors);
    assert_eq!(dates.chapter, span(&folder, "1488"));
    assert!(dates.scenes.is_empty());
    assert_eq!(dates.at(plain.find("Merle").expect("word")), &dates.chapter);

    // A book without story time, and a book the series does not know.
    let dates = folder.text_scene_dates(Path::new(OTHER), plain, &anchors);
    assert_eq!(dates.chapter, StorySpan::Missing);
    let dates = folder.text_scene_dates(
        Path::new("baende/99-band/manuskript/01-kapitel.md"),
        plain,
        &anchors,
    );
    assert_eq!(dates.chapter, StorySpan::Missing);
}

#[test]
fn a_story_time_only_in_the_text_counts() {
    let dir = series(true);
    let folder = load_series(dir.path()).expect("series");
    let text = "---\ntitel: Kapitel\nerzaehlzeit:\n  beginn: 1491\n---\n\nMerle.\n";
    let dates = folder.text_scene_dates(Path::new(OTHER), text, &folder.anchors());
    assert_eq!(dates.chapter, span(&folder, "1491"));
    let text = "---\ntitel: Kapitel\nerzaehlzeit:\n  beginn: irgendwann 3\n---\n\nMerle.\n";
    let dates = folder.text_scene_dates(Path::new(CHAPTER), text, &folder.anchors());
    assert_eq!(dates.chapter, StorySpan::Unreadable);
}

#[test]
fn without_a_calendar_there_is_no_date_and_no_card() {
    let dir = series(false);
    let folder = load_series(dir.path()).expect("series");
    assert!(folder.calendar.is_none());
    let anchors = folder.anchors();
    let text = "---\ntitel: Kapitel\n---\n\n<!-- datum: 1488-04-02 -->\nMerle.\n";
    let dates = folder.text_scene_dates(Path::new(OTHER), text, &anchors);
    assert_eq!(dates.chapter, StorySpan::Missing);
    assert_eq!(
        dates.at(text.find("Merle").expect("word")),
        &StorySpan::Unreadable
    );
    let on = writer_model::Calendar::gregorian()
        .parse_date("1488", &anchors)
        .expect("date");
    assert_eq!(
        card_at(&folder, entry(&folder, "merle"), &[], &on, &anchors),
        None
    );
}

#[test]
fn the_age_is_sharp_vague_dead_or_unborn() {
    let dir = series(true);
    let folder = load_series(dir.path()).expect("series");
    let age = |id: &str, on: &str| card(&folder, id, on).and_then(|c| c.age);
    // `alter_angabe` does not count.
    assert_eq!(age("merle", "1488-04-02").as_deref(), Some("Alter 31"));
    assert_eq!(age("merle", "1488-04-01").as_deref(), Some("Alter 30"));
    assert_eq!(age("merle", "1488").as_deref(), Some("Alter 30 oder 31"));
    assert_eq!(
        age("jost", "1488-06-15").as_deref(),
        Some("Alter 30 oder 31")
    );
    assert_eq!(age("jost", "1488").as_deref(), Some("Alter 30 oder 31"));
    assert_eq!(age("jost", "um 1488").as_deref(), Some("Alter 29 bis 32"));
    assert_eq!(age("alte", "1488").as_deref(), Some("verstorben"));
    assert_eq!(age("alte", "1479").as_deref(), Some("Alter 78 oder 79"));
    assert_eq!(age("kind", "1488").as_deref(), Some("noch nicht geboren"));
    assert_eq!(age("kind", "1500").as_deref(), Some("Alter 0"));
}

#[test]
fn the_same_book_is_the_same_time_for_death_and_birth() {
    let dir = series(true);
    let folder = load_series(dir.path()).expect("series");
    let age = |id: &str, on: &str| card(&folder, id, on).and_then(|c| c.age);
    // Died in `Band 1`: in a scene dated `Band 1` the figure is still there.
    assert_eq!(age("wache", "Band 1").as_deref(), Some("Alter 37 oder 38"));
    assert_eq!(age("wache", "1489").as_deref(), Some("verstorben"));
    // Born in `Band 1`: in a scene dated `Band 1` the figure is already born.
    assert_eq!(age("findling", "Band 1").as_deref(), Some("Alter 0"));
    assert_eq!(
        age("findling", "1487").as_deref(),
        Some("noch nicht geboren")
    );
}

#[test]
fn the_states_follow_the_history() {
    let dir = series(true);
    let folder = load_series(dir.path()).expect("series");
    let states = |id: &str, on: &str| -> Vec<(String, String, bool)> {
        card(&folder, id, on)
            .map(|c| c.states)
            .unwrap_or_default()
            .into_iter()
            .map(|s| (s.statement, s.value, s.certain))
            .collect()
    };
    let line = |statement: &str, value: &str, certain: bool| {
        (statement.to_owned(), value.to_owned(), certain)
    };
    assert_eq!(
        states("merle", "1488-04-02"),
        [
            line("Beruf", "Schreiberin", true),
            line("Wohnort", "Flutmarke", true)
        ]
    );
    // In 1491 the new value may have begun or not.
    assert_eq!(
        states("merle", "1491"),
        [
            line("Beruf", "Schreiberin", false),
            line("Beruf", "Rätin", false),
            line("Wohnort", "Flutmarke", true)
        ]
    );
    // A figure without a birth has no age, but its states.
    let greta = card(&folder, "greta", "1488").expect("card");
    assert_eq!(greta.age, None);
    assert_eq!(states("greta", "1488"), [line("Rang", "Gehilfin", true)]);
    // Neither age nor state: no card at that date.
    assert_eq!(card(&folder, "greta", "1480"), None);
    assert_eq!(card(&folder, "hafen", "1488"), None);
}
