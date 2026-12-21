//! The command as a user calls it, without a process of its own.

use std::fs;
use std::io::Read;
use std::path::Path;

use writer_cli::{FAILED, OK, USAGE, run};
use writer_model::testdaten;

/// Exit code, stdout and stderr of `amiscara-writer <args>`.
fn call(args: &[&str]) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let all = std::iter::once("amiscara-writer").chain(args.iter().copied());
    let code = run(all, &mut out, &mut err);
    let text = |bytes| String::from_utf8(bytes).expect("UTF-8");
    (code, text(out), text(err))
}

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let book = dir.path().join("buecher/eins");
    fs::create_dir_all(book.join("manuskript")).expect("folders");
    fs::write(book.join("buch.yml"), "band: 1\ntitel: Eins\n").expect("write");
    fs::write(
        book.join("manuskript/01-a.md"),
        "---\ntitel: A: B\n---\nText\n",
    )
    .expect("write");
    dir
}

fn path(dir: &Path) -> &str {
    dir.to_str().expect("UTF-8")
}

#[test]
fn help_and_version_are_german() {
    for (args, names) in [
        (
            &["--help"][..],
            &["oeffnen", "export", "index", "umwandeln"][..],
        ),
        (&["umwandeln", "--help"], &["--titel", "--ausfuehren"]),
        (&["oeffnen", "--help"], &["<REIHE>"]),
        (&["export", "--help"], &["manuskript", "ebook"]),
        (&["index", "--help"], &["<REIHE>", "--ablage <ORDNER>"]),
        (
            &["export", "manuskript", "--help"],
            &["--kapitel", "--layout", "--autor"],
        ),
        (&["export", "ebook", "--help"], &["<ZIEL.epub>", "--autor"]),
    ] {
        let (code, out, err) = call(args);
        assert_eq!((code, err.as_str()), (OK, ""));
        assert!(out.contains("Aufruf: amiscara-writer"), "{out}");
        for name in names {
            assert!(out.contains(name), "{name}: {out}");
        }
        for english in [
            "Usage", "Options", "Commands", "Print", "default", "possible",
        ] {
            assert!(!out.contains(english), "{english}: {out}");
        }
    }
    let (_, out, _) = call(&["export", "manuskript", "--help"]);
    let places = ["  <REIHE>", "  <BAND>", "  <ZIEL.rtf>"].map(|a| out.find(a).expect(a));
    assert!(places.is_sorted(), "{out}");
    let (code, out, _) = call(&["--version"]);
    assert_eq!(
        (code, out.trim()),
        (OK, concat!("amiscara-writer ", env!("CARGO_PKG_VERSION")))
    );
}

#[test]
fn wrong_arguments_are_named_in_german() {
    for (args, message) in [
        (&["fliegen"][..], "Unbekannter Befehl `fliegen`."),
        (&["umwandeln"], "Es fehlt: <ORDNER>."),
        (&["export", "brief"], "Unbekannter Befehl `brief`."),
        (
            &[
                "export",
                "manuskript",
                "r",
                "b",
                "z.rtf",
                "--layout",
                "breit",
            ],
            "`breit` passt nicht zu `--layout <LAYOUT>`, möglich sind: normseite, standard.",
        ),
        (
            &["export", "manuskript", "r", "b", "01-a.md"],
            "Das Ziel `01-a.md` endet nicht auf `.rtf`.",
        ),
        (
            &["export", "ebook", "r", "b", "z.rtf"],
            "Das Ziel `z.rtf` endet nicht auf `.epub`.",
        ),
        (
            &["umwandeln", "x", "--laut"],
            "Unbekanntes Argument `--laut`.",
        ),
        (
            &["umwandeln", "x", "--titel"],
            "Zu `--titel <TITEL>` fehlt der Wert.",
        ),
        (
            &["umwandeln", "x", "--titel", "a", "--titel", "b"],
            "`--titel <TITEL>` passt nicht zu den übrigen Angaben oder steht doppelt.",
        ),
    ] {
        let (code, out, err) = call(args);
        assert_eq!((code, out.as_str()), (USAGE, ""), "{args:?}");
        assert_eq!(
            err,
            format!("Fehler: {message}\nHilfe: amiscara-writer --help\n")
        );
    }
    let (code, out, err) = call(&[]);
    assert_eq!((code, out.as_str()), (USAGE, ""));
    assert!(err.contains("Aufruf: amiscara-writer"), "{err}");
}

