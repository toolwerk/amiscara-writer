//! Imports Markdown and CSV files an author already has into entries of the almanac.
//!
//! Three steps, each a function: [`inspect`] reads one file and says what it holds and
//! how it could be mapped, [`plan`] says what an import with a mapping would create,
//! [`apply`] creates it. Only [`apply`] writes, and only new files: an entry that is
//! there already is never changed, and what two sources say differently about one field
//! is a [`Conflict`] in the plan instead of a silent choice.
//!
//! The files are text of unknown origin: no link is followed, no file above
//! [`MAX_MARKDOWN_BYTES`] is read, and a run takes at most [`MAX_SOURCES`] files and
//! [`MAX_IMPORT_ENTRIES`] entries. The rules are described for authors in
//! `docs/format.md`, section "Import".

mod csv;
mod plan;
mod source;
mod write;

use std::fmt;
use std::path::{Path, PathBuf};

use crate::entry::EntryKind;
use crate::folder::{LoadError, MAX_MARKDOWN_BYTES};
use crate::form::FormField;
use crate::history::HISTORY_SECTION;

pub use csv::{MAX_CSV_COLUMNS, MAX_CSV_ROWS};

/// Most files of one import.
pub const MAX_SOURCES: usize = 20;
/// Most entries the files of one import may hold.
pub const MAX_IMPORT_ENTRIES: usize = 5000;
/// Most sections of one Markdown file that hold entries.
pub const MAX_GROUPS: usize = 500;
/// Most conflicts and most left-out parts a plan lists; further ones are only counted.
pub const MAX_LISTED: usize = 2000;
/// Longest value of a field in characters; a longer one stays in the prose.
pub const MAX_FIELD_CHARS: usize = 1000;

/// Why a file was not read or an import not planned or made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// More than [`MAX_SOURCES`] files.
    TooManySources,
    /// The same file was chosen twice.
    SameSourceTwice(String),
    /// Two files have the same name, so their places could not be told apart.
    SameName(String),
    /// A file cannot be imported; `reason` is a German sentence.
    Source { file: String, reason: String },
    /// The file changed since it was inspected.
    SourceChanged(String),
    /// The mapping does not fit the file; `reason` is a German sentence.
    Mapping { file: String, reason: String },
    /// The files hold more than [`MAX_IMPORT_ENTRIES`] entries.
    TooManyEntries,
    /// The series folder cannot be loaded.
    Series(LoadError),
    /// Sources or series changed since the plan the author saw; nothing was written.
    PlanChanged,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManySources => write!(
                f,
                "Ein Import nimmt höchstens {MAX_SOURCES} Dateien auf einmal."
            ),
            Self::SameSourceTwice(file) => {
                write!(f, "Die Datei `{}` ist doppelt gewählt.", crate::shown(file))
            }
            Self::SameName(file) => write!(
                f,
                "Zwei Dateien heißen `{}`. Bitte eine umbenennen oder einzeln importieren, sonst lassen sich ihre Fundstellen nicht unterscheiden.",
                crate::shown(file)
            ),
            Self::Source { file, reason } => {
                write!(f, "`{}`: {reason}", crate::shown(file))
            }
            Self::SourceChanged(file) => write!(
                f,
                "Die Datei `{}` wurde geändert, seit Writer sie gelesen hat. Bitte die Zuordnung erneut ansehen.",
                crate::shown(file)
            ),
            Self::Mapping { file, reason } => {
                write!(f, "`{}`: {reason}", crate::shown(file))
            }
            Self::TooManyEntries => write!(
                f,
                "Die Dateien enthalten mehr als {MAX_IMPORT_ENTRIES} Einträge, so viele nimmt ein Import nicht auf einmal."
            ),
            Self::Series(e) => e.fmt(f),
            Self::PlanChanged => f.write_str(
                "Die Dateien oder die Reihe haben sich seit der Vorschau geändert, Writer hat nichts geschrieben. Bitte die Vorschau erneut ansehen.",
            ),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<LoadError> for ImportError {
    fn from(e: LoadError) -> Self {
        Self::Series(e)
    }
}

