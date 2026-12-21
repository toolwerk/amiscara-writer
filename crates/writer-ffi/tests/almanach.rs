//! The almanac of the wrapper: forms, entries, relations and appearances match what the
//! core loads, and the file of an entry is created and changed field by field.

use std::fs;
use std::path::Path;

use writer_ffi::{
    AlmanacEntry, EntryDocument, EntryFailure, EntryHistoryKind, EntryHistoryParts, EntryRef,
    EntryType, FieldNeed, FieldType, FormValue, HistoryLineFailure, RelationDirection, entry_forms,
    history_line, history_rows, load_almanac,
};
use writer_model::EntryKind;
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

fn text(value: &str) -> FormValue {
    FormValue::Text {
        value: value.to_owned(),
    }
}

fn entry<'a>(entries: &'a [AlmanacEntry], kind: EntryType, id: &str) -> &'a AlmanacEntry {
    entries
        .iter()
        .find(|e| e.kind == kind && e.id == id)
        .unwrap_or_else(|| panic!("entry {id}"))
}

#[test]
fn the_forms_match_the_core() {
    let forms = entry_forms();
    assert_eq!(forms.len(), EntryKind::ALL.len());
    for (form, kind) in forms.iter().zip(EntryKind::ALL) {
        let core = kind.form();
        assert_eq!(form.kind, kind.into());
        assert_eq!(form.folder, kind.folder());
        assert_eq!(form.sections, core.sections);
        let keys: Vec<_> = form.fields.iter().map(|f| f.key.as_str()).collect();
        let core_keys: Vec<_> = core.fields.iter().map(|f| f.key).collect();
        assert_eq!(keys, core_keys);
        assert_eq!(form.fields[0].key, "name");
        assert_eq!(form.fields[0].need, FieldNeed::Mandatory);
    }
    let figure = &forms[0];
    let field = |key: &str| figure.fields.iter().find(|f| f.key == key).expect("field");
    assert_eq!(field("geburt").value, FieldType::Date);
    assert_eq!(field("geburt").need, FieldNeed::Recommended);
    assert_eq!(field("wohnort").value, FieldType::Reference);
    assert_eq!(field("aliase").value, FieldType::List);
    assert_eq!(field("typ_pruefen").value, FieldType::Flag);
    assert_eq!(field("stand").value, FieldType::Choice);
    assert_eq!(field("stand").choices, ["entwurf", "importiert", "fertig"]);
    assert!(field("name").choices.is_empty());
    assert_eq!(
        figure.sections,
        ["Aussehen", "Stimme", "Eigenarten", "Verlauf"]
    );
}

#[test]
fn the_entries_match_the_core() {
    let root = reihe_pfad();
    let core = writer_model::load_series(&root).expect("core");
    let almanac = load_almanac(path_string(&root)).expect("wrapper");
    assert_eq!(almanac.entries.len(), core.entries.len());
    let messages: Vec<_> = core.messages.iter().map(ToString::to_string).collect();
    let passed: Vec<_> = almanac.messages.iter().map(|m| m.text.clone()).collect();
    assert_eq!(passed, messages);
    assert!(!messages.is_empty());
    assert!(!almanac.entries.is_empty());
    for (entry, core_entry) in almanac.entries.iter().zip(&core.entries) {
        assert_eq!(entry.kind, core_entry.kind.into());
        assert_eq!(entry.id, core_entry.id);
        assert_eq!(entry.file, core_entry.file);
        assert_eq!(entry.name, core_entry.name);
        assert_eq!(entry.aliases, core_entry.aliases);
        assert_eq!(entry.content.prose, core_entry.prose);
        let form = core_entry.kind.form();
        assert_eq!(entry.content.values.len(), form.fields.len());
        assert_eq!(entry.content.sections.len(), form.sections.len());
        assert_eq!(entry.content.values[0].value, text(&core_entry.name));
        // Backlinks from other entries are incoming relations without a field.
        for link in core.backlinks(core_entry) {
            let writer_model::LinkSource::Entry { kind, id } = &link.from else {
                continue;
            };
            let from = EntryRef {
                kind: (*kind).into(),
                id: id.clone(),
            };
            assert!(
                entry.relations.iter().any(|r| {
                    r.direction == RelationDirection::Incoming
                        && r.field.is_none()
                        && r.target.as_ref() == Some(&from)
                }),
                "{} misses the backlink from {id}",
                entry.id
            );
        }
        assert!(
            entry.relations.iter().all(|r| r
                .target
                .as_ref()
                .is_none_or(|t| t.kind != entry.kind || t.id != entry.id)),
            "{} relates to itself",
            entry.id
        );
    }
    assert!(matches!(
        load_almanac(path_string(&root.join("fehlt"))),
        Err(writer_ffi::SeriesError::NotAFolder)
    ));
}

