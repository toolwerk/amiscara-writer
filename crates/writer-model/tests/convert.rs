//! Converting a book repository into a series folder, only in temporary folders.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use writer_model::convert::{
    ConvertError, ConvertPlan, ConvertStep, Source, apply, apply_with, plan,
};
use writer_model::{Severity, load_series};

const TITLE: Option<&str> = Some("Die \"Küste\": Alles");
const BROKEN: &str = "---\r\ntitel: Flut: Teil eins\r\nkapitel: 1\r\nstatus: aktiv\r\nhinweis: Rahmen: Merle erzählt\r\n---\r\n\r\n# Flut: Teil eins\r\n\r\nhinweis: Das: bleibt.  \r\n---\r\nEnde";

/// A repository with two books; the first chapter of the first one is no readable YAML.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path();
    write(
        root,
        "buecher/band-1/buch.yml",
        "band: \"1\"\ntitel: \"Flut\"\nakzentfarbe: \"#102030\" # Umschlag\n",
    );
    write(root, "buecher/band-1/manuskript/01-flut.md", BROKEN);
    write(
        root,
        "buecher/band-1/manuskript/02-ebbe.md",
        "---\ntitel: Ebbe #2\n---\nText: hier.\n",
    );
    write(root, "buecher/band-1/umschlag/rueckseite.tex", "x");
    write(
        root,
        "buecher/band-2/buch.yml",
        "band: \"2\"\ntitel: Ebbe\n",
    );
    write(
        root,
        "buecher/band-2/manuskript/01-a.md",
        "Ohne Kopfdaten.\n",
    );
    write(root, "README.md", "buecher/\n");
    dir
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    fs::write(path, text).expect("write");
}

/// Every path below `root` with the bytes of the files.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, at: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for item in fs::read_dir(at).expect("read dir") {
            let path = item.expect("item").path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                let name = path.strip_prefix(root).expect("below").to_string_lossy();
                found.insert(name.into_owned(), fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

fn planned(root: &Path) -> ConvertPlan {
    plan(root, &Source::default(), TITLE).expect("plan")
}

fn convert(root: &Path) -> Vec<ConvertStep> {
    apply(root, &Source::default(), TITLE, &planned(root)).expect("convert")
}

fn problems(root: &Path, title: Option<&str>) -> Vec<String> {
    let before = files(root);
    let plan = plan(root, &Source::default(), title).expect("plan");
    let result = apply(root, &Source::default(), title, &plan);
    assert_eq!(result, Err(ConvertError::Problems));
    assert_eq!(files(root), before, "nothing changed");
    plan.problems.iter().map(ToString::to_string).collect()
}

#[test]
fn the_preview_names_every_step_and_changes_nothing() {
    let dir = repo();
    let before = files(dir.path());
    let plan = planned(dir.path());
    let steps: Vec<String> = plan.steps.iter().map(ToString::to_string).collect();
    assert_eq!(
        steps,
        [
            "buecher/band-1/manuskript/01-flut.md: Kopfdaten in Anführungszeichen setzen (`titel`, `hinweis`)",
            "buecher/band-1/buch.yml: umbenennen in `band.yml`",
            "buecher/band-2/buch.yml: umbenennen in `band.yml`",
            "reihe.yml: anlegen mit dem Titel \"Die \\\"Küste\\\": Alles\"",
            "buecher/: umbenennen in `baende/`",
        ]
    );
    assert!(plan.problems.is_empty(), "{:?}", plan.problems);
    assert_eq!(files(dir.path()), before);
}

#[test]
fn the_converted_folder_loads_without_errors_and_keeps_every_text() {
    let dir = repo();
    let before = files(dir.path());
    assert_eq!(convert(dir.path()).len(), 5);

    let mut wanted: BTreeMap<String, Vec<u8>> = before
        .into_iter()
        .map(|(name, bytes)| {
            let name = name
                .replace("buecher/", "baende/")
                .replace("buch.yml", "band.yml");
            (name, bytes)
        })
        .collect();
    wanted.insert(
        "reihe.yml".into(),
        "titel: \"Die \\\"Küste\\\": Alles\"\n".into(),
    );
    let text = BROKEN
        .replacen("Flut: Teil eins", "\"Flut: Teil eins\"", 1)
        .replacen("Rahmen: Merle erzählt", "\"Rahmen: Merle erzählt\"", 1);
    wanted.insert("baende/band-1/manuskript/01-flut.md".into(), text.into());
    assert_eq!(files(dir.path()), wanted);

    let series = load_series(dir.path()).expect("series");
    let errors: Vec<_> = series
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        series.series.expect("reihe.yml").title,
        "Die \"Küste\": Alles"
    );
    assert_eq!(series.books.len(), 2);
    assert_eq!(
        series.books[0].chapters[0].chapter.title.as_deref(),
        Some("Flut: Teil eins")
    );
}

