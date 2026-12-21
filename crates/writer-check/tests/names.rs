//! Spellings close to the names of the almanac in small series.

use std::fs;
use std::path::Path;

use writer_check::{
    Finding, FindingKind, MAX_FINDINGS, Origin, ReviewScope, all_findings, check_names,
    check_names_in,
};
use writer_model::load_series;

const FIRST: &str = "baende/01-erster/manuskript/01-kapitel.md";
const SECOND: &str = "baende/01-erster/manuskript/02-kapitel.md";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

/// A series with Bernadette (alias "Detta"), Jost and a chapter for each of `chapters`.
fn series(chapters: &[&str]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(root.path(), "reihe.yml", "titel: Testreihe\nsprache: de\n");
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\n",
    );
    write(
        root.path(),
        "almanach/figuren/bernadette.md",
        "---\nname: Bernadette von Aktenberg\naliase: [Detta]\n---\n",
    );
    write(
        root.path(),
        "almanach/figuren/jost.md",
        "---\nname: Jost\n---\n",
    );
    for (index, text) in chapters.iter().enumerate() {
        write(
            root.path(),
            &format!("baende/01-erster/manuskript/{:02}-kapitel.md", index + 1),
            &format!("---\nnummer: {}\n---\n\n# Titel\n\n{text}\n", index + 1),
        );
    }
    root
}

fn findings(root: &Path) -> Vec<Finding> {
    check_names(&load_series(root).expect("series"))
}

/// The findings of one chapter with `text`, in which Bernadette is named often enough.
fn of_text(text: &str) -> Vec<Finding> {
    let root = series(&[&format!("Bernadette, Bernadette und Bernadette.\n\n{text}")]);
    findings(root.path())
}

#[test]
fn a_name_with_one_wrong_letter_is_found() {
    for word in [
        "Bernadete",
        "Bernadettte",
        "Bernadetet",
        "Bernadotte",
        "BERNADETE",
    ] {
        let found = of_text(&format!("Dann kam {word} herein."));
        assert_eq!(found.len(), 1, "{word}");
        assert_eq!(found[0].kind, FindingKind::NameVariant);
        assert_eq!(found[0].path, Path::new(FIRST));
        assert_eq!(found[0].line, Some(9));
        assert_eq!(found[0].suggestion, None);
        assert_eq!(
            found[0].message,
            format!(
                "„{word}“ ist fast ein Name aus dem Almanach: Bernadette von Aktenberg (figuren/bernadette)."
            )
        );
    }
}

#[test]
fn aliases_count_like_names() {
    let root = series(&["Detta kam, Detta ging. Deta blieb."]);
    assert_eq!(findings(root.path()).len(), 1);
}

#[test]
fn names_their_endings_and_other_words_are_no_findings() {
    for text in [
        "Bernadettes Hut lag da.",
        "Bernadetten kannte jeder.",
        "Sie trug eine bernadete Farbe.",
        "Dann kam Bernd herein.",
        "Dann kam Gernadette herein.",
        "Jest und Josta waren da.",
        "Der Mann sprach Vom Wetter.",
        "Dann kam Bernatete herein.",
    ] {
        assert_eq!(of_text(text), Vec::new(), "{text}");
    }
}

#[test]
fn a_name_in_another_case_is_no_misspelling() {
    let root = series(&[
        "Goldener Hirsch, Goldener Hirsch, Goldener Hirsch. Im Goldenen Hirsch, zum Hirsche.",
        "Das Formular, ein Formular, viele Formulare. Der Unversicherte, ein Unversicherter, der Unversicherte.",
        "Alter Wald, Alter Wald, im Alten Wald.",
        "Goldenes, Goldene, Goldenem und Formularen, Goldenar.",
    ]);
    for (id, name) in [
        ("hirsch", "Goldener Hirsch"),
        ("a38", "Formular A38"),
        ("wald", "Alter Wald"),
        ("fafnir", "Fafnir der Unversicherte"),
    ] {
        write(
            root.path(),
            &format!("almanach/figuren/{id}.md"),
            &format!("---\nname: {name}\n---\n"),
        );
    }
    let found = findings(root.path());
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.starts_with("„Goldenar“"));
}

#[test]
fn a_name_in_a_link_counts_for_how_often_it_occurs() {
    let root = series(&["[[Bernadette]] kam, [[Bernadette]] ging. Bernadete blieb."]);
    let found = findings(root.path());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, FindingKind::NameVariant);
}

