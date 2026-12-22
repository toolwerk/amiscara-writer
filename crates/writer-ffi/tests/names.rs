//! The names of the wrapper: marks in UTF-16 of the text the editor shows, mentions and
//! suggestions, and the cards of the entries.

use std::fs;
use std::path::Path;

use writer_ffi::{
    CardField, CardStand, CardState, EntryCard, EntryRef, EntryType, NameMark, NameScanner,
    RecognizedNames, UnknownMark,
};

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("folder")).expect("make folder");
    fs::write(path, text).expect("write file");
}

/// A small series: three figures, two of them Tann, a place, a term that is an exception.
fn series(root: &Path) {
    write(
        &root.join("reihe.yml"),
        "titel: Namen\nerwaehnungen:\n  ausnahmen: [Stempel]\n",
    );
    write(
        &root.join("almanach/figuren/merle.md"),
        "---\nname: Merle Fanholt\naliase: [Mertchen, \" \"]\nstand: entwurf\nberuf: Schreiberin\n\
         wohnort: Flutmarke\nquelle: [\"Band 1\"]\n---\n\n\
         Merle schreibt  Anträge\nfür alle.\n\nZweiter Absatz.\n\n## Aussehen\n\nKlein.\n",
    );
    write(
        &root.join("almanach/figuren/greta.md"),
        "---\nname: Greta Tann\n---\n",
    );
    write(
        &root.join("almanach/figuren/jost.md"),
        &format!(
            "---\nname: Jost Tann\nstand: fertig\n---\n\n{}\n",
            "Jost ".repeat(80)
        ),
    );
    write(
        &root.join("almanach/orte/aktenberg.md"),
        "---\nname: Aktenberg\nart: Stadt\n---\n",
    );
    write(
        &root.join("almanach/begriffe/stempel.md"),
        "---\nname: Stempel\n---\n",
    );
}

fn scanner(root: &Path) -> std::sync::Arc<NameScanner> {
    NameScanner::open(root.to_str().expect("UTF-8 path").to_owned()).expect("scanner")
}

fn entry(kind: EntryType, id: &str) -> EntryRef {
    EntryRef {
        kind,
        id: id.to_owned(),
    }
}

/// The text of `mark` in `text`, counted in UTF-16 as the editor does.
fn marked(text: &str, mark: &NameMark) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(&units[mark.from as usize..mark.to as usize]).expect("UTF-16")
}

fn card<'a>(names: &'a RecognizedNames, id: &str) -> &'a EntryCard {
    names
        .cards
        .iter()
        .find(|c| c.entry.id == id)
        .unwrap_or_else(|| panic!("card {id}"))
}

