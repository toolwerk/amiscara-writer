//! The list of findings of the wrapper: a run, an intended finding and a proposal.

use std::fs;
use std::path::Path;

use writer_ffi::{
    EntryType, FindingScope, ReviewFailure, SeriesError, apply_finding_suggestion, finding_checks,
    load_almanac, review_series, review_series_run, set_finding_intended,
};
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

const MERLE: &str = "almanach/figuren/merle.md";

/// Merle with an age that does not fit and a chapter after her death.
fn series() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(root.path(), "reihe.yml", "titel: Testreihe\nsprache: de\n");
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n",
    );
    write(
        root.path(),
        MERLE,
        "---\nname: Merle Fanholt\ngeburt: 1990-01-01\ntod: 2026-04-01\n---\n\n## Verlauf\n\n- am 2026-03-01 | Alter | 31 | Akte\n",
    );
    write(
        root.path(),
        "baende/01-erster/manuskript/01-ankunft.md",
        "# Ankunft\n\nAm Morgen kam [[Merle Fanholt]] ins Amt.\n",
    );
    root
}

#[test]
fn the_list_matches_the_core() {
    let root = reihe_pfad();
    let core = writer_check::review(&root, &writer_model::load_series(&root).expect("core"));
    let review = review_series(path_string(&root)).expect("wrapper");
    assert_eq!(review.note, core.note);
    assert_eq!(review.findings.len(), core.findings.len());
    for (finding, core) in review.findings.iter().zip(&core.findings) {
        assert_eq!(finding.message, core.finding.message);
        assert_eq!(finding.origin, core.origin.label());
        assert_eq!(finding.line, core.finding.line.map(|l| l as u64));
        assert_eq!(finding.path, core.mark.path);
    }
}

#[test]
fn a_missing_folder_is_an_error_with_text() {
    let error = review_series("/gibt/es/nicht".to_owned()).expect_err("missing");
    assert_eq!(error, SeriesError::NotAFolder);
}

#[test]
fn a_run_an_intended_finding_and_a_proposal() {
    let root = series();
    let path = path_string(root.path());
    let review = review_series(path.clone()).expect("review");
    assert_eq!(review.findings.len(), 2);

    let age = &review.findings[0];
    assert_eq!(age.origin, "Konsistenz");
    assert_eq!(age.path, MERLE);
    assert_eq!(age.chapter, None);
    assert_eq!(age.line, Some(9));
    assert_eq!(
        age.excerpt.as_deref(),
        Some("- am 2026-03-01 | Alter | 31 | Akte")
    );
    // The form of the entry knows the line of the finding in its section.
    let almanac = load_almanac(path.clone()).expect("almanac");
    let merle = almanac
        .entries
        .iter()
        .find(|e| e.kind == EntryType::Figure && e.id == "merle")
        .expect("merle");
    let history = merle
        .content
        .sections
        .iter()
        .find(|s| s.title == "Verlauf")
        .expect("Verlauf");
    assert_eq!(history.text_line, age.line);
    assert_eq!(history.text, "- am 2026-03-01 | Alter | 31 | Akte");
    assert!(
        merle
            .content
            .sections
            .iter()
            .filter(|s| s.title != "Verlauf")
            .all(|s| s.text_line.is_none())
    );
    let suggestion = age.suggestion.clone().expect("proposal");
    assert_eq!(suggestion.text, "Alter 36 statt 31 eintragen.");

    let chapter = &review.findings[1];
    let place = chapter.chapter.as_ref().expect("chapter");
    assert_eq!(place.book_folder, "01-erster");
    assert_eq!(place.file, "01-ankunft.md");
    assert_eq!(chapter.suggestion, None);

    set_finding_intended(path.clone(), chapter.mark.clone(), true).expect("intended");
    let again = review_series(path.clone()).expect("review");
    assert!(again.findings[1].intended);
    assert!(!again.findings[0].intended);
    set_finding_intended(path.clone(), chapter.mark.clone(), false).expect("taken back");
    assert!(!review_series(path.clone()).expect("review").findings[1].intended);

    apply_finding_suggestion(path.clone(), MERLE.to_owned(), suggestion.clone()).expect("applied");
    let text = fs::read_to_string(root.path().join(MERLE)).expect("read");
    assert!(text.ends_with("- am 2026-03-01 | Alter | 36 | Akte\n"));
    assert_eq!(
        review_series(path.clone()).expect("review").findings.len(),
        1
    );

    let error = apply_finding_suggestion(path.clone(), MERLE.to_owned(), suggestion.clone())
        .expect_err("gone");
    assert_eq!(error, ReviewFailure::Changed);
    assert!(error.to_string().contains("neu prüfen"));
    let error =
        apply_finding_suggestion(path, "../x.md".to_owned(), suggestion).expect_err("outside");
    assert_eq!(error, ReviewFailure::Path);
}

