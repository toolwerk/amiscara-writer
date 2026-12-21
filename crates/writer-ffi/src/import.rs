//! The import of Markdown and CSV files into the almanac for the Mac app: what a file
//! holds, what an import with a mapping would create, and the import itself.
//!
//! The rules stay in `writer_model::import`; here its types are only passed on.

use std::path::{Path, PathBuf};

use writer_model::import::{
    self, ColumnTarget, ImportError, LabelMapping, LabelPart, MappedSource, Mapping,
    OutlineContent, PlanStatus, Target,
};

use writer_model::EntryKind;

use crate::EntryType;

/// Why a file was not read or an import not planned or made, mirrors
/// `writer_model::import::ImportError`.
///
/// Flat: in Swift every case carries `message`, the German text of the core.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ImportFailure {
    /// A file cannot be imported.
    Source { reason: String },
    /// A file, or the plan as a whole, is no longer what the author saw; nothing was
    /// written.
    Changed { reason: String },
    /// The mapping does not fit the file.
    Mapping { reason: String },
    /// More files or entries than an import takes.
    Limit { reason: String },
    /// The series folder cannot be loaded.
    Series { reason: String },
}

impl std::fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source { reason }
            | Self::Changed { reason }
            | Self::Mapping { reason }
            | Self::Limit { reason }
            | Self::Series { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ImportFailure {}

impl From<ImportError> for ImportFailure {
    fn from(err: ImportError) -> Self {
        let reason = err.to_string();
        match err {
            ImportError::Source { .. } => Self::Source { reason },
            ImportError::SourceChanged(_) | ImportError::PlanChanged => Self::Changed { reason },
            ImportError::Mapping { .. }
            | ImportError::SameSourceTwice(_)
            | ImportError::SameName(_) => Self::Mapping { reason },
            ImportError::TooManySources | ImportError::TooManyEntries => Self::Limit { reason },
            ImportError::Series(_) => Self::Series { reason },
        }
    }
}

/// What a file holds, mirrors `writer_model::import::SourceOutline`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportOutline {
    /// File name with extension.
    pub file: String,
    pub content: ImportContent,
    /// A mapping that fits the file, as far as names say what is meant.
    pub suggestion: ImportMapping,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ImportContent {
    /// A Markdown file: the headings of one level are its entries.
    Markdown {
        /// Number of headings of the levels 1 to 6.
        heading_counts: Vec<u64>,
        /// The level whose headings are read as entries.
        entry_level: u8,
        /// The sections that hold entries, in the order of the file.
        groups: Vec<ImportGroup>,
        /// The names of the field lines and the parts of headings, each once.
        labels: Vec<ImportLabel>,
        /// Blocks of text that belong to no entry.
        text_blocks: u64,
    },
    /// A CSV file: every row is an entry.
    Csv {
        /// The separator, one character.
        delimiter: String,
        columns: Vec<ImportColumn>,
        /// Rows under the head row.
        rows: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportGroup {
    /// Text of the heading; empty for entries above the first heading of a higher level.
    pub title: String,
    pub line: Option<u64>,
    pub entries: u64,
    /// Names that begin a paragraph or list item in bold in the section: entries of
    /// their own, as drafts, if `ImportMapping::paragraphs` says so.
    pub paragraphs: u64,
    /// Paragraphs with a label `**Name:**` in the text of the entries of the section:
    /// entries of their own, as drafts, if `ImportMapping::labelled` says so.
    pub labelled: u64,
    /// The headings of its entries, in the order of the file.
    pub headings: Vec<ImportHeading>,
}

/// A heading of the entry level, mirrors `writer_model::import::HeadingOutline`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportHeading {
    /// 1-based line of the heading; `ImportMapping::left_out` names it by it.
    pub line: u64,
    pub title: String,
    /// Whether it only gathers other things, such as a list of additions: the
    /// suggestion leaves it out.
    pub collection: bool,
}

/// Where a named value of an entry stands, mirrors `writer_model::import::LabelPart`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ImportLabelPart {
    /// A line `**Name:** value`.
    Line,
    /// What follows ` - ` in the heading.
    HeadingDash,
    /// What stands in brackets at the end of the heading.
    HeadingBrackets,
}

impl From<LabelPart> for ImportLabelPart {
    fn from(part: LabelPart) -> Self {
        match part {
            LabelPart::Line => Self::Line,
            LabelPart::HeadingDash => Self::HeadingDash,
            LabelPart::HeadingBrackets => Self::HeadingBrackets,
        }
    }
}

impl From<ImportLabelPart> for LabelPart {
    fn from(part: ImportLabelPart) -> Self {
        match part {
            ImportLabelPart::Line => Self::Line,
            ImportLabelPart::HeadingDash => Self::HeadingDash,
            ImportLabelPart::HeadingBrackets => Self::HeadingBrackets,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportLabel {
    pub part: ImportLabelPart,
    /// Name of the field line; empty for the parts of a heading.
    pub label: String,
    /// Number of entries that have it.
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportColumn {
    pub header: String,
    /// Number of rows with a value in the column.
    pub filled: u64,
}

/// How a file is turned into entries, mirrors `writer_model::import::Mapping`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportMapping {
    /// Stands for the file as it was read; goes back to the core unchanged.
    pub fingerprint: String,
    /// Markdown: the level whose headings are entries.
    pub entry_level: u8,
    /// Markdown: the kind of every section, in the order of the outline; `None` leaves
    /// its entries out.
    pub groups: Vec<Option<EntryType>>,
    /// Markdown: for every section, in the order of the outline, whether its paragraphs
    /// with a bold start are entries; empty for none.
    pub paragraphs: Vec<bool>,
    /// Markdown: the same for the paragraphs with a label in the text of its entries;
    /// labels with a field or section stay with their entry.
    pub labelled: Vec<bool>,
    /// Markdown: where named values go; one that is not listed stays where it is.
    pub labels: Vec<ImportLabelMapping>,
    /// Markdown: the lines of headings of the entry level that give no entry; empty
    /// for none.
    pub left_out: Vec<u64>,
    /// CSV: the kind of every row.
    pub csv_kind: Option<EntryType>,
    /// CSV: where every column goes, in the order of the columns.
    pub columns: Vec<ImportColumnTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportLabelMapping {
    pub part: ImportLabelPart,
    pub label: String,
    pub target: ImportTarget,
}

/// Where a named value of a Markdown file goes, mirrors `writer_model::import::Target`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ImportTarget {
    /// It stays where it is: a line in the prose, a part of a heading in the name.
    Prose,
    Field {
        key: String,
    },
    Section {
        title: String,
    },
}

/// Where a column of a CSV file goes, mirrors `writer_model::import::ColumnTarget`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ImportColumnTarget {
    Skip,
    /// The name of the entry; exactly one column.
    Name,
    Field {
        key: String,
    },
    Section {
        title: String,
    },
    /// Into the prose, as a paragraph that begins with the head of the column.
    Prose,
}

impl From<Mapping> for ImportMapping {
    fn from(mapping: Mapping) -> Self {
        Self {
            fingerprint: mapping.fingerprint,
            entry_level: mapping.entry_level,
            groups: mapping
                .groups
                .into_iter()
                .map(|kind| kind.map(Into::into))
                .collect(),
            paragraphs: mapping.paragraphs,
            labelled: mapping.labelled,
            labels: mapping
                .labels
                .into_iter()
                .map(|label| ImportLabelMapping {
                    part: label.part.into(),
                    label: label.label,
                    target: match label.target {
                        Target::Prose => ImportTarget::Prose,
                        Target::Field(key) => ImportTarget::Field { key },
                        Target::Section(title) => ImportTarget::Section { title },
                    },
                })
                .collect(),
            left_out: mapping.left_out.iter().map(|l| *l as u64).collect(),
            csv_kind: mapping.csv_kind.map(Into::into),
            columns: mapping
                .columns
                .into_iter()
                .map(|column| match column {
                    ColumnTarget::Skip => ImportColumnTarget::Skip,
                    ColumnTarget::Name => ImportColumnTarget::Name,
                    ColumnTarget::Field(key) => ImportColumnTarget::Field { key },
                    ColumnTarget::Section(title) => ImportColumnTarget::Section { title },
                    ColumnTarget::Prose => ImportColumnTarget::Prose,
                })
                .collect(),
        }
    }
}

impl From<ImportMapping> for Mapping {
    fn from(mapping: ImportMapping) -> Self {
        Self {
            fingerprint: mapping.fingerprint,
            entry_level: mapping.entry_level,
            groups: mapping
                .groups
                .into_iter()
                .map(|kind| kind.map(Into::into))
                .collect(),
            paragraphs: mapping.paragraphs,
            labelled: mapping.labelled,
            labels: mapping
                .labels
                .into_iter()
                .map(|label| LabelMapping {
                    part: label.part.into(),
                    label: label.label,
                    target: match label.target {
                        ImportTarget::Prose => Target::Prose,
                        ImportTarget::Field { key } => Target::Field(key),
                        ImportTarget::Section { title } => Target::Section(title),
                    },
                })
                .collect(),
            left_out: mapping
                .left_out
                .into_iter()
                .map(|l| usize::try_from(l).unwrap_or(usize::MAX))
                .collect(),
            csv_kind: mapping.csv_kind.map(Into::into),
            columns: mapping
                .columns
                .into_iter()
                .map(|column| match column {
                    ImportColumnTarget::Skip => ColumnTarget::Skip,
                    ImportColumnTarget::Name => ColumnTarget::Name,
                    ImportColumnTarget::Field { key } => ColumnTarget::Field(key),
                    ImportColumnTarget::Section { title } => ColumnTarget::Section(title),
                    ImportColumnTarget::Prose => ColumnTarget::Prose,
                })
                .collect(),
        }
    }
}

/// A file with its mapping.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportSource {
    pub path: String,
    pub mapping: ImportMapping,
}

fn mapped(sources: Vec<ImportSource>) -> Vec<MappedSource> {
    sources
        .into_iter()
        .map(|source| MappedSource {
            path: PathBuf::from(source.path),
            mapping: source.mapping.into(),
        })
        .collect()
}

/// What an import would create, mirrors `writer_model::import::ImportPlan`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportPreview {
    /// Stands for the sources and what would be written; goes back to `import_apply`.
    pub fingerprint: String,
    /// One per source, in their order.
    pub sources: Vec<ImportSourceSummary>,
    /// By kind in the order of the forms, within a kind in the order they were found.
    pub entries: Vec<ImportEntry>,
    /// The first conflicts; `conflicts_total` counts all.
    pub conflicts: Vec<ImportConflict>,
    pub conflicts_total: u64,
    /// The first parts left out; `skipped_total` counts all.
    pub skipped: Vec<ImportSkipped>,
    pub skipped_total: u64,
    /// The first wiki-links of new entries that lead to no entry; `open_links_total`
    /// counts all.
    pub open_links: Vec<ImportOpenLink>,
    pub open_links_total: u64,
}

/// The numbers of one source, mirrors `writer_model::import::SourceSummary`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportSourceSummary {
    pub file: String,
    /// Entries read with a kind.
    pub entries: u64,
    pub new_entries: u64,
    /// Entries an earlier source of this import has too.
    pub merged: u64,
    /// Entries the series has already.
    pub existing: u64,
    pub not_imported: u64,
    /// Entries of sections without a kind and rows without a name.
    pub left_out: u64,
    pub text_blocks: u64,
    /// Whether it holds entries but nothing the earlier sources and the series lack.
    pub adds_nothing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportEntry {
    pub kind: EntryType,
    /// File name without extension.
    pub id: String,
    pub name: String,
    /// Whether the series has it already; it stays as it is then.
    pub exists: bool,
    /// The whole text of the new file; empty for one that exists.
    pub text: String,
    /// Where it was found, such as `Figuren.md, Zeile 12`.
    pub places: Vec<String>,
    pub notes: Vec<String>,
}

/// Two places that say something different about one field of one entry.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportConflict {
    pub kind: EntryType,
    pub id: String,
    pub name: String,
    /// Label of the field.
    pub field: String,
    /// What stays: the value of the series or of the earlier source.
    pub kept_value: String,
    pub kept_place: String,
    /// What is not written.
    pub other_value: String,
    pub other_place: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportSkipped {
    pub file: String,
    pub line: Option<u64>,
    /// A name, a heading or the start of a text, shortened.
    pub what: String,
    pub reason: String,
}

/// A wiki-link of a new entry that leads to no entry, mirrors
/// `writer_model::import::OpenLink`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportOpenLink {
    pub file: String,
    pub line: u64,
    /// Name of the new entry whose text holds it.
    pub entry: String,
    /// The name as written, without `#…` and `|…`.
    pub target: String,
    /// Whether it fits several entries rather than none.
    pub ambiguous: bool,
}

