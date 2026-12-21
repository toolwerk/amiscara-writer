//! Creating almanac entries and saving changes to their files.

use std::fs;
use std::path::Path;

use writer_model::{
    EditError, EntryFile, EntryFileError, EntryKind, EntryStage, FieldValue, load_series,
};

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(path, text).expect("write");
}

/// Opens the entry at `path` below the series folder `root`.
fn open(root: &Path, kind: EntryKind, path: &Path) -> Result<EntryFile, EntryFileError> {
    let file = path.file_name().and_then(|n| n.to_str()).expect("name");
    assert_eq!(
        path.parent(),
        Some(root.join("almanach").join(kind.folder()).as_path())
    );
    EntryFile::open(root, kind, file)
}

#[test]
fn a_new_entry_is_a_draft_with_its_name() {
    let root = tempfile::tempdir().expect("dir");
    let file = EntryFile::create(root.path(), EntryKind::Item, "Formular A38").expect("create");
    let path = root.path().join("almanach/gegenstaende/formular-a38.md");
    assert_eq!(file.path(), path);
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        "---\nname: Formular A38\naliases: [Formular A38]\nstand: entwurf\n---\n"
    );
    let entry = file.entry().value.expect("entry");
    assert_eq!(
        (entry.id.as_str(), entry.name.as_str(), entry.stage),
        ("formular-a38", "Formular A38", Some(EntryStage::Draft))
    );

    let file =
        EntryFile::create(root.path(), EntryKind::Place, "Reichszinnstraße: Ost").expect("create");
    assert_eq!(
        fs::read_to_string(file.path()).expect("read"),
        "---\nname: \"Reichszinnstraße: Ost\"\naliases: [\"Reichszinnstraße: Ost\"]\nstand: entwurf\n---\n"
    );
    assert!(
        file.path()
            .ends_with("almanach/orte/reichszinnstrasse-ost.md")
    );

    assert_eq!(
        EntryFile::create(root.path(), EntryKind::Place, "???").err(),
        Some(EntryFileError::InvalidName)
    );
}

#[test]
fn an_existing_file_is_never_overwritten() {
    let root = tempfile::tempdir().expect("dir");
    write(
        root.path(),
        "almanach/orte/mole.MD",
        "---\nname: Alte Mole\n---\nText.\n",
    );
    let found = EntryFile::create(root.path(), EntryKind::Place, "Mole").err();
    assert!(
        matches!(&found, Some(EntryFileError::Exists(path)) if path.ends_with("mole.MD")),
        "{found:?}"
    );
    EntryFile::create(root.path(), EntryKind::Place, "MOLE").expect_err("exists");
    assert_eq!(
        fs::read_to_string(root.path().join("almanach/orte/mole.MD")).expect("read"),
        "---\nname: Alte Mole\n---\nText.\n"
    );
    // Another kind has its own folder.
    EntryFile::create(root.path(), EntryKind::Figure, "Mole").expect("create");
}

#[test]
fn changes_are_saved_at_once_and_keep_the_rest() {
    let root = tempfile::tempdir().expect("dir");
    let text = "---\nname: Merle\n# Notiz\nart: Robbenvolk # vorläufig\neigenes: x\n---\nOben.\n\n## Verlauf\nA.\n";
    write(root.path(), "almanach/figuren/merle.md", text);
    let path = root.path().join("almanach/figuren/merle.md");
    let file = open(root.path(), EntryKind::Figure, &path).expect("open");
    file.set_field("beruf", FieldValue::Text("Lotsin".into()))
        .expect("field");
    file.set_section("Aussehen", "Grau.").expect("section");
    file.set_prose("Unten.").expect("prose");
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        "---\nname: Merle\naliases: [Merle]\n# Notiz\nart: Robbenvolk # vorläufig\nberuf: Lotsin\neigenes: x\n---\n\nUnten.\n\n## Aussehen\n\nGrau.\n\n## Verlauf\nA.\n"
    );
    assert_eq!(
        file.set_field("name", FieldValue::Empty),
        Err(EntryFileError::Edit(EditError::NameRequired))
    );
}

