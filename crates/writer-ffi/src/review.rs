//! The list of findings for the Mac app: runs the checks of `writer-check` on a series
//! folder and passes on what the author decides about a finding. The rules stay in
//! `writer_check::review`.

use std::collections::HashMap;
use std::path::Path;

use writer_check::{IntendedMark, Origin, ReviewError, ReviewRun, ReviewScope, Suggestion};
use writer_model::{BOOKS, MANUSCRIPT};

use crate::SeriesError;
use crate::almanac::{EntryRef, EntryType};

/// Why a decision about a finding was not carried out, mirrors
/// `writer_check::ReviewError`. Nothing was written then.
///
/// Flat: in Swift every case carries `message`, the German text of the core, ready to
/// show to the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ReviewFailure {
    /// `pruefung/gewollt.yml` cannot be read, so it is not written over.
    Store {
        reason: String,
    },
    /// The list of intended findings is full.
    Full,
    /// The file is no plain file of the series Writer changes.
    Path,
    /// The line no longer reads the way the proposal expects.
    Changed,
    /// The proposal is none Writer carries out.
    Suggestion,
    Read {
        reason: String,
    },
    Write {
        reason: String,
    },
    /// `pruefung/erwaehnungen.yml` cannot be read and is not written over.
    Decisions {
        reason: String,
    },
}

impl ReviewFailure {
    fn to_core(&self) -> ReviewError {
        match self {
            Self::Store { reason } => ReviewError::Store(reason.clone()),
            Self::Full => ReviewError::Full,
            Self::Path => ReviewError::Path,
            Self::Changed => ReviewError::Changed,
            Self::Suggestion => ReviewError::Suggestion,
            Self::Read { reason } => ReviewError::Read(reason.clone()),
            Self::Write { reason } => ReviewError::Write(reason.clone()),
            Self::Decisions { reason } => ReviewError::Decisions(reason.clone()),
        }
    }
}

impl std::fmt::Display for ReviewFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.to_core().fmt(f)
    }
}

impl std::error::Error for ReviewFailure {}

impl From<ReviewError> for ReviewFailure {
    fn from(err: ReviewError) -> Self {
        match err {
            ReviewError::Store(reason) => Self::Store { reason },
            ReviewError::Full => Self::Full,
            ReviewError::Path => Self::Path,
            ReviewError::Changed => Self::Changed,
            ReviewError::Suggestion => Self::Suggestion,
            ReviewError::Read(reason) => Self::Read { reason },
            ReviewError::Write(reason) => Self::Write { reason },
            ReviewError::Decisions(reason) => Self::Decisions { reason },
        }
    }
}

/// The findings of all checks on a series.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SeriesReview {
    /// By path, then by line.
    pub findings: Vec<ReviewFinding>,
    /// Why the intended findings could not be read, in German; every finding counts as
    /// open then.
    pub note: Option<String>,
}

/// A finding in the list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReviewFinding {
    /// Name of the check the finding comes from, for the author: one of the labels of
    /// [`finding_checks`], e.g. `Konsistenz`.
    pub origin: String,
    /// The file relative to the series folder, parts joined with `/`.
    pub path: String,
    /// The chapter, if the file is one.
    pub chapter: Option<FindingChapter>,
    /// 1-based line in the file; `None` if the finding is about the file as a whole.
    pub line: Option<u64>,
    /// The line on one line, cut after 160 characters.
    pub excerpt: Option<String>,
    /// What was found, in German.
    pub message: String,
    pub suggestion: Option<FindingSuggestion>,
    /// Whether the author marked the finding as intended.
    pub intended: bool,
    /// What tells this finding from another, also after the next check.
    pub mark: FindingMark,
    /// Finds the line again after the file changed, see [`line_of_finding`]; `None` without
    /// a readable line.
    pub anchor: Option<LineAnchor>,
    /// Of the check "Erwähnungen": the place and the entries it may mean.
    pub mention: Option<FindingMention>,
}

/// A place in the manuscript as the decisions about mentions know it again
/// (`pruefung/erwaehnungen.yml`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct MentionPlace {
    /// Fingerprint of the line.
    pub line: String,
    /// The word as it stands.
    pub word: String,
    /// Which occurrence of the word in the line, from 1.
    pub nr: u64,
}