#[test]
fn relations_and_appearances_of_an_entry() {
    let almanac = load_almanac(path_string(&reihe_pfad())).expect("wrapper");
    let bernadette = entry(&almanac.entries, EntryType::Figure, "bernadette");
    assert_eq!(bernadette.stage.as_deref(), Some("importiert"));
    assert!(bernadette.gaps.is_empty());
    let value = |key: &str| {
        &bernadette
            .content
            .values
            .iter()
            .find(|v| v.key == key)
            .expect("field")
            .value
    };
    assert_eq!(value("beruf"), &text("Reichsfinanzprüferin"));
    assert_eq!(
        value("aliase"),
        &FormValue::List {
            items: vec!["Bernadette".into()]
        }
    );
    assert_eq!(value("wohnort"), &FormValue::Empty);
    let history = &bernadette.content.sections[3];
    assert_eq!(history.title, "Verlauf");
    assert!(history.text.starts_with("- ab 7. Mai 1991 | geboren"));
    assert!(bernadette.content.sections[0].text.is_empty());

    let relations: Vec<_> = bernadette
        .relations
        .iter()
        .map(|r| {
            (
                r.direction,
                r.field.as_deref(),
                r.target.as_ref().map(|t| (t.kind, t.id.as_str())),
                r.name.as_str(),
            )
        })
        .collect();
    use RelationDirection::{Incoming, Outgoing};
    assert_eq!(
        relations,
        [
            (
                Outgoing,
                Some("Herkunft"),
                Some((EntryType::Place, "aktenberg")),
                "Aktenberg"
            ),
            (
                Outgoing,
                None,
                Some((EntryType::Group, "reichsfinanzamt")),
                "Reichsfinanzamt"
            ),
            (
                Incoming,
                None,
                Some((EntryType::Figure, "konrad")),
                "Konrad von Aktenberg"
            ),
            (
                Incoming,
                None,
                Some((EntryType::Group, "reichsfinanzamt")),
                "Reichsfinanzamt"
            ),
        ]
    );

    let appearances: Vec<_> = bernadette
        .appearances
        .iter()
        .map(|a| {
            (
                a.book.as_str(),
                a.chapter.as_deref(),
                a.link_lines.as_slice(),
                a.source,
            )
        })
        .collect();
    assert_eq!(
        appearances,
        [
            ("01-steuerpruefung", Some("00-prolog.md"), &[16][..], true),
            ("01-steuerpruefung", Some("01-kapitel.md"), &[][..], true),
            ("01-steuerpruefung", Some("02-kapitel.md"), &[13][..], true),
        ]
    );

    // A recommended field without value is a gap.
    let adalbert = entry(&almanac.entries, EntryType::Figure, "adalbert");
    assert!(adalbert.gaps.contains(&"geburt".to_owned()));

    // A field that names an entry shows there as an incoming relation with its label.
    let aktenberg = entry(&almanac.entries, EntryType::Place, "aktenberg");
    assert!(aktenberg.relations.iter().any(|r| {
        r.direction == Incoming
            && r.field.as_deref() == Some("Herkunft")
            && r.name == "Bernadette von Aktenberg"
            && r.target
                == Some(EntryRef {
                    kind: EntryType::Figure,
                    id: "bernadette".into(),
                })
    }));
}

/// A series folder with one place, enough for the files of entries.
fn small_series() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
    let places = dir.path().join("almanach/orte");
    fs::create_dir_all(&places).expect("folder");
    fs::write(
        places.join("mole.md"),
        "---\n# bleibt\nname: Mole\neigenes: 7\n---\nAm Wasser.\n",
    )
    .expect("entry");
    dir
}

