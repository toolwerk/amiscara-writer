//! The index over a series on disk.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use writer_index::{Certainty, IndexError, MentionIndex, Place};
use writer_model::{EntryKind, SeriesFolder, load_series, testdaten};

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    fs::write(path, text).expect("write");
}

/// A series with two books in `dir/reihe`.
fn series(dir: &Path) -> PathBuf {
    let root = dir.join("reihe");
    write(&root, "reihe.yml", "titel: Hafen\n");
    write(
        &root,
        "almanach/figuren/greta.md",
        "---\nname: Greta Tann\n---\n",
    );
    write(
        &root,
        "almanach/figuren/jost.md",
        "---\nname: Jost Tann\n---\n",
    );
    write(
        &root,
        "almanach/orte/hafen.md",
        "---\nname: Alter Hafen\n---\n",
    );
    write(&root, "baende/band-1/band.yml", "band: 1\ntitel: Eins\n");
    write(
        &root,
        "baende/band-1/manuskript/01-a.md",
        "Niemand.\n\nGreta kam.\nGreta ging.\n",
    );
    write(&root, "baende/band-1/manuskript/02-b.md", "Tann schwieg.\n");
    write(&root, "baende/band-2/band.yml", "band: 2\ntitel: Zwei\n");
    write(
        &root,
        "baende/band-2/manuskript/01-c.md",
        "Am Alten Hafen.\n\nDort stand Greta.\n",
    );
    root
}

fn load(root: &Path) -> SeriesFolder {
    load_series(root).expect("series")
}

fn place(book: &str, file: &str, line: usize) -> Option<Place> {
    Some(Place {
        book: book.to_owned(),
        file: file.to_owned(),
        line,
    })
}

/// Everything the index says, to compare two of them.
fn all(index: &MentionIndex, folder: &SeriesFolder) -> String {
    let chapters: Vec<_> = folder
        .books
        .iter()
        .flat_map(|b| b.chapters.iter().map(|c| (&b.folder, &c.file)))
        .map(|(b, c)| index.chapter(b, c).expect("chapter"))
        .collect();
    let register = index.register().expect("register");
    format!(
        "{register:?} {chapters:?} {:?}",
        index.books().expect("books")
    )
}

/// Every file below `root` with its content.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(folder) = open.pop() {
        for item in fs::read_dir(folder).expect("folder") {
            let path = item.expect("item").path();
            if path.is_dir() {
                found.insert(path.clone(), Vec::new());
                open.push(path);
            } else {
                found.insert(path.clone(), fs::read(&path).expect("read"));
            }
        }
    }
    found
}

#[test]
fn appearances_per_book_and_chapter_with_the_first_and_the_last() {
    let dir = tempfile::tempdir().expect("temp");
    let folder = load(&series(dir.path()));
    let mut index = MentionIndex::open(&dir.path().join("cache"), &folder.root).expect("open");
    index.update(&folder).expect("update");

    let greta = index.appearances(EntryKind::Figure, "greta").expect("read");
    let counts: Vec<_> = greta
        .chapters
        .iter()
        .map(|c| (c.book.as_str(), c.file.as_str(), c.certain, c.suggested))
        .collect();
    assert_eq!(
        counts,
        [
            ("band-1", "01-a.md", 2, 0),
            ("band-1", "02-b.md", 0, 1),
            ("band-2", "01-c.md", 1, 0),
        ]
    );
    assert_eq!(greta.first, place("band-1", "01-a.md", 3));
    assert_eq!(greta.last, place("band-2", "01-c.md", 3));

    // Only a suggestion: no first and no last place.
    let jost = index.appearances(EntryKind::Figure, "jost").expect("read");
    assert_eq!(
        (jost.chapters.len(), jost.first, jost.last),
        (1, None, None)
    );
    let none = index.appearances(EntryKind::Place, "jost").expect("read");
    assert!(none.chapters.is_empty());

    let register = index.register().expect("read");
    let ids: Vec<_> = register.iter().map(|(e, _)| e.id.as_str()).collect();
    assert_eq!(ids, ["greta", "jost", "hafen"]);
    let chapter = index.chapter("band-1", "02-b.md").expect("read");
    assert_eq!(chapter.len(), 1);
    assert_eq!(chapter[0].bytes, 0..4);
    assert_eq!(chapter[0].certainty, Certainty::Ambiguous);
    assert_eq!(chapter[0].entries.len(), 2);
    let books = index.books().expect("read");
    let books: Vec<_> = books
        .iter()
        .map(|b| (b.book.as_str(), b.chapters, b.certain, b.suggested))
        .collect();
    assert_eq!(books, [("band-1", 2, 2, 1), ("band-2", 1, 2, 0)]);
}

