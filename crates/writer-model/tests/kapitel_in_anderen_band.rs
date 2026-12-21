//! Moving a chapter into another book and back, only in temporary folders.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use writer_model::{
    ChapterMove, KeptSource, ReorderError, Stage, load_series, move_chapter, move_chapter_with,
    undo_move_chapter, undo_move_chapter_with,
};

const FROM: &str = "01-band";
const TO: &str = "02-band";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("folder")).expect("folders");
    fs::write(path, text).expect("write");
}

/// Two books with the chapters given (file name and `kapitel`) and an almanac.
fn series(
    from: &[(&str, &str)],
    to: &[(&str, &str)],
    entries: &[(&str, &str)],
) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path();
    write(root, "reihe.yml", "titel: Reihe\n");
    for (folder, number, chapters) in [(FROM, 1, from), (TO, 2, to)] {
        write(
            root,
            &format!("baende/{folder}/band.yml"),
            &format!("band: {number}\ntitel: Band\n"),
        );
        fs::create_dir_all(manuscript(root, folder)).expect("folders");
        for (file, number) in chapters {
            let text = format!("---\nkapitel: {number} # n\n---\n{folder} {file}.\n");
            fs::write(manuscript(root, folder).join(file), text).expect("chapter");
        }
    }
    for (path, text) in entries {
        write(root, &format!("almanach/{path}"), text);
    }
    dir
}

fn usual(entries: &[(&str, &str)]) -> tempfile::TempDir {
    series(
        &[
            ("00-prolog.md", "Prolog"),
            ("01-ankunft.md", "1"),
            ("02-abschied.md", "2"),
            ("03-flut.md", "3"),
        ],
        &[("01-ebbe.md", "1"), ("02-sturm.md", "2")],
        entries,
    )
}

fn manuscript(root: &Path, folder: &str) -> PathBuf {
    root.join("baende").join(folder).join("manuskript")
}

/// Every file below `root` with its bytes.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(folder).expect("read dir") {
            let path = item.expect("item").path();
            if path.is_dir() && !path.is_symlink() {
                folders.push(path);
            } else {
                found.insert(path.clone(), fs::read(&path).unwrap_or_default());
            }
        }
    }
    found
}

/// File and `kapitel` of the chapters of both books.
fn outline(root: &Path) -> [Vec<(String, String)>; 2] {
    let folder = load_series(root).expect("load");
    [0, 1].map(|book| {
        folder.books[book]
            .chapters
            .iter()
            .map(|c| (c.file.clone(), c.chapter.number.clone().unwrap_or_default()))
            .collect()
    })
}

fn list(chapters: &[(&str, &str)]) -> Vec<(String, String)> {
    chapters
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

fn seen(root: &Path) -> Vec<String> {
    let [_, to] = outline(root);
    to.into_iter().map(|(file, _)| file).collect()
}

fn go(root: &Path, file: &str, at: impl Into<Option<usize>>) -> Result<ChapterMove, ReorderError> {
    move_chapter(root, (FROM, file), TO, &seen(root), at.into())
}

/// Takes the move back and returns the sources left.
fn undone(root: &Path, done: &ChapterMove) -> Result<Vec<KeptSource>, ReorderError> {
    undo_move_chapter(root, done).map(|undone| undone.sources_kept)
}

fn entry(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join("almanach").join(path)).expect("entry")
}

#[test]
fn both_books_tell_the_times_of_their_renumbered_chapters() {
    let dir = usual(&[]);
    let root = dir.path();
    let modified = |book: &str, file: &str| {
        fs::metadata(manuscript(root, book).join(file))
            .and_then(|data| data.modified())
            .expect("time")
    };
    let before = [modified(FROM, "03-flut.md"), modified(TO, "02-sturm.md")];
    // The chapter keeps its number, the one behind it in each book gets another.
    let done = go(root, "02-abschied.md", 1).expect("move");
    let told = |list: &[writer_model::Renumbered]| -> Vec<(String, String)> {
        for c in list {
            assert_eq!(c.after, modified(&c.book, &c.file), "{}", c.file);
        }
        list.iter()
            .map(|c| (c.book.clone(), c.file.clone()))
            .collect()
    };
    assert_eq!(
        told(&done.renumbered),
        list(&[(FROM, "02-flut.md"), (TO, "03-sturm.md")])
    );
    assert_eq!(
        done.renumbered.iter().map(|c| c.before).collect::<Vec<_>>(),
        before
    );
    let back = undo_move_chapter(root, &done).expect("back");
    assert_eq!(
        told(&back.renumbered),
        list(&[(TO, "02-sturm.md"), (FROM, "03-flut.md")])
    );

    // A chapter with another number in its new book is told there.
    let done = go(root, "01-ankunft.md", 2).expect("move");
    assert!(told(&done.renumbered).contains(&(TO.into(), "03-ankunft.md".into())));
    let back = undo_move_chapter(root, &done).expect("back");
    assert!(told(&back.renumbered).contains(&(FROM.into(), "01-ankunft.md".into())));
}

