//! Workspace with 5,000 Markdown files in 50 subfolders.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use writer_workspace::{ReplaceQuery, ReplaceSelection, SearchQuery, Workspace};

const FOLDERS: usize = 50;
const FILES_PER_FOLDER: usize = 100;
const UNIQUE_WORD: &str = "Zwiebelturmgeländer";
const UNIQUE_FILE: &str = "Ordner 37/Notiz 42.md";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "amiscara-writer-workspace-large-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes 5,000 files of about 2 KB each; the unique word is only in
/// `UNIQUE_FILE`, "Absatz" is in every file.
fn build(root: &Path) {
    let paragraph = "Absatz mit gewöhnlichem Text über Häuser, Gärten und Straßen. ";
    let body = paragraph.repeat(30);
    for folder in 0..FOLDERS {
        let dir = root.join(format!("Ordner {folder}"));
        fs::create_dir_all(&dir).expect("folder");
        for file in 0..FILES_PER_FOLDER {
            let name = format!("Notiz {file}.md");
            let mut text = format!("# Notiz {folder}-{file}\n\n{body}\n");
            if Path::new(&format!("Ordner {folder}")).join(&name) == Path::new(UNIQUE_FILE) {
                text.push_str(&format!("Hier steht das {UNIQUE_WORD}.\n"));
            }
            fs::write(dir.join(name), text).expect("file");
        }
    }
}

fn query(text: &str, limit: usize) -> SearchQuery {
    SearchQuery {
        text: text.to_owned(),
        case_sensitive: false,
        limit,
    }
}

#[test]
fn large_folder_read_quick_open_and_search() {
    let dir = TempDir::new("functional");
    build(&dir.0);
    let ws = Workspace::open(&dir.0).expect("open");

    assert_eq!(ws.markdown_files().len(), FOLDERS * FILES_PER_FOLDER);
    assert_eq!(ws.children(Path::new("")).len(), FOLDERS);
    assert_eq!(ws.children(Path::new("Ordner 0")).len(), FILES_PER_FOLDER);

    let hits = ws.quick_open("ordner37/notiz42", 5);
    assert_eq!(hits[0].path, Path::new(UNIQUE_FILE), "{hits:?}");

    let unique = ws.search(&query(&UNIQUE_WORD.to_uppercase(), 100));
    assert_eq!(unique.hits.len(), 1);
    assert_eq!(unique.hits[0].path, Path::new(UNIQUE_FILE));
    assert!(!unique.truncated);

    let common = ws.search(&query("absatz", 1000));
    assert_eq!(common.hits.len(), 1000);
    assert!(common.truncated);
    assert_eq!(common.skipped_files, 0);
}

#[test]
fn large_folder_replace_and_undo() {
    let dir = TempDir::new("replace");
    build(&dir.0);
    let ws = Workspace::open(&dir.0).expect("open");
    let unique_path = dir.0.join(UNIQUE_FILE);
    let original = fs::read(&unique_path).expect("read");

    let q = ReplaceQuery {
        pattern: "(Zwiebel)turm(geländer)".to_owned(),
        regex: true,
        case_sensitive: false,
        replacement: "${1}dach$2".to_owned(),
        limit: 1000,
    };
    let preview = ws.preview_replace(&q).expect("preview");
    assert!(!preview.truncated);
    assert_eq!(preview.skipped_files, 0);
    assert_eq!(preview.files.len(), 1);
    let file = &preview.files[0];
    assert_eq!(file.path, Path::new(UNIQUE_FILE));
    assert_eq!(file.hits.len(), 1);
    assert_eq!(file.hits[0].replacement, "Zwiebeldachgeländer");

    let outcomes = ws
        .replace(
            &q,
            &[ReplaceSelection {
                path: file.path.clone(),
                content_hash: file.content_hash,
                query_hash: preview.query_hash,
                hits: vec![0],
            }],
        )
        .expect("replace");
    assert_eq!(outcomes[0].result, Ok(1));
    let replaced = fs::read_to_string(&unique_path).expect("read");
    assert!(replaced.contains("Hier steht das Zwiebeldachgeländer."));

    ws.undo_replace(Path::new(UNIQUE_FILE)).expect("undo");
    assert_eq!(fs::read(&unique_path).expect("read"), original);
}

/// Times for the record. Only meaningful with `--release`:
/// `cargo test -p writer-workspace --release -- --ignored --nocapture`
#[test]
#[ignore = "timing, run by hand with --release"]
fn large_folder_timings() {
    let dir = TempDir::new("timings");
    build(&dir.0);

    let started = Instant::now();
    let ws = Workspace::open(&dir.0).expect("open");
    let read = started.elapsed();

    let started = Instant::now();
    let hits = ws.quick_open("ordner37/notiz42", 20);
    let quick_open = started.elapsed();
    assert!(!hits.is_empty());

    let started = Instant::now();
    let result = ws.search(&query(UNIQUE_WORD, 1000));
    let search = started.elapsed();
    assert_eq!(result.hits.len(), 1);

    println!("5000 Dateien: Einlesen {read:?}, Schnellöffnen {quick_open:?}, Suche {search:?}");
    assert!(read.as_secs_f64() < 2.0, "Einlesen {read:?}");
    assert!(search.as_secs_f64() < 1.0, "Suche {search:?}");
}
