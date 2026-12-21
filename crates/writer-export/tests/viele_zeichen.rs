//! A chapter of very many line breaks or punctuation marks binds a bounded amount of
//! memory when read, loaded and exported (#272): above the limit on marks it is plain
//! text. The test binary limits the bytes it may hold; an allocation beyond aborts it.
//! It has a single test, so that no other test runs beside it.

use std::alloc::System;
use std::fs;
use std::path::Path;

use cap::Cap;
use writer_export::prose::{Block, Inline, read_prose};
use writer_export::{Layout, ManuscriptOptions, export_chapter};
use writer_model::{MAX_MARKDOWN_BYTES, load_series, manuscript_text};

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

/// At most this much more is held while a chapter of almost 4 MB is read, loaded or
/// exported. Without the limit on marks it was over 1 GB.
const MAX_HELD: usize = 64 * 1024 * 1024;

fn write(root: &Path, path: &str, text: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

/// `unit` repeated up to just below the size limit, behind a heading, a reference
/// without definition and a comment, so that every reader would parse it.
fn chapter(unit: &str) -> String {
    let mut text = String::from("# Kapitel\n\nSiehe [Hafen].\n\n<!-- Notiz -->\n\n");
    let size = usize::try_from(MAX_MARKDOWN_BYTES).expect("size") - 1024;
    text.push_str(&unit.repeat((size - text.len()) / unit.len()));
    text
}

#[test]
fn many_marks_bind_bounded_memory() {
    allow(usize::MAX / 2);
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    let options = ManuscriptOptions {
        layout: Layout::NormPage,
        author: None,
    };

    // Very many short and empty lines, one long line of emphasis, very many link
    // definitions, and a run of `w`, each of which could start an address.
    for unit in ["x\n", "\n", "*a* ", "[a]: b\n", "w"] {
        let text = chapter(unit);
        assert!(writer_markdown::too_many_marks(&text).is_some());

        allow(MAX_HELD);
        let manuscript = manuscript_text(&text);
        assert!(!manuscript.contains("Notiz"));
        let prose = read_prose(&manuscript);
        assert!(
            matches!(prose.blocks.as_slice(), [Block::Paragraph(p)] if matches!(p.as_slice(), [Inline::Text(_)]))
        );
        drop((manuscript, prose));

        // The other readers of the core, each on its own.
        allow(MAX_HELD);
        assert!(writer_markdown::unresolved_labels(&text).is_empty());
        allow(MAX_HELD);
        assert!(writer_markdown::reference_definitions(&text, &["Hafen".to_owned()]).is_empty());
        allow(MAX_HELD);
        assert!(writer_markdown::hidden_blocks(&text).is_empty());
        allow(MAX_HELD);
        assert!(writer_markdown::parse(&text).headings.is_empty());
        allow(MAX_HELD);
        assert!(writer_markdown::relink::targets(&text).is_empty());

        allow(usize::MAX / 2);
        write(dir.path(), "baende/b/manuskript/01.md", &text);
        write(dir.path(), "almanach/orte/ort.md", &text);
        allow(MAX_HELD);
        let series = load_series(dir.path()).expect("series");
        let exported = export_chapter(&series, "b", "01.md", &options).expect("export");
        assert!(!exported.rtf.contains("Notiz"));
        drop((series, exported, text));
        allow(usize::MAX / 2);
    }

    // Below the limit a chapter is Markdown.
    let small = "# Kapitel\n\nText *betont*.\n";
    let prose = read_prose(&manuscript_text(small));
    assert!(matches!(prose.blocks.first(), Some(Block::Heading { .. })));
}
