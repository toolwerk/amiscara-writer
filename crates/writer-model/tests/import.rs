//! Importing Markdown and CSV files into the almanac: the invented notes in
//! `testdaten/import` and small cases written here.

use std::fs;
use std::path::{Path, PathBuf};

use writer_model::import::{
    ColumnTarget, ImportError, ImportPlan, LabelMapping, LabelPart, MAX_GROUPS, MAX_IMPORT_ENTRIES,
    MAX_LISTED, MAX_SOURCES, MappedSource, Mapping, OutlineContent, PlanStatus, Target, apply,
    inspect, plan, targets,
};
use writer_model::{EntryKind, HISTORY_SECTION, MAX_MARKDOWN_BYTES, ValueKind, load_series};

fn notes(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdaten/import")
        .join(file)
}

/// An empty series in a new folder.
fn series() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("dir");
    fs::write(
        root.path().join("reihe.yml"),
        "titel: Küstenreihe\nsprache: de\n",
    )
    .expect("reihe.yml");
    root
}

fn write(root: &Path, path: &str, text: &str) -> PathBuf {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(&path, text).expect("write");
    path
}

fn label(part: LabelPart, label: &str, target: Target) -> LabelMapping {
    LabelMapping {
        part,
        label: label.to_owned(),
        target,
    }
}

/// The figures file with the mapping an author would choose.
fn figures() -> MappedSource {
    let path = notes("figuren.md");
    let mut mapping = inspect(&path, None).expect("inspect").suggestion;
    mapping.groups[2] = None;
    mapping.labels.extend([
        label(
            LabelPart::Line,
            "Alter",
            Target::Field("alter_angabe".into()),
        ),
        label(
            LabelPart::HeadingBrackets,
            "",
            Target::Field("aliase".into()),
        ),
    ]);
    MappedSource { path, mapping }
}

fn table() -> MappedSource {
    let path = notes("figuren.csv");
    let mut mapping = inspect(&path, None).expect("inspect").suggestion;
    mapping.columns[2] = ColumnTarget::Field("alter_angabe".into());
    mapping.columns[4] = ColumnTarget::Prose;
    MappedSource { path, mapping }
}

fn lexicon() -> MappedSource {
    let path = notes("lexikon.md");
    let mapping = inspect(&path, None).expect("inspect").suggestion;
    MappedSource { path, mapping }
}

fn new_ids(plan: &ImportPlan) -> Vec<(EntryKind, &str)> {
    plan.entries
        .iter()
        .filter(|e| e.status == PlanStatus::New)
        .map(|e| (e.kind, e.id.as_str()))
        .collect()
}

/// Every file under `root` with its text, sorted.
fn files(root: &Path) -> Vec<(PathBuf, String)> {
    fn walk(folder: &Path, root: &Path, found: &mut Vec<(PathBuf, String)>) {
        for child in fs::read_dir(folder).expect("read").flatten() {
            let path = child.path();
            if path.is_dir() {
                walk(&path, root, found);
            } else {
                let text = fs::read_to_string(&path).expect("text");
                found.push((path.strip_prefix(root).expect("inside").to_owned(), text));
            }
        }
    }
    let mut found = Vec::new();
    walk(root, root, &mut found);
    found.sort();
    found
}

#[test]
fn a_markdown_file_is_read_into_sections_entries_and_field_names() {
    let outline = inspect(&notes("figuren.md"), None).expect("inspect");
    assert_eq!(outline.file, "figuren.md");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown erwartet");
    };
    assert_eq!(markdown.heading_counts, [1, 3, 5, 0, 0, 0]);
    assert_eq!(markdown.entry_level, 3);
    let groups: Vec<_> = markdown
        .groups
        .iter()
        .map(|g| (g.title.as_str(), g.entries))
        .collect();
    assert_eq!(
        groups,
        [
            ("Hauptfiguren", 2),
            ("Nebenfiguren", 2),
            ("Offene Fragen", 1)
        ]
    );
    let labels: Vec<_> = markdown
        .labels
        .iter()
        .map(|l| (l.part, l.label.as_str(), l.count))
        .collect();
    assert_eq!(
        labels,
        [
            (LabelPart::Line, "Art", 2),
            (LabelPart::Line, "Beruf", 3),
            (LabelPart::Line, "Wohnort", 1),
            (LabelPart::Line, "Alter", 2),
            (LabelPart::Line, "Eigenarten", 1),
            (LabelPart::HeadingDash, "", 2),
            (LabelPart::HeadingBrackets, "", 1),
        ]
    );
    assert_eq!(markdown.text_blocks, 1);

    // Names that say what is meant are mapped, the others stay prose.
    let suggestion = &outline.suggestion;
    assert_eq!(suggestion.fingerprint, outline.fingerprint);
    assert_eq!(suggestion.entry_level, 3);
    assert_eq!(suggestion.groups, [Some(EntryKind::Figure); 3]);
    assert_eq!(
        suggestion.labels,
        [
            label(LabelPart::Line, "Art", Target::Field("art".into())),
            label(LabelPart::Line, "Beruf", Target::Field("beruf".into())),
            label(LabelPart::Line, "Wohnort", Target::Field("wohnort".into())),
            label(
                LabelPart::Line,
                "Eigenarten",
                Target::Section("Eigenarten".into())
            ),
            label(LabelPart::HeadingDash, "", Target::Field("rolle".into())),
        ]
    );

    // Another level gives other entries.
    let OutlineContent::Markdown(by_two) = inspect(&notes("figuren.md"), Some(2))
        .expect("inspect")
        .content
    else {
        panic!("Markdown erwartet");
    };
    let groups: Vec<_> = by_two
        .groups
        .iter()
        .map(|g| (g.title.as_str(), g.entries))
        .collect();
    assert_eq!(groups, [("Figuren", 3)]);
}

#[test]
fn a_csv_file_is_read_into_columns() {
    let outline = inspect(&notes("figuren.csv"), None).expect("inspect");
    let OutlineContent::Csv(csv) = &outline.content else {
        panic!("CSV erwartet");
    };
    assert_eq!(csv.delimiter, ',');
    assert_eq!(csv.rows, 4);
    let columns: Vec<_> = csv
        .columns
        .iter()
        .map(|c| (c.header.as_str(), c.filled))
        .collect();
    assert_eq!(
        columns,
        [
            ("Name", 3),
            ("Art", 3),
            ("Alter", 2),
            ("Beruf", 3),
            ("Geschichte", 2)
        ]
    );
    assert_eq!(outline.suggestion.csv_kind, Some(EntryKind::Figure));
    assert_eq!(
        outline.suggestion.columns,
        [
            ColumnTarget::Name,
            ColumnTarget::Field("art".into()),
            ColumnTarget::Skip,
            ColumnTarget::Field("beruf".into()),
            ColumnTarget::Skip,
        ]
    );
}

#[test]
fn the_plan_shows_entries_numbers_and_what_is_left_out() {
    let root = series();
    let found = plan(root.path(), &[figures(), table(), lexicon()]).expect("plan");
    assert_eq!(
        new_ids(&found),
        [
            (EntryKind::Figure, "merle-fanholt"),
            (EntryKind::Figure, "kai-brandes"),
            (EntryKind::Figure, "tomke"),
            (EntryKind::Place, "alte-mole"),
            (EntryKind::Place, "leuchtturm-fanholt-lf"),
            (EntryKind::Term, "hafenbuch"),
            (EntryKind::Rule, "lotsenpflicht"),
        ]
    );
    let numbers: Vec<_> = found
        .sources
        .iter()
        .map(|s| {
            (
                s.file.as_str(),
                (s.entries, s.new_entries, s.merged, s.existing),
                (s.not_imported, s.left_out, s.text_blocks),
                s.adds_nothing,
            )
        })
        .collect();
    assert_eq!(
        numbers,
        [
            ("figuren.md", (4, 3, 0, 0), (1, 1, 1), false),
            ("figuren.csv", (3, 0, 3, 0), (0, 1, 0), false),
            ("lexikon.md", (4, 4, 0, 0), (0, 0, 0), false),
        ]
    );

    let merle = &found.entries[0];
    assert_eq!(
        merle.text,
        "---\nname: Merle Fanholt\naliases: [Merle Fanholt]\nrolle: Lotsin\nart: Robbenvolk\nberuf: Lotsin\nwohnort: Alte Mole\n\
         alter_angabe: 41 Jahre\nstand: importiert\nkategorie: Hauptfiguren\n---\n\n\
         Merle kennt jede Sandbank vor der Küste. Sie redet wenig und hört viel.\n\n\
         **Familie:** eine Schwester im Binnenland, zu der sie\nseit Jahren keinen Kontakt hat\n\n\
         ## Eigenarten\n\nzählt beim Nachdenken die Wellen\n"
    );
    assert_eq!(
        merle.places,
        ["figuren.md, Zeile 10", "figuren.csv, Zeile 2"]
    );
    // The table adds a text to Kai and an alias comes from the brackets of a heading.
    let kai = &found.entries[1];
    assert!(
        kai.text.ends_with(
            "Kai führt das Hafenbuch seit dreißig Jahren.\n\n**Geschichte:**\n\n\
             Kai stammt aus dem Binnenland.\nEr kam als Junge an die Küste.\n"
        ),
        "{}",
        kai.text
    );
    assert!(
        found.entries[2]
            .text
            .contains("name: Tomke\naliase: [Tom]\naliases: [Tomke, Tom]\n")
    );

    // Two sources, two ages: the first stays, both are shown with their place.
    assert_eq!(found.conflicts.len(), 1);
    let conflict = &found.conflicts[0];
    assert_eq!(
        (
            conflict.name.as_str(),
            conflict.field.as_str(),
            conflict.kept.value.as_str(),
            conflict.kept.place.as_str(),
            conflict.other.value.as_str(),
            conflict.other.place.as_str(),
        ),
        (
            "Merle Fanholt",
            "Altersangabe",
            "41 Jahre",
            "figuren.md, Zeile 15",
            "43 Jahre",
            "figuren.csv, Zeile 2"
        )
    );

    let skipped: Vec<_> = found
        .skipped
        .iter()
        .map(|s| (s.file.as_str(), s.line, s.what.as_str()))
        .collect();
    assert_eq!(
        skipped,
        [
            (
                "figuren.md",
                Some(6),
                "Stand der Notizen: nach dem zweiten Band…"
            ),
            ("figuren.md", Some(39), "Merle Fanholt"),
            ("figuren.md", Some(45), "Wer hat das Leuchtfeuer gelöscht?"),
            ("figuren.csv", Some(6), ""),
        ]
    );
    assert!(found.skipped[1].reason.contains("weiter oben"));

    // Planning writes nothing.
    assert_eq!(files(root.path()).len(), 1);
}