/// What an import did, mirrors `writer_model::import::ImportReport`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportResult {
    /// Paths of the files created, relative to the series folder, with `/`.
    pub created: Vec<String>,
    /// Entries not written because a file of their name appeared meanwhile.
    pub skipped: Vec<String>,
    /// Why the import stopped before its end; everything in `created` is complete.
    pub failure: Option<String>,
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Reads the file at `path` and says what it holds. `entry_level` is the level of the
/// headings that are entries, without one the level with the most headings. Writes
/// nothing.
///
/// # Errors
///
/// `Source` if the file is a link, no file, too large, not UTF-8, a Markdown file
/// without headings or a CSV file that cannot be read.
#[uniffi::export]
pub fn import_inspect(
    path: String,
    entry_level: Option<u8>,
) -> Result<ImportOutline, ImportFailure> {
    let outline = import::inspect(Path::new(&path), entry_level)?;
    let content = match outline.content {
        OutlineContent::Markdown(markdown) => ImportContent::Markdown {
            heading_counts: markdown.heading_counts.iter().map(|c| *c as u64).collect(),
            entry_level: markdown.entry_level,
            groups: markdown
                .groups
                .into_iter()
                .map(|group| ImportGroup {
                    title: group.title,
                    line: group.line.map(|l| l as u64),
                    entries: group.entries as u64,
                    paragraphs: group.paragraphs as u64,
                    labelled: group.labelled as u64,
                    headings: group
                        .headings
                        .into_iter()
                        .map(|heading| ImportHeading {
                            line: heading.line as u64,
                            title: heading.title,
                            collection: heading.collection,
                        })
                        .collect(),
                })
                .collect(),
            labels: markdown
                .labels
                .into_iter()
                .map(|label| ImportLabel {
                    part: label.part.into(),
                    label: label.label,
                    count: label.count as u64,
                })
                .collect(),
            text_blocks: markdown.text_blocks as u64,
        },
        OutlineContent::Csv(csv) => ImportContent::Csv {
            delimiter: csv.delimiter.to_string(),
            columns: csv
                .columns
                .into_iter()
                .map(|column| ImportColumn {
                    header: column.header,
                    filled: column.filled as u64,
                })
                .collect(),
            rows: csv.rows as u64,
        },
    };
    Ok(ImportOutline {
        file: outline.file,
        content,
        suggestion: outline.suggestion.into(),
    })
}

