//! The list of findings: every finding of every check with the place it is about, and what
//! the author decided about it.
//!
//! [`review`] runs the checks and reads, for each finding with a line, that line from the
//! file: as an excerpt to show and as part of the mark that tells one finding from
//! another. A finding the author marked as intended is remembered in
//! `pruefung/gewollt.yml` in the series folder ([`set_intended`]), so the decision travels
//! with the series. The mark holds kind, file, message and a fingerprint of the line: if
//! the line changes, the finding is open again; if it only moves, it stays intended.
//! [`apply_suggestion`] carries out the proposal of a finding: it changes the one place
//! the proposal names and nothing if the file no longer reads the way the finding saw it.
//! Nothing here writes unless the author asked for it. The file is described for authors in `docs/format.md`.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use writer_core::{WriteRefusal, create_folder_below, replace_below};
use writer_index::{
    DECISIONS_FILE, DECISIONS_FOLDER, EntryRef, MAX_DECISIONS, MAX_DECISIONS_BYTES,
    MentionDecision, MentionPlace, parse_decisions, read_decisions, render_decisions,
};
use writer_model::text::{fingerprint, line_print as line_fingerprint, line_starts, lines};
use writer_model::{
    ALMANAC, BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_YAML_BYTES, ReadRefused, SERIES_FILE,
    SeriesFolder, Typography, one_line, read_series, read_text, yaml_quoted as quoted,
};
use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::scanner::TScalarStyle;

use crate::consistency::{MAX_FINDINGS, check_consistency};
use crate::finding::{Finding, Origin, Suggestion};
use crate::mentions::{check_mentions_in, suggested_in};
use crate::names::check_names_in;
use crate::style::check_style_in;
use crate::time::check_time_in;
use crate::typography::{check_chapter_typography, check_typography_in};

/// Folder of the series that holds what the author decided about findings.
pub const REVIEW_FOLDER: &str = writer_index::DECISIONS_FOLDER;

/// File in [`REVIEW_FOLDER`] with the findings marked as intended.
pub const INTENDED_FILE: &str = "gewollt.yml";

/// Most findings Writer remembers as intended.
pub const MAX_INTENDED: usize = 10_000;

/// Largest file of intended findings Writer reads or writes. Small on purpose: inside
/// brackets the YAML scanner keeps every token until they close, which costs well over a
/// hundred times the size of the file.
pub const MAX_INTENDED_BYTES: u64 = 1024 * 1024;

/// Longest excerpt of a line, in characters.
const MAX_EXCERPT_CHARS: usize = 160;

/// What tells one finding from another, also after the next check: the kind, the file,
/// the message and the line it is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IntendedMark {
    /// [`crate::FindingKind::id`].
    pub kind: String,
    /// The file relative to the series folder, parts joined with `/`.
    pub path: String,
    pub message: String,
    /// Fingerprint of the line without blanks at its edges, 16 hex digits; `None` for a
    /// finding about a file as a whole or a line that cannot be read.
    pub place: Option<String>,
}

/// Where a finding stood when the check read its file, to find the line again after the
/// file changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineAnchor {
    /// 1-based line in the file the check read.
    pub line: usize,
    /// Fingerprint of the line, see [`IntendedMark::place`].
    pub place: String,
    /// Whether no other line of the file read the same.
    pub alone: bool,
    /// Fingerprint of the whole file, without a byte order mark and whatever ends its
    /// lines: saving makes line ends alike.
    pub file: String,
}

impl LineAnchor {
    /// The 1-based line of `text`, the file as it is now, that holds the place: the same
    /// line in the unchanged file, else the only line that reads the same. `None` if that
    /// is not certain: the line is gone, empty or there twice, now or at the check.
    #[must_use]
    pub fn line_in(&self, text: &str) -> Option<usize> {
        if file_fingerprint(text) == self.file {
            return Some(self.line);
        }
        if !self.alone || self.place == fingerprint("") {
            return None;
        }
        let mut found = lines(text)
            .enumerate()
            .filter(|(_, line)| line_fingerprint(line) == self.place);
        match (found.next(), found.next()) {
            (Some((index, _)), None) => Some(index + 1),
            _ => None,
        }
    }
}

/// A finding in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFinding {
    pub finding: Finding,
    pub origin: Origin,
    /// The line of the finding on one line, cut after 160 characters; `None` without a
    /// line or if the file cannot be read.
    pub excerpt: Option<String>,
    pub mark: IntendedMark,
    /// `None` without a line or if the file cannot be read.
    pub anchor: Option<LineAnchor>,
    /// Whether the author marked it as intended.
    pub intended: bool,
}

/// The findings of all checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// In the order of the checks: by path, then by line.
    pub findings: Vec<ReviewFinding>,
    /// Why the intended findings could not be read, in German; every finding counts as
    /// open then.
    pub note: Option<String>,
}