#[test]
fn the_import_creates_the_entries_and_a_second_run_changes_nothing() {
    let root = series();
    let sources = [figures(), table(), lexicon()];
    let before: Vec<_> = sources
        .iter()
        .map(|s| fs::read(&s.path).expect("source"))
        .collect();
    let found = plan(root.path(), &sources).expect("plan");
    let report = apply(root.path(), &sources, &found.fingerprint).expect("apply");
    assert_eq!(report.failure, None);
    assert_eq!(report.skipped, Vec::<PathBuf>::new());
    assert_eq!(report.created.len(), 7);
    assert_eq!(
        report.created[0],
        Path::new("almanach/figuren/merle-fanholt.md")
    );
    for entry in &found.entries {
        let path = root
            .path()
            .join("almanach")
            .join(entry.kind.folder())
            .join(format!("{}.md", entry.id));
        assert_eq!(fs::read_to_string(path).expect("entry"), entry.text);
    }
    // No helper file stays behind.
    assert_eq!(files(root.path()).len(), 8);

    // The series loads what was written, without errors.
    let folder = load_series(root.path()).expect("series");
    assert_eq!(folder.entries.len(), 7);
    let errors: Vec<_> = folder
        .messages
        .iter()
        .filter(|m| m.severity == writer_model::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let merle = folder
        .entries
        .iter()
        .find(|e| e.id == "merle-fanholt")
        .expect("Merle");
    assert_eq!(merle.stage, Some(writer_model::EntryStage::Imported));
    assert_eq!(merle.category.as_deref(), Some("Hauptfiguren"));
    assert_eq!(merle.sections.len(), 1);

    // The sources are only read.
    let after: Vec<_> = sources
        .iter()
        .map(|s| fs::read(&s.path).expect("source"))
        .collect();
    assert_eq!(before, after);

    // The plan of the first run no longer holds, and a new one creates nothing.
    let written = files(root.path());
    assert_eq!(
        apply(root.path(), &sources, &found.fingerprint),
        Err(ImportError::PlanChanged)
    );
    let again = plan(root.path(), &sources).expect("plan");
    assert_eq!(new_ids(&again), []);
    assert_eq!(again.entries.len(), 7);
    assert!(again.sources.iter().all(|s| s.new_entries == 0));
    // A source with an entry it leaves out (the second Merle of the notes) or with a
    // value that differs from the series (the age in the table) is no copy, also on a
    // second run; only the lexicon repeats what is there.
    let copies: Vec<_> = again
        .sources
        .iter()
        .map(|s| (s.file.as_str(), s.adds_nothing))
        .collect();
    assert_eq!(
        copies,
        [
            ("figuren.md", false),
            ("figuren.csv", false),
            ("lexikon.md", true)
        ]
    );
    assert_eq!(again.conflicts_total, 1);
    assert_eq!(again.conflicts[0].field, "Altersangabe");
    let report = apply(root.path(), &sources, &again.fingerprint).expect("apply");
    assert_eq!((report.created.len(), report.failure), (0, None));
    assert_eq!(files(root.path()), written);
}

#[test]
fn an_entry_of_the_series_is_never_changed_and_its_differences_are_listed() {
    let root = series();
    let present = "---\nname: Merle Fanholt\nberuf: Fischerin\n---\nAlter Text.\n";
    let path = write(root.path(), "almanach/figuren/Merle-Fanholt.md", present);
    // A file that does not load counts as there too.
    let broken = write(root.path(), "almanach/figuren/tomke.md", "kein Eintrag\n");

    let sources = [figures()];
    let found = plan(root.path(), &sources).expect("plan");
    assert_eq!(new_ids(&found), [(EntryKind::Figure, "kai-brandes")]);
    let merle = found
        .entries
        .iter()
        .find(|e| e.name == "Merle Fanholt")
        .expect("Merle");
    assert_eq!(
        (merle.status, merle.text.as_str()),
        (PlanStatus::Existing, "")
    );
    assert!(merle.notes[0].contains("nennt mehr"), "{:?}", merle.notes);
    let tomke = found
        .entries
        .iter()
        .find(|e| e.id == "tomke")
        .expect("Tomke");
    assert_eq!(tomke.status, PlanStatus::Existing);
    assert!(tomke.notes[0].contains("nicht laden"), "{:?}", tomke.notes);

    assert_eq!(found.conflicts.len(), 1);
    let conflict = &found.conflicts[0];
    assert_eq!(
        (
            conflict.field.as_str(),
            conflict.kept.value.as_str(),
            conflict.kept.place.as_str(),
            conflict.other.value.as_str(),
            conflict.other.place.as_str(),
        ),
        (
            "Beruf",
            "Fischerin",
            "almanach/figuren/Merle-Fanholt.md",
            "Lotsin",
            "figuren.md, Zeile 13"
        )
    );
    assert_eq!(found.sources[0].existing, 2);
    assert!(!found.sources[0].adds_nothing);

    let report = apply(root.path(), &sources, &found.fingerprint).expect("apply");
    assert_eq!(
        report.created,
        [Path::new("almanach/figuren/kai-brandes.md")]
    );
    assert_eq!(fs::read_to_string(path).expect("kept"), present);
    assert_eq!(fs::read_to_string(broken).expect("kept"), "kein Eintrag\n");
}

#[test]
fn a_source_that_only_repeats_the_others_is_named_as_a_copy() {
    let root = series();
    let copy = write(
        root.path(),
        "quellen/figuren.csv",
        "Name;Art;Beruf;Notiz\nMerle Fanholt;Robbenvolk;Lotsin;Sie redet wenig und hört viel.\nKai Brandes;Mensch;;\n",
    );
    let mut mapping = inspect(&copy, None).expect("inspect").suggestion;
    assert_eq!(mapping.csv_kind, Some(EntryKind::Figure));
    mapping.columns[3] = ColumnTarget::Prose;
    let found = plan(
        root.path(),
        &[
            figures(),
            MappedSource {
                path: copy,
                mapping,
            },
        ],
    )
    .expect("plan");
    let summary = &found.sources[1];
    assert_eq!(
        (summary.entries, summary.merged, summary.adds_nothing),
        (2, 2, true)
    );
    assert!(!found.sources[0].adds_nothing);
    assert!(found.conflicts.is_empty());
}

#[test]
fn a_changed_source_or_series_stops_the_import_before_it_writes() {
    let root = series();
    let source = write(
        root.path(),
        "quellen/orte.md",
        "# Orte\n\n## Mole\n\nAlt.\n",
    );
    let mapping = inspect(&source, None).expect("inspect").suggestion;
    assert_eq!(mapping.groups, [Some(EntryKind::Place)]);
    let sources = [MappedSource {
        path: source.clone(),
        mapping,
    }];
    let found = plan(root.path(), &sources).expect("plan");
    assert_eq!(new_ids(&found), [(EntryKind::Place, "mole")]);

    // The series gets an entry of the name meanwhile: the plan is another one.
    let own = write(
        root.path(),
        "almanach/orte/mole.md",
        "---\nname: Mole\n---\n",
    );
    assert_eq!(
        apply(root.path(), &sources, &found.fingerprint),
        Err(ImportError::PlanChanged)
    );
    assert_eq!(
        fs::read_to_string(&own).expect("kept"),
        "---\nname: Mole\n---\n"
    );
    fs::remove_file(own).expect("remove");

    // The source changes: the mapping was made for another text.
    fs::write(&source, "# Orte\n\n## Mole\n\nNeu.\n").expect("write");
    assert_eq!(
        plan(root.path(), &sources),
        Err(ImportError::SourceChanged("orte.md".into()))
    );
    assert_eq!(
        apply(root.path(), &sources, &found.fingerprint),
        Err(ImportError::SourceChanged("orte.md".into()))
    );
    assert_eq!(
        fs::read_dir(root.path().join("almanach/orte"))
            .expect("read")
            .count(),
        0
    );
}

#[test]
fn files_that_are_no_plain_text_files_are_refused() {
    let root = series();
    let reason = |path: &Path| match inspect(path, None) {
        Err(ImportError::Source { reason, .. }) => reason,
        other => panic!("abgelehnt erwartet, gefunden {other:?}"),
    };
    let folder = root.path().join("ordner.md");
    fs::create_dir(&folder).expect("dir");
    assert!(reason(&folder).contains("keine Datei"));
    assert!(reason(&root.path().join("fehlt.md")).contains("nicht lesbar"));

    let binary = root.path().join("latin.md");
    fs::write(&binary, b"# K\xfcste\n").expect("write");
    assert!(reason(&binary).contains("UTF-8"));

    let plain = write(root.path(), "ohne.md", "Nur Text.\n");
    assert!(reason(&plain).contains("keine Überschriften"));

    let large = root.path().join("gross.md");
    let size = usize::try_from(MAX_MARKDOWN_BYTES).expect("size") + 1;
    fs::write(&large, vec![b'a'; size]).expect("write");
    assert!(reason(&large).contains("größer als 4 MB"));

    #[cfg(unix)]
    {
        let target = write(root.path(), "ziel.md", "# A\n\n## B\n");
        let link = root.path().join("link.md");
        std::os::unix::fs::symlink(&target, &link).expect("link");
        assert!(reason(&link).contains("Verknüpfung"));
    }
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_linked_folder() {
    let root = series();
    let elsewhere = tempfile::tempdir().expect("dir");
    std::os::unix::fs::symlink(elsewhere.path(), root.path().join("almanach")).expect("link");
    let sources = [lexicon()];
    let found = plan(root.path(), &sources).expect("plan");
    assert_eq!(new_ids(&found).len(), 4);
    let report = apply(root.path(), &sources, &found.fingerprint).expect("apply");
    assert!(report.created.is_empty());
    let failure = report.failure.expect("failure");
    assert!(failure.contains("Verknüpfung"), "{failure}");
    assert_eq!(fs::read_dir(elsewhere.path()).expect("read").count(), 0);
}

#[test]
fn text_the_form_would_read_as_a_section_is_not_imported() {
    let root = series();
    let source = write(
        root.path(),
        "quellen/figuren.md",
        "# Merle\n\nText.\n\n## Aussehen\n\nGroß.\n\n# Kai\n\n## Notizen\n\nEigene Überschrift.\n",
    );
    let mapping = inspect(&source, Some(1)).expect("inspect").suggestion;
    assert_eq!(mapping.groups, [Some(EntryKind::Figure)]);
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping,
        }],
    )
    .expect("plan");
    // A heading the form does not know stays prose, one it knows would move the text.
    assert_eq!(new_ids(&found), [(EntryKind::Figure, "kai")]);
    assert!(
        found.entries[0]
            .text
            .ends_with("## Notizen\n\nEigene Überschrift.\n")
    );
    let skipped = &found.skipped[0];
    assert_eq!(skipped.what, "Merle");
    assert!(skipped.reason.contains("Abschnitt"), "{}", skipped.reason);
    assert_eq!(
        (found.sources[0].new_entries, found.sources[0].not_imported),
        (1, 1)
    );
}

#[test]
fn values_that_fit_no_field_stay_in_the_prose() {
    let root = series();
    let long = "x".repeat(1001);
    let source = write(
        root.path(),
        "quellen/orte.csv",
        &format!(
            "Name,Art,Liegt in\n\"Alte: Mole\",{long},Hafen\n???,Kai,\n{},,\n",
            "n".repeat(201)
        ),
    );
    let mut mapping = inspect(&source, None).expect("inspect").suggestion;
    assert_eq!(mapping.csv_kind, Some(EntryKind::Place));
    assert_eq!(
        mapping.columns,
        [
            ColumnTarget::Name,
            ColumnTarget::Field("art".into()),
            ColumnTarget::Field("liegt_in".into())
        ]
    );
    // A field of another kind is none of this form.
    mapping.columns[2] = ColumnTarget::Field("beruf".into());
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping,
        }],
    )
    .expect("plan");
    assert_eq!(new_ids(&found), [(EntryKind::Place, "alte-mole")]);
    assert_eq!(
        found.entries[0].text,
        format!(
            "---\nname: \"Alte: Mole\"\naliases: [\"Alte: Mole\"]\nstand: importiert\n---\n\n**Art:** {long}\n\n**Liegt in:** Hafen\n"
        )
    );
    let reasons: Vec<_> = found.skipped.iter().map(|s| s.reason.as_str()).collect();
    assert!(reasons[0].contains("kein Dateiname"), "{reasons:?}");
    assert!(reasons[1].contains("länger als 200"), "{reasons:?}");
}

#[test]
fn a_mapping_that_does_not_fit_is_refused() {
    let root = series();
    let csv = write(
        root.path(),
        "quellen/figuren.csv",
        "Name,Art\nMerle,Robbe\n",
    );
    let base = inspect(&csv, None).expect("inspect").suggestion;
    let refused = |mapping: Mapping| match plan(
        root.path(),
        &[MappedSource {
            path: csv.clone(),
            mapping,
        }],
    ) {
        Err(ImportError::Mapping { reason, .. }) => reason,
        other => panic!("abgelehnt erwartet, gefunden {other:?}"),
    };
    let mut none = base.clone();
    none.columns[0] = ColumnTarget::Skip;
    assert!(refused(none).contains("Genau eine Spalte"));
    let mut two = base.clone();
    two.columns[1] = ColumnTarget::Name;
    assert!(refused(two).contains("Genau eine Spalte"));
    let mut kindless = base.clone();
    kindless.csv_kind = None;
    assert!(refused(kindless).contains("kein Typ"));
    let mut short = base.clone();
    short.columns.pop();
    assert!(refused(short).contains("Spalten"));

    let source = MappedSource {
        path: csv,
        mapping: base,
    };
    assert_eq!(
        plan(root.path(), &[source.clone(), source.clone()]),
        Err(ImportError::SameSourceTwice("figuren.csv".into()))
    );
    assert_eq!(
        plan(root.path(), &vec![source; MAX_SOURCES + 1]),
        Err(ImportError::TooManySources)
    );
    assert!(matches!(
        plan(&root.path().join("fehlt"), &[]),
        Err(ImportError::Series(_))
    ));
}