/// An older entry gets `aliases` with its next change, not before; the field follows the
/// names and keeps what the author put there.
#[test]
fn aliases_come_with_a_change_and_follow_the_names() {
    let root = tempfile::tempdir().expect("dir");
    let text = "---\nname: Merle\nart: Robbe # vorläufig\n---\nText.\n";
    write(root.path(), "almanach/figuren/merle.md", text);
    write(
        root.path(),
        "almanach/figuren/finn.md",
        "---\nname: Finn\naliases: [Finno]\n---\n",
    );
    let read = |file: &EntryFile| fs::read_to_string(file.path()).expect("read");
    // Loading the series writes nothing.
    write(root.path(), "reihe.yml", "titel: Probe\n");
    let series = load_series(root.path()).expect("series");
    assert_eq!(series.entries.len(), 2);
    let merle = EntryFile::open(root.path(), EntryKind::Figure, "merle.md").expect("open");
    assert_eq!(read(&merle), text);
    merle
        .set_field("name", FieldValue::Text("Merle".into()))
        .expect("unchanged");
    assert_eq!(read(&merle), text);
    merle.set_prose("Neu.").expect("prose");
    assert_eq!(
        read(&merle),
        "---\nname: Merle\naliases: [Merle]\nart: Robbe # vorläufig\n---\n\nNeu.\n"
    );
    let finn = EntryFile::open(root.path(), EntryKind::Figure, "finn.md").expect("open");
    finn.set_field("aliase", FieldValue::List(vec!["Fi".into()]))
        .expect("aliase");
    assert_eq!(
        read(&finn),
        "---\nname: Finn\naliase: [Fi]\naliases: [Finn, Fi, Finno]\n---\n"
    );
    finn.set_field("name", FieldValue::Text("Finn Falke".into()))
        .expect("name");
    finn.set_field("aliase", FieldValue::Empty).expect("aliase");
    assert_eq!(
        read(&finn),
        "---\nname: Finn Falke\naliases: [Finn Falke, Finno]\n---\n"
    );
}

#[test]
fn line_endings_stay() {
    let root = tempfile::tempdir().expect("dir");
    write(
        root.path(),
        "almanach/lexikon/t.md",
        "---\r\nname: T\r\n---\r\nText.\r\n",
    );
    let path = root.path().join("almanach/lexikon/t.md");
    let file = open(root.path(), EntryKind::Term, &path).expect("open");
    file.set_field("modul", FieldValue::Text("M".into()))
        .expect("field");
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        "---\r\nname: T\r\naliases: [T]\r\nmodul: M\r\n---\r\nText.\r\n"
    );
}

#[test]
fn a_file_changed_from_outside_is_left_alone() {
    let root = tempfile::tempdir().expect("dir");
    write(
        root.path(),
        "almanach/orte/mole.md",
        "---\nname: Mole\n---\n",
    );
    let path = root.path().join("almanach/orte/mole.md");
    let file = open(root.path(), EntryKind::Place, &path).expect("open");
    fs::write(&path, "---\nname: Mole\nart: Steg\n---\n").expect("write");
    assert_eq!(
        file.set_field("art", FieldValue::Text("Kai".into())),
        Err(EntryFileError::ChangedOnDisk)
    );
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        "---\nname: Mole\nart: Steg\n---\n"
    );

    fs::remove_file(&path).expect("remove");
    assert_eq!(
        file.set_section("Verlauf", "A."),
        Err(EntryFileError::ChangedOnDisk)
    );
    assert!(!path.exists());

    // An unchanged value writes nothing, not even over the change.
    write(
        root.path(),
        "almanach/orte/hafen.md",
        "---\nname: Hafen\n---\n",
    );
    let path = root.path().join("almanach/orte/hafen.md");
    let file = open(root.path(), EntryKind::Place, &path).expect("open");
    fs::write(&path, "anders").expect("write");
    file.set_field("name", FieldValue::Text("Hafen".into()))
        .expect("unchanged");
    assert_eq!(fs::read_to_string(&path).expect("read"), "anders");
}

