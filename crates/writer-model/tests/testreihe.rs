//! Checks every file of the test series in `testdaten/reich` against the schema.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use writer_model::testdaten::reihe_pfad;
use writer_model::{
    EntryKind, Read, Severity, read_book, read_calendar, read_chapter, read_entry, read_series,
};

/// Calendar of the series.
const CALENDAR: &str = "almanach/zeit/kalender.md";
/// Note on the rights, not part of the series.
const RIGHTS: &str = "RECHTE.md";

/// All files below `folder`, relative to `root` and with `/` between the parts.
fn files(root: &Path, folder: &Path, found: &mut Vec<String>) {
    let list =
        fs::read_dir(folder).unwrap_or_else(|e| panic!("{} nicht lesbar: {e}", folder.display()));
    for item in list {
        let path = item.expect("Eintrag im Ordner").path();
        if path.is_dir() {
            files(root, &path, found);
        } else if path.file_name().is_some_and(|n| n != ".DS_Store") {
            let parts: Vec<_> = path
                .strip_prefix(root)
                .expect("Datei liegt in der Testreihe")
                .iter()
                .map(|p| p.to_str().expect("Dateiname als UTF-8"))
                .collect();
            found.push(parts.join("/"));
        }
    }
}

fn series_files() -> (PathBuf, Vec<String>) {
    let root = reihe_pfad();
    let mut found = Vec::new();
    files(&root, &root, &mut found);
    found.sort();
    (root, found)
}

fn text(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Adds what is wrong with `read` to `problems`: no value, errors and every hint that
/// is not a gap. A gap is wanted in the test series, any other hint is a mistake.
fn check<T>(file: &str, read: &Read<T>, problems: &mut Vec<String>) {
    if read.value.is_none() {
        problems.push(format!("{file}: nicht geladen"));
    }
    problems.extend(
        read.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error || !d.message.starts_with("Lücke"))
            .map(|d| format!("{file}: {d}")),
    );
}

/// The kind of an entry and its id, if `file` is `almanach/<folder>/<id>.md`.
fn entry(file: &str) -> Option<(EntryKind, &str)> {
    let (folder, name) = file.strip_prefix("almanach/")?.split_once('/')?;
    let id = name.strip_suffix(".md").filter(|id| !id.contains('/'))?;
    Some((EntryKind::from_folder(folder)?, id))
}

#[test]
fn every_file_matches_the_schema() {
    let (root, found) = series_files();
    let mut problems = Vec::new();
    for file in &found {
        match file.split('/').collect::<Vec<_>>().as_slice() {
            ["reihe.yml"] => check(file, &read_series(&text(&root, file)), &mut problems),
            ["baende", _, "band.yml"] => {
                check(file, &read_book(&text(&root, file)), &mut problems);
            }
            ["baende", _, "manuskript", name] if name.ends_with(".md") => {
                let read = read_chapter(&text(&root, file));
                // A chapter without front matter reads without a message.
                if read.value.as_ref().is_none_or(|c| c.title.is_none()) {
                    problems.push(format!("{file}: Kapitel ohne `titel`"));
                }
                check(file, &read, &mut problems);
            }
            _ if file == CALENDAR => check(file, &read_calendar(&text(&root, file)), &mut problems),
            _ if file == RIGHTS => {}
            _ => match entry(file) {
                Some((kind, id)) => check(
                    file,
                    &read_entry(kind, id, &text(&root, file)),
                    &mut problems,
                ),
                None => problems.push(format!("{file}: Datei ohne Prüfung")),
            },
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn an_entry_has_prose_and_its_history() {
    let file = "almanach/figuren/bernadette.md";
    let read = read_entry(EntryKind::Figure, "bernadette", &text(&reihe_pfad(), file));
    let entry = read.value.expect("bernadette");
    assert!(!entry.prose.is_empty());
    assert!(!entry.prose.contains("## Verlauf"), "{}", entry.prose);
    let titles: Vec<_> = entry.sections.iter().map(|s| s.title).collect();
    assert_eq!(titles, ["Verlauf"]);
    assert!(entry.sections[0].text.starts_with("- "));
}

#[test]
fn has_every_kind_of_entry() {
    let (_, found) = series_files();
    let kinds: HashSet<_> = found
        .iter()
        .filter_map(|f| entry(f).map(|(kind, _)| kind))
        .collect();
    for kind in EntryKind::ALL {
        assert!(kinds.contains(&kind), "kein Eintrag in {}", kind.folder());
    }
}

#[test]
fn has_three_books_with_chapters_and_a_calendar() {
    let (root, found) = series_files();
    let mut chapters = BTreeMap::new();
    for file in &found {
        match file.split('/').collect::<Vec<_>>().as_slice() {
            ["baende", book, "band.yml"] => {
                chapters.entry(*book).or_insert(0);
            }
            ["baende", book, "manuskript", _] => *chapters.entry(*book).or_insert(0) += 1,
            _ => {}
        }
    }
    let books: Vec<_> = chapters.keys().copied().collect();
    assert_eq!(
        books,
        [
            "01-steuerpruefung",
            "02-ring-und-fundbuero",
            "07-heldenquest"
        ]
    );
    for book in &books {
        assert!(
            root.join("baende").join(book).join("band.yml").is_file(),
            "{book}: band.yml fehlt"
        );
    }
    assert!(chapters["01-steuerpruefung"] >= 2, "{chapters:?}");
    assert!(chapters["02-ring-und-fundbuero"] >= 2, "{chapters:?}");
    assert_eq!(chapters["07-heldenquest"], 1, "{chapters:?}");

    let series = read_series(&text(&root, "reihe.yml"))
        .value
        .expect("reihe.yml");
    assert_eq!(series.calendar.as_deref(), Some(CALENDAR));
    assert!(root.join(CALENDAR).is_file(), "{CALENDAR} fehlt");
}