#[test]
fn an_import_takes_no_more_entries_than_its_limit() {
    let root = series();
    let mut text = String::from("# Orte\n");
    for i in 0..=MAX_IMPORT_ENTRIES {
        text.push_str(&format!("## Ort {i}\n"));
    }
    let source = write(root.path(), "quellen/orte.md", &text);
    let mapping = inspect(&source, None).expect("inspect").suggestion;
    assert_eq!(
        plan(
            root.path(),
            &[MappedSource {
                path: source,
                mapping
            }]
        ),
        Err(ImportError::TooManyEntries)
    );
}

/// A Markdown file and a table about the same figures in a new series, with the
/// suggested mappings changed by `adjust`.
fn two_sources(
    root: &Path,
    markdown: &str,
    table: &str,
    adjust: impl FnOnce(&mut Mapping, &mut Mapping),
) -> ImportPlan {
    let first = write(root, "quellen/figuren.md", markdown);
    let second = write(root, "quellen/tabelle-figuren.csv", table);
    let mut notes = inspect(&first, None).expect("inspect").suggestion;
    let mut rows = inspect(&second, None).expect("inspect").suggestion;
    adjust(&mut notes, &mut rows);
    plan(
        root,
        &[
            MappedSource {
                path: first,
                mapping: notes,
            },
            MappedSource {
                path: second,
                mapping: rows,
            },
        ],
    )
    .expect("plan")
}

#[test]
fn a_short_value_is_not_lost_because_a_sentence_holds_its_letters() {
    let root = series();
    let found = two_sources(
        root.path(),
        "# Figuren\n\n## Merle\n\nMerle ist sture Lotsin, alt geworden.\n",
        "Name,Eigenarten,Notiz,Satz\nMerle,stur,alt,\"sture Lotsin, alt geworden\"\n",
        |_, rows| {
            assert_eq!(rows.columns[1], ColumnTarget::Section("Eigenarten".into()));
            rows.columns[2] = ColumnTarget::Prose;
            rows.columns[3] = ColumnTarget::Prose;
        },
    );
    // `stur` and `alt` stand in the sentence only as letters or as one word of it; the
    // last cell repeats four whole words of it and adds nothing.
    assert_eq!(
        found.entries[0].text,
        "---\nname: Merle\naliases: [Merle]\nstand: importiert\nkategorie: Figuren\n---\n\n\
         Merle ist sture Lotsin, alt geworden.\n\n**Notiz:** alt\n\n## Eigenarten\n\nstur\n"
    );
    assert!(!found.sources[1].adds_nothing);
}

#[test]
fn a_source_that_contradicts_or_is_left_out_is_no_copy() {
    let root = series();
    let found = two_sources(
        root.path(),
        "# Figuren\n\n## Merle\n\n**Beruf:** Lotsin\n",
        "Name,Beruf\nMerle,Fischerin\n",
        |_, _| {},
    );
    assert_eq!((found.conflicts.len(), found.conflicts_total), (1, 1));
    assert_eq!(found.sources[1].merged, 1);
    assert!(!found.sources[1].adds_nothing);

    let root = series();
    let found = two_sources(
        root.path(),
        "# Figuren\n\n## Merle\n",
        "Name,Beruf\n???,Lotsin\n",
        |_, _| {},
    );
    assert_eq!(found.sources[1].not_imported, 1);
    assert!(!found.sources[1].adds_nothing);
}

#[test]
fn a_mapped_value_that_stays_in_the_prose_is_noted() {
    let root = series();
    let source = write(
        root.path(),
        "quellen/figuren.md",
        "# Figuren\n\n## Tomke (Tom)\n\n**Aliase:** Tomi\n\n**Beruf:** Netzflickerin\n",
    );
    let mut mapping = inspect(&source, None).expect("inspect").suggestion;
    mapping.labels.push(label(
        LabelPart::HeadingBrackets,
        "",
        Target::Field("aliase".into()),
    ));
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping,
        }],
    )
    .expect("plan");
    let entry = &found.entries[0];
    assert!(entry.text.contains("aliase: [Tom]\n"), "{}", entry.text);
    assert!(
        entry.text.contains("\n**Aliase:** Tomi\n"),
        "{}",
        entry.text
    );
    assert_eq!(entry.notes.len(), 1);
    assert!(
        entry.notes[0].contains("`Aliase` aus figuren.md, Zeile 5 bleibt im Freitext"),
        "{:?}",
        entry.notes
    );
}

#[test]
fn a_second_run_knows_short_texts_of_a_table_too() {
    let root = series();
    let source = write(
        root.path(),
        "quellen/figuren.csv",
        "Name,Geschichte,Eigenarten\nMerle,Kurz gesagt,stur\n",
    );
    let mut mapping = inspect(&source, None).expect("inspect").suggestion;
    mapping.columns[1] = ColumnTarget::Prose;
    let sources = [MappedSource {
        path: source,
        mapping,
    }];
    let found = plan(root.path(), &sources).expect("plan");
    apply(root.path(), &sources, &found.fingerprint).expect("apply");
    let again = plan(root.path(), &sources).expect("plan");
    assert_eq!(again.entries[0].status, PlanStatus::Existing);
    assert_eq!(again.entries[0].notes, Vec::<String>::new());
    assert!(again.sources[0].adds_nothing);
}

#[test]
fn two_parts_of_a_heading_for_one_field_lose_nothing() {
    let root = series();
    let source = write(
        root.path(),
        "quellen/figuren.md",
        "# Figuren\n\n## Merle Fanholt - Lotsin (MF)\n",
    );
    let mut mapping = inspect(&source, None).expect("inspect").suggestion;
    mapping.labels = vec![
        label(LabelPart::HeadingDash, "", Target::Field("rolle".into())),
        label(
            LabelPart::HeadingBrackets,
            "",
            Target::Field("rolle".into()),
        ),
    ];
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping,
        }],
    )
    .expect("plan");
    assert!(
        found.entries[0].text.starts_with(
            "---\nname: Merle Fanholt (MF)\naliases: [Merle Fanholt (MF)]\nrolle: Lotsin\n"
        ),
        "{}",
        found.entries[0].text
    );
}

#[test]
fn notes_heads_and_lines_have_limits() {
    let root = series();
    // Many lines for one field: the first fills it, the notes about the others end.
    let mut text = String::from("# Figuren\n\n## Merle\n\n");
    for i in 0..100 {
        text.push_str(&format!("**Beruf:** Lotsin {i}\n"));
    }
    let source = write(root.path(), "quellen/figuren.md", &text);
    let mapping = inspect(&source, None).expect("inspect").suggestion;
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping,
        }],
    )
    .expect("plan");
    let entry = &found.entries[0];
    assert!(entry.text.contains("beruf: Lotsin 0\n"));
    assert!(entry.text.contains("**Beruf:** Lotsin 99\n"));
    assert_eq!(entry.notes.len(), 21);
    assert!(entry.notes[20].contains("Weitere Hinweise"));

    // The head of a column is cut, however long the file makes it.
    let table = write(
        root.path(),
        "quellen/orte.csv",
        &format!("Name,{}\nMole,x\n", "k".repeat(5000)),
    );
    let OutlineContent::Csv(csv) = inspect(&table, None).expect("inspect").content else {
        panic!("CSV erwartet");
    };
    assert_eq!(csv.columns[1].header.chars().count(), 80);
    let hidden = write(
        root.path(),
        "quellen/leer.csv",
        "Name,\u{200b}\u{200b}\nMole,x\n",
    );
    let OutlineContent::Csv(csv) = inspect(&hidden, None).expect("inspect").content else {
        panic!("CSV erwartet");
    };
    assert_eq!(csv.columns[1].header, "Spalte 2");

    let long = write(
        root.path(),
        "quellen/lang.md",
        &format!("# Orte\n## Mole\n{}", "\n".repeat(200_000)),
    );
    match inspect(&long, None) {
        Err(ImportError::Source { reason, .. }) => {
            assert!(reason.contains("mehr als 200000 Zeilen"), "{reason}");
        }
        other => panic!("abgelehnt erwartet, gefunden {other:?}"),
    }
}

#[test]
fn two_files_of_one_name_are_refused() {
    let root = series();
    let first = write(root.path(), "a/Orte.md", "# Orte\n\n## Mole\n");
    let second = write(root.path(), "b/orte.md", "# Orte\n\n## Kai\n");
    let sources: Vec<_> = [first, second]
        .into_iter()
        .map(|path| MappedSource {
            mapping: inspect(&path, None).expect("inspect").suggestion,
            path,
        })
        .collect();
    assert_eq!(
        plan(root.path(), &sources),
        Err(ImportError::SameName("orte.md".into()))
    );
}

#[test]
fn large_files_cost_no_more_than_their_limits() {
    let root = series();
    // Sections without a kind count as entries of the import too.
    let mut text = String::from("# Orte\n");
    for i in 0..=MAX_IMPORT_ENTRIES {
        text.push_str(&format!("## Ort {i}\n"));
    }
    let source = write(root.path(), "quellen/viele.md", &text);
    let mut mapping = inspect(&source, None).expect("inspect").suggestion;
    mapping.groups[0] = None;
    assert_eq!(
        plan(
            root.path(),
            &[MappedSource {
                path: source,
                mapping
            }]
        ),
        Err(ImportError::TooManyEntries)
    );

    // More sections than a mapping holds.
    let mut text = String::new();
    for i in 0..=MAX_GROUPS {
        text.push_str(&format!(
            "# Abschnitt {i}\n## Eintrag {i}\n## Zweiter {i}\n"
        ));
    }
    let source = write(root.path(), "quellen/abschnitte.md", &text);
    match inspect(&source, None) {
        Err(ImportError::Source { reason, .. }) => {
            assert!(reason.contains("mehr als 500 Abschnitte"), "{reason}");
        }
        other => panic!("abgelehnt erwartet, gefunden {other:?}"),
    }

    // What is left out is counted, but listed only up to a limit.
    let mut text = String::from("# Orte\n");
    for i in 0..MAX_LISTED + 10 {
        text.push_str(&format!("Text {i}\n# Orte\n"));
    }
    text.push_str("## Mole\n");
    let source = write(root.path(), "quellen/bloecke.md", &text);
    let outline = inspect(&source, Some(2)).expect("inspect");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown erwartet");
    };
    assert_eq!(markdown.text_blocks, MAX_LISTED + 10);
    let mapping = outline.suggestion;
    assert_eq!(mapping.groups, [Some(EntryKind::Place)]);
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping,
        }],
    )
    .expect("plan");
    assert_eq!(found.skipped.len(), MAX_LISTED);
    assert_eq!(found.skipped_total, MAX_LISTED + 10);
    assert_eq!(found.sources[0].text_blocks, MAX_LISTED + 10);
    assert_eq!(new_ids(&found), [(EntryKind::Place, "mole")]);
}

#[cfg(unix)]
#[test]
fn names_of_files_and_fields_reach_the_author_on_one_line() {
    let root = series();
    let source = write(
        root.path(),
        "quellen/or\u{202e}te.md",
        "# Orte\n\n## Mole\n\n**Art\u{202e}:** Hafen\n\n**Lage:** Nord\n",
    );
    let outline = inspect(&source, None).expect("inspect");
    assert_eq!(outline.file, "or te.md");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown erwartet");
    };
    // A name with a character that turns the text is no field name.
    let labels: Vec<_> = markdown.labels.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(labels, ["Lage"]);
    let found = plan(
        root.path(),
        &[MappedSource {
            path: source,
            mapping: outline.suggestion,
        }],
    )
    .expect("plan");
    assert_eq!(found.entries[0].places, ["or te.md, Zeile 3"]);
    assert_eq!(found.sources[0].file, "or te.md");
}