#[test]
fn an_entry_is_created_and_changed_field_by_field() {
    let dir = small_series();
    let root = path_string(dir.path());

    let created = EntryDocument::create(root.clone(), EntryType::Figure, " Merle Fanholt ".into())
        .expect("create");
    assert_eq!(created.file(), "merle-fanholt.md");
    assert_eq!(created.id(), "merle-fanholt");
    let file = dir.path().join("almanach/figuren/merle-fanholt.md");
    assert_eq!(
        fs::read_to_string(&file).expect("file"),
        "---\nname: Merle Fanholt\naliases: [Merle Fanholt]\nstand: entwurf\n---\n"
    );
    assert!(matches!(
        EntryDocument::create(root.clone(), EntryType::Figure, "Merle Fanholt".into()),
        Err(EntryFailure::Exists { .. })
    ));
    assert!(matches!(
        EntryDocument::create(root.clone(), EntryType::Figure, " - ".into()),
        Err(EntryFailure::InvalidName)
    ));

    created
        .set_field("wohnort".into(), text("Mole"))
        .expect("field");
    created
        .set_field(
            "aliase".into(),
            FormValue::List {
                items: vec!["Merle".into(), " ".into()],
            },
        )
        .expect("list");
    created
        .set_field("typ_pruefen".into(), FormValue::Flag { value: true })
        .expect("flag");
    created
        .set_prose("Sie kennt die [[Mole]].".into())
        .expect("prose");
    created
        .set_section("verlauf".into(), "- ab 1488 | Beruf | Lotsin".into())
        .expect("section");
    let content = created.content().expect("content");
    let value = |key: &str| {
        content
            .values
            .iter()
            .find(|v| v.key == key)
            .expect("field")
            .value
            .clone()
    };
    assert_eq!(value("wohnort"), text("Mole"));
    assert_eq!(
        value("aliase"),
        FormValue::List {
            items: vec!["Merle".into()]
        }
    );
    assert_eq!(value("typ_pruefen"), FormValue::Flag { value: true });
    assert_eq!(content.prose, "Sie kennt die [[Mole]].");
    assert_eq!(content.sections[3].text, "- ab 1488 | Beruf | Lotsin");

    // Emptied values go, the name stays, an unknown field and a wrong value are refused.
    created
        .set_field("typ_pruefen".into(), FormValue::Empty)
        .expect("flag off");
    created
        .set_field("wohnort".into(), text(" "))
        .expect("emptied");
    assert!(!fs::read_to_string(&file).expect("file").contains("wohnort"));
    assert!(
        !fs::read_to_string(&file)
            .expect("file")
            .contains("typ_pruefen")
    );
    for (key, value) in [
        ("name", FormValue::Empty),
        ("eigenes", text("x")),
        ("stand", text("halb")),
    ] {
        let before = fs::read_to_string(&file).expect("file");
        let refused = created.set_field(key.into(), value);
        let Err(failure @ EntryFailure::Refused { .. }) = &refused else {
            panic!("{key}: {refused:?}");
        };
        assert!(!failure.to_string().is_empty());
        assert_eq!(fs::read_to_string(&file).expect("file"), before);
    }

    // The new entry and its relation show up in the almanac.
    let almanac = load_almanac(root.clone()).expect("almanac");
    let mole = entry(&almanac.entries, EntryType::Place, "mole");
    assert_eq!(mole.relations.len(), 1);
    assert_eq!(mole.relations[0].direction, RelationDirection::Incoming);
    assert_eq!(mole.relations[0].name, "Merle Fanholt");

    // An existing file keeps what the form does not know.
    let place =
        EntryDocument::open(root.clone(), EntryType::Place, "mole.md".into()).expect("open");
    place.set_field("art".into(), text("Hafen")).expect("field");
    let mole_file = dir.path().join("almanach/orte/mole.md");
    assert_eq!(
        fs::read_to_string(&mole_file).expect("file"),
        "---\n# bleibt\nname: Mole\naliases: [Mole]\nart: Hafen\neigenes: 7\n---\nAm Wasser.\n"
    );
    // Prose and sections change only their place too.
    place
        .set_section("Verlauf".into(), "- ab 1488 | Art | Hafen".into())
        .expect("section");
    place
        .set_prose("Am Wasser, bei Flut darunter.".into())
        .expect("prose");
    let changed = fs::read_to_string(&mole_file).expect("file");
    assert!(
        changed.starts_with(
            "---\n# bleibt\nname: Mole\naliases: [Mole]\nart: Hafen\neigenes: 7\n---\n"
        ),
        "{changed}"
    );
    assert!(
        changed.contains("Am Wasser, bei Flut darunter.\n"),
        "{changed}"
    );
    assert!(
        changed.contains("## Verlauf\n\n- ab 1488 | Art | Hafen\n"),
        "{changed}"
    );
    place
        .set_section("Verlauf".into(), String::new())
        .expect("emptied section");
    assert_eq!(
        fs::read_to_string(&mole_file).expect("file"),
        "---\n# bleibt\nname: Mole\naliases: [Mole]\nart: Hafen\neigenes: 7\n---\n\nAm Wasser, bei Flut darunter.\n"
    );

    // A value of the wrong kind is an error of the core, no gap.
    fs::write(
        dir.path().join("almanach/figuren/falsch.md"),
        "---\nname: Falsch\nart: [a]\nberuf: \"\"\ngeburt: 1\n---\n",
    )
    .expect("entry");
    let almanac = load_almanac(root.clone()).expect("almanac");
    assert_eq!(
        entry(&almanac.entries, EntryType::Figure, "falsch").gaps,
        ["beruf"]
    );
}

