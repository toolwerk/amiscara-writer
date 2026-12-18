//! The almanac of a series for the Mac app: the fixed forms of the eight kinds, every
//! entry with the values of its form, its relations and its appearances, and the file of
//! an entry open for changes from the form.
//!
//! The rules stay in `writer-model`: forms in `form`, reading in `entry`, wiki-links in
//! `wiki`, changes in `entry_edit` and `entry_file`. Here they are only put together.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use writer_model::{
    Entry, EntryFile, EntryFileError, EntryKind, FieldValue, LinkSource, Need, Resolution,
    SeriesFolder, ValueKind,
};

use crate::{SeriesError, SeriesMessage};

/// The kind of an entry, mirrors `writer_model::EntryKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EntryType {
    Figure,
    Place,
    Item,
    Group,
    Term,
    Event,
    Rule,
    Thread,
}

impl From<EntryKind> for EntryType {
    fn from(kind: EntryKind) -> Self {
        match kind {
            EntryKind::Figure => Self::Figure,
            EntryKind::Place => Self::Place,
            EntryKind::Item => Self::Item,
            EntryKind::Group => Self::Group,
            EntryKind::Term => Self::Term,
            EntryKind::Event => Self::Event,
            EntryKind::Rule => Self::Rule,
            EntryKind::Thread => Self::Thread,
        }
    }
}

impl From<EntryType> for EntryKind {
    fn from(kind: EntryType) -> Self {
        match kind {
            EntryType::Figure => Self::Figure,
            EntryType::Place => Self::Place,
            EntryType::Item => Self::Item,
            EntryType::Group => Self::Group,
            EntryType::Term => Self::Term,
            EntryType::Event => Self::Event,
            EntryType::Rule => Self::Rule,
            EntryType::Thread => Self::Thread,
        }
    }
}

/// The form of one kind, mirrors `writer_model::Form`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryForm {
    pub kind: EntryType,
    /// Folder of the kind under `almanach/`.
    pub folder: String,
    /// The fields in the order of the form.
    pub fields: Vec<EntryFormField>,
    /// Names of the sections `## Name` of the text, in the order of the form.
    pub sections: Vec<String>,
}

/// A field of a form, mirrors `writer_model::FormField`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryFormField {
    /// Key in the front matter.
    pub key: String,
    /// Label for the author, in German.
    pub label: String,
    pub value: FieldType,
    /// The values a field of the type `Choice` may have, else empty.
    pub choices: Vec<String>,
    pub need: FieldNeed,
}

/// The kind of value a field holds, mirrors `writer_model::ValueKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FieldType {
    Text,
    /// A date in the calendar of the series, kept as text.
    Date,
    /// The name of another entry.
    Reference,
    /// A list of texts.
    List,
    /// A list of names of other entries.
    References,
    /// One of `choices`.
    Choice,
    /// `true` or `false`.
    Flag,
}

/// Whether a field has to be filled, mirrors `writer_model::Need`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FieldNeed {
    Mandatory,
    /// A missing one is a gap.
    Recommended,
    Optional,
}

/// The forms of all kinds, in the order of `EntryKind::ALL`.
#[uniffi::export]
#[must_use]
pub fn entry_forms() -> Vec<EntryForm> {
    EntryKind::ALL
        .into_iter()
        .map(|kind| {
            let form = kind.form();
            EntryForm {
                kind: kind.into(),
                folder: kind.folder().to_owned(),
                fields: form
                    .fields
                    .iter()
                    .map(|field| {
                        let (value, choices) = match field.value {
                            ValueKind::Text => (FieldType::Text, &[][..]),
                            ValueKind::Date => (FieldType::Date, &[][..]),
                            ValueKind::Reference => (FieldType::Reference, &[][..]),
                            ValueKind::List => (FieldType::List, &[][..]),
                            ValueKind::References => (FieldType::References, &[][..]),
                            ValueKind::Choice(options) => (FieldType::Choice, options),
                            ValueKind::Flag => (FieldType::Flag, &[][..]),
                        };
                        EntryFormField {
                            key: field.key.to_owned(),
                            label: field.label.to_owned(),
                            value,
                            choices: choices.iter().map(|c| (*c).to_owned()).collect(),
                            need: match field.need {
                                Need::Mandatory => FieldNeed::Mandatory,
                                Need::Recommended => FieldNeed::Recommended,
                                Need::Optional => FieldNeed::Optional,
                            },
                        }
                    })
                    .collect(),
                sections: form.sections.iter().map(|s| (*s).to_owned()).collect(),
            }
        })
        .collect()
}

