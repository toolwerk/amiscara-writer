//! Snapshots of a series folder: what they hold, how they are listed and compared.

use std::fs;
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime};
use tempfile::TempDir;
use writer_versions::{
    BACKUP_NAME, ChangeKind, DiffLine, LineKind, Scope, Side, VERSIONS, VersionError, compare,
    create, delete, diff, diff_text, list, restore,
};

fn at(hour: u32, minute: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 12)
        .and_then(|d| d.and_hms_opt(hour, minute, 0))
        .expect("date")
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("write");
}

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).expect("read")
}

/// Every file below `folder`, relative, with `/`, sorted.
fn files(folder: &Path) -> Vec<String> {
    fn walk(base: &Path, folder: &Path, found: &mut Vec<String>) {
        for item in fs::read_dir(folder).expect("list") {
            let path = item.expect("item").path();
            if path.is_dir() {
                walk(base, &path, found);
            } else {
                let relative = path.strip_prefix(base).expect("inside");
                found.push(
                    relative
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, folder, &mut found);
    found.sort();
    found
}

/// A series with two books, an almanac and things a snapshot does not take.
fn series() -> TempDir {
    let dir = TempDir::new().expect("temp");
    let root = dir.path();
    write(root, "reihe.yml", "titel: Probe\n");
    write(root, "baende/01-eins/band.yml", "band: 1\ntitel: Eins\n");
    write(
        root,
        "baende/01-eins/manuskript/01-anfang.md",
        "Erster Absatz.\r\n\r\nZweiter Absatz.\r\n",
    );
    write(root, "baende/01-eins/manuskript/02-mitte.md", "Mitte.\n");
    write(root, "baende/01-eins/manuskript/bild.png", "kein Text");
    write(root, "baende/01-eins/manuskript/.verborgen.md", "verborgen");
    write(root, "baende/01-eins/werkstatt/notiz.md", "Notiz");
    write(root, "baende/02-zwei/band.yml", "band: 2\ntitel: Zwei\n");
    write(root, "baende/02-zwei/manuskript/01-start.md", "Start.\n");
    write(root, "almanach/figuren/merle.md", "---\nname: Merle\n---\n");
    write(root, "almanach/zeit/kalender.md", "---\nmonate: []\n---\n");
    write(root, "almanach/figuren/portrait.jpg", "Bild");
    write(root, "ausgabe/vorlage.md", "Vorlage");
    dir
}

fn chapter(book: &str, file: &str) -> Scope {
    Scope::Chapter {
        book: book.into(),
        file: file.into(),
    }
}

fn book(book: &str) -> Scope {
    Scope::Book { book: book.into() }
}

#[test]
fn a_chapter_snapshot_holds_the_chapter_unchanged() {
    let dir = series();
    let root = dir.path();
    let snapshot =
        create(root, &chapter("01-eins", "01-anfang.md"), None, at(14, 30)).expect("create");
    assert_eq!(snapshot.id, "2026-12-12-143000");
    assert_eq!(snapshot.name, None);
    assert_eq!(snapshot.files, 1);
    let folder = root.join(VERSIONS).join(&snapshot.id);
    assert_eq!(
        files(&folder),
        ["baende/01-eins/manuskript/01-anfang.md", "fassung.yml"]
    );
    assert_eq!(
        fs::read(folder.join("baende/01-eins/manuskript/01-anfang.md")).expect("copy"),
        fs::read(root.join("baende/01-eins/manuskript/01-anfang.md")).expect("original")
    );
}

#[test]
fn a_book_snapshot_holds_band_yml_and_the_chapters() {
    let dir = series();
    let root = dir.path();
    let snapshot =
        create(root, &book("01-eins"), Some(" Rohfassung "), at(14, 30)).expect("create");
    assert_eq!(snapshot.id, "2026-12-12-143000-rohfassung");
    assert_eq!(snapshot.name.as_deref(), Some("Rohfassung"));
    assert_eq!(
        files(&root.join(VERSIONS).join(&snapshot.id)),
        [
            "baende/01-eins/band.yml",
            "baende/01-eins/manuskript/01-anfang.md",
            "baende/01-eins/manuskript/02-mitte.md",
            "fassung.yml"
        ]
    );
}

#[test]
fn a_series_snapshot_holds_books_and_the_texts_of_the_almanac() {
    let dir = series();
    let root = dir.path();
    // An older snapshot is no part of a newer one.
    create(root, &Scope::Series, None, at(9, 0)).expect("first");
    let snapshot = create(root, &Scope::Series, Some("Lektorat"), at(14, 30)).expect("create");
    assert_eq!(snapshot.files, 8);
    assert_eq!(
        files(&root.join(VERSIONS).join(&snapshot.id)),
        [
            "almanach/figuren/merle.md",
            "almanach/zeit/kalender.md",
            "baende/01-eins/band.yml",
            "baende/01-eins/manuskript/01-anfang.md",
            "baende/01-eins/manuskript/02-mitte.md",
            "baende/02-zwei/band.yml",
            "baende/02-zwei/manuskript/01-start.md",
            "fassung.yml",
            "reihe.yml"
        ]
    );
}

#[test]
fn snapshots_at_the_same_second_get_a_number_and_nothing_is_overwritten() {
    let dir = series();
    let root = dir.path();
    let scope = chapter("01-eins", "02-mitte.md");
    let first = create(root, &scope, None, at(14, 30)).expect("first");
    write(
        root,
        "baende/01-eins/manuskript/02-mitte.md",
        "Neue Mitte.\n",
    );
    let second = create(root, &scope, None, at(14, 30)).expect("second");
    assert_eq!(second.id, "2026-12-12-143000-2");
    let copy = |id: &str| {
        read(
            &root.join(VERSIONS).join(id),
            "baende/01-eins/manuskript/02-mitte.md",
        )
    };
    assert_eq!(copy(&first.id), "Mitte.\n");
    assert_eq!(copy(&second.id), "Neue Mitte.\n");
}

#[test]
fn what_cannot_be_a_snapshot_is_refused_and_leaves_nothing() {
    let dir = series();
    let root = dir.path();
    for (scope, name) in [
        (chapter("01-eins", "fehlt.md"), None),
        (book("fehlt"), None),
        (chapter("..", "x.md"), None),
        (chapter("01-eins", "../band.yml"), None),
        (book("01-eins/manuskript"), None),
        (Scope::Series, Some("zwei\nZeilen")),
    ] {
        let result = create(root, &scope, name, at(14, 30));
        assert!(
            matches!(result, Err(VersionError::Invalid(_))),
            "{scope:?}: {result:?}"
        );
    }
    assert!(!root.join(VERSIONS).exists() || files(&root.join(VERSIONS)).is_empty());
    assert_eq!(list(root), Ok(Vec::new()));
}

#[cfg(unix)]
#[test]
fn links_are_neither_followed_nor_copied() {
    use std::os::unix::fs::symlink;
    let dir = series();
    let root = dir.path();
    let outside = TempDir::new().expect("outside");
    write(outside.path(), "geheim.md", "geheim");
    symlink(
        outside.path().join("geheim.md"),
        root.join("baende/01-eins/manuskript/03-link.md"),
    )
    .expect("link");
    symlink(outside.path(), root.join("almanach/orte")).expect("link");
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    let copied = files(&root.join(VERSIONS).join(&snapshot.id));
    assert!(
        copied
            .iter()
            .all(|f| !f.contains("link") && !f.contains("orte")),
        "{copied:?}"
    );
    assert!(matches!(
        create(root, &chapter("01-eins", "03-link.md"), None, at(14, 31)),
        Err(VersionError::Invalid(_))
    ));

    // `fassungen` itself as a link: nothing is written through it or read from it.
    let other = series();
    symlink(outside.path(), other.path().join(VERSIONS)).expect("link");
    assert!(matches!(
        create(other.path(), &Scope::Series, None, at(14, 30)),
        Err(VersionError::Invalid(_))
    ));
    assert!(matches!(list(other.path()), Err(VersionError::Invalid(_))));
    assert_eq!(files(outside.path()), ["geheim.md"]);
}

#[test]
fn the_list_is_newest_first_and_passes_over_other_folders() {
    let dir = series();
    let root = dir.path();
    assert_eq!(list(root), Ok(Vec::new()));
    let old = create(root, &Scope::Series, Some("Rohfassung"), at(9, 0)).expect("old");
    let new = create(root, &chapter("01-eins", "01-anfang.md"), None, at(14, 30)).expect("new");
    write(root, "fassungen/eigener-ordner/notiz.md", "von Hand");
    write(root, "fassungen/kaputt/fassung.yml", "umfang: welt\n");
    write(
        root,
        "fassungen/.neu-halb/fassung.yml",
        "umfang: reihe\nerstellt: \"2026-12-12T15:00:00\"\n",
    );
    write(root, "fassungen/lies-mich.md", "Datei statt Ordner");
    assert_eq!(list(root), Ok(vec![new, old]));
}

#[test]
fn comparing_with_the_current_state_names_what_changed() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(9, 0)).expect("create");
    let side = Side::Snapshot(snapshot.id);

    let same = compare(root, &side, &Side::Current).expect("compare");
    assert_eq!(same.scope, book("01-eins"));
    assert!(same.changes.is_empty());
    assert_eq!(same.unchanged, 3);

    write(
        root,
        "baende/01-eins/manuskript/01-anfang.md",
        "Erster Absatz.\r\n\r\nZweiter, neuer Absatz.\r\n",
    );
    fs::remove_file(root.join("baende/01-eins/manuskript/02-mitte.md")).expect("remove");
    write(root, "baende/01-eins/manuskript/03-ende.md", "Ende.\n");
    // Outside the scope of the snapshot.
    write(
        root,
        "baende/02-zwei/manuskript/01-start.md",
        "Anderer Start.\n",
    );

    let comparison = compare(root, &side, &Side::Current).expect("compare");
    let found: Vec<_> = comparison
        .changes
        .iter()
        .map(|c| (c.path.as_str(), c.kind))
        .collect();
    assert_eq!(
        found,
        [
            (
                "baende/01-eins/manuskript/01-anfang.md",
                ChangeKind::Changed
            ),
            ("baende/01-eins/manuskript/02-mitte.md", ChangeKind::Removed),
            ("baende/01-eins/manuskript/03-ende.md", ChangeKind::Added),
        ]
    );
    assert_eq!(comparison.unchanged, 1);

    // The other way round, added and removed swap.
    let back = compare(root, &Side::Current, &side).expect("compare");
    assert_eq!(back.changes[1].kind, ChangeKind::Added);
    assert_eq!(back.changes[2].kind, ChangeKind::Removed);
}

#[test]
fn two_snapshots_are_compared_within_the_scope_they_share() {
    let dir = series();
    let root = dir.path();
    let whole = create(root, &Scope::Series, Some("Rohfassung"), at(9, 0)).expect("whole");
    write(
        root,
        "baende/01-eins/manuskript/01-anfang.md",
        "Ganz neu.\n",
    );
    write(
        root,
        "baende/01-eins/manuskript/02-mitte.md",
        "Neue Mitte.\n",
    );
    let one = create(root, &chapter("01-eins", "01-anfang.md"), None, at(10, 0)).expect("one");
    let other = create(root, &book("02-zwei"), None, at(11, 0)).expect("other");

    let comparison = compare(
        root,
        &Side::Snapshot(whole.id.clone()),
        &Side::Snapshot(one.id.clone()),
    )
    .expect("compare");
    assert_eq!(comparison.scope, chapter("01-eins", "01-anfang.md"));
    assert_eq!(comparison.changes.len(), 1);
    assert_eq!(comparison.changes[0].kind, ChangeKind::Changed);
    assert_eq!(comparison.unchanged, 0);

    assert!(matches!(
        compare(root, &Side::Snapshot(one.id), &Side::Snapshot(other.id)),
        Err(VersionError::Invalid(_))
    ));
    assert!(matches!(
        compare(root, &Side::Current, &Side::Current),
        Err(VersionError::Invalid(_))
    ));
    for id in ["gibt-es-nicht", "..", "a/b", ""] {
        assert_eq!(
            compare(root, &Side::Snapshot(id.into()), &Side::Current),
            Err(VersionError::Missing(id.into()))
        );
    }
    drop(whole);
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_to_a_file_is_not_followed() {
    use std::os::unix::fs::symlink;
    // Another series the author keeps, with a book of the same name.
    let outside = series();
    write(
        outside.path(),
        "baende/01-eins/manuskript/01-anfang.md",
        "Fremder Text.\n",
    );

    // The book folder of the series is a link: no scope reads through it.
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(9, 0)).expect("create");
    fs::remove_dir_all(root.join("baende/01-eins")).expect("remove");
    symlink(
        outside.path().join("baende/01-eins"),
        root.join("baende/01-eins"),
    )
    .expect("link");
    for scope in [chapter("01-eins", "01-anfang.md"), book("01-eins")] {
        let result = create(root, &scope, None, at(10, 0));
        assert!(
            matches!(result, Err(VersionError::Invalid(_))),
            "{scope:?}: {result:?}"
        );
    }
    let whole = create(root, &Scope::Series, None, at(11, 0)).expect("series");
    assert!(
        files(&root.join(VERSIONS).join(&whole.id))
            .iter()
            .all(|f| !f.contains("01-eins")),
        "the linked book was copied"
    );
    let comparison =
        compare(root, &Side::Snapshot(snapshot.id.clone()), &Side::Current).expect("compare");
    assert!(
        comparison
            .changes
            .iter()
            .all(|c| c.kind == ChangeKind::Removed),
        "{comparison:?}"
    );

    // A folder inside a snapshot is a link: comparing and diffing do not read through it.
    let dir = series();
    let root = dir.path();
    let made = create(root, &chapter("01-eins", "01-anfang.md"), None, at(9, 0)).expect("create");
    let inside = root.join(VERSIONS).join(&made.id).join("baende/01-eins");
    fs::remove_dir_all(&inside).expect("remove");
    symlink(outside.path().join("baende/01-eins"), &inside).expect("link");
    let side = Side::Snapshot(made.id);
    let comparison = compare(root, &side, &Side::Current).expect("compare");
    assert_eq!(comparison.changes.len(), 1);
    assert_eq!(comparison.changes[0].kind, ChangeKind::Added);
    let lines = diff(
        root,
        &side,
        &Side::Current,
        "baende/01-eins/manuskript/01-anfang.md",
    )
    .expect("diff");
    assert!(
        kinds(&lines).iter().all(|l| l.starts_with('+')),
        "{lines:?}"
    );

    // `baende` itself as a link, in the series and in a snapshot.
    let dir = series();
    let root = dir.path();
    fs::remove_dir_all(root.join("baende")).expect("remove");
    symlink(outside.path().join("baende"), root.join("baende")).expect("link");
    assert!(matches!(
        create(root, &chapter("01-eins", "01-anfang.md"), None, at(9, 0)),
        Err(VersionError::Invalid(_))
    ));
    assert!(matches!(
        create(root, &book("01-eins"), None, at(9, 0)),
        Err(VersionError::Invalid(_))
    ));
}

#[test]
fn a_change_of_line_endings_only_is_said_so() {
    let dir = series();
    let root = dir.path();
    let file = "baende/01-eins/manuskript/01-anfang.md";
    let snapshot =
        create(root, &chapter("01-eins", "01-anfang.md"), None, at(9, 0)).expect("create");
    let side = Side::Snapshot(snapshot.id);
    for text in [
        "Erster Absatz.\n\nZweiter Absatz.\n",
        "Erster Absatz.\r\n\r\nZweiter Absatz.",
    ] {
        write(root, file, text);
        assert_eq!(
            compare(root, &side, &Side::Current)
                .expect("compare")
                .changes
                .len(),
            1
        );
        assert_eq!(
            kinds(&diff(root, &side, &Side::Current, file).expect("diff")),
            ["nur Zeilenenden"]
        );
    }
}

#[test]
fn a_change_beside_new_line_endings_still_shows() {
    let dir = series();
    let root = dir.path();
    let file = "baende/01-eins/manuskript/01-anfang.md";
    let snapshot =
        create(root, &chapter("01-eins", "01-anfang.md"), None, at(9, 0)).expect("create");
    write(root, file, "Erster Absatz.\n\nZweiter, neuer Absatz.\n");
    let lines = diff(root, &Side::Snapshot(snapshot.id), &Side::Current, file).expect("diff");
    assert_eq!(
        kinds(&lines),
        [
            "… 1",
            " ",
            "-[Zweiter] Absatz.",
            "+[Zweiter, neuer] Absatz."
        ]
    );
}

#[test]
fn a_chapter_with_a_backslash_in_its_name_is_a_chapter_like_any_other() {
    if cfg!(windows) {
        return;
    }
    let dir = series();
    let root = dir.path();
    let file = "baende/01-eins/manuskript/a\\b.md";
    write(root, file, "Alt.\n");
    let snapshot = create(root, &chapter("01-eins", "a\\b.md"), None, at(9, 0)).expect("create");
    write(root, file, "Neu.\n");
    let side = Side::Snapshot(snapshot.id);
    let comparison = compare(root, &side, &Side::Current).expect("compare");
    assert_eq!(comparison.changes[0].path, file);
    assert_eq!(
        kinds(&diff(root, &side, &Side::Current, file).expect("diff")).len(),
        2
    );
}

#[test]
fn a_hostile_version_file_is_never_unfolded() {
    let dir = series();
    let root = dir.path();
    let mut nested = String::from("umfang: reihe\nerstellt: \"2026-12-12T14:30:00\"\ntief: ");
    nested.push_str(&"[".repeat(20_000));
    write(root, "fassungen/tief/fassung.yml", &nested);
    let mut aliases = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x]\n");
    for n in 1..40 {
        let before = n - 1;
        aliases.push_str(&format!(
            "a{n}: &a{n} [*a{before}, *a{before}, *a{before}, *a{before}, *a{before}]\n"
        ));
    }
    aliases.push_str("umfang: reihe\nerstellt: \"2026-12-12T14:30:00\"\n");
    write(root, "fassungen/verweise/fassung.yml", &aliases);
    write(root, "fassungen/gross/fassung.yml", &"# x\n".repeat(20_000));
    // Nothing in them is followed or unfolded: they read as plain values at once, and
    // the file above the size limit is not read at all.
    let found: Vec<String> = list(root)
        .expect("list")
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(found, ["verweise", "tief"]);
    let comparison =
        compare(root, &Side::Snapshot("verweise".into()), &Side::Current).expect("compare");
    assert_eq!(comparison.unchanged, 0);
    assert_eq!(
        compare(root, &Side::Snapshot("gross".into()), &Side::Current),
        Err(VersionError::Missing("gross".into()))
    );
}