/// Imports the Markdown and CSV files of the folder named by `WRITER_IMPORT_PROBE` into
/// an empty series with the suggested mappings and prints numbers, no text of the files.
/// For trying real notes: copy them into a temporary folder first, then
/// `WRITER_IMPORT_PROBE=<folder> cargo test -p writer-model --test import probe -- --ignored --nocapture`.
#[test]
#[ignore = "needs a folder with sources in WRITER_IMPORT_PROBE"]
fn probe_of_real_notes() {
    let folder = std::env::var("WRITER_IMPORT_PROBE").expect("WRITER_IMPORT_PROBE");
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("folder")
        .flatten()
        .map(|child| child.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("csv"))
        })
        .collect();
    // Markdown first, so a table is compared with the notes it was made from.
    paths.sort_by_key(|path| {
        (
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("csv")),
            path.clone(),
        )
    });
    let before: Vec<_> = paths.iter().map(|p| fs::read(p).expect("source")).collect();
    let mut sources = Vec::new();
    for path in &paths {
        let outline = inspect(path, None).expect("inspect");
        match &outline.content {
            OutlineContent::Markdown(markdown) => println!(
                "{}: Ebene {}, {} Abschnitte ({} ohne Typ), {} Feldnamen ({} zugeordnet)",
                outline.file,
                markdown.entry_level,
                markdown.groups.len(),
                outline
                    .suggestion
                    .groups
                    .iter()
                    .filter(|g| g.is_none())
                    .count(),
                markdown.labels.len(),
                outline.suggestion.labels.len(),
            ),
            OutlineContent::Csv(csv) => println!(
                "{}: {} Zeilen, {} Spalten, Typ {:?}",
                outline.file,
                csv.rows,
                csv.columns.len(),
                outline.suggestion.csv_kind
            ),
        }
        sources.push(MappedSource {
            path: path.clone(),
            mapping: outline.suggestion,
        });
    }
    let root = series();
    let found = plan(root.path(), &sources).expect("plan");
    for s in &found.sources {
        println!(
            "{}: {} Einträge, {} neu, {} zusammengeführt, {} vorhanden, {} nicht übernommen, {} ohne Typ oder Namen, {} Textblöcke, nichts Neues: {}",
            s.file,
            s.entries,
            s.new_entries,
            s.merged,
            s.existing,
            s.not_imported,
            s.left_out,
            s.text_blocks,
            s.adds_nothing
        );
    }
    for kind in EntryKind::ALL {
        let count = found.entries.iter().filter(|e| e.kind == kind).count();
        println!("{}: {count}", kind.folder());
    }
    println!(
        "Widersprüche: {}, nicht übernommen: {}",
        found.conflicts.len(),
        found.skipped.len()
    );
    // Kind, field and places of each conflict, without the values.
    for c in &found.conflicts {
        println!(
            "Widerspruch: {} {}, Feld {}: bleibt {}, nicht übernommen {}",
            c.kind.folder(),
            c.id,
            c.field,
            c.kept.place,
            c.other.place
        );
    }
    let report = apply(root.path(), &sources, &found.fingerprint).expect("apply");
    assert_eq!(report.failure, None);
    println!("angelegt: {}", report.created.len());
    let loaded = load_series(root.path()).expect("series");
    assert_eq!(loaded.entries.len(), report.created.len());
    let errors = loaded
        .messages
        .iter()
        .filter(|m| m.severity == writer_model::Severity::Error)
        .count();
    println!("Fehlermeldungen beim Laden: {errors}");
    let again = plan(root.path(), &sources).expect("plan");
    assert_eq!(new_ids(&again), []);
    let after: Vec<_> = paths.iter().map(|p| fs::read(p).expect("source")).collect();
    assert_eq!(before, after);
}

#[test]
fn the_value_of_the_file_chosen_first_stays_whichever_it_is() {
    let root = series();
    let sources = [table(), figures()];
    let found = plan(root.path(), &sources).expect("plan");
    let conflict = found
        .conflicts
        .iter()
        .find(|c| c.field == "Altersangabe")
        .expect("Altersangabe");
    assert_eq!(
        (
            conflict.kept.value.as_str(),
            conflict.kept.place.as_str(),
            conflict.other.value.as_str(),
            conflict.other.place.as_str(),
        ),
        (
            "43 Jahre",
            "figuren.csv, Zeile 2",
            "41 Jahre",
            "figuren.md, Zeile 15"
        )
    );
    let merle = found
        .entries
        .iter()
        .find(|e| e.id == "merle-fanholt")
        .expect("Merle");
    assert!(
        merle.text.contains("alter_angabe: 43 Jahre\n"),
        "{}",
        merle.text
    );
}

#[test]
fn a_paragraph_of_the_first_source_is_known_to_a_later_one() {
    let root = series();
    let found = two_sources(
        root.path(),
        "# Figuren\n\n## Merle\n\nSie lebt am Hafen.\n\nAlt.\n",
        "Name,Notiz\nMerle,Alt.\n",
        |_, rows| rows.columns[1] = ColumnTarget::Prose,
    );
    assert!(
        !found.entries[0].text.contains("**Notiz:**"),
        "{}",
        found.entries[0].text
    );
    assert!(found.sources[1].adds_nothing);
}

#[test]
fn two_sections_for_one_entry_are_a_conflict_of_its_category() {
    let root = series();
    let first = write(root.path(), "quellen/a.md", "# Hauptfiguren\n\n## Merle\n");
    let second = write(root.path(), "quellen/b.md", "# Nebenfiguren\n\n## Merle\n");
    let sources: Vec<_> = [first, second]
        .into_iter()
        .map(|path| {
            let mapping = inspect(&path, None).expect("inspect").suggestion;
            MappedSource { path, mapping }
        })
        .collect();
    let found = plan(root.path(), &sources).expect("plan");
    assert_eq!(found.conflicts_total, 1);
    let conflict = &found.conflicts[0];
    assert_eq!(
        (
            conflict.field.as_str(),
            conflict.kept.value.as_str(),
            conflict.kept.place.as_str(),
            conflict.other.value.as_str(),
            conflict.other.place.as_str(),
        ),
        (
            "Kategorie",
            "Hauptfiguren",
            "a.md, Zeile 3",
            "Nebenfiguren",
            "b.md, Zeile 3"
        )
    );
    assert!(found.entries[0].text.contains("kategorie: Hauptfiguren\n"));

    // An entry of the series with another category: listed, not changed.
    let root = series();
    write(
        root.path(),
        "almanach/figuren/merle.md",
        "---\nname: Merle\nkategorie: Gäste\n---\n",
    );
    let found = plan(root.path(), &sources[..1]).expect("plan");
    assert_eq!(found.conflicts_total, 1);
    assert_eq!(
        (
            found.conflicts[0].field.as_str(),
            found.conflicts[0].kept.value.as_str(),
            found.conflicts[0].other.value.as_str()
        ),
        ("Kategorie", "Gäste", "Hauptfiguren")
    );
}

#[test]
fn a_mark_of_the_byte_order_and_windows_line_ends_are_read() {
    let root = series();
    let table = write(
        root.path(),
        "quellen/orte.csv",
        "\u{feff}Name;Art\r\n\"Alte\r\nMole\";Hafen\r\nDüne;Strand\r\n",
    );
    let outline = inspect(&table, None).expect("inspect");
    let OutlineContent::Csv(csv) = &outline.content else {
        panic!("CSV erwartet");
    };
    assert_eq!(csv.columns[0].header, "Name");
    assert_eq!(outline.suggestion.columns[0], ColumnTarget::Name);
    let mut mapping = outline.suggestion;
    mapping.csv_kind = Some(EntryKind::Place);
    let found = plan(
        root.path(),
        &[MappedSource {
            path: table,
            mapping,
        }],
    )
    .expect("plan");
    let places: Vec<_> = found
        .entries
        .iter()
        .flat_map(|e| e.places.iter().map(String::as_str))
        .collect();
    assert_eq!(places, ["orte.csv, Zeile 2", "orte.csv, Zeile 4"]);

    let notes = write(
        root.path(),
        "quellen/figuren.md",
        "\u{feff}---\r\ntitel: Notizen\r\n---\r\n# Figuren\r\n\r\n## Merle\r\n\r\n**Beruf:** Lotsin\r\n",
    );
    let outline = inspect(&notes, None).expect("inspect");
    let found = plan(
        root.path(),
        &[MappedSource {
            path: notes,
            mapping: outline.suggestion,
        }],
    )
    .expect("plan");
    assert_eq!(new_ids(&found), [(EntryKind::Figure, "merle")]);
    assert!(
        found.entries[0].text.contains("beruf: Lotsin\n"),
        "{}",
        found.entries[0].text
    );
}

#[test]
fn an_entry_that_cannot_be_written_counts_as_not_imported_in_every_source() {
    let root = series();
    // The table adds a paragraph the form would read as a section.
    let found = two_sources(
        root.path(),
        "# Figuren\n\n## Merle\n\nText.\n",
        "Name,Notiz\nMerle,\"Vorher.\n\n## Aussehen\n\nGroß.\"\n",
        |_, rows| rows.columns[1] = ColumnTarget::Prose,
    );
    assert_eq!(new_ids(&found), []);
    let counts: Vec<_> = found
        .sources
        .iter()
        .map(|s| (s.new_entries, s.merged, s.not_imported, s.adds_nothing))
        .collect();
    assert_eq!(counts, [(0, 0, 1, false), (0, 0, 1, false)]);
}

#[test]
fn the_targets_of_a_kind_leave_out_the_name_choices_flags_and_the_history() {
    for kind in EntryKind::ALL {
        let found = targets(kind);
        assert!(!found.fields.is_empty(), "{kind:?}");
        for field in &found.fields {
            assert_ne!(field.key, "name", "{kind:?}");
            assert!(
                !matches!(field.value, ValueKind::Choice(_) | ValueKind::Flag),
                "{kind:?} {}",
                field.key
            );
        }
        assert!(!found.sections.contains(&HISTORY_SECTION), "{kind:?}");
        let form = kind.form();
        let in_order: Vec<_> = form
            .fields
            .iter()
            .filter(|f| found.fields.iter().any(|t| t.key == f.key))
            .map(|f| f.key)
            .collect();
        let keys: Vec<_> = found.fields.iter().map(|f| f.key).collect();
        assert_eq!(keys, in_order, "{kind:?}: order of the form");
    }
    let figure = targets(EntryKind::Figure);
    assert!(figure.fields.iter().any(|f| f.key == "aliase"));
    assert!(!figure.fields.iter().any(|f| f.key == "stand"));
    assert_eq!(figure.sections, ["Aussehen", "Stimme", "Eigenarten"]);
}

#[test]
fn every_target_of_a_kind_is_suggested_for_a_column_of_its_label() {
    for kind in EntryKind::ALL {
        let found = targets(kind);
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join(format!("{}.csv", kind.folder()));
        let mut header = vec!["Name".to_owned()];
        header.extend(found.fields.iter().map(|f| f.label.to_owned()));
        header.extend(found.sections.iter().map(|s| (*s).to_owned()));
        let row = vec!["x"; header.len()].join(",");
        fs::write(&path, format!("{}\n{row}\n", header.join(","))).expect("write");
        let outline = inspect(&path, None).expect("inspect");
        let mut expected = vec![ColumnTarget::Name];
        expected.extend(
            found
                .fields
                .iter()
                .map(|f| ColumnTarget::Field(f.key.to_owned())),
        );
        expected.extend(
            found
                .sections
                .iter()
                .map(|s| ColumnTarget::Section((*s).to_owned())),
        );
        assert_eq!(outline.suggestion.columns, expected, "{kind:?}");
        // The plan takes every target: no value stays in the prose.
        let root = series();
        let found_plan = plan(
            root.path(),
            &[MappedSource {
                path: path.clone(),
                mapping: outline.suggestion,
            }],
        )
        .expect("plan");
        let text = &found_plan.entries[0].text;
        assert!(!text.contains("**"), "{kind:?}: {text}");
        for field in &found.fields {
            assert!(
                text.contains(&format!("{}:", field.key)),
                "{kind:?}: {text}"
            );
        }
        for section in &found.sections {
            assert!(text.contains(&format!("## {section}")), "{kind:?}: {text}");
        }
    }
}

#[test]
fn the_name_a_choice_and_the_history_are_neither_suggested_nor_taken() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("figuren.csv");
    fs::write(&path, "Name,Stand,Verlauf\nMerle,fertig,Kam an.\n").expect("write");
    let outline = inspect(&path, None).expect("inspect");
    let columns = &outline.suggestion.columns;
    assert_eq!(columns[0], ColumnTarget::Name);
    assert!(
        !columns.contains(&ColumnTarget::Field("stand".to_owned()))
            && !columns.contains(&ColumnTarget::Section(HISTORY_SECTION.to_owned())),
        "{columns:?}"
    );
    // Mapped by hand, the plan still does not take them.
    let mut mapping = outline.suggestion;
    mapping.columns = vec![
        ColumnTarget::Name,
        ColumnTarget::Field("stand".to_owned()),
        ColumnTarget::Section(HISTORY_SECTION.to_owned()),
    ];
    let root = series();
    let found = plan(root.path(), &[MappedSource { path, mapping }]).expect("plan");
    let text = &found.entries[0].text;
    assert!(!text.contains("stand: fertig"), "{text}");
    assert!(!text.contains(&format!("## {HISTORY_SECTION}")), "{text}");
    assert!(text.contains("**Verlauf:** Kam an."), "{text}");
}

