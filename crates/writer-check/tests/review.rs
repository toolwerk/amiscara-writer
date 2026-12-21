//! The list of findings: places, intended findings and proposals, in small series.

use std::fs;
use std::path::Path;

use writer_check::{
    FindingKind, INTENDED_FILE, IntendedMark, MAX_FINDINGS, MAX_INTENDED, Origin, REVIEW_FOLDER,
    Review, ReviewError, ReviewRun, ReviewScope, Suggestion, apply_suggestion, review, review_run,
    set_intended,
};
use writer_model::load_series;

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

/// A series with the Gregorian calendar and book 1 in `2026-05` to `2026-06`, with the
/// files `files` as path and text.
fn series(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(root.path(), "reihe.yml", "titel: Testreihe\nsprache: de\n");
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\nerzaehlzeit:\n  beginn: 2026-05\n  ende: 2026-06\n",
    );
    for (path, text) in files {
        write(root.path(), path, text);
    }
    root
}

fn run(root: &Path) -> Review {
    review(root, &load_series(root).expect("series"))
}

fn figure(fields: &str, history: &str) -> String {
    format!("---\nname: Merle Fanholt\n{fields}---\n\n## Verlauf\n\n{history}")
}

const MERLE: &str = "almanach/figuren/merle.md";
const CHAPTER: &str = "baende/01-erster/manuskript/01-ankunft.md";
const STORE: &str = "pruefung/gewollt.yml";

/// Merle with an age that does not fit (line 9, proposal 36) and a chapter after her
/// death (line 3).
fn merle_series() -> tempfile::TempDir {
    series(&[
        (
            MERLE,
            &figure(
                "geburt: 1990-01-01\ntod: 2026-04-01\n",
                "- am 2026-03-01 | Alter | 31 | Akte\n",
            ),
        ),
        (
            CHAPTER,
            "# Ankunft\n\n  Am Morgen kam [[Merle Fanholt]] ins Amt.  \n",
        ),
    ])
}

#[test]
fn findings_come_with_origin_place_and_proposal() {
    let root = merle_series();
    let found = run(root.path());
    assert_eq!(found.note, None);
    assert_eq!(found.findings.len(), 2);

    let age = &found.findings[0];
    assert_eq!(age.finding.kind, FindingKind::Age);
    assert_eq!(age.origin, Origin::Consistency);
    assert_eq!(age.finding.line, Some(9));
    assert_eq!(
        age.excerpt.as_deref(),
        Some("- am 2026-03-01 | Alter | 31 | Akte")
    );
    assert_eq!(
        age.finding.suggestion,
        Some(Suggestion {
            column: None,
            line: 9,
            old: "31".to_owned(),
            new: "36".to_owned()
        })
    );
    assert_eq!(age.mark.kind, "alter");
    assert_eq!(age.mark.path, MERLE);
    assert_eq!(age.mark.message, age.finding.message);
    assert_eq!(age.mark.place.as_ref().map(String::len), Some(16));
    assert!(!age.intended);

    let chapter = &found.findings[1];
    assert_eq!(chapter.finding.kind, FindingKind::Lifetime);
    assert_eq!(chapter.mark.path, CHAPTER);
    assert_eq!(
        chapter.excerpt.as_deref(),
        Some("Am Morgen kam [[Merle Fanholt]] ins Amt.")
    );
    assert_eq!(chapter.finding.suggestion, None);
}

#[test]
fn style_findings_stand_in_the_list_and_are_told_apart_by_their_line() {
    let root = merle_series();
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nstil:\n  fuellwoerter: [eigentlich]\n",
    );
    write(
        root.path(),
        "baende/01-erster/manuskript/02-markt.md",
        "# Markt\n\nDer Markt war eigentlich leer.\n\nSie wollte eigentlich nur Brot.\n",
    );
    // A chapter that sorts before the one with the finding of consistency.
    write(
        root.path(),
        "baende/01-erster/manuskript/00-prolog.md",
        "# Prolog\n\nEs war eigentlich still.\n",
    );
    let found = run(root.path());
    let style: Vec<_> = found
        .findings
        .iter()
        .filter(|f| f.origin == Origin::Style)
        .collect();
    assert_eq!(style.len(), 3);
    assert!(style[0].mark.path.ends_with("00-prolog.md"));
    let style = &style[1..];
    assert!(style.iter().all(|f| f.finding.kind == FindingKind::Filler));
    assert!(style.iter().all(|f| f.finding.suggestion.is_none()));
    assert_eq!(style[0].finding.message, style[1].finding.message);
    assert_eq!(style[0].finding.line, Some(3));
    assert_eq!(style[1].finding.line, Some(5));
    assert_ne!(style[0].mark, style[1].mark);
    // Consistency and style stand together, sorted by path and line.
    assert_eq!(found.findings.len(), 5);
    assert_eq!(found.findings[1].origin, Origin::Style);
    assert_eq!(found.findings[2].origin, Origin::Consistency);
    let places: Vec<_> = found
        .findings
        .iter()
        .map(|f| (f.mark.path.clone(), f.finding.line))
        .collect();
    let mut sorted = places.clone();
    sorted.sort();
    assert_eq!(places, sorted);

    // Intended holds for the one line only.
    set_intended(root.path(), &style[0].mark, true).expect("intended");
    let again = run(root.path());
    let style: Vec<_> = again
        .findings
        .iter()
        .filter(|f| f.origin == Origin::Style)
        .collect();
    assert!(!style[0].intended);
    assert!(style[1].intended);
    assert!(!style[2].intended);
}

#[test]
fn an_age_with_several_possible_values_has_no_proposal() {
    let root = series(&[(
        MERLE,
        &figure("geburt: 1991-05-07\n", "- am Band 1 | Alter | 31 | Akte\n"),
    )]);
    let found = run(root.path());
    assert_eq!(found.findings.len(), 1);
    assert_eq!(found.findings[0].finding.suggestion, None);
}