#[test]
fn both_books_are_in_order_after_the_move_and_as_before_after_the_way_back() {
    let dir = usual(&[]);
    let root = dir.path();
    let before = files(root);
    let done = go(root, "02-abschied.md", 1).expect("move");
    assert_eq!(done.to_file, "02-abschied.md");
    assert_eq!(
        outline(root),
        [
            list(&[
                ("00-prolog.md", "Prolog"),
                ("01-ankunft.md", "1"),
                ("02-flut.md", "2")
            ]),
            list(&[
                ("01-ebbe.md", "1"),
                ("02-abschied.md", "2"),
                ("03-sturm.md", "3")
            ]),
        ]
    );
    let text = fs::read_to_string(manuscript(root, TO).join("03-sturm.md")).expect("read");
    assert_eq!(text, "---\nkapitel: 3 # n\n---\n02-band 02-sturm.md.\n");
    assert_eq!(undone(root, &done), Ok(vec![]));
    assert_eq!(files(root), before);
}

#[test]
fn gaps_and_names_that_swap_come_back_byte_by_byte() {
    // All names have the same rest, as in many series.
    let from = [
        ("01-kapitel.md", "1"),
        ("05-kapitel.md", "4"),
        ("07-kapitel.md", "9"),
    ];
    let to = [("02-kapitel.md", "3"), ("08-kapitel.md", "8")];
    for file in from.map(|(file, _)| file) {
        for at in 0..=2 {
            let dir = series(&from, &to, &[]);
            let root = dir.path();
            let before = files(root);
            let done = go(root, file, at).expect("move");
            let [left, right] = outline(root);
            let names = |list: &[(String, String)]| -> Vec<String> {
                list.iter().map(|(f, n)| format!("{f} {n}")).collect()
            };
            assert_eq!(names(&left), ["01-kapitel.md 1", "05-kapitel.md 4"]);
            assert_eq!(
                names(&right),
                ["02-kapitel.md 3", "08-kapitel.md 8", "09-kapitel.md 9"]
            );
            let moved = fs::read_to_string(manuscript(root, TO).join(&done.to_file)).expect("read");
            assert!(moved.ends_with(&format!("{FROM} {file}.\n")), "{file} {at}");
            assert_eq!(done.to_file, right[at].0);
            undo_move_chapter(root, &done).expect("back");
            assert_eq!(files(root), before, "{file} {at}");
        }
    }
}

#[test]
fn an_empty_book_takes_the_chapter_with_its_name_and_number() {
    let dir = series(&[("01-a.md", "1"), ("02-b.md", "2")], &[], &[]);
    let root = dir.path();
    let before = files(root);
    let done = go(root, "01-a.md", 0).expect("move");
    assert_eq!(
        outline(root),
        [list(&[("01-b.md", "1")]), list(&[("01-a.md", "1")])]
    );
    undo_move_chapter(root, &done).expect("back");
    assert_eq!(files(root), before);
    // The last chapter leaves an empty book.
    go(root, "01-a.md", 0).expect("move");
    go(root, "01-b.md", 1).expect("move");
    assert_eq!(
        outline(root),
        [vec![], list(&[("01-a.md", "1"), ("02-b.md", "2")])]
    );
}

const EVENT: &str = "---\nname: Sturm\nquelle: [\"Band 1, Kapitel 2\", 'Band 1, 3', \"Band 2, 2\"] # drei\n---\nSiehe Band 1, Kapitel 2.\n";