/// The collected minor figures with the paragraphs with a bold start chosen as entries.
fn minor_figures(as_entries: bool) -> MappedSource {
    let path = notes("nebenfiguren.md");
    let mut mapping = inspect(&path, None).expect("inspect").suggestion;
    mapping.paragraphs = vec![as_entries; mapping.groups.len()];
    MappedSource { path, mapping }
}

fn names_and_stages(plan: &ImportPlan) -> Vec<(&str, bool)> {
    plan.entries
        .iter()
        .filter(|e| e.status == PlanStatus::New)
        .map(|e| (e.name.as_str(), e.text.contains("stand: entwurf\n")))
        .collect()
}

#[test]
fn paragraphs_with_a_bold_start_are_offered_but_not_taken_by_themselves() {
    let outline = inspect(&notes("nebenfiguren.md"), None).expect("inspect");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown");
    };
    let groups: Vec<_> = markdown
        .groups
        .iter()
        .map(|g| (g.title.as_str(), g.entries, g.paragraphs))
        .collect();
    assert_eq!(groups, [("Am Hafen", 2, 4), ("Nachträge", 0, 2)]);
    assert_eq!(outline.suggestion.paragraphs, [false, false]);
    // The heading over the names only gathers them and is left out.
    assert_eq!(outline.suggestion.left_out, [13]);

    let root = series();
    let found = plan(root.path(), &[minor_figures(false)]).expect("plan");
    assert_eq!(names_and_stages(&found), [("Hein Ottsen", false)]);
    assert!(
        found
            .skipped
            .iter()
            .any(|s| s.what == "Weitere am Kai" && s.reason.starts_with("Sammelüberschrift"))
    );

    // Taken by the author, it is an entry with the paragraphs in its text.
    let mut source = minor_figures(false);
    source.mapping.left_out.clear();
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [("Hein Ottsen", false), ("Weitere am Kai", false)]
    );
    assert_eq!(found.sources[0].text_blocks, 1);
    assert!(found.skipped.iter().any(|s| s.what.starts_with("Was nach")));
    // Left off, the paragraphs stay word for word in the text of their entry.
    let weitere = found
        .entries
        .iter()
        .find(|e| e.name == "Weitere am Kai")
        .expect("Weitere");
    assert!(
        weitere
            .text
            .contains("**Ada** (Katze) \u{b7} **Bo**, **Cy** (Hund)"),
        "{}",
        weitere.text
    );
    assert!(
        weitere
            .text
            .contains("- **Jule Marten** verkauft Krabben\n  am Fischmarkt")
    );
}

#[test]
fn paragraphs_with_a_bold_start_become_drafts_with_their_words() {
    let root = series();
    let found = plan(root.path(), &[minor_figures(true)]).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [
            ("Hein Ottsen", false),
            ("Ada", true),
            ("Bo", true),
            ("Cy", true),
            ("Jule Marten", true),
            ("Möwenstein", true),
            ("Kai Brandes", true),
        ]
    );
    let text = |name: &str| {
        let entry = found.entries.iter().find(|e| e.name == name).expect(name);
        (entry.text.as_str(), &entry.notes)
    };
    let (ada, notes) = text("Ada");
    assert!(ada.contains("**Ada** (Katze)\n"), "{ada}");
    assert!(ada.contains("kategorie: Am Hafen"), "{ada}");
    assert!(notes.iter().any(|n| n.contains("Entwurf")), "{notes:?}");
    assert!(text("Cy").0.contains("**Cy** (Hund)"));
    assert!(
        text("Jule Marten")
            .0
            .contains("**Jule Marten** verkauft Krabben\n  am Fischmarkt")
    );
    assert!(
        text("Möwenstein")
            .0
            .contains("**Möwenstein**: Ein Felsen vor der Mole, bei Ebbe trocken.")
    );
    // A field line and a labelled note stay with their entry.
    let (hein, _) = text("Hein Ottsen");
    assert!(
        hein.contains("**Familie:** zwei Söhne, beide\nauf See"),
        "{hein}"
    );
    assert!(!hein.contains("Ada"), "{hein}");
    // The heading over nothing but such paragraphs is no entry of its own.
    assert!(
        found
            .skipped
            .iter()
            .any(|s| s.what == "Weitere am Kai" && s.reason.contains("Absätzen mit fettem Anfang"))
    );
    // The note before the paragraphs stays text without entry.
    assert_eq!(found.sources[0].text_blocks, 1);
    assert!(found.skipped.iter().any(|s| s.what.starts_with("Was nach")));

    // Written, the drafts read back with their stage.
    apply(root.path(), &[minor_figures(true)], &found.fingerprint).expect("apply");
    let almanac = load_series(root.path()).expect("load");
    let ada = almanac
        .entries
        .iter()
        .find(|e| e.name == "Ada")
        .expect("Ada");
    assert_eq!(ada.stage, Some(writer_model::EntryStage::Draft));
}

#[test]
fn a_heading_elsewhere_makes_a_paragraph_entry_no_draft() {
    let root = series();
    let found = plan(root.path(), &[minor_figures(true), figures()]).expect("plan");
    let kai = found
        .entries
        .iter()
        .find(|e| e.name == "Kai Brandes")
        .expect("Kai");
    assert!(kai.text.contains("stand: importiert\n"), "{}", kai.text);
    assert!(
        !kai.notes.iter().any(|n| n.contains("Entwurf")),
        "{:?}",
        kai.notes
    );
}

#[test]
fn a_choice_of_paragraphs_must_fit_the_sections() {
    let root = series();
    let mut source = minor_figures(true);
    source.mapping.paragraphs.push(true);
    assert!(matches!(
        plan(root.path(), &[source]),
        Err(ImportError::Mapping { .. })
    ));
}

fn paragraphs_of(root: &Path, file: &str, text: &str, on: &[bool]) -> MappedSource {
    let path = write(root, file, text);
    let mut mapping = inspect(&path, Some(3)).expect("inspect").suggestion;
    mapping.groups = vec![Some(EntryKind::Figure); mapping.groups.len()];
    mapping.paragraphs = on.to_vec();
    MappedSource { path, mapping }
}

#[test]
fn a_heading_in_the_text_ends_a_paragraph_with_a_bold_start() {
    let root = series();
    let text = "## Figuren\n\n#### Tiere\n**Bo** Hund\n\n### Merle\n\nText.\n\n**Ada** Katze\n#### Kinder\n\nKind.\n";
    let source = paragraphs_of(root.path(), "quellen/tiere.md", text, &[true]);
    let outline = inspect(&source.path, Some(3)).expect("inspect");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown");
    };
    assert_eq!(markdown.groups[0].paragraphs, 2);
    let found = plan(root.path(), &[source]).expect("plan");
    let entry = |name: &str| {
        found
            .entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.text.clone())
            .expect(name)
    };
    let ada = entry("Ada");
    assert!(ada.contains("**Ada** Katze\n"), "{ada}");
    assert!(!ada.contains("Kinder"), "{ada}");
    assert!(entry("Merle").contains("#### Kinder"));
    assert!(entry("Bo").contains("**Bo** Hund"));
}

#[test]
fn paragraphs_of_sections_left_off_do_not_crowd_out_the_chosen() {
    let root = series();
    let mut text = String::from("## Notizen\n\n");
    for n in 0..=MAX_IMPORT_ENTRIES {
        text.push_str(&format!("- **N{n}** x\n"));
    }
    text.push_str("\n## Figuren\n\n**Ada** (Katze)\n\n### Merle\n\nText.\n");
    let source = paragraphs_of(root.path(), "quellen/viele.md", &text, &[false, true]);
    let found = plan(root.path(), &[source]).expect("plan");
    assert!(found.entries.iter().any(|e| e.name == "Ada"));
    assert!(found.entries.iter().any(|e| e.name == "Merle"));

    // A section without kind takes none, even when chosen.
    let mut source = paragraphs_of(root.path(), "quellen/viele.md", &text, &[true, true]);
    source.mapping.groups[0] = None;
    let found = plan(root.path(), &[source]).expect("plan");
    assert!(found.entries.iter().any(|e| e.name == "Ada"));

    let source = paragraphs_of(root.path(), "quellen/viele.md", &text, &[true, true]);
    assert!(matches!(
        plan(root.path(), &[source]),
        Err(ImportError::TooManyEntries)
    ));
}

#[test]
fn a_block_of_chosen_paragraphs_is_no_text_without_entry() {
    let root = series();
    let mut text = String::new();
    for n in 0..MAX_LISTED {
        text.push_str(&format!("## S{n}\n\nText {n}.\n\n"));
    }
    text.push_str("## Figuren\n\n**Ada** (Katze)\n\n### Merle\n\nText.\n");
    let blocks = |on: bool| {
        let source = paragraphs_of(root.path(), "quellen/bloecke.md", &text, &[on]);
        let found = plan(root.path(), &[source]).expect("plan");
        let ada = found.entries.iter().any(|e| e.name == "Ada");
        (found.sources[0].text_blocks, found.skipped_total, ada)
    };
    // Beyond the blocks listed, the block of Ada counts only while it is no entry.
    assert_eq!(blocks(false), (MAX_LISTED + 1, MAX_LISTED + 1, false));
    assert_eq!(blocks(true), (MAX_LISTED, MAX_LISTED, true));

    // Listed, too.
    let small = "## Figuren\n\n**Ada** (Katze)\n\n### Merle\n\nText.\n";
    let source = paragraphs_of(root.path(), "quellen/klein.md", small, &[true]);
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(found.sources[0].text_blocks, 0);
    assert!(!found.skipped.iter().any(|s| s.what.contains("Ada")));
}

/// The additions to the lexicon with the switch for paragraphs with a label.
fn additions(labelled: bool) -> MappedSource {
    let path = notes("nachtraege.md");
    let mut mapping = inspect(&path, None).expect("inspect").suggestion;
    mapping.labelled = vec![labelled; mapping.groups.len()];
    MappedSource { path, mapping }
}

fn entry_text<'a>(plan: &'a ImportPlan, name: &str) -> &'a str {
    let entry = plan.entries.iter().find(|e| e.name == name).expect(name);
    &entry.text
}

#[test]
fn paragraphs_with_a_label_are_offered_but_stay_with_their_entry() {
    let outline = inspect(&notes("nachtraege.md"), None).expect("inspect");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown");
    };
    let groups: Vec<_> = markdown
        .groups
        .iter()
        .map(|g| (g.title.as_str(), g.entries, g.paragraphs, g.labelled))
        .collect();
    assert_eq!(groups, [("Lexikon", 2, 0, 5)]);
    assert_eq!(outline.suggestion.labelled, [false]);

    let root = series();
    let found = plan(root.path(), &[additions(false)]).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [
            ("Ebbegeld", false),
            ("Nachträge aus dem zweiten Band", false)
        ]
    );
    let text = entry_text(&found, "Nachträge aus dem zweiten Band");
    assert!(text.contains("**Hafenbuch**:\nDas Verzeichnis"), "{text}");
    // The switch for a bold start is another one.
    let mut source = additions(false);
    source.mapping.paragraphs = vec![true];
    let other = plan(root.path(), &[source]).expect("plan");
    assert_eq!(names_and_stages(&other), names_and_stages(&found));
    // Without a choice at all none is taken.
    let mut source = additions(false);
    source.mapping.labelled.clear();
    assert_eq!(
        plan(root.path(), &[source]).expect("plan").fingerprint,
        found.fingerprint
    );
}

#[test]
fn chosen_paragraphs_with_a_label_become_drafts_with_their_words() {
    let root = series();
    let found = plan(root.path(), &[additions(true)]).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [
            ("Ebbegeld", false),
            ("Art", true),
            ("Siehe auch", true),
            ("Begleitete Überfahrt (Hafenordnung)", true),
            ("Hafenbuch", true),
            ("Molenrecht", true),
        ]
    );
    // One entry with all of its text, whatever stands in bold in it.
    let text = entry_text(&found, "Begleitete Überfahrt (Hafenordnung)");
    assert!(
        text.contains(
            "**Begleitete Überfahrt (Hafenordnung):** Eine Fahrt mit Lotsin \u{b7} **immer** bei Nacht."
        ),
        "{text}"
    );
    assert!(text.contains("kategorie: Lexikon"), "{text}");
    let text = entry_text(&found, "Hafenbuch");
    assert!(
        text.contains("**Hafenbuch**:\nDas Verzeichnis aller Schiffe,\ngeführt seit 1450."),
        "{text}"
    );
    let text = entry_text(&found, "Molenrecht");
    assert!(
        text.contains("\n**Molenrecht** (alt): gilt nur an Markttagen."),
        "{text}"
    );
    let ebbegeld = entry_text(&found, "Ebbegeld");
    assert!(ebbegeld.contains("Zahlt, wer bei Ebbe anlegt."));
    assert!(!ebbegeld.contains("Siehe auch"), "{ebbegeld}");
    // The heading over nothing but such paragraphs is no entry of its own.
    assert!(
        found
            .skipped
            .iter()
            .any(|s| s.what == "Nachträge aus dem zweiten Band")
    );
}