#[test]
fn large_files_are_refused() {
    let root = tempfile::tempdir().expect("dir");
    let size = usize::try_from(writer_model::MAX_MARKDOWN_BYTES).expect("size") + 1;
    write(root.path(), "almanach/orte/gross.md", &"x".repeat(size));
    let path = root.path().join("almanach/orte/gross.md");
    assert_eq!(
        open(root.path(), EntryKind::Place, &path).err(),
        Some(EntryFileError::TooLarge)
    );
}

#[test]
fn folders_in_another_case_or_as_links_are_refused() {
    let root = tempfile::tempdir().expect("dir");
    fs::create_dir_all(root.path().join("almanach/Orte")).expect("folder");
    let found = EntryFile::create(root.path(), EntryKind::Place, "Mole").err();
    assert!(
        matches!(&found, Some(EntryFileError::UnusualFolder(path)) if path.ends_with("Orte")),
        "{found:?}"
    );
    assert_eq!(
        fs::read_dir(root.path().join("almanach/Orte"))
            .expect("read")
            .count(),
        0
    );

    #[cfg(unix)]
    {
        let elsewhere = tempfile::tempdir().expect("dir");
        std::os::unix::fs::symlink(elsewhere.path(), root.path().join("almanach/figuren"))
            .expect("link");
        let found = EntryFile::create(root.path(), EntryKind::Figure, "Merle").err();
        assert!(
            matches!(found, Some(EntryFileError::UnusualFolder(_))),
            "{found:?}"
        );
        assert_eq!(fs::read_dir(elsewhere.path()).expect("read").count(), 0);
    }
}

#[cfg(unix)]
#[test]
fn a_linked_file_is_not_opened() {
    let root = tempfile::tempdir().expect("dir");
    let elsewhere = tempfile::tempdir().expect("dir");
    let target = elsewhere.path().join("fremd.md");
    fs::write(&target, "---\nname: Fremd\n---\n").expect("write");
    let link = root.path().join("almanach/orte/fremd.md");
    fs::create_dir_all(link.parent().expect("folder")).expect("folder");
    std::os::unix::fs::symlink(&target, &link).expect("link");
    assert_eq!(
        open(root.path(), EntryKind::Place, &link).err(),
        Some(EntryFileError::Read(
            "Die Datei ist eine Verknüpfung, Writer folgt ihr nicht.".into()
        ))
    );
}

#[cfg(unix)]
#[test]
fn a_file_with_a_second_name_is_not_opened() {
    let root = tempfile::tempdir().expect("dir");
    let path = root.path().join("almanach/figuren/merle.md");
    write(
        root.path(),
        "almanach/figuren/merle.md",
        "---\nname: Merle\n---\n",
    );
    let private = root.path().join("privat.txt");
    fs::write(&private, "---\nname: Geheim\n---\n").expect("write");
    // Swapped after the series was loaded.
    fs::remove_file(&path).expect("remove");
    fs::hard_link(&private, &path).expect("link");
    let found = open(root.path(), EntryKind::Figure, &path).err();
    assert!(
        matches!(&found, Some(EntryFileError::Read(reason)) if reason.contains("zweiten Namen")),
        "{found:?}"
    );
}