/// What a file holds, as [`inspect`] read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOutline {
    /// File name with extension.
    pub file: String,
    /// Stands for the bytes read; a [`Mapping`] carries it back to [`plan`].
    pub fingerprint: String,
    pub content: OutlineContent,
    /// A mapping that fits the file, as far as names say what is meant.
    pub suggestion: Mapping,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutlineContent {
    Markdown(MarkdownOutline),
    Csv(CsvOutline),
}

/// A Markdown file: the headings of one level are its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownOutline {
    /// Number of headings of the levels 1 to 6.
    pub heading_counts: [usize; 6],
    /// The level whose headings are read as entries.
    pub entry_level: u8,
    /// The sections that hold entries, in the order of the file.
    pub groups: Vec<GroupOutline>,
    /// The names of the field lines `**Name:** value` and the parts of headings, each once.
    pub labels: Vec<LabelOutline>,
    /// Blocks of text that belong to no entry.
    pub text_blocks: usize,
}

/// A section of a Markdown file: the heading above its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupOutline {
    /// Text of the heading; empty for entries above the first heading of a higher level.
    pub title: String,
    /// 1-based line of the heading; `None` without one.
    pub line: Option<usize>,
    /// Number of entries in it.
    pub entries: usize,
    /// Number of names that begin a paragraph or list item in bold in it, outside or
    /// inside its entries: entries if [`Mapping::paragraphs`] says so.
    pub paragraphs: usize,
    /// Number of paragraphs and list items with a label `**Name:**` in the text of its
    /// entries, field lines among them: entries if [`Mapping::labelled`] says so.
    pub labelled: usize,
    /// The headings of its entries, in the order of the file.
    pub headings: Vec<HeadingOutline>,
}

/// A heading of the entry level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingOutline {
    /// 1-based line of the heading.
    pub line: usize,
    /// Text of the heading.
    pub title: String,
    /// Whether it only gathers other things. With a date in its title (not a span of
    /// dates such as those of a life): under it stand, after at most one paragraph of
    /// introduction, at least two list items or paragraphs with a bold start and nothing
    /// else. Without one: nothing but such units, which name at least two entries in
    /// bold; a label such as `**Beruf:** Lotsin` names none. A deeper heading, a code
    /// block or a comment below it makes it none. Such a heading is in
    /// [`Mapping::left_out`] of the suggestion.
    pub collection: bool,
}

/// Where a named value of an entry stands in a Markdown file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabelPart {
    /// A line `**Name:** value` in the text of the entry.
    Line,
    /// What follows ` - ` in the heading of the entry.
    HeadingDash,
    /// What stands in brackets at the end of the heading of the entry.
    HeadingBrackets,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelOutline {
    pub part: LabelPart,
    /// Name of the field line; empty for the parts of a heading.
    pub label: String,
    /// Number of entries that have it.
    pub count: usize,
}

/// A CSV file: every row is an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvOutline {
    pub delimiter: char,
    pub columns: Vec<ColumnOutline>,
    /// Rows under the head row.
    pub rows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnOutline {
    pub header: String,
    /// Number of rows with a value in the column.
    pub filled: usize,
}

/// How a file is turned into entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapping {
    /// [`SourceOutline::fingerprint`] of the file the mapping was made for.
    pub fingerprint: String,
    /// Markdown: the level whose headings are entries.
    pub entry_level: u8,
    /// Markdown: the kind of every section of the outline, in its order; `None` leaves
    /// its entries out.
    pub groups: Vec<Option<EntryKind>>,
    /// Markdown: for every section of the outline, in its order, whether its paragraphs
    /// and list items with a bold start are entries of their own, as drafts. Empty: none.
    pub paragraphs: Vec<bool>,
    /// Markdown: for every section of the outline, in its order, whether the paragraphs
    /// with a label in the text of its entries are entries of their own, as drafts, but
    /// for labels that [`Mapping::labels`] gives a field or section. Empty: none.
    pub labelled: Vec<bool>,
    /// Markdown: where named values go; one that is not listed stays in the prose.
    pub labels: Vec<LabelMapping>,
    /// Markdown: the 1-based lines of headings of the entry level that give no entry;
    /// paragraphs below them that are entries of their own still are. Empty: none.
    pub left_out: Vec<usize>,
    /// CSV: the kind of every row.
    pub csv_kind: Option<EntryKind>,
    /// CSV: where every column goes, in the order of the columns.
    pub columns: Vec<ColumnTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelMapping {
    pub part: LabelPart,
    /// As in [`LabelOutline::label`].
    pub label: String,
    pub target: Target,
}