#[test]
fn control_characters_do_not_reach_the_terminal() {
    for args in [
        &["umwandeln", "fehlt\x1b[31m\nUmgewandelt."][..],
        &["a\x1bb"],
    ] {
        let (_, _, err) = call(args);
        assert!(!err.contains('\x1b') && !err.contains("\nUmg"), "{err:?}");
    }
}

#[test]
fn convert_shows_a_preview_first_and_converts_when_asked() {
    let dir = repo();
    let folder = path(dir.path());
    let (code, out, err) = call(&["umwandeln", folder, "--titel", "Reihe"]);
    assert_eq!((code, err.lines().count()), (OK, 1), "{err}");
    assert!(
        err.starts_with("Hinweis: Regeln in der `.gitignore`"),
        "{err}"
    );
    assert_eq!(out.lines().count(), 5, "{out}");
    assert!(out.ends_with("Vorschau, nichts geändert. Mit --ausfuehren umwandeln.\n"));
    assert!(dir.path().join("buecher/eins/buch.yml").is_file());

    let args = ["umwandeln", folder, "--titel", "Reihe", "--ausfuehren"];
    let (code, out, err) = call(&args);
    assert_eq!((code, err.lines().count()), (OK, 1), "{err}");
    assert!(
        err.starts_with("Hinweis: Regeln in der `.gitignore`"),
        "{err}"
    );
    assert_eq!(out.lines().count(), 5, "{out}");
    assert!(
        out.contains("Die Reihe lädt mit 1 Bänden, 0 Fehlern"),
        "{out}"
    );
    assert!(dir.path().join("baende/eins/band.yml").is_file());

    let (code, out, err) = call(&args);
    assert_eq!((code, out.as_str()), (OK, "Nichts umzuwandeln.\n"));
    assert_eq!(err, "");
}

#[test]
fn convert_takes_other_names_of_folder_and_file() {
    let dir = repo();
    let folder = path(dir.path());
    fs::rename(dir.path().join("buecher"), dir.path().join("books")).expect("rename");
    let book = dir.path().join("books/eins");
    fs::rename(book.join("buch.yml"), book.join("info.yml")).expect("rename");
    let (code, out, err) = call(&[
        "umwandeln",
        folder,
        "--titel",
        "R",
        "--baende-ordner",
        "books",
        "--band-datei",
        "info.yml",
        "--ausfuehren",
    ]);
    assert_eq!(code, OK, "{err}");
    assert!(
        out.contains("books/eins/info.yml: umbenennen in `band.yml`"),
        "{out}"
    );
    assert!(dir.path().join("baende/eins/band.yml").is_file());
}

#[test]
fn convert_names_problems_and_changes_nothing() {
    let dir = repo();
    let folder = path(dir.path());
    let (code, _, err) = call(&["umwandeln", folder, "--ausfuehren"]);
    assert_eq!(code, FAILED);
    assert!(err.starts_with("Problem: reihe.yml: "), "{err}");
    assert!(dir.path().join("buecher/eins/buch.yml").is_file());

    // A folder completed by the shell ends in `/`.
    let args = [
        "umwandeln",
        folder,
        "--titel",
        "R",
        "--baende-ordner",
        "./buecher/",
    ];
    assert_eq!(call(&args).0, OK);

    let missing = dir.path().join("fehlt");
    let (code, _, err) = call(&["umwandeln", path(&missing)]);
    assert_eq!(code, FAILED);
    assert_eq!(
        err,
        format!(
            "{}: Unter diesem Pfad liegt kein Ordner.\n",
            missing.display()
        )
    );
}

#[test]
fn convert_reports_errors_of_the_converted_series() {
    let dir = repo();
    fs::create_dir(dir.path().join("buecher/ohne-datei")).expect("folder");
    let folder = path(dir.path());
    let (code, _, err) = call(&["umwandeln", folder, "--titel", "R"]);
    assert_eq!(code, OK);
    assert!(err.starts_with("Hinweis: buecher/ohne-datei: "), "{err}");
    let (code, out, err) = call(&["umwandeln", folder, "--titel", "R", "--ausfuehren"]);
    assert_eq!(code, FAILED);
    assert!(out.contains("2 Bänden, 1 Fehlern"), "{out}");
    assert!(
        err.contains("\nFehler: baende/ohne-datei/band.yml: "),
        "{err}"
    );
}

