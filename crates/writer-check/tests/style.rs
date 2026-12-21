//! The style rules of a series in small series and in the test series.

use std::fs;
use std::path::Path;

use writer_check::{
    Finding, FindingKind, MAX_FINDINGS, NameForms, check_chapter_style, check_names, check_style,
};
use writer_model::{DialogueShare, Severity, StyleRule, StyleRules, load_series, testdaten};

const CHAPTER: &str = "baende/01-erster/manuskript/01-eins.md";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

/// A series with the fields `style` under `stil` (indented by two blanks) and the files
/// `files` as path and text.
fn series(style: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    write(
        root.path(),
        "reihe.yml",
        &format!("titel: Testreihe\nstil:\n{style}"),
    );
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\n",
    );
    for (path, text) in files {
        write(root.path(), path, text);
    }
    root
}

fn findings(root: &Path) -> Vec<Finding> {
    let folder = load_series(root).expect("series");
    let errors: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "errors: {errors:?}");
    check_style(&folder)
}

/// The findings of a series with the rules `style` and one chapter with the text `text`.
fn in_chapter(style: &str, text: &str) -> Vec<Finding> {
    let root = series(style, &[(CHAPTER, text)]);
    findings(root.path())
}

/// Kind, line and message of each finding.
fn short(found: &[Finding]) -> Vec<(FindingKind, Option<usize>, &str)> {
    found
        .iter()
        .map(|f| (f.kind, f.line, f.message.as_str()))
        .collect()
}

#[test]
fn without_rules_there_are_no_findings() {
    let root = tempfile::tempdir().expect("dir");
    write(root.path(), "reihe.yml", "titel: Testreihe\n");
    write(
        root.path(),
        "baende/01-erster/band.yml",
        "band: 1\ntitel: Erster\n",
    );
    write(
        root.path(),
        CHAPTER,
        "Eigentlich war der Leuchtturm ein Leuchtturm \u{2014} eigentlich.\n",
    );
    assert_eq!(findings(root.path()), Vec::new());

    let found = in_chapter("  wortwiederholung: 0\n", "Leuchtturm, Leuchtturm.\n");
    assert_eq!(found, Vec::new());
}

#[test]
fn a_repeated_word_names_distance_and_line_of_the_one_before() {
    let text = "---\ntitel: Eins\n---\n# Der Leuchtturm\n\nDer Leuchtturm stand am Hafen.\nDer leuchtturm war alt.\n\nViele Worte später, nach einer langen Reihe ganz anderer Dinge, kam der Leuchtturm wieder.\n";
    let found = in_chapter("  wortwiederholung: 10\n", text);
    assert_eq!(
        short(&found),
        [(
            FindingKind::Repetition,
            Some(7),
            "„leuchtturm“ steht schon 5 Wörter davor (Zeile 6)."
        )]
    );
    assert_eq!(found[0].path, Path::new(CHAPTER));
    assert_eq!(
        found[0].to_string(),
        format!("{CHAPTER}: Zeile 7: „leuchtturm“ steht schon 5 Wörter davor (Zeile 6).")
    );
}

#[test]
fn short_words_and_other_forms_are_no_repetition() {
    let found = in_chapter(
        "  wortwiederholung: 50\n",
        "Sie ging und ging und ging. Er sah das Haus, dann die Häuser, und gehen wollte er.\n",
    );
    assert_eq!(found, Vec::new());

    let found = in_chapter("  wortwiederholung: 1\n", "Immer immer.\n");
    assert_eq!(
        short(&found),
        [(
            FindingKind::Repetition,
            Some(1),
            "„immer“ steht schon 1 Wort davor (Zeile 1)."
        )]
    );
}

#[test]
fn names_of_the_almanac_are_no_repetition() {
    let root = series(
        "  wortwiederholung: 20\n",
        &[
            (
                "almanach/figuren/merle.md",
                "---\nname: Merle Fanholt\naliase: [Lotsin]\n---\n",
            ),
            (
                CHAPTER,
                "Fanholt kam. Fanholt sah. Fanholts Mantel hing dort, die Lotsin daneben, die Lotsin schwieg.\n\nFremder kam, Fremder blieb.\n",
            ),
        ],
    );
    assert_eq!(
        short(&findings(root.path())),
        [(
            FindingKind::Repetition,
            Some(3),
            "„Fremder“ steht schon 2 Wörter davor (Zeile 3)."
        )]
    );
}