#[test]
fn a_second_run_has_nothing_to_do() {
    let dir = repo();
    convert(dir.path());
    let plan = plan(dir.path(), &Source::default(), None).expect("plan");
    assert_eq!(plan, ConvertPlan::default());
}

#[test]
fn a_run_goes_on_where_another_stopped() {
    let dir = repo();
    fs::rename(
        dir.path().join("buecher/band-1/buch.yml"),
        dir.path().join("buecher/band-1/band.yml"),
    )
    .expect("rename");
    write(dir.path(), "reihe.yml", "titel: Vorhanden\n");
    assert_eq!(convert(dir.path()).len(), 3);
    assert_eq!(
        fs::read_to_string(dir.path().join("reihe.yml")).expect("read"),
        "titel: Vorhanden\n"
    );
    assert_eq!(planned(dir.path()), ConvertPlan::default());
}

#[test]
fn other_names_of_folder_and_file() {
    let dir = tempfile::tempdir().expect("temp");
    write(dir.path(), "books/eins/info.yml", "band: 1\ntitel: Eins\n");
    let source = Source {
        books: "books".into(),
        book_file: "info.yml".into(),
    };
    let plan = plan(dir.path(), &source, TITLE).expect("plan");
    apply(dir.path(), &source, TITLE, &plan).expect("convert");
    assert!(dir.path().join("baende/eins/band.yml").is_file());
}

#[test]
fn both_folders_or_both_book_files_are_a_problem() {
    let dir = repo();
    write(dir.path(), "baende/x/band.yml", "titel: X\n");
    let found = problems(dir.path(), TITLE);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("buecher: Daneben liegt schon"));

    let dir = repo();
    write(dir.path(), "buecher/band-2/band.yml", "titel: X\n");
    let found = problems(dir.path(), TITLE);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("buecher/band-2/buch.yml: Daneben liegt schon"));
}

#[test]
fn a_missing_title_and_a_folder_without_books_are_a_problem() {
    let dir = repo();
    for title in [None, Some("  ")] {
        let found = problems(dir.path(), title);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("reihe.yml: Die Datei fehlt."));
    }
    let empty = tempfile::tempdir().expect("temp");
    assert!(problems(empty.path(), TITLE)[0].starts_with("buecher: Weder"));
    let missing = plan(&empty.path().join("nix"), &Source::default(), TITLE);
    assert!(matches!(missing, Err(ConvertError::Folder(_))));
}

#[test]
fn what_quotes_do_not_heal_stays_a_problem_with_its_line() {
    for front in [
        "titel: \"offen",
        "titel: \"A\" und: B",
        "titel: A: B\n  weiter",
        "liste: [a, b",
        "stand: A: B\nfeld: [offen",
        "titel: [a, b]",
        "titel: Ort: Zimmer #3 im Turm",
        "Merle sagte: Nein: nie wieder.",
    ] {
        let dir = repo();
        write(
            dir.path(),
            "buecher/band-1/manuskript/03-c.md",
            &format!("---\nkapitel: 3\n{front}\n---\nText\n"),
        );
        let found = problems(dir.path(), TITLE);
        assert!(!found.is_empty(), "{front}");
        for problem in found {
            assert!(
                problem.starts_with("buecher/band-1/manuskript/03-c.md: Zeile "),
                "{problem}"
            );
            assert!(problem.ends_with("Bitte von Hand ändern."), "{problem}");
        }
    }
}

#[test]
fn a_book_file_with_errors_or_missing_is_a_problem() {
    for (path, text, start) in [
        (
            "buecher/band-2/buch.yml",
            "titel: A: B\n",
            "buecher/band-2/buch.yml: Zeile 1",
        ),
        (
            "buecher/band-3/manuskript/01-a.md",
            "Text\n",
            "buecher/band-3/buch.yml: Die Datei mit den Angaben des Bandes fehlt.",
        ),
    ] {
        let dir = repo();
        write(dir.path(), path, text);
        let found = problems(dir.path(), TITLE);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(start), "{found:?}");
    }
}

