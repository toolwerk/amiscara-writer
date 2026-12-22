//! What the recognition finds. The sentences are written for these tests.

use writer_index::{Certainty, MAX_CANDIDATES, Recognizer};
use writer_model::{Entry, EntryKind, MentionRules, read_entry};

use Certainty::{Ambiguous, Compound, Link, Name, NamePart};

fn entry(kind: EntryKind, id: &str, name: &str, aliases: &[&str]) -> Entry {
    let text = format!(
        "---\nname: \"{name}\"\naliase: [{}]\n---\n",
        aliases.join(", ")
    );
    read_entry(kind, id, &text).value.expect("entry")
}

fn almanac() -> Vec<Entry> {
    use EntryKind::{Figure, Group, Place, Term};
    vec![
        entry(Figure, "jost", "Magister Jost von Tann", &["Jo"]),
        entry(Figure, "greta", "Greta Tann", &[]),
        entry(Figure, "merle", "Merle Funden", &[]),
        entry(Figure, "merle-krug", "Merle", &[]),
        entry(Figure, "fafnir", "Fafnir der Kühne", &[]),
        entry(Place, "tann", "Tann", &[]),
        entry(Place, "hirsch", "Goldener Hirsch", &[]),
        entry(Place, "furt", "Furt (Altstadt)", &[]),
        entry(Group, "ahw", "Amt für Hafenwesen", &["AHW"]),
        entry(Term, "stempel", "Stempel", &[]),
        entry(Term, "siegel", "Das Siegel", &[]),
        entry(Group, "siegelzunft", "Siegel", &[]),
    ]
}

/// Text, certainty and ids of the mentions of `markdown`.
fn found_with(markdown: &str, rules: &MentionRules) -> Vec<(String, Certainty, String)> {
    let entries = almanac();
    Recognizer::new(&entries, rules)
        .mentions(markdown)
        .into_iter()
        .map(|m| {
            assert_eq!(
                m.certainty.is_certain(),
                m.entries.len() == 1 && m.certainty != Compound
            );
            let ids: Vec<_> = m.entries.iter().map(|at| entries[*at].id.clone()).collect();
            (markdown[m.bytes].to_owned(), m.certainty, ids.join(" "))
        })
        .collect()
}

fn check(markdown: &str, expected: &[(&str, Certainty, &str)]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(text, certainty, ids)| ((*text).to_owned(), *certainty, (*ids).to_owned()))
        .collect();
    assert_eq!(
        found_with(markdown, &MentionRules::default()),
        expected,
        "{markdown}"
    );
}

#[test]
fn names_and_aliases_also_in_another_case() {
    check(
        "Das Amt für Hafenwesen schwieg, die Akten des Amtes für Hafenwesen auch.",
        &[
            ("Amt für Hafenwesen", Name, "ahw"),
            ("Amtes für Hafenwesen", Name, "ahw"),
        ],
    );
    check(
        "Im Goldenen Hirsch traf Jo die Leute vom AHW.",
        &[
            ("Goldenen Hirsch", Name, "hirsch"),
            ("Jo", Name, "jost"),
            ("AHW", Name, "ahw"),
        ],
    );
    check(
        "Fafnirs des Kühnen Höhle lag vor der Furt.",
        &[
            ("Fafnirs des Kühnen", Name, "fafnir"),
            ("Furt", Name, "furt"),
        ],
    );
}

#[test]
fn a_name_reaches_over_a_line_break_and_emphasis_but_not_over_a_paragraph() {
    check(
        "Der *Goldene* Hirsch, Greta\nTann.\n\n> Der Goldene\n> Hirsch",
        &[
            ("Goldene* Hirsch", Name, "hirsch"),
            ("Greta\nTann", Name, "greta"),
            ("Goldene\n> Hirsch", Name, "hirsch"),
        ],
    );
    check("Der Goldene\n\nHirsch", &[]);
    check("Der Goldene, Hirsch", &[]);
}