/// Why a decision about a finding was not carried out. Nothing was written then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewError {
    /// `pruefung/gewollt.yml` cannot be read, so it is not written over; the reason.
    Store(String),
    /// There are [`MAX_INTENDED`] intended findings already, or the list would grow
    /// beyond [`MAX_INTENDED_BYTES`].
    Full,
    /// The path leaves the series folder, leads through a link or is no file Writer
    /// changes.
    Path,
    /// The line no longer reads the way the proposal expects.
    Changed,
    /// The proposal is none Writer carries out.
    Suggestion,
    Read(String),
    Write(String),
    /// `pruefung/erwaehnungen.yml` cannot be read, so it is not written over; the reason.
    Decisions(String),
}

impl fmt::Display for ReviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(reason) => write!(
                f,
                "`{REVIEW_FOLDER}/{INTENDED_FILE}` ist nicht lesbar, Writer ändert die Datei nicht: {reason}"
            ),
            Self::Full => write!(
                f,
                "Writer merkt sich höchstens {MAX_INTENDED} gewollte Funde in einer Datei bis {} MB.",
                MAX_INTENDED_BYTES / 1024 / 1024
            ),
            Self::Path => {
                f.write_str("Die Datei liegt nicht als gewöhnliche Datei im Reihenordner, Writer ändert sie nicht.")
            }
            Self::Changed => {
                f.write_str("Die Stelle hat sich geändert, Writer hat nichts geschrieben. Bitte neu prüfen.")
            }
            Self::Suggestion => f.write_str("Diesen Vorschlag kann Writer nicht übernehmen."),
            Self::Read(reason) => write!(f, "Die Datei konnte nicht gelesen werden: {reason}"),
            Self::Write(reason) => write!(f, "Die Datei konnte nicht gesichert werden: {reason}"),
            Self::Decisions(reason) => write!(
                f,
                "`{DECISIONS_FOLDER}/{DECISIONS_FILE}` ist nicht lesbar, Writer ändert die Datei nicht: {reason}"
            ),
        }
    }
}

impl std::error::Error for ReviewError {}

/// The part of the series a run is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewScope {
    /// Every chapter and the almanac.
    Series,
    /// The files of one book, given by the name of its folder under `baende/`.
    Book(String),
    /// One chapter: the folder of its book and its file name in `manuskript/`.
    Chapter { book: String, file: String },
}

impl ReviewScope {
    /// Whether `folder` has the book or the chapter of the scope.
    #[must_use]
    pub fn is_in(&self, folder: &SeriesFolder) -> bool {
        let book = |name: &String| folder.books.iter().find(|book| book.folder == *name);
        match self {
            ReviewScope::Series => true,
            ReviewScope::Book(name) => book(name).is_some(),
            ReviewScope::Chapter { book: name, file } => {
                book(name).is_some_and(|book| book.chapters.iter().any(|c| c.file == *file))
            }
        }
    }

    /// Whether the file at `path`, relative to the series folder, belongs to the scope.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        match self {
            ReviewScope::Series => true,
            ReviewScope::Book(book) => path.starts_with(Path::new(BOOKS).join(book)),
            ReviewScope::Chapter { book, file } => {
                path == Path::new(BOOKS).join(book).join(MANUSCRIPT).join(file)
            }
        }
    }
}

/// What a run checks: a part of the series and the checks to run on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRun {
    pub scope: ReviewScope,
    /// The checks to run; their order and repetitions do not matter. Without any there
    /// are no findings.
    pub checks: Vec<Origin>,
}

impl ReviewRun {
    /// Every check on the whole series.
    #[must_use]
    pub fn everything() -> Self {
        Self {
            scope: ReviewScope::Series,
            checks: Origin::ALL.to_vec(),
        }
    }
}

/// The findings of every check on `folder`: consistency, then time, then names, then style, then
/// typography, as long as there is room. Sorted by path, then by line, findings about a file as a whole
/// first, those of an earlier check before those of a later one at the same place; at
/// most [`MAX_FINDINGS`].
#[must_use]
pub fn all_findings(folder: &SeriesFolder) -> Vec<Finding> {
    run_findings(folder, &ReviewRun::everything())
}

/// The findings of the checks of `run` in the files of its scope, in the order and with
/// the limit of [`all_findings`]. A finding about an entry of the almanac belongs to the
/// whole series only; the checks still read the whole almanac.
#[must_use]
pub fn run_findings(folder: &SeriesFolder, run: &ReviewRun) -> Vec<Finding> {
    let mut findings = Vec::new();
    // Typography last: an old text has a finding at every quotation mark, and they shall
    // not take the room of the others.
    for origin in Origin::ALL {
        let room = MAX_FINDINGS - findings.len();
        if room == 0 {
            break;
        }
        if !run.checks.contains(&origin) {
            continue;
        }
        let found = match origin {
            Origin::Consistency => check_consistency(folder),
            Origin::Time => check_time_in(folder, &run.scope),
            Origin::Names => check_names_in(folder, &run.scope),
            Origin::Style => check_style_in(folder, &run.scope),
            Origin::Mentions => check_mentions_in(folder, &run.scope),
            Origin::Typography => check_typography_in(folder, &run.scope),
        };
        findings.extend(
            found
                .into_iter()
                .filter(|finding| run.scope.contains(&finding.path))
                .take(room),
        );
    }
    // Stable: the order of the checks holds at the same place.
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}