fn series(book: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let folder = dir.path().join("baende/eins");
    fs::create_dir_all(folder.join("manuskript")).expect("folders");
    fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("write");
    fs::write(folder.join("band.yml"), book).expect("write");
    fs::write(folder.join("manuskript/01-a.md"), "Drei kurze Wörter.\n").expect("write");
    dir
}

#[test]
fn open_shows_the_books_of_the_test_series() {
    let root = testdaten::reihe_pfad();
    let (code, out, err) = call(&["oeffnen", path(&root)]);
    assert_eq!((code, err.as_str()), (OK, ""), "{out}");
    for folder in [
        "01-steuerpruefung",
        "02-ring-und-fundbuero",
        "07-heldenquest",
    ] {
        let book = out.lines().find(|l| l.starts_with(folder)).expect(folder);
        assert!(
            book.contains(" Kapitel  ") && book.ends_with(" Wörter"),
            "{book}"
        );
    }
    assert!(out.lines().last().expect("end").starts_with("0 Fehler, "));
}

#[test]
fn open_names_every_message_with_its_place() {
    // A hint alone is no failure.
    let dir = series("band: 1\ntitel: Eins\nstatus: unbekannt\n");
    let (code, out, err) = call(&["oeffnen", path(dir.path())]);
    assert_eq!((code, err.as_str()), (OK, ""), "{out}");
    assert!(
        out.starts_with("Reihe\neins  Eins  1 Kapitel  3 Wörter\n"),
        "{out}"
    );
    assert!(out.contains("baende/eins/band.yml:3"), "{out}");
    assert!(
        out.contains(": Hinweis: ") && out.contains("(Feld `status`)"),
        "{out}"
    );
    assert!(out.ends_with("0 Fehler, 1 Hinweise\n"), "{out}");

    let dir = series("titel: A: B\n");
    let (code, out, _) = call(&["oeffnen", path(dir.path())]);
    assert_eq!(code, FAILED);
    assert!(out.contains("eins  (ohne Titel)  1 Kapitel"), "{out}");
    assert!(out.contains("baende/eins/band.yml:1"), "{out}");
    assert!(out.contains(": Fehler: "), "{out}");

    // Without a readable `reihe.yml` there is no title, but the rest is shown.
    let dir = series("titel: Eins\n");
    fs::write(dir.path().join("reihe.yml"), "titel: [\n").expect("write");
    let (code, out, _) = call(&["oeffnen", path(dir.path())]);
    assert_eq!(code, FAILED);
    assert!(out.starts_with("eins  Eins  "), "{out}");
    assert!(out.contains("\nreihe.yml:"), "{out}");
}

#[test]
fn a_folder_that_is_no_series_is_named() {
    let dir = tempfile::tempdir().expect("temp");
    let target = dir.path().join("b.rtf");
    for args in [
        &["oeffnen", path(dir.path())][..],
        &[
            "export",
            "manuskript",
            path(dir.path()),
            "eins",
            path(&target),
        ],
    ] {
        let (code, out, err) = call(args);
        assert_eq!((code, out.as_str()), (FAILED, ""));
        let start = format!("{}: Kein Reihenordner", dir.path().display());
        assert!(err.starts_with(&start), "{err}");
    }
    assert!(!target.exists());
}

#[test]
fn export_writes_manuscript_and_e_book() {
    let root = testdaten::reihe_pfad();
    let (root, book) = (path(&root), "01-steuerpruefung");
    let dir = tempfile::tempdir().expect("temp");
    let rtf = dir.path().join("b.rtf");
    let write = |more: &[&str]| {
        let mut args = vec!["export", "manuskript", root, book, path(&rtf)];
        args.extend(more);
        let (code, out, err) = call(&args);
        assert_eq!((code, err.as_str()), (OK, ""));
        assert_eq!(out, format!("Manuskript geschrieben: {}\n", rtf.display()));
        fs::read(&rtf).expect("read")
    };
    let norm = write(&[]);
    assert!(norm.starts_with(b"{\\rtf1"));
    assert_eq!(write(&["--layout", "normseite"]), norm);
    assert_ne!(write(&["--layout", "standard"]), norm);
    let named = write(&["--autor", "Merle Fanholt"]);
    assert!(String::from_utf8_lossy(&named).contains("Merle Fanholt"));
    let chapters = Path::new(root).join("baende").join(book).join("manuskript");
    let chapter = fs::read_dir(chapters)
        .expect("chapters")
        .map(|item| {
            item.expect("item")
                .file_name()
                .into_string()
                .expect("UTF-8")
        })
        .find(|name| name.ends_with(".md"))
        .expect("a chapter");
    assert!(write(&["--kapitel", &chapter]).len() < norm.len());

    let epub = dir.path().join("b.EPUB");
    let args = [
        "export",
        "ebook",
        root,
        book,
        path(&epub),
        "--autor",
        "M. F.",
    ];
    let (code, out, err) = call(&args);
    assert_eq!((code, err.as_str()), (OK, ""));
    assert_eq!(out, format!("E-Book geschrieben: {}\n", epub.display()));
    let file = fs::File::open(&epub).expect("open");
    let mut archive = zip::ZipArchive::new(file).expect("an archive");
    let mut texts = String::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).expect("file");
        if file.name().expect("name").ends_with(".opf") {
            file.read_to_string(&mut texts).expect("UTF-8");
        }
    }
    assert!(texts.contains("M. F."), "{texts}");
}