#[test]
fn a_finding_without_a_line_has_no_place() {
    let root = series(&[(MERLE, &figure("geburt: 2000-01-01\ntod: 1990-01-01\n", ""))]);
    let found = run(root.path());
    assert_eq!(found.findings.len(), 1);
    assert_eq!(found.findings[0].excerpt, None);
    assert_eq!(found.findings[0].mark.place, None);
    set_intended(root.path(), &found.findings[0].mark, true).expect("intended");
    assert!(run(root.path()).findings[0].intended);
}

#[test]
fn intended_is_remembered_and_taken_back() {
    let root = merle_series();
    let found = run(root.path());
    let mark = found.findings[1].mark.clone();
    assert!(!root.path().join(REVIEW_FOLDER).exists());

    set_intended(root.path(), &mark, true).expect("intended");
    let text = fs::read_to_string(root.path().join(STORE)).expect("store");
    assert!(text.starts_with("# Funde, die als gewollt markiert sind."));
    assert!(text.contains("- art: \"lebenszeit\"\n"));
    assert!(text.contains(&format!("  datei: \"{CHAPTER}\"\n")));
    assert!(text.contains("  stelle: \""));
    // Twice changes nothing.
    set_intended(root.path(), &mark, true).expect("intended");
    assert_eq!(
        fs::read_to_string(root.path().join(STORE)).expect("store"),
        text
    );

    let again = run(root.path());
    assert_eq!(again.note, None);
    assert!(!again.findings[0].intended);
    assert!(again.findings[1].intended);
    // The loader passes over the folder without a message.
    let folder = load_series(root.path()).expect("series");
    assert!(
        folder
            .messages
            .iter()
            .all(|m| !m.path.starts_with(REVIEW_FOLDER))
    );

    set_intended(root.path(), &mark, false).expect("taken back");
    assert!(!run(root.path()).findings[1].intended);
    let text = fs::read_to_string(root.path().join(STORE)).expect("store");
    assert!(text.ends_with("[]\n"));
    // Taking back what is not there changes nothing either.
    set_intended(root.path(), &mark, false).expect("taken back");
    // No leftovers beside the list.
    let names: Vec<_> = fs::read_dir(root.path().join(REVIEW_FOLDER))
        .expect("folder")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(names, [INTENDED_FILE]);
}

#[test]
fn a_moved_line_stays_intended_a_changed_line_is_open_again() {
    let root = merle_series();
    let mark = run(root.path()).findings[1].mark.clone();
    set_intended(root.path(), &mark, true).expect("intended");

    write(
        root.path(),
        CHAPTER,
        "# Ankunft\n\nEin neuer Absatz davor.\n\nAm Morgen kam [[Merle Fanholt]] ins Amt.\n",
    );
    let moved = run(root.path());
    assert_eq!(moved.findings[1].finding.line, Some(5));
    assert!(moved.findings[1].intended);

    write(
        root.path(),
        CHAPTER,
        "# Ankunft\n\nAm Abend kam [[Merle Fanholt]] ins Amt.\n",
    );
    assert!(!run(root.path()).findings[1].intended);
}

#[test]
fn a_message_with_special_characters_survives_the_list() {
    let root = tempfile::tempdir().expect("dir");
    let mark = IntendedMark {
        kind: "alter".to_owned(),
        path: "almanach/figuren/a \"b\".md".to_owned(),
        message: "Text: mit \\ und # und „Zeichen“\tund 'mehr'.".to_owned(),
        place: None,
    };
    let other = IntendedMark {
        place: Some("0123456789abcdef".to_owned()),
        ..mark.clone()
    };
    set_intended(root.path(), &mark, true).expect("intended");
    set_intended(root.path(), &other, true).expect("intended");
    // Removing one keeps the other: the place tells them apart.
    set_intended(root.path(), &mark, false).expect("taken back");
    let text = fs::read_to_string(root.path().join(STORE)).expect("store");
    assert_eq!(text.matches("- art:").count(), 1);
    assert!(text.contains("stelle: \"0123456789abcdef\""));
    set_intended(root.path(), &other, false).expect("taken back");
    set_intended(root.path(), &mark, true).expect("intended");
    set_intended(root.path(), &mark, false).expect("taken back");
}

#[test]
fn an_unreadable_list_is_reported_and_never_written_over() {
    for broken in [
        "art: alter\n",
        "- art: [\n",
        "- art: alter\n  datei: a.md\n",
        "- art: alter\n  datei: a.md\n  fund: Text\n  stelle: [1]\n",
        "- &a [x, x]\n- [*a, *a]\n",
    ] {
        let root = merle_series();
        write(root.path(), STORE, broken);
        let found = run(root.path());
        let note = found.note.expect("note");
        assert!(
            note.starts_with("`pruefung/gewollt.yml` ist nicht lesbar"),
            "{note}"
        );
        assert!(found.findings.iter().all(|f| !f.intended));
        let error = set_intended(root.path(), &found.findings[0].mark, true).expect_err("refused");
        assert!(matches!(error, ReviewError::Store(_)), "{error:?}");
        assert!(error.to_string().contains("Writer ändert die Datei nicht"));
        assert_eq!(
            fs::read_to_string(root.path().join(STORE)).expect("store"),
            broken
        );
    }
}

#[test]
fn a_list_that_would_grow_too_large_is_not_written() {
    let root = tempfile::tempdir().expect("dir");
    let mark = |n: usize| IntendedMark {
        kind: "alter".to_owned(),
        path: "almanach/figuren/a.md".to_owned(),
        message: format!("{n} {}", "x".repeat(300 * 1024)),
        place: None,
    };
    for n in 0..3 {
        set_intended(root.path(), &mark(n), true).expect("intended");
    }
    let before = fs::read(root.path().join(STORE)).expect("store");
    assert_eq!(
        set_intended(root.path(), &mark(3), true),
        Err(ReviewError::Full)
    );
    assert_eq!(fs::read(root.path().join(STORE)).expect("store"), before);
    // What is there is still read and can be taken back.
    set_intended(root.path(), &mark(0), false).expect("taken back");
}

/// A list of `count` entries as Writer writes them.
fn entries(count: usize) -> String {
    (0..count)
        .map(|n| format!("- art: \"alter\"\n  datei: \"a.md\"\n  fund: \"{n}\"\n"))
        .collect()
}