/// Runs every check on `folder`, loaded from `root`, and says for each finding where it
/// is and whether the author marked it as intended. Writes nothing.
#[must_use]
pub fn review(root: &Path, folder: &SeriesFolder) -> Review {
    review_run(root, folder, &ReviewRun::everything())
}

/// Like [`review`], but only with the checks of `run` in the files of its scope.
#[must_use]
pub fn review_run(root: &Path, folder: &SeriesFolder, run: &ReviewRun) -> Review {
    let (intended, note) = match read_store(root) {
        Ok(marks) => (marks, None),
        Err(reason) => (
            Vec::new(),
            Some(format!(
                "`{REVIEW_FOLDER}/{INTENDED_FILE}` ist nicht lesbar, alle Funde gelten als offen: {reason}"
            )),
        ),
    };
    let intended: std::collections::HashSet<IntendedMark> = intended.into_iter().collect();
    // The findings are sorted by path, so each file is read once.
    let mut file: Option<(PathBuf, Option<ReadFile>)> = None;
    let findings = run_findings(folder, run)
        .into_iter()
        .map(|finding| {
            let line = finding.line.and_then(|number| {
                if file.as_ref().is_none_or(|(path, _)| *path != finding.path) {
                    file = Some((
                        finding.path.clone(),
                        read_file(root, &finding.path).map(ReadFile::new),
                    ));
                }
                let file = file.as_ref().and_then(|(_, file)| file.as_ref())?;
                Some((number, file.line(number)?, file))
            });
            let anchor = line.map(|(line, text, file)| file.anchor(line, text));
            let line = line.map(|(_, text, _)| text);
            let mark = IntendedMark {
                kind: finding.kind.id().to_owned(),
                path: slashed(&finding.path),
                message: finding.message.clone(),
                place: anchor.as_ref().map(|anchor| anchor.place.clone()),
            };
            ReviewFinding {
                origin: finding.kind.origin(),
                excerpt: line.map(excerpt),
                intended: intended.contains(&mark),
                mark,
                anchor,
                finding,
            }
        })
        .collect();
    Review { findings, note }
}

/// Remembers the finding with `mark` as intended, or forgets it again.
///
/// Reads `pruefung/gewollt.yml` anew, changes the one entry and writes the whole file;
/// folder and file are created with the first intended finding. Comments of the author in
/// the file are not kept.
///
/// # Errors
///
/// [`ReviewError::Store`] if the file is there but cannot be read as the list Writer
/// wrote, [`ReviewError::Full`] at [`MAX_INTENDED`] entries, [`ReviewError::Write`] if
/// writing fails. Nothing is written then.
pub fn set_intended(root: &Path, mark: &IntendedMark, intended: bool) -> Result<(), ReviewError> {
    let mut marks = read_store(root).map_err(ReviewError::Store)?;
    let known = marks.contains(mark);
    match (known, intended) {
        (true, true) | (false, false) => return Ok(()),
        // Every copy, also one a hand or a merge put there twice.
        (true, false) => marks.retain(|m| m != mark),
        (false, true) => {
            if marks.len() >= MAX_INTENDED {
                return Err(ReviewError::Full);
            }
            marks.push(mark.clone());
        }
    }
    write_store(root, &marks)
}

/// Remembers which entry the place `place` means, `None` for none, in
/// `pruefung/erwaehnungen.yml` of the series in `root`; `file` is the chapter, relative to
/// the series folder, as a hint for the author. A decision for the same place before is
/// replaced. The index and the marks in the editor take it with their next update.
///
/// With `saved`, the decision comes from a finding of the saved file: then the chapter
/// `file` must still have the place as a suggestion, with `entry` among its candidates.
/// Without it (the editor, whose text may be ahead of the file) nothing is looked up.
///
/// # Errors
///
/// [`ReviewError::Changed`] if, with `saved`, the place is no longer in the file,
/// [`ReviewError::Decisions`] if the file is there but cannot be read as the list Writer
/// wrote, [`ReviewError::Full`] at [`MAX_DECISIONS`] decisions or beyond
/// [`MAX_DECISIONS_BYTES`], [`ReviewError::Write`] if writing fails or Writer could not
/// read the decision back. Nothing is written then.
pub fn decide_mention(
    root: &Path,
    place: &MentionPlace,
    entry: Option<EntryRef>,
    file: &str,
    saved: bool,
) -> Result<(), ReviewError> {
    if saved && !suggested_in(root, Path::new(file), place, entry.as_ref()) {
        return Err(ReviewError::Changed);
    }
    let _one_at_a_time = DECISIONS_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut decisions = read_decisions(root).map_err(ReviewError::Decisions)?;
    decisions.retain(|d| d.place != *place);
    if decisions.len() >= MAX_DECISIONS {
        return Err(ReviewError::Full);
    }
    decisions.push(MentionDecision {
        place: place.clone(),
        entry,
        file: file.to_owned(),
    });
    write_decisions(root, &decisions)
}

