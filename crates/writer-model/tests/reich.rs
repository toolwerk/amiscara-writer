//! Reads every chapter of an existing series as a check of the chapter schema.
//!
//! Ignored by default because it needs files outside the repository. Run it with the
//! folder that holds one folder per book, each with `manuskript/*.md`:
//!
//! ```sh
//! HFR_BUECHER=/pfad/zu/buecher cargo test -p writer-model -- --ignored
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use writer_model::{Severity, is_unreadable, read_chapter};

fn chapters(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let books =
        fs::read_dir(root).unwrap_or_else(|e| panic!("{} nicht lesbar: {e}", root.display()));
    for book in books.flatten() {
        let Ok(manuscript) = fs::read_dir(book.path().join("manuskript")) else {
            continue;
        };
        files.extend(
            manuscript
                .flatten()
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|e| e == "md")),
        );
    }
    files.sort();
    files
}

#[test]
#[ignore = "needs HFR_BUECHER pointing at the books of an existing series"]
fn every_chapter_of_the_series_reads() {
    let Some(root) = std::env::var_os("HFR_BUECHER") else {
        panic!("HFR_BUECHER ist nicht gesetzt: Ordner mit einem Unterordner je Band angeben.");
    };
    let files = chapters(Path::new(&root));
    assert!(
        !files.is_empty(),
        "keine Kapitel unter */manuskript/*.md gefunden"
    );

    let mut other = Vec::new();
    let mut unreadable = 0;
    for file in &files {
        let text = fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let read = read_chapter(&text);
        assert!(read.value.is_some(), "{}: kein Kapitel", file.display());
        for d in read
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
        {
            println!("{}: {d}", file.display());
            if is_unreadable(d) {
                unreadable += 1;
            } else {
                other.push(format!("{}: {d}", file.display()));
            }
        }
    }
    println!(
        "{} Kapitel gelesen, {unreadable} mit unlesbarem Front Matter",
        files.len()
    );
    assert!(other.is_empty(), "andere Fehler:\n{}", other.join("\n"));
}
