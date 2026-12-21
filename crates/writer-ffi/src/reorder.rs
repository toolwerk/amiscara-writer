//! Reordering for the Mac app: puts the chapters of a book into another order, moves a
//! scene within its chapter or into another one and takes that back.
//!
//! The rules and the work on the files are in `writer_model::reorder`; here only the
//! types are passed on.

use std::path::Path;

use writer_model::{ExpectedChapter, ReorderError, Reordered, SceneAt};

/// Why nothing was reordered, mirrors `writer_model::ReorderError`.
///
/// Flat: in Swift every case carries `message`, the German text for the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ReorderFailure {
    /// The change is not possible or not safe the way the files are; nothing was written.
    Refused { reason: String },
    /// The outline or a chapter file changed meanwhile; nothing was written. An entry of
    /// the almanac that changed is a `Write`.
    ChangedOnDisk { reason: String },
    /// A file or folder cannot be read; nothing was written.
    Read { reason: String },
    /// A file cannot be written or renamed, or an entry of the almanac changed meanwhile;
    /// everything is as before, and another try may work.
    Write { reason: String },
    /// A step failed and not every step before it could be taken back.
    Partial { reason: String },
}

impl std::fmt::Display for ReorderFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { reason }
            | Self::ChangedOnDisk { reason }
            | Self::Read { reason }
            | Self::Write { reason }
            | Self::Partial { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ReorderFailure {}

impl From<ReorderError> for ReorderFailure {
    fn from(err: ReorderError) -> Self {
        let reason = err.to_string();
        match err {
            ReorderError::Changed | ReorderError::ChangedOnDisk(_) => {
                Self::ChangedOnDisk { reason }
            }
            ReorderError::Read(_) => Self::Read { reason },
            // A chapter changed from outside rules a step out, an entry only this try.
            ReorderError::Write(_) | ReorderError::EntryChanged(_) => Self::Write { reason },
            ReorderError::Partial { .. } => Self::Partial { reason },
            ReorderError::NoNumber(_)
            | ReorderError::Ambiguous
            | ReorderError::Taken(_)
            | ReorderError::Number(_)
            | ReorderError::Scenes
            | ReorderError::LastScene
            | ReorderError::Footnote(_)
            | ReorderError::Link(_)
            | ReorderError::NoBook => Self::Refused { reason },
        }
    }
}

/// A chapter file that got another name.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChapterRename {
    /// File name before.
    pub from: String,
    /// File name now.
    pub to: String,
}

/// A source in the almanac that no longer names its chapter, as Writer could not change
/// it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeptSource {
    /// The file of the entry relative to the series folder.
    pub path: String,
    /// `name` of the entry; the file name if the entry cannot be read.
    pub name: String,
    /// The place in the list `quelle`, from 0; 0 if the entry cannot be read.
    pub index: u32,
    /// The source as read; empty if the entry cannot be read.
    pub source: String,
}

impl From<writer_model::KeptSource> for KeptSource {
    fn from(kept: writer_model::KeptSource) -> Self {
        Self {
            path: kept.path,
            name: kept.name,
            index: kept.index,
            source: kept.source,
        }
    }
}

impl From<KeptSource> for writer_model::KeptSource {
    fn from(kept: KeptSource) -> Self {
        Self {
            path: kept.path,
            name: kept.name,
            index: kept.index,
            source: kept.source,
        }
    }
}

/// What a reordering of chapters changed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChapterReorder {
    /// The files renamed; empty if nothing had to change.
    pub renames: Vec<ChapterRename>,
    /// The names of the entries of the almanac whose sources got new numbers.
    pub sources_changed: Vec<String>,
    /// The sources that no longer name their chapter.
    pub sources_kept: Vec<KeptSource>,
}

impl From<Reordered> for ChapterReorder {
    fn from(done: Reordered) -> Self {
        Self {
            renames: done
                .renames
                .into_iter()
                .map(|(from, to)| ChapterRename { from, to })
                .collect(),
            sources_changed: done.sources_changed,
            sources_kept: done.sources_kept.into_iter().map(Into::into).collect(),
        }
    }
}

/// Puts the chapters of the book in `baende/<book_folder>` of the series folder at
/// `series_path` into `order`, the file names of all its chapters. The numbers at the
/// start of the file names and the whole numbers in `kapitel` follow the new order, the
/// sources in the almanac follow their chapters.
///
/// # Errors
///
/// See [`ReorderFailure`].
#[uniffi::export]
pub fn reorder_chapters(
    series_path: String,
    book_folder: String,
    order: Vec<String>,
) -> Result<ChapterReorder, ReorderFailure> {
    Ok(writer_model::reorder_chapters(Path::new(&series_path), &book_folder, &order)?.into())
}

/// Takes a [`reorder_chapters`] back: `order` is the order from before in the names the
/// chapters have now, `kept` the `sources_kept` of the change; those sources stay as they
/// are.
///
/// # Errors
///
/// See [`ReorderFailure`].
#[uniffi::export]
pub fn reorder_chapters_back(
    series_path: String,
    book_folder: String,
    order: Vec<String>,
    kept: Vec<KeptSource>,
) -> Result<ChapterReorder, ReorderFailure> {
    let kept: Vec<_> = kept.into_iter().map(Into::into).collect();
    Ok(
        writer_model::reorder_chapters_back(Path::new(&series_path), &book_folder, &order, &kept)?
            .into(),
    )
}

