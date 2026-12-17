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

use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};

use writer_core::{Document, DocumentError};
use writer_model::{
    ALMANAC, BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_YAML_BYTES, SERIES_FILE, SeriesFolder,
    Typography, one_line, read_series,
};
use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::scanner::TScalarStyle;

use crate::consistency::{MAX_FINDINGS, check_consistency};
use crate::finding::{Finding, Origin, Suggestion};
use crate::prose::line_starts;
use crate::style::check_style;
use crate::typography::{check_chapter_typography, check_typography};

/// Folder of the series that holds what the author decided about findings.
pub const REVIEW_FOLDER: &str = "pruefung";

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

/// A finding in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFinding {
    pub finding: Finding,
    pub origin: Origin,
    /// The line of the finding on one line, cut after 160 characters; `None` without a
    /// line or if the file cannot be read.
    pub excerpt: Option<String>,
    pub mark: IntendedMark,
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
        }
    }
}

impl std::error::Error for ReviewError {}

/// The findings of every check on `folder`: consistency, then style, then typography, as
/// long as there is room. Sorted by path, then by line, findings about a file as a whole
/// first, those of an earlier check before those of a later one at the same place; at
/// most [`MAX_FINDINGS`].
#[must_use]
pub fn all_findings(folder: &SeriesFolder) -> Vec<Finding> {
    let mut findings = check_consistency(folder);
    findings.truncate(MAX_FINDINGS);
    if findings.len() < MAX_FINDINGS {
        let room = MAX_FINDINGS - findings.len();
        findings.extend(check_style(folder).into_iter().take(room));
    }
    // Last: an old text has a finding at every quotation mark, and they shall not take the
    // room of the others.
    if findings.len() < MAX_FINDINGS {
        let room = MAX_FINDINGS - findings.len();
        findings.extend(check_typography(folder).into_iter().take(room));
    }
    // Stable: the order of the checks holds at the same place.
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}