#[test]
fn files_of_any_size_are_compared_and_a_long_diff_is_cut() {
    let dir = series();
    let root = dir.path();
    let large = "Zeile\n".repeat(200_000);
    write(root, "baende/01-eins/manuskript/02-mitte.md", &large);
    let snapshot = create(root, &book("01-eins"), None, at(9, 0)).expect("create");
    let side = Side::Snapshot(snapshot.id);
    assert!(
        compare(root, &side, &Side::Current)
            .expect("same")
            .changes
            .is_empty()
    );
    // Same length, one byte differs near the end.
    let mut changed = large.clone().into_bytes();
    let last = changed.len() - 3;
    changed[last] = b'X';
    fs::write(root.join("baende/01-eins/manuskript/02-mitte.md"), &changed).expect("write");
    let comparison = compare(root, &side, &Side::Current).expect("changed");
    assert_eq!(comparison.changes.len(), 1);
    assert_eq!(comparison.changes[0].kind, ChangeKind::Changed);

    let old: String = (0..4000).map(|n| format!("alt {n}\n")).collect();
    let new: String = (0..4000).map(|n| format!("neu {n}\n")).collect();
    let lines = diff_text(&old, &new);
    assert_eq!(lines.len(), writer_versions::MAX_DIFF_LINES + 1);
    assert_eq!(lines.last(), Some(&DiffLine::Truncated));
}

