//! Loading a whole series folder: `reihe.yml`, the books with their chapters and the
//! entries of the almanac.
//!
//! This is the only module that reads files. It writes nothing, follows no link inside the
//! folder, reads no file above [`MAX_YAML_BYTES`] (`.yml`) or [`MAX_MARKDOWN_BYTES`]
//! (`.md`) and no more than [`MAX_SERIES_BYTES`] in all. The layout is described for
//! authors in `docs/format.md`.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use writer_core::{OpenRefusal, open_below};

use crate::book::{Book, StoryTime, read_book};
use crate::calendar::{Anchors, Calendar, DateError, DateSpan, read_calendar};
use crate::chapter::{Chapter, read_chapter};
use crate::diagnostic::{
    Diagnostic, MAX_MESSAGES, OMITTED, Severity, is_omitted, push, write_located,
};
use crate::entry::{Entry, EntryDetails, EntryKind, read_entry};
use crate::event::{BookIndex, Named, SeriesEvent, SourcePlace, event_dates, names_book};
use crate::history::{HISTORY_SECTION, HistoryLine, StateLine, read_history, state_at};
use crate::scene::{SCENE_DATE, SCENE_END, Scene, read_scenes};
use crate::series::{Series, read_series};
use crate::stats::manuscript_words;
use crate::story::story_date;
use crate::wiki::{LinkSource, Resolution, Resolver, WikiLink, links_in, resolve};
use crate::yaml::{MAX_YAML_BYTES, shown};

/// Larger Markdown files are not read.
pub const MAX_MARKDOWN_BYTES: u64 = 4 * 1024 * 1024;

/// All files of a series together; files beyond are not read. Far above a series of eight
/// books with a large almanac, which needs a few dozen MB.
pub const MAX_SERIES_BYTES: u64 = 256 * 1024 * 1024;

// Ten times eight books of 2 MB and an almanac of 4 MB.
const _: () = assert!(MAX_SERIES_BYTES >= 10 * (8 * 2 + 4) * 1024 * 1024);

/// File of the series in the series folder.
pub const SERIES_FILE: &str = "reihe.yml";
/// File of a book in its folder.
pub const BOOK_FILE: &str = "band.yml";
/// Folder of the almanac in the series folder.
pub const ALMANAC: &str = "almanach";
/// Folder of the books in the series folder.
pub const BOOKS: &str = "baende";
/// Folder of the chapters in a book folder.
pub const MANUSCRIPT: &str = "manuskript";
/// Folder under `almanach/` for the calendar. It holds no entries; the calendar is read
/// from the path that `kalender` in `reihe.yml` names.
const CALENDAR: &str = "zeit";

const LINK: &str = "Verknüpfung, Writer folgt ihr nicht.";
const NOT_PLAIN_FILE: &str = "Keine gewöhnliche Datei, Writer liest sie nicht.";
const SECOND_NAME: &str = "Zweiter Name einer Datei (harte Verknüpfung), Writer liest sie nicht.";
const NOT_UTF8: &str = "Die Datei ist kein gültiges UTF-8, Writer liest sie nicht.";
const CALENDAR_MISSING: &str = "Die Kalenderdatei fehlt, Writer rechnet ohne Kalender.";
const SUBFOLDER: &str = "Unterordner, sein Inhalt wird nicht geladen.";

/// Everything read from a series folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesFolder {
    /// The folder as given to [`load_series`].
    pub root: PathBuf,
    /// `reihe.yml`; `None` if it has errors that keep it from loading.
    pub series: Option<Series>,
    /// The calendar of the series: the file `kalender` in `reihe.yml` names, without it
    /// the Gregorian one. `None` if `reihe.yml` cannot be loaded or the named calendar is
    /// missing or has errors; then Writer computes no dates.
    pub calendar: Option<Calendar>,
    /// The books under `baende/`, in the order of their folder names.
    pub books: Vec<BookFolder>,
    /// The entries of the almanac, by kind in the order of [`EntryKind::ALL`] and within a
    /// kind in the order of the file names.
    pub entries: Vec<Entry>,
    /// The wiki-links in the chapters and the loaded entries with what they lead to:
    /// chapters in the order of [`SeriesFolder::books`], then entries in the order of
    /// [`SeriesFolder::entries`], within a file in the order of the text.
    pub links: Vec<WikiLink>,
    /// Every message about the folder, by path and line; the hint that further messages
    /// about a file are left out comes last for that file.
    pub messages: Vec<Message>,
}

/// A folder under `baende/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookFolder {
    /// Name of the folder under `baende/`.
    pub folder: String,
    /// `band.yml`; `None` if it is missing or cannot be loaded.
    pub book: Option<Book>,
    /// The Markdown files in `manuskript/`, in the order of their names.
    pub chapters: Vec<ChapterFile>,
}

impl BookFolder {
    /// The words of the manuscript text of all its chapters.
    #[must_use]
    pub fn words(&self) -> u64 {
        self.chapters.iter().map(|chapter| chapter.words).sum()
    }
}

/// A Markdown file in `manuskript/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterFile {
    /// File name with extension.
    pub file: String,
    /// The front matter; empty if the file was not read.
    pub chapter: Chapter,
    /// The scenes of the text ([`read_scenes`]); empty if the file was not read. Their
    /// positions count a byte order mark at the start like every [`writer_markdown::Pos`].
    pub scenes: Vec<Scene>,
    /// Whether the file begins with a byte order mark; `false` if it was not read.
    pub byte_order_mark: bool,
    /// The words of its manuscript text ([`manuscript_words`]); 0 if the file was not read.
    pub words: u64,
}

/// A message about a file or folder of the series, in German for the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Relative to the series folder.
    pub path: PathBuf,
    pub severity: Severity,
    /// 1-based line in the file; `None` if the message is about the file as a whole.
    pub line: Option<usize>,
    /// 1-based column in characters, if the message points at a value or key.
    pub column: Option<usize>,
    /// Path of the field, for example `typografie.anfuehrungszeichen`.
    pub field: Option<String>,
    pub message: String,
}

/// `path: Zeile 3, Feld `titel`: text`, without a line `path: text`.
impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", printable_path(&self.path))?;
        match self.line {
            Some(line) => write_located(f, line, self.field.as_deref(), &self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// `path` as shown in a message, with `/` between its parts. A file name must not break
/// the line or change the direction of the text.
pub(crate) fn printable_path(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    crate::one_line(&parts.join("/"))
}

/// Why a folder cannot be loaded as a series at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// There is no folder at the path.
    NotAFolder,
    /// The folder has no `reihe.yml`.
    NoSeriesFile,
    /// The folder cannot be read; holds the reason.
    Read(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::NotAFolder => f.write_str("Unter diesem Pfad liegt kein Ordner."),
            LoadError::NoSeriesFile => {
                f.write_str("Kein Reihenordner: Die Datei `reihe.yml` fehlt.")
            }
            LoadError::Read(reason) => {
                write!(f, "Der Reihenordner ist nicht lesbar: {reason}.")
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// Loads the series folder `root`. Writes nothing.
///
/// Problems inside the folder are [`SeriesFolder::messages`]; whatever can be loaded is
/// loaded. `root` itself may be a link, links inside the folder are not followed.
///
/// # Errors
///
/// If `root` is not a folder, cannot be read or has no `reihe.yml`.
pub fn load_series(root: &Path) -> Result<SeriesFolder, LoadError> {
    load_within(root, MAX_SERIES_BYTES)
}

/// [`load_series`], reading no more than `budget` bytes in all.
fn load_within(root: &Path, budget: u64) -> Result<SeriesFolder, LoadError> {
    match fs::metadata(root) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(LoadError::NotAFolder),
        Err(e) if is_missing(&e) => return Err(LoadError::NotAFolder),
        Err(e) => return Err(LoadError::Read(reason(&e))),
    }
    fs::read_dir(root).map_err(|e| LoadError::Read(reason(&e)))?;
    let series_kind = match probe(&root.join(SERIES_FILE)) {
        Ok(None | Some(Kind::Folder)) => return Err(LoadError::NoSeriesFile),
        Ok(Some(kind)) => kind,
        Err(e) => return Err(LoadError::Read(reason(&e))),
    };

    let mut loader = Loader {
        root,
        messages: Vec::new(),
        budget,
        chapter_links: Vec::new(),
        entry_links: Vec::new(),
    };
    let series = loader.series(series_kind);
    let calendar = series.as_ref().and_then(|s| loader.calendar(s));
    let books = loader.books();
    let anchors = anchors(&books);
    let entries = loader.entries(&books, calendar.as_ref().map(|c| (c, &anchors)));
    let mut folder = SeriesFolder {
        root: root.to_owned(),
        series,
        calendar,
        books,
        entries,
        links: Vec::new(),
        messages: Vec::new(),
    };
    folder.links = loader.links(&folder.entries);
    loader.story_times(&folder);
    let mut messages = loader.messages;
    // Stable: messages about the same line keep the order of the reader.
    messages.sort_by(|a, b| {
        let place = |m: &Message| (is_omitted(&m.message), m.line);
        a.path.cmp(&b.path).then_with(|| place(a).cmp(&place(b)))
    });
    folder.messages = messages;
    Ok(folder)
}

impl SeriesFolder {
    /// Reads `text` as a date in the calendar of the series; `Band <n>` and
    /// `Ende Band <n>` refer to the story time in the `band.yml` with `band: <n>`.
    ///
    /// # Errors
    ///
    /// If the series has no readable calendar or the date cannot be read.
    pub fn date(&self, text: &str) -> Result<DateSpan, DateError> {
        self.date_with(text, &self.anchors())
    }

    /// [`SeriesFolder::date`] with the anchors of [`SeriesFolder::anchors`] worked out
    /// once, for a caller that reads many dates.
    ///
    /// # Errors
    ///
    /// If the series has no readable calendar or the date cannot be read.
    pub fn date_with(&self, text: &str, anchors: &Anchors) -> Result<DateSpan, DateError> {
        self.readable_calendar()?.parse_date(text, anchors)
    }

    /// The readable lines of the history of `entry`, empty without a section `Verlauf`.
    /// Messages about the lines are left out; loading the series reports them.
    ///
    /// # Errors
    ///
    /// If the series has no readable calendar.
    pub fn history(&self, entry: &Entry) -> Result<Vec<HistoryLine>, DateError> {
        self.history_with(entry, &self.anchors())
    }

    /// [`SeriesFolder::history`] with the anchors of [`SeriesFolder::anchors`] worked out
    /// once, for a caller that reads many entries.
    ///
    /// # Errors
    ///
    /// If the series has no readable calendar.
    pub fn history_with(
        &self,
        entry: &Entry,
        anchors: &Anchors,
    ) -> Result<Vec<HistoryLine>, DateError> {
        let calendar = self.readable_calendar()?;
        let section = entry.sections.iter().find(|s| s.title == HISTORY_SECTION);
        Ok(section
            .and_then(|s| read_history(s, calendar, anchors).value)
            .unwrap_or_default())
    }

    /// What holds for `entry` at the date `date`, after its history; see [`state_at`].
    /// For `Band <n>` that is the start of the story time of the book.
    ///
    /// # Errors
    ///
    /// If the series has no readable calendar or the date cannot be read.
    pub fn state(&self, entry: &Entry, date: &str) -> Result<Vec<StateLine>, DateError> {
        let on = self.date(date)?;
        Ok(state_at(&self.history(entry)?, &on))
    }

    /// The events of the almanac in the order of [`SeriesFolder::entries`]; empty if there
    /// are none. Without a readable calendar they have no dates. Messages about the fields
    /// are left out; loading the series reports them.
    #[must_use]
    pub fn events(&self) -> Vec<SeriesEvent> {
        let anchors = self.anchors();
        let books = BookIndex::new(&self.books);
        // Most events name the same few entries; each name is resolved once.
        let resolver = self.resolver();
        let mut known: HashMap<String, Resolution> = HashMap::new();
        let mut named = |text: &String| {
            let text = text.trim();
            (!text.is_empty()).then(|| Named {
                text: text.to_owned(),
                resolved: known
                    .entry(text.to_owned())
                    .or_insert_with(|| resolver.resolve(text))
                    .clone(),
            })
        };
        self.entries
            .iter()
            .filter_map(|entry| {
                let EntryDetails::Event(event) = &entry.details else {
                    return None;
                };
                let (date, end) = match &self.calendar {
                    Some(calendar) => {
                        let (date, end, _) = event_dates(event, calendar, &anchors);
                        (date, end)
                    }
                    None => (None, None),
                };
                Some(SeriesEvent {
                    id: entry.id.clone(),
                    path: entry.path(),
                    name: entry.name.clone(),
                    date,
                    end,
                    place: event.place.as_ref().and_then(&mut named),
                    participants: event.participants.iter().filter_map(&mut named).collect(),
                    sources: entry
                        .sources
                        .iter()
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(|s| (s.to_owned(), books.place(s)))
                        .collect(),
                })
            })
            .collect()
    }

    /// The book or chapter that the source `text` of an entry of any kind names, such as
    /// `Band 2, Kapitel 1` or `Band 1, Prolog`; `None` for free text and for a book or
    /// chapter the series does not have.
    #[must_use]
    pub fn source(&self, text: &str) -> Option<SourcePlace> {
        BookIndex::new(&self.books).place(text)
    }

    /// [`SeriesFolder::source`] for every text of `texts`, in their order, with the books
    /// looked through once for all of them.
    #[must_use]
    pub fn sources<'t>(
        &self,
        texts: impl IntoIterator<Item = &'t str>,
    ) -> Vec<Option<SourcePlace>> {
        let books = BookIndex::new(&self.books);
        texts.into_iter().map(|text| books.place(text)).collect()
    }

    fn readable_calendar(&self) -> Result<&Calendar, DateError> {
        self.calendar.as_ref().ok_or_else(|| {
            DateError(
                "Die Reihe hat keinen lesbaren Kalender, Writer rechnet ohne Kalender.".to_owned(),
            )
        })
    }

    /// The story times of the books that have a `band`, which `Band <n>` and
    /// `Ende Band <n>` in a date refer to.
    #[must_use]
    pub fn anchors(&self) -> Anchors {
        anchors(&self.books)
    }

    /// The links in [`SeriesFolder::links`] that lead to `entry`, in their order, without
    /// those in `entry` itself; empty if none does. An ambiguous link counts for none.
    #[must_use]
    pub fn backlinks(&self, entry: &Entry) -> Vec<&WikiLink> {
        self.links
            .iter()
            .filter(|link| {
                matches!(&link.resolved, Resolution::Entry { kind, id }
                    if *kind == entry.kind && *id == entry.id)
            })
            .filter(|link| {
                !matches!(&link.from, LinkSource::Entry { kind, id }
                    if *kind == entry.kind && *id == entry.id)
            })
            .collect()
    }

    /// The entries of the series by id, name and alias, to resolve many links or names
    /// with one pass over the entries.
    #[must_use]
    pub fn resolver(&self) -> Resolver<'_> {
        Resolver::new(&self.entries)
    }

    /// What a wiki-link to `target` leads to among the entries of the series; see
    /// [`resolve`]. For more than one link use [`SeriesFolder::resolver`].
    #[must_use]
    pub fn resolve_link(&self, target: &str) -> Resolution {
        resolve(&self.entries, target)
    }
}

/// The story times of the books that have a `band`.
fn anchors(books: &[BookFolder]) -> Anchors {
    Anchors::new(books.iter().filter_map(|b| {
        let book = b.book.as_ref()?;
        Some((book.number.clone()?, book.story_time.clone()))
    }))
}

/// What lies at a path, without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Folder,
    Link,
    /// A pipe, socket or device.
    Other,
}