#[test]
fn certain_names_leave_out_the_suggestions() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    // A name inside a word with a hyphen is a suggestion as well; a link the timeline
    // reads itself.
    write(
        &root,
        "baende/band-2/manuskript/02-d.md",
        "Die Greta-Akte lag da.\n\n[[Jost Tann]] kam.\n",
    );
    let folder = load(&root);
    let mut index = MentionIndex::open(&dir.path().join("cache"), &folder.root).expect("open");
    assert!(index.certain_names().expect("read").is_empty());
    index.update(&folder).expect("update");
    let left_out = index.chapter("band-2", "02-d.md").expect("read");
    let certainties: Vec<_> = left_out.iter().map(|m| m.certainty).collect();
    assert_eq!(certainties, [Certainty::Compound, Certainty::Link]);

    let names = index.certain_names().expect("read");
    let found: Vec<_> = names
        .iter()
        .map(|m| {
            (
                m.kind,
                m.id.as_str(),
                m.book.as_str(),
                m.chapter.as_str(),
                m.line,
            )
        })
        .collect();
    // `Tann` in `02-b.md` may mean both figures, `Greta-Akte` is a compound, `[[Jost Tann]]` a
    // link: all are left out.
    assert_eq!(
        found,
        [
            (EntryKind::Figure, "greta", "band-1", "01-a.md", 3),
            (EntryKind::Figure, "greta", "band-1", "01-a.md", 4),
            (EntryKind::Place, "hafen", "band-2", "01-c.md", 1),
            (EntryKind::Figure, "greta", "band-2", "01-c.md", 3),
        ]
    );

    // The register reads the links from the index as well, after them in the chapter.
    let places = index.certain_places().expect("read");
    assert_eq!(places.len(), names.len() + 1);
    let link = places.last().expect("link");
    assert_eq!(
        (link.id.as_str(), link.chapter.as_str(), link.line),
        ("jost", "02-d.md", 3)
    );
}

#[test]
fn an_update_follows_the_files_like_a_new_index() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index.update(&load(&root)).expect("update");

    let steps: [&dyn Fn(); 5] = [
        &|| {
            write(
                &root,
                "baende/band-1/manuskript/01-a.md",
                "Greta.\n\nJost.\n",
            )
        },
        &|| write(&root, "baende/band-1/manuskript/00-neu.md", "Jost.\n"),
        &|| fs::remove_file(root.join("baende/band-1/manuskript/02-b.md")).expect("remove"),
        &|| {
            write(
                &root,
                "almanach/figuren/jost.md",
                "---\nname: Hanna Krug\n---\n",
            )
        },
        &|| {
            write(
                &root,
                "reihe.yml",
                "titel: Hafen\nerwaehnungen:\n  ausnahmen: [Greta]\n",
            )
        },
    ];
    for (n, step) in steps.iter().enumerate() {
        let before = all(&index, &load(&root));
        step();
        let folder = load(&root);
        index.update(&folder).expect("update");
        let mut fresh =
            MentionIndex::open(&dir.path().join(format!("neu-{n}")), &root).expect("open");
        fresh.rebuild(&folder).expect("rebuild");
        let now = all(&index, &folder);
        assert_eq!(now, all(&fresh, &folder), "step {n}");
        assert_ne!(now, before, "step {n}");
    }
}