/// The value of a field, mirrors `writer_model::FieldValue`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FormValue {
    /// For fields with text, a date, a reference or a choice.
    Text { value: String },
    /// For lists of texts or references.
    List { items: Vec<String> },
    /// For `true` or `false`.
    Flag { value: bool },
    /// No value; set, it removes the field.
    Empty,
}

impl From<FieldValue> for FormValue {
    fn from(value: FieldValue) -> Self {
        match value {
            FieldValue::Text(value) => Self::Text { value },
            FieldValue::List(items) => Self::List { items },
            FieldValue::Flag(value) => Self::Flag { value },
            FieldValue::Empty => Self::Empty,
        }
    }
}

impl From<FormValue> for FieldValue {
    fn from(value: FormValue) -> Self {
        match value {
            FormValue::Text { value } => Self::Text(value),
            FormValue::List { items } => Self::List(items),
            FormValue::Flag { value } => Self::Flag(value),
            FormValue::Empty => Self::Empty,
        }
    }
}

/// What the form of an entry shows and changes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryContent {
    /// The value of every field of the form, in its order.
    pub values: Vec<EntryFieldValue>,
    /// The text under the front matter without the named sections.
    pub prose: String,
    /// The text of every section of the form, in its order; empty for a missing one.
    pub sections: Vec<EntrySectionText>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryFieldValue {
    pub key: String,
    pub value: FormValue,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntrySectionText {
    pub title: String,
    pub text: String,
    /// 1-based line in the file of the first line of `text`, for an empty `text` the line
    /// below the heading; `None` if the file has no such section.
    pub text_line: Option<u64>,
}

fn content(entry: &Entry) -> EntryContent {
    let form = entry.kind.form();
    EntryContent {
        values: form
            .fields
            .iter()
            .map(|field| EntryFieldValue {
                key: field.key.to_owned(),
                value: entry
                    .field_value(field.key)
                    .unwrap_or(FieldValue::Empty)
                    .into(),
            })
            .collect(),
        prose: entry.prose.clone(),
        sections: form
            .sections
            .iter()
            .map(|title| {
                let section = entry.sections.iter().find(|s| s.title == *title);
                EntrySectionText {
                    title: (*title).to_owned(),
                    text: section.map_or_else(String::new, |s| s.text.clone()),
                    text_line: section.map(|s| s.text_line as u64),
                }
            })
            .collect(),
    }
}

/// The entries of the almanac of a series.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Almanac {
    /// By kind in the order of the forms and within a kind in the order of the file names.
    pub entries: Vec<AlmanacEntry>,
    /// Every message about the folder as of this load, in the order of the core.
    pub messages: Vec<SeriesMessage>,
}

/// An entry of the almanac with what its form shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AlmanacEntry {
    pub kind: EntryType,
    /// File name without extension, unique within the kind.
    pub id: String,
    /// File name with extension as the folder spells it.
    pub file: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// `stand` as written in the file (`entwurf`, `importiert`, `fertig`).
    pub stage: Option<String>,
    pub category: Option<String>,
    pub module: Option<String>,
    /// `typ_pruefen`.
    pub check_kind: bool,
    /// Keys of the recommended fields without a value.
    pub gaps: Vec<String>,
    pub content: EntryContent,
    /// Outgoing ones first, each group in the order they were found.
    pub relations: Vec<EntryRelation>,
    /// In the order of the books and their chapters; a whole book before its chapters.
    pub appearances: Vec<EntryAppearance>,
}

/// From where a relation is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RelationDirection {
    /// The entry names the other one.
    Outgoing,
    /// The other entry names this one.
    Incoming,
}

/// Another entry this one names or is named by: in a field that holds the name of an
/// entry, or in a wiki-link of the text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryRelation {
    pub direction: RelationDirection,
    /// Label of the field that holds the name (of this entry if outgoing, of the other
    /// one if incoming); `None` for a wiki-link in the text.
    pub field: Option<String>,
    /// The other entry; `None` if a field names something that is no entry, or several.
    pub target: Option<EntryRef>,
    /// Name of the other entry, without one the name as written in the field.
    pub name: String,
}

