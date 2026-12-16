//! Reordering chapters and scenes through the wrapper, with the outline before and after.

use std::fs;
use std::path::Path;

use writer_ffi::{
    ChapterRename, ReorderFailure, load_series, move_scene, move_scene_back, reorder_chapters,
};

const BOOK: &str = "01-band";

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

/// A small series in a temporary folder.
fn series() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let book = dir.path().join("baende").join(BOOK);
    fs::create_dir_all(book.join("manuskript")).expect("folders");
    fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("reihe.yml");
    fs::write(book.join("band.yml"), "titel: Band\n").expect("band.yml");
    fs::write(
        book.join("manuskript/01-anfang.md"),
        "---\ntitel: Anfang\nkapitel: 1\n---\n# Anfang\n\nEins.\n\n---\n\nZwei.\n",
    )
    .expect("chapter");
    fs::write(
        book.join("manuskript/02-weiter.md"),
        "---\ntitel: Weiter\nkapitel: 2\n---\nDrei.\n",
    )
    .expect("chapter");
    dir
}

/// File, `kapitel` and title of the chapters of the book.
fn chapters(root: &Path) -> Vec<(String, Option<String>, Option<String>)> {
    let outline = load_series(path_string(root)).expect("load");
    outline.books[0]
        .chapters
        .iter()
        .map(|c| (c.file.clone(), c.number.clone(), c.title.clone()))
        .collect()
}

#[test]
fn the_outline_shows_the_new_order_of_the_chapters() {
    let dir = series();
    let root = dir.path();
    let renamed = reorder_chapters(
        path_string(root),
        BOOK.into(),
        vec!["02-weiter.md".into(), "01-anfang.md".into()],
    )
    .expect("reorder");
    assert_eq!(
        renamed,
        [
            ChapterRename {
                from: "02-weiter.md".into(),
                to: "01-weiter.md".into()
            },
            ChapterRename {
                from: "01-anfang.md".into(),
                to: "02-anfang.md".into()
            },
        ]
    );
    assert_eq!(
        chapters(root),
        [
            (
                "01-weiter.md".into(),
                Some("1".into()),
                Some("Weiter".into())
            ),
            (
                "02-anfang.md".into(),
                Some("2".into()),
                Some("Anfang".into())
            ),
        ]
    );
}

#[test]
fn the_outline_shows_the_new_order_of_the_scenes() {
    let dir = series();
    let root = dir.path();
    let openings = || -> Vec<String> {
        load_series(path_string(root)).expect("load").books[0].chapters[0]
            .scenes
            .iter()
            .map(|s| s.opening.clone())
            .collect()
    };
    assert_eq!(openings(), ["Eins.", "Zwei."]);
    let moved = move_scene(
        path_string(root),
        BOOK.into(),
        "01-anfang.md".into(),
        2,
        1,
        openings(),
    )
    .expect("move");
    assert_eq!(openings(), ["Zwei.", "Eins."]);
    let back = move_scene_back(
        path_string(root),
        BOOK.into(),
        "01-anfang.md".into(),
        1,
        2,
        moved,
    )
    .expect("back");
    assert!(back.contains("Eins.\n\n---\n\nZwei."));
    assert_eq!(openings(), ["Eins.", "Zwei."]);
}

#[test]
fn failures_come_with_the_text_of_the_core() {
    let dir = series();
    let root = dir.path();
    let other = reorder_chapters(path_string(root), BOOK.into(), vec!["01-anfang.md".into()])
        .expect_err("not all chapters");
    assert!(
        matches!(other, ReorderFailure::ChangedOnDisk { .. }),
        "{other:?}"
    );
    assert!(other.to_string().contains("Gliederung"), "{other}");
    let no_book =
        reorder_chapters(path_string(root), "..".into(), Vec::new()).expect_err("no book");
    assert!(
        matches!(no_book, ReorderFailure::Refused { .. }),
        "{no_book:?}"
    );
    let stale = move_scene_back(
        path_string(root),
        BOOK.into(),
        "01-anfang.md".into(),
        1,
        2,
        "Anderer Text.\n".into(),
    )
    .expect_err("another text");
    assert!(
        matches!(stale, ReorderFailure::ChangedOnDisk { .. }),
        "{stale:?}"
    );
    let old_outline = move_scene(
        path_string(root),
        BOOK.into(),
        "01-anfang.md".into(),
        1,
        2,
        vec!["Zwei.".into(), "Eins.".into()],
    )
    .expect_err("other scenes than seen");
    assert!(
        matches!(old_outline, ReorderFailure::ChangedOnDisk { .. }),
        "{old_outline:?}"
    );
}