#[test]
fn a_label_with_a_target_stays_with_its_entry() {
    let root = series();
    let text = "## Figuren\n\n### Merle\n\n**Beruf:** Lotsin\n\n**Rolle in der Reihe:** Heldin\n\n### Kai\n\n**Beruf:** Fischer\nseit dem Sturm\n\nText.\n";
    let path = write(root.path(), "quellen/figuren.md", text);
    let mut mapping = inspect(&path, Some(3)).expect("inspect").suggestion;
    assert!(mapping.labels.iter().any(|l| l.label == "Beruf"));
    mapping.labelled = vec![true];
    let source = MappedSource { path, mapping };
    let found = plan(root.path(), std::slice::from_ref(&source)).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [
            ("Merle", false),
            ("Rolle in der Reihe", true),
            ("Kai", false)
        ]
    );
    assert!(entry_text(&found, "Merle").contains("beruf: Lotsin"));
    assert!(entry_text(&found, "Kai").contains("**Beruf:** Fischer\nseit dem Sturm"));

    // Left in the prose, it is an entry like the others.
    let mut source = source;
    source.mapping.labels.clear();
    let found = plan(root.path(), &[source]).expect("plan");
    assert!(found.entries.iter().any(|e| e.name == "Beruf"));
}

#[test]
fn a_label_begins_its_own_paragraph_and_needs_a_text() {
    let root = series();
    let text = "## Figuren\n\n### Kai\n\n**Herkunft** (alt): Mole\n**Beruf:** Fischer\nseit dem Sturm\n**Notiz:** kurz\nund lang\n\n**Freunde:**\n- Merle\n- Ada\n\n**Mole:**\n\nEin Damm.\n";
    let path = write(root.path(), "quellen/figuren.md", text);
    let mut mapping = inspect(&path, Some(3)).expect("inspect").suggestion;
    mapping.labels.push(writer_model::import::LabelMapping {
        part: LabelPart::Line,
        label: "Beruf".into(),
        target: Target::Field("beruf".into()),
    });
    mapping.labelled = vec![true];
    let found = plan(root.path(), &[MappedSource { path, mapping }]).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [("Kai", false), ("Herkunft", true), ("Notiz", true)]
    );
    let kai = entry_text(&found, "Kai");
    assert!(kai.contains("**Beruf:** Fischer\nseit dem Sturm"), "{kai}");
    assert!(kai.contains("**Freunde:**\n- Merle\n- Ada"), "{kai}");
    assert!(kai.contains("**Mole:**\n\nEin Damm."), "{kai}");
    let origin = entry_text(&found, "Herkunft");
    assert!(origin.contains("**Herkunft** (alt): Mole"), "{origin}");
    assert!(!origin.contains("Fischer"), "{origin}");
}

#[test]
fn a_long_heading_of_a_section_costs_little_for_every_entry() {
    let root = series();
    // The second one becomes spaces only.
    for heading in [
        "x".repeat(3_000_000),
        format!("x{}", "\u{1}".repeat(3_000_000)),
    ] {
        let mut text = format!("## {heading}\n\n### Nachträge\n\n");
        for i in 0..4000 {
            text.push_str(&format!("**N{i}:** x\n\n"));
        }
        let mut source = paragraphs_of(root.path(), "quellen/lang.md", &text, &[false]);
        source.mapping.labelled = vec![true];
        let started = std::time::Instant::now();
        let found = plan(root.path(), &[source]).expect("plan");
        assert_eq!(found.entries.len(), 4000);
        // Seconds here, minutes when every entry copies the heading: far apart, so a busy
        // machine does not fail it.
        assert!(started.elapsed() < std::time::Duration::from_secs(100));
    }
}

#[test]
fn a_choice_of_labelled_paragraphs_counts_for_its_section_and_kind_only() {
    let root = series();
    let text = "## Figuren\n\n### Merle\n\n**Rolle:** Heldin\n\n**Ada** (Katze)\n\n## Orte\n\n### Mole\n\n**Zoll:** Ein Heller.\n\n**Kran** am Kai\n";
    let names = |labelled: &[bool], paragraphs: &[bool]| {
        let mut source = paragraphs_of(root.path(), "quellen/zwei.md", text, paragraphs);
        source.mapping.labels.clear();
        source.mapping.labelled = labelled.to_vec();
        let found = plan(root.path(), &[source]).expect("plan");
        found
            .entries
            .iter()
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&[false, true], &[false, false]),
        ["Merle", "Mole", "Zoll"]
    );
    assert_eq!(
        names(&[true, false], &[false, false]),
        ["Merle", "Rolle", "Mole"]
    );
    assert_eq!(
        names(&[true, false], &[false, true]),
        ["Merle", "Rolle", "Mole", "Kran"]
    );
}

#[test]
fn a_label_for_a_section_of_the_form_stays_and_one_for_the_prose_does_not() {
    let root = series();
    let text = "## Figuren\n\n### Merle\n\n**Eigenarten:** Zählt\ndie Wellen.\n\nText.\n";
    let names = |target: Target| {
        let mut source = paragraphs_of(root.path(), "quellen/ziel.md", text, &[false]);
        source.mapping.labels = vec![writer_model::import::LabelMapping {
            part: LabelPart::Line,
            label: "Eigenarten".into(),
            target,
        }];
        source.mapping.labelled = vec![true];
        let found = plan(root.path(), &[source]).expect("plan");
        found
            .entries
            .iter()
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(Target::Section("Eigenarten".into())), ["Merle"]);
    assert_eq!(names(Target::Prose), ["Merle", "Eigenarten"]);
}

#[test]
fn a_choice_of_labelled_paragraphs_must_fit_the_sections_and_the_limit() {
    let root = series();
    let mut source = additions(true);
    source.mapping.labelled.push(true);
    assert!(matches!(
        plan(root.path(), &[source]),
        Err(ImportError::Mapping { .. })
    ));
    // A section without kind takes none.
    let mut source = additions(true);
    source.mapping.groups = vec![None];
    assert!(
        plan(root.path(), &[source])
            .expect("plan")
            .entries
            .is_empty()
    );

    let many = |n: usize| {
        let mut text = String::from("## Lexikon\n\n### Nachträge\n\n");
        for i in 0..n {
            text.push_str(&format!("**N{i}:** x\n\n"));
        }
        let mut source = paragraphs_of(root.path(), "quellen/viele.md", &text, &[true]);
        source.mapping.labelled = vec![true];
        plan(root.path(), &[source])
    };
    assert_eq!(many(3000).expect("plan").entries.len(), 3000);
    assert!(matches!(
        many(MAX_IMPORT_ENTRIES + 1),
        Err(ImportError::TooManyEntries)
    ));
}

fn links_source() -> MappedSource {
    let path = notes("verweise.md");
    let mapping = inspect(&path, None).expect("inspect").suggestion;
    MappedSource { path, mapping }
}

#[test]
fn links_to_a_shortened_heading_take_the_new_name() {
    let root = series();
    write(
        root.path(),
        "almanach/orte/ostmole.md",
        "---\nname: Ostmole\n---\n",
    );
    write(
        root.path(),
        "almanach/lexikon/ostmole.md",
        "---\nname: Ostmole\n---\n",
    );
    let found = plan(root.path(), &[figures(), links_source()]).expect("plan");
    let entry = |name: &str| {
        found
            .entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "{name}: {:?}",
                    found.entries.iter().map(|e| &e.name).collect::<Vec<_>>()
                )
            })
    };
    let ole = entry("Ole Harms");
    assert!(
        ole.text.contains("Ole bringt [[Merle Fanholt]] jeden"),
        "{}",
        ole.text
    );
    assert!(
        ole.text
            .contains("[[Kai Brandes#Hafenbuch|den Hafenmeister]]"),
        "{}",
        ole.text
    );
    assert!(
        ole.notes
            .iter()
            .any(|n| n.contains("[[Merle Fanholt - Lotsin]] heißt jetzt [[Merle Fanholt]]")),
        "{:?}",
        ole.notes
    );
    // Links that lead nowhere stay as written.
    assert!(ole.text.contains("[[Weltkarte]]") && ole.text.contains("[[figuren]]"));
    let grete = entry("Grete Harms");
    assert!(grete.text.contains("[[Ole Harms]]"), "{}", grete.text);
    assert!(grete.text.contains("[[Tomke]]"));

    let open: Vec<_> = found
        .open_links
        .iter()
        .map(|l| {
            (
                l.entry.as_str(),
                l.target.as_str(),
                l.file.as_str(),
                l.line,
                l.ambiguous,
            )
        })
        .collect();
    assert_eq!(
        open,
        [
            ("Ole Harms", "Weltkarte", "verweise.md", 10, false),
            ("Ole Harms", "figuren", "verweise.md", 10, false),
            ("Grete Harms", "Ostmole", "verweise.md", 16, true),
        ]
    );
    assert_eq!(found.open_links_total, 3);

    // A link to an entry the series has is no open link.
    fs::remove_file(root.path().join("almanach/lexikon/ostmole.md")).expect("remove");
    let found = plan(root.path(), &[figures(), links_source()]).expect("plan");
    assert_eq!(found.open_links_total, 2);
    assert!(!found.open_links.iter().any(|l| l.target == "Ostmole"));
}

#[test]
fn links_are_only_listed_up_to_the_limit() {
    let root = series();
    let mut text = String::from("# Figuren\n\n### Ada\n\n");
    for n in 0..=MAX_LISTED {
        text.push_str(&format!("[[Nirgends {n}]]\n"));
    }
    let path = write(root.path(), "quellen/viele.md", &text);
    let mapping = inspect(&path, None).expect("inspect").suggestion;
    let found = plan(root.path(), &[MappedSource { path, mapping }]).expect("plan");
    assert_eq!(found.open_links.len(), MAX_LISTED);
    assert_eq!(found.open_links_total, MAX_LISTED + 1);
    assert_eq!(found.open_links[0].line, 5);
}

fn markdown_source(root: &Path, file: &str, text: &str) -> MappedSource {
    let path = write(root, file, text);
    let mut mapping = inspect(&path, Some(3)).expect("inspect").suggestion;
    mapping.groups = vec![Some(EntryKind::Figure); mapping.groups.len()];
    MappedSource { path, mapping }
}

fn open_links(found: &ImportPlan) -> Vec<(&str, &str, usize)> {
    found
        .open_links
        .iter()
        .map(|l| (l.entry.as_str(), l.target.as_str(), l.line))
        .collect()
}

#[test]
fn open_links_stand_at_their_line_in_order() {
    let root = series();
    // A section value above the prose, and the second name of a bold paragraph.
    let text = "## Figuren\n\n### Merle\n**Eigenarten:** pfeift [[B]]\n\nText [[A]].\n\n**Ada** sitzt \u{b7}\n**Bo** kennt [[Weltkarte]].\n";
    let mut source = markdown_source(root.path(), "quellen/zeilen.md", text);
    source.mapping.labels.push(label(
        LabelPart::Line,
        "Eigenarten",
        Target::Section("Eigenarten".into()),
    ));
    source.mapping.paragraphs = vec![true];
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(
        open_links(&found),
        [("Merle", "B", 4), ("Merle", "A", 6), ("Bo", "Weltkarte", 9)]
    );
}

#[test]
fn a_link_comes_once_from_text_two_sources_share() {
    let root = series();
    let a = markdown_source(
        root.path(),
        "quellen/a.md",
        "## Figuren\n\n### Ada\n\nAda kennt [[Weltkarte]] gut.\n",
    );
    let b = markdown_source(
        root.path(),
        "quellen/b.md",
        "## Figuren\n\n### Ada\n**Beruf:** Lotsin\n\nAda kennt [[Weltkarte]] gut.\n",
    );
    let found = plan(root.path(), &[a, b]).expect("plan");
    let open: Vec<_> = found
        .open_links
        .iter()
        .map(|l| (l.file.as_str(), l.line))
        .collect();
    assert_eq!(open, [("a.md", 5)]);
}

