//! Snapshots and named versions of a series and their comparison, for the Mac app.
//!
//! Mirrors `writer_versions`; the rules stay there.

use std::path::Path;

use chrono::Local;
use writer_versions::{ChangeKind, LineKind, Scope, Side, Snapshot, VersionError};

/// What a snapshot holds, mirrors `writer_versions::Scope`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SnapshotScope {
    /// `reihe.yml`, every book and the texts of the almanac.
    Series,
    /// `band.yml` and the chapters of the book folder `book` under `baende/`.
    Book { book: String },
    /// The chapter file `file` in `manuskript/` of the book folder `book`.
    Chapter { book: String, file: String },
}

impl From<SnapshotScope> for Scope {
    fn from(scope: SnapshotScope) -> Self {
        match scope {
            SnapshotScope::Series => Self::Series,
            SnapshotScope::Book { book } => Self::Book { book },
            SnapshotScope::Chapter { book, file } => Self::Chapter { book, file },
        }
    }
}

impl From<Scope> for SnapshotScope {
    fn from(scope: Scope) -> Self {
        match scope {
            Scope::Series => Self::Series,
            Scope::Book { book } => Self::Book { book },
            Scope::Chapter { book, file } => Self::Chapter { book, file },
        }
    }
}

/// A snapshot under `fassungen/`, mirrors `writer_versions::Snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SnapshotInfo {
    /// Name of its folder under `fassungen/`.
    pub id: String,
    /// The name the author gave it; `None` for a plain snapshot.
    pub name: Option<String>,
    pub scope: SnapshotScope,
    /// When it was made, as `TT.MM.JJJJ HH:MM` in the local time of the machine that
    /// made it.
    pub created: String,
    /// How many files of the series it holds.
    pub files: u64,
}

impl From<Snapshot> for SnapshotInfo {
    fn from(snapshot: Snapshot) -> Self {
        Self {
            id: snapshot.id,
            name: snapshot.name,
            scope: snapshot.scope.into(),
            created: snapshot.created.format("%d.%m.%Y %H:%M").to_string(),
            files: snapshot.files as u64,
        }
    }
}

/// One side of a comparison, mirrors `writer_versions::Side`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum VersionSide {
    /// The files of the series as they are now.
    Current,
    /// The snapshot with this id.
    Snapshot { id: String },
}

impl From<VersionSide> for Side {
    fn from(side: VersionSide) -> Self {
        match side {
            VersionSide::Current => Self::Current,
            VersionSide::Snapshot { id } => Self::Snapshot(id),
        }
    }
}

/// How a file differs between the older and the newer side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VersionChangeKind {
    Changed,
    Added,
    Removed,
}

/// A file that differs between two sides.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VersionFileChange {
    /// Relative to the series folder, parts joined with `/`.
    pub path: String,
    pub kind: VersionChangeKind,
}

/// The files that differ between two sides, mirrors `writer_versions::Comparison`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VersionComparison {
    /// The scope both sides share; only its files were compared.
    pub scope: SnapshotScope,
    /// In the order of their paths.
    pub changes: Vec<VersionFileChange>,
    /// How many files are the same on both sides.
    pub unchanged: u64,
}

/// What a line of a diff is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VersionLineKind {
    Same,
    Removed,
    Added,
}

/// A piece of a line.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VersionLinePart {
    pub text: String,
    /// Whether this piece is what changed within the line.
    pub emphasized: bool,
}

/// A line of a diff, or the lines left out between two changes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum VersionDiffLine {
    /// `lines` lines that are the same on both sides are left out here.
    Gap { lines: u64 },
    /// A line without its line break.
    Line {
        kind: VersionLineKind,
        parts: Vec<VersionLinePart>,
    },
    /// The diff is longer than the core shows and ends here.
    Truncated,
    /// The two sides differ only in their line endings.
    LineEndingsOnly,
}

impl From<writer_versions::DiffLine> for VersionDiffLine {
    fn from(line: writer_versions::DiffLine) -> Self {
        match line {
            writer_versions::DiffLine::Truncated => Self::Truncated,
            writer_versions::DiffLine::LineEndingsOnly => Self::LineEndingsOnly,
            writer_versions::DiffLine::Gap { lines } => Self::Gap {
                lines: lines as u64,
            },
            writer_versions::DiffLine::Line { kind, parts } => Self::Line {
                kind: match kind {
                    LineKind::Same => VersionLineKind::Same,
                    LineKind::Removed => VersionLineKind::Removed,
                    LineKind::Added => VersionLineKind::Added,
                },
                parts: parts
                    .into_iter()
                    .map(|part| VersionLinePart {
                        text: part.text,
                        emphasized: part.emphasized,
                    })
                    .collect(),
            },
        }
    }
}

/// Why a snapshot cannot be made, read or compared, mirrors
/// `writer_versions::VersionError`.
///
/// Flat: in Swift every case carries `message`, the German text of the core.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum VersionFailure {
    /// What was asked for makes no sense: a bad name, an empty scope, sides that share
    /// nothing.
    Invalid { reason: String },
    /// There is no snapshot with this id.
    Missing { id: String },
    /// A file or folder cannot be read.
    Read { reason: String },
    /// The snapshot cannot be written; nothing of it is left behind.
    Write { reason: String },
}

impl VersionFailure {
    fn to_core(&self) -> VersionError {
        match self {
            Self::Invalid { reason } => VersionError::Invalid(reason.clone()),
            Self::Missing { id } => VersionError::Missing(id.clone()),
            Self::Read { reason } => VersionError::Read(reason.clone()),
            Self::Write { reason } => VersionError::Write(reason.clone()),
        }
    }
}