#[test]
fn filler_words_are_found_in_any_case() {
    let found = in_chapter(
        "  fuellwoerter: [eigentlich, quasi]\n",
        "Das war eigentlich klar.\n\nEigentlich nicht, uneigentlich schon.\n",
    );
    assert_eq!(
        short(&found),
        [
            (FindingKind::Filler, Some(1), "Füllwort „eigentlich“."),
            (FindingKind::Filler, Some(3), "Füllwort „Eigentlich“."),
        ]
    );

    let found = in_chapter("  fuellwoerter: standard\n", "Das ist halt sozusagen so.\n");
    assert_eq!(found.len(), 2);
}

#[test]
fn a_long_sentence_is_found_at_its_first_line() {
    let text = "Kurz ist gut. Dieser Satz\nhat ganze sieben Wörter hier!\nUnd Schluss.\n\n„Komm jetzt endlich sofort her!“, rief sie laut.\n\nAm 3. Mai kam nach 2.5 Stunden z.B. er.\n";
    let found = in_chapter("  satzlaenge: 6\n", text);
    assert_eq!(
        short(&found),
        [
            (
                FindingKind::SentenceLength,
                Some(1),
                "Der Satz hat 7 Wörter, das Regelwerk erlaubt höchstens 6."
            ),
            (
                FindingKind::SentenceLength,
                Some(5),
                "Der Satz hat 8 Wörter, das Regelwerk erlaubt höchstens 6."
            ),
            // `3.` and `z.B.` before a blank end a sentence, `2.5` is one word.
            (
                FindingKind::SentenceLength,
                Some(7),
                "Der Satz hat 7 Wörter, das Regelwerk erlaubt höchstens 6."
            ),
        ]
    );
}

#[test]
fn a_paragraph_ends_a_sentence() {
    let found = in_chapter(
        "  satzlaenge: 4\n",
        "Eins zwei drei vier\n\nfünf sechs sieben acht.\n",
    );
    assert_eq!(found, Vec::new());
}

#[test]
fn the_share_of_dialogue_is_checked_against_both_bounds() {
    // Five words, one of them spoken.
    for text in [
        "Er ging. „Ja“, sagte sie.\n",
        "Er ging. »Ja«, sagte sie.\n",
        "Er ging. «Ja», sagte sie.\n",
        "Er ging. \"Ja\", sagte sie.\n",
        "Er ging. “Ja”, sagte sie.\n",
        "Er ging. „Ja\", sagte sie.\n",
    ] {
        let found = in_chapter("  dialogquote:\n    min: 21\n", text);
        assert_eq!(
            short(&found),
            [(
                FindingKind::DialogueShare,
                None,
                "Die Dialogquote liegt bei 20 %, das Regelwerk verlangt mindestens 21 %."
            )],
            "{text}"
        );
        let found = in_chapter("  dialogquote:\n    min: 20\n    max: 20\n", text);
        assert_eq!(found, Vec::new(), "{text}");
    }
    let found = in_chapter(
        "  dialogquote:\n    max: 50\n",
        "„Nein. Niemals!“\n\n„Doch“, sagte er.\n",
    );
    assert_eq!(
        short(&found),
        [(
            FindingKind::DialogueShare,
            None,
            "Die Dialogquote liegt bei 60 %, das Regelwerk erlaubt höchstens 50 %."
        )]
    );
}

#[test]
fn open_speech_ends_with_its_paragraph_and_an_empty_chapter_has_no_share() {
    let found = in_chapter(
        "  dialogquote:\n    max: 30\n",
        "„Eins zwei\n\ndrei vier fünf sechs.\n",
    );
    // Two of six words: 33 %.
    assert_eq!(found.len(), 1);
    assert!(found[0].message.contains("33 %"), "{}", found[0].message);

    let found = in_chapter("  dialogquote:\n    min: 50\n", "# Nur ein Titel\n");
    assert_eq!(found, Vec::new());
}

const NO_DASHES: &str = "  regeln:\n    - name: Keine Gedankenstriche\n      verboten: [\"\\u2014\", \"\\u2013\"]\n      hinweis: Bindestrich schreiben.\n";

#[test]
fn a_rule_of_the_series_forbids_dashes() {
    let found = in_chapter(
        NO_DASHES,
        "Er kam \u{2013} spät.\n\nSie ging\u{2014}früh \u{2014}\nund blieb \u{2014} fort. Ein Binde-Strich bleibt.\n",
    );
    let dash = "Regel „Keine Gedankenstriche“: „\u{2014}“ gefunden. Bindestrich schreiben.";
    let en_dash = "Regel „Keine Gedankenstriche“: „\u{2013}“ gefunden. Bindestrich schreiben.";
    assert_eq!(
        short(&found),
        [
            (FindingKind::StyleRule, Some(1), en_dash),
            (FindingKind::StyleRule, Some(3), dash),
            (FindingKind::StyleRule, Some(3), dash),
            (FindingKind::StyleRule, Some(4), dash),
        ]
    );
}