#[test]
fn a_full_list_takes_no_further_entry() {
    let root = tempfile::tempdir().expect("dir");
    let full = entries(MAX_INTENDED);
    write(root.path(), STORE, &full);
    let mark = |message: &str| IntendedMark {
        kind: "alter".to_owned(),
        path: "a.md".to_owned(),
        message: message.to_owned(),
        place: None,
    };
    assert_eq!(
        set_intended(root.path(), &mark("neu"), true),
        Err(ReviewError::Full)
    );
    assert_eq!(
        fs::read_to_string(root.path().join(STORE)).expect("store"),
        full
    );
    // An entry that is there already is no further one, and one can go.
    set_intended(root.path(), &mark("7"), true).expect("known");
    set_intended(root.path(), &mark("7"), false).expect("taken back");
    set_intended(root.path(), &mark("neu"), true).expect("room again");

    // One entry more than Writer keeps: the list is not read at all.
    let root = merle_series();
    let over = entries(MAX_INTENDED + 1);
    write(root.path(), STORE, &over);
    let found = run(root.path());
    assert!(
        found
            .note
            .expect("note")
            .contains("mehr als 10000 Einträge")
    );
    let error = set_intended(root.path(), &found.findings[0].mark, true).expect_err("refused");
    assert!(matches!(error, ReviewError::Store(_)));
    assert_eq!(
        fs::read_to_string(root.path().join(STORE)).expect("store"),
        over
    );
}

#[test]
fn a_list_too_large_or_not_utf8_is_reported_and_kept() {
    let mut large = b"# ".to_vec();
    large.resize(1024 * 1024 + 1, b'x');
    for (bytes, reason) in [
        (large, "größer als 1 MB"),
        (b"- art: \xff\n".to_vec(), "kein UTF-8"),
    ] {
        let root = merle_series();
        fs::create_dir_all(root.path().join(REVIEW_FOLDER)).expect("folder");
        fs::write(root.path().join(STORE), &bytes).expect("write");
        let found = run(root.path());
        let note = found.note.expect("note");
        assert!(note.contains(reason), "{note}");
        assert!(found.findings.iter().all(|f| !f.intended));
        let error = set_intended(root.path(), &found.findings[0].mark, true).expect_err("refused");
        assert!(matches!(error, ReviewError::Store(_)), "{error:?}");
        assert_eq!(fs::read(root.path().join(STORE)).expect("store"), bytes);
    }
}

#[test]
fn a_proposal_for_a_file_grown_too_large_is_refused() {
    let root = merle_series();
    let suggestion = run(root.path()).findings[0]
        .finding
        .suggestion
        .clone()
        .expect("proposal");
    let mut text = fs::read_to_string(root.path().join(MERLE)).expect("read");
    let size = usize::try_from(writer_model::MAX_MARKDOWN_BYTES).expect("size") + 1;
    text.push_str(&"x".repeat(size));
    fs::write(root.path().join(MERLE), &text).expect("write");
    assert_eq!(
        apply_suggestion(root.path(), Path::new(MERLE), &suggestion),
        Err(ReviewError::Path)
    );
    assert_eq!(
        fs::read_to_string(root.path().join(MERLE)).expect("read"),
        text
    );
}

#[test]
fn a_list_written_by_hand_is_read() {
    let root = merle_series();
    let found = run(root.path());
    let mark = &found.findings[1].mark;
    write(
        root.path(),
        STORE,
        &format!(
            "# von Hand\n- art: {}\n  datei: {}\n  fund: '{}'\n  stelle: {}\n",
            mark.kind,
            mark.path,
            mark.message,
            mark.place.as_deref().expect("place")
        ),
    );
    let found = run(root.path());
    assert_eq!(found.note, None);
    assert!(found.findings[1].intended);
    // An entry that stands there twice is taken back as a whole.
    let mark = found.findings[1].mark.clone();
    let text = fs::read_to_string(root.path().join(STORE)).expect("store");
    let entry = text.strip_prefix("# von Hand\n").expect("entry");
    write(root.path(), STORE, &format!("{entry}{entry}"));
    assert!(run(root.path()).findings[1].intended);
    set_intended(root.path(), &mark, false).expect("taken back");
    assert!(!run(root.path()).findings[1].intended);
    // Only comments or nothing: no intended findings, and writable.
    write(root.path(), STORE, "# leer\n");
    let found = run(root.path());
    assert_eq!(found.note, None);
    set_intended(root.path(), &found.findings[0].mark, true).expect("intended");
    assert!(run(root.path()).findings[0].intended);
}

#[test]
fn a_list_that_is_no_file_or_without_its_folder_is_reported() {
    // `pruefung` is a file, not a folder.
    let root = merle_series();
    write(root.path(), REVIEW_FOLDER, "keine Liste\n");
    let note = run(root.path()).note.expect("note");
    assert!(note.ends_with("`pruefung` ist kein Ordner."), "{note}");

    // `gewollt.yml` is a folder.
    let root = merle_series();
    fs::create_dir_all(root.path().join(STORE)).expect("folder");
    let found = run(root.path());
    let note = found.note.clone().expect("note");
    assert!(note.ends_with("Sie ist keine Datei."), "{note}");
    let error = set_intended(root.path(), &found.findings[0].mark, true).expect_err("refused");
    assert!(matches!(error, ReviewError::Store(_)), "{error:?}");

    // Without the folder there is no list and nothing to report.
    let root = merle_series();
    assert_eq!(run(root.path()).note, None);
}

