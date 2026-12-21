//! The writing log in the series folder: one file for each device, added up for reading.

use std::fs;
use std::path::{Path, PathBuf};

use writer_model::writing_log::{LOG_FOLDER, MAX_LOG_BYTES, MAX_LOG_DAYS, MAX_LOG_FILES};
use writer_model::{LogDays, LogError, WritingLog, book_writing, is_log_id, load_series};

const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "fedcba9876543210fedcba9876543210";
const ONE: &str = "11111111111111111111111111111111";
const TWO: &str = "22222222222222222222222222222222";

fn series() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("reihe.yml"), "titel: Test\n").expect("reihe.yml");
    dir
}

fn read_writing_log(root: &Path, device: &str) -> WritingLog {
    writer_model::read_writing_log(root, device).expect("readable")
}

fn days(list: &[(&str, i64)]) -> LogDays {
    list.iter().map(|(d, w)| ((*d).to_owned(), *w)).collect()
}

#[test]
fn tells_whether_a_file_of_an_id_is_there() {
    let dir = series();
    let root = dir.path();
    let has = |device| writer_model::has_writing_log(root, device);
    assert_eq!(has(A), Ok(false), "no folder yet");
    assert!(!root.join(LOG_FOLDER).exists(), "asking creates nothing");
    book_writing(root, A, ONE, &days(&[("2026-12-21", 1)])).expect("booked");
    assert_eq!(has(A), Ok(true));
    assert_eq!(has(B), Ok(false));
    fs::write(file(root, B), "version: 2\n").expect("not understood");
    assert_eq!(has(B), Ok(true), "there, even if not understood");
    assert_eq!(has("../reihe"), Err(LogError::Input));
    fs::remove_file(root.join("reihe.yml")).expect("no series");
    assert_eq!(has(A), Err(LogError::NoSeries));
}

fn file(root: &Path, device: &str) -> PathBuf {
    root.join(LOG_FOLDER).join(format!("{device}.yml"))
}

#[test]
fn two_devices_count_together_and_write_only_their_own_file() {
    let dir = series();
    let root = dir.path();
    assert_eq!(read_writing_log(root, A), Default::default());
    book_writing(
        root,
        A,
        ONE,
        &days(&[("2026-12-20", 100), ("2026-12-21", 40)]),
    )
    .expect("booked");
    let first = fs::read(file(root, A)).expect("file of A");
    book_writing(root, B, TWO, &days(&[("2026-12-21", -15)])).expect("booked");
    assert_eq!(fs::read(file(root, A)).expect("file of A"), first);

    let log = read_writing_log(root, A);
    assert_eq!(log.days, days(&[("2026-12-20", 100), ("2026-12-21", 25)]));
    assert_eq!(log.last_booking.as_deref(), Some(ONE));
    assert_eq!(read_writing_log(root, B).last_booking.as_deref(), Some(TWO));

    book_writing(root, A, TWO, &days(&[("2026-12-21", 5)])).expect("booked");
    assert_eq!(read_writing_log(root, B).days["2026-12-21"], 30);
    // The folder is no part of the series that is loaded and gives no message.
    let loaded = load_series(root).expect("series");
    assert!(loaded.messages.is_empty(), "{:?}", loaded.messages);
}

#[test]
fn the_file_names_nothing_but_ids_and_days() {
    let dir = series();
    book_writing(dir.path(), A, ONE, &days(&[("2026-12-21", 512)])).expect("booked");
    let text = fs::read_to_string(file(dir.path(), A)).expect("file");
    assert_eq!(
        text,
        format!(
            "# Wörter je Tag, auf einem Gerät geschrieben. Writer pflegt diese Datei und schreibt sie neu.\nversion: 1\ngeraet: \"{A}\"\nbuchung: \"{ONE}\"\ntage:\n  \"2026-12-21\": 512\n"
        )
    );
}

#[test]
fn the_same_booking_counts_once() {
    let dir = series();
    for _ in 0..3 {
        book_writing(dir.path(), A, ONE, &days(&[("2026-12-21", 10)])).expect("booked");
    }
    assert_eq!(read_writing_log(dir.path(), A).days["2026-12-21"], 10);
    book_writing(dir.path(), A, TWO, &LogDays::new()).expect("booked");
    assert_eq!(read_writing_log(dir.path(), A).days["2026-12-21"], 10);
}

#[test]
fn copies_of_a_conflict_do_not_count() {
    let dir = series();
    let root = dir.path();
    book_writing(root, A, ONE, &days(&[("2026-12-21", 10)])).expect("booked");
    let own = file(root, A);
    let folder = root.join(LOG_FOLDER);
    for name in [
        format!("{A} (Konfliktkopie).yml"),
        format!("{A} 2.yml"),
        format!("{A}.yml.bak"),
        format!("{}.yml", A.to_uppercase()),
        // An id, but the content names another one.
        format!("{B}.yml"),
    ] {
        // On a disk that ignores upper and lower case this is the file itself.
        if !folder.join(&name).exists() {
            fs::copy(&own, folder.join(&name)).expect("copy");
        }
    }
    assert_eq!(read_writing_log(root, A).days["2026-12-21"], 10);
}

