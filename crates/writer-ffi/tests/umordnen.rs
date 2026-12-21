//! Reordering chapters and scenes through the wrapper, with the outline before and after.

use std::fs;
use std::path::Path;

use writer_ffi::{
    ChapterRename, RenumberedChapter, ReorderFailure, ScenePlace, load_series, move_chapter,
    move_scene, move_scene_back, move_scene_to, reorder_chapters, reorder_chapters_back,
    undo_move_chapter, undo_text_steps,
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
        renamed.renames,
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
fn the_sources_in_the_almanac_follow_and_come_back() {
    let dir = series();
    let root = dir.path();
    fs::write(
        root.join("baende").join(BOOK).join("band.yml"),
        "titel: Band\nband: 1\n",
    )
    .expect("band.yml");
    let events = root.join("almanach/ereignisse");
    fs::create_dir_all(&events).expect("folders");
    let storm = "---\nname: Sturm\nquelle: [\"Band 1, Kapitel 2\"]\n---\n";
    let fire = "---\nname: Brand\nquelle: \"Band 1,\\x20Kapitel 2\"\n---\n";
    fs::write(events.join("sturm.md"), storm).expect("entry");
    fs::write(events.join("brand.md"), fire).expect("entry");
    let read = |name: &str| fs::read_to_string(events.join(name)).expect("read");
    let done = reorder_chapters(
        path_string(root),
        BOOK.into(),
        vec!["02-weiter.md".into(), "01-anfang.md".into()],
    )
    .expect("reorder");
    assert_eq!(done.sources_changed, ["Sturm"]);
    assert_eq!(done.sources_kept.len(), 1);
    assert_eq!(done.sources_kept[0].name, "Brand");
    assert_eq!(read("sturm.md"), storm.replace("Kapitel 2", "Kapitel 1"));
    let back = reorder_chapters_back(
        path_string(root),
        BOOK.into(),
        vec!["02-anfang.md".into(), "01-weiter.md".into()],
        done.sources_kept,
    )
    .expect("back");
    assert_eq!(back.sources_kept, []);
    assert_eq!(read("sturm.md"), storm);
    assert_eq!(read("brand.md"), fire);
}

#[test]
fn a_chapter_goes_into_another_book_and_back() {
    let dir = series();
    let root = dir.path();
    let other = root.join("baende/02-band");
    fs::create_dir_all(other.join("manuskript")).expect("folders");
    fs::write(other.join("band.yml"), "titel: Zwei\nband: 2\n").expect("band.yml");
    fs::write(
        other.join("manuskript/01-ebbe.md"),
        "---\nkapitel: 1\n---\nEbbe.\n",
    )
    .expect("chapter");
    let before = chapters(root);
    let done = move_chapter(
        path_string(root),
        BOOK.into(),
        "01-anfang.md".into(),
        "02-band".into(),
        vec!["01-ebbe.md".into()],
        Some(0),
    )
    .expect("move");
    assert_eq!(done.to_file, "01-anfang.md");
    assert_eq!(
        done.to_renames,
        [ChapterRename {
            from: "01-ebbe.md".into(),
            to: "02-ebbe.md".into()
        }]
    );
    assert_eq!(
        chapters(root),
        [(
            "01-weiter.md".into(),
            Some("1".into()),
            Some("Weiter".into())
        )]
    );
    let told = |list: &[RenumberedChapter]| -> Vec<(String, String)> {
        let mut names: Vec<_> = list
            .iter()
            .map(|c| (c.book_folder.clone(), c.file.clone()))
            .collect();
        names.sort();
        names
    };
    let mut expected = [
        (BOOK.to_owned(), "01-weiter.md".to_owned()),
        ("02-band".to_owned(), "02-ebbe.md".to_owned()),
    ];
    expected.sort();
    assert_eq!(told(&done.renumbered), expected);
    // Also after a way through the app, which only keeps the record.
    let undone = undo_move_chapter(path_string(root), done.clone()).expect("undo");
    assert_eq!(undone.sources_kept, []);
    let mut expected = [
        (BOOK.to_owned(), "02-weiter.md".to_owned()),
        ("02-band".to_owned(), "01-ebbe.md".to_owned()),
    ];
    expected.sort();
    assert_eq!(told(&undone.renumbered), expected);
    assert_eq!(chapters(root), before);
    assert!(other.join("manuskript/01-ebbe.md").exists());
    assert!(matches!(
        undo_move_chapter(path_string(root), done),
        Err(ReorderFailure::ChangedOnDisk { .. })
    ));
}

#[test]
fn without_a_place_a_chapter_goes_before_the_one_without_a_number() {
    let dir = series();
    let root = dir.path();
    let other = root.join("baende/02-band");
    fs::create_dir_all(other.join("manuskript")).expect("folders");
    fs::write(other.join("band.yml"), "titel: Zwei\nband: 2\n").expect("band.yml");
    for file in ["01-ebbe.md", "anhang.md"] {
        fs::write(other.join("manuskript").join(file), "Text.\n").expect("chapter");
    }
    let done = move_chapter(
        path_string(root),
        BOOK.into(),
        "01-anfang.md".into(),
        "02-band".into(),
        vec!["01-ebbe.md".into(), "anhang.md".into()],
        None,
    )
    .expect("move");
    assert_eq!(done.to_files, ["01-ebbe.md", "02-anfang.md", "anhang.md"]);
    assert_eq!(done.to_renames, []);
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

#[test]
fn a_scene_moves_into_the_next_chapter_and_back() {
    let dir = series();
    let root = dir.path();
    let openings = |chapter: usize| -> Vec<String> {
        load_series(path_string(root)).expect("load").books[0].chapters[chapter]
            .scenes
            .iter()
            .map(|s| s.opening.clone())
            .collect()
    };
    let place = |file: &str, scene: u32, chapter: usize| ScenePlace {
        book_folder: BOOK.into(),
        file: file.into(),
        scene,
        openings: openings(chapter),
    };
    let steps = move_scene_to(
        path_string(root),
        place("01-anfang.md", 1, 0),
        place("02-weiter.md", 2, 1),
    )
    .expect("move");
    assert_eq!(openings(0), ["Zwei."]);
    assert_eq!(openings(1), ["Drei.", "Eins."]);
    assert_eq!(steps.len(), 2);

    // The only scene left does not leave its chapter.
    let failure = move_scene_to(
        path_string(root),
        place("01-anfang.md", 1, 0),
        place("02-weiter.md", 1, 1),
    )
    .expect_err("last scene");
    assert!(
        matches!(failure, ReorderFailure::Refused { .. }),
        "{failure:?}"
    );

    undo_text_steps(path_string(root), steps).expect("back");
    assert_eq!(openings(0), ["Eins.", "Zwei."]);
    assert_eq!(openings(1), ["Drei."]);
}