impl std::fmt::Display for VersionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.to_core().fmt(f)
    }
}

impl std::error::Error for VersionFailure {}

impl From<VersionError> for VersionFailure {
    fn from(err: VersionError) -> Self {
        match err {
            VersionError::Invalid(reason) => Self::Invalid { reason },
            VersionError::Missing(id) => Self::Missing { id },
            VersionError::Read(reason) => Self::Read { reason },
            VersionError::Write(reason) => Self::Write { reason },
        }
    }
}

/// Makes a snapshot of `scope` in the series folder at `series_path`, now, with `name`
/// if the author gave one. It is a new folder under `fassungen/`; no file of the author
/// is changed.
///
/// # Errors
///
/// `Invalid` for a bad name or scope and if the scope holds no file, `Read` if a file
/// cannot be read, `Write` if the snapshot cannot be written; no part of the snapshot is
/// left behind.
#[uniffi::export]
pub fn create_snapshot(
    series_path: String,
    scope: SnapshotScope,
    name: Option<String>,
) -> Result<SnapshotInfo, VersionFailure> {
    let snapshot = writer_versions::create(
        Path::new(&series_path),
        &scope.into(),
        name.as_deref(),
        Local::now().naive_local(),
    )?;
    Ok(snapshot.into())
}

/// The snapshots of the series folder at `series_path`, the newest first. Writes nothing.
///
/// # Errors
///
/// `Read` if `fassungen/` cannot be read, `Invalid` if it is a link.
#[uniffi::export]
pub fn list_snapshots(series_path: String) -> Result<Vec<SnapshotInfo>, VersionFailure> {
    Ok(writer_versions::list(Path::new(&series_path))?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Which files differ between `older` and `newer`, within the scope both share. Writes
/// nothing.
///
/// # Errors
///
/// `Missing` if a snapshot does not exist, `Invalid` if both sides are the current state
/// or share no scope, `Read` if a file cannot be read.
#[uniffi::export]
pub fn compare_versions(
    series_path: String,
    older: VersionSide,
    newer: VersionSide,
) -> Result<VersionComparison, VersionFailure> {
    let comparison =
        writer_versions::compare(Path::new(&series_path), &older.into(), &newer.into())?;
    Ok(VersionComparison {
        scope: comparison.scope.into(),
        changes: comparison
            .changes
            .into_iter()
            .map(|change| VersionFileChange {
                path: change.path,
                kind: match change.kind {
                    ChangeKind::Changed => VersionChangeKind::Changed,
                    ChangeKind::Added => VersionChangeKind::Added,
                    ChangeKind::Removed => VersionChangeKind::Removed,
                },
            })
            .collect(),
        unchanged: comparison.unchanged as u64,
    })
}

/// How the file `path` (as in `VersionFileChange`) differs between `older` and `newer`.
/// Writes nothing.
///
/// # Errors
///
/// Like `compare_versions`; `Invalid` also if `path` is no file of the comparison, no
/// UTF-8 text or too large.
#[uniffi::export]
pub fn diff_version_file(
    series_path: String,
    older: VersionSide,
    newer: VersionSide,
    path: String,
) -> Result<Vec<VersionDiffLine>, VersionFailure> {
    Ok(
        writer_versions::diff(Path::new(&series_path), &older.into(), &newer.into(), &path)?
            .into_iter()
            .map(Into::into)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        SnapshotScope, VersionChangeKind, VersionDiffLine, VersionFailure, VersionSide,
        compare_versions, create_snapshot, diff_version_file, list_snapshots,
    };
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn a_snapshot_is_made_listed_and_compared() {
        let dir = TempDir::new().expect("temp");
        let root = dir.path().to_str().expect("UTF-8 path").to_owned();
        let chapter = dir.path().join("baende/01/manuskript/01-kapitel.md");
        fs::create_dir_all(chapter.parent().expect("parent")).expect("folder");
        fs::write(&chapter, "Alt.\n").expect("write");
        let scope = SnapshotScope::Chapter {
            book: "01".into(),
            file: "01-kapitel.md".into(),
        };

        let made = create_snapshot(root.clone(), scope.clone(), Some("Rohfassung".into()))
            .expect("create");
        assert_eq!(made.name.as_deref(), Some("Rohfassung"));
        assert_eq!(made.scope, scope);
        assert_eq!(made.files, 1);
        assert!(made.id.ends_with("-rohfassung"), "{}", made.id);
        assert_eq!(made.created.len(), "12.12.2026 14:30".len());
        assert_eq!(
            list_snapshots(root.clone()).expect("list"),
            std::slice::from_ref(&made)
        );

        fs::write(&chapter, "Neu.\n").expect("write");
        let older = VersionSide::Snapshot { id: made.id };
        let comparison =
            compare_versions(root.clone(), older.clone(), VersionSide::Current).expect("compare");
        assert_eq!(comparison.changes.len(), 1);
        assert_eq!(comparison.changes[0].kind, VersionChangeKind::Changed);
        let lines = diff_version_file(
            root.clone(),
            older,
            VersionSide::Current,
            comparison.changes[0].path.clone(),
        )
        .expect("diff");
        assert_eq!(lines.len(), 2);
        assert!(matches!(lines[0], VersionDiffLine::Line { .. }));

        let missing = compare_versions(
            root,
            VersionSide::Snapshot { id: "fehlt".into() },
            VersionSide::Current,
        )
        .expect_err("missing");
        assert!(matches!(missing, VersionFailure::Missing { .. }));
        assert!(missing.to_string().contains("fehlt"));
    }
}
