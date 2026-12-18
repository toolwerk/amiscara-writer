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

/// At most this much more is held while a chapter of about 125 KB is read and exported.
/// Without the limit on table cells it would be some 3 GB.
const MAX_HELD: usize = 64 * 1024 * 1024;

fn write(root: &Path, path: &str, text: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

/// 25 tables of 1000 columns and 500 rows of one cell each, behind a reference without
/// definition and a comment, so that every reader parses it. They stay below the limit on
/// marks (#272), above which the text would not be read as Markdown at all.
fn wide_tables() -> String {
    let mut text = String::from("# Kapitel\n\nSiehe [Hafen].\n\n<!-- Notiz -->\n\n");
    for _ in 0..25 {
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
    assert_eq!(writer_markdown::too_many_marks(&chapter), None);

    allow(MAX_HELD);
    let manuscript = manuscript_text(&chapter);
    let prose = read_prose(&manuscript);
    assert!(!prose.blocks.iter().any(|b| matches!(b, Block::Table(_))));
    drop((manuscript, prose));

    // The other readers of the core, each on its own.
    allow(MAX_HELD);
    let labels = writer_markdown::unresolved_labels(&chapter);
    assert_eq!(labels, ["Hafen"]);
    allow(MAX_HELD);
    assert!(writer_markdown::reference_definitions(&chapter, &labels).is_empty());
    allow(MAX_HELD);
    assert_eq!(writer_markdown::hidden_blocks(&chapter).len(), 1);
    allow(MAX_HELD);
    assert!(writer_markdown::parse(&chapter).tables.is_empty());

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

    // Ordinary tables stay tables, in the export too: their cells are set apart by tabs.
    let small = "# Kapitel\n\n|a|b|\n|-|-|\n|eins|zwei|\n";
    let prose = read_prose(&manuscript_text(small));
    assert!(prose.blocks.iter().any(|b| matches!(b, Block::Table(_))));
    write(dir.path(), "baende/b/manuskript/01.md", small);
    let series = load_series(dir.path()).expect("series");
    let exported = export_chapter(&series, "b", "01.md", &options).expect("export");
    assert!(exported.rtf.contains("eins\\tab zwei"), "{}", exported.rtf);
}