/// What the import sheet may offer: the files of one import at most and, per kind,
/// what an import can fill of its form, from `writer_model::import`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportTargets {
    /// Most files of one import.
    pub max_sources: u32,
    /// Every kind, in the order of the almanac.
    pub kinds: Vec<ImportKindTargets>,
}

/// What an import can fill of the form of one kind.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportKindTargets {
    pub kind: EntryType,
    /// Folder of the kind, such as `figuren`.
    pub folder: String,
    /// The fields one line of a source can fill, in the order of the form.
    pub fields: Vec<ImportTargetField>,
    /// The sections a source can fill, in the order of the form.
    pub sections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportTargetField {
    pub key: String,
    /// Label for the author, in German.
    pub label: String,
}

/// The limit of files and the targets of every kind, as the core plans an import.
#[uniffi::export]
#[must_use]
pub fn import_targets() -> ImportTargets {
    ImportTargets {
        max_sources: u32::try_from(import::MAX_SOURCES).unwrap_or(u32::MAX),
        kinds: EntryKind::ALL
            .into_iter()
            .map(|kind| {
                let targets = import::targets(kind);
                ImportKindTargets {
                    kind: kind.into(),
                    folder: kind.folder().to_owned(),
                    fields: targets
                        .fields
                        .iter()
                        .map(|field| ImportTargetField {
                            key: field.key.to_owned(),
                            label: field.label.to_owned(),
                        })
                        .collect(),
                    sections: targets.sections.iter().map(|s| (*s).to_owned()).collect(),
                }
            })
            .collect(),
    }
}