/// Runs every check on `folder`, loaded from `root`, and says for each finding where it
/// is and whether the author marked it as intended. Writes nothing.
#[must_use]
pub fn review(root: &Path, folder: &SeriesFolder) -> Review {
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
    let mut file: Option<(PathBuf, Option<String>)> = None;
    let findings = all_findings(folder)
        .into_iter()
        .map(|finding| {
            let line = finding.line.and_then(|number| {
                if file.as_ref().is_none_or(|(path, _)| *path != finding.path) {
                    file = Some((finding.path.clone(), read_file(root, &finding.path)));
                }
                let text = file.as_ref().and_then(|(_, text)| text.as_deref())?;
                lines(text).nth(number.checked_sub(1)?)
            });
            let mark = IntendedMark {
                kind: finding.kind.id().to_owned(),
                path: slashed(&finding.path),
                message: finding.message.clone(),
                place: line.map(|l| fingerprint(l.trim())),
            };
            ReviewFinding {
                origin: finding.kind.origin(),
                excerpt: line.map(excerpt),
                intended: intended.contains(&mark),
                mark,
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
    let file = plain_file(root, path).ok_or(ReviewError::Path)?;
    // The loader reads no larger entry, so no finding is about one.
    if fs::metadata(&file)
        .map_err(|e| ReviewError::Read(e.to_string()))?
        .len()
        > MAX_MARKDOWN_BYTES
    {
        return Err(ReviewError::Path);
    }
    let document = Document::open(&file).map_err(|e| ReviewError::Read(e.to_string()))?;
    let text = document.text();
    let mut lines: Vec<&str> = text.split('\n').collect();
    let index = suggestion.line.checked_sub(1).ok_or(ReviewError::Changed)?;
    let line = *lines.get(index).ok_or(ReviewError::Changed)?;
    let changed_line =
        with_age(line, &suggestion.old, &suggestion.new).ok_or(ReviewError::Changed)?;
    lines[index] = &changed_line;
    let changed = lines.join("\n");
    document.save(&changed, false).map_err(|e| match e {
        DocumentError::ChangedOnDisk => ReviewError::Changed,
        DocumentError::Read(_) if !file.exists() => ReviewError::Changed,
        other => ReviewError::Write(other.to_string()),
    })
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
    let file = plain_file(root, path).ok_or(ReviewError::Path)?;
    // The check reads no larger chapter, so no finding is about one.
    if fs::metadata(&file)
        .map_err(|e| ReviewError::Read(e.to_string()))?
        .len()
        > MAX_MARKDOWN_BYTES
    {
        return Err(ReviewError::Path);
    }
    // Without the rules of the series there is nothing to propose.
    let typography = series_typography(root).ok_or(ReviewError::Changed)?;
    let document = Document::open(&file).map_err(|e| ReviewError::Read(e.to_string()))?;
    let text = document.text();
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
    document.save(&changed, false).map_err(|e| match e {
        DocumentError::ChangedOnDisk => ReviewError::Changed,
        DocumentError::Read(_) if !file.exists() => ReviewError::Changed,
        other => ReviewError::Write(other.to_string()),
    })
}

/// The byte offset in `text` at which the old text of `suggestion` stands, at its line
/// and column; `None` if it does not stand there.
fn place(text: &str, suggestion: &Suggestion) -> Option<usize> {
    let starts = line_starts(text);
    let start = *starts.get(suggestion.line.checked_sub(1)?)?;
    let column = suggestion.column?.checked_sub(1)?;
    let (offset, _) = text[start..].char_indices().nth(column)?;
    let at = start + offset;
    (!suggestion.old.is_empty() && text[at..].starts_with(suggestion.old.as_str())).then_some(at)
}

/// The typography of the series at `root`; `None` if its `reihe.yml` cannot be read.
fn series_typography(root: &Path) -> Option<Typography> {
    let file = plain_file(root, Path::new(SERIES_FILE))?;
    let text = String::from_utf8(read_limited(&file, MAX_YAML_BYTES as u64).ok()??).ok()?;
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

/// The file at `path` below `root` if it is a plain file inside the series: only normal
/// parts, no link on the way, no folder, pipe or device.
fn plain_file(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut file = root.to_path_buf();
    let mut parts = 0;
    for part in path.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        file.push(part);
        parts += 1;
        if fs::symlink_metadata(&file).ok()?.file_type().is_symlink() {
            return None;
        }
    }
    (parts > 0 && fs::symlink_metadata(&file).ok()?.is_file()).then_some(file)
}

/// The text of the file at `path` below `root`, the way the loader reads files: no link,
/// at most [`MAX_MARKDOWN_BYTES`], UTF-8. `None` otherwise.
fn read_file(root: &Path, path: &Path) -> Option<String> {
    let file = plain_file(root, path)?;
    String::from_utf8(read_limited(&file, MAX_MARKDOWN_BYTES).ok()??).ok()
}

/// The bytes of the file at `path`; `None` if it holds more than `max` bytes. Never
/// reads more than that, also if the file grew since it was looked at.
fn read_limited(path: &Path, max: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= max).then_some(bytes))
}

/// The lines of `text` without their line breaks (`\n`, `\r\n` or `\r`), counted the way
/// the loader counts them.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        match text.find(['\n', '\r']) {
            Some(i) => {
                let skip = if text[i..].starts_with("\r\n") { 2 } else { 1 };
                rest = Some(&text[i + skip..]);
                Some(&text[..i])
            }
            None => {
                rest = None;
                Some(text)
            }
        }
    })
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