#[test]
fn a_folder_that_holds_no_books_is_not_renamed() {
    let dir = repo();
    write(dir.path(), ".git/objects/x", "x");
    write(dir.path(), "web/apps/x", "x");
    for books in [".git", "web"] {
        let source = Source {
            books: books.into(),
            ..Source::default()
        };
        let plan = plan(dir.path(), &source, TITLE).expect("plan");
        assert_eq!(plan.problems.len(), 1, "{books}: {:?}", plan.problems);
        assert_eq!(plan.problems[0].path, Path::new(books));
        let hidden = plan.problems[0].message.contains("versteckter Ordner");
        assert_eq!(hidden, books == ".git", "{:?}", plan.problems);
    }
    // Also with a `reihe.yml`: a run with another name may have stopped before the end.
    let dir = tempfile::tempdir().expect("temp");
    write(dir.path(), "reihe.yml", "titel: Reihe\n");
    write(dir.path(), "books/eins/buch.yml", "titel: Eins\n");
    assert!(problems(dir.path(), None)[0].starts_with("buecher: Weder"));
}

#[test]
fn a_write_protected_file_shows_in_the_preview() {
    for path in [
        "buecher/band-1/manuskript/01-flut.md",
        "buecher/band-2/buch.yml",
    ] {
        let dir = repo();
        let file = dir.path().join(path);
        let mut rights = fs::metadata(&file).expect("metadata").permissions();
        rights.set_readonly(true);
        fs::set_permissions(&file, rights).expect("rights");
        if fs::OpenOptions::new().write(true).open(&file).is_ok() {
            return; // Runs as root, where no right is missing.
        }
        let found = problems(dir.path(), TITLE);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(path) && found[0].contains("schreibgeschützt"));
    }
}

#[test]
fn text_between_two_rules_is_no_front_matter_to_change() {
    let dir = repo();
    let text = "---\nMerle: Komm: jetzt.\nTom: Nein: nie.\n---\nWeiter im Text.\n";
    write(dir.path(), "buecher/band-1/manuskript/03-c.md", text);
    let found = problems(dir.path(), TITLE);
    assert!(
        found[0].starts_with("buecher/band-1/manuskript/03-c.md: Zeile 2"),
        "{found:?}"
    );
}

#[test]
fn a_series_file_with_errors_is_a_problem_and_a_folder_of_other_things_a_note() {
    let dir = repo();
    write(dir.path(), "reihe.yml", "");
    let found = problems(dir.path(), TITLE);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("reihe.yml: Zeile 1"), "{found:?}");

    let dir = repo();
    write(dir.path(), "buecher/material/karte.txt", "x");
    let plan = planned(dir.path());
    assert!(plan.problems.is_empty(), "{:?}", plan.problems);
    assert_eq!(plan.notes.len(), 1);
    assert_eq!(plan.notes[0].path, Path::new("buecher/material"));
}

#[test]
fn a_name_in_another_case_or_form_is_named() {
    let dir = repo();
    fs::rename(dir.path().join("buecher"), dir.path().join("Bu\u{308}cher")).expect("rename");
    let source = Source {
        books: "b\u{fc}cher".into(),
        ..Source::default()
    };
    let plan = plan(dir.path(), &source, TITLE).expect("plan");
    assert_eq!(plan.problems.len(), 1, "{:?}", plan.problems);
    assert!(plan.problems[0].message.starts_with("Anders geschrieben"));
}

#[test]
fn readable_front_matter_stays_as_it_is() {
    let dir = repo();
    let text = "---\ntitel: 'A: B'\nnotiz: 12:30 # um: vier\nblock: |\n  a: b: c\nadresse: http://x\n---\n";
    write(dir.path(), "buecher/band-1/manuskript/03-c.md", text);
    assert_eq!(convert(dir.path()).len(), 5);
    assert_eq!(
        fs::read_to_string(dir.path().join("baende/band-1/manuskript/03-c.md")).expect("read"),
        text
    );
}