/// Where a named value of a Markdown file goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// It stays where it is: a line in the prose, a part of a heading in the name.
    Prose,
    /// Into the field with this key, for kinds whose form has it.
    Field(String),
    /// Into the section of this name, for kinds whose form has it.
    Section(String),
}

/// Where a column of a CSV file goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnTarget {
    /// Left out.
    Skip,
    /// The name of the entry; exactly one column.
    Name,
    Field(String),
    Section(String),
    /// Into the prose, as a paragraph that begins with the head of the column.
    Prose,
}

/// What an import would create. Nothing is written yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// Stands for the sources and for what would be written; [`apply`] takes it back.
    pub fingerprint: String,
    /// One per source, in their order.
    pub sources: Vec<SourceSummary>,
    /// By kind in the order of the forms, within a kind in the order they were found.
    pub entries: Vec<PlannedEntry>,
    /// At most [`MAX_LISTED`].
    pub conflicts: Vec<Conflict>,
    /// Number of all conflicts, also those not listed.
    pub conflicts_total: usize,
    /// At most [`MAX_LISTED`].
    pub skipped: Vec<Skipped>,
    /// Number of everything left out, also what is not listed.
    pub skipped_total: usize,
    /// Wiki-links in the text of the new entries that lead to no entry, at most
    /// [`MAX_LISTED`], in the order of the entries.
    pub open_links: Vec<OpenLink>,
    /// Number of all such links, also those not listed.
    pub open_links_total: usize,
}

/// A wiki-link in the text of a new entry that leads to no entry after the import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLink {
    /// The source and the line of the link in it.
    pub file: String,
    pub line: usize,
    /// Name of the new entry whose text holds it.
    pub entry: String,
    /// The name as written, without `#…` and `|…`.
    pub target: String,
    /// Whether it fits several entries rather than none.
    pub ambiguous: bool,
}

/// The numbers of one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSummary {
    pub file: String,
    /// Entries read with a kind.
    pub entries: usize,
    /// Of them: entries that no earlier source and not the series has.
    pub new_entries: usize,
    /// Of them: entries an earlier source of this import has too.
    pub merged: usize,
    /// Of them: entries the series has already.
    pub existing: usize,
    /// Of them: left out, each with its reason in [`ImportPlan::skipped`].
    pub not_imported: usize,
    /// Entries of sections without a kind and rows without a name.
    pub left_out: usize,
    /// Blocks of text that belong to no entry.
    pub text_blocks: usize,
    /// Whether it holds entries but nothing the earlier sources and the series lack:
    /// a copy of them.
    pub adds_nothing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStatus {
    /// Will be created.
    New,
    /// The series has an entry of this file name; it stays as it is.
    Existing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedEntry {
    pub kind: EntryKind,
    /// File name without extension.
    pub id: String,
    pub name: String,
    pub status: PlanStatus,
    /// The whole text of the new file; empty for [`PlanStatus::Existing`].
    pub text: String,
    /// Where it was found, such as `Figuren.md, Zeile 12`.
    pub places: Vec<String>,
    /// What the author should know about it, in German.
    pub notes: Vec<String>,
}

/// Two places that say something different about one field of one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub kind: EntryKind,
    pub id: String,
    pub name: String,
    /// Label of the field.
    pub field: String,
    /// What stays: the value of the series or of the earlier source.
    pub kept: ConflictValue,
    /// What is not written.
    pub other: ConflictValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictValue {
    pub value: String,
    /// Such as `Figuren.md, Zeile 12` or `almanach/figuren/merle.md`.
    pub place: String,
}

/// Something of a source that is not imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub file: String,
    pub line: Option<usize>,
    /// What it is: a name, a heading or the start of a text, shortened.
    pub what: String,
    pub reason: String,
}

