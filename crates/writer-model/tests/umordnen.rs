//! Reordering chapters and scenes in the files of a series, only in temporary folders.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use writer_model::testdaten::reihe_pfad;
use writer_model::{
    ExpectedChapter, KeptSource, ReorderError, Reordered, load_series, move_scene,
    reorder_chapters, reorder_chapters_back,
};

const BOOK: &str = "01-band";

/// The scenes of [`SCENES`] as the outline shows them.
fn seen() -> Vec<String> {
    ["Eins.", "Zwei.", "Drei."].map(String::from).to_vec()
}

/// A series with one book and the chapters `files` (name and text) in a temporary folder.
fn series(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let manuscript = dir.path().join("baende").join(BOOK).join("manuskript");
    fs::create_dir_all(&manuscript).expect("folders");
    fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("reihe.yml");
    fs::write(
        dir.path().join("baende").join(BOOK).join("band.yml"),
        "titel: Band\n",
    )
    .expect("band.yml");
    for (name, text) in files {
        fs::write(manuscript.join(name), text).expect("chapter");
    }
    dir
}

fn manuscript(root: &Path) -> PathBuf {
    root.join("baende").join(BOOK).join("manuskript")
}

/// Every file of the folder with its bytes.
fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(folder)
        .expect("read dir")
        .map(|item| {
            let item = item.expect("item");
            let name = item.file_name().to_string_lossy().into_owned();
            let bytes = fs::read(item.path()).unwrap_or_default();
            (name, bytes)
        })
        .collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|&n| n.to_owned()).collect()
}

fn text(root: &Path, name: &str) -> String {
    fs::read_to_string(manuscript(root).join(name)).expect("read")
}

/// The chapters of the first book as the loader lists them: file and `kapitel`.
fn outline(root: &Path) -> Vec<(String, Option<String>)> {
    let folder = load_series(root).expect("load");
    folder.books[0]
        .chapters
        .iter()
        .map(|c| (c.file.clone(), c.chapter.number.clone()))
        .collect()
}

fn four_chapters() -> tempfile::TempDir {
    series(&[
        ("00-prolog.md", "---\nkapitel: Prolog\n---\nVorher.\n"),
        (
            "01-ankunft.md",
            "---\ntitel: Ankunft\nkapitel: 1 # eins\n---\nAnkunft.\n",
        ),
        ("02-flut.md", "Ohne Front Matter.\n"),
        (
            "03-abschied.md",
            "---\nkapitel: 2\ntags: [a]\n---\nAbschied.\n",
        ),
    ])
}

#[test]
fn names_and_numbers_follow_the_new_order() {
    let dir = four_chapters();
    let root = dir.path();
    let renamed = reorder_chapters(
        root,
        BOOK,
        &names(&[
            "00-prolog.md",
            "03-abschied.md",
            "01-ankunft.md",
            "02-flut.md",
        ]),
    )
    .expect("reorder");
    assert_eq!(
        renamed.renames,
        [
            ("03-abschied.md".to_owned(), "01-abschied.md".to_owned()),
            ("01-ankunft.md".to_owned(), "02-ankunft.md".to_owned()),
            ("02-flut.md".to_owned(), "03-flut.md".to_owned()),
        ]
    );
    assert_eq!(
        outline(root),
        [
            ("00-prolog.md".to_owned(), Some("Prolog".to_owned())),
            ("01-abschied.md".to_owned(), Some("1".to_owned())),
            ("02-ankunft.md".to_owned(), Some("2".to_owned())),
            ("03-flut.md".to_owned(), None),
        ]
    );
    // Only the line of the number changed.
    assert_eq!(
        text(root, "01-abschied.md"),
        "---\nkapitel: 1\ntags: [a]\n---\nAbschied.\n"
    );
    assert_eq!(
        text(root, "02-ankunft.md"),
        "---\ntitel: Ankunft\nkapitel: 2 # eins\n---\nAnkunft.\n"
    );
    assert_eq!(text(root, "03-flut.md"), "Ohne Front Matter.\n");
    assert_eq!(files(&manuscript(root)).len(), 4);
}

/// Gives every chapter a time of its own, long ago, and returns them by file name.
fn age(root: &Path) -> BTreeMap<String, SystemTime> {
    let folder = manuscript(root);
    let mut times = BTreeMap::new();
    for (hours, name) in files(&folder).into_keys().enumerate() {
        let time =
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + 3600 * hours as u64);
        let file = fs::File::options().write(true).open(folder.join(&name));
        file.and_then(|f| f.set_modified(time)).expect("set time");
        times.insert(name, time);
    }
    times
}

fn modified(root: &Path, name: &str) -> SystemTime {
    fs::metadata(manuscript(root).join(name))
        .and_then(|data| data.modified())
        .expect("time")
}

#[test]
fn renumbered_chapters_tell_when_they_changed_before_and_have_a_new_time() {
    let dir = four_chapters();
    let root = dir.path();
    let times = age(root);
    let order = names(&[
        "00-prolog.md",
        "03-abschied.md",
        "01-ankunft.md",
        "02-flut.md",
    ]);
    let done = reorder_chapters(root, BOOK, &order).expect("reorder");
    let told: BTreeMap<_, _> = done
        .renumbered
        .iter()
        .map(|c| (c.file.as_str(), c))
        .collect();
    assert_eq!(
        told.keys().copied().collect::<Vec<_>>(),
        ["01-abschied.md", "02-ankunft.md"],
        "only the files written anew"
    );
    for (new, old) in [
        ("01-abschied.md", "03-abschied.md"),
        ("02-ankunft.md", "01-ankunft.md"),
    ] {
        assert_eq!(told[new].book, BOOK);
        assert_eq!(told[new].before, times[old], "{new}");
        assert_eq!(told[new].after, modified(root, new), "{new}");
        assert!(told[new].after > times[old], "a new time on the disk");
    }
    // Only renamed or not touched: the time on the disk is the old one.
    assert_eq!(modified(root, "03-flut.md"), times["02-flut.md"]);
    assert_eq!(modified(root, "00-prolog.md"), times["00-prolog.md"]);

    let order = names(&[
        "00-prolog.md",
        "02-ankunft.md",
        "03-flut.md",
        "01-abschied.md",
    ]);
    let back = reorder_chapters_back(root, BOOK, &order, &[]).expect("back");
    assert_eq!(back.renumbered.len(), 2);
    for chapter in &back.renumbered {
        let first = done
            .renumbered
            .iter()
            .find(|c| c.file[2..] == chapter.file[2..]);
        assert_eq!(
            first.map(|c| c.after),
            Some(chapter.before),
            "goes on from the first"
        );
        assert_eq!(chapter.after, modified(root, &chapter.file));
    }
}