fn kinds(lines: &[DiffLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            DiffLine::Gap { lines } => format!("… {lines}"),
            DiffLine::Truncated => "gekürzt".to_owned(),
            DiffLine::LineEndingsOnly => "nur Zeilenenden".to_owned(),
            DiffLine::Line { kind, parts } => {
                let sign = match kind {
                    LineKind::Same => ' ',
                    LineKind::Removed => '-',
                    LineKind::Added => '+',
                };
                let text: String = parts
                    .iter()
                    .map(|p| {
                        if p.emphasized {
                            format!("[{}]", p.text)
                        } else {
                            p.text.clone()
                        }
                    })
                    .collect();
                format!("{sign}{text}")
            }
        })
        .collect()
}

#[test]
fn a_diff_shows_changed_lines_with_what_changed_within_them() {
    let old = "eins\nzwei\ndrei\nDer alte Absatz bleibt fast gleich.\nfünf\nsechs\nsieben\n";
    let new = "eins\nzwei\ndrei\nDer neue Absatz bleibt fast gleich.\nfünf\nsechs\nsieben\n";
    assert_eq!(
        kinds(&diff_text(old, new)),
        [
            "… 2",
            " drei",
            "-Der [alte] Absatz bleibt fast gleich.",
            "+Der [neue] Absatz bleibt fast gleich.",
            " fünf",
            "… 2"
        ]
    );
    assert_eq!(kinds(&diff_text(old, old)), ["… 7"]);
    assert_eq!(kinds(&diff_text("", "neu\n")), ["+neu"]);
    assert_eq!(kinds(&diff_text("alt\n", "")), ["-alt"]);
    assert!(diff_text("", "").is_empty());
}