#[test]
fn a_failed_export_leaves_the_target_as_it_is() {
    let dir = series("titel: Eins\n");
    let root = path(dir.path());
    let old = dir.path().join("alt.rtf");
    fs::write(&old, "alt").expect("write");
    let new = dir.path().join("neu.epub");
    for (args, message) in [
        (
            &["export", "manuskript", root, "zwei", path(&old)][..],
            "keinen Band im Ordner `zwei`",
        ),
        (
            &[
                "export",
                "manuskript",
                root,
                "eins",
                path(&old),
                "--kapitel",
                "x.md",
            ],
            "kein Kapitel `x.md`",
        ),
        (
            &["export", "ebook", root, "zwei", path(&new)],
            "keinen Band im Ordner `zwei`",
        ),
    ] {
        let (code, out, err) = call(args);
        assert_eq!((code, out.as_str()), (FAILED, ""));
        assert!(err.starts_with(root) && err.contains(message), "{err}");
    }
    assert_eq!(fs::read_to_string(&old).expect("read"), "alt");
    assert!(!new.exists());

    let nowhere = dir.path().join("fehlt/b.rtf");
    let (code, _, err) = call(&["export", "manuskript", root, "eins", path(&nowhere)]);
    assert_eq!(code, FAILED);
    assert!(err.starts_with(path(&nowhere)), "{err}");
    let folder = dir.path().join("ordner.rtf");
    fs::create_dir(&folder).expect("folder");
    let (code, _, err) = call(&["export", "manuskript", root, "eins", path(&folder)]);
    assert_eq!(code, FAILED);
    assert!(err.contains("keine gewöhnliche Datei"), "{err}");
}

#[cfg(unix)]
#[test]
fn export_names_what_is_missing_in_it() {
    let dir = series("titel: A: B\n");
    let root = path(dir.path());
    let book = dir.path().join("baende/eins");
    fs::create_dir_all(dir.path().join("baende/zwei")).expect("folder");
    std::os::unix::fs::symlink("01-a.md", book.join("manuskript/02-b.md")).expect("link");
    let target = dir.path().join("b.rtf");
    let args = ["export", "manuskript", root, "eins", path(&target)];
    let (code, _, err) = call(&args);
    assert_eq!(code, OK, "{err}");
    assert!(target.is_file());
    let lines: Vec<_> = err.lines().collect();
    assert_eq!(lines.len(), 2, "{err}");
    assert!(lines[0].starts_with("baende/eins/band.yml:1"), "{err}");
    assert!(
        lines[1].starts_with("baende/eins/manuskript/02-b.md: Hinweis: "),
        "{err}"
    );

    let mut args = args.to_vec();
    args.extend(["--kapitel", "01-a.md"]);
    let (code, _, err) = call(&args);
    assert_eq!((code, err.lines().count()), (OK, 1), "{err}");
}