#[test]
fn a_folder_changed_since_the_preview_is_left_alone() {
    let dir = repo();
    let plan = planned(dir.path());
    write(dir.path(), "buecher/band-3/buch.yml", "titel: Neu\n");
    let before = files(dir.path());
    let result = apply(dir.path(), &Source::default(), TITLE, &plan);
    assert_eq!(result, Err(ConvertError::Changed));
    assert_eq!(files(dir.path()), before);
}

/// Converts [`repo`], calling `change` with the folder right before the first step
/// `wanted` picks; the steps made, the one that failed and why.
fn stopped(
    root: &Path,
    wanted: fn(&ConvertStep) -> bool,
    change: impl Fn(&Path),
) -> (usize, ConvertStep, String) {
    let mut open = true;
    let result = apply_with(
        root,
        &Source::default(),
        TITLE,
        &planned(root),
        &mut |step| {
            if open && wanted(step) {
                open = false;
                change(root);
            }
        },
    );
    let error = result.expect_err("a step fails");
    let message = error.to_string();
    assert!(
        message.contains("Die Schritte davor sind erledigt"),
        "{message}"
    );
    match error {
        ConvertError::Stopped {
            done,
            failed,
            reason,
        } => {
            assert_eq!(done, planned_steps()[..done.len()]);
            (done.len(), failed, reason)
        }
        other => panic!("{other:?}"),
    }
}

/// The steps for a fresh [`repo`].
fn planned_steps() -> Vec<ConvertStep> {
    planned(repo().path()).steps
}

#[test]
fn a_chapter_saved_meanwhile_is_not_overwritten() {
    let dir = repo();
    let chapter = "buecher/band-1/manuskript/01-flut.md";
    let new = "---\ntitel: Neu: anders\n---\nGerade gesichert.\n";
    let (done, failed, reason) = stopped(
        dir.path(),
        |step| matches!(step, ConvertStep::QuoteFrontMatter { .. }),
        |root| write(root, chapter, new),
    );
    assert_eq!(done, 0);
    assert!(matches!(failed, ConvertStep::QuoteFrontMatter { .. }));
    assert!(reason.contains("von außen geändert"), "{reason}");
    let text = fs::read_to_string(dir.path().join(chapter)).expect("read");
    assert_eq!(text, new);
}

#[test]
fn a_failed_step_names_what_is_done_and_a_new_run_goes_on() {
    let dir = repo();
    let second = Path::new("buecher/band-2/buch.yml");
    let (done, failed, reason) = stopped(
        dir.path(),
        |step| matches!(step, ConvertStep::RenameBookFile { path } if path.starts_with("buecher/band-2")),
        |root| {
            fs::rename(root.join("buecher/band-2/buch.yml"), root.join("weg.yml")).expect("away");
            fs::create_dir(root.join("buecher/band-2/buch.yml")).expect("folder");
        },
    );
    assert_eq!(done, 2);
    assert_eq!(
        failed,
        ConvertStep::RenameBookFile {
            path: second.into()
        }
    );
    assert!(reason.contains("von außen geändert"), "{reason}");
    assert!(dir.path().join("buecher/band-1/band.yml").is_file());
    assert!(dir.path().join(second).is_dir());
    assert!(!dir.path().join("reihe.yml").exists());

    fs::remove_dir(dir.path().join(second)).expect("remove");
    fs::rename(dir.path().join("weg.yml"), dir.path().join(second)).expect("back");
    assert_eq!(convert(dir.path()).len(), 3);
    assert_eq!(planned(dir.path()), ConvertPlan::default());
}

#[test]
fn a_chapter_that_cannot_be_read_is_a_problem() {
    let path = "buecher/band-1/manuskript/03-c.md";
    let large = vec![b'a'; 4 * 1024 * 1024 + 1];
    for (bytes, message) in [
        (&b"Text \xff\n"[..], "kein gültiges UTF-8"),
        (&large, "größer als 4 MB"),
    ] {
        let dir = repo();
        fs::write(dir.path().join(path), bytes).expect("write");
        let found = problems(dir.path(), TITLE);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with(path) && found[0].contains(message),
            "{found:?}"
        );
    }
    let dir = repo();
    fs::hard_link(dir.path().join("README.md"), dir.path().join(path)).expect("link");
    let found = problems(dir.path(), TITLE);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with(path) && found[0].contains("harte Verknüpfung"),
        "{found:?}"
    );
}