/// FNV-1a over the bytes of `text`, as 16 hex digits. It only tells lines apart; it
/// protects nothing.
fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The parts of `path` joined with `/`; parts that are no valid UTF-8 are converted
/// lossily.
fn slashed(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// What lies at `path`, without following a link; `None` if nothing does.
fn probe(path: &Path) -> Result<Option<fs::Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The intended findings of the series at `root`; empty without the file. The error is
/// the reason in German.
fn read_store(root: &Path) -> Result<Vec<IntendedMark>, String> {
    let folder = root.join(REVIEW_FOLDER);
    match probe(&folder)? {
        None => return Ok(Vec::new()),
        Some(meta) if meta.file_type().is_symlink() => {
            return Err(format!("`{REVIEW_FOLDER}` ist eine Verknüpfung."));
        }
        Some(meta) if !meta.is_dir() => {
            return Err(format!("`{REVIEW_FOLDER}` ist kein Ordner."));
        }
        Some(_) => {}
    }
    let file = folder.join(INTENDED_FILE);
    match probe(&file)? {
        None => return Ok(Vec::new()),
        Some(meta) if meta.file_type().is_symlink() => {
            return Err("Die Datei ist eine Verknüpfung.".to_owned());
        }
        Some(meta) if !meta.is_file() => return Err("Sie ist keine Datei.".to_owned()),
        Some(meta) if meta.len() > MAX_INTENDED_BYTES => return Err(too_large()),
        Some(_) => {}
    }
    let bytes = read_limited(&file, MAX_INTENDED_BYTES)
        .map_err(|e| e.to_string())?
        .ok_or_else(too_large)?;
    let text = String::from_utf8(bytes).map_err(|_| "Die Datei ist kein UTF-8.".to_owned())?;
    parse_store(&text)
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
    let write = |e: io::Error| ReviewError::Write(e.to_string());
    let folder = root.join(REVIEW_FOLDER);
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(write(e)),
    }
    // `read_store` refused links just before; a link put in place since then must not
    // lead the list out of the series either.
    for path in [folder.clone(), folder.join(INTENDED_FILE)] {
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(ReviewError::Store(
                "Eine Verknüpfung liegt im Weg.".to_owned(),
            ));
        }
    }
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
    let temporary = folder.join(format!(".{INTENDED_FILE}.{}.tmp", std::process::id()));
    // A leftover of an earlier run, or a link put there, is not written through.
    let _ = fs::remove_file(&temporary);
    let result = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .and_then(|mut file| {
            io::Write::write_all(&mut file, text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, folder.join(INTENDED_FILE)));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(write)
}

/// `text` as a YAML scalar in double quotes.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Control characters, line separators and the byte order mark.
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                let code = c as u32;
                if code <= 0xffff {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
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
    fn counts_lines_like_the_loader() {
        let found: Vec<&str> = lines("a\nb\r\nc\rd").collect();
        assert_eq!(found, ["a", "b", "c", "d"]);
        assert_eq!(lines("a\n").collect::<Vec<_>>(), ["a", ""]);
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
    fn fingerprints_differ() {
        assert_eq!(fingerprint(""), "cbf29ce484222325");
        assert_ne!(fingerprint("a"), fingerprint("b"));
        assert_eq!(fingerprint("a").len(), 16);
    }

    #[test]
    fn quotes_for_yaml() {
        let text = "a \"b\" \\ c\nd\u{2028}e: #";
        let yaml = format!(
            "- art: {0}\n  datei: {0}\n  fund: {0}\n  stelle: {0}\n",
            quoted(text)
        );
        let read = parse_store(&yaml).expect("yaml");
        assert_eq!(read.len(), 1);
        for value in [&read[0].kind, &read[0].path, &read[0].message] {
            assert_eq!(value, text);
        }
        assert_eq!(read[0].place.as_deref(), Some(text));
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

    #[test]
    fn reads_no_more_than_the_limit() {
        let dir = tempfile::tempdir().expect("dir");
        let file = dir.path().join("a");
        fs::write(&file, b"12345").expect("write");
        assert_eq!(
            read_limited(&file, 5).expect("read"),
            Some(b"12345".to_vec())
        );
        assert_eq!(read_limited(&file, 4).expect("read"), None);
    }
}
