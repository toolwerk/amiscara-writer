//! Word counts in the outline and setting the goals in the files of a series.

use std::fs;
use std::path::Path;

use writer_ffi::{
    GoalFailure, load_series, manuscript_word_count, set_book_word_goal, set_daily_word_goal,
};
use writer_model::testdaten::reihe_pfad;

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

/// A small series in a temporary folder.
fn series() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    let book = dir.path().join("baende/01-band");
    fs::create_dir_all(book.join("manuskript")).expect("folders");
    fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("reihe.yml");
    fs::write(
        book.join("band.yml"),
        "titel: Band\nziel_woerter: 100 # grob\n",
    )
    .expect("band.yml");
    fs::write(
        book.join("manuskript/01-anfang.md"),
        "---\ntitel: Anfang\n---\n# Anfang\n\nEins zwei drei. <!-- vier -->\n\n## Werkstatt\n\nfünf\n",
    )
    .expect("chapter");
    fs::write(book.join("manuskript/02-weiter.md"), "Vier fünf.\n").expect("chapter");
    dir
}

#[test]
fn the_outline_has_words_and_goals() {
    let dir = series();
    let outline = load_series(path_string(dir.path())).expect("load");
    assert_eq!(outline.daily_word_goal, None);
    let book = &outline.books[0];
    assert_eq!(book.word_goal, Some(100));
    assert_eq!(
        book.chapters.iter().map(|c| c.words).collect::<Vec<_>>(),
        [4, 2]
    );
    assert_eq!(book.words, 6);
}

#[test]
fn the_words_of_the_test_series_match_the_core() {
    let root = reihe_pfad();
    let core = writer_model::load_series(&root).expect("core");
    let outline = load_series(path_string(&root)).expect("wrapper");
    for (book, folder) in outline.books.iter().zip(&core.books) {
        assert_eq!(book.words, folder.words());
        assert!(book.words > 0);
        for (chapter, file) in book.chapters.iter().zip(&folder.chapters) {
            assert_eq!(chapter.words, file.words);
        }
    }
}

#[test]
fn a_text_counts_like_its_file() {
    let dir = series();
    let path = dir.path().join("baende/01-band/manuskript/01-anfang.md");
    let text = fs::read_to_string(path).expect("chapter");
    assert_eq!(manuscript_word_count(text), 4);
    assert_eq!(manuscript_word_count(String::new()), 0);
}

#[test]
fn goals_are_set_in_the_files() {
    let dir = series();
    let root = path_string(dir.path());

    set_daily_word_goal(root.clone(), Some(1500)).expect("daily goal");
    assert_eq!(
        fs::read_to_string(dir.path().join("reihe.yml")).expect("read"),
        "titel: Reihe\ntagesziel_woerter: 1500\n"
    );
    set_book_word_goal(root.clone(), "01-band".into(), Some(90_000)).expect("book goal");
    assert_eq!(
        fs::read_to_string(dir.path().join("baende/01-band/band.yml")).expect("read"),
        "titel: Band\nziel_woerter: 90000 # grob\n"
    );
    let outline = load_series(root.clone()).expect("load");
    assert_eq!(outline.daily_word_goal, Some(1500));
    assert_eq!(outline.books[0].word_goal, Some(90_000));
    assert!(outline.messages.is_empty(), "{:?}", outline.messages);

    set_daily_word_goal(root.clone(), None).expect("no daily goal");
    set_book_word_goal(root.clone(), "01-band".into(), None).expect("no book goal");
    assert_eq!(
        fs::read_to_string(dir.path().join("reihe.yml")).expect("read"),
        "titel: Reihe\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("baende/01-band/band.yml")).expect("read"),
        "titel: Band\n"
    );
}

#[test]
fn line_endings_of_the_file_stay() {
    let dir = series();
    let file = dir.path().join("reihe.yml");
    fs::write(&file, "titel: Reihe\r\nsprache: de\r\n").expect("write");
    set_daily_word_goal(path_string(dir.path()), Some(7)).expect("set");
    assert_eq!(
        fs::read_to_string(&file).expect("read"),
        "titel: Reihe\r\nsprache: de\r\ntagesziel_woerter: 7\r\n"
    );
}

#[test]
fn a_refused_goal_writes_nothing() {
    let dir = series();
    let root = path_string(dir.path());
    let file = dir.path().join("baende/01-band/band.yml");
    let unusual = "titel: Band\nziel_woerter: [1]\n";
    fs::write(&file, unusual).expect("write");
    let refused = set_book_word_goal(root.clone(), "01-band".into(), Some(5)).expect_err("refused");
    assert!(
        matches!(refused, GoalFailure::Refused { .. }),
        "{refused:?}"
    );
    assert!(refused.to_string().contains("`ziel_woerter`"), "{refused}");
    assert_eq!(fs::read_to_string(&file).expect("read"), unusual);
}