#[test]
fn forbidden_words_are_found_as_whole_words_in_any_case() {
    let found = in_chapter(
        "  regeln:\n    - name: Kein Zufall\n      verboten: [plötzlich, ein bisschen, \"...\"]\n",
        "Plötzlich war es still. Urplötzlich auch, plötzlicher nie.\nEin bisschen Wind, kein bisschen mehr... Halb-plötzlich.\n",
    );
    assert_eq!(
        short(&found),
        [
            (
                FindingKind::StyleRule,
                Some(1),
                "Regel „Kein Zufall“: „plötzlich“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(2),
                "Regel „Kein Zufall“: „ein bisschen“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(2),
                "Regel „Kein Zufall“: „plötzlich“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(2),
                "Regel „Kein Zufall“: „...“ gefunden."
            ),
        ]
    );
}

#[test]
fn only_the_prose_of_the_manuscript_is_checked() {
    let text = "---\ntitel: quasi\n---\n# Quasi ein Titel \u{2014} mit Strich\n\n> quasi ein Zitat \u{2014}\n\n- quasi ein Punkt\n\n```\nquasi Code\n```\n\n<!-- quasi ein Kommentar \u{2014} -->\n\nHier steht <!-- quasi \u{2014} --> Text mit [[quasi|Verweis]] und Marke[^quasi].\nDann quasi doch.\n\n## Werkstatt\n\nquasi eine Notiz \u{2014} mit Strich.\n\n[^quasi]: quasi eine Fußnote.\n";
    let style = format!("  fuellwoerter: [quasi]\n  satzlaenge: 3\n{NO_DASHES}");
    let found = in_chapter(&style, text);
    assert_eq!(
        short(&found),
        [
            (
                FindingKind::SentenceLength,
                Some(16),
                "Der Satz hat 7 Wörter, das Regelwerk erlaubt höchstens 3."
            ),
            (FindingKind::Filler, Some(17), "Füllwort „quasi“."),
        ]
    );
}

#[test]
fn lines_count_with_every_kind_of_line_break() {
    let rules = StyleRules {
        fillers: vec!["quasi".to_owned()],
        rules: vec![StyleRule {
            name: "Punkte".to_owned(),
            forbidden: vec!["...".to_owned(), "na ja".to_owned()],
            hint: None,
        }],
        ..StyleRules::default()
    };
    let text = "\u{feff}Eins.\r\n\r\nZwei\rquasi ...\r\nNa ja, quasi.\r\n";
    let found = check_chapter_style(text, &rules, &NameForms::default(), Path::new("k.md"));
    assert_eq!(
        found.iter().map(|f| (f.kind, f.line)).collect::<Vec<_>>(),
        [
            (FindingKind::Filler, Some(4)),
            (FindingKind::StyleRule, Some(4)),
            (FindingKind::StyleRule, Some(5)),
            (FindingKind::Filler, Some(5)),
        ]
    );
    assert_eq!(
        check_chapter_style(
            text,
            &StyleRules::default(),
            &NameForms::default(),
            Path::new("k.md")
        ),
        Vec::new()
    );
}

#[test]
fn findings_are_sorted_by_path_and_line_the_chapter_as_a_whole_first() {
    let root = series(
        "  fuellwoerter: [quasi]\n  dialogquote:\n    min: 10\n",
        &[
            (
                "baende/01-erster/manuskript/02-zwei.md",
                "Quasi.\n\nQuasi.\n",
            ),
            (CHAPTER, "Still.\n\nQuasi.\n"),
        ],
    );
    let found = findings(root.path());
    let places: Vec<_> = found
        .iter()
        .map(|f| {
            (
                f.path.file_name().and_then(|n| n.to_str()).expect("name"),
                f.line,
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            ("01-eins.md", None),
            ("01-eins.md", Some(3)),
            ("02-zwei.md", None),
            ("02-zwei.md", Some(1)),
            ("02-zwei.md", Some(3)),
        ]
    );
}

#[test]
fn the_check_stops_at_the_limit_of_findings() {
    let text = "quasi ".repeat(MAX_FINDINGS + 200);
    let root = series(
        "  fuellwoerter: [quasi]\n",
        &[
            (CHAPTER, text.as_str()),
            ("baende/01-erster/manuskript/02-zwei.md", text.as_str()),
        ],
    );
    assert_eq!(findings(root.path()).len(), MAX_FINDINGS);

    let rules = StyleRules {
        fillers: vec!["quasi".to_owned()],
        dialogue: DialogueShare {
            min: Some(10),
            max: None,
        },
        ..StyleRules::default()
    };
    let found = check_chapter_style(&text, &rules, &NameForms::default(), Path::new("k.md"));
    assert_eq!(found.len(), MAX_FINDINGS);
}

#[test]
fn a_long_hint_is_cut_and_stays_on_one_line() {
    let rules = StyleRules {
        rules: vec![StyleRule {
            name: "Lang\nund breit".to_owned(),
            forbidden: vec!["x".to_owned()],
            hint: Some(format!("Zeile eins\nZeile zwei {}", "h".repeat(500))),
        }],
        ..StyleRules::default()
    };
    let found = check_chapter_style(
        "Ein x hier.\n",
        &rules,
        &NameForms::default(),
        Path::new("k.md"),
    );
    assert_eq!(found.len(), 1);
    let message = &found[0].message;
    assert!(
        message.starts_with("Regel „Lang und breit“: „x“ gefunden. Zeile eins Zeile zwei hhh"),
        "{message}"
    );
    assert!(!message.contains('\n'));
    assert!(message.chars().count() < 260, "{message}");
}

#[cfg(unix)]
#[test]
fn a_chapter_that_is_a_link_is_not_read() {
    let outside = tempfile::tempdir().expect("dir");
    write(outside.path(), "fremd.md", "Quasi fremd.\n");
    let root = series("  fuellwoerter: [quasi]\n", &[(CHAPTER, "Quasi hier.\n")]);
    std::os::unix::fs::symlink(
        outside.path().join("fremd.md"),
        root.path().join("baende/01-erster/manuskript/02-link.md"),
    )
    .expect("link");
    let folder = load_series(root.path()).expect("series");
    let found = check_style(&folder);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, Path::new(CHAPTER));
}