#[test]
fn the_diff_of_a_file_reads_both_sides() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(9, 0)).expect("create");
    let side = Side::Snapshot(snapshot.id);
    write(
        root,
        "baende/01-eins/manuskript/02-mitte.md",
        "Neue Mitte.\n",
    );
    write(root, "baende/01-eins/manuskript/03-ende.md", "Ende.\n");
    fs::remove_file(root.join("baende/01-eins/manuskript/01-anfang.md")).expect("remove");

    let changed = diff(
        root,
        &side,
        &Side::Current,
        "baende/01-eins/manuskript/02-mitte.md",
    )
    .expect("diff");
    assert_eq!(kinds(&changed), ["-Mitte.", "+[Neue ]Mitte."]);
    let added = diff(
        root,
        &side,
        &Side::Current,
        "baende/01-eins/manuskript/03-ende.md",
    )
    .expect("diff");
    assert_eq!(kinds(&added), ["+Ende."]);
    let removed = diff(
        root,
        &side,
        &Side::Current,
        "baende/01-eins/manuskript/01-anfang.md",
    )
    .expect("diff");
    assert_eq!(
        kinds(&removed),
        ["-Erster Absatz.", "-", "-Zweiter Absatz."]
    );

    for path in [
        "",
        "reihe.yml",
        "baende/02-zwei/manuskript/01-start.md",
        "baende/01-eins/manuskript/../band.yml",
        "/etc/passwd",
        "baende/01-eins/werkstatt/notiz.md",
        "fassung.yml",
    ] {
        let result = diff(root, &side, &Side::Current, path);
        assert!(
            matches!(result, Err(VersionError::Invalid(_))),
            "{path}: {result:?}"
        );
    }

    fs::write(
        root.join("baende/01-eins/manuskript/02-mitte.md"),
        [0xff, 0xfe, 0x00],
    )
    .expect("write");
    assert!(matches!(
        diff(
            root,
            &side,
            &Side::Current,
            "baende/01-eins/manuskript/02-mitte.md"
        ),
        Err(VersionError::Invalid(_))
    ));
}