#[cfg(unix)]
#[test]
fn links_are_neither_read_nor_written_through() {
    use std::os::unix::fs::symlink;

    // The list is a link.
    let root = merle_series();
    let outside = tempfile::tempdir().expect("dir");
    let target = outside.path().join("fremd.yml");
    fs::write(&target, "[]\n").expect("write");
    fs::create_dir_all(root.path().join(REVIEW_FOLDER)).expect("folder");
    symlink(&target, root.path().join(STORE)).expect("link");
    let found = run(root.path());
    let note = found.note.clone().expect("note");
    assert!(note.ends_with("Die Datei ist eine Verknüpfung."), "{note}");
    let error = set_intended(root.path(), &found.findings[0].mark, true).expect_err("refused");
    assert!(matches!(error, ReviewError::Store(_)));
    assert_eq!(fs::read_to_string(&target).expect("target"), "[]\n");

    // The folder is a link.
    let root = merle_series();
    symlink(outside.path(), root.path().join(REVIEW_FOLDER)).expect("link");
    let found = run(root.path());
    let note = found.note.clone().expect("note");
    assert!(note.ends_with("`pruefung` ist eine Verknüpfung."), "{note}");
    assert!(set_intended(root.path(), &found.findings[0].mark, true).is_err());
    assert!(!outside.path().join(INTENDED_FILE).exists());

    // The entry of a proposal is a link.
    let root = merle_series();
    let suggestion = run(root.path()).findings[0]
        .finding
        .suggestion
        .clone()
        .expect("proposal");
    let moved = outside.path().join("merle.md");
    fs::rename(root.path().join(MERLE), &moved).expect("move");
    symlink(&moved, root.path().join(MERLE)).expect("link");
    let before = fs::read_to_string(&moved).expect("read");
    assert_eq!(
        apply_suggestion(root.path(), Path::new(MERLE), &suggestion),
        Err(ReviewError::Path)
    );
    assert_eq!(fs::read_to_string(&moved).expect("read"), before);
}

#[test]
fn accepting_a_proposal_changes_only_the_age() {
    let root = merle_series();
    let found = run(root.path());
    let suggestion = found.findings[0]
        .finding
        .suggestion
        .clone()
        .expect("proposal");
    let before = fs::read_to_string(root.path().join(MERLE)).expect("read");
    apply_suggestion(root.path(), Path::new(MERLE), &suggestion).expect("applied");
    let after = fs::read_to_string(root.path().join(MERLE)).expect("read");
    assert_eq!(
        after,
        before.replace("| Alter | 31 | Akte", "| Alter | 36 | Akte")
    );
    assert_ne!(after, before);
    // The finding is gone, the other one stays.
    let again = run(root.path());
    assert_eq!(again.findings.len(), 1);
    assert_eq!(again.findings[0].finding.kind, FindingKind::Lifetime);
    // A second time the line no longer holds the old value.
    assert_eq!(
        apply_suggestion(root.path(), Path::new(MERLE), &suggestion),
        Err(ReviewError::Changed)
    );
    assert_eq!(
        fs::read_to_string(root.path().join(MERLE)).expect("read"),
        after
    );
}

#[test]
fn accepting_keeps_line_endings() {
    let text =
        figure("geburt: 1990-01-01\n", "- am 2026-03-01 | Alter | 31\n").replace('\n', "\r\n");
    let root = series(&[(MERLE, &text)]);
    let suggestion = run(root.path()).findings[0]
        .finding
        .suggestion
        .clone()
        .expect("proposal");
    apply_suggestion(root.path(), Path::new(MERLE), &suggestion).expect("applied");
    assert_eq!(
        fs::read_to_string(root.path().join(MERLE)).expect("read"),
        text.replace("| Alter | 31", "| Alter | 36")
    );
}

#[test]
fn a_proposal_that_does_not_fit_is_refused() {
    let root = merle_series();
    let before = fs::read_to_string(root.path().join(MERLE)).expect("read");
    let suggestion = |line: usize, old: &str, new: &str| Suggestion {
        line,
        column: None,
        old: old.to_owned(),
        new: new.to_owned(),
    };
    let apply = |path: &str, s: &Suggestion| apply_suggestion(root.path(), Path::new(path), s);
    for (path, s, error) in [
        (MERLE, suggestion(9, "32", "36"), ReviewError::Changed),
        (MERLE, suggestion(8, "31", "36"), ReviewError::Changed),
        (MERLE, suggestion(0, "31", "36"), ReviewError::Changed),
        (MERLE, suggestion(99, "31", "36"), ReviewError::Changed),
        (
            MERLE,
            suggestion(9, "31", "36 | x"),
            ReviewError::Suggestion,
        ),
        (MERLE, suggestion(9, "31", "3\n6"), ReviewError::Suggestion),
        (MERLE, suggestion(9, "31", ""), ReviewError::Suggestion),
        (
            "almanach/figuren/../figuren/merle.md",
            suggestion(9, "31", "36"),
            ReviewError::Path,
        ),
        ("../merle.md", suggestion(9, "31", "36"), ReviewError::Path),
        (CHAPTER, suggestion(3, "31", "36"), ReviewError::Path),
        (
            "almanach/figuren/fehlt.md",
            suggestion(9, "31", "36"),
            ReviewError::Path,
        ),
        (
            "almanach/figuren",
            suggestion(9, "31", "36"),
            ReviewError::Path,
        ),
    ] {
        assert_eq!(apply(path, &s), Err(error), "{path} {s:?}");
    }
    assert_eq!(
        fs::read_to_string(root.path().join(MERLE)).expect("read"),
        before
    );
    assert!(ReviewError::Changed.to_string().contains("neu prüfen"));
}

/// A series that writes German quotation marks and en dashes, with one chapter of the
/// text `text`.
fn typed_series(text: &str) -> tempfile::TempDir {
    let root = series(&[(CHAPTER, text)]);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\ntypografie:\n  anfuehrungszeichen: deutsch\n  gedankenstrich: halbgeviert\n",
    );
    root
}

const TYPED: &str = "# Ankunft\n\n\"Komm\", sagte sie - und \"geh\".\nZweite \"Zeile\" hier.\n";

fn proposals(root: &Path) -> Vec<Suggestion> {
    run(root)
        .findings
        .into_iter()
        .filter(|f| f.origin == Origin::Typography)
        .filter_map(|f| f.finding.suggestion)
        .collect()
}