#[test]
fn the_old_order_brings_every_byte_back() {
    let dir = four_chapters();
    let root = dir.path();
    let before = files(&manuscript(root));
    reorder_chapters(
        root,
        BOOK,
        &names(&[
            "03-abschied.md",
            "00-prolog.md",
            "01-ankunft.md",
            "02-flut.md",
        ]),
    )
    .expect("reorder");
    assert_ne!(files(&manuscript(root)), before);
    // The old order, in the names the chapters have now.
    reorder_chapters(
        root,
        BOOK,
        &names(&[
            "01-prolog.md",
            "02-ankunft.md",
            "03-flut.md",
            "00-abschied.md",
        ]),
    )
    .expect("back");
    assert_eq!(files(&manuscript(root)), before);
}

#[test]
fn chapters_with_the_same_rest_swap_names_and_keep_their_text() {
    let dir = series(&[
        ("01-kapitel.md", "---\nkapitel: 1\n---\nErstes.\n"),
        ("02-kapitel.md", "---\nkapitel: 2\n---\nZweites.\n"),
        ("03-kapitel.md", "---\nkapitel: 3\n---\nDrittes.\n"),
    ]);
    let root = dir.path();
    let before = files(&manuscript(root));
    reorder_chapters(
        root,
        BOOK,
        &names(&["03-kapitel.md", "01-kapitel.md", "02-kapitel.md"]),
    )
    .expect("reorder");
    assert_eq!(
        text(root, "01-kapitel.md"),
        "---\nkapitel: 1\n---\nDrittes.\n"
    );
    assert_eq!(
        text(root, "02-kapitel.md"),
        "---\nkapitel: 2\n---\nErstes.\n"
    );
    assert_eq!(
        text(root, "03-kapitel.md"),
        "---\nkapitel: 3\n---\nZweites.\n"
    );
    assert_eq!(files(&manuscript(root)).len(), 3, "no waiting name is left");
    reorder_chapters(
        root,
        BOOK,
        &names(&["02-kapitel.md", "03-kapitel.md", "01-kapitel.md"]),
    )
    .expect("back");
    assert_eq!(files(&manuscript(root)), before);
}

#[test]
fn encoding_and_line_endings_of_a_renumbered_chapter_stay() {
    let dir = series(&[("02-b.md", "Zwei.\n")]);
    let root = dir.path();
    // UTF-8 with byte order mark and CRLF.
    let first = "\u{feff}---\r\nkapitel: 1\r\n---\r\nÄrger über Öl.\r\n";
    fs::write(manuscript(root).join("01-a.md"), first).expect("write");
    fs::write(
        manuscript(root).join("03-c.md"),
        "---\nkapitel: 7\n---\nDrei.\n",
    )
    .expect("write");
    reorder_chapters(root, BOOK, &names(&["03-c.md", "02-b.md", "01-a.md"])).expect("reorder");
    assert_eq!(
        text(root, "03-a.md"),
        "\u{feff}---\r\nkapitel: 7\r\n---\r\nÄrger über Öl.\r\n"
    );
    assert_eq!(text(root, "01-c.md"), "---\nkapitel: 1\n---\nDrei.\n");
}

#[test]
fn the_same_order_writes_nothing() {
    let dir = four_chapters();
    let root = dir.path();
    let before = files(&manuscript(root));
    let order = names(&[
        "00-prolog.md",
        "01-ankunft.md",
        "02-flut.md",
        "03-abschied.md",
    ]);
    assert_eq!(
        reorder_chapters(root, BOOK, &order),
        Ok(Reordered::default())
    );
    assert_eq!(files(&manuscript(root)), before);
}

#[test]
fn what_cannot_be_done_safely_is_refused_and_nothing_is_written() {
    let dir = four_chapters();
    let root = dir.path();
    let folder = manuscript(root);
    fs::write(folder.join("anhang.md"), "Anhang.\n").expect("write");
    fs::create_dir(folder.join("01-flut.md")).expect("folder in the way");
    let before = files(&folder);
    let all = [
        "00-prolog.md",
        "01-ankunft.md",
        "02-flut.md",
        "03-abschied.md",
        "anhang.md",
    ];

    // A chapter the book does not have, and one missing in the order.
    let mut other = names(&all);
    other[0] = "09-fremd.md".into();
    assert_eq!(
        reorder_chapters(root, BOOK, &other),
        Err(ReorderError::Changed)
    );
    assert_eq!(
        reorder_chapters(root, BOOK, &names(&all[..4])),
        Err(ReorderError::Changed)
    );
    // A name without a number would have to change.
    let mut order = names(&all);
    order.swap(3, 4);
    assert_eq!(
        reorder_chapters(root, BOOK, &order),
        Err(ReorderError::NoNumber("anhang.md".into()))
    );
    // Something else lies at a new name.
    let mut order = names(&all);
    order.swap(1, 2);
    assert_eq!(
        reorder_chapters(root, BOOK, &order),
        Err(ReorderError::Taken("01-flut.md".into()))
    );
    // Names that are no plain names.
    for book in ["", "..", "a/b", ".versteckt"] {
        assert_eq!(
            reorder_chapters(root, book, &names(&all)),
            Err(ReorderError::NoBook)
        );
    }
    assert_eq!(
        reorder_chapters(root, "02-fehlt", &names(&all)),
        Err(ReorderError::NoBook)
    );
    assert_eq!(files(&folder), before);
}

#[test]
fn an_unusual_number_refuses_the_whole_change() {
    let dir = series(&[
        ("01-a.md", "---\nkapitel: 1\nkapitel: 1\n---\nEins.\n"),
        ("02-b.md", "---\nkapitel: 2\n---\nZwei.\n"),
    ]);
    let root = dir.path();
    let before = files(&manuscript(root));
    // The loader takes the first of the two fields, so the number would have to change.
    assert_eq!(
        reorder_chapters(root, BOOK, &names(&["02-b.md", "01-a.md"])),
        Err(ReorderError::Number("01-a.md".into()))
    );
    assert_eq!(files(&manuscript(root)), before);
}

#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    use std::os::unix::fs::symlink;

    let outside = tempfile::tempdir().expect("temp");
    fs::write(
        outside.path().join("fremd.md"),
        "---\nkapitel: 9\n---\nFremd.\n",
    )
    .expect("write");

    // A link among the chapters is no chapter: it stays, and its target is not touched.
    let dir = four_chapters();
    let root = dir.path();
    symlink(
        outside.path().join("fremd.md"),
        manuscript(root).join("04-link.md"),
    )
    .expect("link");
    reorder_chapters(
        root,
        BOOK,
        &names(&[
            "03-abschied.md",
            "00-prolog.md",
            "01-ankunft.md",
            "02-flut.md",
        ]),
    )
    .expect("reorder without the link");
    assert!(manuscript(root).join("04-link.md").is_symlink());
    assert_eq!(
        fs::read_to_string(outside.path().join("fremd.md")).expect("read"),
        "---\nkapitel: 9\n---\nFremd.\n"
    );
    assert_eq!(
        move_scene(
            root,
            BOOK,
            "04-link.md",
            1,
            1,
            ExpectedChapter::Openings(&seen())
        ),
        Err(ReorderError::Link("04-link.md".into()))
    );

    // A link at a name a chapter would get is in the way.
    let dir = four_chapters();
    let root = dir.path();
    symlink(
        outside.path().join("fremd.md"),
        manuscript(root).join("01-flut.md"),
    )
    .expect("link");
    assert_eq!(
        reorder_chapters(
            root,
            BOOK,
            &names(&[
                "00-prolog.md",
                "02-flut.md",
                "01-ankunft.md",
                "03-abschied.md"
            ]),
        ),
        Err(ReorderError::Taken("01-flut.md".into()))
    );

    // A folder `manuskript` that is a link is not entered.
    let dir = tempfile::tempdir().expect("temp");
    let book = dir.path().join("baende").join(BOOK);
    fs::create_dir_all(&book).expect("folders");
    let real = four_chapters();
    symlink(manuscript(real.path()), book.join("manuskript")).expect("link");
    let before = files(&manuscript(real.path()));
    assert_eq!(
        reorder_chapters(
            dir.path(),
            BOOK,
            &names(&[
                "03-abschied.md",
                "00-prolog.md",
                "01-ankunft.md",
                "02-flut.md"
            ]),
        ),
        Err(ReorderError::Link("manuskript".into()))
    );
    assert_eq!(
        move_scene(
            dir.path(),
            BOOK,
            "01-ankunft.md",
            1,
            1,
            ExpectedChapter::Openings(&seen())
        ),
        Err(ReorderError::Link("manuskript".into()))
    );
    assert_eq!(files(&manuscript(real.path())), before);
}