/// Names an entry: its kind and its file name without extension.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EntryRef {
    pub kind: EntryType,
    pub id: String,
}

/// A book or chapter the entry appears in.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryAppearance {
    /// Folder under `baende/`.
    pub book: String,
    /// File name in `manuskript/`; `None` for a source that names the book as a whole.
    pub chapter: Option<String>,
    /// 1-based lines of the wiki-links to the entry in the chapter, in order.
    pub link_lines: Vec<u64>,
    /// Whether `quelle` of the entry names the place.
    pub source: bool,
}

/// Loads the series folder at `path` and returns its almanac. Writes nothing.
///
/// # Errors
///
/// As [`crate::load_series`].
#[uniffi::export]
pub fn load_almanac(path: String) -> Result<Almanac, SeriesError> {
    Ok(almanac(&writer_model::load_series(Path::new(&path))?))
}

type Key = (EntryKind, String);
/// Index of a book in the series and of a chapter in the book.
type Place = (usize, Option<usize>);
/// A relation already listed: whose, direction, field, the other entry and, without one,
/// the name as written.
type Seen = (
    Key,
    RelationDirection,
    Option<&'static str>,
    Option<Key>,
    String,
);

fn key(entry: &Entry) -> Key {
    (entry.kind, entry.id.clone())
}