/// A chapter that became a second name of a file outside since loading is not read by
/// the checks (#275).
#[cfg(unix)]
#[test]
fn a_chapter_that_became_a_second_name_since_loading_is_not_read() {
    let root = series("  fuellwoerter: [quasi]\n", &[(CHAPTER, "Hier.\n")]);
    let loaded = load_series(root.path()).expect("series");
    let outside = tempfile::tempdir().expect("dir");
    write(outside.path(), "privat.md", "Quasi privat.\n");
    fs::remove_file(root.path().join(CHAPTER)).expect("remove");
    if fs::hard_link(outside.path().join("privat.md"), root.path().join(CHAPTER)).is_err() {
        // Another volume; nothing to test.
        return;
    }
    assert_eq!(check_style(&loaded), Vec::new());
}

/// A folder on the way to the chapter that became a link since loading is not followed,
/// whichever of `baende`, the book or `manuskript` it is.
#[cfg(unix)]
#[test]
fn a_folder_that_became_a_link_since_loading_is_not_followed() {
    let style = "  fuellwoerter: [quasi]\n";
    for (folder, below) in [
        ("baende", CHAPTER.strip_prefix("baende/").expect("below")),
        ("baende/01-erster", "manuskript/01-eins.md"),
        ("baende/01-erster/manuskript", "01-eins.md"),
    ] {
        let root = series(style, &[(CHAPTER, "Hier.\n")]);
        let loaded = load_series(root.path()).expect("series");
        assert_eq!(check_style(&loaded), Vec::new());
        // The same chapter outside the series, with a word the rules find.
        let outside = tempfile::tempdir().expect("dir");
        write(outside.path(), below, "Quasi fremd.\n");
        fs::remove_dir_all(root.path().join(folder)).expect("remove");
        std::os::unix::fs::symlink(outside.path(), root.path().join(folder)).expect("link");
        assert_eq!(check_style(&loaded), Vec::new(), "{folder}");
    }
}

/// A chapter that became a pipe since loading is passed over without waiting.
#[cfg(unix)]
#[test]
fn a_chapter_that_became_a_pipe_since_loading_is_passed_over() {
    let root = series("  fuellwoerter: [quasi]\n", &[(CHAPTER, "Quasi hier.\n")]);
    let loaded = load_series(root.path()).expect("series");
    fs::remove_file(root.path().join(CHAPTER)).expect("remove");
    let made = std::process::Command::new("mkfifo")
        .arg(root.path().join(CHAPTER))
        .status()
        .expect("mkfifo");
    assert!(made.success());
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(check_style(&loaded));
    });
    let found = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a pipe must not block the check");
    assert_eq!(found, Vec::new());
}

#[test]
fn a_chapter_that_is_gone_since_loading_gives_no_findings() {
    let root = series("  fuellwoerter: [quasi]\n", &[(CHAPTER, "Quasi hier.\n")]);
    let folder = load_series(root.path()).expect("series");
    fs::remove_file(root.path().join(CHAPTER)).expect("remove");
    assert_eq!(check_style(&folder), Vec::new());
}