#[test]
fn a_lost_or_damaged_index_is_built_anew_and_the_series_stays() {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path().join("reich");
    copy(&testdaten::reihe_pfad(), &root);
    let before = files(&root);
    let folder = load(&root);
    let cache = dir.path().join("cache");
    let mut index = MentionIndex::open(&cache, &root).expect("open");
    index.rebuild(&folder).expect("rebuild");
    let expected = all(&index, &folder);
    assert!(!index.register().expect("read").is_empty());
    let path = index.path().to_path_buf();
    drop(index);

    let whole = fs::read(&path).expect("read");
    let mut torn = whole.clone();
    torn[4096..].fill(0x55);
    // Gone, empty, no database, torn in the middle, of another version.
    let mut other = whole.clone();
    other[60..64].copy_from_slice(&99_u32.to_be_bytes());
    for damaged in [
        None,
        Some(Vec::new()),
        Some(b"x".repeat(5000)),
        Some(torn),
        Some(other),
    ] {
        match damaged {
            None => fs::remove_file(&path).expect("remove"),
            Some(bytes) => fs::write(&path, bytes).expect("write"),
        }
        let mut index = MentionIndex::open(&cache, &root).expect("open");
        assert!(index.register().expect("read").is_empty());
        index.update(&folder).expect("update");
        assert_eq!(all(&index, &folder), expected);
    }
    // Opened again without a change it still knows everything.
    let index = MentionIndex::open(&cache, &root).expect("open");
    assert_eq!(all(&index, &folder), expected);
    assert!(files(&root) == before, "the series was changed");
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("folder");
    for item in fs::read_dir(from).expect("folder") {
        let path = item.expect("item").path();
        let target = to.join(path.file_name().expect("name"));
        if path.is_dir() {
            copy(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copy");
        }
    }
}

#[test]
fn the_index_never_lies_in_the_series() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let before = files(&root);
    let mut places = vec![
        root.clone(),
        root.join("cache/tief"),
        root.join("baende/../x"),
    ];
    #[cfg(unix)]
    {
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&root, &link).expect("link");
        places.push(link.join("cache"));
        places.push(dir.path().join("neu/../reihe/cache"));
    }
    // The same folder under its other path; not every Mac has the temporary folder there.
    let other = Path::new("/System/Volumes/Data").join(
        root.canonicalize()
            .expect("path")
            .strip_prefix("/")
            .unwrap_or(&root),
    );
    if other.exists() {
        places.push(other.join("cache"));
    }
    for place in places {
        assert!(
            matches!(
                MentionIndex::open(&place, &root),
                Err(IndexError::Location(_))
            ),
            "{}",
            place.display()
        );
    }
    assert!(files(&root) == before);
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let cache = dir.path().join("cache");
    let path = MentionIndex::open(&cache, &root)
        .expect("open")
        .path()
        .to_path_buf();
    fs::remove_file(&path).expect("remove");
    let target = root.join("reihe.yml");
    std::os::unix::fs::symlink(&target, &path).expect("link");
    let before = fs::read(&target).expect("read");
    assert!(matches!(
        MentionIndex::open(&cache, &root),
        Err(IndexError::Location(_))
    ));
    assert_eq!(fs::read(&target).expect("read"), before);
}

#[test]
fn a_chapter_that_cannot_be_read_leaves_the_index() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let mut index = MentionIndex::open(&dir.path().join("cache"), &root).expect("open");
    index.update(&load(&root)).expect("update");
    fs::write(root.join("baende/band-2/manuskript/01-c.md"), b"Greta \xff").expect("write");
    index.update(&load(&root)).expect("update");
    assert!(index.chapter("band-2", "01-c.md").expect("read").is_empty());
    assert_eq!(index.books().expect("read").len(), 1);
}

/// A new index holds no chapter until the first update, and an update over a series without
/// chapters leaves it empty.
#[test]
fn an_index_is_empty_until_it_holds_a_chapter() {
    let dir = tempfile::tempdir().expect("dir");
    let root = series(dir.path());
    let cache = tempfile::tempdir().expect("cache");
    let mut index = MentionIndex::open(cache.path(), &root).expect("index");
    assert!(index.is_empty().expect("empty"));
    index.update(&load(&root)).expect("update");
    assert!(!index.is_empty().expect("filled"));
    let reopened = MentionIndex::open(cache.path(), &root).expect("again");
    assert!(!reopened.is_empty().expect("still filled"));

    let bare = dir.path().join("leer");
    write(&bare, "reihe.yml", "titel: Leer\n");
    let mut index = MentionIndex::open(cache.path(), &bare).expect("index");
    index.update(&load(&bare)).expect("update");
    assert!(index.is_empty().expect("no chapters"));
}

/// Another connection that holds the lock of a build: it has emptied the index but not
/// committed yet, as `amiscara-writer index` does while it reads every chapter.
fn hold_lock(index: &MentionIndex) -> rusqlite::Connection {
    let other = rusqlite::Connection::open(index.path()).expect("second connection");
    other
        .execute_batch(
            "BEGIN EXCLUSIVE; DELETE FROM candidate; DELETE FROM mention; DELETE FROM chapter;",
        )
        .expect("lock");
    other
}

/// Reading waits for no build of another program: opening, `is_empty` and the mentions
/// come at once, with the state of the last finished update.
#[test]
fn reading_does_not_wait_for_a_build() {
    let dir = tempfile::tempdir().expect("temp");
    let folder = load(&series(dir.path()));
    let cache = dir.path().join("cache");
    let mut index = MentionIndex::open(&cache, &folder.root).expect("open");
    index.update(&folder).expect("update");
    let before = index.certain_names().expect("names");
    assert!(!before.is_empty());
    let other = hold_lock(&index);

    let started = std::time::Instant::now();
    let reopened = MentionIndex::open(&cache, &folder.root).expect("open while locked");
    assert!(!reopened.is_empty().expect("empty"));
    assert_eq!(reopened.certain_names().expect("names"), before);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "waited {:?}",
        started.elapsed()
    );
    other.execute_batch("ROLLBACK").expect("rollback");
}