#[test]
fn loading_the_series_is_untouched_by_snapshots() {
    let source = writer_model::testdaten::reihe_pfad();
    let dir = TempDir::new().expect("temp");
    let root = dir.path().join("reich");
    copy_folder(&source, &root);

    let before = writer_model::load_series(&root).expect("before");
    let snapshot = create(&root, &Scope::Series, Some("Rohfassung"), at(14, 30)).expect("create");
    assert!(snapshot.files > 6);
    let after = writer_model::load_series(&root).expect("after");

    let shape = |folder: &writer_model::SeriesFolder| {
        (
            folder
                .books
                .iter()
                .map(|b| {
                    (
                        b.folder.clone(),
                        b.chapters
                            .iter()
                            .map(|c| c.file.clone())
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>(),
            folder.entries.len(),
            folder
                .messages
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(shape(&before), shape(&after));

    let comparison = compare(&root, &Side::Snapshot(snapshot.id), &Side::Current).expect("compare");
    assert!(comparison.changes.is_empty());
    assert_eq!(comparison.unchanged, snapshot.files);
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("folder");
    for item in fs::read_dir(from).expect("list") {
        let item = item.expect("item");
        let target = to.join(item.file_name());
        if item.path().is_dir() {
            copy_folder(&item.path(), &target);
        } else {
            fs::copy(item.path(), target).expect("copy");
        }
    }
}

const FIRST: &str = "baende/01-eins/manuskript/01-anfang.md";
const SECOND: &str = "baende/01-eins/manuskript/02-mitte.md";

/// Every file of the series outside `fassungen/`, with its content.
fn state(root: &Path) -> Vec<(String, String)> {
    files(root)
        .into_iter()
        .filter(|f| !f.starts_with(VERSIONS))
        .map(|f| {
            let text =
                String::from_utf8_lossy(&fs::read(root.join(&f)).expect("read")).into_owned();
            (f, text)
        })
        .collect()
}

#[test]
fn restoring_a_file_writes_it_back_and_holds_the_state_before() {
    let dir = series();
    let root = dir.path();
    let original = read(root, FIRST);
    let snapshot = create(root, &book("01-eins"), Some("Rohfassung"), at(14, 30)).expect("create");
    write(root, FIRST, "Neuer Text.\n");
    write(root, SECOND, "Neue Mitte.\n");

    let done = restore(root, &snapshot.id, Some(FIRST), at(15, 0)).expect("restore");
    assert_eq!((done.restored, done.left), (1, 0));
    assert_eq!(read(root, FIRST), original);
    // Only the one file: the other keeps what the author wrote since.
    assert_eq!(read(root, SECOND), "Neue Mitte.\n");

    // The state before is a snapshot of the chapter alone, and it is in the list.
    let backup = done.backup.expect("backup");
    assert_eq!(backup.name.as_deref(), Some(BACKUP_NAME));
    assert_eq!(backup.scope, chapter("01-eins", "01-anfang.md"));
    let backup_folder = root.join(VERSIONS).join(&backup.id);
    assert_eq!(read(&backup_folder, FIRST), "Neuer Text.\n");
    assert_eq!(files(&backup_folder), [FIRST, "fassung.yml"]);
    assert_eq!(list(root).expect("list").len(), 2);
    // Nothing of the writing is left beside the file.
    assert!(
        files(root).iter().all(|f| !f.contains("wiederherstellen")),
        "{:?}",
        files(root)
    );
    // The snapshot itself is unchanged and can be restored again.
    assert_eq!(
        read(&root.join(VERSIONS).join(&snapshot.id), FIRST),
        original
    );
}

#[test]
fn restoring_a_whole_scope_writes_every_file_back_and_removes_none() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    let before = state(root);
    write(root, FIRST, "Neuer Text.\n");
    fs::remove_file(root.join(SECOND)).expect("remove");
    write(root, "baende/01-eins/band.yml", "band: 1\ntitel: Anders\n");
    write(
        root,
        "baende/01-eins/manuskript/03-neu.md",
        "Seitdem neu.\n",
    );
    write(
        root,
        "baende/02-zwei/manuskript/01-start.md",
        "Anderer Band.\n",
    );

    let done = restore(root, &snapshot.id, None, at(15, 0)).expect("restore");
    assert_eq!((done.restored, done.left), (3, 1));
    let backup = done.backup.expect("backup");
    assert_eq!(backup.scope, book("01-eins"));
    let backup_folder = root.join(VERSIONS).join(&backup.id);
    assert_eq!(read(&backup_folder, FIRST), "Neuer Text.\n");
    assert_eq!(
        read(&backup_folder, "baende/01-eins/band.yml"),
        "band: 1\ntitel: Anders\n"
    );
    assert_eq!(
        read(&backup_folder, "baende/01-eins/manuskript/03-neu.md"),
        "Seitdem neu.\n"
    );

    // As before, plus what is new since (never removed) and the other book untouched.
    let mut expected = before;
    expected.push((
        "baende/01-eins/manuskript/03-neu.md".into(),
        "Seitdem neu.\n".into(),
    ));
    for (path, text) in &mut expected {
        if path == "baende/02-zwei/manuskript/01-start.md" {
            *text = "Anderer Band.\n".into();
        }
    }
    expected.sort();
    assert_eq!(state(root), expected);
}

#[test]
fn restoring_what_is_already_there_writes_nothing_and_makes_no_snapshot() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    let done = restore(root, &snapshot.id, None, at(15, 0)).expect("restore");
    assert_eq!((done.backup, done.restored, done.left), (None, 0, 0));
    let done = restore(root, &snapshot.id, Some(FIRST), at(15, 1)).expect("restore");
    assert_eq!((done.backup, done.restored), (None, 0));
    assert_eq!(list(root).expect("list").len(), 1);
}

#[test]
fn restoring_a_removed_chapter_or_book_brings_it_back() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    let before = state(root);
    // The chapter is gone: nothing to hold, so no snapshot before.
    fs::remove_file(root.join(SECOND)).expect("remove");
    let done = restore(root, &snapshot.id, Some(SECOND), at(15, 0)).expect("restore");
    assert_eq!((done.backup, done.restored), (None, 1));
    assert_eq!(read(root, SECOND), "Mitte.\n");

    // A whole book is gone: its folders are made again; what a snapshot never held
    // (pictures, the workshop) stays gone.
    fs::remove_dir_all(root.join("baende/01-eins")).expect("remove");
    let done = restore(root, &snapshot.id, None, at(15, 1)).expect("restore");
    assert_eq!(done.restored, 3);
    assert!(done.backup.is_some());
    let expected: Vec<_> = before
        .into_iter()
        .filter(|(path, _)| {
            !path.ends_with("bild.png")
                && !path.ends_with(".verborgen.md")
                && !path.contains("werkstatt")
        })
        .collect();
    assert_eq!(state(root), expected);
}

#[test]
fn what_cannot_be_restored_is_refused_before_anything_is_written() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    write(root, FIRST, "Neuer Text.\n");
    let before = files(root);
    let text = state(root);

    assert!(matches!(
        restore(root, "2000-01-01-000000", None, at(15, 0)),
        Err(VersionError::Missing(_))
    ));
    for id in ["..", ".", "", "../fassungen", ".neu-x", "a/b"] {
        assert!(
            matches!(
                restore(root, id, None, at(15, 0)),
                Err(VersionError::Missing(_))
            ),
            "{id}"
        );
    }
    for file in [
        "",
        "fassung.yml",
        "../reihe.yml",
        "baende/02-zwei/manuskript/01-start.md",
        "baende/01-eins/manuskript/bild.png",
        "/etc/hosts",
        "baende//01-eins",
    ] {
        assert!(
            matches!(
                restore(root, &snapshot.id, Some(file), at(15, 0)),
                Err(VersionError::Invalid(_))
            ),
            "{file}"
        );
    }
    assert_eq!(files(root), before);
    assert_eq!(state(root), text);
}

#[cfg(unix)]
#[test]
fn restoring_never_writes_through_a_link() {
    use std::os::unix::fs::symlink;
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    let outside = TempDir::new().expect("outside");
    write(outside.path(), "ziel.md", "außerhalb");

    // The chapter file is a link now.
    fs::remove_file(root.join(FIRST)).expect("remove");
    symlink(outside.path().join("ziel.md"), root.join(FIRST)).expect("link");
    write(root, SECOND, "Neue Mitte.\n");
    for file in [Some(FIRST), None] {
        assert!(matches!(
            restore(root, &snapshot.id, file, at(15, 0)),
            Err(VersionError::Invalid(_))
        ));
    }
    // Refused as a whole: the other file was not written either.
    assert_eq!(read(root, SECOND), "Neue Mitte.\n");
    assert_eq!(read(outside.path(), "ziel.md"), "außerhalb");
    assert!(
        fs::symlink_metadata(root.join(FIRST))
            .expect("meta")
            .file_type()
            .is_symlink()
    );
    assert_eq!(list(root).expect("list").len(), 1);

    // The folder of the manuscript is a link now.
    fs::remove_file(root.join(FIRST)).expect("remove");
    fs::rename(
        root.join("baende/01-eins/manuskript"),
        root.join("baende/01-eins/beiseite"),
    )
    .expect("rename");
    symlink(outside.path(), root.join("baende/01-eins/manuskript")).expect("link");
    assert!(matches!(
        restore(root, &snapshot.id, None, at(15, 1)),
        Err(VersionError::Invalid(_))
    ));
    assert_eq!(files(outside.path()), ["ziel.md"]);

    // A link inside the snapshot is never taken for a file of it.
    let other = series();
    let root = other.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    let held = root.join(VERSIONS).join(&snapshot.id).join(FIRST);
    fs::remove_file(&held).expect("remove");
    symlink(outside.path().join("ziel.md"), &held).expect("link");
    write(root, FIRST, "Neuer Text.\n");
    assert!(matches!(
        restore(root, &snapshot.id, Some(FIRST), at(15, 0)),
        Err(VersionError::Invalid(_))
    ));
    let done = restore(root, &snapshot.id, None, at(15, 1)).expect("restore");
    assert_eq!(done.restored, 0);
    assert_eq!(read(root, FIRST), "Neuer Text.\n");
}

#[cfg(unix)]
#[test]
fn a_restore_that_fails_on_the_way_says_where_the_state_before_lies() {
    use std::os::unix::fs::PermissionsExt;
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    write(root, FIRST, "Neuer Text.\n");
    write(
        root,
        "baende/02-zwei/manuskript/01-start.md",
        "Neuer Start.\n",
    );
    // The chapter of the second book is write-protected; Writer does not replace it.
    let locked = root.join("baende/02-zwei/manuskript/01-start.md");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).expect("lock");
    // Root may write anyway.
    if fs::OpenOptions::new().append(true).open(&locked).is_ok() {
        return;
    }
    let result = restore(root, &snapshot.id, None, at(15, 0));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).expect("unlock");

    let Err(VersionError::Restore(reason)) = result else {
        panic!("{result:?}");
    };
    let backup = list(root)
        .expect("list")
        .into_iter()
        .find(|s| s.name.as_deref() == Some(BACKUP_NAME))
        .expect("backup");
    assert!(reason.contains(&backup.id), "{reason}");
    assert!(reason.contains("1 von 2"), "{reason}");
    // The file before it is restored, the failed one untouched, both held in the backup.
    assert_eq!(
        read(root, FIRST),
        "Erster Absatz.\r\n\r\nZweiter Absatz.\r\n"
    );
    assert_eq!(
        read(root, "baende/02-zwei/manuskript/01-start.md"),
        "Neuer Start.\n"
    );
    let backup_folder = root.join(VERSIONS).join(&backup.id);
    assert_eq!(read(&backup_folder, FIRST), "Neuer Text.\n");
    assert_eq!(
        read(&backup_folder, "baende/02-zwei/manuskript/01-start.md"),
        "Neuer Start.\n"
    );
}