#[cfg(unix)]
#[test]
fn a_failed_export_names_the_link_that_is_the_reason() {
    use std::os::unix::fs::symlink;

    let dir = series("titel: Eins\n");
    let root = path(dir.path());
    let outside = tempfile::tempdir().expect("temp");
    symlink(outside.path(), dir.path().join("baende/fremd")).expect("link");
    let target = dir.path().join("b.rtf");
    let (code, _, err) = call(&["export", "manuskript", root, "fremd", path(&target)]);
    assert_eq!(code, FAILED);
    let lines: Vec<_> = err.lines().collect();
    assert_eq!(lines.len(), 2, "{err}");
    assert!(
        lines[0].starts_with("baende/fremd: Hinweis: Verknüpfung"),
        "{err}"
    );
    assert!(lines[1].contains("keinen Band"), "{err}");

    // A link at the target stays, and so does the file it leads to.
    let own = outside.path().join("eigen.rtf");
    fs::write(&own, "eigen").expect("write");
    symlink(&own, &target).expect("link");
    let (code, _, err) = call(&["export", "manuskript", root, "eins", path(&target)]);
    assert_eq!(code, FAILED);
    assert!(err.contains("b.rtf: Verknüpfung"), "{err}");
    assert_eq!(fs::read_to_string(&own).expect("read"), "eigen");
}

#[test]
fn export_names_errors_of_the_series_but_no_vague_story_time() {
    let dir = series("titel: Eins\nerzaehlzeit:\n  beginn: irgendwann\n");
    let root = path(dir.path());
    let target = dir.path().join("b.rtf");
    let args = ["export", "manuskript", root, "eins", path(&target)];
    let (code, out, _) = call(&["oeffnen", root]);
    assert_eq!(code, OK);
    assert_eq!(out.matches("erzaehlzeit.beginn").count(), 1, "{out}");
    let (code, _, err) = call(&args);
    assert_eq!((code, err.as_str()), (OK, ""));

    fs::write(dir.path().join("reihe.yml"), "titel: [\n").expect("write");
    let (code, _, err) = call(&args);
    assert_eq!(code, OK);
    assert!(
        err.starts_with("reihe.yml:") && err.contains(": Fehler: "),
        "{err}"
    );
}

#[test]
fn a_missing_folder_is_named() {
    let dir = tempfile::tempdir().expect("temp");
    let missing = dir.path().join("fehlt");
    let (code, out, err) = call(&["oeffnen", path(&missing)]);
    assert_eq!((code, out.as_str()), (FAILED, ""));
    let wanted = format!(
        "{}: Unter diesem Pfad liegt kein Ordner.\n",
        missing.display()
    );
    assert_eq!(err, wanted);
}

#[test]
fn index_counts_the_mentions_and_changes_nothing_in_the_series() {
    let dir = tempfile::tempdir().expect("temp");
    let series = dir.path().join("reihe");
    for (file, text) in [
        ("reihe.yml", "titel: Hafen\n"),
        ("almanach/figuren/greta.md", "---\nname: Greta Tann\n---\n"),
        ("almanach/orte/krumm.md", "Ohne Kopf.\n"),
        ("baende/band-1/band.yml", "band: 1\ntitel: Eins\n"),
        (
            "baende/band-1/manuskript/01-a.md",
            "Greta und die Greta-Akte.\n",
        ),
        ("baende/band-2/band.yml", "band: 2\ntitel: Zwei\n"),
        ("baende/band-2/manuskript/01-b.md", "Greta Tann.\n"),
    ] {
        let path = series.join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("folders");
        fs::write(path, text).expect("write");
    }
    let place = dir.path().join("ablage");
    let args = ["index", path(&series), "--ablage", path(&place)];
    // A second run replaces the index.
    for _ in 0..2 {
        let (code, out, err) = call(&args);
        assert_eq!(code, OK, "{err}");
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(
            lines[..3],
            [
                "band-1  1 Kapitel  1 Erwähnungen  1 Vorschläge",
                "band-2  1 Kapitel  1 Erwähnungen  0 Vorschläge",
                "2 Erwähnungen, 1 Vorschläge",
            ]
        );
        assert!(lines[3].starts_with("Index: "), "{out}");
        assert!(err.contains("almanach/orte/krumm.md"), "{err}");
    }
    assert_eq!(fs::read_dir(&place).expect("folder").count(), 1);

    let inside = series.join("cache");
    let (code, out, err) = call(&["index", path(&series), "--ablage", path(&inside)]);
    assert_eq!((code, out.as_str()), (FAILED, ""));
    assert!(err.contains("nicht im Ordner der Reihe"), "{err}");
    assert!(!inside.exists());
    let (code, _, err) = call(&["index", path(&place), "--ablage", path(&place)]);
    assert_eq!(code, FAILED);
    assert!(!err.is_empty());
}