#[test]
fn only_a_book_folder_of_the_series_is_changed() {
    let dir = series();
    let root = path_string(dir.path());
    for folder in ["", ".", "..", "../x", "a/b", "a\\b"] {
        assert_eq!(
            set_book_word_goal(root.clone(), folder.into(), Some(5)),
            Err(GoalFailure::NoBook),
            "{folder}"
        );
    }
    let missing =
        set_book_word_goal(root.clone(), "02-fehlt".into(), Some(5)).expect_err("missing");
    assert!(matches!(missing, GoalFailure::Read { .. }), "{missing:?}");
    assert!(!dir.path().join("baende/02-fehlt").exists());
}

#[cfg(unix)]
#[test]
fn nothing_is_changed_through_a_link() {
    let dir = series();
    let outside = tempfile::tempdir().expect("temp");
    let target = outside.path().join("band.yml");
    fs::write(&target, "titel: Fremd\n").expect("write");
    let book = dir.path().join("baende/01-band");
    fs::remove_file(book.join("band.yml")).expect("remove");
    std::os::unix::fs::symlink(&target, book.join("band.yml")).expect("link");
    let refused =
        set_book_word_goal(path_string(dir.path()), "01-band".into(), Some(5)).expect_err("link");
    assert!(matches!(refused, GoalFailure::Read { .. }), "{refused:?}");
    assert_eq!(fs::read_to_string(&target).expect("read"), "titel: Fremd\n");

    // A linked book folder neither.
    let linked = dir.path().join("baende/02-link");
    std::os::unix::fs::symlink(outside.path(), &linked).expect("link");
    let refused =
        set_book_word_goal(path_string(dir.path()), "02-link".into(), Some(5)).expect_err("link");
    assert!(matches!(refused, GoalFailure::Read { .. }), "{refused:?}");
    assert_eq!(fs::read_to_string(&target).expect("read"), "titel: Fremd\n");
}

#[test]
fn only_a_plain_file_of_limited_size_is_changed() {
    let dir = series();
    let root = path_string(dir.path());
    let file = dir.path().join("baende/01-band/band.yml");
    let large = format!("titel: Band\n# {}\n", "x".repeat(70 * 1024));
    fs::write(&file, &large).expect("write");
    let refused = set_book_word_goal(root.clone(), "01-band".into(), Some(5)).expect_err("large");
    assert!(matches!(refused, GoalFailure::Read { .. }), "{refused:?}");
    assert_eq!(fs::read_to_string(&file).expect("read"), large);

    fs::remove_file(&file).expect("remove");
    fs::create_dir(&file).expect("folder");
    let refused = set_book_word_goal(root, "01-band".into(), Some(5)).expect_err("folder");
    assert!(matches!(refused, GoalFailure::Read { .. }), "{refused:?}");
}

#[test]
fn a_file_with_mixed_line_endings_stays_untouched() {
    let dir = series();
    let file = dir.path().join("reihe.yml");
    // The last one has as many `\r` as `\n`.
    for mixed in [
        "titel: Reihe\r\nsprache: de\n",
        "titel: Reihe\nsprache: de\r\n",
        "titel: Reihe\r\n# a\rsprache: de\n",
    ] {
        fs::write(&file, mixed).expect("write");
        let refused = set_daily_word_goal(path_string(dir.path()), Some(7)).expect_err("mixed");
        assert!(
            matches!(refused, GoalFailure::Refused { .. }),
            "{refused:?}"
        );
        assert_eq!(fs::read_to_string(&file).expect("read"), mixed);
    }
}

#[cfg(unix)]
#[test]
fn a_pipe_instead_of_the_file_does_not_block() {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    let dir = series();
    for file in ["baende/01-band/band.yml", "reihe.yml"] {
        let path = dir.path().join(file);
        fs::remove_file(&path).expect("remove");
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo");
        assert!(made.success());
    }
    let root = path_string(dir.path());
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let book = set_book_word_goal(root.clone(), "01-band".into(), Some(5));
        let daily = set_daily_word_goal(root, Some(5));
        let _ = send.send((book, daily));
    });
    let (book, daily) = receive
        .recv_timeout(Duration::from_secs(10))
        .expect("setting a goal must not wait");
    for refused in [book, daily] {
        assert!(
            matches!(refused, Err(GoalFailure::Read { .. })),
            "{refused:?}"
        );
    }
}