#[test]
fn a_failure_in_the_middle_takes_everything_back() {
    let dir = series(&[
        ("01-kapitel.md", "---\nkapitel: 1\n---\nErstes.\n"),
        ("02-kapitel.md", "---\nkapitel: 2\n---\nZweites.\n"),
    ]);
    let root = dir.path();
    let folder = manuscript(root);
    // The two chapters swap their names, so one has to wait under another name, and
    // every such name is taken: the numbers are written, then renaming fails.
    fs::write(folder.join("01-kapitel.umordnen.md"), "Rest.\n").expect("write");
    for n in 2..=100 {
        fs::write(
            folder.join(format!("01-kapitel.umordnen-{n}.md")),
            "Rest.\n",
        )
        .expect("write");
    }
    let before = files(&folder);
    let mut order: Vec<String> = outline(root).into_iter().map(|(file, _)| file).collect();
    let first = order
        .iter()
        .position(|f| f == "01-kapitel.md")
        .expect("first");
    let second = order
        .iter()
        .position(|f| f == "02-kapitel.md")
        .expect("second");
    order.swap(first, second);
    assert_eq!(
        reorder_chapters(root, BOOK, &order),
        Err(ReorderError::Taken("01-kapitel.umordnen.md".into()))
    );
    assert_eq!(files(&folder), before);
}

#[cfg(unix)]
#[test]
fn a_folder_without_the_right_to_create_files_is_refused_before_any_write() {
    use std::os::unix::fs::PermissionsExt;

    let dir = four_chapters();
    let root = dir.path();
    let folder = manuscript(root);
    fs::write(folder.join("04-szenen.md"), SCENES).expect("write");
    let before = files(&folder);
    // The files themselves could still be written in place, which is not safe.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("lock");
    let chapters = reorder_chapters(
        root,
        BOOK,
        &names(&[
            "00-prolog.md",
            "03-abschied.md",
            "01-ankunft.md",
            "02-flut.md",
            "04-szenen.md",
        ]),
    );
    let scene = move_scene(
        root,
        BOOK,
        "04-szenen.md",
        1,
        2,
        ExpectedChapter::Openings(&seen()),
    );
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("unlock");
    assert!(
        matches!(chapters, Err(ReorderError::Write(_))),
        "{chapters:?}"
    );
    assert!(matches!(scene, Err(ReorderError::Write(_))), "{scene:?}");
    assert_eq!(files(&folder), before);
}

const SCENES: &str = "---\ntitel: A\n---\n# Titel\n\nEins.\n\n---\n\nZwei.\n\n---\n\nDrei.\n\n## Werkstatt\n\n- Notiz\n";

#[test]
fn a_scene_moves_in_the_file_and_back() {
    let dir = series(&[("01-a.md", SCENES)]);
    let root = dir.path();
    let moved = move_scene(
        root,
        BOOK,
        "01-a.md",
        3,
        1,
        ExpectedChapter::Openings(&seen()),
    )
    .expect("move");
    assert_eq!(
        moved,
        "---\ntitel: A\n---\n# Titel\n\nDrei.\n\n---\n\nEins.\n\n---\n\nZwei.\n\n## Werkstatt\n\n- Notiz\n"
    );
    assert_eq!(text(root, "01-a.md"), moved);
    let back =
        move_scene(root, BOOK, "01-a.md", 1, 3, ExpectedChapter::Text(&moved)).expect("back");
    assert_eq!(back, SCENES);
    assert_eq!(text(root, "01-a.md"), SCENES);
}

#[test]
fn a_scene_moves_with_byte_order_mark_and_crlf() {
    let dir = series(&[]);
    let root = dir.path();
    let original = format!("\u{feff}{}", SCENES.replace('\n', "\r\n"));
    fs::write(manuscript(root).join("01-a.md"), &original).expect("write");
    let moved = move_scene(
        root,
        BOOK,
        "01-a.md",
        1,
        2,
        ExpectedChapter::Openings(&seen()),
    )
    .expect("move");
    assert!(moved.starts_with("---\ntitel: A\n---\n# Titel\n\nZwei.\n\n---\n\nEins.\n"));
    let on_disk = text(root, "01-a.md");
    assert!(on_disk.starts_with('\u{feff}'));
    assert_eq!(
        on_disk.matches("\r\n").count(),
        on_disk.matches('\n').count()
    );
    move_scene(root, BOOK, "01-a.md", 2, 1, ExpectedChapter::Text(&moved)).expect("back");
    assert_eq!(text(root, "01-a.md"), original);
}

#[test]
fn a_scene_does_not_move_if_the_outline_is_older_than_the_file() {
    // The author saw three scenes; meanwhile a new one stands before them.
    let now = SCENES.replace("Eins.", "Neu.\n\n---\n\nEins.");
    let dir = series(&[("01-a.md", &now)]);
    let root = dir.path();
    assert_eq!(
        move_scene(
            root,
            BOOK,
            "01-a.md",
            3,
            1,
            ExpectedChapter::Openings(&seen())
        ),
        Err(ReorderError::Changed)
    );
    assert_eq!(text(root, "01-a.md"), now);
}