#[test]
fn a_file_left_from_a_broken_restore_is_replaced_and_never_read_as_a_chapter() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    write(root, FIRST, "Neuer Text.\n");
    write(
        root,
        "baende/01-eins/manuskript/.01-anfang.md.wiederherstellen",
        "halb",
    );
    // Neither a snapshot nor a comparison takes the leftover for a file of the book.
    let later = create(root, &book("01-eins"), None, at(14, 40)).expect("create");
    assert!(
        files(&root.join(VERSIONS).join(&later.id))
            .iter()
            .all(|f| !f.contains("wiederherstellen"))
    );
    // Nor does the loader of the series take it for a chapter.
    let loaded = writer_model::load_series(root).expect("load");
    let first = loaded
        .books
        .iter()
        .find(|b| b.folder == "01-eins")
        .expect("book");
    assert_eq!(
        first
            .chapters
            .iter()
            .map(|c| c.file.as_str())
            .collect::<Vec<_>>(),
        ["01-anfang.md", "02-mitte.md"]
    );
    let done = restore(root, &snapshot.id, Some(FIRST), at(15, 0)).expect("restore");
    assert_eq!(done.restored, 1);
    assert!(files(root).iter().all(|f| !f.contains("wiederherstellen")));
}

#[test]
fn restoring_band_yml_alone_holds_the_book_and_reihe_yml_the_series() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    write(root, "baende/01-eins/band.yml", "band: 1\ntitel: Neu\n");
    write(root, "reihe.yml", "titel: Neu\n");

    let done = restore(
        root,
        &snapshot.id,
        Some("baende/01-eins/band.yml"),
        at(15, 0),
    )
    .expect("restore band.yml");
    assert_eq!(
        read(root, "baende/01-eins/band.yml"),
        "band: 1\ntitel: Eins\n"
    );
    assert_eq!(done.backup.expect("backup").scope, book("01-eins"));

    let done =
        restore(root, &snapshot.id, Some("reihe.yml"), at(15, 10)).expect("restore reihe.yml");
    assert_eq!(read(root, "reihe.yml"), "titel: Probe\n");
    assert_eq!(done.backup.expect("backup").scope, Scope::Series);
}