/// Forgets the decision about `place`, so that it is a suggestion again; nothing happens
/// without one.
///
/// # Errors
///
/// Like [`decide_mention`].
pub fn forget_mention(root: &Path, place: &MentionPlace) -> Result<(), ReviewError> {
    let _one_at_a_time = DECISIONS_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut decisions = read_decisions(root).map_err(ReviewError::Decisions)?;
    let before = decisions.len();
    decisions.retain(|d| d.place != *place);
    if decisions.len() == before {
        return Ok(());
    }
    write_decisions(root, &decisions)
}

/// Reading, changing and writing the decisions happens one at a time in this process, so
/// that two decisions made at once (on the card and in the list) both stay.
static DECISIONS_LOCK: Mutex<()> = Mutex::new(());

fn write_decisions(root: &Path, decisions: &[MentionDecision]) -> Result<(), ReviewError> {
    let text = render_decisions(decisions);
    if text.len() as u64 > MAX_DECISIONS_BYTES {
        return Err(ReviewError::Full);
    }
    // Never write what Writer would refuse to read, e.g. `nr: 0` from outside.
    if parse_decisions(&text).as_deref() != Ok(decisions) {
        return Err(ReviewError::Write(
            "Writer könnte die Entscheidung nicht wieder lesen (Nummer oder Eintrag ungültig)."
                .to_owned(),
        ));
    }
    let refused = |refusal: WriteRefusal| match refusal {
        WriteRefusal::Link => ReviewError::Decisions("Eine Verknüpfung liegt im Weg.".to_owned()),
        WriteRefusal::NotPlainFile => ReviewError::Decisions("Sie ist keine Datei.".to_owned()),
        WriteRefusal::Failed(e) => ReviewError::Write(e.to_string()),
    };
    create_folder_below(root, Path::new(DECISIONS_FOLDER)).map_err(|refusal| match refusal {
        WriteRefusal::NotPlainFile => {
            ReviewError::Decisions(format!("`{DECISIONS_FOLDER}` ist kein Ordner."))
        }
        other => refused(other),
    })?;
    replace_below(
        root,
        &Path::new(DECISIONS_FOLDER).join(DECISIONS_FILE),
        text.as_bytes(),
    )
    .map_err(refused)
}

/// Carries out the proposal `suggestion` of a finding about the file `path` (relative to
/// the series folder `root`) and saves. Everything else in the file stays, character by
/// character.
///
/// A proposal without a column replaces the age in the line of the history of an entry.
/// A proposal with a column replaces a quotation mark or a dash in a chapter: the file is
/// checked again as it is now, and only if that check makes this very proposal at this
/// very place is the one text replaced.
///
/// # Errors
///
/// [`ReviewError::Path`] if `path` is no entry file in `almanach/` (or, with a column, no
/// chapter file in the manuscript of a book) of the series, [`ReviewError::Suggestion`]
/// if the new age is no whole number, [`ReviewError::Changed`] if the line no longer
/// holds the old value, the check no longer makes the proposal or the file changed while
/// it was read, [`ReviewError::Read`] and [`ReviewError::Write`] if reading or saving
/// fails. Nothing is written then.
pub fn apply_suggestion(
    root: &Path,
    path: &Path,
    suggestion: &Suggestion,
) -> Result<(), ReviewError> {
    if suggestion.column.is_some() {
        return apply_mark(root, path, suggestion);
    }
    // Only a number goes into the file, never text that could add a cell or a line.
    if suggestion.new.is_empty() || !suggestion.new.chars().all(|c| c.is_ascii_digit()) {
        return Err(ReviewError::Suggestion);
    }
    // A history stands in an entry only.
    if path.components().next() != Some(Component::Normal(ALMANAC.as_ref())) {
        return Err(ReviewError::Path);
    }
    // The loader reads no larger entry, so no finding is about one.
    let text = read_for_change(root, path, ReviewError::Path)?;
    let starts = line_starts(&text);
    let index = suggestion.line.checked_sub(1).ok_or(ReviewError::Changed)?;
    let start = *starts.get(index).ok_or(ReviewError::Changed)?;
    let next = starts.get(index + 1).copied().unwrap_or(text.len());
    // The line break stays as it is, `\r\n`, `\n` or `\r` alone.
    let with_break = &text[start..next];
    let line = with_break
        .strip_suffix("\r\n")
        .or_else(|| with_break.strip_suffix(['\n', '\r']))
        .unwrap_or(with_break);
    // A byte order mark is no character of the first line.
    let mark = if start == 0 && line.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let changed_line =
        with_age(&line[mark..], &suggestion.old, &suggestion.new).ok_or(ReviewError::Changed)?;
    let mut changed = String::with_capacity(text.len() + suggestion.new.len());
    changed.push_str(&text[..start + mark]);
    changed.push_str(&changed_line);
    changed.push_str(&text[start + line.len()..]);
    save_unchanged(root, path, &text, &changed)
}

