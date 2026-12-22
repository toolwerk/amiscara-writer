//! The check "Erwähnungen" and the decisions in `pruefung/erwaehnungen.yml`.

use std::fs;
use std::path::{Path, PathBuf};

use writer_check::{
    FindingKind, Origin, ReviewError, ReviewRun, ReviewScope, decide_mention, forget_mention,
    review_run,
};
use writer_index::{EntryRef, read_decisions};
use writer_model::{EntryKind, load_series};

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    fs::write(path, text).expect("write");
}

const CHAPTER: &str = "baende/band-1/manuskript/01-a.md";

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
    write(
        &root,
        CHAPTER,
        "Erst.\n\nTann schwieg.\n\nDie Greta-Akte lag da.\n",
    );
    root
}

fn run(root: &Path, scope: ReviewScope) -> Vec<writer_check::ReviewFinding> {
    let run = ReviewRun {
        scope,
        checks: vec![Origin::Mentions],
    };
    review_run(root, &load_series(root).expect("series"), &run).findings
}

fn figure(id: &str) -> Option<EntryRef> {
    Some(EntryRef {
        kind: EntryKind::Figure,
        id: id.to_owned(),
    })
}

#[test]
fn a_suggestion_is_a_finding_until_it_is_decided() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let found = run(&root, ReviewScope::Series);
    let shown: Vec<_> = found
        .iter()
        .map(|f| (f.finding.kind, f.finding.line, f.finding.message.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            (
                FindingKind::Mention,
                Some(3),
                "„Tann“ kann mehrere Einträge meinen: Greta Tann, Jost Tann."
            ),
            (
                FindingKind::Mention,
                Some(5),
                "„Greta“ in einem Wort mit Bindestrich meint vielleicht Greta Tann."
            ),
        ]
    );
    assert_eq!(found[0].origin, Origin::Mentions);
    let tann = found[0].finding.mention.clone().expect("mention");
    assert_eq!(
        tann.candidates,
        [
            figure("greta").expect("greta"),
            figure("jost").expect("jost")
        ]
    );
    assert_eq!((tann.place.word.as_str(), tann.place.nr), ("Tann", 1));

    decide_mention(&root, &tann.place, figure("jost"), CHAPTER, true).expect("decide");
    let greta = found[1].finding.mention.clone().expect("mention");
    decide_mention(&root, &greta.place, None, CHAPTER, true).expect("decide");
    assert!(run(&root, ReviewScope::Series).is_empty());
    assert_eq!(read_decisions(&root).expect("read").len(), 2);

    // A second decision for the same place replaces the first.
    decide_mention(&root, &tann.place, figure("greta"), CHAPTER, true).expect("decide");
    let decisions = read_decisions(&root).expect("read");
    assert_eq!(decisions.len(), 2);
    assert_eq!(decisions[1].entry, figure("greta"));

    forget_mention(&root, &tann.place).expect("forget");
    let again = run(&root, ReviewScope::Series);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].finding.line, Some(3));
}

#[test]
fn a_decision_without_its_place_is_named_on_the_whole_series() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let tann = run(&root, ReviewScope::Series)[0]
        .finding
        .mention
        .clone()
        .expect("mention");
    decide_mention(&root, &tann.place, figure("jost"), CHAPTER, true).expect("decide");
    write(&root, CHAPTER, "Erst.\n\nTann schwieg lange.\n");

    let found = run(&root, ReviewScope::Series);
    let orphans: Vec<_> = found
        .iter()
        .filter(|f| f.finding.kind == FindingKind::MentionOrphan)
        .collect();
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].mark.path, "pruefung/erwaehnungen.yml");
    assert_eq!(
        orphans[0].finding.message,
        format!(
            "Die Entscheidung zu „Tann“ (zuletzt in {CHAPTER}) passt zu keiner Stelle mehr und zählt nicht."
        )
    );
    let orphan = orphans[0].finding.mention.clone().expect("mention");
    assert!(orphan.candidates.is_empty());

    // A book does not know every chapter, so it names no decision without its place.
    let book = run(&root, ReviewScope::Book("band-1".to_owned()));
    assert!(book.iter().all(|f| f.finding.kind == FindingKind::Mention));

    forget_mention(&root, &orphan.place).expect("forget");
    assert!(read_decisions(&root).expect("read").is_empty());
}

#[test]
fn an_unreadable_file_of_decisions_is_named_and_not_written_over() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let tann = run(&root, ReviewScope::Series)[0]
        .finding
        .mention
        .clone()
        .expect("mention");
    write(&root, "pruefung/erwaehnungen.yml", "- wort: [kaputt\n");
    let found = run(&root, ReviewScope::Series);
    assert!(
        found[2]
            .finding
            .message
            .starts_with("Die Entscheidungen sind nicht lesbar")
    );
    assert_eq!(found.len(), 3);
    assert!(matches!(
        decide_mention(&root, &tann.place, None, CHAPTER, true),
        Err(ReviewError::Decisions(_))
    ));
    assert_eq!(
        fs::read_to_string(root.join("pruefung/erwaehnungen.yml")).expect("read"),
        "- wort: [kaputt\n"
    );
}

#[test]
fn a_decision_writer_would_not_read_is_not_written() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let mut place = run(&root, ReviewScope::Series)[0]
        .finding
        .mention
        .clone()
        .expect("mention")
        .place;
    place.nr = 0;
    assert_eq!(
        decide_mention(&root, &place, None, CHAPTER, false),
        Err(ReviewError::Write(
            "Writer könnte die Entscheidung nicht wieder lesen (Nummer oder Eintrag ungültig)."
                .to_owned()
        ))
    );
    assert!(!root.join("pruefung/erwaehnungen.yml").exists());
}

#[test]
fn a_finding_of_a_line_changed_since_decides_nothing() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let tann = run(&root, ReviewScope::Series)[0]
        .finding
        .mention
        .clone()
        .expect("mention");
    assert_eq!(
        decide_mention(&root, &tann.place, figure("merle"), CHAPTER, true),
        Err(ReviewError::Changed)
    );
    write(&root, CHAPTER, "Erst.\n\nTann schwieg lange.\n");
    assert_eq!(
        decide_mention(&root, &tann.place, figure("jost"), CHAPTER, true),
        Err(ReviewError::Changed)
    );
    assert!(!root.join("pruefung/erwaehnungen.yml").exists());
    // The editor may be ahead of the file: it decides without looking.
    decide_mention(&root, &tann.place, figure("jost"), CHAPTER, false).expect("decide");
    assert_eq!(read_decisions(&root).expect("read").len(), 1);
}