fn almanac(folder: &SeriesFolder) -> Almanac {
    let names: HashMap<Key, &str> = folder
        .entries
        .iter()
        .map(|e| (key(e), e.name.as_str()))
        .collect();
    // What the name in a field leads to, worked out once per name.
    let mut resolved: HashMap<String, Option<Key>> = HashMap::new();
    let mut resolve = |target: &str| -> Option<Key> {
        resolved
            .entry(target.to_owned())
            .or_insert_with(|| match folder.resolve_link(target) {
                Resolution::Entry { kind, id } => Some((kind, id)),
                Resolution::Ambiguous(_) | Resolution::Missing => None,
            })
            .clone()
    };

    let mut relations: HashMap<Key, Vec<EntryRelation>> = HashMap::new();
    let mut incoming: HashMap<Key, Vec<EntryRelation>> = HashMap::new();
    let mut seen: HashSet<Seen> = HashSet::new();
    let mut relate = |from: &Key, field: Option<&'static str>, to: Option<Key>, written: &str| {
        if to.as_ref() == Some(from) {
            return;
        }
        let name = |k: &Key| {
            names
                .get(k)
                .map_or_else(|| k.1.clone(), |n| (*n).to_owned())
        };
        let entry_ref = |k: &Key| EntryRef {
            kind: k.0.into(),
            id: k.1.clone(),
        };
        let shown = to.as_ref().map_or_else(|| written.to_owned(), name);
        if seen.insert((
            from.clone(),
            RelationDirection::Outgoing,
            field,
            to.clone(),
            shown.clone(),
        )) {
            relations
                .entry(from.clone())
                .or_default()
                .push(EntryRelation {
                    direction: RelationDirection::Outgoing,
                    field: field.map(str::to_owned),
                    target: to.as_ref().map(entry_ref),
                    name: shown,
                });
        }
        if let Some(to) = to
            && seen.insert((
                to.clone(),
                RelationDirection::Incoming,
                field,
                Some(from.clone()),
                String::new(),
            ))
        {
            incoming.entry(to).or_default().push(EntryRelation {
                direction: RelationDirection::Incoming,
                field: field.map(str::to_owned),
                target: Some(entry_ref(from)),
                name: name(from),
            });
        }
    };

    for entry in &folder.entries {
        let from = key(entry);
        for field in entry.kind.form().fields {
            if !matches!(field.value, ValueKind::Reference | ValueKind::References) {
                continue;
            }
            let written = match entry.field_value(field.key) {
                Some(FieldValue::Text(text)) => vec![text],
                Some(FieldValue::List(items)) => items,
                _ => Vec::new(),
            };
            for written in written {
                let written = written.trim();
                if !written.is_empty() {
                    relate(&from, Some(field.label), resolve(written), written);
                }
            }
        }
    }

    let mut appearances: HashMap<Key, BTreeMap<Place, EntryAppearance>> = HashMap::new();
    // Where a book and a chapter stand in the series, looked up once.
    let mut places: HashMap<(&str, Option<&str>), Place> = HashMap::new();
    for (b, book) in folder.books.iter().enumerate() {
        places.entry((&book.folder, None)).or_insert((b, None));
        for (c, chapter) in book.chapters.iter().enumerate() {
            places
                .entry((&book.folder, Some(&chapter.file)))
                .or_insert((b, Some(c)));
        }
    }
    let place = |book: &str, chapter: Option<&str>| places.get(&(book, chapter)).copied();
    let appearance = |book: &str, chapter: Option<&str>| EntryAppearance {
        book: book.to_owned(),
        chapter: chapter.map(str::to_owned),
        link_lines: Vec::new(),
        source: false,
    };

    for link in &folder.links {
        let Resolution::Entry { kind, id } = &link.resolved else {
            continue;
        };
        let to = (*kind, id.clone());
        match &link.from {
            LinkSource::Entry { kind, id } => {
                relate(&(*kind, id.clone()), None, Some(to), &link.target);
            }
            LinkSource::Chapter { book, file } => {
                if let Some(at) = place(book, Some(file)) {
                    appearances
                        .entry(to)
                        .or_default()
                        .entry(at)
                        .or_insert_with(|| appearance(book, Some(file)))
                        .link_lines
                        .push(link.line as u64);
                }
            }
        }
    }
    let sources: Vec<(&Entry, &str)> = folder
        .entries
        .iter()
        .flat_map(|entry| entry.sources.iter().map(move |s| (entry, s.as_str())))
        .collect();
    let found = folder.sources(sources.iter().map(|(_, source)| *source));
    for ((entry, _), found) in sources.iter().zip(found) {
        let Some(found) = found else {
            continue;
        };
        if let Some(at) = place(&found.book, found.chapter.as_deref()) {
            appearances
                .entry(key(entry))
                .or_default()
                .entry(at)
                .or_insert_with(|| appearance(&found.book, found.chapter.as_deref()))
                .source = true;
        }
    }

    let entries = folder
        .entries
        .iter()
        .map(|entry| {
            let k = key(entry);
            let content = content(entry);
            let gaps = entry.gaps.iter().map(|key| (*key).to_owned()).collect();
            let mut related = relations.remove(&k).unwrap_or_default();
            related.extend(incoming.remove(&k).unwrap_or_default());
            AlmanacEntry {
                kind: entry.kind.into(),
                id: entry.id.clone(),
                file: entry.file.clone(),
                name: entry.name.clone(),
                aliases: entry.aliases.clone(),
                stage: entry.stage.map(|s| s.name().to_owned()),
                category: entry.category.clone(),
                module: entry.module.clone(),
                check_kind: entry.check_kind,
                gaps,
                content,
                relations: related,
                appearances: appearances
                    .remove(&k)
                    .map(|found| found.into_values().collect())
                    .unwrap_or_default(),
            }
        })
        .collect();
    Almanac {
        entries,
        messages: folder.messages.iter().map(SeriesMessage::from).collect(),
    }
}

/// Why the file of an entry was not created, read or changed, mirrors
/// `writer_model::EntryFileError`.
///
/// Flat: in Swift every case carries `message`, the German text of the core.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum EntryFailure {
    /// The name gives no file name.
    InvalidName,
    /// `almanach/` or the folder of the kind is written in another case or is a link.
    UnusualFolder {
        path: String,
    },
    /// An entry of the kind has this file name already; nothing was written.
    Exists {
        path: String,
    },
    /// The file is larger than the core reads.
    TooLarge,
    /// The file was changed or removed from outside since it was read; nothing was
    /// written.
    ChangedOnDisk,
    /// The core refused the change, e.g. a value that does not fit the field; nothing
    /// was written. `reason` is its whole text.
    Refused {
        reason: String,
    },
    Read {
        reason: String,
    },
    Write {
        reason: String,
    },
}

impl std::fmt::Display for EntryFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let core = match self {
            Self::InvalidName => EntryFileError::InvalidName,
            Self::UnusualFolder { path } => EntryFileError::UnusualFolder(PathBuf::from(path)),
            Self::Exists { path } => EntryFileError::Exists(PathBuf::from(path)),
            Self::TooLarge => EntryFileError::TooLarge,
            Self::ChangedOnDisk => EntryFileError::ChangedOnDisk,
            Self::Refused { reason } => return f.write_str(reason),
            Self::Read { reason } => EntryFileError::Read(reason.clone()),
            Self::Write { reason } => EntryFileError::Write(reason.clone()),
        };
        core.fmt(f)
    }
}