#[test]
fn a_scene_does_not_move_in_another_text_than_expected() {
    let dir = series(&[("01-a.md", SCENES)]);
    let root = dir.path();
    assert_eq!(
        move_scene(
            root,
            BOOK,
            "01-a.md",
            1,
            2,
            ExpectedChapter::Text("Anderer Text.\n")
        ),
        Err(ReorderError::Changed)
    );
    assert_eq!(
        move_scene(
            root,
            BOOK,
            "01-a.md",
            1,
            4,
            ExpectedChapter::Openings(&seen())
        ),
        Err(ReorderError::Changed)
    );
    for file in ["", "..", "../band.yml", ".versteckt.md"] {
        assert_eq!(
            move_scene(root, BOOK, file, 1, 2, ExpectedChapter::Openings(&seen())),
            Err(ReorderError::NoBook)
        );
    }
    assert_eq!(
        move_scene(
            root,
            BOOK,
            "02-fehlt.md",
            1,
            2,
            ExpectedChapter::Openings(&seen())
        ),
        Err(ReorderError::Changed)
    );
    // Only chapters: another file of the folder is not rewritten.
    fs::write(manuscript(root).join("notizen.txt"), SCENES).expect("write");
    assert_eq!(
        move_scene(
            root,
            BOOK,
            "notizen.txt",
            1,
            2,
            ExpectedChapter::Openings(&seen())
        ),
        Err(ReorderError::Changed)
    );
    assert_eq!(
        fs::read_to_string(manuscript(root).join("notizen.txt")).expect("read"),
        SCENES
    );
    assert_eq!(text(root, "01-a.md"), SCENES);
}

/// Copies the folder `from` to `to` with everything in it.
fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("folder");
    for item in fs::read_dir(from).expect("read dir") {
        let item = item.expect("item");
        let target = to.join(item.file_name());
        if item.file_type().expect("type").is_dir() {
            copy_folder(&item.path(), &target);
        } else {
            fs::copy(item.path(), &target).expect("copy");
        }
    }
}

#[test]
fn the_chapters_of_the_test_series_are_listed_like_the_loader_does() {
    let dir = tempfile::tempdir().expect("temp");
    copy_folder(&reihe_pfad(), dir.path());
    let root = dir.path();
    let folder = load_series(root).expect("load");
    assert!(!folder.books.is_empty());
    for book in &folder.books {
        let order: Vec<String> = book.chapters.iter().map(|c| c.file.clone()).collect();
        // Another list than the one of the loader would be refused as changed.
        assert_eq!(
            reorder_chapters(root, &book.folder, &order),
            Ok(Reordered::default())
        );
    }
    // And a real change in a copy of the real chapters has its way back.
    let book = &folder.books[0];
    let folder_path = root.join("baende").join(&book.folder).join("manuskript");
    let before = files(&folder_path);
    let mut order: Vec<String> = book.chapters.iter().map(|c| c.file.clone()).collect();
    order.rotate_left(1);
    let renamed = reorder_chapters(root, &book.folder, &order).expect("reorder");
    assert!(!renamed.renames.is_empty());
    let now: Vec<String> = load_series(root).expect("load").books[0]
        .chapters
        .iter()
        .map(|c| c.file.clone())
        .collect();
    let mut back = now.clone();
    back.rotate_right(1);
    reorder_chapters(root, &book.folder, &back).expect("back");
    assert_eq!(files(&folder_path), before);
}

/// Two books with numbers and an almanac with the entries `entries` (path below
/// `almanach/` and text). The chapters of the first book are the prologue, 1, 2 and 3.
fn with_almanac(entries: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = series(&[
        ("00-prolog.md", "---\nkapitel: Prolog\n---\nVorher.\n"),
        ("01-ankunft.md", "---\nkapitel: 1\n---\nAnkunft.\n"),
        ("02-flut.md", "---\nkapitel: 2\n---\nFlut.\n"),
        ("03-abschied.md", "---\nkapitel: 3\n---\nAbschied.\n"),
    ]);
    let books = dir.path().join("baende");
    fs::write(books.join(BOOK).join("band.yml"), "band: 1\ntitel: Eins\n").expect("band.yml");
    fs::create_dir_all(books.join("02-band/manuskript")).expect("folders");
    fs::write(books.join("02-band/band.yml"), "band: 2\ntitel: Zwei\n").expect("band.yml");
    fs::write(
        books.join("02-band/manuskript/01-ebbe.md"),
        "---\nkapitel: 3\n---\nEbbe.\n",
    )
    .expect("chapter");
    for (path, text) in entries {
        let path = dir.path().join("almanach").join(path);
        fs::create_dir_all(path.parent().expect("folder")).expect("folders");
        fs::write(path, text).expect("entry");
    }
    dir
}

fn entry(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join("almanach").join(path)).expect("entry")
}

/// The third chapter comes first, right behind the prologue.
fn third_first() -> Vec<String> {
    names(&[
        "00-prolog.md",
        "03-abschied.md",
        "01-ankunft.md",
        "02-flut.md",
    ])
}

/// What takes [`third_first`] back, in the names since.
fn third_back() -> Vec<String> {
    names(&[
        "00-prolog.md",
        "02-ankunft.md",
        "03-flut.md",
        "01-abschied.md",
    ])
}

const EVENT: &str = "---\nname: Sturm\nquelle: [\"Band 1, Kapitel 3\", 'Band 1, 1'] # zwei\n---\nSiehe Band 1, Kapitel 3.\n";
const FIGURE: &str = "---\r\nname: Merle\r\nquelle:\r\n  - Band 1, Kapitel 2 # Flut\r\n  - Hafenbuch, Blatt 3\r\n  - Band 1, Prolog\r\n  - Band 2, Kapitel 3\r\n  - Band 1\r\n---\r\n## Verlauf\r\n\r\n- ab 1488 | Beruf | Lotsin | Band 1, Kapitel 2\r\n";

#[test]
fn sources_follow_their_chapter_and_nothing_else_changes() {
    let free = "---\nname: Mole\nquelle: [\"Hafenbuch, Blatt 3\", \"Band 2, Kapitel 3\", \"Band 1, Kapitel 9\"]\n---\n";
    let dir = with_almanac(&[
        ("ereignisse/sturm.md", EVENT),
        ("figuren/merle.md", FIGURE),
        ("orte/mole.md", free),
    ]);
    let root = dir.path();
    let done = reorder_chapters(root, BOOK, &third_first()).expect("reorder");
    assert_eq!(done.sources_changed, ["Merle", "Sturm"]);
    assert_eq!(done.sources_kept, []);
    // The entries are written anew too, but only chapters have a time to keep.
    assert!(!done.renumbered.is_empty());
    let chapters = root.join("baende").join(BOOK).join("manuskript");
    for told in &done.renumbered {
        assert!(chapters.join(&told.file).is_file(), "{}", told.file);
    }
    assert_eq!(
        entry(root, "ereignisse/sturm.md"),
        "---\nname: Sturm\nquelle: [\"Band 1, Kapitel 1\", 'Band 1, 2'] # zwei\n---\nSiehe Band 1, Kapitel 3.\n"
    );
    assert_eq!(
        entry(root, "figuren/merle.md"),
        FIGURE.replacen("Kapitel 2 #", "Kapitel 3 #", 1)
    );
    assert_eq!(entry(root, "orte/mole.md"), free);
    let folder = load_series(root).expect("load");
    let place = folder.source("Band 1, Kapitel 1").expect("place");
    assert_eq!(place.chapter.as_deref(), Some("01-abschied.md"));

    let back = reorder_chapters_back(root, BOOK, &third_back(), &done.sources_kept).expect("back");
    assert_eq!(back.sources_changed, ["Merle", "Sturm"]);
    assert_eq!(entry(root, "ereignisse/sturm.md"), EVENT);
    assert_eq!(entry(root, "figuren/merle.md"), FIGURE);
}