#[test]
fn the_test_series_is_checked_with_rules_set_in_memory() {
    let mut folder = load_series(&testdaten::reihe_pfad()).expect("series");
    assert_eq!(check_style(&folder), Vec::new());
    let series = folder.series.as_mut().expect("reihe.yml");
    series.style = StyleRules {
        repetition: Some(40),
        fillers: writer_model::STANDARD_FILLERS
            .iter()
            .map(|w| (*w).to_owned())
            .collect(),
        sentence_words: Some(12),
        dialogue: DialogueShare {
            min: Some(99),
            max: None,
        },
        rules: vec![StyleRule {
            name: "Keine Gedankenstriche".to_owned(),
            forbidden: vec!["\u{2014}".to_owned(), "\u{2013}".to_owned()],
            hint: None,
        }],
    };
    let found = check_style(&folder);
    assert!(!found.is_empty());
    assert!(found.len() <= MAX_FINDINGS);
    assert!(found.iter().all(|f| f.path.starts_with("baende")));
    assert!(
        found
            .windows(2)
            .all(|w| (&w[0].path, w[0].line) <= (&w[1].path, w[1].line))
    );
    // Every chapter with prose has less dialogue than 99 %.
    assert!(found.iter().any(|f| f.kind == FindingKind::DialogueShare));
    // The names of the almanac are no repetitions.
    assert!(
        !found
            .iter()
            .any(|f| f.kind == FindingKind::Repetition && f.message.starts_with("„Bernadette“"))
    );
}

/// The repetitions of `text` in a series with the entry `name` at `almanach/<path>.md`.
fn repetitions(path: &str, name: &str, text: &str) -> Vec<String> {
    let root = series(
        "  wortwiederholung: 50\n",
        &[
            (CHAPTER, text),
            (
                &format!("almanach/{path}.md"),
                &format!("---\nname: {name}\n---\n"),
            ),
        ],
    );
    findings(root.path())
        .into_iter()
        .map(|f| f.message)
        .collect()
}

#[test]
fn a_name_in_another_case_is_no_repetition() {
    for (path, name, text) in [
        (
            "orte/hirsch",
            "Goldener Hirsch",
            "Der Goldene Hirsch, im Goldenen Hirsch, vom Goldenen Hirsch, zum Hirsche, dem Hirsche.",
        ),
        (
            "orte/post",
            "Gasthaus zur alten Post",
            "Gasthauses, Gasthauses.",
        ),
        (
            "lexikon/a38",
            "Formular",
            "Formulare, Formularen, Formulare, Formularen.",
        ),
        ("figuren/merle", "Merle", "Merles, Merles."),
        (
            "figuren/fafnir",
            "Fafnir der Unversicherte",
            "Unversicherter, Unversicherter.",
        ),
        // Every part of a word with a hyphen.
        (
            "orte/hirsch",
            "Goldener Hirsch",
            "Hirsch-Goldenen, Hirsch-Goldenen.",
        ),
    ] {
        assert_eq!(
            repetitions(path, name, text),
            Vec::<String>::new(),
            "{name}"
        );
    }
    // A word that is no form of the name repeats, also with a name as one of its parts.
    for text in ["Hirschkuh, Hirschkuh.", "Hirsch-Stuhl, Hirsch-Stuhl."] {
        let found = repetitions("orte/hirsch", "Goldener Hirsch", text);
        assert_eq!(found.len(), 1, "{text}");
    }
}

/// The checks of the names and of the style agree on what is a name.
#[test]
fn a_word_is_a_name_in_both_checks_or_in_none() {
    for (path, name, word, is_name) in [
        ("orte/hirsch", "Goldener Hirsch", "Goldenen", true),
        ("orte/hirsch", "Goldener Hirsch", "Goldenar", false),
        // The adjective of a figure counts as its first name (#313).
        ("figuren/seher", "Blinder Seher", "Blinden", false),
        ("figuren/seher", "Blinder Seher", "Blinders", true),
        ("figuren/seher", "der Blinde Seher", "Blinden", true),
        // Only other entries have a form with "e".
        ("figuren/hagen", "Peter Hagen", "Hagene", false),
    ] {
        let entry = format!("---\nname: {name}\n---\n");
        let text = format!("{name}, {name}, {name}, {name}. {word}, {word}.\n");
        let root = series(
            "  wortwiederholung: 50\n",
            &[(CHAPTER, &text), (&format!("almanach/{path}.md"), &entry)],
        );
        let folder = load_series(root.path()).expect("series");
        let expected = usize::from(!is_name);
        assert_eq!(
            check_names(&folder).len(),
            expected,
            "names: {name}, {word}"
        );
        assert_eq!(
            check_style(&folder).len(),
            expected,
            "style: {name}, {word}"
        );
    }
}