/// What [`apply`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// Paths of the files created, relative to the series folder.
    pub created: Vec<PathBuf>,
    /// Entries of the plan not written because a file of their name appeared meanwhile.
    pub skipped: Vec<PathBuf>,
    /// Why the import stopped before its end; everything in `created` is complete.
    pub failure: Option<String>,
}

/// A source with its mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedSource {
    pub path: PathBuf,
    pub mapping: Mapping,
}

/// Reads the file at `path` and says what it holds: a CSV file if its name ends with
/// `.csv`, else Markdown. `entry_level` is the level of the headings that are entries;
/// without one the level with the most headings. Writes nothing.
///
/// # Errors
///
/// [`ImportError::Source`] if the file is a link, no file, larger than
/// [`MAX_MARKDOWN_BYTES`], not UTF-8, a Markdown file without headings or a CSV file
/// that cannot be read.
pub fn inspect(path: &Path, entry_level: Option<u8>) -> Result<SourceOutline, ImportError> {
    let source = source::read(path)?;
    source::outline(&source, entry_level)
}

/// Says what importing `sources` into the series folder `root` would create. Writes
/// nothing.
///
/// # Errors
///
/// See [`ImportError`].
pub fn plan(root: &Path, sources: &[MappedSource]) -> Result<ImportPlan, ImportError> {
    plan::plan(root, sources)
}

/// Imports `sources` into the series folder `root`: creates the entries of the plan with
/// the status [`PlanStatus::New`]. `fingerprint` is the one of the plan the author saw.
/// Never overwrites or changes a file; an entry whose file appeared meanwhile is left out.
///
/// # Errors
///
/// [`ImportError::PlanChanged`] if sources or series no longer give that plan, else as
/// [`plan`]. Nothing was written then. A failure while writing is no error:
/// [`ImportReport::failure`] names it beside the files already created.
pub fn apply(
    root: &Path,
    sources: &[MappedSource],
    fingerprint: &str,
) -> Result<ImportReport, ImportError> {
    let plan = plan::plan(root, sources)?;
    if plan.fingerprint != fingerprint {
        return Err(ImportError::PlanChanged);
    }
    Ok(write::write(root, &plan))
}

/// What an import can fill of the form of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindTargets {
    /// The fields one line of a source can fill, in the order of the form: not the
    /// name, which comes from the heading or the column of names, and none whose value
    /// is a choice or yes or no.
    pub fields: Vec<&'static FormField>,
    /// The sections a source can fill, in the order of the form: not the history, whose
    /// lines have a form of their own.
    pub sections: Vec<&'static str>,
}

/// What an import can fill of the form of `kind`. The mapping a file suggests and the
/// sections a plan takes go by it; an app offers the same as targets.
#[must_use]
pub fn targets(kind: EntryKind) -> KindTargets {
    let form = kind.form();
    KindTargets {
        fields: form
            .fields
            .iter()
            .filter(|f| not_the_name(f) && source::takes_text(f.value))
            .collect(),
        sections: form
            .sections
            .iter()
            .copied()
            .filter(|s| *s != HISTORY_SECTION)
            .collect(),
    }
}

/// Whether a source may name `field` as its target: any field but the name, which comes
/// from the heading or the column of names.
pub(crate) fn not_the_name(field: &FormField) -> bool {
    field.key != "name"
}

/// Largest file an import reads, in megabytes, for messages.
pub(crate) const MAX_SOURCE_MB: u64 = MAX_MARKDOWN_BYTES / 1024 / 1024;

/// A value that stands for `parts`: the same parts give the same value, other parts
/// another one. Each part is hashed on its own, so `ab`, `c` stays apart from `a`, `bc`.
pub(crate) fn fingerprint<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let digests: Vec<String> = parts
        .into_iter()
        .map(writer_core::files::text_hash)
        .collect();
    writer_core::files::text_hash(&digests.join("\n"))
}