#[test]
fn typography_findings_stand_last_in_the_list_with_place_and_proposal() {
    let root = typed_series(TYPED);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\ntypografie:\n  anfuehrungszeichen: deutsch\n  gedankenstrich: halbgeviert\nstil:\n  fuellwoerter: [komm]\n",
    );
    let found = run(root.path());
    assert_eq!(found.note, None);
    let origins: Vec<Origin> = found.findings.iter().map(|f| f.origin).collect();
    assert_eq!(origins[0], Origin::Style);
    assert_eq!(origins[1..], [Origin::Typography; 7]);
    let first = &found.findings[1];
    assert_eq!(first.finding.kind, FindingKind::Quotes);
    assert_eq!(first.finding.line, Some(3));
    assert_eq!(
        first.excerpt.as_deref(),
        Some("\"Komm\", sagte sie - und \"geh\".")
    );
    assert_eq!(first.mark.kind, "anfuehrungszeichen");
    assert_eq!(
        first.finding.suggestion,
        Some(Suggestion {
            line: 3,
            column: Some(1),
            old: "\"".to_owned(),
            new: "„".to_owned(),
        })
    );
    // The column in the message tells the findings of one line apart.
    let marks: std::collections::HashSet<_> = found.findings.iter().map(|f| &f.mark).collect();
    assert_eq!(marks.len(), found.findings.len());
    // One of them marked as intended leaves the others open.
    set_intended(root.path(), &found.findings[2].mark, true).expect("intended");
    let again = run(root.path());
    let intended: Vec<bool> = again.findings.iter().map(|f| f.intended).collect();
    assert_eq!(
        intended,
        [false, false, true, false, false, false, false, false]
    );
}

#[test]
fn typography_findings_take_only_the_room_the_others_leave() {
    // More marks than the list holds, and a style finding on the last line.
    let mut text = String::from("# Ankunft\n\n");
    for _ in 0..MAX_FINDINGS {
        text.push_str("Er rief \"a\" laut.\n");
    }
    text.push_str("\nDann komm.\n");
    let root = typed_series(&text);
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\ntypografie:\n  anfuehrungszeichen: deutsch\n  gedankenstrich: halbgeviert\nstil:\n  fuellwoerter: [komm]\n",
    );
    let found = run(root.path()).findings;
    assert_eq!(found.len(), MAX_FINDINGS);
    let style: Vec<_> = found.iter().filter(|f| f.origin == Origin::Style).collect();
    assert_eq!(style.len(), 1);
    assert_eq!(style[0].finding.line, Some(MAX_FINDINGS + 4));
    assert_eq!(
        found
            .iter()
            .filter(|f| f.origin == Origin::Typography)
            .count(),
        MAX_FINDINGS - 1
    );
}

#[test]
fn a_mark_in_a_chapter_grown_too_large_is_not_written() {
    let root = typed_series(TYPED);
    let first = proposals(root.path())[0].clone();
    let size = usize::try_from(writer_model::MAX_MARKDOWN_BYTES).expect("size") + 1;
    let text = format!("{TYPED}{}", "x".repeat(size));
    fs::write(root.path().join(CHAPTER), &text).expect("write");
    assert_eq!(
        apply_suggestion(root.path(), Path::new(CHAPTER), &first),
        Err(ReviewError::Path)
    );
    assert_eq!(
        fs::read_to_string(root.path().join(CHAPTER)).expect("read"),
        text
    );
}

#[test]
fn accepting_a_mark_changes_that_one_place_and_nothing_else() {
    for eol in ["\n", "\r\n"] {
        let text = TYPED.replace('\n', eol);
        let root = typed_series(&text);
        let all = proposals(root.path());
        assert_eq!(all.len(), 7);
        // The dash in the middle of line 3.
        let dash = all.iter().find(|s| s.old == "-").expect("dash").clone();
        apply_suggestion(root.path(), Path::new(CHAPTER), &dash).expect("applied");
        let after = fs::read_to_string(root.path().join(CHAPTER)).expect("read");
        assert_eq!(after, text.replace("sie - und", "sie – und"));
        // The same proposal is gone: the place reads otherwise now.
        assert_eq!(
            apply_suggestion(root.path(), Path::new(CHAPTER), &dash),
            Err(ReviewError::Changed)
        );
        // The second quotation mark of line 4, not the first and not those of line 3.
        let quote = all
            .iter()
            .find(|s| s.line == 4 && s.new == "“")
            .expect("quote")
            .clone();
        apply_suggestion(root.path(), Path::new(CHAPTER), &quote).expect("applied");
        assert_eq!(
            fs::read_to_string(root.path().join(CHAPTER)).expect("read"),
            after.replace("\"Zeile\"", "\"Zeile“")
        );
        assert_eq!(proposals(root.path()).len(), 5);
    }
}

#[test]
fn accepting_a_mark_behind_a_byte_order_mark_changes_the_mark_meant() {
    // Two equal proposals side by side in the first line.
    let text = "\u{feff}\"\"Komm\", sagte sie.\n";
    let root = typed_series(text);
    let all = proposals(root.path());
    assert_eq!(all.len(), 3);
    assert_eq!((all[0].column, all[1].column), (Some(1), Some(2)));
    apply_suggestion(root.path(), Path::new(CHAPTER), &all[0]).expect("applied");
    assert_eq!(
        fs::read_to_string(root.path().join(CHAPTER)).expect("read"),
        "\u{feff}„\"Komm\", sagte sie.\n"
    );
    let all = proposals(root.path());
    apply_suggestion(root.path(), Path::new(CHAPTER), all.last().expect("last")).expect("applied");
    assert_eq!(
        fs::read_to_string(root.path().join(CHAPTER)).expect("read"),
        "\u{feff}„\"Komm“, sagte sie.\n"
    );
}

#[test]
fn accepting_two_hyphens_replaces_both() {
    let root = typed_series("Sie kam -- spät.\n");
    let all = proposals(root.path());
    assert_eq!(all.len(), 1);
    apply_suggestion(root.path(), Path::new(CHAPTER), &all[0]).expect("applied");
    assert_eq!(
        fs::read_to_string(root.path().join(CHAPTER)).expect("read"),
        "Sie kam – spät.\n"
    );
    assert_eq!(run(root.path()).findings, Vec::new());
}