#[test]
fn a_word_as_frequent_as_the_name_is_no_misspelling() {
    let root = series(&["Bernadette kam. Bernadotte ging."]);
    assert_eq!(findings(root.path()), Vec::new());
    // The name in the ending of another case counts for the name.
    let root = series(&["Bernadette kam. Bernadettes Hut. Bernadotte ging."]);
    assert_eq!(findings(root.path()).len(), 1);
    // A name that is nowhere in the text cannot tell.
    let root = series(&["Bernadotte ging."]);
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn a_name_of_another_entry_is_no_misspelling() {
    let root = series(&["Bernadette, Bernadette und Bernadotte."]);
    write(
        root.path(),
        "almanach/figuren/zweite.md",
        "---\nname: Bernadotte\n---\n",
    );
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn only_prose_is_checked() {
    for text in [
        "Der `Bernadete` im Code.",
        "> Bernadete im Zitat.",
        "<!-- Bernadete im Kommentar -->",
        "## Bernadete",
        "## Werkstatt\n\nBernadete kommt später.",
    ] {
        assert_eq!(of_text(text), Vec::new(), "{text}");
    }
}

#[test]
fn a_chapter_has_one_finding_for_each_spelling() {
    let root = series(&[
        "Bernadette, Bernadette, Bernadette, Bernadette, Bernadette.\n\nBernadete und Bernadete.\n\nBernadotte.",
        "Bernadete.",
    ]);
    let places: Vec<_> = findings(root.path())
        .into_iter()
        .map(|f| (f.path.to_string_lossy().into_owned(), f.line))
        .collect();
    assert_eq!(
        places,
        [
            (FIRST.to_owned(), Some(9)),
            (FIRST.to_owned(), Some(11)),
            (SECOND.to_owned(), Some(7))
        ]
    );
}

#[test]
fn a_scope_counts_the_words_of_the_whole_series() {
    let root = series(&["Bernadette und Bernadette.", "Bernadete.", "Bernadotte."]);
    let folder = load_series(root.path()).expect("series");
    let scope = ReviewScope::Chapter {
        book: "01-erster".to_owned(),
        file: "02-kapitel.md".to_owned(),
    };
    let found = check_names_in(&folder, &scope);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, Path::new(SECOND));
}

#[test]
fn a_link_close_to_a_name_is_found_once() {
    // The word in the brackets has no second finding.
    let found = of_text("Dann kam [[Bernadete]] herein.");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, FindingKind::LinkVariant);
    assert_eq!(found[0].line, Some(9));
    assert_eq!(found[0].suggestion, None);
    assert_eq!(
        found[0].message,
        "Der Verweis „Bernadete“ führt zu keinem Eintrag. Ähnlich heißt Bernadette von Aktenberg (figuren/bernadette)."
    );
}

#[test]
fn links_are_compared_with_names_aliases_and_ids() {
    for (link, found) in [
        ("[[Bernadette von Aktenburg]]", 1),
        ("[[Bernadette von Aktnburg|sie]]", 1),
        ("[[Bernadette von Aktnburk]]", 0),
        ("[[Dette]]", 1),
        ("[[Datte]]", 0),
        ("[[Jos#Jugend]]", 1),
        ("[[jots.md]]", 1),
        ("[[Kapitel 2]]", 0),
        ("[[01-kapitel]]", 0),
        ("[[figuren/bernadete]]", 0),
        ("![[Jos]]", 0),
        ("[[Jost]]", 0),
        ("[[J]]", 0),
    ] {
        assert_eq!(of_text(link).len(), found, "{link}");
    }
}

#[test]
fn the_nearest_name_wins_and_of_two_the_first() {
    let root = series(&["[[Bernadetta]] und [[Bernadettx]]"]);
    write(
        root.path(),
        "almanach/figuren/zweite.md",
        "---\nname: Bernadettas\n---\n",
    );
    let found = findings(root.path());
    let named: Vec<_> = found
        .iter()
        .map(|f| f.message.rsplit('(').next().expect("entry"))
        .collect();
    assert_eq!(named, ["figuren/bernadette).", "figuren/bernadette)."]);
    let root = series(&["[[Bernadettaz]]"]);
    write(
        root.path(),
        "almanach/figuren/zweite.md",
        "---\nname: Bernadettas\n---\n",
    );
    assert!(findings(root.path())[0].message.contains("figuren/zweite"));
}

#[test]
fn a_link_to_a_chapter_is_no_misspelling() {
    let root = series(&["[[02-kapitel]]"]);
    write(
        root.path(),
        "almanach/figuren/kapitel.md",
        "---\nname: 03-Kapitel\n---\n",
    );
    write(root.path(), SECOND, "---\nnummer: 2\n---\n");
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn a_link_in_an_entry_is_checked_with_the_whole_series_only() {
    let root = series(&["Text."]);
    write(
        root.path(),
        "almanach/figuren/jost.md",
        "---\nname: Jost\n---\n\nKennt [[Bernadete]].\n",
    );
    let folder = load_series(root.path()).expect("series");
    let found = check_names(&folder);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, Path::new("almanach/figuren/jost.md"));
    assert_eq!(found[0].line, Some(5));
    let scope = ReviewScope::Book("01-erster".to_owned());
    assert_eq!(check_names_in(&folder, &scope), Vec::new());
}

#[test]
fn a_check_returns_no_more_than_the_limit() {
    let links = "[[Bernadete]] ".repeat(MAX_FINDINGS + 10);
    let root = series(&[&links]);
    assert_eq!(findings(root.path()).len(), MAX_FINDINGS);
}

#[test]
fn without_entries_there_are_no_findings() {
    let root = series(&["Bernadette, Bernadette, Bernadete, [[Bernadete]]."]);
    fs::remove_dir_all(root.path().join("almanach")).expect("remove");
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn the_findings_stand_in_the_list_with_their_origin() {
    let root = series(&["Bernadette, Bernadette und Bernadete."]);
    let folder = load_series(root.path()).expect("series");
    let origins: Vec<_> = all_findings(&folder)
        .iter()
        .map(|f| f.kind.origin())
        .collect();
    assert_eq!(origins, [Origin::Names]);
}

#[test]
fn the_test_series_has_no_finding() {
    let folder = load_series(&writer_model::testdaten::reihe_pfad()).expect("series");
    assert_eq!(check_names(&folder), Vec::new());
}