#[test]
fn sources_follow_into_the_other_book_and_back() {
    let figure = "---\nname: Merle\nquelle:\n  - Band 1, Prolog\n  - Band 1, Kapitel 1\n  - Band 2, Kapitel 3\n---\n";
    let odd = "---\nname: Brand\nquelle: \"Band 1,\\x20Kapitel 2\"\n---\n";
    let broken = "---\nname: Kiel: Wasser\nquelle: [\"Band 1, 3\", \"Band 2, 2\"]\n---\n";
    let dir = usual(&[
        ("ereignisse/sturm.md", EVENT),
        ("ereignisse/brand.md", odd),
        ("ereignisse/kiel.md", broken),
        ("figuren/merle.md", figure),
    ]);
    let root = dir.path();
    let before = files(root);
    let done = go(root, "02-abschied.md", 1).expect("move");
    assert_eq!(done.sources_changed, ["Sturm"]);
    // The broken entry speaks of both books and is named once.
    let kept: Vec<_> = done.sources_kept.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(kept, ["Brand", "kiel.md"]);
    assert_eq!(
        entry(root, "ereignisse/sturm.md"),
        EVENT
            .replace("\"Band 1, Kapitel 2\"", "\"Band 2, Kapitel 2\"")
            .replace("Band 1, 3", "Band 1, 2")
            .replace("\"Band 2, 2\"", "\"Band 2, 3\"")
    );
    // It named no chapter before; since there is a third one it does, and the way back
    // must not take it for the storm.
    assert_eq!(done.sources_found.len(), 1);
    assert_eq!(done.sources_found[0].source, "Band 2, Kapitel 3");
    assert_eq!(undone(root, &done), Ok(vec![]));
    assert_eq!(files(root), before);

    // A chapter without a whole number: only the book changes.
    let done = go(root, "00-prolog.md", 0).expect("move");
    assert_eq!(
        entry(root, "figuren/merle.md"),
        figure.replace("Band 1, Prolog", "Band 2, Prolog")
    );
    undo_move_chapter(root, &done).expect("back");
    assert_eq!(files(root), before);
}

#[test]
fn sources_of_a_chapter_in_a_book_without_a_number_are_named() {
    let dir = usual(&[("ereignisse/sturm.md", EVENT)]);
    let root = dir.path();
    write(root, "baende/02-band/band.yml", "titel: Band\n");
    let before = files(root);
    let done = go(root, "02-abschied.md", 2).expect("move");
    assert_eq!(done.sources_kept.len(), 1);
    assert_eq!(done.sources_kept[0].source, "Band 1, Kapitel 2");
    assert_eq!(done.sources_changed, ["Sturm"]);
    // The kept source now leads to the chapter that closed up; the way back knows.
    assert!(entry(root, "ereignisse/sturm.md").contains("\"Band 1, Kapitel 2\", 'Band 1, 2'"));
    undo_move_chapter(root, &done).expect("back");
    assert_eq!(files(root), before);
}

#[test]
fn a_chapter_without_a_number_at_the_end_stays_in_both_books() {
    let feast = "---\nname: Fest\nquelle: [\"Band 2, Kapitel 3\"]\n---\n";
    let dir = series(
        &[("01-a.md", "1"), ("02-b.md", "2"), ("anhang.md", "Anhang")],
        &[("01-x.md", "1"), ("02-y.md", "2"), ("dank.md", "3")],
        &[("ereignisse/fest.md", feast)],
    );
    let root = dir.path();
    let before = files(root);
    // Behind it there is no place, and nothing is written.
    assert_eq!(
        go(root, "01-a.md", 3),
        Err(ReorderError::NoNumber("dank.md".into()))
    );
    assert_eq!(files(root), before);
    let left = list(&[("01-b.md", "1"), ("anhang.md", "Anhang")]);
    for (at, right) in [
        (None, [("01-x.md", "1"), ("02-y.md", "2"), ("03-a.md", "3")]),
        (
            Some(0),
            [("01-a.md", "1"), ("02-x.md", "2"), ("03-y.md", "3")],
        ),
    ] {
        let done = go(root, "01-a.md", at).expect("move");
        // Its whole number in `kapitel` goes on with the others, its name stays.
        let right = list(&[&right[..], &[("dank.md", "4")]].concat());
        assert_eq!(outline(root), [left.clone(), right]);
        assert_eq!(
            entry(root, "ereignisse/fest.md"),
            feast.replace("Kapitel 3", "Kapitel 4")
        );
        assert_eq!(undone(root, &done), Ok(vec![]));
        assert_eq!(files(root), before);
    }
}

#[test]
fn a_taken_name_moves_nothing() {
    // A folder is no chapter, so the outline does not show it.
    let dir = usual(&[]);
    let root = dir.path();
    fs::create_dir(manuscript(root, TO).join("03-abschied.md")).expect("folder");
    let before = files(root);
    assert_eq!(
        go(root, "02-abschied.md", 2),
        Err(ReorderError::Taken("03-abschied.md".into()))
    );
    assert_eq!(files(root), before);
}