#[test]
fn names_parts_links_and_suggestions_are_marked() {
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    let text = "---\ntitel: Eins\n---\n\nÄrger 😀 in Aktenberg: Merle Fanholt sah Mertchen und [[Greta Tann]].\n\
                Dann kam Tann, und Fanholt ging. Die Aktenberg-Akte lag unter dem Stempel.\n\n\
                ## Werkstatt\n\nMerle Fanholt fehlt hier.\n";
    let names = scanner(temp.path()).scan(text.to_owned(), None);
    let shown: Vec<(String, bool, Vec<&str>)> = names
        .marks
        .iter()
        .map(|m| {
            (
                marked(text, m),
                m.certain,
                m.entries.iter().map(|e| e.id.as_str()).collect(),
            )
        })
        .collect();
    let row = |t: &str, certain: bool, ids: &[&'static str]| (t.to_owned(), certain, ids.to_vec());
    assert_eq!(
        shown,
        [
            row("Aktenberg", true, &["aktenberg"]),
            row("Merle Fanholt", true, &["merle"]),
            row("Mertchen", true, &["merle"]),
            row("[[Greta Tann]]", true, &["greta"]),
            row("Tann", false, &["greta", "jost"]),
            row("Fanholt", true, &["merle"]),
            row("Aktenberg", false, &["aktenberg"]),
        ]
    );
    assert_eq!(
        names.marks[0].entries[0],
        entry(EntryType::Place, "aktenberg")
    );
    // One card per entry, in the order of the first mark; the exception has none.
    let ids: Vec<&str> = names.cards.iter().map(|c| c.entry.id.as_str()).collect();
    assert_eq!(ids, ["aktenberg", "merle", "greta", "jost"]);
}

#[test]
fn cards_show_the_filled_fields_and_the_start_of_the_text() {
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    let names =
        scanner(temp.path()).scan("Merle Fanholt, Jost Tann und Aktenberg.".to_owned(), None);
    let merle = card(&names, "merle");
    assert_eq!(merle.name, "Merle Fanholt");
    assert_eq!(merle.entry, entry(EntryType::Figure, "merle"));
    assert_eq!(merle.stage.as_deref(), Some("entwurf"));
    let field = |label: &str, value: &str| CardField {
        label: label.to_owned(),
        value: value.to_owned(),
    };
    assert_eq!(
        merle.fields,
        [
            field("Aliase", "Mertchen"),
            field("Beruf", "Schreiberin"),
            field("Wohnort", "Flutmarke"),
        ]
    );
    assert_eq!(
        merle.summary.as_deref(),
        Some("Merle schreibt Anträge für alle.")
    );
    let jost = card(&names, "jost");
    assert_eq!(jost.stage.as_deref(), Some("fertig"));
    assert!(jost.fields.is_empty());
    let summary = jost.summary.as_deref().expect("summary");
    assert!(summary.ends_with("Jost…"), "{summary}");
    assert!(summary.chars().count() <= 241);
    let place = card(&names, "aktenberg");
    assert_eq!(place.stage, None);
    assert_eq!(place.summary, None);
    assert_eq!(place.fields, [field("Art", "Stadt")]);
}

#[test]
fn an_empty_text_or_almanac_has_no_names() {
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    let names = scanner(temp.path()).scan(String::new(), None);
    assert!(names.marks.is_empty() && names.cards.is_empty());

    let bare = tempfile::tempdir().expect("temp folder");
    write(&bare.path().join("reihe.yml"), "titel: Leer\n");
    let names = scanner(bare.path()).scan("Merle Fanholt".to_owned(), None);
    assert!(names.marks.is_empty() && names.cards.is_empty());
    // Without almanac every name is new; at the start of the text only where it counts
    // elsewhere.
    let unknown: Vec<String> = names.unknown.into_iter().map(|u| u.name).collect();
    assert_eq!(unknown, ["Fanholt"]);
}

/// The text of an unknown mark, counted in UTF-16.
fn unknown_text(text: &str, mark: &UnknownMark) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(&units[mark.from as usize..mark.to as usize]).expect("UTF-16")
}

#[test]
fn new_names_are_marked_beside_the_known_ones() {
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    // The chapters of the series use the market as an ordinary word.
    write(
        &temp.path().join("baende/01-band/manuskript/01-kapitel.md"),
        "---\ntitel: Eins\n---\n\nDer Markt war voll. Sie gingen zum Markt.\n",
    );
    write(
        &temp.path().join("baende/01-band/band.yml"),
        "band: 1\ntitel: Eins\n",
    );
    let text = "Gestern traf Merle 😀 Quastenfels am Markt, dann ging sie nach Ödwald.\n\n\
                In Ödwald stand der Stempel. Dort kam Hanne Kunz-Rode mit [[Aktenberg]].\n";
    let names = scanner(temp.path()).scan(text.to_owned(), None);
    let shown: Vec<(String, String, EntryType)> = names
        .unknown
        .iter()
        .map(|m| (unknown_text(text, m), m.name.clone(), m.kind))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "Quastenfels".to_owned(),
                "Quastenfels".to_owned(),
                EntryType::Figure
            ),
            ("Ödwald".to_owned(), "Ödwald".to_owned(), EntryType::Place),
            ("Ödwald".to_owned(), "Ödwald".to_owned(), EntryType::Place),
            ("Hanne".to_owned(), "Hanne".to_owned(), EntryType::Figure),
        ]
    );
    // Known names stay marks of their entries.
    let marked: Vec<String> = names.marks.iter().map(|m| marked(text, m)).collect();
    assert_eq!(marked, ["Merle", "[[Aktenberg]]"]);
}