#[test]
fn a_long_paragraph_of_brackets_and_comments_is_read_in_linear_time() {
    let rules = StyleRules {
        fillers: vec!["quasi".to_owned()],
        rules: vec![StyleRule {
            name: "Punkte".to_owned(),
            forbidden: vec!["...".to_owned(), "na ja".to_owned()],
            hint: None,
        }],
        ..StyleRules::default()
    };
    // Just below the limit on marks, above which the text is plain text without
    // paragraphs to check.
    let mut text = "[^".repeat(20_000);
    text.push_str("[[".repeat(20_000).as_str());
    text.push_str(" quasi ]\n\n");
    text.push_str(&"Wort <!-- x --> mehr.\n\n".repeat(1_500));
    assert_eq!(writer_markdown::too_many_marks(&text), None);
    let started = std::time::Instant::now();
    let found = check_chapter_style(&text, &rules, &NameForms::default(), Path::new("k.md"));
    assert_eq!(found.len(), 1);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn a_forbidden_phrase_may_be_wrapped_but_does_not_span_paragraphs() {
    let found = in_chapter(
        "  regeln:\n    - name: Kein Zufall\n      verboten: [auf einmal]\n",
        "Dann war auf\neinmal alles still, Auf  einmal.\n\nSie stand auf\n\neinmal mehr.\n",
    );
    let message = "Regel „Kein Zufall“: „auf einmal“ gefunden.";
    assert_eq!(
        short(&found),
        [
            (FindingKind::StyleRule, Some(1), message),
            (FindingKind::StyleRule, Some(2), message),
        ]
    );
}

#[test]
fn a_forbidden_phrase_is_found_through_emphasis_but_not_through_what_is_masked() {
    let found = in_chapter(
        "  regeln:\n    - name: Kein Zufall\n      verboten: [auf einmal, Auf Einmal, z.B. so, auf auf einmal]\n",
        "Dann auf *einmal* und **auf** [[einmal]].\nAber auf <!-- x --> einmal, auf, einmal, auf. Einmal, auf [[x|einmal]].\nUnd z.B. so, nicht z. B. so. Auf auf auf einmal.\n",
    );
    assert_eq!(
        short(&found),
        [
            (
                FindingKind::StyleRule,
                Some(1),
                "Regel „Kein Zufall“: „auf einmal“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(1),
                "Regel „Kein Zufall“: „auf einmal“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(3),
                "Regel „Kein Zufall“: „z.B. so“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(3),
                "Regel „Kein Zufall“: „auf auf einmal“ gefunden."
            ),
            (
                FindingKind::StyleRule,
                Some(3),
                "Regel „Kein Zufall“: „auf einmal“ gefunden."
            ),
        ]
    );
}

#[test]
fn what_a_comment_holds_opens_no_code_and_no_link() {
    let found = in_chapter(
        "  fuellwoerter: [quasi]\n",
        "Er kam <!-- `x [[ --> quasi `leise` fort, quasi | und ]] quasi.\n",
    );
    assert_eq!(found.len(), 3);
}

#[test]
fn a_forbidden_text_with_blanks_is_not_found_where_no_blank_is_written() {
    let found = in_chapter(
        "  regeln:\n    - name: Kein Leerzeichen davor\n      verboten: [\" .\", \" ,\"]\n",
        "Ein Wort[^1]. Noch eins <!-- x -->, dann Schluss .\n\n[^1]: Fußnote .\n",
    );
    assert_eq!(
        short(&found),
        [(
            FindingKind::StyleRule,
            Some(1),
            "Regel „Kein Leerzeichen davor“: „.“ gefunden."
        )]
    );
}

#[test]
fn code_link_targets_tags_and_embedded_files_are_not_checked() {
    let style =
        "  fuellwoerter: [quasi]\n  regeln:\n    - name: Punkte\n      verboten: [\"...\"]\n";
    let found = in_chapter(
        style,
        "Mit `quasi ...` Code und [Link](http://quasi.de/quasi...) und <span class=\"quasi\">Text</span> und ![[quasi.png]] ist Schluss.\n",
    );
    assert_eq!(found, Vec::new());
}

#[test]
fn a_quotation_opens_only_at_the_start_of_a_word() {
    let style = "  dialogquote:\n    max: 0\n";
    // An inch sign and the end of speech that began in the paragraph before.
    for text in [
        "Ein 15\" Monitor stand auf dem alten Tisch dort.\n",
        "und ging fort.“ Danach kam er wieder nach Hause zurück.\n",
    ] {
        assert_eq!(in_chapter(style, text), Vec::new(), "{text}");
    }
    for text in [
        "Er ging.[^1]“ Danach kam nichts mehr davon.\n\n[^1]: Fußnote.\n",
        "Er *ging*“ Danach kam nichts mehr davon.\n",
    ] {
        assert_eq!(in_chapter(style, text), Vec::new(), "{text}");
    }
    let found = in_chapter(style, "Er rief (\"Halt\") und *„Nein“* dazu.\n");
    assert_eq!(found.len(), 1);
    assert!(found[0].message.contains("33 %"), "{}", found[0].message);
}

#[test]
fn many_rules_do_not_slow_down_a_chapter() {
    // Each rule forbids the word of the text in ten spellings and has a long hint.
    let spellings: Vec<String> = (0..10)
        .map(|i| {
            "abcdefghij"
                .chars()
                .enumerate()
                .map(|(n, c)| if n == i { c.to_ascii_uppercase() } else { c })
                .collect()
        })
        .collect();
    let rule = |i: usize, forbidden: Vec<String>| StyleRule {
        name: format!("Regel {i}"),
        forbidden,
        hint: Some("h".repeat(1000)),
    };
    let rules = StyleRules {
        rules: (0..20).map(|i| rule(i, spellings.clone())).collect(),
        ..StyleRules::default()
    };
    let text = "abcdefghij-abcdefghij abcdefghij ".repeat(20_000);
    let started = std::time::Instant::now();
    let found = check_chapter_style(&text, &rules, &NameForms::default(), Path::new("k.md"));
    assert_eq!(found.len(), MAX_FINDINGS);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());

    // Long phrases that begin at every word of the text and never end.
    let rules = StyleRules {
        rules: (0..20)
            .map(|i| {
                rule(
                    i,
                    (0..10)
                        .map(|n| format!("{}q{i}x{n}", "a ".repeat(7)))
                        .collect(),
                )
            })
            .collect(),
        ..StyleRules::default()
    };
    let text = "a ".repeat(200_000);
    let started = std::time::Instant::now();
    let found = check_chapter_style(&text, &rules, &NameForms::default(), Path::new("k.md"));
    assert_eq!(found, Vec::new());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());

    // Texts that are never found, in a chapter of many short paragraphs.
    let rules = StyleRules {
        rules: (0..20)
            .map(|i| {
                rule(
                    i,
                    (0..10)
                        .map(|n| format!("- {i} {n} {}", "y".repeat(80)))
                        .collect(),
                )
            })
            .collect(),
        ..StyleRules::default()
    };
    let text = "a a\n\n".repeat(20_000);
    let started = std::time::Instant::now();
    let found = check_chapter_style(&text, &rules, &NameForms::default(), Path::new("k.md"));
    assert_eq!(found, Vec::new());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// Kind and line of each finding of `text` against `rules`.
