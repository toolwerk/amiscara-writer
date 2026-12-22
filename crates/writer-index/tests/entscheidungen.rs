//! Decisions of the author about suggestions, in the index (`pruefung/erwaehnungen.yml`).

use std::fs;
use std::path::{Path, PathBuf};

use writer_index::{
    Certainty, EntryRef, MentionDecision, MentionIndex, Places, read_decisions, render_decisions,
};
use writer_model::{EntryKind, load_series};

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    fs::write(path, text).expect("write");
}

const CHAPTER: &str = "baende/band-1/manuskript/01-a.md";
const TEXT: &str = "Erst.\n\nTann schwieg. Tann ging.\n";

/// "Tann" may mean Greta and Jost Tann: two suggestions in line 3.
fn series(dir: &Path) -> PathBuf {
    let root = dir.join("reihe");
    write(&root, "reihe.yml", "titel: Hafen\n");
    write(
        &root,
        "almanach/figuren/greta.md",
        "---\nname: Greta Tann\n---\n",
    );
    write(
        &root,
        "almanach/figuren/jost.md",
        "---\nname: Jost Tann\n---\n",
    );
    write(&root, "baende/band-1/band.yml", "band: 1\ntitel: Eins\n");
    write(&root, CHAPTER, TEXT);
    root
}

fn decide(root: &Path, text: &str, occurrence: usize, entry: Option<&str>) {
    let mut decisions = read_decisions(root).expect("read");
    let start = text.match_indices("Tann").nth(occurrence).expect("word").0;
    decisions.push(MentionDecision {
        place: Places::new(text).at(&(start..start + 4)),
        entry: entry.map(|id| EntryRef {
            kind: EntryKind::Figure,
            id: id.to_owned(),
        }),
        file: CHAPTER.to_owned(),
    });
    write(
        root,
        "pruefung/erwaehnungen.yml",
        &render_decisions(&decisions),
    );
}

fn certainties(index: &MentionIndex) -> Vec<(Certainty, Vec<String>)> {
    index
        .chapter("band-1", "01-a.md")
        .expect("chapter")
        .into_iter()
        .map(|m| (m.certainty, m.entries.into_iter().map(|e| e.id).collect()))
        .collect()
}

#[test]
fn a_confirmed_place_counts_and_a_dismissed_one_does_not() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    decide(&root, TEXT, 0, Some("jost"));
    decide(&root, TEXT, 1, None);
    let folder = load_series(&root).expect("series");
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index.update(&folder).expect("update");

    assert_eq!(
        certainties(&index),
        [(Certainty::Confirmed, vec!["jost".to_owned()])]
    );
    let jost = index.appearances(EntryKind::Figure, "jost").expect("read");
    assert_eq!(jost.chapters[0].certain, 1);
    assert_eq!(jost.first.map(|p| p.line), Some(3));
    let places = index.certain_places().expect("places");
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].id, "jost");
    assert_eq!(index.certain_names().expect("names").len(), 1);
    assert!(
        index
            .appearances(EntryKind::Figure, "greta")
            .expect("read")
            .chapters
            .is_empty()
    );

    // A new index has the same.
    index.rebuild(&folder).expect("rebuild");
    assert_eq!(certainties(&index).len(), 1);
}

#[test]
fn decisions_outlast_other_lines_but_not_a_change_of_their_own() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert_eq!(certainties(&index).len(), 2);

    // A decision written later takes effect with the next update.
    decide(&root, TEXT, 0, Some("greta"));
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert_eq!(certainties(&index)[0].0, Certainty::Confirmed);

    let moved = format!("Neu davor.\n{TEXT}");
    write(&root, CHAPTER, &moved);
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert_eq!(
        certainties(&index)[0],
        (Certainty::Confirmed, vec!["greta".to_owned()])
    );

    write(&root, CHAPTER, "Erst.\n\nTann schwieg lange. Tann ging.\n");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert!(
        certainties(&index)
            .iter()
            .all(|(c, _)| *c == Certainty::Ambiguous)
    );
}

#[test]
fn a_decision_for_no_candidate_or_an_unreadable_file_changes_nothing() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    write(
        &root,
        "almanach/figuren/merle.md",
        "---\nname: Merle\n---\n",
    );
    decide(&root, TEXT, 0, Some("merle"));
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert!(
        certainties(&index)
            .iter()
            .all(|(c, _)| *c == Certainty::Ambiguous)
    );

    write(&root, "pruefung/erwaehnungen.yml", "- wort: [kaputt\n");
    assert!(read_decisions(&root).is_err());
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert_eq!(certainties(&index).len(), 2);
}

#[test]
fn taking_back_the_last_decision_makes_a_suggestion_again() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    decide(&root, TEXT, 0, Some("jost"));
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert_eq!(certainties(&index)[0].0, Certainty::Confirmed);

    write(&root, "pruefung/erwaehnungen.yml", &render_decisions(&[]));
    assert!(read_decisions(&root).expect("read").is_empty());
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert!(
        certainties(&index)
            .iter()
            .all(|(c, _)| *c == Certainty::Ambiguous)
    );
}

#[test]
fn a_byte_order_mark_does_not_change_the_first_line() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    let first = "Tann schwieg.\n";
    // Decided in the editor, which shows no byte order mark.
    decide(&root, first, 0, Some("greta"));
    write(&root, CHAPTER, &format!("\u{feff}{first}"));
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert_eq!(
        certainties(&index),
        [(Certainty::Confirmed, vec!["greta".to_owned()])]
    );
}

/// The index is current with the names, rules and decisions it was made with; a changed
/// chapter keeps it current, a new alias or decision does not, until the next update.
#[test]
fn the_index_is_current_until_names_or_decisions_change() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    let current = |index: &MentionIndex| {
        index
            .is_current(&load_series(&root).expect("series"))
            .expect("current")
    };
    assert!(!current(&index), "empty");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert!(current(&index));

    write(&root, CHAPTER, "Erst.\n\nTann schwieg lange. Tann ging.\n");
    assert!(
        current(&index),
        "a changed chapter is read by updating alone"
    );

    write(
        &root,
        "almanach/figuren/jost.md",
        "---\nname: Jost Tann\naliase: [Jo]\n---\n",
    );
    assert!(!current(&index), "a new alias");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert!(current(&index));

    let text = fs::read_to_string(root.join(CHAPTER)).expect("chapter");
    decide(&root, &text, 0, Some("jost"));
    assert!(!current(&index), "a new decision");
    index
        .update(&load_series(&root).expect("series"))
        .expect("update");
    assert!(current(&index));
}