impl std::error::Error for EntryFailure {}

impl From<EntryFileError> for EntryFailure {
    fn from(err: EntryFileError) -> Self {
        match err {
            EntryFileError::InvalidName => Self::InvalidName,
            EntryFileError::UnusualFolder(path) => Self::UnusualFolder {
                path: path.to_string_lossy().into_owned(),
            },
            EntryFileError::Exists(path) => Self::Exists {
                path: path.to_string_lossy().into_owned(),
            },
            EntryFileError::TooLarge => Self::TooLarge,
            EntryFileError::ChangedOnDisk => Self::ChangedOnDisk,
            EntryFileError::Edit(edit) => Self::Refused {
                reason: edit.to_string(),
            },
            EntryFileError::Read(reason) => Self::Read { reason },
            EntryFileError::Write(reason) => Self::Write { reason },
        }
    }
}

/// The file of an entry, open for the changes of its form. Every change is saved at
/// once and never over a change from outside.
#[derive(uniffi::Object)]
pub struct EntryDocument {
    file: EntryFile,
}

#[uniffi::export]
impl EntryDocument {
    /// Opens the file `file` (name with extension, as the almanac gives it) of an entry
    /// of `kind` in the series folder `series_path`.
    ///
    /// # Errors
    ///
    /// `Read` if `file` is no plain name of a Markdown file, if `almanach/`, the folder of
    /// the kind or the file is a link, or if the file cannot be read as text; `TooLarge`
    /// above the size the core reads.
    #[uniffi::constructor]
    pub fn open(
        series_path: String,
        kind: EntryType,
        file: String,
    ) -> Result<Arc<Self>, EntryFailure> {
        let name = Path::new(&file);
        let plain = name.file_name().is_some_and(|n| n == name.as_os_str())
            && !file.contains(['/', '\\', '\0'])
            && name
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if !plain {
            return Err(EntryFailure::Read {
                reason: "Der Dateiname des Eintrags ist kein schlichter Name einer Markdown-Datei."
                    .into(),
            });
        }
        let kind = EntryKind::from(kind);
        // The series loader passes over links, so no entry is changed through one.
        let mut folder = Path::new(&series_path).to_path_buf();
        for part in [writer_model::ALMANAC, kind.folder()] {
            folder.push(part);
            let real = std::fs::symlink_metadata(&folder).is_ok_and(|m| m.file_type().is_dir());
            if !real {
                return Err(EntryFailure::Read {
                    reason: format!(
                        "Der Ordner `{}` fehlt oder ist eine Verknüpfung, Writer ändert dort nichts.",
                        folder.display()
                    ),
                });
            }
        }
        let path = folder.join(name);
        Ok(Arc::new(Self {
            file: EntryFile::open(&path, kind)?,
        }))
    }

    /// Creates the entry `name` of `kind` as a draft in the series folder `series_path`,
    /// with the fields `name` and `stand: entwurf`. Never overwrites a file.
    ///
    /// # Errors
    ///
    /// `InvalidName`, `Exists`, `UnusualFolder`, `Read` or `Write`; nothing stays behind
    /// then.
    #[uniffi::constructor]
    pub fn create(
        series_path: String,
        kind: EntryType,
        name: String,
    ) -> Result<Arc<Self>, EntryFailure> {
        Ok(Arc::new(Self {
            file: EntryFile::create(Path::new(&series_path), kind.into(), &name)?,
        }))
    }