#[test]
fn an_unreadable_list_is_a_failure_with_text() {
    let root = series();
    write(root.path(), "pruefung/gewollt.yml", "art: alter\n");
    let path = path_string(root.path());
    let review = review_series(path.clone()).expect("review");
    assert!(review.note.is_some());
    let error =
        set_finding_intended(path, review.findings[0].mark.clone(), true).expect_err("refused");
    assert!(matches!(error, ReviewFailure::Store { .. }));
    assert!(error.to_string().contains("gewollt.yml"));
}

#[test]
fn a_run_takes_a_scope_and_the_names_of_checks() {
    let root = series();
    let path = path_string(root.path());
    let checks = finding_checks();
    let names: Vec<_> = checks
        .iter()
        .map(|c| (c.id.as_str(), c.label.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("konsistenz", "Konsistenz"),
            ("zeit", "Zeit"),
            ("namen", "Namen"),
            ("stil", "Stil"),
            ("erwaehnungen", "Erwähnungen"),
            ("typografie", "Typografie"),
        ]
    );
    let all: Vec<String> = checks.into_iter().map(|c| c.id).collect();
    let run = |scope, checks: &[String]| {
        review_series_run(path.clone(), scope, checks.to_vec())
            .expect("review")
            .findings
    };
    assert_eq!(
        run(FindingScope::Series, &all),
        review_series(path.clone()).expect("review").findings
    );
    let chapter = FindingScope::Chapter {
        book_folder: "01-erster".to_owned(),
        file: "01-ankunft.md".to_owned(),
    };
    let book = FindingScope::Book {
        book_folder: "01-erster".to_owned(),
    };
    for scope in [chapter, book] {
        let found = run(scope, &all);
        assert_eq!(found.len(), 1);
        assert!(found[0].chapter.is_some());
    }
    // An unknown name is passed over, the one beside it counts.
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nstil:\n  fuellwoerter: [eigentlich]\ntypografie:\n  anfuehrungszeichen: deutsch\n",
    );
    write(
        root.path(),
        "baende/01-erster/manuskript/02-markt.md",
        "# Markt\n\nEs war eigentlich leer. \"Ja.\"\n",
    );
    let style = run(
        FindingScope::Series,
        &["stil".to_owned(), "gibt-es-nicht".to_owned()],
    );
    let origins: Vec<_> = style.iter().map(|f| f.origin.as_str()).collect();
    assert_eq!(origins, ["Stil"]);
    assert!(run(FindingScope::Series, &[]).is_empty());
    // A book or chapter renamed outside is an error, not a clean bill.
    for scope in [
        FindingScope::Book {
            book_folder: "02-weg".to_owned(),
        },
        FindingScope::Chapter {
            book_folder: "01-erster".to_owned(),
            file: "09-weg.md".to_owned(),
        },
    ] {
        let error = review_series_run(path.clone(), scope, all.clone()).expect_err("gone");
        assert_eq!(error, SeriesError::ScopeGone);
        assert!(error.to_string().contains("neu laden"));
    }
    assert_eq!(
        review_series_run("/gibt/es/nicht".to_owned(), FindingScope::Series, all),
        Err(SeriesError::NotAFolder)
    );
}