#[test]
fn a_book_without_a_number_leaves_the_almanac_alone() {
    let dir = with_almanac(&[("ereignisse/sturm.md", EVENT)]);
    let root = dir.path();
    fs::write(
        root.join("baende").join(BOOK).join("band.yml"),
        "titel: Eins\n",
    )
    .expect("band.yml");
    let done = reorder_chapters(root, BOOK, &third_first()).expect("reorder");
    assert_eq!((done.sources_changed, done.sources_kept), (vec![], vec![]));
    assert_eq!(entry(root, "ereignisse/sturm.md"), EVENT);
}

#[test]
fn sources_that_cannot_be_changed_are_named_and_taken_back_untouched() {
    // An escape, and front matter with an error.
    let unusual = "---\nname: Brand\nquelle: [\"Band 1, Kapitel\\x203\"]\n---\n";
    let broken = "---\nname: Kiel: Wasser\nquelle: [\"Band 1, Kapitel 3\"]\n---\n";
    let unrelated = "---\nname: Bug: Wasser\nquelle: [\"Band 2, Kapitel 3\"]\n---\n";
    let dir = with_almanac(&[
        ("ereignisse/brand.md", unusual),
        ("ereignisse/bug.md", unrelated),
        ("ereignisse/kiel.md", broken),
        (
            "ereignisse/ohne.md",
            "Notiz ohne Kopf. Siehe Band 1, Kapitel 3, dort.\n",
        ),
        ("ereignisse/sturm.md", EVENT),
        (
            "ereignisse/zwei.md",
            "---\nname: Zwei: Zeilen\nquelle:\n  - Band 1,\n    Kapitel 3\n---\n",
        ),
    ]);
    let root = dir.path();
    let done = reorder_chapters(root, BOOK, &third_first()).expect("reorder");
    assert_eq!(done.sources_changed, ["Sturm"]);
    assert_eq!(
        done.sources_kept,
        [
            KeptSource {
                path: "almanach/ereignisse/brand.md".into(),
                name: "Brand".into(),
                index: 0,
                source: "Band 1, Kapitel 3".into(),
            },
            KeptSource {
                path: "almanach/ereignisse/kiel.md".into(),
                name: "kiel.md".into(),
                index: 0,
                source: String::new(),
            },
            KeptSource {
                path: "almanach/ereignisse/zwei.md".into(),
                name: "zwei.md".into(),
                index: 0,
                source: String::new(),
            },
        ]
    );
    assert_eq!(entry(root, "ereignisse/brand.md"), unusual);
    assert_eq!(entry(root, "ereignisse/kiel.md"), broken);
    let back = reorder_chapters_back(root, BOOK, &third_back(), &done.sources_kept).expect("back");
    assert_eq!(back.sources_kept, []);
    assert_eq!(entry(root, "ereignisse/brand.md"), unusual);
    assert_eq!(entry(root, "ereignisse/sturm.md"), EVENT);
}

#[test]
fn unread_entries_are_named_with_a_blank_line_or_a_byte_order_mark_before_the_head() {
    let blank = "\n---\nname: Leer\nquelle: [\"Band 1, Kapitel 3\"]\n---\n";
    // The source ends the front matter, right before a head without an end.
    let mark = "\u{feff}---\nname: Kiel: Wasser\nquelle: Band 1, Kapitel 3";
    let glued = "---\nname: Eng: Wort\nquelle: Band1, 3\n---\n";
    let dir = with_almanac(&[
        ("ereignisse/eng.md", glued),
        ("ereignisse/leer.md", blank),
        ("ereignisse/marke.md", mark),
    ]);
    let done = reorder_chapters(dir.path(), BOOK, &third_first()).expect("reorder");
    let kept: Vec<_> = done.sources_kept.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(kept, ["leer.md", "marke.md"]);
}

#[test]
fn of_two_books_with_one_number_only_the_first_names_unread_entries() {
    let broken = "---\nname: Kiel: Wasser\nquelle: [\"Band 1, Kapitel 3\"]\n---\n";
    let dir = with_almanac(&[("ereignisse/kiel.md", broken)]);
    let root = dir.path();
    // A folder before the book of the test, with the same number.
    let first = root.join("baende/00-frueher");
    fs::create_dir_all(first.join("manuskript")).expect("folder");
    fs::copy(
        root.join("baende").join(BOOK).join("band.yml"),
        first.join("band.yml"),
    )
    .expect("band.yml");
    let done = reorder_chapters(root, BOOK, &third_first()).expect("reorder");
    assert_eq!(done.sources_kept, []);
}

#[cfg(unix)]
#[test]
fn an_almanac_folder_without_the_right_to_create_files_is_refused_before_any_write() {
    use std::os::unix::fs::PermissionsExt;
    let dir = with_almanac(&[("ereignisse/sturm.md", EVENT), ("figuren/merle.md", FIGURE)]);
    let root = dir.path();
    let before = files(&manuscript(root));
    let folder = root.join("almanach/ereignisse");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("lock");
    let result = reorder_chapters(root, BOOK, &third_first());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("unlock");
    assert!(matches!(result, Err(ReorderError::Write(_))), "{result:?}");
    assert_eq!(entry(root, "ereignisse/sturm.md"), EVENT);
    assert_eq!(entry(root, "figuren/merle.md"), FIGURE);
    assert_eq!(files(&manuscript(root)), before);
}

#[test]
fn a_number_two_chapters_have_is_named_and_comes_back() {
    let text = "---\nname: Sturm\nquelle: [\"Band 1, 3\", \"Band 1, 4\"]\n---\n";
    let dir = with_almanac(&[("ereignisse/sturm.md", text)]);
    let root = dir.path();
    let folder = manuscript(root);
    fs::write(folder.join("01-ankunft.md"), "---\nkapitel: 3\n---\nA.\n").expect("write");
    fs::write(folder.join("02-flut.md"), "---\nkapitel: 3\n---\nB.\n").expect("write");
    fs::write(folder.join("03-abschied.md"), "---\nkapitel: 4\n---\nC.\n").expect("write");
    // Now the last chapter is the first with a 3, and no source leads to the first one.
    let done = reorder_chapters(root, BOOK, &third_first()).expect("reorder");
    assert_eq!(done.sources_kept.len(), 1);
    assert_eq!(done.sources_kept[0].index, 0);
    assert_eq!(
        entry(root, "ereignisse/sturm.md"),
        text.replace("Band 1, 4", "Band 1, 3")
    );
    reorder_chapters_back(root, BOOK, &third_back(), &done.sources_kept).expect("back");
    assert_eq!(entry(root, "ereignisse/sturm.md"), text);
}