#[test]
fn an_outline_older_than_the_books_moves_nothing() {
    let dir = usual(&[]);
    let root = dir.path();
    let old = seen(root);
    write(root, "baende/02-band/manuskript/01a-neu.md", "Neu.\n");
    let before = files(root);
    assert_eq!(
        move_chapter(root, (FROM, "01-ankunft.md"), TO, &old, Some(1)),
        Err(ReorderError::Changed)
    );
    assert_eq!(files(root), before);
}

#[test]
fn a_chapter_or_book_that_is_not_there_moves_nothing() {
    let dir = usual(&[]);
    let root = dir.path();
    let before = files(root);
    let now = |book: usize| -> Vec<String> {
        outline(root)[book].iter().map(|(f, _)| f.clone()).collect()
    };
    let go = |from: (&str, &str), to: &str, at| {
        let seen = now(usize::from(to == TO));
        move_chapter(root, from, to, &seen, Some(at))
    };
    assert_eq!(
        go((FROM, "01-ankunft.md"), TO, 3),
        Err(ReorderError::Changed)
    );
    assert_eq!(go((FROM, "09-weg.md"), TO, 1), Err(ReorderError::Changed));
    assert_eq!(
        go((FROM, "01-ankunft.md"), FROM, 1),
        Err(ReorderError::Changed)
    );
    // One folder under two names, where the file system ignores case.
    if root.join("baende/01-BAND").exists() {
        assert_eq!(
            go((FROM, "01-ankunft.md"), "01-BAND", 1),
            Err(ReorderError::Changed)
        );
    }
    assert_eq!(
        go((FROM, "01-ankunft.md"), "..", 1),
        Err(ReorderError::NoBook)
    );
    assert_eq!(
        go((FROM, "01-ankunft.md"), "09-weg", 1),
        Err(ReorderError::NoBook)
    );
    assert_eq!(files(root), before);
}

#[test]
fn a_failure_in_the_middle_takes_both_books_and_the_almanac_back() {
    // At the last name of either book something appears after the plan was checked.
    for (folder, taken) in [
        (TO, "03-sturm.md"),
        (TO, "02-abschied.md"),
        (FROM, "02-flut.md"),
    ] {
        let dir = usual(&[("ereignisse/sturm.md", EVENT)]);
        let root = dir.path();
        let mut before = files(root);
        let to = seen(root);
        let foreign = manuscript(root, folder).join(taken);
        let result = move_chapter_with(
            root,
            (FROM, "02-abschied.md"),
            (TO, &to, Some(1)),
            &mut |stage| {
                if stage == Stage::Saved {
                    fs::write(&foreign, "Fremd.\n").expect("write");
                }
            },
        );
        assert_eq!(result, Err(ReorderError::Taken(taken.into())), "{taken}");
        before.insert(foreign, b"Fremd.\n".to_vec());
        assert_eq!(files(root), before, "{taken}");
    }
}

#[test]
fn names_that_moved_on_one_by_one_go_back_in_the_other_order() {
    let dir = series(
        &[
            ("01-kapitel.md", "1"),
            ("02-abschied.md", "2"),
            ("03-kapitel.md", "3"),
        ],
        &[
            ("01-kapitel.md", "1"),
            ("02-kapitel.md", "2"),
            ("03-kapitel.md", "3"),
        ],
        &[],
    );
    let root = dir.path();
    let mut before = files(root);
    let to = seen(root);
    // The other book has made room and the chapter is there when the last step fails.
    let foreign = manuscript(root, FROM).join("02-kapitel.md");
    let result = move_chapter_with(
        root,
        (FROM, "02-abschied.md"),
        (TO, &to, Some(1)),
        &mut |stage| {
            if stage == Stage::Saved {
                fs::write(&foreign, "Fremd.\n").expect("write");
            }
        },
    );
    assert_eq!(result, Err(ReorderError::Taken("02-kapitel.md".into())));
    before.insert(foreign, b"Fremd.\n".to_vec());
    assert_eq!(files(root), before);
}

#[test]
fn a_record_with_other_names_than_chapters_is_refused() {
    let dir = usual(&[]);
    let root = dir.path();
    let done = go(root, "02-abschied.md", 1).expect("move");
    let before = files(root);
    for name in ["../02-abschied.md", ".versteckt.md", "02-abschied.txt"] {
        let mut file = done.clone();
        file.from_file = name.into();
        let mut from = done.clone();
        from.from_renames[0].0 = name.into();
        let mut to = done.clone();
        to.to_renames[0].0 = name.into();
        for record in [file, from, to] {
            assert_eq!(
                undo_move_chapter(root, &record),
                Err(ReorderError::Changed),
                "{name}"
            );
            assert_eq!(files(root), before, "{name}");
        }
    }
}