#[test]
fn a_file_changed_from_outside_is_not_overwritten() {
    let dir = small_series();
    let root = path_string(dir.path());
    let file = dir.path().join("almanach/orte/mole.md");
    let place =
        EntryDocument::open(root.clone(), EntryType::Place, "mole.md".into()).expect("open");
    let outside = "---\nname: Mole\nart: Kai\n---\nVon außen.\n";
    fs::write(&file, outside).expect("outside");
    let refused = place.set_field("art".into(), text("Hafen"));
    assert_eq!(refused, Err(EntryFailure::ChangedOnDisk));
    assert!(!EntryFailure::ChangedOnDisk.to_string().is_empty());
    assert_eq!(fs::read_to_string(&file).expect("file"), outside);

    // Opened again, the change goes onto the version from outside.
    let again =
        EntryDocument::open(root.clone(), EntryType::Place, "mole.md".into()).expect("open");
    again.set_field("art".into(), text("Hafen")).expect("field");
    assert_eq!(
        fs::read_to_string(&file).expect("file"),
        "---\nname: Mole\naliases: [Mole]\nart: Hafen\n---\nVon außen.\n"
    );

    fs::remove_file(&file).expect("remove");
    assert!(matches!(
        again.set_field("art".into(), text("Mole")),
        Err(EntryFailure::ChangedOnDisk)
    ));
    assert!(!file.exists());
}

#[cfg(unix)]
#[test]
fn an_entry_swapped_for_a_link_is_not_saved_through_it() {
    let dir = small_series();
    let file = dir.path().join("almanach/orte/mole.md");
    let place = EntryDocument::open(path_string(dir.path()), EntryType::Place, "mole.md".into())
        .expect("open");
    // The target reads exactly like the entry, so only the link gives it away.
    let outside = tempfile::tempdir().expect("tempdir");
    let target = outside.path().join("privat.md");
    let before = fs::read(&file).expect("file");
    fs::write(&target, &before).expect("target");
    fs::remove_file(&file).expect("remove");
    std::os::unix::fs::symlink(&target, &file).expect("link");
    assert_eq!(
        place.set_field("art".into(), text("Hafen")),
        Err(EntryFailure::ChangedOnDisk)
    );
    // Opened again, as the form does then, the author learns the reason.
    let again = EntryDocument::open(path_string(dir.path()), EntryType::Place, "mole.md".into());
    assert_eq!(
        again.err().map(|e| e.to_string()).as_deref(),
        Some(
            "Die Datei konnte nicht gelesen werden: Die Datei ist eine Verknüpfung, Writer folgt ihr nicht."
        )
    );
    assert_eq!(fs::read(&target).expect("target"), before);
}

