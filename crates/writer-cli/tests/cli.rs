//! The command as a user calls it, without a process of its own.

use std::fs;
use std::path::Path;

use writer_cli::{FAILED, OK, USAGE, run};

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
    for args in [&["--help"][..], &["umwandeln", "--help"]] {
        let (code, out, err) = call(args);
        assert_eq!((code, err.as_str()), (OK, ""));
        assert!(out.contains("Aufruf: amiscara-writer"), "{out}");
        assert!(out.contains("umwandeln"), "{out}");
        for english in ["Usage", "Options", "Commands", "Print", "default"] {
            assert!(!out.contains(english), "{english}: {out}");
        }
    }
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