/// Another text under a second name counts as a change. The same text is saved, but as a
/// new file: the other name keeps its file as it was.
#[cfg(unix)]
#[test]
fn a_second_name_put_in_place_after_opening_never_changes_the_other_file() {
    let text = "---\nname: Mole\n---\n";
    for (private, saved) in [("---\nname: Geheim\n---\n", false), (text, true)] {
        let root = tempfile::tempdir().expect("dir");
        write(root.path(), "almanach/orte/mole.md", text);
        let file = EntryFile::open(root.path(), EntryKind::Place, "mole.md").expect("open");
        let other = root.path().join("privat.txt");
        fs::write(&other, private).expect("write");
        fs::remove_file(file.path()).expect("remove");
        fs::hard_link(&other, file.path()).expect("link");
        let found = file.set_field("art", FieldValue::Text("Kai".into()));
        if saved {
            assert_eq!(found, Ok(()));
            assert_eq!(
                fs::read_to_string(file.path()).expect("read"),
                "---\nname: Mole\naliases: [Mole]\nart: Kai\n---\n"
            );
        } else {
            assert_eq!(found, Err(EntryFileError::ChangedOnDisk));
        }
        assert_eq!(fs::read_to_string(&other).expect("read"), private);
    }
}

#[cfg(unix)]
#[test]
fn an_entry_in_a_linked_folder_is_not_opened() {
    let elsewhere = tempfile::tempdir().expect("dir");
    write(elsewhere.path(), "orte/mole.md", "---\nname: Fremd\n---\n");
    for (link, target) in [("almanach", ""), ("almanach/orte", "orte")] {
        let root = tempfile::tempdir().expect("dir");
        let link = root.path().join(link);
        fs::create_dir_all(link.parent().expect("folder")).expect("folder");
        std::os::unix::fs::symlink(elsewhere.path().join(target), &link).expect("link");
        let found = EntryFile::open(root.path(), EntryKind::Place, "mole.md").err();
        assert!(
            matches!(&found, Some(EntryFileError::Read(reason))
                if reason.contains(&format!("`{}` fehlt oder ist eine Verknüpfung", link.display()))),
            "{found:?}"
        );
    }
}

/// Without the series folder or the file (e.g. moved away after loading) the reason is a
/// German sentence, not the text of the system.
#[test]
fn a_missing_folder_or_file_is_named() {
    let root = tempfile::tempdir().expect("dir");
    let gone = root.path().join("weg");
    assert_eq!(
        EntryFile::open(&gone, EntryKind::Place, "mole.md").err(),
        Some(EntryFileError::Read(format!(
            "Der Ordner `{}` fehlt oder ist eine Verknüpfung, Writer ändert dort nichts.",
            gone.display()
        )))
    );
    fs::create_dir_all(root.path().join("almanach/orte")).expect("folder");
    assert_eq!(
        EntryFile::open(root.path(), EntryKind::Place, "mole.md").err(),
        Some(EntryFileError::Read("Die Datei gibt es nicht mehr.".into()))
    );
}

/// Neither an opened nor a new entry is saved into a folder put in place of its own.
#[cfg(unix)]
#[test]
fn a_folder_swapped_after_opening_is_not_written() {
    let text = "---\nname: Mole\naliases: [Mole]\nstand: entwurf\n---\n";
    for new in [false, true] {
        for swapped in ["almanach", "almanach/orte"] {
            let root = tempfile::tempdir().expect("dir");
            let file = if new {
                EntryFile::create(root.path(), EntryKind::Place, "Mole").expect("create")
            } else {
                write(root.path(), "almanach/orte/mole.md", text);
                EntryFile::open(root.path(), EntryKind::Place, "mole.md").expect("open")
            };
            // A copy that reads the same, so only the folder gives it away.
            let elsewhere = tempfile::tempdir().expect("dir");
            write(elsewhere.path(), "almanach/orte/mole.md", text);
            let folder = root.path().join(swapped);
            let aside = root.path().join("beiseite");
            fs::rename(&folder, &aside).expect("rename");
            std::os::unix::fs::symlink(elsewhere.path().join(swapped), &folder).expect("link");
            assert_eq!(
                file.set_field("art", FieldValue::Text("Kai".into())),
                Err(EntryFileError::ChangedOnDisk),
                "{swapped}, new: {new}"
            );
            let below = Path::new("almanach/orte/mole.md")
                .strip_prefix(swapped)
                .expect("below");
            for path in [
                elsewhere.path().join("almanach/orte/mole.md"),
                aside.join(below),
            ] {
                assert_eq!(fs::read_to_string(path).expect("read"), text);
            }
        }
    }
}