    /// File name with extension.
    #[must_use]
    pub fn file(&self) -> String {
        self.file
            .path()
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// File name without extension, the id of the entry.
    #[must_use]
    pub fn id(&self) -> String {
        self.file
            .path()
            .file_stem()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// What the form shows, from the text as last read or saved; `None` if that text is
    /// no readable entry (e.g. without a name).
    #[must_use]
    pub fn content(&self) -> Option<EntryContent> {
        self.file.entry().value.as_ref().map(content)
    }

    /// Sets the field `key` and saves; `Empty`, an empty text or an empty list removes
    /// the field. Everything else in the file stays as it is.
    ///
    /// # Errors
    ///
    /// `Refused` if the core does not make the change, `ChangedOnDisk` if the file
    /// changed since it was read, `Write` if saving fails. Nothing is written then.
    pub fn set_field(&self, key: String, value: FormValue) -> Result<(), EntryFailure> {
        Ok(self.file.set_field(&key, value.into())?)
    }

    /// Sets the text outside the named sections and saves; an empty one removes it.
    ///
    /// # Errors
    ///
    /// As `set_field`.
    pub fn set_prose(&self, prose: String) -> Result<(), EntryFailure> {
        Ok(self.file.set_prose(&prose)?)
    }

    /// Sets the section `title` of the form and saves; an empty text removes the section
    /// with its heading.
    ///
    /// # Errors
    ///
    /// As `set_field`.
    pub fn set_section(&self, title: String, text: String) -> Result<(), EntryFailure> {
        Ok(self.file.set_section(&title, &text)?)
    }
}

/// Whether a line of the history holds from a date on or at one date, mirrors
/// `writer_model::HistoryKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EntryHistoryKind {
    /// `ab`
    From,
    /// `am`
    At,
}

/// The parts of a line of the history as written, mirrors `writer_model::HistoryParts`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EntryHistoryParts {
    pub kind: EntryHistoryKind,
    /// The date behind `ab` or `am`.
    pub start: String,
    /// The date behind `bis`.
    pub end: Option<String>,
    pub statement: String,
    pub value: String,
    pub source: Option<String>,
}

/// A list line of the section `Verlauf` as a row of the table in the form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EntryHistoryRow {
    /// 0-based line in the text of the section.
    pub index: u64,
    /// The parts, `nil` if the line cannot be split into them.
    pub parts: Option<EntryHistoryParts>,
    /// The line behind its list marker.
    pub text: String,
    /// Why the parts cannot be told apart, in German; `nil` with parts.
    pub reason: Option<String>,
}

/// Why a line of the history was not written: the German text of the core.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum HistoryLineFailure {
    Refused { message: String },
}

impl std::fmt::Display for HistoryLineFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { message } => f.write_str(message),
        }
    }
}

impl From<writer_model::HistoryKind> for EntryHistoryKind {
    fn from(kind: writer_model::HistoryKind) -> Self {
        match kind {
            writer_model::HistoryKind::From => Self::From,
            writer_model::HistoryKind::At => Self::At,
        }
    }
}

impl From<EntryHistoryKind> for writer_model::HistoryKind {
    fn from(kind: EntryHistoryKind) -> Self {
        match kind {
            EntryHistoryKind::From => Self::From,
            EntryHistoryKind::At => Self::At,
        }
    }
}

/// The rows of the history whose section text is `text`: every list line outside
/// comments and code blocks, see `writer_model::history_rows`. Dates are not read.
#[uniffi::export]
#[must_use]
pub fn history_rows(text: String) -> Vec<EntryHistoryRow> {
    writer_model::history_rows(&text)
        .into_iter()
        .map(|row| {
            let index = row.index as u64;
            match row.content {
                writer_model::HistoryRowContent::Parts(parts) => EntryHistoryRow {
                    index,
                    parts: Some(EntryHistoryParts {
                        kind: parts.kind.into(),
                        start: parts.start,
                        end: parts.end,
                        statement: parts.statement,
                        value: parts.value,
                        source: parts.source,
                    }),
                    text: row.text,
                    reason: None,
                },
                writer_model::HistoryRowContent::Unreadable { reason } => EntryHistoryRow {
                    index,
                    parts: None,
                    text: row.text,
                    reason: Some(reason),
                },
            }
        })
        .collect()
}

/// The line of the history with list marker that holds `parts`, see
/// `writer_model::history_line`.
///
/// # Errors
///
/// [`HistoryLineFailure::Refused`] with the German reason if the line would not read
/// back as `parts`, e.g. an empty value or a `|` in a part.
#[uniffi::export]
pub fn history_line(parts: EntryHistoryParts) -> Result<String, HistoryLineFailure> {
    writer_model::history_line(&writer_model::HistoryParts {
        kind: parts.kind.into(),
        start: parts.start,
        end: parts.end,
        statement: parts.statement,
        value: parts.value,
        source: parts.source,
    })
    .map_err(|message| HistoryLineFailure::Refused { message })
}