impl Kind {
    fn of(t: fs::FileType) -> Kind {
        if t.is_symlink() {
            Kind::Link
        } else if t.is_dir() {
            Kind::Folder
        } else if t.is_file() {
            Kind::File
        } else {
            Kind::Other
        }
    }
}

/// What lies at `path`; `None` if nothing does.
fn probe(path: &Path) -> io::Result<Option<Kind>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(Kind::of(meta.file_type()))),
        Err(e) if is_missing(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A name in a folder that does not start with a dot.
struct Child {
    name: String,
    kind: Kind,
}

impl Child {
    /// The name without extension, if the extension is `md` in any case.
    fn markdown_stem(&self) -> Option<&str> {
        let (stem, extension) = self.name.rsplit_once('.')?;
        extension.eq_ignore_ascii_case("md").then_some(stem)
    }
}

/// A file read while loading whose wiki-links are resolved once all entries are loaded.
struct FileLinks {
    /// Relative to the series folder.
    path: PathBuf,
    from: LinkSource,
    /// Line and name of each link.
    found: Vec<(usize, String)>,
    /// The messages about the file so far; the hints about its links are added to them,
    /// so that the file keeps to [`crate::diagnostic::MAX_MESSAGES`].
    diagnostics: Vec<Diagnostic>,
    /// The fields of an event that name an entry, each with its field.
    named: Vec<(&'static str, String)>,
    /// Hints about fields of an event, which have no line: field and reason. Together with
    /// `diagnostics` they keep to [`crate::diagnostic::MAX_MESSAGES`].
    notes: Vec<(&'static str, String)>,
}

/// Markers sync services put into the name of a conflict copy, compared without case.
const CONFLICT_MARKERS: [&str; 2] = [" (conflicted copy", " (konflikt"];

/// The name of the original if `name` is the conflict copy of a sync service, e.g.
/// `03-markt (conflicted copy 2026-12-07 101500).md` gives `03-markt.md`.
fn conflict_copy_of(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    // The markers are ASCII, so a match starts on a char boundary.
    let start = (0..bytes.len()).find(|&i| {
        CONFLICT_MARKERS.iter().any(|marker| {
            bytes
                .get(i..i + marker.len())
                .is_some_and(|part| part.eq_ignore_ascii_case(marker.as_bytes()))
        })
    })?;
    let stem = name.get(..start)?;
    let (_, extension) = name.rsplit_once('.')?;
    Some(format!("{stem}.{extension}"))
}

struct Loader<'a> {
    root: &'a Path,
    messages: Vec<Message>,
    /// Bytes that may still be read.
    budget: u64,
    /// The wiki-links of the chapters read, in the order of books and files.
    chapter_links: Vec<FileLinks>,
    /// The wiki-links of the entries loaded, in the order of the entries.
    entry_links: Vec<FileLinks>,
}

impl Loader<'_> {
    fn report(&mut self, severity: Severity, path: &Path, message: impl Into<String>) {
        self.messages.push(Message {
            path: path.to_owned(),
            severity,
            line: None,
            column: None,
            field: None,
            message: message.into(),
        });
    }

    fn error(&mut self, path: &Path, message: impl Into<String>) {
        self.report(Severity::Error, path, message);
    }

    fn hint(&mut self, path: &Path, message: impl Into<String>) {
        self.report(Severity::Hint, path, message);
    }

    fn diagnostics(&mut self, path: &Path, diagnostics: Vec<Diagnostic>) {
        self.messages
            .extend(diagnostics.into_iter().map(|d| Message {
                path: path.to_owned(),
                severity: d.severity,
                line: Some(d.line),
                column: d.column,
                field: d.field,
                message: d.message,
            }));
    }

    fn not_readable(&mut self, path: &Path, e: &io::Error) {
        self.error(path, format!("Nicht lesbar: {}.", reason(e)));
    }

    /// Whether `path` is a folder to read; a link is a hint, anything else counts as
    /// missing.
    fn folder(&mut self, path: &Path) -> bool {
        match probe(&self.root.join(path)) {
            Ok(Some(Kind::Folder)) => return true,
            Ok(Some(Kind::Link)) => self.hint(path, LINK),
            Ok(_) => {}
            Err(e) => self.not_readable(path, &e),
        }
        false
    }

    /// The names in the folder `path` that do not start with a dot, in the order of
    /// [`natural`].
    fn children(&mut self, path: &Path) -> Vec<Child> {
        let mut children = Vec::new();
        let listing = match fs::read_dir(self.root.join(path)) {
            Ok(listing) => listing,
            Err(e) => {
                self.unreadable_folder(path, &e);
                return children;
            }
        };
        for item in listing {
            let item = match item {
                Ok(item) => item,
                Err(e) => {
                    self.unreadable_folder(path, &e);
                    continue;
                }
            };
            let name = item.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let child = path.join(&name);
            let kind = match item.file_type() {
                Ok(t) => Kind::of(t),
                Err(e) => {
                    self.not_readable(&child, &e);
                    continue;
                }
            };
            match name.into_string() {
                Ok(name) => children.push(Child { name, kind }),
                // Other files are passed over whatever their name is.
                Err(_) if kind == Kind::File && !is_markdown(&child) => {}
                Err(_) => self.hint(
                    &child,
                    "Der Name ist kein gültiges UTF-8, wird nicht geladen.",
                ),
            }
        }
        children.sort_by(|a, b| natural(&a.name, &b.name));
        children
    }

    fn unreadable_folder(&mut self, path: &Path, e: &io::Error) {
        self.error(path, format!("Der Ordner ist nicht lesbar: {}.", reason(e)));
    }

    /// The text of the file at `path`; `None` and an error if it is not read. What is read
    /// counts against the budget.
    fn text(&mut self, path: &Path, kind: Kind, limit: u64) -> Option<String> {
        // Opening a pipe would wait for someone to write into it.
        if kind != Kind::File {
            self.error(path, NOT_PLAIN_FILE);
            return None;
        }
        let allowed = limit.min(self.budget);
        match read_text(self.root, path, allowed) {
            Ok(text) => {
                self.budget -= text.len() as u64;
                Some(text)
            }
            Err(ReadRefused::TooLarge) if allowed < limit => {
                let message = format!(
                    "Die Reihe ist zusammen größer als {}, Writer liest diese Datei nicht mehr.",
                    size(MAX_SERIES_BYTES)
                );
                self.error(path, message);
                None
            }
            Err(ReadRefused::TooLarge) => {
                let message = format!(
                    "Die Datei ist größer als {}, Writer liest sie nicht.",
                    size(limit)
                );
                self.error(path, message);
                None
            }
            Err(
                refused @ (ReadRefused::Link
                | ReadRefused::NotPlainFile
                | ReadRefused::SecondName
                | ReadRefused::NotUtf8),
            ) => {
                self.error(path, refused.message().unwrap_or(NOT_PLAIN_FILE));
                None
            }
            Err(ReadRefused::Unreadable(e)) => {
                self.error(path, format!("Die Datei ist nicht lesbar: {}.", reason(&e)));
                None
            }
        }
    }

    /// The text of a Markdown file, at most [`MAX_MARKDOWN_BYTES`], with a hint if it
    /// holds more line breaks and punctuation marks than [`writer_markdown::MAX_MARKS`]
    /// (every reader then reads it as plain text) or else may give more table cells than
    /// [`writer_markdown::MAX_TABLE_CELLS`] (every reader then reads its tables as text).
    fn markdown(&mut self, path: &Path, kind: Kind) -> Option<String> {
        let text = self.text(path, kind, MAX_MARKDOWN_BYTES)?;
        if let Some(line) = writer_markdown::too_many_marks(&text) {
            let message = format!(
                "Die Datei hat mehr als {} Zeilenumbrüche und Satzzeichen, Writer liest sie als einfachen Text.",
                thousands(writer_markdown::MAX_MARKS)
            );
            self.diagnostics(path, vec![Diagnostic::hint(line, None, None, message)]);
        } else if let Some(line) = writer_markdown::too_many_table_cells(&text) {
            let message = format!(
                "Die Datei hat mehr als {} Tabellenzellen, Writer liest ihre Tabellen als Text.",
                thousands(writer_markdown::MAX_TABLE_CELLS)
            );
            self.diagnostics(path, vec![Diagnostic::hint(line, None, None, message)]);
        }
        Some(text)
    }

    /// The text of a `reihe.yml` or `band.yml`. A link is an error here, because the file
    /// is mandatory.
    fn yml(&mut self, path: &Path, kind: Kind) -> Option<String> {
        if kind == Kind::Link {
            self.error(path, LINK);
            return None;
        }
        self.text(path, kind, MAX_YAML_BYTES as u64)
    }

    fn series(&mut self, kind: Kind) -> Option<Series> {
        let path = Path::new(SERIES_FILE);
        let read = read_series(&self.yml(path, kind)?);
        self.diagnostics(path, read.diagnostics);
        read.value
    }

    /// The calendar `series` names, without one the Gregorian.
    fn calendar(&mut self, series: &Series) -> Option<Calendar> {
        let Some(file) = &series.calendar else {
            // A `kalender` that was refused names a calendar, but none Writer may read.
            let refused = self.messages.iter().any(|m| {
                m.path == Path::new(SERIES_FILE)
                    && m.severity == Severity::Error
                    && m.field.as_deref() == Some("kalender")
            });
            return (!refused).then(Calendar::gregorian);
        };
        let path = PathBuf::from(file);
        // A link anywhere on the way would lead out of the series folder.
        let mut way = PathBuf::new();
        let parts: Vec<_> = path.components().collect();
        for (i, part) in parts.iter().enumerate() {
            way.push(part);
            if i + 1 == parts.len() {
                break;
            }
            match probe(&self.root.join(&way)) {
                Ok(Some(Kind::Folder)) => {}
                Ok(Some(Kind::Link)) => {
                    self.error(&way, LINK);
                    return None;
                }
                Ok(_) => {
                    self.error(&path, CALENDAR_MISSING);
                    return None;
                }
                Err(e) => {
                    self.not_readable(&way, &e);
                    return None;
                }
            }
        }
        let kind = match probe(&self.root.join(&path)) {
            Ok(Some(Kind::Link)) => {
                self.error(&path, LINK);
                return None;
            }
            Ok(Some(kind)) => kind,
            Ok(None) => {
                self.error(&path, CALENDAR_MISSING);
                return None;
            }
            Err(e) => {
                self.not_readable(&path, &e);
                return None;
            }
        };
        let read = read_calendar(&self.markdown(&path, kind)?);
        self.diagnostics(&path, read.diagnostics);
        read.value
    }

    /// A hint for every `erzaehlzeit` of a book or chapter and every date of a scene that
    /// the calendar cannot read.
    fn story_times(&mut self, folder: &SeriesFolder) {
        let Some(calendar) = &folder.calendar else {
            return;
        };
        let anchors = folder.anchors();
        // Counted once: every chapter may have dates that cannot be read.
        let mut known: HashMap<PathBuf, (usize, bool)> = HashMap::new();
        for message in &self.messages {
            let (count, omitted) = known.entry(message.path.clone()).or_default();
            *count += 1;
            *omitted |= is_omitted(&message.message);
        }
        for book in &folder.books {
            let base = Path::new(BOOKS).join(&book.folder);
            if let Some(b) = &book.book {
                self.story_time(calendar, &anchors, &base.join(BOOK_FILE), &b.story_time);
            }
            for chapter in &book.chapters {
                let path = base.join(MANUSCRIPT).join(&chapter.file);
                let before = self.messages.len();
                self.story_time(calendar, &anchors, &path, &chapter.chapter.story_time);
                let (count, omitted) = known.get(&path).copied().unwrap_or_default();
                let known = (count + self.messages.len() - before, omitted);
                self.scene_dates(calendar, &anchors, &path, &chapter.scenes, known);
            }
        }
    }

    /// A hint with its line for every `datum` and `ende` of `scenes` that the calendar
    /// cannot read, no more than [`MAX_MESSAGES`] about the file at `path` in all. `known`
    /// says how many there are already and whether one of them says that others are left out.
    fn scene_dates(
        &mut self,
        calendar: &Calendar,
        anchors: &Anchors,
        path: &Path,
        scenes: &[Scene],
        known: (usize, bool),
    ) {
        let (count, omitted) = known;
        let room = MAX_MESSAGES.saturating_sub(count);
        let mut unreadable = Vec::new();
        for info in scenes.iter().filter_map(|scene| scene.info.as_ref()) {
            let time = &info.story_time;
            for (field, value) in [(SCENE_DATE, &time.start), (SCENE_END, &time.end)] {
                if let Some(value) = value
                    && let Err(e) = story_date(calendar, value, anchors, false)
                {
                    if unreadable.len() == room {
                        self.diagnostics(path, unreadable);
                        if !omitted {
                            self.hint(path, OMITTED);
                        }
                        return;
                    }
                    let reason = e.to_string();
                    unreadable.push(Diagnostic::hint(info.line, None, Some(field), reason));
                }
            }
        }
        self.diagnostics(path, unreadable);
    }

    fn story_time(
        &mut self,
        calendar: &Calendar,
        anchors: &Anchors,
        path: &Path,
        time: &StoryTime,
    ) {
        for (key, value) in [("beginn", &time.start), ("ende", &time.end)] {
            let Some(value) = value else { continue };
            let of_book = path.ends_with(BOOK_FILE);
            if let Err(e) = story_date(calendar, value, anchors, of_book) {
                let field = format!("erzaehlzeit.{key}");
                self.messages.push(Message {
                    path: path.to_owned(),
                    severity: Severity::Hint,
                    line: None,
                    column: None,
                    message: format!("Feld `{field}`: {e}"),
                    field: Some(field),
                });
            }
        }
    }

    fn books(&mut self) -> Vec<BookFolder> {
        let books = Path::new(BOOKS);
        let mut found = Vec::new();
        if !self.folder(books) {
            return found;
        }
        for child in self.children(books) {
            let path = books.join(&child.name);
            match child.kind {
                Kind::Folder => {
                    let book = self.book(&path);
                    let chapters = self.chapters(&path.join(MANUSCRIPT));
                    found.push(BookFolder {
                        folder: child.name,
                        book,
                        chapters,
                    });
                }
                Kind::Link => self.hint(&path, LINK),
                Kind::File | Kind::Other => {}
            }
        }
        found
    }

    fn book(&mut self, folder: &Path) -> Option<Book> {
        let path = folder.join(BOOK_FILE);
        let kind = match probe(&self.root.join(&path)) {
            Ok(Some(kind)) => kind,
            Ok(None) => {
                self.error(
                    &path,
                    "Die Datei `band.yml` fehlt, der Band erscheint nur mit seinem Ordnernamen.",
                );
                return None;
            }
            Err(e) => {
                self.not_readable(&path, &e);
                return None;
            }
        };
        let read = read_book(&self.yml(&path, kind)?);
        self.diagnostics(&path, read.diagnostics);
        read.value
    }

    /// The Markdown files directly in `folder`, each with its name and kind. Links and
    /// folders get a hint.
    fn markdown_files(&mut self, folder: &Path) -> Vec<Child> {
        let mut files = Vec::new();
        if !self.folder(folder) {
            return files;
        }
        for child in self.children(folder) {
            let path = folder.join(&child.name);
            match child.kind {
                Kind::Link => self.hint(&path, LINK),
                Kind::Folder => self.hint(&path, SUBFOLDER),
                Kind::File | Kind::Other => {
                    if child.markdown_stem().is_some() {
                        files.push(child);
                    }
                }
            }
        }
        files
    }

    /// Resolves the wiki-links found while loading and the names in fields of events among
    /// `entries`; a hint for every ambiguous one. Reports the messages kept back with the
    /// files.
    fn links(&mut self, entries: &[Entry]) -> Vec<WikiLink> {
        let files: Vec<_> = self
            .chapter_links
            .drain(..)
            .chain(self.entry_links.drain(..))
            .collect();
        let mut links = Vec::new();
        // Most links name the same few entries; each name is resolved once.
        let mut known: HashMap<String, (Resolution, Option<String>)> = HashMap::new();
        let resolver = Resolver::new(entries);
        for file in files {
            let FileLinks {
                path,
                from,
                found,
                mut diagnostics,
                named,
                mut notes,
            } = file;
            let mut look_up = |target: &str| {
                known
                    .entry(target.to_owned())
                    .or_insert_with(|| {
                        let resolved = resolver.resolve(target);
                        let hint = ambiguous(target, &resolved);
                        (resolved, hint)
                    })
                    .clone()
            };
            for (line, target) in found {
                let (resolved, hint) = look_up(&target);
                if let Some(hint) = hint {
                    push(&mut diagnostics, Diagnostic::hint(line, None, None, hint));
                }
                links.push(WikiLink {
                    from: from.clone(),
                    line,
                    target,
                    resolved,
                });
            }
            // A name without an entry stays open without a message, like a wiki-link.
            for (field, name) in named {
                if let (Resolution::Ambiguous(matches), _) = look_up(name.trim()) {
                    let reason = format!(
                        "`{}` passt zu mehreren Einträgen: {}. Writer ordnet keinen zu.",
                        shown(&name),
                        match_list(&matches)
                    );
                    notes.push((field, reason));
                }
            }
            self.notes(&path, diagnostics, notes);
        }
        links
    }

    /// Reports the messages about the file at `path` and then its `notes` as hints without
    /// a line, no more than [`MAX_MESSAGES`] in all and a hint if some are left out.
    fn notes(
        &mut self,
        path: &Path,
        diagnostics: Vec<Diagnostic>,
        notes: Vec<(&'static str, String)>,
    ) {
        let room = MAX_MESSAGES.saturating_sub(diagnostics.len());
        // A full list of diagnostics says itself that something is left out.
        let left_out = notes.len() > room && diagnostics.len() <= MAX_MESSAGES;
        self.diagnostics(path, diagnostics);
        for (field, reason) in notes.into_iter().take(room) {
            self.messages.push(Message {
                path: path.to_owned(),
                severity: Severity::Hint,
                line: None,
                column: None,
                message: format!("Feld `{field}`: {reason}"),
                field: Some(field.to_owned()),
            });
        }
        if left_out {
            self.hint(path, OMITTED);
        }
    }

    fn chapters(&mut self, manuscript: &Path) -> Vec<ChapterFile> {
        let mut chapters = Vec::new();
        for child in self.markdown_files(manuscript) {
            let path = manuscript.join(&child.name);
            if let Some(original) = conflict_copy_of(&child.name) {
                // Stays a chapter: it holds text of the author.
                self.hint(
                    &path,
                    format!(
                        "Konfliktkopie von „{original}“ aus der Synchronisierung. Inhalt mit dem Original vergleichen und eine der beiden Dateien entfernen."
                    ),
                );
            }
            // A chapter stays in the list even if its file is not read.
            let (chapter, scenes, byte_order_mark, words) = match self.markdown(&path, child.kind) {
                Some(text) => {
                    let read = read_chapter(&text);
                    self.chapter_links.push(FileLinks {
                        path: path.clone(),
                        from: chapter_source(&path),
                        found: links_in(&text),
                        diagnostics: read.diagnostics,
                        named: Vec::new(),
                        notes: Vec::new(),
                    });
                    let mark = text.starts_with('\u{feff}');
                    (
                        read.value.unwrap_or_default(),
                        read_scenes(&text),
                        mark,
                        manuscript_words(&text),
                    )
                }
                None => (Chapter::default(), Vec::new(), false, 0),
            };
            chapters.push(ChapterFile {
                file: child.name,
                chapter,
                scenes,
                byte_order_mark,
                words,
            });
        }
        chapters
    }

    /// The entries of the almanac, with the messages about sources of events that lead to
    /// none of `books`. With a calendar also the messages about their history and the
    /// dates of events.
    fn entries(
        &mut self,
        books: &[BookFolder],
        dates: Option<(&Calendar, &Anchors)>,
    ) -> Vec<Entry> {
        let almanac = Path::new(ALMANAC);
        let mut entries = Vec::new();
        let books = BookIndex::new(books);
        if !self.folder(almanac) {
            return entries;
        }
        let mut kinds = Vec::new();
        for child in self.children(almanac) {
            if child.name == CALENDAR {
                continue;
            }
            let path = almanac.join(&child.name);
            match child.kind {
                Kind::Link => self.hint(&path, LINK),
                Kind::Folder => match EntryKind::from_folder(&child.name) {
                    Some(kind) => kinds.push(kind),
                    None => self.hint(&path, "Unbekannter Ordner, sein Inhalt wird nicht geladen."),
                },
                Kind::File | Kind::Other => {
                    if child.markdown_stem().is_some() {
                        self.hint(
                            &path,
                            "Die Datei liegt in keinem Typ-Ordner und wird nicht geladen.",
                        );
                    }
                }
            }
        }
        for kind in EntryKind::ALL.into_iter().filter(|k| kinds.contains(k)) {
            let folder = almanac.join(kind.folder());
            let mut ids = HashSet::new();
            for child in self.markdown_files(&folder) {
                let path = folder.join(&child.name);
                let Some(id) = child.markdown_stem() else {
                    continue;
                };
                let Some(text) = self.markdown(&path, child.kind) else {
                    continue;
                };
                let read = read_entry(kind, id, &text);
                let mut diagnostics = read.diagnostics;
                let entry = read
                    .value
                    .map(|e| Entry {
                        file: child.name.clone(),
                        ..e
                    })
                    .filter(|e| self.new_id(&mut ids, &path, e));
                let history = entry
                    .iter()
                    .flat_map(|e| &e.sections)
                    .find(|s| s.title == HISTORY_SECTION);
                if let (Some(section), Some((calendar, anchors))) = (history, dates) {
                    for d in read_history(section, calendar, anchors).diagnostics {
                        push(&mut diagnostics, d);
                    }
                }
                match &entry {
                    Some(e) => {
                        let (named, notes) = event_fields(e, &books, dates);
                        self.entry_links.push(FileLinks {
                            path: path.clone(),
                            from: LinkSource::Entry {
                                kind,
                                id: e.id.clone(),
                            },
                            found: links_in(&text),
                            diagnostics,
                            named,
                            notes,
                        });
                    }
                    None => self.diagnostics(&path, diagnostics),
                }
                entries.extend(entry);
            }
        }
        entries
    }

    /// Whether no other entry of the kind has the id of `entry`, else an error. Two files
    /// can share an id if they differ in the case of the extension only.
    fn new_id(&mut self, ids: &mut HashSet<String>, path: &Path, entry: &Entry) -> bool {
        let new = ids.insert(entry.id.clone());
        if !new {
            self.error(
                path,
                "Ein anderer Eintrag hat denselben Dateinamen ohne Endung, die Datei wird nicht geladen.",
            );
        }
        new
    }
}

/// A field and a text about it: a name in it or a reason.
type FieldTexts = Vec<(&'static str, String)>;

/// For an event the names in its fields that lead to entries and the hints about its dates
/// and sources; nothing for other entries.
fn event_fields(
    entry: &Entry,
    books: &BookIndex<'_>,
    dates: Option<(&Calendar, &Anchors)>,
) -> (FieldTexts, FieldTexts) {
    let EntryDetails::Event(event) = &entry.details else {
        return (Vec::new(), Vec::new());
    };
    let named = event
        .place
        .iter()
        .map(|name| ("ort", name.clone()))
        .chain(
            event
                .participants
                .iter()
                .map(|name| ("beteiligte", name.clone())),
        )
        // An empty name is none, as in `SeriesFolder::events`.
        .filter(|(_, name)| !name.trim().is_empty())
        .collect();
    let mut notes = match dates {
        Some((calendar, anchors)) => event_dates(event, calendar, anchors).2,
        None => Vec::new(),
    };
    let lost = entry
        .sources
        .iter()
        .filter(|s| names_book(s) && books.place(s).is_none())
        // One more than is shown tells that some are left out; the notes of all files are
        // held until the links are resolved.
        .take(MAX_MESSAGES + 1);
    notes.extend(lost.map(|s| {
        let reason = format!(
            "`{}` führt zu keinem Band oder Kapitel der Reihe.",
            shown(s)
        );
        ("quelle", reason)
    }));
    (named, notes)
}

/// Entries an ambiguous link names in its hint; the hint says how many more there are.
const SHOWN_MATCHES: usize = 5;

/// `matches` as `<typ-ordner>/<kennung>`, at most [`SHOWN_MATCHES`] and how many more.
fn match_list(matches: &[(EntryKind, String)]) -> String {
    let names: Vec<_> = matches
        .iter()
        .take(SHOWN_MATCHES)
        .map(|(kind, id)| format!("{}/{}", kind.folder(), shown(id)))
        .collect();
    let more = matches.len().saturating_sub(SHOWN_MATCHES);
    let list = names.join(", ");
    if more > 0 {
        format!("{list} und {more} weitere")
    } else {
        list
    }
}

/// The hint about a link to `target` that resolved to `resolved`, if it is ambiguous.
fn ambiguous(target: &str, resolved: &Resolution) -> Option<String> {
    let Resolution::Ambiguous(matches) = resolved else {
        return None;
    };
    Some(format!(
        "Der Verweis [[{}]] passt zu mehreren Einträgen: {}. Writer zählt ihn bei keinem.",
        shown(target),
        match_list(matches)
    ))
}

/// The source of the links of the chapter at `path` (`baende/<band>/manuskript/<file>`).
fn chapter_source(path: &Path) -> LinkSource {
    let name = |p: Option<&Path>| {
        p.and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    LinkSource::Chapter {
        book: name(path.parent().and_then(Path::parent)),
        file: name(Some(path)),
    }
}

/// Whether the extension of `path` is `md` in any case.
pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Why [`read_text`] gives no text.
#[derive(Debug)]
pub enum ReadRefused {
    /// A part of the path is a link.
    Link,
    /// The path is no ordinary file, e.g. a folder or a pipe.
    NotPlainFile,
    /// The file has a second name (a hard link), which may lie outside the series.
    SecondName,
    /// The file has more bytes than allowed.
    TooLarge,
    /// The file is no UTF-8.
    NotUtf8,
    /// The system refused, e.g. because nothing lies at the path.
    Unreadable(io::Error),
}

impl ReadRefused {
    /// The message for a refusal that reads the same wherever the file is read: a link,
    /// no ordinary file, a second name, no UTF-8. `None` for a size or an error of the system, which
    /// each reader words for its limit.
    #[must_use]
    pub fn message(&self) -> Option<&'static str> {
        match self {
            Self::Link => Some(LINK),
            Self::NotPlainFile => Some(NOT_PLAIN_FILE),
            Self::SecondName => Some(SECOND_NAME),
            Self::NotUtf8 => Some(NOT_UTF8),
            Self::TooLarge | Self::Unreadable(_) => None,
        }
    }
}

/// The text of the ordinary file at `relative` below `root` if it is at most `limit`
/// bytes of UTF-8.
///
/// The way loading, the checks and the export read a file of a series: no link is
/// followed on any part of `relative`, a pipe does not block, and whether it is an
/// ordinary file is checked at the open file (see [`writer_core::open_below`]).
///
/// # Errors
///
/// The reason as [`ReadRefused`].
pub fn read_text(root: &Path, relative: &Path, limit: u64) -> Result<String, ReadRefused> {
    let file = open_below(root, relative).map_err(|refusal| match refusal {
        OpenRefusal::Link => ReadRefused::Link,
        OpenRefusal::NotPlainFile => ReadRefused::NotPlainFile,
        OpenRefusal::SecondName => ReadRefused::SecondName,
        OpenRefusal::TooLarge => ReadRefused::TooLarge,
        OpenRefusal::Unreadable(e) => ReadRefused::Unreadable(e),
    })?;
    let mut bytes = Vec::new();
    // Reads one byte more than allowed, so that the size cannot change between check and
    // read.
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(ReadRefused::Unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(ReadRefused::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| ReadRefused::NotUtf8)
}

/// A number as shown in a message, with a point between each three digits.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// A limit as shown in a message.
pub(crate) fn size(bytes: u64) -> String {
    const KB: u64 = 1024;
    if bytes >= KB * KB {
        format!("{} MB", bytes / (KB * KB))
    } else {
        format!("{} KB", bytes / KB)
    }
}

/// Why [`check_writable`] refuses a folder.
#[derive(Debug)]
pub(crate) enum NotWritable {
    /// No file can be created.
    Create(io::Error),
    /// Files can be created but not removed; the empty file `left` stays behind.
    Remove { error: io::Error, left: String },
}

/// Checks that files can be created and removed in `folder`. Without the first a save would
/// write into a file in place, where a failure midway cuts the text short; without the
/// second no file can be renamed. `purpose` is a part of the name of the file tried.
pub(crate) fn check_writable(
    folder: &writer_core::OpenDir,
    purpose: &str,
) -> Result<(), NotWritable> {
    const TRIES: u32 = 100;
    for n in 0..TRIES {
        let probe = format!(".{purpose}-{}-{n}.amiscara-tmp", std::process::id());
        match folder.create_empty(&probe) {
            Ok(()) => {
                return folder
                    .remove_file(&probe)
                    .map_err(|error| NotWritable::Remove { error, left: probe });
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(NotWritable::Create(e)),
        }
    }
    Err(NotWritable::Create(io::ErrorKind::AlreadyExists.into()))
}

/// Whether the error says that there is nothing at the path.
fn is_missing(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// The reason of a failed read, in German where it is a common one.
fn reason(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => "keine Berechtigung".to_owned(),
        io::ErrorKind::NotFound => "nicht gefunden".to_owned(),
        _ => e.to_string(),
    }
}

/// Compares character by character without case, but runs of digits as numbers (`2-a`
/// before `10-a`). Names that are equal that way (`01` and `1`, `A` and `a`) are ordered
/// by their bytes. The same rule orders the file tree (`natural_cmp` in
/// `writer-workspace`).
pub(crate) fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else {
            return x.len().cmp(&y.len()).then_with(|| a.cmp(b));
        };
        let order = if c.is_ascii_digit() && d.is_ascii_digit() {
            let (m, rest_x) = digits(x);
            let (n, rest_y) = digits(y);
            (x, y) = (rest_x, rest_y);
            // Without leading zeros the longer number is the larger one.
            let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
            m.len().cmp(&n.len()).then_with(|| m.cmp(n))
        } else {
            x = &x[c.len_utf8()..];
            y = &y[d.len_utf8()..];
            c.to_lowercase().cmp(d.to_lowercase())
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// The digits at the start of `text` and what follows them.
fn digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at(end)
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;
    use std::collections::{BTreeMap, HashSet};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    use tempfile::TempDir;

    use super::SHOWN_MATCHES;
    use super::{
        LoadError, Loader, MAX_MARKDOWN_BYTES, Message, SeriesFolder, load_series, load_within,
        natural,
    };
    use crate::chapter::Chapter;
    use crate::diagnostic::Severity;
    use crate::diagnostic::{MAX_MESSAGES, OMITTED};
    use crate::entry::{EntryKind, read_entry};
    use crate::wiki::{LinkSource, Resolution};
    use crate::yaml::MAX_YAML_BYTES;

    fn write(root: &Path, path: &str, content: impl AsRef<[u8]>) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(path, content).expect("file");
    }

    /// A series with nothing but `reihe.yml`.
    fn series() -> TempDir {
        let dir = TempDir::new().expect("temp folder");
        write(dir.path(), "reihe.yml", "titel: Muschelhafen\n");
        dir
    }

    fn load(dir: &TempDir) -> SeriesFolder {
        load_series(dir.path()).expect("series")
    }

    /// Path, severity and line of every message.
    fn found(folder: &SeriesFolder) -> Vec<(String, Severity, Option<usize>)> {
        folder
            .messages
            .iter()
            .map(|m| {
                let path = m.path.to_str().expect("utf-8").replace('\\', "/");
                (path, m.severity, m.line)
            })
            .collect()
    }

    fn error(path: &str) -> (String, Severity, Option<usize>) {
        (path.to_owned(), Severity::Error, None)
    }

    fn hint(path: &str) -> (String, Severity, Option<usize>) {
        (path.to_owned(), Severity::Hint, None)
    }

    #[test]
    fn loads_books_chapters_and_every_kind_of_entry_in_order() {
        let dir = series();
        let root = dir.path();
        for (book, title) in [("10-zehnter", "Zehn"), ("2-zweiter", "Zwei")] {
            write(
                root,
                &format!("baende/{book}/band.yml"),
                format!("titel: {title}\n"),
            );
        }
        for file in ["10-ende.md", "2-mitte.MD", "00-prolog.md"] {
            write(
                root,
                &format!("baende/2-zweiter/manuskript/{file}"),
                format!("---\ntitel: {file}\n---\nText.\n"),
            );
        }
        write(root, "baende/10-zehnter/manuskript/ohne.md", "Nur Text.\n");
        // Written in another order than the one expected.
        for kind in EntryKind::ALL.iter().rev() {
            for id in ["b-10", "b-2", "a"] {
                write(
                    root,
                    &format!("almanach/{}/{id}.md", kind.folder()),
                    format!("---\nname: {id}\nart: x\nberuf: x\ngeburt: 1\ndatum: 1\n---\n"),
                );
            }
        }

        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);
        assert_eq!(folder.root, root);
        assert_eq!(folder.series.expect("series").title, "Muschelhafen");
        let books: Vec<_> = folder
            .books
            .iter()
            .map(|b| {
                let chapters: Vec<_> = b.chapters.iter().map(|c| c.file.as_str()).collect();
                let title = b.book.as_ref().map(|b| b.title.as_str());
                (b.folder.as_str(), title, chapters)
            })
            .collect();
        assert_eq!(
            books,
            vec![
                (
                    "2-zweiter",
                    Some("Zwei"),
                    vec!["00-prolog.md", "2-mitte.MD", "10-ende.md"]
                ),
                ("10-zehnter", Some("Zehn"), vec!["ohne.md"]),
            ]
        );
        assert_eq!(
            folder.books[0].chapters[0].chapter.title.as_deref(),
            Some("00-prolog.md")
        );
        let entries: Vec<_> = folder
            .entries
            .iter()
            .map(|e| (e.kind, e.id.as_str()))
            .collect();
        let expected: Vec<_> = EntryKind::ALL
            .iter()
            .flat_map(|&kind| ["a", "b-2", "b-10"].map(|id| (kind, id)))
            .collect();
        assert_eq!(entries, expected);
    }

    #[test]
    fn only_a_series_file_is_enough() {
        let folder = load(&series());
        assert!(folder.series.is_some());
        assert!(folder.books.is_empty() && folder.entries.is_empty());
        assert!(folder.messages.is_empty());
    }

    #[test]
    fn an_entry_knows_its_file_as_the_folder_spells_it() {
        let dir = series();
        write(
            dir.path(),
            "almanach/orte/Mole.MD",
            "---\nname: Mole\n---\n",
        );
        write(
            dir.path(),
            "almanach/ereignisse/Fest.Md",
            "---\nname: Fest\n---\n",
        );
        let folder = load(&dir);
        let place = folder
            .entries
            .iter()
            .find(|e| e.kind == EntryKind::Place)
            .expect("place");
        assert_eq!(place.id, "Mole");
        assert_eq!(place.file, "Mole.MD");
        assert_eq!(place.path(), Path::new("almanach/orte/Mole.MD"));
        let events = folder.events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, "Fest");
        assert_eq!(events[0].path, Path::new("almanach/ereignisse/Fest.Md"));
    }

    /// Not every file system can hold `mole.md` and `mole.MD` side by side, so the
    /// check is tested on its own.
    #[test]
    fn a_second_entry_with_the_same_id_is_refused() {
        let entry = read_entry(EntryKind::Place, "mole", "---\nname: Mole\n---\n")
            .value
            .expect("entry");
        let mut loader = Loader {
            root: Path::new("."),
            messages: Vec::new(),
            budget: 0,
            chapter_links: Vec::new(),
            entry_links: Vec::new(),
        };
        let mut ids = HashSet::new();
        assert!(loader.new_id(&mut ids, Path::new("almanach/orte/mole.MD"), &entry));
        assert!(loader.messages.is_empty());
        assert!(!loader.new_id(&mut ids, Path::new("almanach/orte/mole.md"), &entry));
        assert_eq!(
            loader.messages[0].to_string(),
            "almanach/orte/mole.md: Ein anderer Eintrag hat denselben Dateinamen ohne Endung, die Datei wird nicht geladen."
        );
        assert_eq!(loader.messages[0].severity, Severity::Error);
    }

    /// A series with a calendar, two books and an almanac to name in events.
    fn series_with_events() -> TempDir {
        let dir = series();
        let root = dir.path();
        for (folder, number, start) in [("01-flut", 1, "1488-04"), ("02-ebbe", 2, "1489-04")] {
            write(
                root,
                &format!("baende/{folder}/band.yml"),
                format!("band: {number}\ntitel: {folder}\nerzaehlzeit:\n  beginn: {start}\n"),
            );
        }
        for (file, number) in [("00-prolog.md", "Prolog"), ("01-mole.md", "1")] {
            write(
                root,
                &format!("baende/01-flut/manuskript/{file}"),
                format!("---\nkapitel: {number}\n---\nText.\n"),
            );
        }
        write(
            root,
            "almanach/orte/mole.md",
            "---\nname: Mole\nart: x\n---\n",
        );
        for (path, name) in [("figuren/konrad", "Konrad"), ("lexikon/konrad", "Konrad")] {
            write(
                root,
                &format!("almanach/{path}.md"),
                format!("---\nname: {name}\nart: x\nberuf: x\ngeburt: 1\n---\n"),
            );
        }
        dir
    }

    /// Path, field and text of every hint without a line; gaps have one and are left out.
    fn texts(folder: &SeriesFolder) -> Vec<(String, Option<&str>, &str)> {
        folder
            .messages
            .iter()
            .filter(|m| m.line.is_none())
            .map(|m| {
                assert_eq!(m.severity, Severity::Hint, "{m}");
                let path = m.path.to_str().expect("utf-8").replace('\\', "/");
                (path, m.field.as_deref(), m.message.as_str())
            })
            .collect()
    }

    #[test]
    fn events_have_dates_entries_and_places_in_the_books() {
        let dir = series_with_events();
        write(
            dir.path(),
            "almanach/ereignisse/flut.md",
            "---\nname: Flut\ndatum: Band 1\nende: um 1488-05-02\nort: ' Mole '\n\
             beteiligte: [figuren/konrad, Niemand, '']\n\
             quelle: ['Band 1, Prolog', 'Band 1, Kapitel 1', Band 2, Hafenbuch]\n---\n",
        );
        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);

        let events = folder.events();
        let [event] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!((event.id.as_str(), event.name.as_str()), ("flut", "Flut"));
        assert_eq!(event.date, folder.date("Band 1").ok());
        assert_eq!(event.end, folder.date("um 1488-05-02").ok());
        assert!(event.date.is_some() && event.end.is_some());
        let named = |n: &crate::event::Named| (n.text.clone(), n.resolved.clone());
        let to = |kind, id: &str| Resolution::Entry {
            kind,
            id: id.to_owned(),
        };
        assert_eq!(
            event.place.as_ref().map(named),
            Some(("Mole".to_owned(), to(EntryKind::Place, "mole")))
        );
        assert_eq!(
            event.participants.iter().map(named).collect::<Vec<_>>(),
            [
                ("figuren/konrad".to_owned(), to(EntryKind::Figure, "konrad")),
                ("Niemand".to_owned(), Resolution::Missing),
            ]
        );
        let places: Vec<_> = event
            .sources
            .iter()
            .map(|(text, place)| {
                let place = place.as_ref();
                (
                    text.as_str(),
                    place.map(|p| (p.book.as_str(), p.chapter.as_deref())),
                )
            })
            .collect();
        assert_eq!(
            places,
            [
                ("Band 1, Prolog", Some(("01-flut", Some("00-prolog.md")))),
                ("Band 1, Kapitel 1", Some(("01-flut", Some("01-mole.md")))),
                ("Band 2", Some(("02-ebbe", None))),
                ("Hafenbuch", None),
            ]
        );
        for (text, place) in &event.sources {
            assert_eq!(folder.source(text), *place, "{text}");
        }
        let prologue = folder.source("Band 1, Prolog").expect("place");
        assert_eq!(prologue.chapter.as_deref(), Some("00-prolog.md"));
        assert_eq!(folder.source("Band 9"), None);
        // Many at once give the same, in their order.
        let texts = ["Band 2", "Hafenbuch", "Band 1, Prolog", "Band 9"];
        let singly: Vec<_> = texts.iter().map(|text| folder.source(text)).collect();
        assert_eq!(folder.sources(texts), singly);
        assert_eq!(singly[0].as_ref().map(|p| p.chapter.is_none()), Some(true));
        assert!(folder.sources([]).is_empty());
        // Names in fields are no wiki-links.
        assert!(folder.links.is_empty());
    }

    #[test]
    fn hints_about_events_name_file_and_field() {
        let dir = series_with_events();
        let root = dir.path();
        for (id, fields) in [
            ("a-unlesbar", "datum: bald"),
            ("b-verkehrt", "datum: 1488-05-02\nende: 1488-05-01"),
            ("c-ende", "datum:\nende: 1488-05-01"),
            (
                "d-namen",
                "datum: 1488\nort: Nirgends\nbeteiligte: [Konrad]\n\
                 quelle: ['Band 1, Kapitel 9', Band 3, Brief]",
            ),
        ] {
            write(
                root,
                &format!("almanach/ereignisse/{id}.md"),
                format!("---\nname: {id}\n{fields}\n---\n"),
            );
        }
        // Sources of other kinds stay free.
        write(
            root,
            "almanach/straenge/s.md",
            "---\nname: S\nquelle: Band 3\n---\n",
        );

        let folder = load(&dir);
        let file = |id: &str| format!("almanach/ereignisse/{id}.md");
        let found = texts(&folder);
        let fields: Vec<_> = found.iter().map(|(p, f, _)| (p.clone(), *f)).collect();
        assert_eq!(
            fields,
            [
                (file("a-unlesbar"), Some("datum")),
                (file("b-verkehrt"), Some("ende")),
                (file("c-ende"), Some("ende")),
                (file("d-namen"), Some("quelle")),
                (file("d-namen"), Some("quelle")),
                (file("d-namen"), Some("beteiligte")),
            ],
            "{found:?}"
        );
        assert!(found[0].2.starts_with("Feld `datum`: "), "{}", found[0].2);
        assert_eq!(found[1].2, "Feld `ende`: Das Ende liegt vor dem Datum.");
        assert_eq!(
            found[2].2,
            "Feld `ende`: Ohne `datum` zählt das Ende nicht."
        );
        assert_eq!(
            found[3].2,
            "Feld `quelle`: `Band 1, Kapitel 9` führt zu keinem Band oder Kapitel der Reihe."
        );
        assert_eq!(
            found[5].2,
            "Feld `beteiligte`: `Konrad` passt zu mehreren Einträgen: figuren/konrad, \
             lexikon/konrad. Writer ordnet keinen zu."
        );
        // Every event loads, without the dates that cannot be used.
        let events = folder.events();
        let dated: Vec<_> = events
            .iter()
            .map(|e| (e.id.as_str(), e.date.is_some(), e.end.is_some()))
            .collect();
        assert_eq!(
            dated,
            [
                ("a-unlesbar", false, false),
                ("b-verkehrt", true, false),
                ("c-ende", false, false),
                ("d-namen", true, false),
            ]
        );
    }

    #[test]
    fn without_a_calendar_events_have_no_dates_and_no_hints_about_them() {
        let dir = series_with_events();
        write(
            dir.path(),
            "reihe.yml",
            "titel: Muschelhafen\nkalender: fehlt.md\n",
        );
        write(
            dir.path(),
            "almanach/ereignisse/flut.md",
            "---\nname: Flut\ndatum: bald\nort: konrad\nquelle: Band 3\n---\n",
        );
        let folder = load(&dir);
        let fields: Vec<_> = folder
            .messages
            .iter()
            .filter(|m| m.path.ends_with("flut.md"))
            .map(|m| m.field.as_deref())
            .collect();
        assert_eq!(fields, [Some("quelle"), Some("ort")]);
        let events = folder.events();
        assert_eq!((&events[0].date, &events[0].end), (&None, &None));
    }

    #[test]
    fn hints_about_links_and_fields_share_the_limit_of_messages() {
        let load_with = |links: usize, sources: usize| {
            let dir = series_with_events();
            let sources = vec!["Band 9"; sources].join(", ");
            let links = "[[Konrad]]\n".repeat(links);
            write(
                dir.path(),
                "almanach/ereignisse/viele.md",
                format!("---\nname: Viele\ndatum: 1\nquelle: [{sources}]\n---\n{links}"),
            );
            let messages = load(&dir).messages;
            let with_line = messages.iter().filter(|m| m.line.is_some()).count();
            let omitted = messages.iter().filter(|m| m.message == OMITTED).count();
            assert_eq!(messages.last().expect("messages").message, OMITTED);
            (messages.len(), with_line, omitted)
        };
        // The links leave room for some of the fields.
        assert_eq!(load_with(60, 60), (MAX_MESSAGES + 1, 60, 1));
        // The links alone are too many; the hint on that stands for the fields as well.
        // It has the line of the first link left out.
        assert_eq!(
            load_with(MAX_MESSAGES + 5, 3),
            (MAX_MESSAGES + 1, MAX_MESSAGES + 1, 1)
        );
    }

    #[test]
    fn an_empty_name_in_an_event_leads_nowhere() {
        let dir = series();
        for id in ["a", "b"] {
            write(
                dir.path(),
                &format!("almanach/lexikon/{id}.md"),
                format!("---\nname: {id}\naliase: ''\n---\n"),
            );
        }
        write(
            dir.path(),
            "almanach/ereignisse/leer.md",
            "---\nname: Leer\ndatum: 1\nbeteiligte: [' ', '']\n---\n",
        );
        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);
        assert!(folder.events()[0].participants.is_empty());
    }

    #[test]
    fn hints_about_fields_keep_to_the_limit_of_messages() {
        let dir = series();
        let sources = vec!["Band 9"; MAX_MESSAGES + 5].join(", ");
        write(
            dir.path(),
            "almanach/ereignisse/viele.md",
            format!("---\nname: Viele\ndatum: 1\nquelle: [{sources}]\n---\n"),
        );
        let folder = load(&dir);
        assert_eq!(folder.messages.len(), MAX_MESSAGES + 1);
        assert_eq!(folder.messages[MAX_MESSAGES].message, OMITTED);
    }

    #[test]
    fn violations_name_file_line_and_field() {
        let dir = series();
        let root = dir.path();
        write(root, "reihe.yml", "titel: M\nfarbe: blau\n");
        write(
            root,
            "baende/01/band.yml",
            "titel: B\nziel_woerter: viele\n",
        );
        write(root, "baende/01/manuskript/01.md", "---\ntitel: [a]\n---\n");
        write(root, "almanach/orte/mole.md", "---\nart: Steg\n---\n");
        write(
            root,
            "almanach/orte/hafen.md",
            "---\nname: H\ntyp: figur\nart: Kai\n---\n",
        );

        let folder = load(&dir);
        let all: Vec<_> = folder
            .messages
            .iter()
            .map(|m| (m.to_string(), m.severity, m.column.is_some()))
            .collect();
        let starts = [
            "almanach/orte/hafen.md: Zeile 3, Feld `typ`: Der Typ",
            "almanach/orte/mole.md: Zeile 2, Feld `name`: Pflichtfeld",
            "baende/01/band.yml: Zeile 2, Feld `ziel_woerter`: Eine ganze Zahl",
            "baende/01/manuskript/01.md: Zeile 2, Feld `titel`: Text erwartet",
            "reihe.yml: Zeile 2, Feld `farbe`: Unbekanntes Feld",
        ];
        assert_eq!(all.len(), starts.len(), "{all:?}");
        for ((text, ..), start) in all.iter().zip(starts) {
            assert!(text.starts_with(start), "{text}");
        }
        assert_eq!(all[4].1, Severity::Hint);
        assert!(all[0].2);
        // The entry without a name falls away, the other one stays.
        assert_eq!(folder.entries.len(), 1);
        assert_eq!(folder.entries[0].id, "hafen");
        assert_eq!(folder.books[0].chapters.len(), 1);
    }

    #[test]
    fn messages_are_ordered_by_path_and_line() {
        let dir = series();
        write(
            dir.path(),
            "almanach/figuren/a.md",
            "---\nname: A\nberuf: [x]\nart: [y]\n---\n",
        );
        let lines: Vec<_> = load(&dir).messages.iter().map(|m| m.line).collect();
        assert_eq!(lines, vec![Some(2), Some(3), Some(4)]);
    }

    #[test]
    fn the_hint_on_left_out_messages_comes_last_for_its_file() {
        let dir = series();
        let unknown: String = (0..150).map(|i| format!("feld{i}: 1\n")).collect();
        write(
            dir.path(),
            "reihe.yml",
            format!("titel: M\n{unknown}sprache: [de]\n"),
        );
        write(dir.path(), "baende/ohne/manuskript/a.md", "Text.\n");
        let messages = load(&dir).messages;
        assert_eq!(messages.len(), 102);
        // The error of the last line was read before the many hints.
        assert_eq!(messages[100].line, Some(152));
        assert_eq!(messages[101].path, Path::new("reihe.yml"));
        assert!(messages[101].message.starts_with("Weitere Meldungen"));
    }

    #[test]
    fn the_error_on_left_out_messages_comes_last_for_its_file() {
        let dir = series();
        // The unknown keys of `erzaehlzeit` are read before `ziel_woerter`, the doubled
        // `titel` while the YAML is built.
        let unknown: String = (0..150).map(|i| format!("  feld{i}: 1\n")).collect();
        write(
            dir.path(),
            "baende/01/band.yml",
            format!("titel: B\nerzaehlzeit:\n{unknown}ziel_woerter: viele\ntitel: C\n"),
        );
        write(dir.path(), "reihe.yml", "titel: M\nfeld: 1\n");
        let messages: Vec<_> = load(&dir)
            .messages
            .into_iter()
            .filter(|m| m.path == Path::new("baende/01/band.yml"))
            .collect();
        assert_eq!(messages.len(), 101);
        let last = &messages[100];
        assert_eq!(last.severity, Severity::Error);
        assert_eq!(last.message, crate::diagnostic::OMITTED_ERRORS);
        // The doubled `titel` in the last line was read first and still sorts before it.
        assert_eq!(messages[99].line, Some(154));
        assert_eq!(messages[99].severity, Severity::Error);
        assert!(last.line < messages[99].line);
    }

    #[test]
    fn conflict_copies_of_a_sync_service_are_hinted_and_stay_chapters() {
        let dir = series();
        let root = dir.path();
        write(root, "baende/01/band.yml", "band: 1\ntitel: Eins\n");
        write(root, "baende/01/manuskript/03-markt.md", "Text.\n");
        write(
            root,
            "baende/01/manuskript/03-markt (conflicted copy 2026-12-07 101500).md",
            "Anderer Text.\n",
        );
        write(
            root,
            "baende/01/manuskript/04-hafen (Konflikt mit Laptop).MD",
            "Text.\n",
        );
        write(root, "baende/01/manuskript/07-der-konflikt.md", "Text.\n");
        write(root, "baende/01/manuskript/08 (entwurf).md", "Text.\n");
        let folder = load(&dir);
        assert_eq!(folder.books[0].chapters.len(), 5);
        let hints: Vec<_> = folder
            .messages
            .iter()
            .map(|m| {
                (
                    m.path.to_string_lossy().into_owned(),
                    m.severity,
                    m.message.clone(),
                )
            })
            .collect();
        assert_eq!(
            hints,
            vec![
                (
                    "baende/01/manuskript/03-markt (conflicted copy 2026-12-07 101500).md".into(),
                    Severity::Hint,
                    "Konfliktkopie von „03-markt.md“ aus der Synchronisierung. Inhalt mit dem Original vergleichen und eine der beiden Dateien entfernen.".into()
                ),
                (
                    "baende/01/manuskript/04-hafen (Konflikt mit Laptop).MD".into(),
                    Severity::Hint,
                    "Konfliktkopie von „04-hafen.MD“ aus der Synchronisierung. Inhalt mit dem Original vergleichen und eine der beiden Dateien entfernen.".into()
                ),
            ]
        );
    }

    #[test]
    fn conflict_copy_names() {
        use super::conflict_copy_of;
        assert_eq!(
            conflict_copy_of("ä-ü (CONFLICTED COPY 1).md").as_deref(),
            Some("ä-ü.md")
        );
        assert_eq!(conflict_copy_of("07-der-konflikt.md"), None);
        assert_eq!(conflict_copy_of("a.md"), None);
    }

    #[test]
    fn series_with_errors_is_still_loaded() {
        let dir = series();
        write(dir.path(), "reihe.yml", "sprache: de\n");
        write(
            dir.path(),
            "almanach/orte/a.md",
            "---\nname: A\nart: x\n---\n",
        );
        let folder = load(&dir);
        assert_eq!(folder.series, None);
        assert_eq!(folder.entries.len(), 1);
        assert_eq!(
            found(&folder),
            vec![("reihe.yml".into(), Severity::Error, Some(1))]
        );
    }

    #[test]
    fn book_without_readable_band_yml_keeps_its_chapters() {
        let dir = series();
        let root = dir.path();
        write(root, "baende/01-ohne/manuskript/a.md", "Text.\n");
        write(root, "baende/02-kaputt/band.yml", "titel: a: b\n");
        write(root, "baende/02-kaputt/manuskript/a.md", "Text.\n");
        fs::create_dir_all(root.join("baende/03-ordner/band.yml")).expect("folder");
        write(root, "baende/notiz.md", "Notiz.\n");
        let folder = load(&dir);
        let books: Vec<_> = folder
            .books
            .iter()
            .map(|b| (b.folder.as_str(), b.book.is_some(), b.chapters.len()))
            .collect();
        assert_eq!(
            books,
            vec![
                ("01-ohne", false, 1),
                ("02-kaputt", false, 1),
                ("03-ordner", false, 0)
            ]
        );
        assert_eq!(
            found(&folder),
            vec![
                error("baende/01-ohne/band.yml"),
                ("baende/02-kaputt/band.yml".into(), Severity::Error, Some(1)),
                error("baende/03-ordner/band.yml"),
            ]
        );
        assert_eq!(
            folder.messages[0].to_string(),
            "baende/01-ohne/band.yml: Die Datei `band.yml` fehlt, der Band erscheint nur mit seinem Ordnernamen."
        );
    }

    #[test]
    fn every_load_error() {
        let dir = TempDir::new().expect("temp folder");
        let root = dir.path();
        assert_eq!(load_series(root), Err(LoadError::NoSeriesFile));
        fs::create_dir(root.join("reihe.yml")).expect("folder");
        assert_eq!(load_series(root), Err(LoadError::NoSeriesFile));
        assert_eq!(load_series(&root.join("fehlt")), Err(LoadError::NotAFolder));
        write(root, "datei", "x");
        assert_eq!(load_series(&root.join("datei")), Err(LoadError::NotAFolder));
        assert_eq!(
            load_series(&root.join("datei/unter")),
            Err(LoadError::NotAFolder)
        );
        assert!(LoadError::NoSeriesFile.to_string().contains("`reihe.yml`"));
        assert!(LoadError::NotAFolder.to_string().contains("kein Ordner"));
        assert_eq!(
            LoadError::Read("keine Berechtigung".into()).to_string(),
            "Der Reihenordner ist nicht lesbar: keine Berechtigung."
        );
    }

    #[test]
    fn large_yml_files_are_refused() {
        let dir = series();
        let root = dir.path();
        let filled = |length: usize| {
            let start = "titel: M\n#";
            format!("{start}{}", "x".repeat(length - start.len()))
        };
        write(root, "reihe.yml", filled(MAX_YAML_BYTES));
        write(root, "baende/01/band.yml", filled(MAX_YAML_BYTES));
        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);
        assert!(folder.series.is_some() && folder.books[0].book.is_some());

        write(root, "reihe.yml", filled(MAX_YAML_BYTES + 1));
        write(root, "baende/01/band.yml", filled(MAX_YAML_BYTES + 1));
        let folder = load(&dir);
        assert_eq!(folder.series, None);
        assert_eq!(folder.books[0].book, None);
        assert_eq!(
            found(&folder),
            vec![error("baende/01/band.yml"), error("reihe.yml")]
        );
        assert_eq!(
            folder.messages[1].message,
            "Die Datei ist größer als 64 KB, Writer liest sie nicht."
        );
    }

    #[test]
    fn large_front_matter_is_refused() {
        let dir = series();
        let large = format!(
            "---\nname: N\ntitel: T\n#{}\n---\nText.\n",
            "x".repeat(MAX_YAML_BYTES)
        );
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(dir.path(), "baende/01/manuskript/a.md", &large);
        write(dir.path(), "almanach/orte/a.md", &large);
        let folder = load(&dir);
        assert!(folder.entries.is_empty());
        assert_eq!(folder.books[0].chapters[0].chapter, Chapter::default());
        assert_eq!(
            found(&folder),
            vec![
                ("almanach/orte/a.md".into(), Severity::Error, Some(2)),
                ("baende/01/manuskript/a.md".into(), Severity::Error, Some(2)),
            ]
        );
        assert!(folder.messages[0].message.contains("64 KB"));
        assert_eq!(folder.messages[0].field, None);
    }

    #[test]
    fn large_markdown_files_are_refused() {
        let dir = series();
        let root = dir.path();
        let filled = |length: u64| {
            let start = "---\nname: N\ntitel: T\nart: x\n---\n";
            let length = usize::try_from(length).expect("length");
            format!(
                "{start}{}",
                "x ".repeat(length)
                    .get(..length - start.len())
                    .expect("fill")
            )
        };
        write(root, "baende/01/band.yml", "titel: B\n");
        write(
            root,
            "baende/01/manuskript/a.md",
            filled(MAX_MARKDOWN_BYTES),
        );
        write(root, "almanach/orte/a.md", filled(MAX_MARKDOWN_BYTES));
        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);
        assert_eq!(folder.entries.len(), 1);

        write(
            root,
            "baende/01/manuskript/a.md",
            filled(MAX_MARKDOWN_BYTES + 1),
        );
        write(root, "almanach/orte/a.md", filled(MAX_MARKDOWN_BYTES + 1));
        let folder = load(&dir);
        assert!(folder.entries.is_empty());
        assert_eq!(folder.books[0].chapters[0].file, "a.md");
        assert_eq!(folder.books[0].chapters[0].chapter, Chapter::default());
        assert_eq!(
            found(&folder),
            vec![
                error("almanach/orte/a.md"),
                error("baende/01/manuskript/a.md")
            ]
        );
        assert_eq!(
            folder.messages[0].message,
            "Die Datei ist größer als 4 MB, Writer liest sie nicht."
        );
    }

    #[test]
    fn files_with_too_many_table_cells_get_a_hint() {
        let dir = series();
        let root = dir.path();
        write(root, "baende/01/band.yml", "titel: B\n");
        write(
            root,
            "baende/01/manuskript/a.md",
            "---\ntitel: A\n---\n# A\n\n|a|b|\n|-|-|\n|1|2|\n",
        );
        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);

        // A wide table with short rows: 1001 columns times 500 rows.
        let table = format!(
            "# A\n\n|{}\n|{}\n{}",
            "a|".repeat(1000),
            "-|".repeat(1000),
            "x\n".repeat(500)
        );
        write(
            root,
            "baende/01/manuskript/a.md",
            format!("---\ntitel: A\n---\n{table}"),
        );
        write(
            root,
            "almanach/orte/a.md",
            format!("---\nname: N\nart: x\n---\n{table}"),
        );
        let folder = load(&dir);
        assert_eq!(
            found(&folder),
            vec![
                ("almanach/orte/a.md".into(), Severity::Hint, Some(8)),
                ("baende/01/manuskript/a.md".into(), Severity::Hint, Some(7)),
            ]
        );
        assert_eq!(
            folder.messages[0].message,
            "Die Datei hat mehr als 100.000 Tabellenzellen, Writer liest ihre Tabellen als Text."
        );
        assert_eq!(
            folder.books[0].chapters[0].chapter.title.as_deref(),
            Some("A")
        );
        assert_eq!(folder.entries.len(), 1);

        // The calendar is read the same way.
        write(
            root,
            "reihe.yml",
            "titel: Muschelhafen\nkalender: almanach/zeit/kalender.md\n",
        );
        write(root, "almanach/zeit/kalender.md", &table);
        let folder = load(&dir);
        assert!(
            found(&folder).contains(&("almanach/zeit/kalender.md".into(), Severity::Hint, Some(4))),
            "{:?}",
            folder.messages
        );
    }

    #[test]
    fn files_with_too_many_marks_get_a_hint_and_keep_their_front_matter() {
        let dir = series();
        let root = dir.path();
        write(root, "baende/01/band.yml", "titel: B\n");
        // A table over many short lines passes the limit on table cells too; only the
        // hint on marks is given.
        let body = format!(
            "# A\n\n|a|b|\n|-|-|\n{}",
            "x\n".repeat(writer_markdown::MAX_MARKS)
        );
        let chapter = format!("---\ntitel: A\n---\n{body}");
        let entry = format!("---\nname: N\nart: x\n---\n{body}");
        write(root, "baende/01/manuskript/a.md", &chapter);
        write(root, "almanach/orte/a.md", &entry);
        let folder = load(&dir);
        let line = |text: &str| writer_markdown::too_many_marks(text);
        assert_eq!(
            found(&folder),
            vec![
                ("almanach/orte/a.md".into(), Severity::Hint, line(&entry)),
                (
                    "baende/01/manuskript/a.md".into(),
                    Severity::Hint,
                    line(&chapter)
                ),
            ]
        );
        assert!(line(&chapter).is_some());
        assert_eq!(
            folder.messages[0].message,
            "Die Datei hat mehr als 100.000 Zeilenumbrüche und Satzzeichen, Writer liest sie als einfachen Text."
        );
        assert_eq!(
            folder.books[0].chapters[0].chapter.title.as_deref(),
            Some("A")
        );
        assert_eq!(folder.entries.len(), 1);

        // The calendar is read the same way.
        write(
            root,
            "reihe.yml",
            "titel: Muschelhafen\nkalender: almanach/zeit/kalender.md\n",
        );
        let calendar = include_str!("../../../testdaten/reich/almanach/zeit/kalender.md");
        write(root, "almanach/zeit/kalender.md", calendar);
        let below = load(&dir).calendar;
        assert!(below.is_some());
        let body = format!("{calendar}\n{body}");
        write(root, "almanach/zeit/kalender.md", &body);
        let folder = load(&dir);
        assert!(
            found(&folder).contains(&(
                "almanach/zeit/kalender.md".into(),
                Severity::Hint,
                line(&body)
            )),
            "{:?}",
            folder.messages
        );
        // Its front matter counts as below the limit.
        assert_eq!(folder.calendar, below);
    }

    #[test]
    fn a_series_larger_than_the_budget_is_read_up_to_it() {
        let dir = series();
        let root = dir.path();
        let reihe = "titel: Muschelhafen\n".len() as u64;
        let entry = "---\nname: Mole\nart: Hafen\n---\n";
        let chapter = "# Ankunft\n";
        let band = "titel: B\n";
        write(root, "baende/01/band.yml", band);
        write(root, "baende/01/manuskript/01.md", chapter);
        write(root, "baende/01/manuskript/02.md", chapter);
        write(root, "almanach/orte/mole.md", entry);
        let all = reihe + band.len() as u64 + 2 * chapter.len() as u64 + entry.len() as u64;

        let folder = load_within(root, all).expect("series");
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);
        assert_eq!(folder.entries.len(), 1);

        // One byte short: the entry, read last, is left out with a message.
        let folder = load_within(root, all - 1).expect("series");
        assert!(folder.entries.is_empty());
        assert_eq!(folder.books[0].chapters.len(), 2);
        assert_eq!(found(&folder), vec![error("almanach/orte/mole.md")]);
        assert_eq!(
            folder.messages[0].message,
            "Die Reihe ist zusammen größer als 256 MB, Writer liest diese Datei nicht mehr."
        );

        // A file that does not fit the rest is left out, a smaller one after it is read.
        let long = "# Ankunft am Hafen\n";
        let short = "# A\n";
        write(root, "baende/01/manuskript/02.md", long);
        write(root, "baende/01/manuskript/03.md", short);
        let rest = (short.len() + 1) as u64;
        let budget = reihe + band.len() as u64 + chapter.len() as u64 + rest;
        let folder = load_within(root, budget).expect("series");
        assert_eq!(
            found(&folder),
            vec![
                error("almanach/orte/mole.md"),
                error("baende/01/manuskript/02.md")
            ]
        );
        let chapters = &folder.books[0].chapters;
        assert_eq!(chapters[1].chapter, Chapter::default());
        assert_eq!(chapters.len(), 3);
        assert!(long.len() as u64 > rest && (entry.len() as u64) > 1);
    }

    #[test]
    fn chapters_without_links_give_no_links() {
        let dir = series();
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(
            dir.path(),
            "baende/01/manuskript/a.md",
            "Text ohne Verweis.\n",
        );
        write(
            dir.path(),
            "almanach/orte/a.md",
            "---\nname: A\nart: x\n---\nOrt.\n",
        );
        let folder = load(&dir);
        assert!(folder.links.is_empty(), "{:?}", folder.links);
        assert!(folder.backlinks(&folder.entries[0]).is_empty());
    }

    #[test]
    fn backlinks_leave_out_the_entry_itself_and_ambiguous_links() {
        let dir = series();
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(
            dir.path(),
            "baende/01/manuskript/a.md",
            "---\ntitel: A\n---\n[[Mole]] und [[Hafen]].\n\n[[Mole|die Mole]]\n",
        );
        write(
            dir.path(),
            "almanach/orte/mole.md",
            "---\nname: Die Mole\nart: x\n---\nDie [[mole]] liegt am [[Hafen]].\n",
        );
        for kind in ["orte", "lexikon"] {
            write(
                dir.path(),
                &format!("almanach/{kind}/hafen.md"),
                "---\nname: Hafen\nart: x\n---\n",
            );
        }
        let folder = load(&dir);
        let mole = folder
            .entries
            .iter()
            .find(|e| e.id == "mole")
            .expect("mole");
        let lines: Vec<_> = folder
            .backlinks(mole)
            .iter()
            .map(|l| (l.from.clone(), l.line))
            .collect();
        let chapter = LinkSource::Chapter {
            book: "01".to_owned(),
            file: "a.md".to_owned(),
        };
        assert_eq!(lines, [(chapter.clone(), 4), (chapter, 6)]);
        assert!(
            folder
                .entries
                .iter()
                .filter(|e| e.id == "hafen")
                .all(|e| folder.backlinks(e).is_empty())
        );
        let hints: Vec<_> = folder
            .messages
            .iter()
            .map(|m| (m.path.to_str().expect("utf-8").replace('\\', "/"), m.line))
            .collect();
        assert_eq!(
            hints,
            [
                ("almanach/orte/mole.md".to_owned(), Some(5)),
                ("baende/01/manuskript/a.md".to_owned(), Some(4)),
            ]
        );
        assert!(folder.messages.iter().all(|m| {
            m.severity == Severity::Hint
                && m.message
                    .ends_with("orte/hafen, lexikon/hafen. Writer zählt ihn bei keinem.")
        }));
    }

    #[test]
    fn hints_about_ambiguous_links_keep_to_the_limit_of_a_file() {
        let dir = series();
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(
            dir.path(),
            "baende/01/manuskript/a.md",
            "[[Hafen]]\n".repeat(MAX_MESSAGES + 50),
        );
        for i in 0..SHOWN_MATCHES + 2 {
            write(
                dir.path(),
                &format!("almanach/lexikon/hafen-{i}.md"),
                "---\nname: Hafen\n---\n",
            );
        }
        let folder = load(&dir);
        assert_eq!(folder.links.len(), MAX_MESSAGES + 50);
        assert_eq!(folder.messages.len(), MAX_MESSAGES + 1);
        assert_eq!(
            folder.messages[0].message,
            "Der Verweis [[Hafen]] passt zu mehreren Einträgen: lexikon/hafen-0, lexikon/hafen-1, lexikon/hafen-2, lexikon/hafen-3, lexikon/hafen-4 und 2 weitere. Writer zählt ihn bei keinem."
        );
        assert_eq!(folder.messages[MAX_MESSAGES].message, OMITTED);
    }

    #[test]
    fn the_hint_about_an_ambiguous_link_shortens_the_name() {
        let dir = series();
        let name = format!("{}\u{202e}", "x".repeat(60));
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(
            dir.path(),
            "baende/01/manuskript/a.md",
            format!("[[{name}]]\n"),
        );
        for kind in ["orte", "lexikon"] {
            write(
                dir.path(),
                &format!("almanach/{kind}/x.md"),
                format!("---\nname: {name}\nart: y\n---\n"),
            );
        }
        let folder = load(&dir);
        let hint = &folder.messages[0].message;
        assert!(
            hint.starts_with(&format!("Der Verweis [[{}…]]", "x".repeat(40))),
            "{hint}"
        );
        assert!(!hint.contains('\u{202e}'), "{hint}");
    }

    /// Far above the limit on marks such a line is read as plain text, which must take no
    /// long either.
    #[test]
    fn a_long_line_of_links_above_the_limit_on_marks_loads_fast() {
        let dir = series();
        let line = "[[a]] ".repeat(600_000);
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(dir.path(), "baende/01/manuskript/a.md", &line);
        write(
            dir.path(),
            "almanach/orte/a.md",
            format!("---\nname: A\nart: x\n---\n{line}"),
        );
        let start = std::time::Instant::now();
        let folder = load(&dir);
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
        // Above the limit on marks both are read as plain text.
        assert_eq!(folder.messages.len(), 2, "{:?}", folder.messages);
        assert!(
            folder.messages.iter().all(|m| m.severity == Severity::Hint),
            "{:?}",
            folder.messages
        );
        assert_eq!(folder.entries.len(), 1);
    }

    #[test]
    fn text_that_is_not_utf8_is_refused() {
        let dir = series();
        write(dir.path(), "reihe.yml", b"titel: \xff\n");
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(dir.path(), "baende/01/manuskript/a.md", b"\xff");
        write(dir.path(), "almanach/orte/a.md", b"\xff");
        let folder = load(&dir);
        assert_eq!(folder.series, None);
        assert_eq!(folder.books[0].chapters.len(), 1);
        assert!(folder.entries.is_empty());
        assert_eq!(
            found(&folder),
            vec![
                error("almanach/orte/a.md"),
                error("baende/01/manuskript/a.md"),
                error("reihe.yml")
            ]
        );
        assert!(folder.messages.iter().all(|m| m.message.contains("UTF-8")));
    }

    #[test]
    fn what_is_not_loaded_gets_a_hint() {
        let dir = series();
        let root = dir.path();
        write(root, "almanach/lose.md", "---\nname: L\n---\n");
        write(root, "almanach/tiere/a.md", "---\nname: A\n---\n");
        write(root, "almanach/orte/alt/a.md", "---\nname: A\n---\n");
        write(root, "baende/01/band.yml", "titel: B\n");
        write(root, "baende/01/manuskript/teil/a.md", "Text.\n");
        let folder = load(&dir);
        assert!(folder.entries.is_empty());
        assert!(folder.books[0].chapters.is_empty());
        assert_eq!(
            found(&folder),
            vec![
                hint("almanach/lose.md"),
                hint("almanach/orte/alt"),
                hint("almanach/tiere"),
                hint("baende/01/manuskript/teil"),
            ]
        );
        assert!(
            folder
                .messages
                .iter()
                .all(|m| m.message.contains("nicht geladen"))
        );
    }

    /// Path of every file and folder below `root` with modification time and content.
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, (SystemTime, Option<Vec<u8>>)> {
        let mut all = BTreeMap::new();
        let mut folders = vec![root.to_owned()];
        while let Some(folder) = folders.pop() {
            let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).expect("time");
            all.insert(folder.clone(), (modified(&folder), None));
            for item in fs::read_dir(&folder).expect("list") {
                let path = item.expect("item").path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let content = fs::read(&path).expect("content");
                    all.insert(path.clone(), (modified(&path), Some(content)));
                }
            }
        }
        all
    }

    #[test]
    fn writes_nothing_and_passes_over_a_vault() {
        let dir = series();
        let root = dir.path();
        write(root, "baende/01/band.yml", "titel: B\n");
        write(root, "baende/01/notizen.md", "---\ntitel: [a]\n---\n");
        write(
            root,
            "baende/01/manuskript/a.md",
            "---\ntitel: A\n---\n[[A]], [[orte/a|A]] und [[Notiz]].\n",
        );
        write(root, "baende/01/manuskript/karte.png", b"\x89PNG");
        write(root, "baende/01/manuskript/.entwurf.md", b"\xff");
        write(root, "baende/.papierkorb/band.yml", "x: [\n");
        write(root, "almanach/.trash/a.md", b"\xff");
        write(root, "almanach/orte/a.md", "---\nname: A\nart: x\n---\n");
        write(root, "almanach/orte/._a.md", b"\xff");
        write(root, "almanach/orte/bild.jpg", b"\xff");
        write(root, "almanach/titel.png", b"\xff");
        write(root, "almanach/zeit/kalender.md", b"\xff");
        write(root, ".obsidian/app.json", "{}");
        write(root, ".obsidian/workspace.md", b"\xff");
        write(root, "ausgabe/band.md", b"\xff");
        write(root, "LIESMICH.md", "Notiz.\n");
        let before = snapshot(root);
        let folder = load(&dir);
        assert!(folder.messages.is_empty(), "{:?}", folder.messages);
        assert_eq!(folder.books.len(), 1);
        assert_eq!(folder.books[0].chapters.len(), 1);
        assert_eq!(folder.entries.len(), 1);
        let targets: Vec<_> = folder
            .links
            .iter()
            .map(|l| (l.target.as_str(), l.resolved.clone()))
            .collect();
        let a = Resolution::Entry {
            kind: EntryKind::Place,
            id: "a".to_owned(),
        };
        assert_eq!(
            targets,
            [
                ("A", a.clone()),
                ("orte/a", a),
                ("Notiz", Resolution::Missing)
            ]
        );
        assert_eq!(folder.backlinks(&folder.entries[0]).len(), 2);
        assert_eq!(snapshot(root), before);
    }

    #[test]
    fn an_entry_that_is_not_loaded_brings_no_links() {
        let dir = series();
        write(
            dir.path(),
            "almanach/orte/x.md",
            "---\nname: X\nart: y\n---\n",
        );
        // Without `name` the entry is not loaded.
        write(
            dir.path(),
            "almanach/orte/kaputt.md",
            "---\nart: y\n---\n[[X]]\n",
        );
        let folder = load(&dir);
        assert_eq!(folder.entries.len(), 1);
        assert!(folder.links.is_empty(), "{:?}", folder.links);
        assert!(folder.backlinks(&folder.entries[0]).is_empty());
        assert!(folder.messages.iter().any(
            |m| m.path == Path::new("almanach/orte/kaputt.md") && m.severity == Severity::Error
        ));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::symlink;

        let outside = series();
        write(outside.path(), "a.md", "---\nname: A\ntitel: A\n---\n");
        write(outside.path(), "band/band.yml", "titel: Fremd\n");
        let away = outside.path();

        let dir = series();
        let root = dir.path();
        write(root, "baende/01/manuskript/echt.md", "Text.\n");
        fs::create_dir_all(root.join("baende/03")).expect("folder");
        fs::create_dir_all(root.join("almanach/orte")).expect("folder");
        let link = |from: &Path, to: &str| symlink(from, root.join(to)).expect("link");
        link(&away.join("band/band.yml"), "baende/01/band.yml");
        link(&away.join("a.md"), "baende/01/manuskript/fern.md");
        link(&away.join("band"), "baende/02");
        link(away, "baende/03/manuskript");
        link(&away.join("a.md"), "almanach/orte/fern.md");
        link(away, "almanach/figuren");
        fs::remove_file(root.join("reihe.yml")).expect("remove");
        link(&away.join("reihe.yml"), "reihe.yml");
        write(root, "baende/03/band.yml", "titel: Drei\n");

        let folder = load(&dir);
        assert_eq!(folder.series, None);
        assert!(folder.entries.is_empty());
        let books: Vec<_> = folder
            .books
            .iter()
            .map(|b| (b.folder.as_str(), b.book.is_some(), b.chapters.len()))
            .collect();
        assert_eq!(books, vec![("01", false, 1), ("03", true, 0)]);
        assert_eq!(
            found(&folder),
            vec![
                hint("almanach/figuren"),
                hint("almanach/orte/fern.md"),
                error("baende/01/band.yml"),
                hint("baende/01/manuskript/fern.md"),
                hint("baende/02"),
                hint("baende/03/manuskript"),
                error("reihe.yml"),
            ]
        );
        assert!(
            folder
                .messages
                .iter()
                .all(|m| m.message.starts_with("Verknüpfung"))
        );

        // Folders of the layout as links, and the series folder itself.
        let other = series();
        symlink(away, other.path().join("almanach")).expect("link");
        symlink(away, other.path().join("baende")).expect("link");
        assert_eq!(found(&load(&other)), vec![hint("almanach"), hint("baende")]);
        symlink(other.path(), root.join("verweis")).expect("link");
        assert!(load_series(&root.join("verweis")).is_ok());
    }

    /// A chapter that is a second name of a file outside the series is not read: neither
    /// by `read_text` nor by loading, which names the reason and keeps the chapter.
    #[cfg(unix)]
    #[test]
    fn a_file_with_a_second_name_is_not_read() {
        use super::{ReadRefused, SECOND_NAME, read_text};

        let outside = TempDir::new().expect("temp folder");
        let private = outside.path().join("privat.md");
        fs::write(&private, "---\ntitel: Geheim\n---\nPrivat.\n").expect("file");
        let dir = series();
        let root = dir.path();
        write(root, "baende/01/band.yml", "titel: Eins\n");
        write(root, "baende/01/manuskript/01-a.md", "Text.\n");
        let path = Path::new("baende/01/manuskript/01-a.md");
        fs::remove_file(root.join(path)).expect("remove");
        if fs::hard_link(&private, root.join(path)).is_err() {
            // Another volume; nothing to test.
            return;
        }
        assert!(matches!(
            read_text(root, path, 100),
            Err(ReadRefused::SecondName)
        ));

        let folder = load(&dir);
        assert_eq!(found(&folder), vec![error("baende/01/manuskript/01-a.md")]);
        assert_eq!(
            folder.messages[0].message, SECOND_NAME,
            "{:?}",
            folder.messages
        );
        let chapters = &folder.books[0].chapters;
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].chapter.title, None);
        assert_eq!(chapters[0].words, 0);
    }

    #[cfg(unix)]
    #[test]
    fn pipes_are_not_opened() {
        let dir = series();
        fs::create_dir_all(dir.path().join("almanach/orte")).expect("folder");
        let made = std::process::Command::new("mkfifo")
            .arg(dir.path().join("almanach/orte/a.md"))
            .status()
            .expect("mkfifo");
        assert!(made.success());
        let folder = load(&dir);
        assert_eq!(found(&folder), vec![error("almanach/orte/a.md")]);
        assert!(folder.messages[0].message.starts_with("Keine gewöhnliche"));
    }

    /// What loading has seen as a file may be swapped before it is read: `read_text`
    /// itself refuses a link or a pipe, without waiting at the pipe.
    #[cfg(unix)]
    #[test]
    fn read_text_refuses_a_link_and_a_pipe_put_in_place() {
        use std::os::unix::fs::symlink;

        use super::{ReadRefused, read_text};

        let outside = series();
        write(outside.path(), "fremd.md", "Fremd.\n");
        let dir = series();
        let root = dir.path();
        write(root, "baende/01/manuskript/a.md", "Text.\n");
        let path = Path::new("baende/01/manuskript/a.md");
        assert_eq!(read_text(root, path, 100).expect("text"), "Text.\n");
        assert!(matches!(
            read_text(root, path, 3),
            Err(ReadRefused::TooLarge)
        ));

        fs::remove_file(root.join(path)).expect("remove");
        symlink(outside.path().join("fremd.md"), root.join(path)).expect("link");
        assert!(matches!(read_text(root, path, 100), Err(ReadRefused::Link)));

        fs::remove_file(root.join(path)).expect("remove");
        let made = std::process::Command::new("mkfifo")
            .arg(root.join(path))
            .status()
            .expect("mkfifo");
        assert!(made.success());
        // Without a limit a blocking open would hang the test instead of failing it.
        let (send, receive) = std::sync::mpsc::channel();
        let owned = root.to_path_buf();
        std::thread::spawn(move || {
            let refused = matches!(
                read_text(&owned, Path::new("baende/01/manuskript/a.md"), 100),
                Err(ReadRefused::NotPlainFile)
            );
            let _ = send.send(refused);
        });
        let refused = receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("opening a pipe must not block");
        assert!(refused);
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_read_is_an_error() {
        use std::os::unix::fs::PermissionsExt;

        let dir = series();
        let root = dir.path();
        write(root, "almanach/orte/a.md", "---\nname: A\n---\n");
        write(root, "baende/01/band.yml", "titel: B\n");
        write(root, "baende/01/manuskript/a.md", "Text.\n");
        let mode = |path: &str, mode: u32| {
            fs::set_permissions(root.join(path), fs::Permissions::from_mode(mode))
                .expect("permissions");
        };
        mode("almanach/orte", 0o000);
        mode("baende/01/manuskript/a.md", 0o000);
        // Nothing can be locked away from the superuser.
        if fs::read_dir(root.join("almanach/orte")).is_ok() {
            mode("almanach/orte", 0o755);
            return;
        }
        let folder = load(&dir);
        mode("almanach/orte", 0o755);
        assert_eq!(
            found(&folder),
            vec![error("almanach/orte"), error("baende/01/manuskript/a.md")]
        );
        assert_eq!(
            folder.messages[0].message,
            "Der Ordner ist nicht lesbar: keine Berechtigung."
        );
        assert_eq!(folder.books[0].chapters[0].chapter, Chapter::default());

        mode("", 0o000);
        let locked = load_series(root);
        mode("", 0o755);
        assert_eq!(locked, Err(LoadError::Read("keine Berechtigung".into())));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn name_that_is_not_utf8_gets_a_hint() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = series();
        let folder = dir.path().join("almanach/orte");
        fs::create_dir_all(&folder).expect("folder");
        fs::write(folder.join(OsStr::from_bytes(b"\xff.md")), "x").expect("file");
        let loaded = load(&dir);
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.messages[0].severity, Severity::Hint);
        assert!(loaded.messages[0].message.contains("UTF-8"));
    }

    #[test]
    fn message_shows_the_path_with_slashes_and_without_breaks() {
        let mut message = Message {
            path: ["baende", "a\nb\u{202e}", "band.yml"].iter().collect(),
            severity: Severity::Error,
            line: None,
            column: None,
            field: None,
            message: "Text.".into(),
        };
        assert_eq!(message.to_string(), "baende/a b /band.yml: Text.");
        message.line = Some(3);
        assert_eq!(message.to_string(), "baende/a b /band.yml: Zeile 3: Text.");
        message.field = Some("titel".into());
        assert_eq!(
            message.to_string(),
            "baende/a b /band.yml: Zeile 3, Feld `titel`: Text."
        );
    }

    #[test]
    fn digits_are_compared_as_numbers() {
        let long = "9".repeat(40);
        let longer = format!("1{}", "0".repeat(40));
        for (a, b) in [
            ("2-a", "10-a"),
            ("a", "a-2"),
            ("a-2", "a-10"),
            ("a2b", "a2c"),
            ("1", "01x"),
            ("01", "1"),
            ("9", "a"),
            ("a", "B"),
            ("anhang", "Prolog"),
            ("Anhang", "anhang"),
            ("a1", "A2"),
            ("Kapitel 9", "kapitel 10"),
            ("x007", "x7"),
            ("Z", "ä"),
            (long.as_str(), longer.as_str()),
        ] {
            assert_eq!(natural(a, b), Ordering::Less, "{a} {b}");
            assert_eq!(natural(b, a), Ordering::Greater, "{b} {a}");
        }
        assert_eq!(natural("a1", "a1"), Ordering::Equal);
    }

    #[test]
    fn names_are_ordered_whole_and_without_case() {
        let dir = series();
        for file in ["Prolog.md", "kapitel.md", "anhang.md", "kapitel-2.md"] {
            write(dir.path(), &format!("baende/01/manuskript/{file}"), "x");
        }
        write(dir.path(), "baende/01/band.yml", "titel: B\n");
        write(dir.path(), "baende/teil.b/band.yml", "titel: Z\n");
        write(dir.path(), "baende/Teil-c/band.yml", "titel: Y\n");
        write(dir.path(), "baende/teil-a/band.yml", "titel: Y\n");
        let folder = load(&dir);
        let books: Vec<_> = folder.books.iter().map(|b| b.folder.as_str()).collect();
        assert_eq!(books, vec!["01", "teil-a", "Teil-c", "teil.b"]);
        let files: Vec<_> = folder.books[0]
            .chapters
            .iter()
            .map(|c| c.file.as_str())
            .collect();
        // As in the file tree, `-` comes before the `.` of the extension.
        assert_eq!(
            files,
            vec!["anhang.md", "kapitel-2.md", "kapitel.md", "Prolog.md"]
        );
    }
}