/// On a file system that ignores case, a chapter renamed only in case is the same file.
/// Restoring the whole book cannot hold its state before under the name the snapshot
/// knows, so it is refused; restoring the one file holds it in a chapter snapshot.
#[cfg(target_os = "macos")]
#[test]
fn a_chapter_renamed_only_in_case_is_never_written_over_without_its_state_before() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    let renamed = "baende/01-eins/manuskript/01-Anfang.md";
    fs::rename(root.join(FIRST), root.join(renamed)).expect("rename");
    if !root.join(FIRST).exists() {
        // The file system tells case apart; there is nothing to guard here.
        return;
    }
    write(root, renamed, "Neuer Text.\n");
    let before = state(root);

    let refused = restore(root, &snapshot.id, None, at(15, 0)).expect_err("refused");
    assert!(matches!(refused, VersionError::Invalid(_)), "{refused:?}");
    assert!(
        refused.to_string().contains("Groß- und Kleinschreibung"),
        "{refused}"
    );
    assert_eq!(state(root), before);
    assert_eq!(list(root).expect("list").len(), 1);

    let done = restore(root, &snapshot.id, Some(FIRST), at(15, 10)).expect("restore");
    let backup = done.backup.expect("backup");
    assert_eq!(
        read(&root.join(VERSIONS).join(&backup.id), FIRST),
        "Neuer Text.\n"
    );
}

#[test]
fn deleting_removes_the_snapshot_and_nothing_else() {
    let dir = series();
    let root = dir.path();
    let first = create(root, &Scope::Series, Some("Rohfassung"), at(14, 30)).expect("create");
    let second = create(root, &book("01-eins"), None, at(14, 31)).expect("create");
    let before = state(root);

    delete(root, &first.id).expect("delete");
    assert_eq!(list(root).expect("list"), std::slice::from_ref(&second));
    assert_eq!(state(root), before);
    assert_eq!(
        fs::read_dir(root.join(VERSIONS)).expect("list").count(),
        1,
        "nothing is left beside the other snapshot"
    );
    assert!(matches!(
        delete(root, &first.id),
        Err(VersionError::Missing(_))
    ));
    assert!(matches!(
        compare(root, &Side::Snapshot(first.id), &Side::Current),
        Err(VersionError::Missing(_))
    ));
}

#[test]
fn only_a_snapshot_under_fassungen_can_be_deleted() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    // Folders under `fassungen/` that are no snapshots, and names that lead elsewhere.
    write(root, "fassungen/notizen/eigenes.md", "vom Autor");
    write(root, "fassungen/.neu-2026-12-12-150000/reihe.yml", "halb");
    let before = files(root);
    for id in [
        "",
        ".",
        "..",
        "../baende",
        "../../",
        "notizen",
        ".neu-2026-12-12-150000",
        "/",
        "baende",
        &format!("{}/baende", snapshot.id),
        &format!("../{VERSIONS}/{}", snapshot.id),
    ] {
        assert!(
            matches!(delete(root, id), Err(VersionError::Missing(_))),
            "{id}"
        );
    }
    assert_eq!(files(root), before);
}