#[test]
fn a_chapter_changed_from_outside_meanwhile_takes_everything_back() {
    let dir = usual(&[("ereignisse/sturm.md", EVENT)]);
    let root = dir.path();
    let mut before = files(root);
    let to = seen(root);
    let changed = manuscript(root, TO).join("02-sturm.md");
    let result = move_chapter_with(
        root,
        (FROM, "02-abschied.md"),
        (TO, &to, Some(1)),
        &mut |stage| {
            if stage == Stage::Planned {
                fs::write(&changed, "Von außen.\n").expect("write");
            }
        },
    );
    // Both books may have a file of that name, so the message says which.
    assert_eq!(
        result,
        Err(ReorderError::ChangedOnDisk("02-band/02-sturm.md".into()))
    );
    before.insert(changed, "Von außen.\n".into());
    assert_eq!(files(root), before);
}

#[test]
fn text_written_since_the_move_stays_on_the_way_back() {
    let dir = usual(&[]);
    let root = dir.path();
    let mut before = files(root);
    let done = go(root, "02-abschied.md", 0).expect("move");
    let path = manuscript(root, TO).join(&done.to_file);
    let text = fs::read_to_string(&path).expect("read") + "Neuer Satz.\n";
    fs::write(&path, text).expect("write");
    undo_move_chapter(root, &done).expect("back");
    before
        .get_mut(&manuscript(root, FROM).join("02-abschied.md"))
        .expect("chapter")
        .extend(b"Neuer Satz.\n");
    assert_eq!(files(root), before);
}

#[test]
fn the_way_back_is_refused_in_other_books_than_the_move_left() {
    let dir = usual(&[]);
    let root = dir.path();
    let done = go(root, "02-abschied.md", 1).expect("move");
    // Another number by hand.
    let path = manuscript(root, TO).join("03-sturm.md");
    let text = fs::read_to_string(&path).expect("read");
    fs::write(&path, text.replace("kapitel: 3", "kapitel: 7")).expect("write");
    let before = files(root);
    assert_eq!(
        undo_move_chapter(root, &done),
        Err(ReorderError::ChangedOnDisk("02-band/03-sturm.md".into()))
    );
    assert_eq!(files(root), before);
    fs::write(&path, text).expect("write");
    // Another chapter in either book.
    for folder in [FROM, TO] {
        let new = manuscript(root, folder).join("04-neu.md");
        fs::write(&new, "Neu.\n").expect("write");
        let before = files(root);
        assert_eq!(undo_move_chapter(root, &done), Err(ReorderError::Changed));
        assert_eq!(files(root), before);
        fs::remove_file(new).expect("remove");
    }
    undo_move_chapter(root, &done).expect("back");
}

#[test]
fn a_failure_on_the_way_back_leaves_the_move_as_it_was() {
    let dir = usual(&[("ereignisse/sturm.md", EVENT)]);
    let root = dir.path();
    let done = go(root, "02-abschied.md", 1).expect("move");
    let mut before = files(root);
    let foreign = manuscript(root, FROM).join("03-flut.md");
    let result = undo_move_chapter_with(root, &done, &mut |stage| {
        if stage == Stage::Saved {
            fs::write(&foreign, "Fremd.\n").expect("write");
        }
    });
    assert_eq!(result, Err(ReorderError::Taken("03-flut.md".into())));
    before.insert(foreign, b"Fremd.\n".to_vec());
    assert_eq!(files(root), before);
}

#[cfg(unix)]
#[test]
fn links_and_locked_folders_are_refused_before_any_write() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = usual(&[]);
    let root = dir.path();
    let before = files(root);
    for folder in [FROM, TO] {
        let path = manuscript(root, folder);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o555)).expect("lock");
        let result = go(root, "02-abschied.md", 1);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("unlock");
        assert!(matches!(result, Err(ReorderError::Write(_))), "{result:?}");
        assert_eq!(files(root), before);
    }
    let other = tempfile::tempdir().expect("temp");
    fs::remove_dir_all(manuscript(root, TO)).expect("remove");
    symlink(other.path(), manuscript(root, TO)).expect("link");
    assert_eq!(
        move_chapter(root, (FROM, "02-abschied.md"), TO, &[], Some(0)),
        Err(ReorderError::Link("manuskript".into()))
    );
    assert_eq!(fs::read_dir(other.path()).expect("read dir").count(), 0);
}