#[cfg(unix)]
#[test]
fn an_entry_that_cannot_be_created_gives_its_reason_once() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = small_series();
    let folder = dir.path().join("almanach/orte");
    let rights = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode));
    rights(0o555).expect("chmod");
    let made = EntryDocument::create(path_string(dir.path()), EntryType::Place, "Kai".into());
    rights(0o755).expect("chmod");
    let Err(refused) = made else {
        // The system lets this user write anywhere; nothing to test.
        return;
    };
    assert!(matches!(refused, EntryFailure::Write { .. }), "{refused:?}");
    let text = refused.to_string();
    assert_eq!(
        text.matches("konnte nicht gesichert werden").count(),
        1,
        "{text}"
    );
}

#[test]
fn only_a_plain_file_name_is_opened() {
    let dir = small_series();
    let root = path_string(dir.path());
    fs::write(dir.path().join("geheim.md"), "---\nname: Geheim\n---\n").expect("file");
    for name in [
        "../../geheim.md",
        "/etc/hosts",
        "..",
        "",
        "unter/mole.md",
        "unter\\mole.md",
        "mole",
        "mole.txt",
    ] {
        assert!(
            matches!(
                EntryDocument::open(root.clone(), EntryType::Place, name.into()),
                Err(EntryFailure::Read { .. })
            ),
            "{name}"
        );
    }
    #[cfg(unix)]
    {
        let link = dir.path().join("almanach/orte/link.md");
        std::os::unix::fs::symlink(dir.path().join("geheim.md"), &link).expect("link");
        assert!(matches!(
            EntryDocument::open(root.clone(), EntryType::Place, "link.md".into()),
            Err(EntryFailure::Read { .. })
        ));
        // A folder of a kind that is a link leads out of the series: nothing is opened.
        let outside = tempfile::tempdir().expect("tempdir");
        let target = outside.path().join("fremd.md");
        fs::write(&target, "---\nname: Fremd\n---\n").expect("file");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("almanach/gruppen"))
            .expect("link");
        assert!(matches!(
            EntryDocument::open(root.clone(), EntryType::Group, "fremd.md".into()),
            Err(EntryFailure::Read { .. })
        ));
        // A folder that is missing is none to open a file in.
        let missing = EntryDocument::open(root.clone(), EntryType::Item, "fehlt.md".into());
        assert_eq!(
            missing.err().map(|e| e.to_string()),
            Some(format!(
                "Die Datei konnte nicht gelesen werden: Der Ordner `{}` fehlt oder ist eine Verknüpfung, Writer ändert dort nichts.",
                dir.path().join("almanach/gegenstaende").display()
            ))
        );
    }
}

#[test]
fn the_history_comes_as_rows_and_a_row_goes_back_as_a_line() {
    let text = "Ein Satz.\n- ab 1488 bis 1490 | Beruf | Lotsin | Hafenbuch\r\n- 1490 Wärterin\n"
        .to_owned();
    let rows = history_rows(text);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].index, 1);
    assert_eq!(rows[0].reason, None);
    let parts = rows[0].parts.clone().expect("parts");
    assert_eq!(
        parts,
        EntryHistoryParts {
            kind: EntryHistoryKind::From,
            start: "1488".to_owned(),
            end: Some("1490".to_owned()),
            statement: "Beruf".to_owned(),
            value: "Lotsin".to_owned(),
            source: Some("Hafenbuch".to_owned()),
        }
    );
    assert_eq!(rows[1].index, 2);
    assert_eq!(rows[1].parts, None);
    assert_eq!(rows[1].text, "1490 Wärterin");
    assert!(rows[1].reason.is_some());

    assert_eq!(
        history_line(parts.clone()).as_deref(),
        Ok("- ab 1488 bis 1490 | Beruf | Lotsin | Hafenbuch")
    );
    let refused = history_line(EntryHistoryParts {
        value: "a | b".to_owned(),
        ..parts
    });
    assert!(
        matches!(refused, Err(HistoryLineFailure::Refused { message }) if message.starts_with("Wert darf"))
    );
}