#[test]
fn a_mark_is_not_written_over_a_change_from_outside() {
    let root = typed_series(TYPED);
    let all = proposals(root.path());
    let file = root.path().join(CHAPTER);
    let apply = |s: &Suggestion| apply_suggestion(root.path(), Path::new(CHAPTER), s);
    // A line added above: every proposal points at another line now.
    let moved = TYPED.replace("# Ankunft\n", "# Ankunft\n\nNeu.\n");
    fs::write(&file, &moved).expect("write");
    for suggestion in &all {
        assert_eq!(
            apply(suggestion),
            Err(ReviewError::Changed),
            "{suggestion:?}"
        );
    }
    assert_eq!(fs::read_to_string(&file).expect("read"), moved);
    // The line changed before the place: the column no longer fits.
    let wider = TYPED.replace("\"Komm\", sagte", "\"Komm doch\", sagte");
    fs::write(&file, &wider).expect("write");
    let dash = all.iter().find(|s| s.old == "-").expect("dash");
    assert_eq!(apply(dash), Err(ReviewError::Changed));
    // The place now stands in code: the same characters, but no finding.
    let code = TYPED.replace("sagte sie - und", "sagte `sie - und`");
    fs::write(&file, &code).expect("write");
    let shifted = Suggestion {
        column: dash.column.map(|c| c + 1),
        ..dash.clone()
    };
    assert_eq!(apply(&shifted), Err(ReviewError::Changed));
    assert_eq!(fs::read_to_string(&file).expect("read"), code);
    // The series no longer asks for these marks.
    fs::write(&file, TYPED).expect("write");
    write(root.path(), "reihe.yml", "titel: Testreihe\n");
    assert_eq!(apply(dash), Err(ReviewError::Changed));
    fs::remove_file(root.path().join("reihe.yml")).expect("remove");
    assert_eq!(apply(dash), Err(ReviewError::Changed));
    assert_eq!(fs::read_to_string(&file).expect("read"), TYPED);
}

#[test]
fn only_what_the_check_proposes_is_written() {
    let root = typed_series(TYPED);
    let all = proposals(root.path());
    let first = all[0].clone();
    let before = fs::read_to_string(root.path().join(CHAPTER)).expect("read");
    let other = |change: &dyn Fn(&mut Suggestion)| {
        let mut suggestion = first.clone();
        change(&mut suggestion);
        suggestion
    };
    for suggestion in [
        other(&|s| s.new = "«".to_owned()),
        other(&|s| s.new = "„\n\n# Neu".to_owned()),
        other(&|s| s.new = String::new()),
        other(&|s| s.old = "\"Komm".to_owned()),
        other(&|s| s.old = String::new()),
        other(&|s| s.column = Some(0)),
        other(&|s| s.column = Some(2)),
        other(&|s| s.column = Some(usize::MAX)),
        other(&|s| s.line = 0),
        other(&|s| s.line = 1),
        other(&|s| s.line = usize::MAX),
    ] {
        assert_eq!(
            apply_suggestion(root.path(), Path::new(CHAPTER), &suggestion),
            Err(ReviewError::Changed),
            "{suggestion:?}"
        );
    }
    // Only a chapter of the manuscript is changed, and only through its own path.
    write(root.path(), MERLE, TYPED);
    write(
        root.path(),
        "baende/01-erster/werkstatt/01-ankunft.md",
        TYPED,
    );
    for path in [
        MERLE,
        "baende/01-erster/werkstatt/01-ankunft.md",
        "baende/01-erster/manuskript/../manuskript/01-ankunft.md",
        "baende/01-erster/manuskript/fehlt.md",
        "baende/01-erster/manuskript",
        "../01-ankunft.md",
        "reihe.yml",
    ] {
        assert_eq!(
            apply_suggestion(root.path(), Path::new(path), &first),
            Err(ReviewError::Path),
            "{path}"
        );
    }
    assert_eq!(
        fs::read_to_string(root.path().join(CHAPTER)).expect("read"),
        before
    );
    assert_eq!(
        fs::read_to_string(root.path().join(MERLE)).expect("read"),
        TYPED
    );
    // An age is not written into a chapter either.
    let age = Suggestion {
        line: 3,
        column: None,
        old: "31".to_owned(),
        new: "36".to_owned(),
    };
    assert_eq!(
        apply_suggestion(root.path(), Path::new(CHAPTER), &age),
        Err(ReviewError::Path)
    );
}

#[cfg(unix)]
#[test]
fn a_mark_is_not_written_through_a_link() {
    let root = typed_series(TYPED);
    let first = proposals(root.path())[0].clone();
    let outside = tempfile::tempdir().expect("dir");
    let target = outside.path().join("fremd.md");
    fs::write(&target, TYPED).expect("write");
    let file = root.path().join(CHAPTER);
    fs::remove_file(&file).expect("remove");
    std::os::unix::fs::symlink(&target, &file).expect("link");
    assert_eq!(
        apply_suggestion(root.path(), Path::new(CHAPTER), &first),
        Err(ReviewError::Path)
    );
    assert_eq!(fs::read_to_string(&target).expect("read"), TYPED);
    // Nor with the rules of a `reihe.yml` that is a link.
    fs::remove_file(&file).expect("remove");
    fs::write(&file, TYPED).expect("write");
    let rules = outside.path().join("reihe.yml");
    fs::rename(root.path().join("reihe.yml"), &rules).expect("move");
    std::os::unix::fs::symlink(&rules, root.path().join("reihe.yml")).expect("link");
    assert_eq!(
        apply_suggestion(root.path(), Path::new(CHAPTER), &first),
        Err(ReviewError::Changed)
    );
    assert_eq!(fs::read_to_string(&file).expect("read"), TYPED);
}

#[test]
fn the_test_series_runs_through() {
    let root = writer_model::testdaten::reihe_pfad();
    let folder = load_series(&root).expect("series");
    let found = review(&root, &folder);
    assert_eq!(found.note, None);
    for finding in &found.findings {
        assert_eq!(finding.finding.line.is_some(), finding.excerpt.is_some());
        assert!(!finding.intended);
    }
    assert!(!root.join(REVIEW_FOLDER).exists());
}