impl From<writer_index::MentionPlace> for MentionPlace {
    fn from(place: writer_index::MentionPlace) -> Self {
        Self {
            line: place.line,
            word: place.word,
            nr: place.nr as u64,
        }
    }
}

impl MentionPlace {
    fn to_core(&self) -> Option<writer_index::MentionPlace> {
        Some(writer_index::MentionPlace {
            line: self.line.clone(),
            word: self.word.clone(),
            nr: usize::try_from(self.nr).ok()?,
        })
    }
}

/// An entry a place may mean.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MentionCandidate {
    pub entry: EntryRef,
    pub name: String,
}

/// A place the recognition only suggests, or a decision without its place (no candidates).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindingMention {
    pub place: MentionPlace,
    pub candidates: Vec<MentionCandidate>,
}

/// Mirrors `writer_check::LineAnchor`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct LineAnchor {
    /// 1-based line in the file the check read.
    pub line: u64,
    /// Fingerprint of the line.
    pub place: String,
    /// Whether no other line of the file read the same.
    pub alone: bool,
    /// Fingerprint of the whole file.
    pub file: String,
}

impl From<writer_check::LineAnchor> for LineAnchor {
    fn from(anchor: writer_check::LineAnchor) -> Self {
        Self {
            line: anchor.line as u64,
            place: anchor.place,
            alone: anchor.alone,
            file: anchor.file,
        }
    }
}

/// The 1-based line of `text`, the file of a finding as it is now, that holds the place
/// of `anchor`; `None` if that is not certain, because the file changed and the line is
/// gone or there twice.
#[uniffi::export]
#[must_use]
pub fn line_of_finding(text: String, anchor: LineAnchor) -> Option<u64> {
    let anchor = writer_check::LineAnchor {
        line: usize::try_from(anchor.line).ok()?,
        place: anchor.place,
        alone: anchor.alone,
        file: anchor.file,
    };
    anchor.line_in(&text).map(|line| line as u64)
}

/// The chapter a finding is about: folder of its book under `baende/` and file name in
/// `manuskript/`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindingChapter {
    pub book_folder: String,
    pub file: String,
}

/// What Writer proposes to settle a finding, mirrors `writer_check::Suggestion`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindingSuggestion {
    /// The proposal in German for the author.
    pub text: String,
    /// 1-based line in the file of the finding.
    pub line: u64,
    /// 1-based column in the line at which `old` starts, counted in characters; `None`
    /// for the age of a line of the history.
    pub column: Option<u64>,
    /// The text as it stands in the line.
    pub old: String,
    /// The text Writer proposes.
    pub new: String,
}

/// Mirrors `writer_check::IntendedMark`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FindingMark {
    /// Stable name of the kind of finding, e.g. `alter`.
    pub kind: String,
    pub path: String,
    pub message: String,
    /// Fingerprint of the line; `None` without a readable line.
    pub place: Option<String>,
}

impl From<IntendedMark> for FindingMark {
    fn from(mark: IntendedMark) -> Self {
        Self {
            kind: mark.kind,
            path: mark.path,
            message: mark.message,
            place: mark.place,
        }
    }
}

impl From<FindingMark> for IntendedMark {
    fn from(mark: FindingMark) -> Self {
        Self {
            kind: mark.kind,
            path: mark.path,
            message: mark.message,
            place: mark.place,
        }
    }
}

/// The chapter at `path` (parts joined with `/`): `baende/<book>/manuskript/<file>`.
fn chapter_of(path: &str) -> Option<FindingChapter> {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [books, book, manuscript, file] if *books == BOOKS && *manuscript == MANUSCRIPT => {
            Some(FindingChapter {
                book_folder: (*book).to_owned(),
                file: (*file).to_owned(),
            })
        }
        _ => None,
    }
}