/// Moves scene `from` of the chapter `file` to place `to` (both from 1, `to` counted in
/// the new order) and saves the file. `openings` are the first words of all its scenes as
/// the outline shows them (`SceneOutline::opening`): if the file has other scenes by now,
/// nothing is moved. Returns the new text.
///
/// # Errors
///
/// See [`ReorderFailure`]; nothing is written then.
#[uniffi::export]
pub fn move_scene(
    series_path: String,
    book_folder: String,
    file: String,
    from: u32,
    to: u32,
    openings: Vec<String>,
) -> Result<String, ReorderFailure> {
    Ok(writer_model::move_scene(
        Path::new(&series_path),
        &book_folder,
        &file,
        from,
        to,
        ExpectedChapter::Openings(&openings),
    )?)
}

/// Takes a move of [`move_scene`] back: moves scene `from` of the chapter `file` to place
/// `to`, if the file holds exactly `expected_text` (the text that move returned).
/// Returns the new text.
///
/// # Errors
///
/// See [`ReorderFailure`]; nothing is written then.
#[uniffi::export]
pub fn move_scene_back(
    series_path: String,
    book_folder: String,
    file: String,
    from: u32,
    to: u32,
    expected_text: String,
) -> Result<String, ReorderFailure> {
    Ok(writer_model::move_scene(
        Path::new(&series_path),
        &book_folder,
        &file,
        from,
        to,
        ExpectedChapter::Text(&expected_text),
    )?)
}

/// A scene of a chapter as the outline shows it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScenePlace {
    /// The folder of the book below `baende`.
    pub book_folder: String,
    /// The file name of the chapter.
    pub file: String,
    /// From 1. Where the scene comes to, the place in the new order; one more than the
    /// chapter has scenes puts it at the end.
    pub scene: u32,
    /// The first words of all scenes of the chapter (`SceneOutline::opening`): if the file
    /// has other scenes by now, nothing is moved.
    pub openings: Vec<String>,
}

/// A chapter file that a move changed, with its whole text before and after.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TextStep {
    pub book_folder: String,
    pub file: String,
    pub before: String,
    pub after: String,
}

impl From<writer_model::TextStep> for TextStep {
    fn from(step: writer_model::TextStep) -> Self {
        Self {
            book_folder: step.book,
            file: step.file,
            before: step.before,
            after: step.after,
        }
    }
}

impl From<TextStep> for writer_model::TextStep {
    fn from(step: TextStep) -> Self {
        Self {
            book: step.book_folder,
            file: step.file,
            before: step.before,
            after: step.after,
        }
    }
}

fn scene_at(place: &ScenePlace) -> SceneAt<'_> {
    SceneAt {
        book: &place.book_folder,
        file: &place.file,
        scene: place.scene,
        expected: ExpectedChapter::Openings(&place.openings),
    }
}

/// Moves the scene `from` into the chapter `to`, also of another book, at the place
/// `to.scene`, and saves both files, `to` first. Returns the files changed, for
/// [`undo_text_steps`].
///
/// # Errors
///
/// See [`ReorderFailure`]; unless it is `Partial`, nothing is written then.
#[uniffi::export]
pub fn move_scene_to(
    series_path: String,
    from: ScenePlace,
    to: ScenePlace,
) -> Result<Vec<TextStep>, ReorderFailure> {
    let steps =
        writer_model::move_scene_to(Path::new(&series_path), scene_at(&from), scene_at(&to))?;
    Ok(steps.into_iter().map(TextStep::from).collect())
}

/// Takes the changes `steps` back, the last first, if every file still holds exactly its
/// text after the change.
///
/// # Errors
///
/// See [`ReorderFailure`]; unless it is `Partial`, nothing is written then.
#[uniffi::export]
pub fn undo_text_steps(series_path: String, steps: Vec<TextStep>) -> Result<(), ReorderFailure> {
    let steps: Vec<writer_model::TextStep> = steps.into_iter().map(Into::into).collect();
    Ok(writer_model::take_back_texts(
        Path::new(&series_path),
        &steps,
    )?)
}

#[cfg(test)]
mod tests {
    use writer_model::ReorderError;

    use super::ReorderFailure;

    /// The app takes `ChangedOnDisk` and `Partial` as final when a step of "Umordnen
    /// rückgängig" fails, so which error becomes which case decides what the author can
    /// retry.
    #[test]
    fn every_error_of_the_core_keeps_its_text_and_gets_its_case() {
        let name = || "01-a.md".to_owned();
        let cases = [
            (ReorderError::Changed, "ChangedOnDisk"),
            (ReorderError::ChangedOnDisk(name()), "ChangedOnDisk"),
            (ReorderError::NoNumber(name()), "Refused"),
            (ReorderError::Ambiguous, "Refused"),
            (ReorderError::Taken(name()), "Refused"),
            (ReorderError::Number(name()), "Refused"),
            (ReorderError::Scenes, "Refused"),
            (ReorderError::LastScene, "Refused"),
            (ReorderError::Footnote("1".into()), "Refused"),
            (ReorderError::Link(name()), "Refused"),
            (ReorderError::NoBook, "Refused"),
            (ReorderError::Read("nicht lesbar".into()), "Read"),
            (ReorderError::Write("voll".into()), "Write"),
            (ReorderError::EntryChanged(name()), "Write"),
            (
                ReorderError::Partial {
                    reason: "voll".into(),
                    files: vec![name()],
                },
                "Partial",
            ),
        ];
        for (error, case) in cases {
            let text = error.to_string();
            let failure = ReorderFailure::from(error);
            let found = match &failure {
                ReorderFailure::Refused { .. } => "Refused",
                ReorderFailure::ChangedOnDisk { .. } => "ChangedOnDisk",
                ReorderFailure::Read { .. } => "Read",
                ReorderFailure::Write { .. } => "Write",
                ReorderFailure::Partial { .. } => "Partial",
            };
            assert_eq!(found, case, "{text}");
            assert_eq!(failure.to_string(), text);
            assert!(!text.is_empty());
        }
    }
}
