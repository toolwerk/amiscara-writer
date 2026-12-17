//! A chapter of many wide tables binds a bounded amount of memory when read and exported
//! (#215). The test binary limits the bytes it may hold; an allocation beyond aborts it.
//! It has a single test, so that no other test runs beside it.

use std::alloc::System;
use std::fs;
use std::path::Path;

use cap::Cap;
use writer_export::prose::{Block, read_prose};
use writer_export::{Layout, ManuscriptOptions, export_chapter};
use writer_model::{load_series, manuscript_text};

/// Fails every allocation beyond its limit, so that the test aborts instead of taking the
/// machine's memory.
#[global_allocator]
static ALLOCATOR: Cap<System> = Cap::new(System, usize::MAX);

/// Allows `more` bytes beyond what is held now.
fn allow(more: usize) {
    ALLOCATOR
        .set_limit(ALLOCATOR.allocated() + more)
        .expect("limit");
}

/// At most this much more is held while a chapter of 192 KB is read and exported. Without
/// the limit on table cells it was over 4 GB.
const MAX_HELD: usize = 64 * 1024 * 1024;

fn write(root: &Path, path: &str, text: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

/// Tables of 1000 columns and 500 rows of one cell each, up to 192 KB.
fn wide_tables() -> String {
    let mut text = String::from("# Kapitel\n\n");
    while text.len() < 192 * 1024 {
        text.push('|');
        text.push_str(&"a|".repeat(1000));
        text.push_str("\n|");
        text.push_str(&"-|".repeat(1000));
        text.push('\n');
        text.push_str(&"x\n".repeat(500));
        text.push('\n');
    }
    text
}

#[test]
fn many_wide_tables_bind_bounded_memory() {
    let chapter = wide_tables();

    allow(MAX_HELD);
    let manuscript = manuscript_text(&chapter);
    let prose = read_prose(&manuscript);
    assert!(!prose.blocks.iter().any(|b| matches!(b, Block::Table(_))));
    drop((manuscript, prose));

    allow(usize::MAX / 2);
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    write(dir.path(), "baende/b/manuskript/01.md", &chapter);
    let series = load_series(dir.path()).expect("series");
    let options = ManuscriptOptions {
        layout: Layout::NormPage,
        author: None,
    };
    allow(MAX_HELD);
    let exported = export_chapter(&series, "b", "01.md", &options).expect("export");
    drop(exported);
    allow(usize::MAX / 2);

    // Ordinary tables stay tables.
    let small = "# Kapitel\n\n|a|b|\n|-|-|\n|1|2|\n";
    let prose = read_prose(&manuscript_text(small));
    assert!(prose.blocks.iter().any(|b| matches!(b, Block::Table(_))));
}