/// Says what importing `sources` into the series folder `series_path` would create.
/// Writes nothing.
///
/// # Errors
///
/// See [`ImportFailure`].
#[uniffi::export]
pub fn import_plan(
    series_path: String,
    sources: Vec<ImportSource>,
) -> Result<ImportPreview, ImportFailure> {
    let plan = import::plan(Path::new(&series_path), &mapped(sources))?;
    Ok(ImportPreview {
        fingerprint: plan.fingerprint,
        conflicts_total: plan.conflicts_total as u64,
        skipped_total: plan.skipped_total as u64,
        open_links_total: plan.open_links_total as u64,
        open_links: plan
            .open_links
            .into_iter()
            .map(|l| ImportOpenLink {
                file: l.file,
                line: l.line as u64,
                entry: l.entry,
                target: l.target,
                ambiguous: l.ambiguous,
            })
            .collect(),
        sources: plan
            .sources
            .into_iter()
            .map(|s| ImportSourceSummary {
                file: s.file,
                entries: s.entries as u64,
                new_entries: s.new_entries as u64,
                merged: s.merged as u64,
                existing: s.existing as u64,
                not_imported: s.not_imported as u64,
                left_out: s.left_out as u64,
                text_blocks: s.text_blocks as u64,
                adds_nothing: s.adds_nothing,
            })
            .collect(),
        entries: plan
            .entries
            .into_iter()
            .map(|e| ImportEntry {
                kind: e.kind.into(),
                id: e.id,
                name: e.name,
                exists: e.status == PlanStatus::Existing,
                text: e.text,
                places: e.places,
                notes: e.notes,
            })
            .collect(),
        conflicts: plan
            .conflicts
            .into_iter()
            .map(|c| ImportConflict {
                kind: c.kind.into(),
                id: c.id,
                name: c.name,
                field: c.field,
                kept_value: c.kept.value,
                kept_place: c.kept.place,
                other_value: c.other.value,
                other_place: c.other.place,
            })
            .collect(),
        skipped: plan
            .skipped
            .into_iter()
            .map(|s| ImportSkipped {
                file: s.file,
                line: s.line.map(|l| l as u64),
                what: s.what,
                reason: s.reason,
            })
            .collect(),
    })
}