#[test]
fn what_is_not_understood_is_skipped_and_never_written_over() {
    let good = format!("version: 1\ngeraet: \"{A}\"\nbuchung: \"{ONE}\"\ntage:\n");
    let own = format!("{good}  \"2026-12-21\": 3\n");
    for text in [
        String::new(),
        "kein Verlauf".to_owned(),
        own.replace("version: 1", "version: 2"),
        own.replace("version: 1\n", ""),
        own.replace(ONE, "x"),
        own.replace(A, B),
        format!("{own}neu: 1\n"),
        format!("{own}tage: {{}}\n"),
        format!("{own}version: 1\n"),
        format!("{own}---\nversion: 1\n"),
        format!("{good}  \"2026-13-21\": 3\n"),
        format!("{good}  \"2026-12-21\": 3.5\n"),
        format!("{good}  \"2026-12-21\": [3]\n"),
        format!("{good}  \"2026-12-21\": 3\n  \"2026-12-21\": 4\n"),
        format!("{good}  \"2026-12-21\": 99999999999999999999\n"),
        format!("{good}  \"2026-12-21\": &a 3\n  \"2026-12-22\": *a\n"),
        format!("{own}#{}\n", "x".repeat(MAX_LOG_BYTES as usize)),
        // One day more than Writer keeps.
        (0..=MAX_LOG_DAYS).fold(good.clone(), |text, n| {
            text + &format!("  \"{:04}-01-01\": 1\n", 1000 + n)
        }),
    ] {
        let dir = series();
        fs::create_dir(dir.path().join(LOG_FOLDER)).expect("folder");
        fs::write(file(dir.path(), A), &text).expect("file");
        assert_eq!(
            read_writing_log(dir.path(), A),
            Default::default(),
            "{text:.200}"
        );
        assert!(
            matches!(
                book_writing(dir.path(), A, TWO, &days(&[("2026-12-21", 1)])),
                Err(LogError::NotUnderstood(_))
            ),
            "{text:.200}"
        );
        assert_eq!(fs::read_to_string(file(dir.path(), A)).expect("file"), text);
    }
}

#[test]
fn removes_a_file_tried_earlier_and_nothing_else() {
    let dir = series();
    let folder = dir.path().join(LOG_FOLDER);
    fs::create_dir(&folder).expect("folder");
    fs::write(folder.join(".schreibverlauf-1-0.amiscara-tmp"), "").expect("left");
    fs::write(folder.join("notiz.md"), "").expect("note");
    book_writing(dir.path(), A, ONE, &days(&[("2026-12-21", 1)])).expect("booked");
    let mut names: Vec<String> = fs::read_dir(&folder)
        .expect("folder")
        .map(|e| e.expect("entry").file_name().into_string().expect("name"))
        .collect();
    names.sort();
    assert_eq!(names, [format!("{A}.yml"), "notiz.md".to_owned()]);
}

#[test]
fn numbers_never_overflow() {
    let dir = series();
    book_writing(dir.path(), A, ONE, &days(&[("2026-12-21", i64::MAX)])).expect("booked");
    book_writing(dir.path(), A, TWO, &days(&[("2026-12-21", 5)])).expect("booked");
    book_writing(dir.path(), B, ONE, &days(&[("2026-12-21", 5)])).expect("booked");
    assert_eq!(read_writing_log(dir.path(), A).days["2026-12-21"], i64::MAX);
}

#[test]
fn keeps_the_newest_days_and_reads_the_own_file_among_many() {
    let dir = series();
    let many: LogDays = (0..MAX_LOG_DAYS + 5)
        .map(|n| (format!("{:04}-01-01", 1000 + n), 1))
        .collect();
    book_writing(dir.path(), B, ONE, &many).expect("booked");
    let kept = read_writing_log(dir.path(), B).days;
    assert_eq!(kept.len(), MAX_LOG_DAYS);
    assert!(!kept.contains_key("1004-01-01") && kept.contains_key("1005-01-01"));
    // Days in the future never push out the ones booked now.
    let future: LogDays = (0..MAX_LOG_DAYS)
        .map(|n| (format!("{:04}-01-01", 9000 + n), 1))
        .collect();
    assert_eq!(future.len(), MAX_LOG_DAYS);
    book_writing(dir.path(), B, TWO, &future).expect("booked");
    assert_eq!(read_writing_log(dir.path(), B).days, future);
    book_writing(dir.path(), B, ONE, &days(&[("2026-12-21", 7)])).expect("booked");
    let kept = read_writing_log(dir.path(), B).days;
    assert_eq!(kept.len(), MAX_LOG_DAYS);
    assert_eq!(kept["2026-12-21"], 7);
    fs::remove_file(file(dir.path(), B)).expect("remove");

    let last = "f".repeat(32);
    book_writing(dir.path(), &last, ONE, &days(&[("2026-12-21", 1000)])).expect("booked");
    for n in 0..MAX_LOG_FILES {
        book_writing(
            dir.path(),
            &format!("{n:032x}"),
            ONE,
            &days(&[("2026-12-21", 1)]),
        )
        .expect("booked");
    }
    let log = read_writing_log(dir.path(), &last);
    assert_eq!(log.days["2026-12-21"], 999 + MAX_LOG_FILES as i64);
    assert_eq!(log.last_booking.as_deref(), Some(ONE));
}