impl From<writer_check::ReviewFinding> for ReviewFinding {
    fn from(found: writer_check::ReviewFinding) -> Self {
        Self {
            origin: found.origin.label().to_owned(),
            chapter: chapter_of(&found.mark.path),
            path: found.mark.path.clone(),
            line: found.finding.line.map(|line| line as u64),
            excerpt: found.excerpt,
            message: found.finding.message,
            suggestion: found.finding.suggestion.map(|s| FindingSuggestion {
                text: s.text(),
                line: s.line as u64,
                column: s.column.map(|column| column as u64),
                old: s.old,
                new: s.new,
            }),
            intended: found.intended,
            mark: found.mark.into(),
            anchor: found.anchor.map(Into::into),
            mention: found.finding.mention.map(|mention| FindingMention {
                place: mention.place.into(),
                candidates: mention
                    .candidates
                    .into_iter()
                    .map(|entry| MentionCandidate {
                        name: entry.id.clone(),
                        entry: EntryRef {
                            kind: entry.kind.into(),
                            id: entry.id,
                        },
                    })
                    .collect(),
            }),
        }
    }
}

/// Loads the series folder at `path` and runs every check on it. Writes nothing.
///
/// # Errors
///
/// If `path` is not a folder, cannot be read or has no `reihe.yml`.
#[uniffi::export]
pub fn review_series(path: String) -> Result<SeriesReview, SeriesError> {
    run_on(&path, &ReviewRun::everything())
}

/// The part of the series a run is about, mirrors `writer_check::ReviewScope`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FindingScope {
    /// Every chapter and the almanac.
    Series,
    /// The files of the book in `book_folder` under `baende/`.
    Book { book_folder: String },
    /// The chapter `file` in `manuskript/` of the book in `book_folder`.
    Chapter { book_folder: String, file: String },
}

impl From<FindingScope> for ReviewScope {
    fn from(scope: FindingScope) -> Self {
        match scope {
            FindingScope::Series => Self::Series,
            FindingScope::Book { book_folder } => Self::Book(book_folder),
            FindingScope::Chapter { book_folder, file } => Self::Chapter {
                book: book_folder,
                file,
            },
        }
    }
}

/// A check the author can switch on or off for a run.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindingCheck {
    /// Stable name of the check, e.g. `konsistenz`.
    pub id: String,
    /// The name for the author, as in `ReviewFinding::origin`.
    pub label: String,
}

/// Every check there is, in the order in which they run.
#[uniffi::export]
#[must_use]
pub fn finding_checks() -> Vec<FindingCheck> {
    Origin::ALL
        .into_iter()
        .map(|origin| FindingCheck {
            id: origin.id().to_owned(),
            label: origin.label().to_owned(),
        })
        .collect()
}

/// Like [`review_series`], but only with the checks named in `checks` (`FindingCheck::id`,
/// unknown names are passed over) and only with findings in the files of `scope`.
///
/// # Errors
///
/// If `path` is not a folder, cannot be read or has no `reihe.yml`, or if the book or
/// chapter of `scope` is not there: no findings would then say that all is well.
#[uniffi::export]
pub fn review_series_run(
    path: String,
    scope: FindingScope,
    checks: Vec<String>,
) -> Result<SeriesReview, SeriesError> {
    let run = ReviewRun {
        scope: scope.into(),
        checks: checks.iter().filter_map(|id| Origin::from_id(id)).collect(),
    };
    run_on(&path, &run)
}

fn run_on(path: &str, run: &ReviewRun) -> Result<SeriesReview, SeriesError> {
    let root = Path::new(path);
    let folder = writer_model::load_series(root)?;
    if !run.scope.is_in(&folder) {
        return Err(SeriesError::ScopeGone);
    }
    let review = writer_check::review_run(root, &folder, run);
    let names: HashMap<(EntryType, &str), &str> = folder
        .entries
        .iter()
        .map(|e| ((e.kind.into(), e.id.as_str()), e.name.as_str()))
        .collect();
    let mut findings: Vec<ReviewFinding> = review.findings.into_iter().map(Into::into).collect();
    for candidate in findings
        .iter_mut()
        .filter_map(|f| f.mention.as_mut())
        .flat_map(|m| m.candidates.iter_mut())
    {
        if let Some(name) = names.get(&(candidate.entry.kind, candidate.entry.id.as_str())) {
            candidate.name = writer_model::one_line(name);
        }
    }
    Ok(SeriesReview {
        findings,
        note: review.note,
    })
}