/// Imports `sources` into the series folder `series_path`: creates the new entries of the
/// plan whose `fingerprint` the author saw. Never overwrites or changes a file.
///
/// # Errors
///
/// `Changed` if sources or series no longer give that plan, else as `import_plan`.
/// Nothing was written then. A failure while writing is no error: `failure` of the
/// result names it beside the files already created.
#[uniffi::export]
pub fn import_apply(
    series_path: String,
    sources: Vec<ImportSource>,
    fingerprint: String,
) -> Result<ImportResult, ImportFailure> {
    let report = import::apply(Path::new(&series_path), &mapped(sources), &fingerprint)?;
    Ok(ImportResult {
        created: report.created.iter().map(|p| slashed(p)).collect(),
        skipped: report.skipped.iter().map(|p| slashed(p)).collect(),
        failure: report.failure,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{
        ImportColumnTarget, ImportContent, ImportFailure, ImportLabelMapping, ImportLabelPart,
        ImportSource, ImportTarget, import_apply, import_inspect, import_plan, import_targets,
    };
    use crate::EntryType;

    #[test]
    fn a_table_goes_from_inspection_to_entries() {
        let root = tempfile::tempdir().expect("dir");
        fs::write(root.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
        let series = root.path().to_string_lossy().into_owned();
        let file = root.path().join("orte.csv");
        fs::write(&file, "Name;Art;Notiz\nAlte Mole;Hafen;Am Wasser.\n").expect("csv");
        let path = file.to_string_lossy().into_owned();

        let outline = import_inspect(path.clone(), None).expect("inspect");
        let ImportContent::Csv {
            delimiter,
            columns,
            rows,
        } = &outline.content
        else {
            panic!("CSV erwartet");
        };
        assert_eq!((delimiter.as_str(), columns.len(), *rows), (";", 3, 1));
        let mut mapping = outline.suggestion;
        assert_eq!(mapping.csv_kind, Some(EntryType::Place));
        assert_eq!(
            mapping.columns,
            [
                ImportColumnTarget::Name,
                ImportColumnTarget::Field { key: "art".into() },
                ImportColumnTarget::Skip
            ]
        );
        mapping.columns[2] = ImportColumnTarget::Prose;
        let sources = vec![ImportSource { path, mapping }];

        let preview = import_plan(series.clone(), sources.clone()).expect("plan");
        assert_eq!(preview.entries.len(), 1);
        assert!(!preview.entries[0].exists);
        assert_eq!(preview.sources[0].new_entries, 1);

        let wrong = import_apply(series.clone(), sources.clone(), "anders".into());
        assert!(matches!(wrong, Err(ImportFailure::Changed { .. })));
        let result =
            import_apply(series.clone(), sources.clone(), preview.fingerprint).expect("apply");
        assert_eq!(result.created, ["almanach/orte/alte-mole.md"]);
        assert_eq!(result.failure, None);
        assert_eq!(
            fs::read_to_string(root.path().join("almanach/orte/alte-mole.md")).expect("entry"),
            "---\nname: Alte Mole\naliases: [Alte Mole]\nart: Hafen\nstand: importiert\n---\n\n**Notiz:** Am Wasser.\n"
        );
        let again = import_plan(series, sources).expect("plan");
        assert!(again.entries[0].exists);
    }

    #[test]
    fn notes_go_by_sections_heading_parts_and_lines_and_a_conflict_keeps_its_sides() {
        let root = tempfile::tempdir().expect("dir");
        fs::write(root.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
        let series = root.path().to_string_lossy().into_owned();
        let first = root.path().join("figuren.md");
        fs::write(
            &first,
            "# Figuren\n\n## Merle - Lotsin (Mel)\n\n**Aussehen:** Groß.\n\n**Beruf:** Lotsin\n",
        )
        .expect("md");
        let second = root.path().join("tabelle.csv");
        fs::write(&second, "Name;Beruf\nMerle;Fischerin\n").expect("csv");
        let source = |file: &std::path::Path| {
            let path = file.to_string_lossy().into_owned();
            let outline = import_inspect(path.clone(), None).expect("inspect");
            ImportSource {
                path,
                mapping: outline.suggestion,
            }
        };
        let mut notes = source(&first);
        assert_eq!(notes.mapping.groups, [Some(EntryType::Figure)]);
        let label = |part, label: &str, target| ImportLabelMapping {
            part,
            label: label.into(),
            target,
        };
        notes.mapping.labels = vec![
            label(
                ImportLabelPart::HeadingDash,
                "",
                ImportTarget::Field {
                    key: "rolle".into(),
                },
            ),
            label(
                ImportLabelPart::HeadingBrackets,
                "",
                ImportTarget::Field {
                    key: "aliase".into(),
                },
            ),
            label(
                ImportLabelPart::Line,
                "Aussehen",
                ImportTarget::Section {
                    title: "Aussehen".into(),
                },
            ),
            label(
                ImportLabelPart::Line,
                "Beruf",
                ImportTarget::Field {
                    key: "beruf".into(),
                },
            ),
        ];
        let mut table = source(&second);
        table.mapping.csv_kind = Some(EntryType::Figure);
        table.mapping.columns = vec![
            ImportColumnTarget::Name,
            ImportColumnTarget::Field {
                key: "beruf".into(),
            },
        ];

        let preview = import_plan(series, vec![notes, table]).expect("plan");
        assert_eq!(preview.entries.len(), 1);
        let text = &preview.entries[0].text;
        assert!(text.contains("name: Merle\n"), "{text}");
        assert!(text.contains("aliase: [Mel]\n"), "{text}");
        assert!(text.contains("rolle: Lotsin\n"), "{text}");
        assert!(text.contains("beruf: Lotsin\n"), "{text}");
        assert!(text.contains("## Aussehen\n\nGroß.\n"), "{text}");
        assert_eq!(preview.conflicts_total, 1);
        let conflict = &preview.conflicts[0];
        assert_eq!(
            (
                conflict.field.as_str(),
                conflict.kept_value.as_str(),
                conflict.kept_place.as_str(),
                conflict.other_value.as_str(),
                conflict.other_place.as_str(),
            ),
            (
                "Beruf",
                "Lotsin",
                "figuren.md, Zeile 7",
                "Fischerin",
                "tabelle.csv, Zeile 2"
            )
        );
    }

    #[test]
    fn failures_carry_the_text_of_the_core() {
        let missing = import_inspect("/gibt/es/nicht.md".into(), None).expect_err("missing");
        assert!(matches!(missing, ImportFailure::Source { .. }));
        assert!(missing.to_string().contains("nicht lesbar"), "{missing}");
        let series = import_plan("/gibt/es/nicht".into(), Vec::new()).expect_err("series");
        assert!(matches!(series, ImportFailure::Series { .. }));
    }

    #[test]
    fn the_targets_come_from_the_core() {
        let found = import_targets();
        assert_eq!(found.max_sources, 20);
        assert_eq!(found.kinds.len(), 8);
        let figure = &found.kinds[0];
        assert_eq!(
            (figure.kind, figure.folder.as_str()),
            (EntryType::Figure, "figuren")
        );
        let keys: Vec<_> = figure.fields.iter().map(|f| f.key.as_str()).collect();
        assert!(keys.contains(&"aliase"), "{keys:?}");
        assert!(
            !keys.contains(&"name") && !keys.contains(&"stand"),
            "{keys:?}"
        );
        assert_eq!(figure.sections, ["Aussehen", "Stimme", "Eigenarten"]);
        assert!(
            found
                .kinds
                .iter()
                .all(|k| !k.sections.iter().any(|s| s == "Verlauf"))
        );
    }

    #[test]
    fn paragraphs_with_a_bold_start_go_both_ways() {
        let root = tempfile::tempdir().expect("dir");
        fs::write(root.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
        let series = root.path().to_string_lossy().into_owned();
        let file = root.path().join("figuren.md");
        fs::write(
            &file,
            "## Haupt\n\n### Merle\n\nText.\n\n## Nebenbei\n\n**Ada** (Katze) \u{b7} **Bo**\n",
        )
        .expect("md");
        let path = file.to_string_lossy().into_owned();
        let outline = import_inspect(path.clone(), Some(3)).expect("inspect");
        let ImportContent::Markdown { groups, .. } = &outline.content else {
            panic!("Markdown erwartet");
        };
        let counts: Vec<_> = groups.iter().map(|g| (g.entries, g.paragraphs)).collect();
        assert_eq!(counts, [(1, 0), (0, 2)]);
        let mut mapping = outline.suggestion;
        assert_eq!(mapping.paragraphs, [false, false]);
        mapping.paragraphs = vec![false, true];
        let preview = import_plan(series, vec![ImportSource { path, mapping }]).expect("plan");
        let names: Vec<_> = preview.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Merle", "Ada", "Bo"]);
        assert!(preview.entries[1].text.contains("stand: entwurf"));
    }

    #[test]
    fn a_heading_that_only_gathers_is_left_out_until_taken() {
        let root = tempfile::tempdir().expect("dir");
        fs::write(root.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
        let series = root.path().to_string_lossy().into_owned();
        let file = root.path().join("figuren.md");
        fs::write(
            &file,
            "## Figuren\n\n### Merle\n\nText.\n\n### Weitere\n\n**Ada** (Katze) \u{b7} **Bo**\n",
        )
        .expect("md");
        let path = file.to_string_lossy().into_owned();
        let outline = import_inspect(path.clone(), Some(3)).expect("inspect");
        let ImportContent::Markdown { groups, .. } = &outline.content else {
            panic!("Markdown erwartet");
        };
        let headings: Vec<_> = groups[0]
            .headings
            .iter()
            .map(|h| (h.line, h.title.as_str(), h.collection))
            .collect();
        assert_eq!(headings, [(3, "Merle", false), (7, "Weitere", true)]);
        let mut mapping = outline.suggestion;
        assert_eq!(mapping.left_out, [7]);
        let names = |mapping: super::ImportMapping| {
            let preview = import_plan(
                series.clone(),
                vec![ImportSource {
                    path: path.clone(),
                    mapping,
                }],
            )
            .expect("plan");
            preview
                .entries
                .iter()
                .map(|e| e.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(mapping.clone()), ["Merle"]);
        mapping.left_out.clear();
        assert_eq!(names(mapping), ["Merle", "Weitere"]);
    }

    #[test]
    fn paragraphs_with_a_label_go_both_ways() {
        let root = tempfile::tempdir().expect("dir");
        fs::write(root.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
        let series = root.path().to_string_lossy().into_owned();
        let file = root.path().join("lexikon.md");
        fs::write(
            &file,
            "## Lexikon\n\n### Nachträge\n\n**Hafenbuch:** Verzeichnis.\n",
        )
        .expect("md");
        let path = file.to_string_lossy().into_owned();
        let outline = import_inspect(path.clone(), Some(3)).expect("inspect");
        let ImportContent::Markdown { groups, .. } = &outline.content else {
            panic!("Markdown erwartet");
        };
        assert_eq!((groups[0].paragraphs, groups[0].labelled), (0, 1));
        let mut mapping = outline.suggestion;
        assert_eq!(mapping.labelled, [false]);
        mapping.labelled = vec![true];
        let preview = import_plan(series, vec![ImportSource { path, mapping }]).expect("plan");
        let names: Vec<_> = preview.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Hafenbuch"]);
    }

    #[test]
    fn open_links_come_with_their_place() {
        let root = tempfile::tempdir().expect("dir");
        fs::write(root.path().join("reihe.yml"), "titel: Probe\n").expect("reihe.yml");
        let series = root.path().to_string_lossy().into_owned();
        let file = root.path().join("figuren.md");
        fs::write(&file, "# Figuren\n\n### Ada - Katze\n\nKennt [[Nirgends]].\n\n### Bo\n\nFreund von [[Ada - Katze]].\n").expect("md");
        let path = file.to_string_lossy().into_owned();
        let mapping = import_inspect(path.clone(), None)
            .expect("inspect")
            .suggestion;
        let preview = import_plan(series, vec![ImportSource { path, mapping }]).expect("plan");
        assert_eq!(preview.open_links_total, 1);
        let link = &preview.open_links[0];
        assert_eq!(
            (
                link.file.as_str(),
                link.line,
                link.entry.as_str(),
                link.target.as_str(),
                link.ambiguous
            ),
            ("figuren.md", 5, "Ada", "Nirgends", false)
        );
        let bo = preview.entries.iter().find(|e| e.name == "Bo").expect("Bo");
        assert!(bo.text.contains("[[Ada]]"), "{}", bo.text);
    }
}