/// `try_update` gives up at once while another program writes, and updates afterwards.
#[test]
fn try_update_does_not_wait_for_a_build() {
    let dir = tempfile::tempdir().expect("temp");
    let root = series(dir.path());
    let folder = load(&root);
    let cache = dir.path().join("cache");
    let mut index = MentionIndex::open(&cache, &folder.root).expect("open");
    index.update(&folder).expect("update");
    write(&root, "baende/band-1/manuskript/02-b.md", "Jost schwieg.\n");
    let folder = load(&root);
    let other = hold_lock(&index);

    let started = std::time::Instant::now();
    assert!(!index.try_update(&folder).expect("busy is no error"));
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    // Afterwards `update` waits for the other program as before.
    let started = std::time::Instant::now();
    assert!(index.update(&folder).is_err_and(|e| e.is_busy()));
    assert!(started.elapsed() >= std::time::Duration::from_secs(4));
    other.execute_batch("ROLLBACK").expect("rollback");

    assert!(index.try_update(&folder).expect("free"));
    let jost = index.appearances(EntryKind::Figure, "jost").expect("jost");
    assert_eq!(jost.first, place("band-1", "02-b.md", 1));
}

/// A file without version, as another program leaves it for a moment while it creates the
/// index, is taken over and not deleted under its feet.
#[test]
fn a_file_being_created_is_not_deleted() {
    let dir = tempfile::tempdir().expect("temp");
    let folder = load(&series(dir.path()));
    let cache = dir.path().join("cache");
    let path = MentionIndex::open(&cache, &folder.root)
        .expect("open")
        .path()
        .to_owned();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{suffix}", path.display()));
    }
    let creator = rusqlite::Connection::open(&path).expect("creator");
    creator
        .execute_batch("PRAGMA user_version = 0")
        .expect("touch");
    #[cfg(unix)]
    let inode = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(&path).expect("file").ino()
    };

    let mut index = MentionIndex::open(&cache, &folder.root).expect("open");
    index.update(&folder).expect("update");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::metadata(&path).expect("file").ino(), inode);
    }
    let application: i32 = creator
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .expect("id");
    assert_ne!(application, 0);
}

/// A file with tables but without version is not Writer's: it is replaced.
#[test]
fn tables_without_a_version_are_replaced() {
    let dir = tempfile::tempdir().expect("temp");
    let folder = load(&series(dir.path()));
    let cache = dir.path().join("cache");
    let path = MentionIndex::open(&cache, &folder.root)
        .expect("open")
        .path()
        .to_owned();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{suffix}", path.display()));
    }
    rusqlite::Connection::open(&path)
        .expect("other")
        .execute_batch("CREATE TABLE meta (x)")
        .expect("table");

    let mut index = MentionIndex::open(&cache, &folder.root).expect("open");
    index.update(&folder).expect("update");
    assert!(!index.is_empty().expect("empty"));
}

/// An index from before the write-ahead log is switched on the next opening and keeps what
/// it holds.
#[test]
fn an_old_index_is_switched_to_the_log_and_kept() {
    let dir = tempfile::tempdir().expect("temp");
    let folder = load(&series(dir.path()));
    let cache = dir.path().join("cache");
    let path = {
        let mut index = MentionIndex::open(&cache, &folder.root).expect("open");
        index.update(&folder).expect("update");
        index.path().to_owned()
    };
    let mode = |db: &rusqlite::Connection, set: &str| -> String {
        db.query_row(&format!("PRAGMA journal_mode{set}"), [], |row| row.get(0))
            .expect("journal mode")
    };
    {
        let old = rusqlite::Connection::open(&path).expect("old");
        assert_eq!(mode(&old, " = DELETE"), "delete");
    }
    let before = {
        let old = rusqlite::Connection::open(&path).expect("old");
        let count: i64 = old
            .query_row("SELECT count(*) FROM mention", [], |row| row.get(0))
            .expect("count");
        count
    };
    assert!(before > 0);

    let index = MentionIndex::open(&cache, &folder.root).expect("open");
    let check = rusqlite::Connection::open(&path).expect("check");
    assert_eq!(mode(&check, ""), "wal");
    let after: i64 = check
        .query_row("SELECT count(*) FROM mention", [], |row| row.get(0))
        .expect("count");
    assert_eq!(after, before);
    assert!(!index.is_empty().expect("empty"));
}