#[test]
fn a_full_name_at_the_start_of_a_sentence_is_offered_whole() {
    let chapter = "baende/01-band/manuskript/02-kapitel.md";
    let new_names = |root: &Path, text: &str| -> Vec<String> {
        write(&root.join(chapter), text);
        write(
            &root.join("baende/01-band/band.yml"),
            "band: 1\ntitel: Eins\n",
        );
        let names = scanner(root).scan(text.to_owned(), Some(chapter.to_owned()));
        names.unknown.into_iter().map(|m| m.name).collect()
    };
    // Another chapter has the first name inside a sentence.
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    write(
        &temp.path().join("baende/01-band/manuskript/01-kapitel.md"),
        "Gestern traf sie Hanne.\n",
    );
    assert_eq!(
        new_names(temp.path(), "Hanne Quastenfels lachte.\n"),
        ["Hanne Quastenfels"]
    );
    // The saved form of the open chapter does not confirm its own pair, also behind
    // another chapter, which is read in another thread.
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    write(
        &temp.path().join("baende/01-band/manuskript/01-kapitel.md"),
        "Er ging.\n",
    );
    assert_eq!(
        new_names(temp.path(), "Gestern Quastenfels lachte.\n"),
        ["Quastenfels"]
    );
}

#[test]
fn each_mark_has_the_date_of_its_scene_and_each_card_its_stand_there() {
    let temp = tempfile::tempdir().expect("temp folder");
    series(temp.path());
    write(
        &temp.path().join("baende/01-band/band.yml"),
        "band: 1\ntitel: Eins\nerzaehlzeit:\n  beginn: 1488\n",
    );
    write(
        &temp.path().join("almanach/figuren/greta.md"),
        "---\nname: Greta Tann\ngeburt: 1457-04-02\n---\n\n## Verlauf\n\n\
         - ab 1480 | Beruf | Schreiberin\n- ab 1491-06 | Beruf | Rätin\n",
    );
    // The chapter on disk has no dates; the text in the editor counts.
    let chapter = "baende/01-band/manuskript/01-kapitel.md";
    write(
        &temp.path().join(chapter),
        "---\ntitel: Eins\n---\n\nText.\n",
    );
    let text = "---\ntitel: Eins\n---\n\n<!-- datum: 1488-04-02 -->\nGreta Tann am Kai.\n\n---\n\n\
                <!-- datum: 1491 -->\nGreta Tann kam zurück, mit Aktenberg.\n\n---\n\n\
                Wieder Greta Tann.\n";
    let scanner = scanner(temp.path());
    let names = scanner.scan(text.to_owned(), Some(chapter.to_owned()));
    assert_eq!(
        names.dates,
        [
            "2. April 1488",
            "1. Januar 1491 bis 31. Dezember 1491",
            "1. Januar 1488 bis 31. Dezember 1488"
        ]
    );
    let dates: Vec<(String, Option<u32>)> = names
        .marks
        .iter()
        .map(|m| (marked(text, m), m.date))
        .collect();
    let row = |t: &str, date: u32| (t.to_owned(), Some(date));
    assert_eq!(
        dates,
        [
            row("Greta Tann", 0),
            row("Greta Tann", 1),
            row("Aktenberg", 1),
            row("Greta Tann", 2)
        ]
    );
    let state = |value: &str, certain: bool| CardState {
        statement: "Beruf".to_owned(),
        value: value.to_owned(),
        certain,
    };
    assert_eq!(
        card(&names, "greta").stands,
        [
            CardStand {
                date: 0,
                age: Some("Alter 31".to_owned()),
                states: vec![state("Schreiberin", true)],
            },
            CardStand {
                date: 1,
                age: Some("Alter 33 oder 34".to_owned()),
                states: vec![state("Schreiberin", false), state("Rätin", false)],
            },
            CardStand {
                date: 2,
                age: Some("Alter 30 oder 31".to_owned()),
                states: vec![state("Schreiberin", true)],
            },
        ]
    );
    // A place without history has nothing at a date.
    assert!(card(&names, "aktenberg").stands.is_empty());

    // Without the chapter, no dates.
    let names = scanner.scan(text.to_owned(), None);
    assert!(names.dates.is_empty());
    assert!(names.marks.iter().all(|m| m.date.is_none()));
    assert!(names.cards.iter().all(|c| c.stands.is_empty()));
}