#[cfg(unix)]
#[test]
fn deleting_follows_no_link() {
    use std::os::unix::fs::symlink;
    let dir = series();
    let root = dir.path();
    let outside = TempDir::new().expect("outside");
    write(outside.path(), "geheim.md", "geheim");
    write(outside.path(), "ordner/tief.md", "tief");
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    let folder = root.join(VERSIONS).join(&snapshot.id);

    // Links inside the snapshot go, what they point to stays.
    symlink(outside.path().join("ordner"), folder.join("hinaus")).expect("link");
    symlink(outside.path().join("geheim.md"), folder.join("datei.md")).expect("link");
    symlink(root.join("baende"), folder.join("zurueck")).expect("link");
    let before = state(root);
    delete(root, &snapshot.id).expect("delete");
    assert!(!folder.exists());
    assert_eq!(files(outside.path()), ["geheim.md", "ordner/tief.md"]);
    assert_eq!(state(root), before);

    // A link in the place of a snapshot is no snapshot.
    let real = create(root, &Scope::Series, None, at(14, 40)).expect("create");
    let moved = outside.path().join("fassung");
    fs::rename(root.join(VERSIONS).join(&real.id), &moved).expect("move");
    symlink(&moved, root.join(VERSIONS).join(&real.id)).expect("link");
    assert!(matches!(
        delete(root, &real.id),
        Err(VersionError::Missing(_))
    ));
    assert!(moved.join("fassung.yml").exists());

    // `fassungen` itself as a link: nothing is deleted through it.
    let other = series();
    let held = create(other.path(), &Scope::Series, None, at(14, 30)).expect("create");
    fs::rename(other.path().join(VERSIONS), outside.path().join("alle")).expect("move");
    symlink(outside.path().join("alle"), other.path().join(VERSIONS)).expect("link");
    assert!(matches!(
        delete(other.path(), &held.id),
        Err(VersionError::Invalid(_))
    ));
    assert!(
        outside
            .path()
            .join("alle")
            .join(&held.id)
            .join("fassung.yml")
            .exists()
    );
}

#[test]
fn a_folder_left_from_a_broken_deletion_does_not_stand_in_the_way() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    write(
        root,
        &format!("fassungen/.weg-{}/reihe.yml", snapshot.id),
        "Rest",
    );
    assert_eq!(list(root).expect("list").len(), 1);
    delete(root, &snapshot.id).expect("delete");
    assert_eq!(fs::read_dir(root.join(VERSIONS)).expect("list").count(), 0);
}

#[test]
fn a_file_in_the_way_of_a_deletion_stays_and_so_does_the_snapshot() {
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &Scope::Series, None, at(14, 30)).expect("create");
    write(root, &format!("fassungen/.weg-{}", snapshot.id), "fremd");

    let refused = delete(root, &snapshot.id).expect_err("refused");
    assert!(matches!(refused, VersionError::Delete(_)), "{refused:?}");
    assert!(refused.to_string().contains("belegt"), "{refused}");
    assert_eq!(list(root).expect("list").len(), 1);
    assert_eq!(
        read(root, &format!("fassungen/.weg-{}", snapshot.id)),
        "fremd"
    );
}

#[cfg(unix)]
#[test]
fn a_folder_writer_may_not_read_stops_the_snapshot() {
    use std::os::unix::fs::PermissionsExt;
    let dir = series();
    let root = dir.path();
    let locked = root.join("baende/01-eins/manuskript");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("lock");
    // Root may read anyway.
    if fs::read_dir(&locked).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("unlock");
        return;
    }
    let result = create(root, &book("01-eins"), None, at(14, 30));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("unlock");

    assert!(matches!(result, Err(VersionError::Read(_))), "{result:?}");
    assert!(list(root).expect("list").is_empty());
}

#[cfg(unix)]
#[test]
fn a_restored_file_keeps_its_rights_and_a_foreign_leftover_stays() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = series();
    let root = dir.path();
    let snapshot = create(root, &book("01-eins"), None, at(14, 30)).expect("create");
    write(root, FIRST, "Neuer Text.\n");
    write(root, SECOND, "Neue Mitte.\n");
    fs::set_permissions(root.join(FIRST), fs::Permissions::from_mode(0o600)).expect("rights");
    restore(root, &snapshot.id, Some(FIRST), at(15, 0)).expect("restore");
    let mode = fs::metadata(root.join(FIRST))
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    // A link under the name of an old leftover is not Writer's own: it is neither
    // written through nor removed, and the chapter is restored beside it.
    let outside = TempDir::new().expect("outside");
    write(outside.path(), "ziel.md", "außerhalb");
    let beside = root.join("baende/01-eins/manuskript/.02-mitte.md.wiederherstellen");
    symlink(outside.path().join("ziel.md"), &beside).expect("link");
    restore(root, &snapshot.id, Some(SECOND), at(15, 1)).expect("restore");
    assert!(
        fs::symlink_metadata(&beside)
            .expect("meta")
            .file_type()
            .is_symlink()
    );
    assert_eq!(read(outside.path(), "ziel.md"), "außerhalb");
    assert_ne!(read(root, SECOND), "Neue Mitte.\n");
}

#[test]
fn a_chapter_snapshot_of_another_kind_of_file_is_not_restored() {
    let dir = series();
    let root = dir.path();
    // A `fassung.yml` from elsewhere may name any file of `manuskript/` as its chapter.
    write(root, "baende/01-eins/manuskript/notiz.txt", "Alt.\n");
    let snapshot =
        create(root, &chapter("01-eins", "notiz.txt"), None, at(14, 30)).expect("create");
    write(root, "baende/01-eins/manuskript/notiz.txt", "Neu.\n");
    for file in [None, Some("baende/01-eins/manuskript/notiz.txt")] {
        assert!(matches!(
            restore(root, &snapshot.id, file, at(15, 0)),
            Err(VersionError::Invalid(_))
        ));
    }
    assert_eq!(read(root, "baende/01-eins/manuskript/notiz.txt"), "Neu.\n");
    assert_eq!(list(root).expect("list").len(), 1);
}