fn kinds(text: &str, rules: &StyleRules) -> Vec<(FindingKind, Option<usize>)> {
    check_chapter_style(text, rules, &NameForms::default(), Path::new("k.md"))
        .iter()
        .map(|f| (f.kind, f.line))
        .collect()
}

fn forbidding(forbidden: &[&str]) -> StyleRules {
    StyleRules {
        rules: vec![StyleRule {
            name: "Regel".to_owned(),
            forbidden: forbidden.iter().map(|&f| f.to_owned()).collect(),
            hint: None,
        }],
        ..StyleRules::default()
    }
}

#[test]
fn a_dotted_capital_i_is_no_plain_i() {
    let rules = forbidding(&["İ"]);
    assert_eq!(kinds("Ein i und ein I.\n", &rules), []);
    assert_eq!(
        kinds("Das İ steht da.\n", &rules),
        [(FindingKind::StyleRule, Some(1))]
    );

    let rules = forbidding(&["i"]);
    assert_eq!(kinds("Nach İstanbul.\n", &rules), []);
    assert_eq!(
        kinds("Ein i.\n", &rules),
        [(FindingKind::StyleRule, Some(1))]
    );
}

#[test]
fn a_rule_counts_its_words_like_the_check() {
    // `İ` in lower case carries a combining mark; it stays one word in both.
    let root = series(
        "  regeln:\n    - name: Drei\n      verboten: [\"İ İ İ\"]\n",
        &[(CHAPTER, "Da: İ İ İ.\n")],
    );
    let found = findings(root.path());
    assert_eq!(
        found.iter().map(|f| (f.kind, f.line)).collect::<Vec<_>>(),
        [(FindingKind::StyleRule, Some(1))]
    );
}