#[cfg(unix)]
#[test]
fn a_manuscript_swapped_for_a_link_after_the_check_is_not_written_through() {
    let root = typed_series(TYPED);
    let first = proposals(root.path())[0].clone();
    let outside = tempfile::tempdir().expect("dir");
    let foreign = outside.path().join("manuskript");
    fs::create_dir(&foreign).expect("folder");
    let target = foreign.join("01-ankunft.md");
    fs::write(&target, TYPED).expect("write");
    let manuscript = root.path().join("baende/01-erster/manuskript");
    fs::remove_dir_all(&manuscript).expect("remove");
    std::os::unix::fs::symlink(&foreign, &manuscript).expect("link");
    assert_eq!(
        apply_suggestion(root.path(), Path::new(CHAPTER), &first),
        Err(ReviewError::Path)
    );
    assert_eq!(fs::read_to_string(&target).expect("read"), TYPED);
    let left: Vec<_> = fs::read_dir(&foreign)
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

#[cfg(unix)]
#[test]
fn a_chapter_swapped_for_a_pipe_after_the_check_is_refused_without_waiting() {
    let root = typed_series(TYPED);
    let first = proposals(root.path())[0].clone();
    let file = root.path().join(CHAPTER);
    fs::remove_file(&file).expect("remove");
    let made = std::process::Command::new("mkfifo")
        .arg(&file)
        .status()
        .expect("mkfifo");
    assert!(made.success());
    let series = root.path().to_path_buf();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(apply_suggestion(&series, Path::new(CHAPTER), &first));
    });
    let result = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a pipe must not make Writer wait");
    assert_eq!(result, Err(ReviewError::Path));
}

#[test]
fn accepting_keeps_a_carriage_return_alone_as_line_ending() {
    // The history line ends in a carriage return alone, the rest in line feeds.
    let text = figure(
        "geburt: 1990-01-01\n",
        "- am 2026-03-01 | Alter | 31\r- am 2026-03-02 | Beruf | Amt\n",
    );
    let root = series(&[(MERLE, &text)]);
    let suggestion = run(root.path()).findings[0]
        .finding
        .suggestion
        .clone()
        .expect("proposal");
    apply_suggestion(root.path(), Path::new(MERLE), &suggestion).expect("applied");
    assert_eq!(
        fs::read_to_string(root.path().join(MERLE)).expect("read"),
        text.replace("| Alter | 31", "| Alter | 36")
    );
}

#[test]
fn a_line_ended_by_a_carriage_return_alone_is_shown_without_it() {
    let text = figure(
        "geburt: 1990-01-01\n",
        "- am 2026-03-01 | Alter | 31\r- am 2026-03-02 | Beruf | Amt\n",
    );
    let root = series(&[(MERLE, &text)]);
    let found = run(root.path());
    let age = &found.findings[0];
    assert_eq!(age.finding.line, Some(8));
    assert_eq!(age.excerpt.as_deref(), Some("- am 2026-03-01 | Alter | 31"));
    let unix = series(&[(
        MERLE,
        &figure("geburt: 1990-01-01\n", "- am 2026-03-01 | Alter | 31\n"),
    )]);
    // The same line counts as the same place, whatever ends it.
    assert_eq!(age.mark.place, run(unix.path()).findings[0].mark.place);
}

/// Merle's series with filler words and old quotation marks in two chapters of book 1 and
/// one of book 2, whose folder name begins like that of book 1.
fn scoped_series() -> tempfile::TempDir {
    let root = merle_series();
    write(
        root.path(),
        "reihe.yml",
        "titel: Testreihe\nsprache: de\nstil:\n  fuellwoerter: [eigentlich]\ntypografie:\n  anfuehrungszeichen: deutsch\n",
    );
    let text = "# Markt\n\nEs war eigentlich leer. \"Ja.\"\n";
    write(root.path(), "baende/01-erster/manuskript/02-markt.md", text);
    write(
        root.path(),
        "baende/01-erster-anhang/band.yml",
        "band: 2\ntitel: Anhang\n",
    );
    write(
        root.path(),
        "baende/01-erster-anhang/manuskript/02-markt.md",
        text,
    );
    root
}

/// Path and check of every finding of a run.
fn run_places(root: &Path, scope: ReviewScope, checks: &[Origin]) -> Vec<(String, Origin)> {
    let run = ReviewRun {
        scope,
        checks: checks.to_vec(),
    };
    let mut places: Vec<_> = review_run(root, &load_series(root).expect("series"), &run)
        .findings
        .into_iter()
        .map(|f| (f.mark.path, f.origin))
        .collect();
    places.dedup();
    places
}

#[test]
fn a_run_shows_only_the_findings_of_its_scope() {
    let root = scoped_series();
    let market = "baende/01-erster/manuskript/02-markt.md";
    let annex = "baende/01-erster-anhang/manuskript/02-markt.md";
    let places = |scope| {
        run_places(root.path(), scope, &Origin::ALL)
            .into_iter()
            .collect::<Vec<_>>()
    };
    let own = |path: &str, origin| (path.to_owned(), origin);
    let chapter = |book: &str, file: &str| ReviewScope::Chapter {
        book: book.to_owned(),
        file: file.to_owned(),
    };
    assert_eq!(
        places(ReviewScope::Series),
        [
            own(MERLE, Origin::Consistency),
            own(CHAPTER, Origin::Consistency),
            own(market, Origin::Style),
            own(market, Origin::Typography),
            own(annex, Origin::Style),
            own(annex, Origin::Typography),
        ]
    );
    // No finding about the almanac, and none of the book with the longer name.
    assert_eq!(
        places(ReviewScope::Book("01-erster".to_owned())),
        [
            own(CHAPTER, Origin::Consistency),
            own(market, Origin::Style),
            own(market, Origin::Typography),
        ]
    );
    assert_eq!(
        places(chapter("01-erster", "01-ankunft.md")),
        [own(CHAPTER, Origin::Consistency)]
    );
    assert_eq!(
        places(chapter("01-erster-anhang", "02-markt.md")),
        [own(annex, Origin::Style), own(annex, Origin::Typography),]
    );
    assert_eq!(places(chapter("01-erster", "09-fehlt.md")), []);
}