/// Carries out a proposal of the check of the typography, see [`apply_suggestion`].
fn apply_mark(root: &Path, path: &Path, suggestion: &Suggestion) -> Result<(), ReviewError> {
    // Only chapters are checked: `baende/<book>/manuskript/<file>`.
    let parts: Vec<Component<'_>> = path.components().collect();
    let is_chapter = matches!(
        parts.as_slice(),
        [Component::Normal(books), Component::Normal(_), Component::Normal(manuscript), Component::Normal(_)]
            if *books == BOOKS && *manuscript == MANUSCRIPT
    );
    if !is_chapter {
        return Err(ReviewError::Path);
    }
    // The check reads no larger chapter, so no finding is about one.
    let text = read_for_change(root, path, ReviewError::Path)?;
    // Without the rules of the series there is nothing to propose.
    let typography = series_typography(root).ok_or(ReviewError::Changed)?;
    // What is written is what the check proposes for the text as it is now, never what
    // the caller sent: the proposal only says which of the findings is meant.
    let proposed = check_chapter_typography(&text, typography, path)
        .into_iter()
        .any(|finding| finding.suggestion.as_ref() == Some(suggestion));
    if !proposed {
        return Err(ReviewError::Changed);
    }
    let at = place(&text, suggestion).ok_or(ReviewError::Changed)?;
    let mut changed = String::with_capacity(text.len() + suggestion.new.len());
    changed.push_str(&text[..at]);
    changed.push_str(&suggestion.new);
    changed.push_str(&text[at + suggestion.old.len()..]);
    save_unchanged(root, path, &text, &changed)
}

/// The text of the file at `path` below `root` as the checks read it: no link on the way,
/// an ordinary file of at most [`MAX_MARKDOWN_BYTES`] bytes of UTF-8, byte for byte with
/// its line breaks and byte order mark. `gone` is the error if nothing lies at the path.
fn read_for_change(root: &Path, path: &Path, gone: ReviewError) -> Result<String, ReviewError> {
    match read_text(root, path, MAX_MARKDOWN_BYTES) {
        Ok(text) => Ok(text),
        // No check reads such a file, so no finding is about one.
        Err(
            ReadRefused::Link
            | ReadRefused::NotPlainFile
            | ReadRefused::SecondName
            | ReadRefused::TooLarge
            | ReadRefused::NotUtf8,
        ) => Err(ReviewError::Path),
        Err(ReadRefused::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => Err(gone),
        Err(ReadRefused::Unreadable(e)) => Err(ReviewError::Read(e.to_string())),
    }
}

/// Writes `after` to the file at `path` below `root` if it still reads `before`, without
/// following a link on the way, also one put there since.
fn save_unchanged(root: &Path, path: &Path, before: &str, after: &str) -> Result<(), ReviewError> {
    if read_for_change(root, path, ReviewError::Changed)? != before {
        return Err(ReviewError::Changed);
    }
    replace_below(root, path, after.as_bytes()).map_err(|refusal| match refusal {
        WriteRefusal::Link | WriteRefusal::NotPlainFile => ReviewError::Path,
        WriteRefusal::Failed(e) => ReviewError::Write(e.to_string()),
    })
}

/// The byte offset in `text` at which the old text of `suggestion` stands, at its line
/// and column; `None` if it does not stand there.
fn place(text: &str, suggestion: &Suggestion) -> Option<usize> {
    let starts = line_starts(text);
    let start = match *starts.get(suggestion.line.checked_sub(1)?)? {
        // A byte order mark is no character of the first line, as in the check.
        0 if text.starts_with('\u{feff}') => '\u{feff}'.len_utf8(),
        start => start,
    };
    let column = suggestion.column?.checked_sub(1)?;
    let (offset, _) = text[start..].char_indices().nth(column)?;
    let at = start + offset;
    (!suggestion.old.is_empty() && text[at..].starts_with(suggestion.old.as_str())).then_some(at)
}

/// The typography of the series at `root`; `None` if its `reihe.yml` cannot be read.
fn series_typography(root: &Path) -> Option<Typography> {
    let text = read_text(root, Path::new(SERIES_FILE), MAX_YAML_BYTES as u64).ok()?;
    Some(read_series(&text).value?.typography)
}

/// `line` of a history with the age `old` replaced by `new`: `- am <Datum> | Alter |
/// <old>`, with or without a source behind it. `None` if the line reads otherwise.
fn with_age(line: &str, old: &str, new: &str) -> Option<String> {
    let cells: Vec<&str> = line.split('|').collect();
    if !(3..=4).contains(&cells.len()) {
        return None;
    }
    let head = cells[0].trim();
    let rest = head
        .strip_prefix("- ")
        .or_else(|| head.strip_prefix("* "))?;
    let (word, _) = rest.trim().split_once([' ', '\t'])?;
    if word != "am" || !cells[1].trim().eq_ignore_ascii_case("alter") {
        return None;
    }
    let value = cells[2];
    if value.trim() != old.trim() || old.trim().is_empty() {
        return None;
    }
    // The blanks around the value stay as the author set them.
    let start = value.len() - value.trim_start().len();
    let end = value.trim_end().len();
    let mut changed = cells.clone();
    let cell = format!("{}{new}{}", &value[..start], &value[end..]);
    changed[2] = &cell;
    Some(changed.join("|"))
}

/// The text of the file at `path` below `root`, the way the loader reads files: no link,
/// at most [`MAX_MARKDOWN_BYTES`], UTF-8. `None` otherwise.
fn read_file(root: &Path, path: &Path) -> Option<String> {
    read_text(root, path, MAX_MARKDOWN_BYTES).ok()
}

/// A file of findings as the check read it.
struct ReadFile {
    text: String,
    /// Where each line of `text` starts: a big file with many findings must not be gone
    /// through again for each of them.
    starts: Vec<usize>,
    fingerprint: String,
    /// How often each line stands in the file, by its fingerprint.
    counts: HashMap<String, usize>,
}

impl ReadFile {
    fn new(text: String) -> Self {
        let mut counts = HashMap::new();
        let mut starts = Vec::new();
        let mut at = 0;
        for line in lines(&text) {
            starts.push(at);
            at += line.len();
            *counts.entry(line_fingerprint(line)).or_insert(0) += 1;
        }
        Self {
            fingerprint: file_fingerprint(&text),
            counts,
            starts,
            text,
        }
    }

    /// The 1-based line `number` without its line break.
    fn line(&self, number: usize) -> Option<&str> {
        let index = number.checked_sub(1)?;
        let start = *self.starts.get(index)?;
        let end = self.starts.get(index + 1).copied();
        let line = &self.text[start..end.unwrap_or(self.text.len())];
        Some(line.trim_end_matches(['\n', '\r']))
    }

    /// The anchor of a finding in the 1-based line `number`, which reads `line`.
    fn anchor(&self, number: usize, line: &str) -> LineAnchor {
        let place = line_fingerprint(line);
        LineAnchor {
            line: number,
            alone: self.counts.get(&place) == Some(&1),
            place,
            file: self.fingerprint.clone(),
        }
    }
}

/// `line` for the list: on one line, without blanks at its edges, cut after
/// [`MAX_EXCERPT_CHARS`] characters.
fn excerpt(line: &str) -> String {
    let line = one_line(line);
    let line = line.trim();
    match line.char_indices().nth(MAX_EXCERPT_CHARS) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    }
}