#[test]
fn upper_case_decides() {
    check("Sie hatte den Weg gefunden, mit stempeln und merle.", &[]);
    check("Ahw ist kein Amt.", &[]);
    check("MERLE", &[("MERLE", Name, "merle-krug")]);
}

#[test]
fn parts_of_the_name_of_a_figure() {
    check("Dann lachte Greta.", &[("Greta", NamePart, "greta")]);
    check("Funden nickte.", &[("Funden", NamePart, "merle")]);
    // The parts together say which one it is.
    check(
        "Jost Tann und Jost von Tann, dann Merle Funden.",
        &[
            ("Jost Tann", NamePart, "jost"),
            ("Jost von Tann", Name, "jost"),
            ("Merle Funden", Name, "merle"),
        ],
    );
    // A name wins over the part of the name of another figure.
    check("Merle schwieg.", &[("Merle", Name, "merle-krug")]);
}

#[test]
fn a_title_alone_is_nobody() {
    check("Der Magister ging.", &[]);
    check("Herr Jost ging.", &[("Jost", NamePart, "jost")]);
    let rules = MentionRules {
        titles: vec!["greta".to_owned()],
        ..MentionRules::default()
    };
    assert!(found_with("Greta ging.", &rules).is_empty());
}

#[test]
fn only_a_written_title_leads_a_name() {
    // The verb, the end of a sentence, and an abbreviation without its full stop.
    for text in [
        "Ich mag Tann nicht.",
        "Sie war seine Frau. Tann lag im Nebel.",
        "Mag Tann das?",
    ] {
        check(text, &[("Tann", Ambiguous, "jost greta tann")]);
    }
    check("Dr. Tann kam.", &[("Tann", Ambiguous, "jost greta")]);
}

#[test]
fn a_word_behind_an_article_is_an_adjective() {
    let entries = [
        entry(EntryKind::Group, "grau", "Die Grauen", &[]),
        entry(EntryKind::Figure, "alt", "Der Alte", &[]),
    ];
    let recognizer = Recognizer::new(&entries, &MentionRules::default());
    let mentions = recognizer.mentions("Zwei Graue, ein Grauer und ein Alter, der graue Tag.");
    let found: Vec<_> = mentions.iter().map(|m| m.entries[0]).collect();
    assert_eq!(found, [0, 0, 1]);
}

#[test]
fn the_same_name_of_several_entries_is_a_suggestion() {
    check(
        "Dort lag Tann. Das Siegel brach.",
        &[
            ("Tann", Ambiguous, "jost greta tann"),
            ("Siegel", Ambiguous, "siegel siegelzunft"),
        ],
    );
}

#[test]
fn what_stands_before_decides_between_place_and_figure() {
    check("Es regnete in Tann.", &[("Tann", Name, "tann")]);
    check("Frau Tann kam.", &[("Tann", Ambiguous, "jost greta")]);
}

#[test]
fn words_with_a_hyphen_are_suggestions_others_are_none() {
    check(
        "Die Greta-Akte, die Zahl AHW-12-7 und das Hafen-Siegel.",
        &[
            ("Greta", Compound, "greta"),
            ("AHW", Compound, "ahw"),
            ("Siegel", Compound, "siegel siegelzunft"),
        ],
    );
    check("Der Stempelhalter fiel um.", &[]);
    check(
        "Greta\u{2011}Akte, *Greta*-Akte, Greta\u{2010}Akte, Greta--so hieß sie.",
        &[
            ("Greta", Compound, "greta"),
            ("Greta", Compound, "greta"),
            ("Greta", Compound, "greta"),
            ("Greta", NamePart, "greta"),
        ],
    );
}