#[test]
fn every_value_yaml_does_not_read_gets_quotes() {
    for value in [
        "Ort: Zimmer",
        "Ort:\tZimmer",
        "Ende:",
        "%Rest",
        "@Merle",
        "`Kode`",
    ] {
        let dir = repo();
        let chapter = "band-1/manuskript/03-c.md";
        let text = format!("---\ntitel: {value}\n---\nText\n");
        write(dir.path(), &format!("buecher/{chapter}"), &text);
        assert_eq!(convert(dir.path()).len(), 6, "{value}");
        let series = load_series(dir.path()).expect("series");
        let title = series.books[0].chapters[2].chapter.title.as_deref();
        assert_eq!(title, Some(value));
    }
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;

    let outside = tempfile::tempdir().expect("temp");
    write(outside.path(), "manuskript/01-a.md", BROKEN);
    write(outside.path(), "buch.yml", "titel: Fremd\n");
    let untouched = files(outside.path());
    for (at, target) in [
        ("buecher/fremd", ""),
        ("buecher/band-2/manuskript/02-b.md", "manuskript/01-a.md"),
        ("reihe.yml", "buch.yml"),
        ("baende", ""),
    ] {
        let dir = repo();
        symlink(outside.path().join(target), dir.path().join(at)).expect("link");
        let plan = planned(dir.path());
        assert!(
            plan.problems.iter().any(|p| p.path == Path::new(at)),
            "{at}: {:?}",
            plan.problems
        );
        let result = apply(dir.path(), &Source::default(), TITLE, &plan);
        assert_eq!(result, Err(ConvertError::Problems));
    }
    let dir = repo();
    fs::remove_dir_all(dir.path().join("buecher")).expect("remove");
    symlink(outside.path(), dir.path().join("buecher")).expect("link");
    assert!(!planned(dir.path()).problems.is_empty());
    assert_eq!(files(outside.path()), untouched);
}

#[cfg(unix)]
#[test]
fn without_the_right_to_create_files_nothing_is_changed() {
    use std::os::unix::fs::PermissionsExt;

    let dir = repo();
    let locked = dir.path().join("buecher/band-2");
    let before = files(dir.path());
    let plan = planned(dir.path());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).expect("lock");
    let writable = fs::write(locked.join("probe"), "").is_ok();
    let result = apply(dir.path(), &Source::default(), TITLE, &plan);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("unlock");
    if writable {
        return; // Runs as root, where no right is missing.
    }
    assert!(
        matches!(&result, Err(ConvertError::NotWritable { path, .. }) if path == Path::new("buecher/band-2")),
        "{result:?}"
    );
    assert_eq!(files(dir.path()), before);
}

/// Prints only numbers about a real repository. Give a copy, it is converted:
/// `WRITER_CONVERT_PROBE=<copy> cargo test -p writer-model --test convert -- --ignored --nocapture`
#[test]
#[ignore = "needs a copy of a book repository in WRITER_CONVERT_PROBE"]
fn probe_of_book_repo() {
    let root = std::env::var_os("WRITER_CONVERT_PROBE").expect("WRITER_CONVERT_PROBE");
    let root = Path::new(&root);
    let before = files(root);
    let plan = planned(root);
    println!(
        "{} Schritte, {} Probleme",
        plan.steps.len(),
        plan.problems.len()
    );
    let quoted = plan
        .steps
        .iter()
        .filter(|s| matches!(s, ConvertStep::QuoteFrontMatter { .. }))
        .count();
    apply(root, &Source::default(), TITLE, &plan).expect("convert");
    let after = files(root);
    let changed = before
        .iter()
        .filter(|(name, bytes)| {
            let new = match name.strip_prefix("buecher/") {
                Some(rest) => format!("baende/{}", rest.replace("buch.yml", "band.yml")),
                None => (*name).clone(),
            };
            after.get(&new) != Some(bytes)
        })
        .count();
    assert_eq!(changed, quoted, "only the chapters named change");
    let series = load_series(root).expect("series");
    let errors = series
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Error)
        .count();
    println!(
        "{} Bände, {errors} Fehler, {} Meldungen",
        series.books.len(),
        series.messages.len()
    );
    assert_eq!(errors, 0);
}