#[test]
fn only_a_heading_that_was_taken_renames_its_links() {
    let root = series();
    let text = "## Figuren\n\n### Ada - Katze\n\nText.\n\n### Ada - Hund\n\nAnders.\n\n### Bo\n\n[[Ada - Hund]] und [[Ada - Katze]].\n";
    let found = plan(
        root.path(),
        &[markdown_source(root.path(), "quellen/ada.md", text)],
    )
    .expect("plan");
    let bo = found.entries.iter().find(|e| e.name == "Bo").expect("Bo");
    assert!(
        bo.text.contains("[[Ada - Hund]] und [[Ada]]."),
        "{}",
        bo.text
    );
    assert_eq!(open_links(&found), [("Bo", "Ada - Hund", 13)]);

    // A name that cannot stand in a link is written as path.
    write(
        root.path(),
        "almanach/figuren/ada.md",
        "---\nname: \"A|da\"\n---\n",
    );
    let found = plan(
        root.path(),
        &[markdown_source(root.path(), "quellen/ada.md", text)],
    )
    .expect("plan");
    let bo = found.entries.iter().find(|e| e.name == "Bo").expect("Bo");
    assert!(bo.text.contains("[[figuren/ada]]."), "{}", bo.text);
}

#[test]
fn a_link_in_a_table_stands_at_the_line_of_its_row() {
    let root = series();
    let path = write(
        root.path(),
        "quellen/figuren.csv",
        "Name,Notiz,Eigenarten\nAda,\"Kennt [[Weltkarte]]\nund mehr\",ruhig\nBo,still,\"pfeift\n[[B]]\"\n",
    );
    let mut mapping = inspect(&path, None).expect("inspect").suggestion;
    mapping.csv_kind = Some(EntryKind::Figure);
    mapping.columns = vec![
        ColumnTarget::Name,
        ColumnTarget::Prose,
        ColumnTarget::Section("Eigenarten".into()),
    ];
    let found = plan(root.path(), &[MappedSource { path, mapping }]).expect("plan");
    assert_eq!(
        open_links(&found),
        [("Ada", "Weltkarte", 2), ("Bo", "B", 4)]
    );
}

#[test]
fn a_section_from_a_second_source_keeps_the_lines_there() {
    let root = series();
    let section = |mut source: MappedSource| {
        source.mapping.labels.push(label(
            LabelPart::Line,
            "Eigenarten",
            Target::Section("Eigenarten".into()),
        ));
        source
    };
    let a = section(markdown_source(
        root.path(),
        "quellen/a.md",
        "## Figuren\n\n### Ada\n**Eigenarten:** pfeift [[A]]\n",
    ));
    let b = section(markdown_source(
        root.path(),
        "quellen/b.md",
        "## Figuren\n\n### Ada\n\n**Eigenarten:** summt\n**Eigenarten:** kennt [[B]]\n",
    ));
    let found = plan(root.path(), &[a, b]).expect("plan");
    let open: Vec<_> = found
        .open_links
        .iter()
        .map(|l| (l.target.as_str(), l.file.as_str(), l.line))
        .collect();
    assert_eq!(open, [("A", "a.md", 4), ("B", "b.md", 6)]);
}

#[test]
fn a_shortened_heading_of_two_entries_renames_no_link() {
    let root = series();
    // A figure takes its role, a place its kind from the part after the dash.
    let figures = markdown_source(
        root.path(),
        "quellen/a.md",
        "## Figuren\n\n### Ada - Hund\n",
    );
    let mut places = markdown_source(
        root.path(),
        "quellen/b.md",
        "## Orte\n\n### Ada - Hund\n\n### Bo\n\nBo kennt [[Ada - Hund]].\n",
    );
    places.mapping.groups = vec![Some(EntryKind::Place)];
    places
        .mapping
        .labels
        .retain(|l| l.part != LabelPart::HeadingDash);
    places.mapping.labels.push(label(
        LabelPart::HeadingDash,
        "",
        Target::Field("art".into()),
    ));
    let found = plan(root.path(), &[figures, places]).expect("plan");
    let names: Vec<_> = found
        .entries
        .iter()
        .map(|e| (e.kind, e.name.as_str()))
        .collect();
    assert!(names.contains(&(EntryKind::Figure, "Ada")), "{names:?}");
    assert!(names.contains(&(EntryKind::Place, "Ada")), "{names:?}");
    assert_eq!(open_links(&found), [("Bo", "Ada - Hund", 7)]);
    let bo = found.entries.iter().find(|e| e.name == "Bo").expect("Bo");
    assert!(bo.text.contains("[[Ada - Hund]]"), "{}", bo.text);
    assert!(bo.notes.iter().all(|n| !n.contains("heißt jetzt")));
}

/// `text` as a file of figures with both switches for paragraphs.
fn all_paragraphs_of(root: &Path, text: &str) -> MappedSource {
    let mut source = markdown_source(root, "quellen/doppelt.md", text);
    source.mapping.paragraphs = vec![true; source.mapping.groups.len()];
    source.mapping.labelled = vec![true; source.mapping.groups.len()];
    source.mapping.labels.clear();
    source
}

#[test]
fn a_paragraph_whose_name_is_taken_stays_in_its_entry() {
    let root = series();
    for (first, second) in [
        // One for each switch, the second one over two lines.
        ("**Siehe auch:** Hafen", "**Siehe auch:** Mole\nund **Tor**"),
        ("**Ada** (Katze)", "- **Ada** schläft\n  am Tor"),
    ] {
        let text = format!(
            "## Figuren\n\n### Ebbe\n\nText.\n\n{first}\n\n### Flut\n\nVorher.\n\n{second}\n\nNachher.\n"
        );
        let source = all_paragraphs_of(root.path(), &text);
        let found = plan(root.path(), &[source]).expect("plan");
        assert_eq!(found.entries.len(), 3, "{:?}", new_ids(&found));
        assert!(!entry_text(&found, "Ebbe").contains(first));
        let flut = entry_text(&found, "Flut");
        assert!(
            flut.contains(&format!("Vorher.\n\n{second}\n\nNachher.")),
            "{flut}"
        );
        let flut = found
            .entries
            .iter()
            .find(|e| e.name == "Flut")
            .expect("Flut");
        assert!(
            flut.notes
                .iter()
                .any(|n| n.contains("doppelt.md, Zeile 13 bleibt im Freitext")
                    && n.contains("gibt es in der Datei schon")),
            "{:?}",
            flut.notes
        );
        // Nothing is left out, so nothing is listed as such.
        assert_eq!(found.skipped_total, 0, "{:?}", found.skipped);
    }
}

#[test]
fn a_heading_goes_before_a_paragraph_of_its_name() {
    let root = series();
    let ebbe = "### Ebbe\n\nText.\n\n**Hafenbuch:** kurz genannt.\n\n";
    let book = "### Hafenbuch\n\nDas Verzeichnis der Schiffe.\n\n";
    for text in [
        format!("## Figuren\n\n{ebbe}{book}"),
        format!("## Figuren\n\n{book}{ebbe}"),
    ] {
        let source = all_paragraphs_of(root.path(), &text);
        let found = plan(root.path(), &[source]).expect("plan");
        let mut names = names_and_stages(&found);
        names.sort_unstable();
        assert_eq!(names, [("Ebbe", false), ("Hafenbuch", false)]);
        assert!(entry_text(&found, "Hafenbuch").contains("Das Verzeichnis der Schiffe."));
        assert!(entry_text(&found, "Ebbe").contains("**Hafenbuch:** kurz genannt."));
        assert_eq!(found.skipped_total, 0, "{:?}", found.skipped);
    }
}

#[test]
fn a_heading_with_text_or_a_field_keeps_its_name_when_its_paragraphs_leave() {
    let root = series();
    for (heading, own) in [
        ("### Hafenbuch", "Das Verzeichnis.\n\n"),
        ("### Hafenbuch - Lotsin", ""),
        ("### Hafenbuch (Lotsin)", ""),
    ] {
        let text = format!(
            "## Figuren\n\n### Ebbe\n\nText.\n\n**Hafenbuch:** kurz.\n\n{heading}\n\n{own}**Dy** allein.\n"
        );
        let mut source = all_paragraphs_of(root.path(), &text);
        for part in [LabelPart::HeadingDash, LabelPart::HeadingBrackets] {
            let role = Target::Field("rolle".into());
            source.mapping.labels.push(label(part, "", role));
        }
        let found = plan(root.path(), &[source]).expect("plan");
        let mut names = names_and_stages(&found);
        names.sort_unstable();
        assert_eq!(names, [("Dy", true), ("Ebbe", false), ("Hafenbuch", false)]);
        assert!(entry_text(&found, "Ebbe").contains("**Hafenbuch:** kurz."));
        let book = entry_text(&found, "Hafenbuch");
        assert!(book.contains(own.trim()) && !book.contains("Dy"), "{book}");
        assert_eq!(book.contains("rolle: Lotsin"), own.is_empty(), "{book}");
        assert_eq!(found.skipped_total, 0, "{:?}", found.skipped);
    }
}

#[test]
fn a_heading_that_is_an_entry_by_a_repeated_paragraph_takes_its_name() {
    let root = series();
    let text = "## Figuren\n\n**Ada** eins\n\n**Flut** lose\n\n### Flut\n\n**Ada** zwei.\n";
    let source = all_paragraphs_of(root.path(), text);
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(names_and_stages(&found), [("Ada", true), ("Flut", false)]);
    assert!(entry_text(&found, "Flut").contains("**Ada** zwei."));
    let skipped: Vec<_> = found
        .skipped
        .iter()
        .map(|s| (s.what.as_str(), s.line))
        .collect();
    assert_eq!(skipped, [("Flut", Some(5))]);
}

#[test]
fn a_paragraph_and_a_heading_of_two_kinds_are_two_entries() {
    let root = series();
    let text = "## Figuren\n\n### Ebbe\n\nVor.\n\n**Mole** pfeift.\n\nNach.\n\n## Orte\n\n### Mole\n\nAus Stein.\n";
    let mut source = all_paragraphs_of(root.path(), text);
    source.mapping.groups[1] = Some(EntryKind::Place);
    let found = plan(root.path(), &[source]).expect("plan");
    let ids = new_ids(&found);
    assert_eq!(ids.len(), 3, "{ids:?}");
    // One blank line is left where the paragraph was.
    assert!(entry_text(&found, "Ebbe").contains("Vor.\n\nNach."));
}

#[test]
fn a_loose_paragraph_whose_name_is_taken_is_listed_as_left_out() {
    let root = series();
    let text = "## Figuren\n\n**Ada** (Katze)\n\n**Bo** (Hund)\n\n**Ada** (Robbe)\n\n### Bo\n\nText.\n\n**Ada** im Eintrag.\n";
    let source = all_paragraphs_of(root.path(), text);
    let found = plan(root.path(), &[source]).expect("plan");
    let skipped: Vec<_> = found
        .skipped
        .iter()
        .map(|s| (s.what.as_str(), s.line))
        .collect();
    assert_eq!(skipped, [("Bo", Some(5)), ("Ada", Some(7))]);
    assert!(found.skipped[0].reason.contains("eigene Überschrift"));
    assert!(entry_text(&found, "Ada").contains("**Ada** (Katze)"));
    assert!(entry_text(&found, "Bo").contains("Text.\n\n**Ada** im Eintrag."));
    let summary = &found.sources[0];
    assert_eq!((summary.entries, summary.new_entries), (4, 2));
    assert_eq!(summary.not_imported, 2);
}

#[test]
fn only_the_part_of_a_paragraph_whose_name_is_taken_stays() {
    let root = series();
    let text = "## Figuren\n\n**Bo** (Hund)\n\n### Merle\n\nText.\n- **Ada** (Katze) \u{b7}\n  **Bo** kennt\n  [[Weltkarte]] \u{b7} **Cy**\n- Ende.\n";
    let source = all_paragraphs_of(root.path(), text);
    let found = plan(root.path(), &[source]).expect("plan");
    let merle = entry_text(&found, "Merle");
    assert!(
        merle.contains("Text.\n\n**Bo** kennt\n  [[Weltkarte]]\n- Ende.\n"),
        "{merle}"
    );
    assert!(entry_text(&found, "Ada").contains("**Ada** (Katze)\n"));
    assert!(entry_text(&found, "Cy").contains("**Cy**\n"));
    assert_eq!(open_links(&found), [("Merle", "Weltkarte", 10)]);
}