#[test]
fn large_and_long_entries_are_named_without_waiting() {
    let limit = usize::try_from(writer_model::MAX_MARKDOWN_BYTES).expect("limit");
    let endless = format!("---\n{}", "Band".repeat(limit / 4 - 1));
    let head = "---\nname: Voll\nquelle: [\"Band 1, 1\"]\n---\n";
    // One digit more, and the file would be too large to read.
    let full = format!("{head}{}", "x".repeat(limit - head.len()));
    let dir = with_almanac(&[("orte/endlos.md", &endless), ("orte/voll.md", &full)]);
    let root = dir.path();
    fs::write(
        manuscript(root).join("02-flut.md"),
        "---\nkapitel: 10\n---\nFlut.\n",
    )
    .expect("write");
    let started = std::time::Instant::now();
    let done = reorder_chapters(
        root,
        BOOK,
        &names(&[
            "00-prolog.md",
            "02-flut.md",
            "01-ankunft.md",
            "03-abschied.md",
        ]),
    )
    .expect("reorder");
    assert!(started.elapsed().as_secs() < 30);
    assert_eq!(done.sources_changed, Vec::<String>::new());
    assert_eq!(done.sources_kept.len(), 1);
    assert_eq!(done.sources_kept[0].name, "Voll");
    assert!(entry(root, "orte/voll.md") == full);
}

#[test]
fn an_entry_changed_from_outside_takes_everything_back() {
    use writer_model::{Stage, reorder_chapters_with};
    let dir = with_almanac(&[("ereignisse/sturm.md", EVENT), ("figuren/merle.md", FIGURE)]);
    let root = dir.path();
    let before = files(&manuscript(root));
    let result = reorder_chapters_with(root, BOOK, &third_first(), &[], &mut |stage| {
        if stage == Stage::Planned {
            fs::write(root.join("almanach/ereignisse/sturm.md"), "Von außen.\n").expect("write");
        }
    });
    assert_eq!(
        result,
        Err(ReorderError::EntryChanged(
            "almanach/ereignisse/sturm.md".into()
        ))
    );
    assert_eq!(entry(root, "figuren/merle.md"), FIGURE);
    assert_eq!(entry(root, "ereignisse/sturm.md"), "Von außen.\n");
    assert_eq!(files(&manuscript(root)), before);
}

#[test]
fn a_failure_in_the_manuscript_takes_the_entries_back() {
    use writer_model::{Stage, reorder_chapters_with};
    let dir = with_almanac(&[("ereignisse/sturm.md", EVENT)]);
    let root = dir.path();
    let result = reorder_chapters_with(root, BOOK, &third_first(), &[], &mut |stage| {
        if stage == Stage::Saved {
            assert_ne!(entry(root, "ereignisse/sturm.md"), EVENT);
            fs::write(manuscript(root).join("01-abschied.md"), "Fremd.\n").expect("write");
        }
    });
    assert_eq!(result, Err(ReorderError::Taken("01-abschied.md".into())));
    assert_eq!(entry(root, "ereignisse/sturm.md"), EVENT);
    assert_eq!(
        text(root, "03-abschied.md"),
        "---\nkapitel: 3\n---\nAbschied.\n"
    );
}

/// Swapping folders and files between the check and the access, only in temporary folders.
#[cfg(unix)]
mod swapped {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use writer_model::{
        ExpectedChapter, ReorderError, Reordered, Stage, move_scene_with, reorder_chapters_with,
    };

    use super::{BOOK, SCENES, files, four_chapters, manuscript, names, seen, series};

    /// What replaces a file at its path.
    type Swap = dyn Fn(&Path) + Send;

    /// The order of [`four_chapters`] that renames all four and renumbers two of them.
    fn new_order() -> Vec<String> {
        names(&[
            "03-abschied.md",
            "00-prolog.md",
            "01-ankunft.md",
            "02-flut.md",
        ])
    }

    fn mkfifo(path: &Path) {
        let made = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .expect("mkfifo");
        assert!(made.success());
    }

