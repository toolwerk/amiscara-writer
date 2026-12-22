//! Setting typography, calendar file and the ignored names of a series in its
//! `reihe.yml`.

use std::fs;
use std::path::Path;

use writer_ffi::{
    DashStyle, NameScanner, QuoteStyle, SeriesTypography, SettingFailure, add_series_ignored_name,
    load_series, set_series_calendar, set_series_typography,
};

const SERIES: &str = "# Reihe\ntitel: Reihe\nkalender: almanach/zeit/kalender.md # eigener\ntypografie:\n  anfuehrungszeichen: deutsch\ntagesziel_woerter: 500\n";

fn path_string(path: &Path) -> String {
    path.to_str().expect("UTF-8 path").to_owned()
}

fn series(text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp");
    fs::write(dir.path().join("reihe.yml"), text).expect("reihe.yml");
    dir
}

fn file(dir: &tempfile::TempDir) -> String {
    fs::read_to_string(dir.path().join("reihe.yml")).expect("reihe.yml")
}

/// The names of everything in the series folder, to see that nothing else was written.
fn names(dir: &tempfile::TempDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.path())
        .expect("folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn typography_changes_only_its_lines() {
    let dir = series(SERIES);
    let wanted = SeriesTypography {
        quotes: QuoteStyle::French,
        dash: DashStyle::EnDash,
    };
    set_series_typography(
        path_string(dir.path()),
        Some(wanted.quotes),
        Some(wanted.dash),
    )
    .expect("set");
    assert_eq!(
        file(&dir),
        "# Reihe\ntitel: Reihe\nkalender: almanach/zeit/kalender.md # eigener\ntypografie:\n  anfuehrungszeichen: franzoesisch\n  gedankenstrich: halbgeviert\ntagesziel_woerter: 500\n"
    );
    assert_eq!(names(&dir), ["reihe.yml"]);
    let outline = load_series(path_string(dir.path())).expect("load");
    assert_eq!(outline.typography, wanted);
    assert_eq!(outline.daily_word_goal, Some(500));
}

#[test]
fn typography_keeps_windows_line_endings() {
    let dir = series("titel: Reihe\r\ntypografie:\r\n  gedankenstrich: geviert\r\n");
    set_series_typography(
        path_string(dir.path()),
        Some(QuoteStyle::Swiss),
        Some(DashStyle::Off),
    )
    .expect("set");
    assert_eq!(
        file(&dir),
        "titel: Reihe\r\ntypografie:\r\n  gedankenstrich: aus\r\n  anfuehrungszeichen: schweizerisch\r\n"
    );
}

#[test]
fn one_rule_is_set_without_the_other() {
    // The other rule was changed outside since the app read the file.
    let dir = series(
        "titel: Reihe\ntypografie:\n  anfuehrungszeichen: deutsch\n  gedankenstrich:   halbgeviert # neu\n",
    );
    set_series_typography(path_string(dir.path()), Some(QuoteStyle::French), None).expect("set");
    assert_eq!(
        file(&dir),
        "titel: Reihe\ntypografie:\n  anfuehrungszeichen: franzoesisch\n  gedankenstrich:   halbgeviert # neu\n"
    );
    set_series_typography(path_string(dir.path()), None, Some(DashStyle::EmDash)).expect("set");
    assert_eq!(
        file(&dir),
        "titel: Reihe\ntypografie:\n  anfuehrungszeichen: franzoesisch\n  gedankenstrich: geviert # neu\n"
    );
}

#[test]
fn the_calendar_is_set_and_removed() {
    let dir = series(SERIES);
    let path = path_string(dir.path());
    assert_eq!(
        load_series(path.clone()).expect("load").calendar.as_deref(),
        Some("almanach/zeit/kalender.md")
    );
    set_series_calendar(path.clone(), Some("almanach/zeit/neu.md".to_owned())).expect("set");
    assert_eq!(file(&dir), SERIES.replace("kalender.md", "neu.md"));
    assert_eq!(
        load_series(path.clone()).expect("load").calendar.as_deref(),
        Some("almanach/zeit/neu.md")
    );
    set_series_calendar(path.clone(), None).expect("remove");
    assert_eq!(
        file(&dir),
        "# Reihe\ntitel: Reihe\ntypografie:\n  anfuehrungszeichen: deutsch\ntagesziel_woerter: 500\n"
    );
    assert_eq!(load_series(path).expect("load").calendar, None);
    assert_eq!(names(&dir), ["reihe.yml"]);
}

#[test]
fn a_refused_calendar_line_is_shown_and_can_be_removed() {
    let dir = series("titel: Reihe\nkalender: ../andere/kalender.md\n");
    let path = path_string(dir.path());
    let outline = load_series(path.clone()).expect("load");
    assert_eq!(outline.calendar, None);
    assert!(outline.calendar_refused);
    set_series_calendar(path.clone(), None).expect("remove");
    assert_eq!(file(&dir), "titel: Reihe\n");
    assert!(!load_series(path).expect("load").calendar_refused);
    let fine = series(SERIES);
    assert!(
        !load_series(path_string(fine.path()))
            .expect("load")
            .calendar_refused
    );
}