/// Remembers the finding with `mark` as intended in `pruefung/gewollt.yml` of the series
/// at `path`, or forgets it again.
///
/// # Errors
///
/// If the list cannot be read (it is never written over then), is full or cannot be
/// written.
#[uniffi::export]
pub fn set_finding_intended(
    path: String,
    mark: FindingMark,
    intended: bool,
) -> Result<(), ReviewFailure> {
    Ok(writer_check::set_intended(
        Path::new(&path),
        &mark.into(),
        intended,
    )?)
}

/// Carries out the proposal of a finding about `file` (relative to the series folder at
/// `path`, parts joined with `/`): writes the proposed text at the one place of the line,
/// the age of an entry or a quotation mark or dash of a chapter.
///
/// # Errors
///
/// If the file is no entry or chapter of the series, the place no longer reads the way
/// the proposal expects, or reading or saving fails. Nothing is written then.
#[uniffi::export]
pub fn apply_finding_suggestion(
    path: String,
    file: String,
    suggestion: FindingSuggestion,
) -> Result<(), ReviewFailure> {
    let line = usize::try_from(suggestion.line).map_err(|_| ReviewFailure::Changed)?;
    let column = suggestion
        .column
        .map(usize::try_from)
        .transpose()
        .map_err(|_| ReviewFailure::Changed)?;
    let suggestion = Suggestion {
        line,
        column,
        old: suggestion.old,
        new: suggestion.new,
    };
    Ok(writer_check::apply_suggestion(
        Path::new(&path),
        Path::new(&file),
        &suggestion,
    )?)
}

/// Remembers in `pruefung/erwaehnungen.yml` of the series at `path` which entry the
/// place means, `None` for none; `file` is the chapter, relative to the series folder, as
/// a hint. The index and the marks of the editor take it with their next update. With
/// `saved` (a finding of the list) the saved chapter must still have the place as a
/// suggestion, else nothing is written (`Changed`); the editor passes `false`, its text
/// may be ahead of the file.
///
/// # Errors
///
/// If the file of decisions cannot be read (it is never written over then), is full or
/// cannot be written.
#[uniffi::export]
pub fn decide_mention(
    path: String,
    place: MentionPlace,
    entry: Option<EntryRef>,
    file: String,
    saved: bool,
) -> Result<(), ReviewFailure> {
    let place = place.to_core().ok_or(ReviewFailure::Changed)?;
    let entry = entry.map(|entry| writer_index::EntryRef {
        kind: entry.kind.into(),
        id: entry.id,
    });
    Ok(writer_check::decide_mention(
        Path::new(&path),
        &place,
        entry,
        &file,
        saved,
    )?)
}

/// Forgets the decision about the place, so that it is a suggestion again.
///
/// # Errors
///
/// Like [`decide_mention`].
#[uniffi::export]
pub fn forget_mention(path: String, place: MentionPlace) -> Result<(), ReviewFailure> {
    let place = place.to_core().ok_or(ReviewFailure::Changed)?;
    Ok(writer_check::forget_mention(Path::new(&path), &place)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_manuscript_files_are_chapters() {
        assert_eq!(
            chapter_of("baende/01-erster/manuskript/01-ankunft.md"),
            Some(FindingChapter {
                book_folder: "01-erster".to_owned(),
                file: "01-ankunft.md".to_owned()
            })
        );
        for path in [
            "almanach/figuren/merle.md",
            "baende/01-erster/band.yml",
            "baende/01-erster/manuskript/alt/01.md",
            "baende/01-erster/werkstatt/01.md",
        ] {
            assert_eq!(chapter_of(path), None, "{path}");
        }
    }

    #[test]
    fn failures_carry_the_text_of_the_core() {
        let failure = ReviewFailure::from(ReviewError::Changed);
        assert_eq!(failure.to_string(), ReviewError::Changed.to_string());
        let failure = ReviewFailure::from(ReviewError::Store("Grund.".to_owned()));
        assert!(failure.to_string().ends_with("Grund."));
    }
}