/// The fingerprint of a whole file, see [`LineAnchor::file`].
fn file_fingerprint(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut plain = String::with_capacity(text.len() + 1);
    for line in lines(text) {
        plain.push_str(line.trim_end_matches(['\n', '\r']));
        plain.push('\n');
    }
    fingerprint(&plain)
}

/// The parts of `path` joined with `/`; parts that are no valid UTF-8 are converted
/// lossily.
fn slashed(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The intended findings of the series at `root`; empty without the file. The error is
/// the reason in German.
fn read_store(root: &Path) -> Result<Vec<IntendedMark>, String> {
    let path = Path::new(REVIEW_FOLDER).join(INTENDED_FILE);
    // Kind and size are checked at the open file, so nothing can be swapped in between.
    let text = match read_text(root, &path, MAX_INTENDED_BYTES) {
        Ok(text) => text,
        Err(ReadRefused::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        // Only which of the two is meant is looked up afterwards, for the message.
        Err(ReadRefused::Link) => {
            return Err(if is_link(&root.join(REVIEW_FOLDER)) {
                format!("`{REVIEW_FOLDER}` ist eine Verknüpfung.")
            } else {
                "Die Datei ist eine Verknüpfung.".to_owned()
            });
        }
        Err(ReadRefused::NotPlainFile) => {
            return Err(if root.join(REVIEW_FOLDER).is_dir() {
                "Sie ist keine Datei.".to_owned()
            } else {
                format!("`{REVIEW_FOLDER}` ist kein Ordner.")
            });
        }
        Err(ReadRefused::SecondName) => {
            return Err("Die Datei hat einen zweiten Namen (eine harte Verknüpfung).".to_owned());
        }
        Err(ReadRefused::TooLarge) => return Err(too_large()),
        Err(ReadRefused::NotUtf8) => return Err("Die Datei ist kein UTF-8.".to_owned()),
        Err(ReadRefused::Unreadable(e)) => return Err(e.to_string()),
    };
    parse_store(&text)
}

/// Whether a link lies at `path`.
fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn too_large() -> String {
    format!(
        "Die Datei ist größer als {} MB.",
        MAX_INTENDED_BYTES / 1024 / 1024
    )
}

/// Reads the list of intended findings from `text`: a YAML list of tables with the texts
/// `art`, `datei`, `fund` and maybe `stelle`, and nothing else.
///
/// Read event by event and never built as a tree: an anchor, an alias or anything nested
/// deeper ends the reading at once, so a small file cannot grow without bound or exhaust
/// the stack; what the scanner itself needs is bounded by [`MAX_INTENDED_BYTES`]. The error is the reason in German.
fn parse_store(text: &str) -> Result<Vec<IntendedMark>, String> {
    const NO_LIST: &str = "Erwartet ist eine Liste.";
    const NO_ENTRY: &str = "Ein Eintrag hat nicht die Felder `art`, `datei` und `fund` als Text.";
    let mut parser = Parser::new_from_str(text);
    let mut next = || {
        parser
            .next_token()
            .map(|(event, _)| event)
            .map_err(|e| format!("Das YAML ist nicht lesbar ({}).", one_line(&e.to_string())))
    };
    if next()? != Event::StreamStart {
        return Err(NO_LIST.to_owned());
    }
    match next()? {
        // Empty or only comments.
        Event::StreamEnd => return Ok(Vec::new()),
        Event::DocumentStart => {}
        _ => return Err(NO_LIST.to_owned()),
    }
    let mut marks = Vec::new();
    match next()? {
        // Anchor 0 means none.
        Event::SequenceStart(0, _) => {}
        Event::Scalar(value, TScalarStyle::Plain, 0, _) if is_null(&value) => {
            return Ok(marks);
        }
        _ => return Err(NO_LIST.to_owned()),
    }
    loop {
        match next()? {
            Event::SequenceEnd => break,
            Event::MappingStart(0, _) => {}
            _ => return Err(NO_ENTRY.to_owned()),
        }
        if marks.len() >= MAX_INTENDED {
            return Err(format!("Die Liste hat mehr als {MAX_INTENDED} Einträge."));
        }
        let (mut kind, mut path, mut message, mut place) = (None, None, None, None);
        loop {
            let key = match next()? {
                Event::MappingEnd => break,
                Event::Scalar(key, _, 0, _) => key,
                _ => return Err(NO_ENTRY.to_owned()),
            };
            let Event::Scalar(value, style, 0, _) = next()? else {
                return Err(if key == "stelle" {
                    "Das Feld `stelle` eines Eintrags ist kein Text.".to_owned()
                } else {
                    NO_ENTRY.to_owned()
                });
            };
            let empty = style == TScalarStyle::Plain && is_null(&value);
            match key.as_str() {
                "stelle" => place = (!empty).then_some(value),
                "art" | "datei" | "fund" if empty => return Err(NO_ENTRY.to_owned()),
                "art" => kind = Some(value),
                "datei" => path = Some(value),
                "fund" => message = Some(value),
                // Never drop on writing what Writer does not understand.
                _ => {
                    return Err(format!(
                        "Ein Eintrag hat das unbekannte Feld `{}`.",
                        writer_model::shown(&key)
                    ));
                }
            }
        }
        let (Some(kind), Some(path), Some(message)) = (kind, path, message) else {
            return Err(NO_ENTRY.to_owned());
        };
        marks.push(IntendedMark {
            kind,
            path,
            message,
            place,
        });
    }
    // One list and nothing behind it.
    if next()? != Event::DocumentEnd || next()? != Event::StreamEnd {
        return Err(NO_LIST.to_owned());
    }
    Ok(marks)
}

/// Whether the plain scalar `value` stands for no value.
fn is_null(value: &str) -> bool {
    matches!(value, "" | "~" | "null" | "Null" | "NULL")
}

/// Writes the intended findings `marks` of the series at `root`, through a file beside
/// the target that takes its place, so that a reader never sees half a list.
fn write_store(root: &Path, marks: &[IntendedMark]) -> Result<(), ReviewError> {
    let mut text = String::from(
        "# Funde, die als gewollt markiert sind. Writer pflegt diese Liste und schreibt sie neu,\n# eigene Kommentare bleiben dabei nicht erhalten.\n",
    );
    if marks.is_empty() {
        text.push_str("[]\n");
    }
    for mark in marks {
        text.push_str(&format!(
            "- art: {}\n  datei: {}\n  fund: {}\n",
            quoted(&mark.kind),
            quoted(&mark.path),
            quoted(&mark.message)
        ));
        if let Some(place) = &mark.place {
            text.push_str(&format!("  stelle: {}\n", quoted(place)));
        }
    }
    // Never write a list that would not be read again.
    if text.len() as u64 > MAX_INTENDED_BYTES {
        return Err(ReviewError::Full);
    }
    let refused = |refusal: WriteRefusal| match refusal {
        WriteRefusal::Link => ReviewError::Store("Eine Verknüpfung liegt im Weg.".to_owned()),
        WriteRefusal::NotPlainFile => ReviewError::Store("Sie ist keine Datei.".to_owned()),
        WriteRefusal::Failed(e) => ReviewError::Write(e.to_string()),
    };
    // Folder by folder from the series, never through a link, also one put in place
    // after `read_store` looked.
    create_folder_below(root, Path::new(REVIEW_FOLDER)).map_err(|refusal| match refusal {
        WriteRefusal::NotPlainFile => {
            ReviewError::Store(format!("`{REVIEW_FOLDER}` ist kein Ordner."))
        }
        other => refused(other),
    })?;
    replace_below(
        root,
        &Path::new(REVIEW_FOLDER).join(INTENDED_FILE),
        text.as_bytes(),
    )
    .map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_the_age() {
        assert_eq!(
            with_age("- am Band 1 | Alter | 31 | Akte", "31", "35").as_deref(),
            Some("- am Band 1 | Alter | 35 | Akte")
        );
        assert_eq!(
            with_age("  * am 2026-05-01 |alter|  31", "31", "35").as_deref(),
            Some("  * am 2026-05-01 |alter|  35")
        );
        for line in [
            "- am Band 1 | Alter | 32 | Akte",
            "- ab Band 1 | Alter | 31",
            "- am Band 1 | Beruf | 31",
            "- am Band 1 | Alter | 31 | Akte | mehr",
            "am Band 1 | Alter | 31",
            "- am Band 1 | Alter",
        ] {
            assert_eq!(with_age(line, "31", "35"), None, "{line}");
        }
    }

    #[test]
    fn cuts_long_lines() {
        assert_eq!(excerpt("  kurz\u{7} \n"), "kurz");
        let long = "ä".repeat(200);
        let cut = excerpt(&long);
        assert_eq!(cut.chars().count(), MAX_EXCERPT_CHARS + 1);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn a_file_gives_the_lines_as_going_through_it_does() {
        for text in [
            "",
            "\n",
            "a",
            "a\n",
            "a\r\nb\r\r\nc\r",
            "\u{feff}ä\rb\n\nc\r\n\u{1f600}",
        ] {
            let file = ReadFile::new(text.to_owned());
            assert_eq!(file.line(0), None);
            for number in 1..9 {
                let gone_through = lines(text)
                    .nth(number - 1)
                    .map(|line| line.trim_end_matches(['\n', '\r']));
                assert_eq!(file.line(number), gone_through, "{number} in {text:?}");
            }
        }
    }

    #[test]
    fn fingerprints_differ() {
        assert_eq!(fingerprint(""), "cbf29ce484222325");
        assert_ne!(fingerprint("a"), fingerprint("b"));
        assert_eq!(fingerprint("a").len(), 16);
    }

    #[test]
    fn an_empty_line_is_not_found_again_in_a_changed_file() {
        let anchor = LineAnchor {
            line: 2,
            place: line_fingerprint("  "),
            alone: true,
            file: file_fingerprint("a\n\nb\n"),
        };
        assert_eq!(anchor.line_in("a\n\nb\n"), Some(2));
        assert_eq!(anchor.line_in("a\nb\n\nc\n"), None);
    }

    #[test]
    fn quotes_for_yaml() {
        let flag = "\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}";
        for text in [
            "a \"b\" \\ c\nd\u{2028}e: #".to_owned(),
            // Escapes above U+FFFF, `\r`, and emoji that keep their selector and tags.
            format!("x\u{e0041}\u{1d173}\r\t\u{200b} \u{2764}\u{fe0f} 1\u{fe0f}\u{20e3} {flag}"),
        ] {
            let yaml = format!(
                "- art: {0}\n  datei: {0}\n  fund: {0}\n  stelle: {0}\n",
                quoted(&text)
            );
            let read = parse_store(&yaml).expect("yaml");
            assert_eq!(read.len(), 1);
            for value in [&read[0].kind, &read[0].path, &read[0].message] {
                assert_eq!(value, &text, "{yaml}");
            }
            assert_eq!(read[0].place.as_deref(), Some(text.as_str()));
        }
    }

    #[test]
    fn reads_only_a_flat_list() {
        for empty in ["", "# leer\n", "[]\n", "~\n", "--- []\n"] {
            assert_eq!(parse_store(empty), Ok(Vec::new()), "{empty:?}");
        }
        let read = parse_store("- {art: a, datei: d, fund: 12, stelle: ~}\n- art: a\n  datei: d\n  fund: 'f'\n  stelle: \"~\"\n")
            .expect("list");
        assert_eq!(read[0].message, "12");
        assert_eq!(read[0].place, None);
        assert_eq!(read[1].place.as_deref(), Some("~"));
        for broken in [
            "art: a\n",
            "text\n",
            "- a\n",
            "- [a]\n",
            "- art: a\n  datei: d\n",
            "- art: a\n  datei: d\n  fund: ~\n",
            "- art: a\n  datei: d\n  fund: [f]\n",
            "- art: a\n  datei: d\n  fund: {f: g}\n",
            "- art: a\n  datei: d\n  fund: f\n  stelle: [1]\n",
            "- art: a\n  datei: d\n  fund: f\n  mehr: x\n",
            "- [art]: a\n",
            "[]\n---\n[]\n",
            "- art: [\n",
        ] {
            assert!(parse_store(broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn anchors_aliases_and_deep_nesting_end_the_reading() {
        // A few hundred bytes that a tree would turn into gigabytes.
        let mut bomb = String::from("- &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for n in 1..12 {
            let before = format!("*a{}", n - 1);
            bomb.push_str(&format!("- &a{n} [{}]\n", vec![before; 10].join(", ")));
        }
        assert!(parse_store(&bomb).is_err());
        for anchored in [
            "&l []\n",
            "- &m {art: a, datei: d, fund: f}\n",
            "- {art: &s a, datei: *s, fund: f}\n",
            "- {&k art: a, datei: d, fund: f}\n",
        ] {
            assert!(parse_store(anchored).is_err(), "{anchored:?}");
        }
        // Nesting that would exhaust the stack of a reader that follows it.
        let deep = format!("{}x\n", "- ".repeat(30_000));
        assert!(parse_store(&deep).is_err());
        let deep = format!("- art: {}x\n", "- ".repeat(30_000));
        assert!(parse_store(&deep).is_err());
    }
}