#[test]
fn a_paragraph_whose_name_gives_no_file_name_stays_in_its_entry() {
    let root = series();
    let long = "x".repeat(201);
    let text = format!("## Figuren\n\n### Merle\n\n**???** wer?\n\n**{long}** zu lang\n");
    let source = all_paragraphs_of(root.path(), &text);
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(names_and_stages(&found), [("Merle", false)]);
    let merle = entry_text(&found, "Merle");
    assert!(merle.contains("**???** wer?"), "{merle}");
    assert!(merle.contains(&format!("**{long}** zu lang")), "{merle}");
    let notes = &found.entries[0].notes;
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(
        notes
            .iter()
            .all(|n| n.contains("lässt sich kein Eintrag bilden")),
        "{notes:?}"
    );
}

#[test]
fn a_paragraph_that_stays_makes_its_heading_an_entry_that_takes_its_name() {
    let root = series();
    // "Bo" stays below "Ada", which makes "Ada" an entry; so the paragraph "Ada" stays
    // below "Cy", which makes that one an entry too.
    let text = "## Figuren\n\n### Cy\n\n**Ada** bei Cy.\n\n### Ada\n\n**Bo** bei Ada.\n\n### Bo\n\nText.\n\n### Weitere\n\n**Dy** allein.\n";
    let source = all_paragraphs_of(root.path(), text);
    let found = plan(root.path(), std::slice::from_ref(&source)).expect("plan");
    let mut names = names_and_stages(&found);
    names.sort_unstable();
    assert_eq!(
        names,
        [("Ada", false), ("Bo", false), ("Cy", false), ("Dy", true)]
    );
    assert!(entry_text(&found, "Cy").contains("**Ada** bei Cy."));
    assert!(entry_text(&found, "Ada").contains("**Bo** bei Ada."));
    // The heading over nothing but a paragraph with an entry of its own is still none.
    assert_eq!(found.skipped_total, 1);
    assert_eq!(found.skipped[0].what, "Weitere");

    // A second import of the file finds nothing new.
    apply(
        root.path(),
        std::slice::from_ref(&source),
        &found.fingerprint,
    )
    .expect("apply");
    let again = plan(root.path(), &[source]).expect("plan");
    assert!(
        again
            .entries
            .iter()
            .all(|e| e.status == PlanStatus::Existing && e.notes.is_empty()),
        "{:?}",
        again.entries
    );
}

#[test]
fn a_heading_with_text_goes_before_one_with_only_a_paragraph_that_stays() {
    let root = series();
    for (first, rest) in [
        ("**Hafenbuch:** kurz genannt.", ""),
        ("**Ada** zwei.", "\n### Ada\n\nText.\n"),
    ] {
        let text = format!(
            "## Figuren\n\n### Hafenbuch\n\n{first}\n\n### Hafenbuch\n\nDas Verzeichnis.\n{rest}"
        );
        let source = all_paragraphs_of(root.path(), &text);
        let found = plan(root.path(), &[source]).expect("plan");
        let book = entry_text(&found, "Hafenbuch");
        assert!(book.contains("Das Verzeichnis."), "{book}");
        // The other heading and its paragraph are named with their lines.
        let skipped: Vec<_> = found
            .skipped
            .iter()
            .map(|s| (s.what.as_str(), s.line))
            .collect();
        let name = if rest.is_empty() { "Hafenbuch" } else { "Ada" };
        assert_eq!(skipped, [("Hafenbuch", Some(3)), (name, Some(5))]);
    }
}

#[test]
fn paragraphs_that_stay_count_towards_the_limit_of_an_import() {
    let root = series();
    let text = format!(
        "## Figuren\n\n### Merle\n\n{}",
        "**Ada** x\n\n".repeat(MAX_IMPORT_ENTRIES / 2 + 1)
    );
    let mut sources = Vec::new();
    for file in ["a.md", "b.md"] {
        let mut source = all_paragraphs_of(root.path(), &text);
        source.path = write(root.path(), &format!("quellen/{file}"), &text);
        // Merle only gathers names; taken, its paragraphs stay in it.
        source.mapping.left_out.clear();
        sources.push(source);
    }
    assert!(plan(root.path(), &sources[..1]).is_ok());
    assert!(matches!(
        plan(root.path(), &sources),
        Err(ImportError::TooManyEntries)
    ));
}

#[test]
fn many_paragraphs_of_few_names_cost_little() {
    let root = series();
    let mut text = String::from("## Figuren\n\n");
    for n in 0..1500 {
        text.push_str(&format!("### K{n}\n\n**K{}** x\n\n**Ada** y\n\n", n + 1));
    }
    let mut source = all_paragraphs_of(root.path(), &text);
    // Each heading only gathers names; taken, each takes the name of a paragraph.
    source.mapping.left_out.clear();
    let started = std::time::Instant::now();
    let found = plan(root.path(), &[source]).expect("plan");
    // Every heading keeps a paragraph but the first, whose "Ada" is the first one.
    assert!(
        found
            .entries
            .iter()
            .filter(|e| e.name.starts_with('K'))
            .count()
            >= 1499
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

/// Notes of a harbour town with headings that only gather other things, and figures
/// that stay figures although their headings carry years or their text is field lines.
const GATHERED: &str = "## Figuren

### Merle Fanholt (1921-2003)

Lotsin im Hafen, kennt jede Sandbank.

### Jakob Brandt

**Beruf:** Fischer
**Alter:** 50

### Weitere am Kai

**Ada** (Katze) \u{b7} **Bo**, **Cy** (Hund)

### Nachträge aus dem Winter (2026-01-12)

Festlegungen aus dem zweiten Band.

- **Hanne Wiek**: Wirtin am Kai.
- **Ole Sand**: Fährmann.

### Erste Auftritte (12.1.2026)

Erste Nennung im Manuskript.

- B1K01: Merle
- B1K02: Jakob

### Hafenbuch vom 2026-02-01

**Liegeplatz:** Wo ein Schiff festmacht, steht im Hafenbuch.

**Lotsgeld:** Wird bei der Einfahrt fällig.

### Hanne Wiek (12.03.1921-04.05.2003)

Wirtin am Kai.

**Beruf:** Wirtin
**Wohnort:** Kai

### Sturmnacht vom 2026-03-01

Ein Abend im Hafen.

- **Ole Sand** rudert hinaus.

### Lotsenhaus 2026-04-01

- **Merle** wohnt dort.
- **Jakob** kommt oft.

#### Räume

Zwei Stuben.

### Fährplan 2026-05-01

- **Ole** fährt früh.
- **Hanne** fährt spät.

```
Abfahrt 6 Uhr
```
";

fn gathered(root: &Path) -> (MappedSource, Vec<(String, usize, bool)>) {
    let path = write(root, "quellen/hafen.md", GATHERED);
    let outline = inspect(&path, Some(3)).expect("inspect");
    let OutlineContent::Markdown(markdown) = &outline.content else {
        panic!("Markdown");
    };
    let headings = markdown.groups[0]
        .headings
        .iter()
        .map(|h| (h.title.clone(), h.line, h.collection))
        .collect();
    let mut mapping = outline.suggestion;
    mapping.groups = vec![Some(EntryKind::Figure)];
    (MappedSource { path, mapping }, headings)
}

#[test]
fn headings_that_only_gather_are_left_out_and_named() {
    let root = series();
    let (source, headings) = gathered(root.path());
    let collections: Vec<_> = headings
        .iter()
        .filter(|(_, _, c)| *c)
        .map(|(t, _, _)| t.as_str())
        .collect();
    assert_eq!(
        collections,
        [
            "Weitere am Kai",
            "Nachträge aus dem Winter (2026-01-12)",
            "Erste Auftritte (12.1.2026)",
            "Hafenbuch vom 2026-02-01",
        ]
    );
    let lines: Vec<_> = headings
        .iter()
        .filter(|(_, _, c)| *c)
        .map(|(_, l, _)| *l)
        .collect();
    assert_eq!(source.mapping.left_out, lines);

    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(
        names_and_stages(&found),
        [
            ("Merle Fanholt (1921-2003)", false),
            ("Jakob Brandt", false),
            ("Hanne Wiek (12.03.1921-04.05.2003)", false),
            ("Sturmnacht vom 2026-03-01", false),
            ("Lotsenhaus 2026-04-01", false),
            ("Fährplan 2026-05-01", false),
        ]
    );
    for title in &collections {
        assert!(
            found
                .skipped
                .iter()
                .any(|s| s.what == *title && s.reason.starts_with("Sammelüberschrift")),
            "{title}: {:?}",
            found.skipped
        );
    }
    assert_eq!(found.sources[0].left_out, 4);
}

#[test]
fn a_heading_left_out_or_taken_back_follows_the_author() {
    let root = series();
    let (mut source, headings) = gathered(root.path());
    // An ordinary heading left out by the author.
    let jakob = headings
        .iter()
        .find(|h| h.0 == "Jakob Brandt")
        .expect("Jakob")
        .1;
    source.mapping.left_out.push(jakob);
    // A heading that gathers, taken back by the author.
    let kai = headings
        .iter()
        .find(|h| h.0 == "Weitere am Kai")
        .expect("Kai")
        .1;
    source.mapping.left_out.retain(|l| *l != kai);
    let found = plan(root.path(), &[source.clone()]).expect("plan");
    let names = names_and_stages(&found);
    assert!(names.contains(&("Weitere am Kai", false)), "{names:?}");
    assert!(
        !names.iter().any(|(n, _)| *n == "Jakob Brandt"),
        "{names:?}"
    );
    assert!(
        found
            .skipped
            .iter()
            .any(|s| s.what == "Jakob Brandt" && s.reason == "In der Zuordnung ausgenommen.")
    );

    // A line that is no heading of the entry level does not fit the file.
    source.mapping.left_out.push(1);
    assert!(matches!(
        plan(root.path(), &[source]),
        Err(ImportError::Mapping { .. })
    ));
}

#[test]
fn the_paragraphs_below_a_heading_left_out_still_become_entries() {
    let root = series();
    let (mut source, _) = gathered(root.path());
    // `**Hanne Wiek**: Wirtin` begins with a label, the others with a name.
    source.mapping.paragraphs = vec![true];
    source.mapping.labelled = vec![true];
    let found = plan(root.path(), &[source]).expect("plan");
    let names: Vec<_> = names_and_stages(&found);
    for name in ["Ada", "Bo", "Cy", "Hanne Wiek", "Ole Sand"] {
        assert!(names.contains(&(name, true)), "{name}: {names:?}");
    }
    assert!(!names.iter().any(|(n, _)| n.starts_with("Nachträge")));
    assert!(
        found
            .skipped
            .iter()
            .any(|s| s.what.starts_with("Nachträge") && s.reason.starts_with("Sammelüberschrift"))
    );
}

#[test]
fn a_figure_with_a_list_after_its_text_is_no_collection() {
    let root = series();
    let text = "## Figuren\n\n### Merle\n\nText.\n\n- **Ada** (Katze)\n- **Bo** (Hund)\n";
    let path = write(root.path(), "quellen/merle.md", text);
    let outline = inspect(&path, Some(3)).expect("inspect");
    assert_eq!(outline.suggestion.left_out, Vec::<usize>::new());
}

#[test]
fn a_paragraph_below_a_heading_left_out_whose_name_is_taken_is_named() {
    let root = series();
    let text = "## Figuren\n\n### Merle\n\nText.\n\n### Weitere (2026-01-01)\n\nAus dem Winter.\n\n- **Merle** zum zweiten Mal\n- **Bo** (Hund)\n";
    let source = paragraphs_of(root.path(), "quellen/zweimal.md", text, &[true]);
    assert_eq!(source.mapping.left_out, [7]);
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(names_and_stages(&found), [("Merle", false), ("Bo", true)]);
    assert!(
        found
            .skipped
            .iter()
            .any(|s| s.what == "Merle"
                && s.reason.contains("Überschrift, die nicht übernommen wird")),
        "{:?}",
        found.skipped
    );
}

#[test]
fn a_heading_left_out_takes_no_name_from_a_paragraph() {
    let root = series();
    let text = "## Figuren\n\n### Ada\n\nText über Ada.\n\n## Nebenbei\n\n**Ada** (Katze)\n";
    let mut source = paragraphs_of(root.path(), "quellen/ada.md", text, &[false, true]);
    // Without the heading, the paragraph gives the entry.
    source.mapping.left_out = vec![3];
    let found = plan(root.path(), &[source.clone()]).expect("plan");
    assert_eq!(names_and_stages(&found), [("Ada", true)]);
    // With it, the heading goes first and the paragraph is not taken.
    source.mapping.left_out.clear();
    let found = plan(root.path(), &[source]).expect("plan");
    assert_eq!(names_and_stages(&found), [("Ada", false)]);
}