#[test]
fn nothing_is_written_into_a_folder_that_is_no_series() {
    let dir = tempfile::tempdir().expect("tempdir");
    let one = days(&[("2026-12-21", 1)]);
    assert_eq!(
        book_writing(dir.path(), A, ONE, &one),
        Err(LogError::NoSeries)
    );
    assert_eq!(fs::read_dir(dir.path()).expect("folder").count(), 0);
    // Not the same as an empty log: the volume may be gone for a moment.
    for root in [dir.path().to_owned(), dir.path().join("weg")] {
        assert_eq!(
            writer_model::read_writing_log(&root, A),
            Err(LogError::NoSeries)
        );
    }
    assert_eq!(
        book_writing(&dir.path().join("weg"), A, ONE, &one),
        Err(LogError::NoSeries)
    );
}

#[test]
fn refuses_ids_and_days_that_are_none() {
    assert!(is_log_id(A));
    let dir = series();
    let one = days(&[("2026-12-21", 1)]);
    for id in [
        "",
        "../reihe",
        &A[1..],
        &A.to_uppercase(),
        "MacBook von jemand",
    ] {
        assert!(!is_log_id(id));
        assert_eq!(
            book_writing(dir.path(), id, ONE, &one),
            Err(LogError::Input)
        );
        assert_eq!(book_writing(dir.path(), A, id, &one), Err(LogError::Input));
    }
    for day in [
        "",
        "heute",
        "2026-00-01",
        "2026-12-32",
        "2026-1-1-1",
        "äöüäö",
    ] {
        assert_eq!(
            book_writing(dir.path(), A, ONE, &days(&[(day, 1)])),
            Err(LogError::Input),
            "{day}"
        );
    }
    assert!(!dir.path().join(LOG_FOLDER).exists());
}

#[cfg(unix)]
#[test]
fn follows_no_link_and_keeps_the_file_without_the_right_to_write() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let one = days(&[("2026-12-21", 1)]);
    let outside = tempfile::tempdir().expect("tempdir");
    let dir = series();
    symlink(outside.path(), dir.path().join(LOG_FOLDER)).expect("link");
    assert!(matches!(
        book_writing(dir.path(), A, ONE, &one),
        Err(LogError::NotUnderstood(_))
    ));
    assert_eq!(fs::read_dir(outside.path()).expect("folder").count(), 0);

    let dir = series();
    book_writing(dir.path(), B, ONE, &one).expect("booked");
    let foreign = outside.path().join("fremd.yml");
    fs::rename(file(dir.path(), B), &foreign).expect("rename");
    symlink(&foreign, file(dir.path(), B)).expect("link");
    assert_eq!(read_writing_log(dir.path(), A), Default::default());
    assert!(matches!(
        book_writing(dir.path(), B, TWO, &one),
        Err(LogError::NotUnderstood(_))
    ));

    let dir = series();
    book_writing(dir.path(), A, ONE, &one).expect("booked");
    let before = fs::read(file(dir.path(), A)).expect("file");
    fs::set_permissions(file(dir.path(), A), fs::Permissions::from_mode(0o444)).expect("rights");
    // Root may write everywhere; the case cannot be made then.
    if fs::OpenOptions::new()
        .append(true)
        .open(file(dir.path(), A))
        .is_err()
    {
        assert!(matches!(
            book_writing(dir.path(), A, TWO, &one),
            Err(LogError::Write(_))
        ));
        assert_eq!(fs::read(file(dir.path(), A)).expect("file"), before);
    }

    // In a folder where no file can be created nothing is written in place either.
    let dir = series();
    book_writing(dir.path(), A, ONE, &one).expect("booked");
    let folder = dir.path().join(LOG_FOLDER);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("rights");
    if fs::write(folder.join("probe"), "").is_err() {
        assert!(matches!(
            book_writing(dir.path(), A, TWO, &one),
            Err(LogError::Write(_))
        ));
        assert_eq!(fs::read(file(dir.path(), A)).expect("file"), before);
    }
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).expect("rights");
    if fs::read_dir(&folder).is_err() {
        assert!(matches!(
            writer_model::read_writing_log(dir.path(), A),
            Err(LogError::Read(_))
        ));
        // Not `false`: the id would be dropped and a booking done count twice.
        assert!(matches!(
            writer_model::has_writing_log(dir.path(), A),
            Err(LogError::Read(_))
        ));
    }
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("rights");
}