    /// Runs `f` on a thread and fails if it does not end within ten seconds.
    fn without_waiting<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let _ = send.send(f());
        });
        receive
            .recv_timeout(Duration::from_secs(10))
            .expect("reordering must not wait")
    }

    /// Reorders [`four_chapters`] and calls `swap` with the folder `manuskript` at `stage`.
    fn reorder_swapping(
        root: PathBuf,
        stage: Stage,
        swap: impl Fn(&Path) + Send + 'static,
    ) -> Result<Reordered, ReorderError> {
        without_waiting(move || {
            let folder = manuscript(&root);
            reorder_chapters_with(&root, BOOK, &new_order(), &[], &mut |now| {
                if now == stage {
                    swap(&folder);
                }
            })
        })
    }

    fn read(folder: &Path, name: &str) -> String {
        fs::read_to_string(folder.join(name)).expect("read")
    }

    #[test]
    fn a_folder_swapped_for_a_link_leads_nowhere_else() {
        let dir = four_chapters();
        let root = dir.path().to_path_buf();
        let outside = four_chapters();
        let foreign = manuscript(outside.path());
        let before = files(&foreign);
        let away = root.join("baende").join(BOOK).join("weg");
        let (link_to, moved_to) = (foreign.clone(), away.clone());
        let renamed = reorder_swapping(root.clone(), Stage::Planned, move |folder| {
            fs::rename(folder, &moved_to).expect("move away");
            symlink(&link_to, folder).expect("link");
        })
        .expect("reorder in the folder that was opened");
        assert_eq!(renamed.renames.len(), 4);
        // The other folder stays as it was, the chapters changed where they were opened.
        assert_eq!(files(&foreign), before);
        assert_eq!(
            read(&away, "00-abschied.md"),
            "---\nkapitel: 1\ntags: [a]\n---\nAbschied.\n"
        );
        assert_eq!(
            read(&away, "02-ankunft.md"),
            "---\ntitel: Ankunft\nkapitel: 2 # eins\n---\nAnkunft.\n"
        );
    }

    #[test]
    fn a_chapter_swapped_for_a_pipe_does_not_block() {
        // Before reading: the pipe is no chapter that can be renamed.
        let dir = four_chapters();
        let result = reorder_swapping(dir.path().to_path_buf(), Stage::Listed, |folder| {
            fs::remove_file(folder.join("01-ankunft.md")).expect("remove");
            mkfifo(&folder.join("01-ankunft.md"));
        });
        assert_eq!(result, Err(ReorderError::Changed));

        // Before writing: the save is refused and the number saved before is taken back.
        let dir = four_chapters();
        let folder = manuscript(dir.path());
        let result = reorder_swapping(dir.path().to_path_buf(), Stage::Planned, |folder| {
            fs::remove_file(folder.join("01-ankunft.md")).expect("remove");
            mkfifo(&folder.join("01-ankunft.md"));
        });
        assert_eq!(
            result,
            Err(ReorderError::ChangedOnDisk("01-ankunft.md".into()))
        );
        assert_eq!(
            read(&folder, "03-abschied.md"),
            "---\nkapitel: 2\ntags: [a]\n---\nAbschied.\n"
        );
        assert_eq!(read(&folder, "02-flut.md"), "Ohne Front Matter.\n");
        assert!(!folder.join("00-abschied.md").exists());
    }

    #[test]
    fn a_chapter_swapped_for_a_large_file_is_not_read_whole() {
        let dir = four_chapters();
        let folder = manuscript(dir.path());
        let large = format!("---\nkapitel: 1\n---\n{}\n", "x".repeat(5 * 1024 * 1024));
        let written = large.clone();
        let result = reorder_swapping(dir.path().to_path_buf(), Stage::Planned, move |folder| {
            fs::write(folder.join("01-ankunft.md"), &written).expect("write");
        });
        assert_eq!(
            result,
            Err(ReorderError::ChangedOnDisk("01-ankunft.md".into()))
        );
        assert_eq!(read(&folder, "01-ankunft.md"), large);
        assert_eq!(
            read(&folder, "03-abschied.md"),
            "---\nkapitel: 2\ntags: [a]\n---\nAbschied.\n"
        );
    }

    #[test]
    fn a_chapter_swapped_for_a_link_before_renaming_leaves_its_target_alone() {
        let dir = four_chapters();
        let outside = tempfile::tempdir().expect("temp");
        let target = outside.path().join("fremd.md");
        fs::write(&target, "---\nkapitel: 9\n---\nFremd.\n").expect("write");
        let to = target.clone();
        reorder_swapping(dir.path().to_path_buf(), Stage::Saved, move |folder| {
            fs::remove_file(folder.join("02-flut.md")).expect("remove");
            symlink(&to, folder.join("02-flut.md")).expect("link");
        })
        .expect("the link is renamed, not followed");
        assert_eq!(
            fs::read_to_string(&target).expect("read"),
            "---\nkapitel: 9\n---\nFremd.\n"
        );
        assert!(manuscript(dir.path()).join("03-flut.md").is_symlink());
    }

    #[test]
    fn taking_back_does_not_write_through_a_link_put_in_place_meanwhile() {
        let dir = four_chapters();
        let outside = tempfile::tempdir().expect("temp");
        let target = outside.path().join("fremd.md");
        let foreign = "---\ntitel: Ankunft\nkapitel: 2 # eins\n---\nAnkunft.\n";
        fs::write(&target, foreign).expect("write");
        let to = target.clone();
        // After the numbers are saved: a chapter that got a new number becomes a link, and
        // the first rename fails, so taking back would save the old number into it.
        let result = reorder_swapping(dir.path().to_path_buf(), Stage::Saved, move |folder| {
            fs::remove_file(folder.join("01-ankunft.md")).expect("remove");
            symlink(&to, folder.join("01-ankunft.md")).expect("link");
            fs::write(folder.join("00-abschied.md"), "Im Weg.\n").expect("write");
        });
        assert_eq!(
            result,
            Err(ReorderError::Partial {
                reason: "Der Name „00-abschied.md“ ist im Ordner „manuskript“ schon vergeben. Nichts wurde geändert"
                    .into(),
                files: vec!["01-ankunft.md".into()],
            })
        );
        assert_eq!(fs::read_to_string(&target).expect("read"), foreign);
        let folder = manuscript(dir.path());
        assert!(folder.join("01-ankunft.md").is_symlink());
        // The other renumbered chapter got its old number back.
        assert_eq!(
            read(&folder, "03-abschied.md"),
            "---\nkapitel: 2\ntags: [a]\n---\nAbschied.\n"
        );
    }

    #[test]
    fn a_scene_chapter_swapped_before_saving_is_not_written() {
        let outside = tempfile::tempdir().expect("temp");
        let target = outside.path().join("fremd.md");
        fs::write(&target, SCENES).expect("write");
        let swaps: [(&str, Box<Swap>); 2] = [
            (
                "link",
                Box::new({
                    let target = target.clone();
                    move |file: &Path| {
                        fs::remove_file(file).expect("remove");
                        symlink(&target, file).expect("link");
                    }
                }),
            ),
            (
                "pipe",
                Box::new(|file: &Path| {
                    fs::remove_file(file).expect("remove");
                    mkfifo(file);
                }),
            ),
        ];
        for (what, swap) in swaps {
            let dir = series(&[("01-a.md", SCENES)]);
            let root = dir.path().to_path_buf();
            let result = without_waiting(move || {
                let file = manuscript(&root).join("01-a.md");
                move_scene_with(
                    &root,
                    BOOK,
                    "01-a.md",
                    (3, 2),
                    ExpectedChapter::Openings(&seen()),
                    &mut |stage| {
                        if stage == Stage::Planned {
                            swap(&file);
                        }
                    },
                )
            });
            let expected = if what == "link" {
                ReorderError::Link("01-a.md".into())
            } else {
                ReorderError::ChangedOnDisk("01-a.md".into())
            };
            assert_eq!(result, Err(expected), "{what}");
            assert_eq!(fs::read_to_string(&target).expect("read"), SCENES, "{what}");
        }
    }
}

/// Moving a scene into another chapter, also of another book, and taking it back.
mod transfer {
    use std::fs;
    use std::path::Path;

    use writer_model::{
        ExpectedChapter, ReorderError, SceneAt, Stage, TextStep, move_scene_to, move_scene_to_with,
        take_back_texts,
    };

    use super::{BOOK, SCENES, files, manuscript, seen, series};

    const OTHER: &str = "# Abschied\n\nHafen.\n\n***\n\nLetztes Mal.\n";

    fn other_seen() -> Vec<String> {
        ["Hafen.", "Letztes Mal."].map(String::from).to_vec()
    }

    fn at<'a>(file: &'a str, scene: u32, openings: &'a [String]) -> SceneAt<'a> {
        SceneAt {
            book: BOOK,
            file,
            scene,
            expected: ExpectedChapter::Openings(openings),
        }
    }

    fn read(root: &Path, name: &str) -> String {
        fs::read_to_string(manuscript(root).join(name)).expect("read")
    }

    #[test]
    fn the_scene_stands_once_in_the_other_chapter_and_comes_back_byte_by_byte() {
        let dir = series(&[("01-a.md", SCENES), ("02-b.md", OTHER)]);
        let root = dir.path();
        let before = files(&manuscript(root));
        let (a, b) = (seen(), other_seen());
        let steps = move_scene_to(root, at("01-a.md", 2, &a), at("02-b.md", 2, &b)).expect("move");
        assert_eq!(
            read(root, "01-a.md"),
            "---\ntitel: A\n---\n# Titel\n\nEins.\n\n---\n\nDrei.\n\n## Werkstatt\n\n- Notiz\n"
        );
        assert_eq!(
            read(root, "02-b.md"),
            "# Abschied\n\nHafen.\n\n***\n\nZwei.\n\n***\n\nLetztes Mal.\n"
        );
        assert_eq!(
            steps.iter().map(|s| s.file.as_str()).collect::<Vec<_>>(),
            ["02-b.md", "01-a.md"]
        );
        let all = format!("{}{}", read(root, "01-a.md"), read(root, "02-b.md"));
        assert_eq!(all.matches("Zwei.").count(), 1);

        take_back_texts(root, &steps).expect("back");
        assert_eq!(files(&manuscript(root)), before);
    }