#[test]
fn a_decomposed_umlaut_is_the_composed_one() {
    let composed = StyleRules {
        fillers: vec!["für".to_owned()],
        ..StyleRules::default()
    };
    assert_eq!(
        kinds("Das ist fu\u{308}r dich.\n", &composed),
        [(FindingKind::Filler, Some(1))]
    );
    let found = in_chapter("  fuellwoerter: [\"fu\\u0308r\"]\n", "Das ist für dich.\n");
    assert_eq!(
        short(&found),
        [(FindingKind::Filler, Some(1), "Füllwort „für“.")]
    );

    let repetition = StyleRules {
        repetition: Some(5),
        ..StyleRules::default()
    };
    assert_eq!(
        kinds("Das Mädchen und das Ma\u{308}dchen.\n", &repetition),
        [(FindingKind::Repetition, Some(1))]
    );
    // A decomposed `ä` is one letter: `Bäume` has five.
    assert_eq!(
        kinds("Ba\u{308}ume und Bäume.\n", &repetition),
        [(FindingKind::Repetition, Some(1))]
    );

    let rules = forbidding(&["schön blöd"]);
    assert_eq!(
        kinds("Das ist scho\u{308}n blo\u{308}d.\n", &rules),
        [(FindingKind::StyleRule, Some(1))]
    );
}

#[test]
fn both_forms_of_sigma_are_one_letter() {
    let rules = forbidding(&["ΟΔΟΣ ΜΟΥ"]);
    assert_eq!(
        kinds("Er sagte οδος μου.\n", &rules),
        [(FindingKind::StyleRule, Some(1))]
    );

    let rules = forbidding(&["ΟΔΟΣ"]);
    assert_eq!(
        kinds("Ein ΟΔΟΣ-ΧΧ dort.\n", &rules),
        [(FindingKind::StyleRule, Some(1))]
    );
    assert_eq!(
        kinds("Die οδοσ und die οδος.\n", &rules),
        [
            (FindingKind::StyleRule, Some(1)),
            (FindingKind::StyleRule, Some(1))
        ]
    );
}

#[test]
fn a_name_written_decomposed_is_no_repetition() {
    let root = series(
        "  wortwiederholung: 20\n",
        &[
            (
                "almanach/figuren/joerg.md",
                "---\nname: Jörg Lauber\naliase: [\"Bru\u{308}ckner\"]\n---\n",
            ),
            (
                CHAPTER,
                "Bru\u{308}ckner ging, Bru\u{308}ckner blieb. Ma\u{308}dchen sah, Mädchen ging.\n",
            ),
        ],
    );
    assert_eq!(
        findings(root.path())
            .iter()
            .map(|f| (f.kind, f.line))
            .collect::<Vec<_>>(),
        [(FindingKind::Repetition, Some(1))]
    );
}

#[test]
fn lines_stay_right_behind_decomposed_letters() {
    let rules = StyleRules {
        fillers: vec!["quasi".to_owned()],
        ..StyleRules::default()
    };
    let text = "Ma\u{308}dchen und Bu\u{308}cher.\n\nU\u{308}ber Nacht, quasi.\n";
    assert_eq!(kinds(text, &rules), [(FindingKind::Filler, Some(3))]);
}

#[test]
fn a_mark_outside_a_word_is_no_word() {
    let rules = StyleRules {
        sentence_words: Some(3),
        ..StyleRules::default()
    };
    assert_eq!(
        kinds("Ich \u{2764}\u{fe0f} dich \u{2764}\u{fe0f} sehr.\n", &rules),
        []
    );
    assert_eq!(
        kinds("Ich mag dich \u{2764}\u{fe0f} sehr.\n", &rules),
        [(FindingKind::SentenceLength, Some(1))]
    );
}

#[test]
fn a_mark_joined_to_a_sign_does_not_shorten_a_rule() {
    // NFC makes `<` and U+0338 one sign; the rule still needs it behind the word.
    let rules = forbidding(&["a <\u{338}"]);
    assert_eq!(kinds("Ein a hier.\n", &rules), []);
    assert_eq!(
        kinds("Hier a <\u{338} dort.\n", &rules),
        [(FindingKind::StyleRule, Some(1))]
    );
}

#[test]
fn a_mark_before_a_name_does_not_change_it() {
    let root = series(
        "  wortwiederholung: 20\n",
        &[
            (
                "almanach/figuren/lene.md",
                "---\nname: Lene\naliase: [\"\u{2764}\u{fe0f}Lenchen\"]\n---\n",
            ),
            (CHAPTER, "\u{2764}\u{fe0f}Lenchen kam, Lenchen ging.\n"),
        ],
    );
    assert_eq!(findings(root.path()), Vec::new());
}

#[test]
fn a_rule_with_a_decomposed_letter_is_found_in_full() {
    // Eight words: the decomposed `ü` does not make `fu` and `r` two of them.
    let found = in_chapter(
        "  regeln:\n    - name: Acht\n      verboten: [\"x x x x x x x fu\\u0308r\"]\n",
        "Da x x x x x x x für.\n",
    );
    assert_eq!(
        found.iter().map(|f| (f.kind, f.line)).collect::<Vec<_>>(),
        [(FindingKind::StyleRule, Some(1))]
    );
}