#[test]
fn encodings_stay() {
    let root = tempfile::tempdir().expect("dir");
    let folder = root.path().join("almanach/orte");
    fs::create_dir_all(&folder).expect("folder");

    // windows-1252: `ü` is 0xFC, `ö` 0xF6, `ß` 0xDF.
    let path = folder.join("muehle.md");
    let latin: &[u8] = b"---\nname: M\xfchle am Gr\xfcnbach\nart: Wasserm\xfchle\n---\nDie M\xfchle steht am \xf6stlichen Ufer, gro\xdf und alt, \xfcber dem Bach.\n";
    fs::write(&path, latin).expect("write");
    let file = open(root.path(), EntryKind::Place, &path).expect("open");
    file.set_field("art", FieldValue::Text("Ölmühle".into()))
        .expect("field");
    let mut expected = latin.to_vec();
    let at = expected.windows(4).position(|w| w == b"art:").expect("art");
    let end = at
        + expected[at..]
            .iter()
            .position(|&b| b == b'\n')
            .expect("end");
    expected.splice(
        at..end,
        b"aliases: [M\xfchle am Gr\xfcnbach]\nart: \xd6lm\xfchle"
            .iter()
            .copied(),
    );
    assert_eq!(fs::read(&path).expect("read"), expected);

    // A character missing in the encoding is not written, the file stays.
    let before = fs::read(&path).expect("read");
    let found = file.set_field("art", FieldValue::Text("Mühle \u{2192} Kai".into()));
    assert!(matches!(found, Err(EntryFileError::Write(_))), "{found:?}");
    assert_eq!(fs::read(&path).expect("read"), before);

    // Nor does a name written as an escape keep the change from being saved.
    let path = folder.join("escape.md");
    let latin: &[u8] =
        b"---\nname: M\xfchle\naliase: [\"\\u4e2d\"]\n---\nAm \xf6stlichen Ufer, gro\xdf.\n";
    fs::write(&path, latin).expect("write");
    let file = EntryFile::open(root.path(), EntryKind::Place, "escape.md").expect("open");
    file.set_field("art", FieldValue::Text("Mole".into()))
        .expect("field");
    assert_eq!(
        fs::read(&path).expect("read"),
        b"---\nname: M\xfchle\naliase: [\"\\u4e2d\"]\nart: Mole\n---\nAm \xf6stlichen Ufer, gro\xdf.\n"
    );

    // UTF-8 with a byte order mark keeps it.
    let path = folder.join("kai.md");
    fs::write(&path, b"\xef\xbb\xbf---\nname: Kai\n---\n").expect("write");
    let file = open(root.path(), EntryKind::Place, &path).expect("open");
    file.set_field("art", FieldValue::Text("Anleger".into()))
        .expect("field");
    assert_eq!(
        fs::read(&path).expect("read"),
        b"\xef\xbb\xbf---\nname: Kai\naliases: [Kai]\nart: Anleger\n---\n"
    );
}

#[test]
fn mixed_line_endings_become_the_most_frequent_one() {
    let root = tempfile::tempdir().expect("dir");
    write(
        root.path(),
        "almanach/lexikon/t.md",
        "---\r\nname: T\r\n---\nText.\r\n",
    );
    let path = root.path().join("almanach/lexikon/t.md");
    let file = open(root.path(), EntryKind::Term, &path).expect("open");
    file.set_field("modul", FieldValue::Text("M".into()))
        .expect("field");
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        "---\r\nname: T\r\naliases: [T]\r\nmodul: M\r\n---\r\nText.\r\n"
    );
}