    #[test]
    fn an_indented_scene_keeps_its_indentation_in_the_other_chapter() {
        let source = "Eins.\n\n---\n\n    eingerückt\n\nZwei.\n";
        let dir = series(&[("01-a.md", source), ("02-b.md", OTHER)]);
        let root = dir.path();
        let (a, b) = (["Eins.", "Zwei."].map(String::from).to_vec(), other_seen());
        let steps = move_scene_to(root, at("01-a.md", 2, &a), at("02-b.md", 2, &b)).expect("move");
        assert_eq!(read(root, "01-a.md"), "Eins.\n");
        assert_eq!(
            read(root, "02-b.md"),
            "# Abschied\n\nHafen.\n\n***\n\n    eingerückt\n\nZwei.\n\n***\n\nLetztes Mal.\n"
        );
        take_back_texts(root, &steps).expect("back");
        assert_eq!(read(root, "01-a.md"), source);
        assert_eq!(read(root, "02-b.md"), OTHER);
    }

    #[test]
    fn a_scene_moves_into_another_book() {
        let dir = series(&[("01-a.md", SCENES)]);
        let root = dir.path();
        let other = root.join("baende").join("02-band").join("manuskript");
        fs::create_dir_all(&other).expect("folder");
        fs::write(other.join("01-c.md"), OTHER).expect("write");
        let (a, b) = (seen(), other_seen());
        let to = SceneAt {
            book: "02-band",
            ..at("01-c.md", 1, &b)
        };
        let steps = move_scene_to(root, at("01-a.md", 1, &a), to).expect("move");
        assert_eq!(
            fs::read_to_string(other.join("01-c.md")).expect("read"),
            "# Abschied\n\nEins.\n\n***\n\nHafen.\n\n***\n\nLetztes Mal.\n"
        );
        assert_eq!(steps[0].book, "02-band");
        take_back_texts(root, &steps).expect("back");
        assert_eq!(read(root, "01-a.md"), SCENES);
        assert_eq!(
            fs::read_to_string(other.join("01-c.md")).expect("read"),
            OTHER
        );
    }

    #[test]
    fn what_changed_meanwhile_or_cannot_be_moved_writes_nothing() {
        let dir = series(&[
            ("01-a.md", SCENES),
            ("02-b.md", OTHER),
            ("03-c.md", "Allein.\n"),
        ]);
        let root = dir.path();
        let before = files(&manuscript(root));
        let (a, b) = (seen(), other_seen());
        let stale = ["Hafen.".to_owned()];
        let alone = ["Allein.".to_owned()];
        for (from, to, error) in [
            (
                at("01-a.md", 2, &a),
                at("02-b.md", 1, &stale),
                ReorderError::Changed,
            ),
            (
                at("01-a.md", 2, &a),
                at("01-a.md", 1, &a),
                ReorderError::Changed,
            ),
            (
                at("01-a.md", 4, &a),
                at("02-b.md", 1, &b),
                ReorderError::Changed,
            ),
            (
                at("03-c.md", 1, &alone),
                at("02-b.md", 1, &b),
                ReorderError::LastScene,
            ),
            (
                at("01-a.md", 1, &a),
                at("09-x.md", 1, &b),
                ReorderError::Changed,
            ),
        ] {
            assert_eq!(move_scene_to(root, from, to), Err(error));
        }
        assert_eq!(files(&manuscript(root)), before);
    }

    #[test]
    fn a_failing_second_save_puts_the_first_file_back() {
        let dir = series(&[("01-a.md", SCENES), ("02-b.md", OTHER)]);
        let root = dir.path();
        let folder = manuscript(root);
        let (a, b) = (seen(), other_seen());
        let result = move_scene_to_with(
            root,
            at("01-a.md", 2, &a),
            at("02-b.md", 1, &b),
            &mut |stage| {
                if stage == Stage::Saved {
                    fs::write(folder.join("01-a.md"), "Von außen.\n").expect("write");
                }
            },
        );
        assert_eq!(result, Err(ReorderError::ChangedOnDisk("01-a.md".into())));
        assert_eq!(read(root, "02-b.md"), OTHER);
        assert_eq!(read(root, "01-a.md"), "Von außen.\n");
    }

    #[cfg(unix)]
    fn read_only(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o444)).expect("chmod");
    }

    #[cfg(unix)]
    #[test]
    fn a_first_file_that_cannot_be_put_back_is_named_with_both() {
        let dir = series(&[("01-a.md", SCENES), ("02-b.md", OTHER)]);
        let root = dir.path();
        let folder = manuscript(root);
        let (a, b) = (seen(), other_seen());
        let result = move_scene_to_with(
            root,
            at("01-a.md", 2, &a),
            at("02-b.md", 1, &b),
            &mut |stage| {
                if stage == Stage::Saved {
                    fs::write(folder.join("01-a.md"), "Von außen.\n").expect("write");
                    read_only(&folder.join("02-b.md"));
                }
            },
        );
        match result {
            Err(ReorderError::Partial { files, .. }) => {
                assert_eq!(files, ["02-b.md (Band 01-band)", "01-a.md (Band 01-band)"]);
            }
            other => panic!("{other:?}"),
        }
        // The scene stands in the new chapter, nothing is lost.
        assert!(read(root, "02-b.md").contains("Zwei."));
        assert_eq!(read(root, "01-a.md"), "Von außen.\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_save_while_taking_back_leaves_both_files_as_after() {
        let dir = series(&[("01-a.md", SCENES), ("02-b.md", OTHER)]);
        let root = dir.path();
        let (a, b) = (seen(), other_seen());
        let steps = move_scene_to(root, at("01-a.md", 2, &a), at("02-b.md", 1, &b)).expect("move");
        // The old chapter is written back first, then the new one, which fails.
        read_only(&manuscript(root).join("02-b.md"));
        let after = files(&manuscript(root));
        let result = take_back_texts(root, &steps);
        assert!(matches!(result, Err(ReorderError::Write(_))), "{result:?}");
        assert_eq!(files(&manuscript(root)), after);
    }

    #[test]
    fn taking_back_writes_nothing_if_a_file_changed_since() {
        let dir = series(&[("01-a.md", SCENES), ("02-b.md", OTHER)]);
        let root = dir.path();
        let (a, b) = (seen(), other_seen());
        let steps = move_scene_to(root, at("01-a.md", 2, &a), at("02-b.md", 1, &b)).expect("move");
        fs::write(manuscript(root).join("01-a.md"), "Weitergeschrieben.\n").expect("write");
        let after = files(&manuscript(root));
        assert_eq!(
            take_back_texts(root, &steps),
            Err(ReorderError::ChangedOnDisk("01-a.md".into()))
        );
        assert_eq!(files(&manuscript(root)), after);
        let gone = [TextStep {
            file: "07-weg.md".into(),
            ..steps[0].clone()
        }];
        assert_eq!(
            take_back_texts(root, &gone),
            Err(ReorderError::ChangedOnDisk("07-weg.md".into()))
        );
    }
}