#[test]
fn a_run_uses_only_the_chosen_checks() {
    let root = scoped_series();
    let checks = |checks: &[Origin]| {
        let mut origins: Vec<_> = run_places(root.path(), ReviewScope::Series, checks)
            .into_iter()
            .map(|(_, origin)| origin)
            .collect();
        origins.dedup();
        origins
    };
    assert_eq!(checks(&[Origin::Style]), [Origin::Style]);
    assert_eq!(checks(&[Origin::Consistency]), [Origin::Consistency]);
    assert_eq!(checks(&[]), []);
    // Every check on the whole series is what `review` does.
    let folder = load_series(root.path()).expect("series");
    assert_eq!(
        review_run(root.path(), &folder, &ReviewRun::everything()),
        review(root.path(), &folder)
    );
}

#[test]
fn findings_outside_the_scope_take_no_room() {
    let root = scoped_series();
    write(
        root.path(),
        "baende/01-erster/manuskript/00-prolog.md",
        &format!(
            "# Prolog\n\n{}\n",
            "eigentlich \"Ja.\" ".repeat(MAX_FINDINGS)
        ),
    );
    let annex = "baende/01-erster-anhang/manuskript/02-markt.md".to_owned();
    assert_eq!(
        run_places(
            root.path(),
            ReviewScope::Book("01-erster-anhang".to_owned()),
            &Origin::ALL
        ),
        [(annex.clone(), Origin::Style), (annex, Origin::Typography)]
    );
}

#[test]
fn a_finding_finds_its_line_again_after_a_change_or_none() {
    let root = merle_series();
    let finding = run(root.path()).findings[0].clone();
    let anchor = finding.anchor.expect("anchor");
    let text = fs::read_to_string(root.path().join(MERLE)).expect("read");
    let line = "- am 2026-03-01 | Alter | 31 | Akte\n";
    assert_eq!(anchor.line, 9);
    assert_eq!(finding.mark.place.as_ref(), Some(&anchor.place));
    assert_eq!(anchor.line_in(&text), Some(9));

    // Line ends and a byte order mark are no change; the form reads the text without.
    assert_eq!(anchor.line_in(&text.replace('\n', "\r\n")), Some(9));
    assert_eq!(anchor.line_in(&format!("\u{feff}{text}")), Some(9));

    // A line more or less before it, or blanks around it.
    let more = text.replace("geburt:", "aliases: [Merle]\ngeburt:");
    assert_eq!(anchor.line_in(&more), Some(10));
    assert_eq!(anchor.line_in(&more.replace('\n', "\r\n")), Some(10));
    let less = text.replace("tod: 2026-04-01\n", "");
    assert_eq!(anchor.line_in(&less), Some(8));
    let blanks = text.replace(line, &format!("- neu\n{}  \n", line.trim_end()));
    assert_eq!(anchor.line_in(&blanks), Some(10));

    // The line itself is changed, gone or there twice.
    assert_eq!(anchor.line_in(&text.replace("| 31 |", "| 32 |")), None);
    assert_eq!(anchor.line_in(&text.replace(line, "")), None);
    assert_eq!(anchor.line_in(&text.replace(line, &line.repeat(2))), None);
}

#[test]
fn a_line_that_stood_twice_is_not_mistaken_for_its_twin() {
    let line = "- am 2026-03-01 | Alter | 31 | Akte\n";
    let root = series(&[(MERLE, &figure("geburt: 1990-01-01\n", &line.repeat(2)))]);
    let findings = run(root.path()).findings;
    let anchor = findings[0].anchor.clone().expect("anchor");
    assert!(!anchor.alone);
    let text = fs::read_to_string(root.path().join(MERLE)).expect("read");
    assert_eq!(anchor.line_in(&text), Some(anchor.line));
    // Which of the two went, nobody knows.
    assert_eq!(anchor.line_in(&text.replacen(line, "", 1)), None);
    assert_eq!(anchor.line_in(&format!("\n{text}")), None);
}

/// A series whose chapter has about 4 MB, with a finding in each of its last `findings`
/// scenes and none in the others.
fn big_chapter(findings: usize) -> tempfile::TempDir {
    const SCENES: usize = 1000;
    let prose = format!("{}\n", "Regen ".repeat(680).trim_end());
    let scenes: Vec<String> = (0..SCENES)
        .map(|scene| {
            let month = if scene < SCENES - findings {
                "05"
            } else {
                "09"
            };
            format!("<!-- datum: 2026-{month}-10 -->\n{prose}")
        })
        .collect();
    let text = scenes.join("\n---\n\n");
    assert!(
        (3_900_000..4_194_304).contains(&text.len()),
        "{}",
        text.len()
    );
    series(&[(CHAPTER, &text)])
}

#[test]
fn many_findings_in_a_big_file_take_about_as_long_as_few() {
    let time = ReviewRun {
        scope: ReviewScope::Series,
        checks: vec![Origin::Time],
    };
    // The shortest of some runs, measured in turns: other work on the machine makes
    // single runs longer, never shorter.
    let sizes = [10, 1000];
    let roots = sizes.map(big_chapter);
    let folders = [0, 1].map(|i| load_series(roots[i].path()).expect("series"));
    let mut shortest = [std::time::Duration::MAX; 2];
    for _ in 0..3 {
        for i in [0, 1] {
            let began = std::time::Instant::now();
            let found = review_run(roots[i].path(), &folders[i], &time).findings;
            shortest[i] = shortest[i].min(began.elapsed());
            assert_eq!(found.len(), sizes[i]);
            let last = found.last().expect("finding");
            assert_eq!(last.excerpt.as_deref(), Some("<!-- datum: 2026-09-10 -->"));
        }
    }
    assert!(shortest[1] < shortest[0] * 4, "{shortest:?}");
}