#[test]
fn a_folder_without_series_is_refused() {
    let temp = tempfile::tempdir().expect("temp folder");
    assert!(NameScanner::open(temp.path().to_str().expect("UTF-8").to_owned()).is_err());
}

#[test]
fn a_decided_suggestion_is_confirmed_or_gone_and_can_be_taken_back() {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path();
    series(root);
    let path = root.to_str().expect("UTF-8 path").to_owned();
    let text = "Tann kam. Dann Tann.".to_owned();
    let marks = scanner(root).scan(text.clone(), None).marks;
    assert_eq!(marks.len(), 2);
    assert!(marks.iter().all(|m| !m.certain && !m.confirmed));
    let first = marks[0].place.clone().expect("place");
    let second = marks[1].place.clone().expect("place");
    assert_eq!((first.nr, second.nr), (1, 2));

    writer_ffi::decide_mention(
        path.clone(),
        first.clone(),
        Some(entry(EntryType::Figure, "jost")),
        "baende/01/manuskript/01.md".to_owned(),
        false,
    )
    .expect("decide");
    writer_ffi::decide_mention(path.clone(), second, None, String::new(), false).expect("decide");
    let found = scanner(root).scan(text.clone(), None);
    assert!(found.unknown.is_empty(), "{:?}", found.unknown);
    let marks = found.marks;
    assert_eq!(marks.len(), 1);
    assert!(marks[0].certain && marks[0].confirmed);
    assert_eq!(marks[0].entries, [entry(EntryType::Figure, "jost")]);
    assert_eq!(marks[0].place, Some(first.clone()));

    writer_ffi::forget_mention(path, first).expect("forget");
    let marks = scanner(root).scan(text, None).marks;
    assert_eq!(marks.len(), 1);
    assert!(!marks[0].certain && !marks[0].confirmed);
}

#[test]
fn the_list_of_findings_offers_the_candidates_by_name() {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path();
    series(root);
    write(&root.join("baende/01/band.yml"), "band: 1\ntitel: Eins\n");
    write(&root.join("baende/01/manuskript/01.md"), "Tann kam.\n");
    let review = writer_ffi::review_series_run(
        root.to_str().expect("UTF-8 path").to_owned(),
        writer_ffi::FindingScope::Series,
        vec!["erwaehnungen".to_owned()],
    )
    .expect("review");
    assert_eq!(review.findings.len(), 1);
    assert_eq!(review.findings[0].origin, "Erwähnungen");
    let mention = review.findings[0].mention.clone().expect("mention");
    let names: Vec<_> = mention.candidates.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Greta Tann", "Jost Tann"]);
    assert_eq!(
        mention.candidates[1].entry,
        entry(EntryType::Figure, "jost")
    );
}

#[test]
fn a_very_long_suggested_name_gets_no_place_for_the_editor() {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path();
    series(root);
    let long = vec![format!("Q{}", "u".repeat(63)); 15].join(" ");
    assert!(long.len() > 900);
    write(
        &root.join("almanach/figuren/lang.md"),
        &format!("---\nname: {long}\n---\n"),
    );
    write(
        &root.join("almanach/orte/lang.md"),
        &format!("---\nname: {long}\n---\n"),
    );
    let marks = scanner(root)
        .scan(format!("{long} kam. Tann ging."), None)
        .marks;
    let long_mark = marks.iter().find(|m| m.from == 0).expect("long name");
    assert!(!long_mark.certain && long_mark.place.is_none());
    let tann = marks.iter().find(|m| m.from > 0).expect("Tann");
    assert!(!tann.certain && tann.place.is_some());
}