#[test]
fn exceptions_never_count_alone() {
    let rules = MentionRules {
        titles: Vec::new(),
        exceptions: vec![
            "stempel".to_owned(),
            "goldener".to_owned(),
            "funden".to_owned(),
        ],
        ..MentionRules::default()
    };
    let found = found_with(
        "Zwei Stempels, ein Stempel, der Goldene Hirsch. Funden, Frau Funden, Merle Funden. [[Stempel]]",
        &rules,
    );
    let texts: Vec<_> = found.iter().map(|(text, ..)| text.as_str()).collect();
    assert_eq!(
        texts,
        ["Goldene Hirsch", "Funden", "Merle Funden", "[[Stempel]]"]
    );
}

#[test]
fn ignored_words_still_count_as_mentions() {
    let rules = MentionRules {
        ignored: vec!["stempel".to_owned(), "tann".to_owned()],
        ..MentionRules::default()
    };
    let text = "Ein Stempel lag in Tann.";
    assert_eq!(
        found_with(text, &rules),
        found_with(text, &MentionRules::default())
    );
    let texts: Vec<_> = found_with(text, &rules)
        .into_iter()
        .map(|(text, ..)| text)
        .collect();
    assert_eq!(texts, ["Stempel", "Tann"]);
}

#[test]
fn links_count_as_a_whole() {
    check(
        "[[figuren/jost|Greta]] und [[Greta Tann]] und [[Siegelzunft]], ![[Stempel]] und [[kapitel|Greta]]",
        &[
            ("[[figuren/jost|Greta]]", Link, "jost"),
            ("[[Greta Tann]]", Link, "greta"),
            ("[[Siegelzunft]]", Link, "siegelzunft"),
            ("Greta", NamePart, "greta"),
        ],
    );
}

#[test]
fn only_the_manuscript_counts() {
    check(
        "---\ntitel: Greta\n---\n\n# Greta\n\nText <!-- Greta --> `Greta` [Wort](Greta).[^1]\n\n```\nGreta\n```\n\n- Greta\n\n## Werkstatt\n\nGreta [[Greta Tann]]\n\n[^1]: Zu Greta.\n",
        &[
            ("Greta", NamePart, "greta"),
            ("Greta", NamePart, "greta"),
            ("Greta", NamePart, "greta"),
        ],
    );
}

#[test]
fn a_footnote_in_a_quote_counts_once_and_code_in_a_list_not_at_all() {
    check(
        "> Text[^1]\n>\n> [^1]: Greta kam.\n",
        &[("Greta", NamePart, "greta")],
    );
    let code = format!("- Punkt\n\n  ```\n  Greta {}\n  ```\n", "x ".repeat(200));
    check(&code, &[]);
}

#[test]
fn a_link_in_a_table_reaches_to_its_end() {
    check(
        "| A | B |\n|---|---|\n| [[figuren/jost\\|Jo]] | [[Greta Tann\\|sie]] |\n",
        &[
            ("[[figuren/jost\\|Jo]]", Link, "jost"),
            ("[[Greta Tann\\|sie]]", Link, "greta"),
        ],
    );
}

#[test]
fn lines_count_from_the_start_of_the_file() {
    let entries = almanac();
    let recognizer = Recognizer::new(&entries, &MentionRules::default());
    let mentions =
        recognizer.mentions("\u{feff}---\r\ntitel: A\r\n---\r\n\r\nGreta\r\nund Merle\r\n");
    let lines: Vec<_> = mentions.iter().map(|m| m.line).collect();
    assert_eq!(lines, [5, 6]);
}

#[test]
fn a_suggestion_names_no_more_entries_than_allowed() {
    let entries: Vec<_> = (0..500)
        .map(|n| {
            entry(
                EntryKind::Figure,
                &format!("f{n}"),
                &format!("Vor{n} Tann"),
                &[],
            )
        })
        .collect();
    let recognizer = Recognizer::new(&entries, &MentionRules::default());
    let mentions = recognizer.mentions("Tann");
    assert_eq!(mentions[0].certainty, Ambiguous);
    assert_eq!(mentions[0].entries.len(), MAX_CANDIDATES);
}