#[test]
fn a_calendar_name_the_core_would_not_take_is_refused_with_its_reason() {
    let dir = series(SERIES);
    let refused = set_series_calendar(
        path_string(dir.path()),
        Some("almanach/zeit/ka\u{200b}lender.md".to_owned()),
    );
    let Err(SettingFailure::Refused { reason }) = refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("unsichtbaren Zeichen"), "{reason}");
    assert_eq!(file(&dir), SERIES);
}

#[test]
fn a_refused_setting_writes_nothing() {
    let dir = series(SERIES);
    let path = path_string(dir.path());
    let outside = set_series_calendar(path.clone(), Some("../kalender.md".to_owned()));
    assert!(
        matches!(outside, Err(SettingFailure::Refused { .. })),
        "{outside:?}"
    );
    assert_eq!(file(&dir), SERIES);

    let braces = series("titel: Reihe\ntypografie: {gedankenstrich: geviert}\n");
    let refused = set_series_typography(
        path_string(braces.path()),
        Some(QuoteStyle::German),
        Some(DashStyle::Off),
    );
    assert!(
        matches!(refused, Err(SettingFailure::Refused { .. })),
        "{refused:?}"
    );
    assert_eq!(
        file(&braces),
        "titel: Reihe\ntypografie: {gedankenstrich: geviert}\n"
    );

    let mixed = series("titel: Reihe\r\nsprache: de\n");
    let refused = set_series_calendar(path_string(mixed.path()), Some("a/k.md".to_owned()));
    assert!(
        matches!(refused, Err(SettingFailure::Refused { .. })),
        "{refused:?}"
    );
    assert_eq!(file(&mixed), "titel: Reihe\r\nsprache: de\n");
}

#[test]
fn a_missing_or_linked_file_is_not_changed() {
    let empty = tempfile::tempdir().expect("temp");
    let missing = set_series_calendar(path_string(empty.path()), None);
    assert!(
        matches!(missing, Err(SettingFailure::Read { .. })),
        "{missing:?}"
    );

    #[cfg(unix)]
    {
        let target = series(SERIES);
        let linked = tempfile::tempdir().expect("temp");
        std::os::unix::fs::symlink(
            target.path().join("reihe.yml"),
            linked.path().join("reihe.yml"),
        )
        .expect("link");
        let result = set_series_calendar(path_string(linked.path()), None);
        assert!(
            matches!(result, Err(SettingFailure::Read { .. })),
            "{result:?}"
        );
        assert_eq!(file(&target), SERIES);
    }
}

#[test]
fn an_ignored_word_is_added_to_the_ignored_names_and_no_longer_new() {
    let dir = series(SERIES);
    let path = path_string(dir.path());
    let text = "Sie traf Quastenfels mit Markt.";
    let scanner = NameScanner::open(path.clone()).expect("scanner");
    let unknown: Vec<String> = scanner
        .scan(text.to_owned(), None)
        .unknown
        .into_iter()
        .map(|u| u.name)
        .collect();
    assert_eq!(unknown, ["Quastenfels", "Markt"]);

    add_series_ignored_name(path.clone(), "Markt".to_owned()).expect("add");
    assert_eq!(
        file(&dir),
        format!("{SERIES}erwaehnungen:\n  ignoriert: [Markt]\n")
    );
    // Twice is once.
    add_series_ignored_name(path.clone(), "markt".to_owned()).expect("again");
    assert_eq!(
        file(&dir),
        format!("{SERIES}erwaehnungen:\n  ignoriert: [Markt]\n")
    );
    let scanner = NameScanner::open(path.clone()).expect("scanner");
    let unknown: Vec<String> = scanner
        .scan(text.to_owned(), None)
        .unknown
        .into_iter()
        .map(|u| u.name)
        .collect();
    assert_eq!(unknown, ["Quastenfels"]);

    let refused = add_series_ignored_name(path, "zwei Worte".to_owned());
    assert!(
        matches!(refused, Err(SettingFailure::Refused { .. })),
        "{refused:?}"
    );
    assert_eq!(names(&dir), ["reihe.yml"]);
}

#[test]
fn ignoring_leaves_the_exceptions_alone() {
    let text = format!("{SERIES}erwaehnungen:\n  ausnahmen: [Stempel] # Ämter\n");
    let dir = series(&text);
    add_series_ignored_name(path_string(dir.path()), "Quastenfels".to_owned()).expect("add");
    assert_eq!(file(&dir), format!("{text}  ignoriert: [Quastenfels]\n"));
}
