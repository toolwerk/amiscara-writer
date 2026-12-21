//! Snapshots and named versions of a series, and their comparison.
//!
//! A snapshot is a folder under `fassungen/` in the series folder. It holds unchanged
//! copies of the files of its scope (a chapter, a book or the whole series) at the paths
//! they have in the series, and a `fassung.yml` that says what it is. A named version is
//! a snapshot with a name. The files of the author are never changed; the loader of the
//! series passes `fassungen/` over. The layout is described for authors in
//! `docs/format.md`.
//!
//! [`create`] makes a snapshot, [`list`] reads the ones there are, [`compare`] says which
//! files differ between two sides (a snapshot or the current state) and [`diff`] how one
//! of them differs. [`restore`] writes the files of a snapshot back into the series, after
//! a snapshot of what is there now, and [`delete`] removes a snapshot. Only [`restore`]
//! changes files of the author, and it removes none.
//!
//! Identifiers are English, YAML keys and messages German.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use chrono::NaiveDateTime;
use writer_core::{DirEntryKind, OpenDir, OpenRefusal, SECOND_NAME_MESSAGE, WriteRefusal};
use writer_model::{
    ALMANAC, BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, yaml_quoted as quoted,
};

/// Folder of the snapshots in the series folder.
pub const VERSIONS: &str = "fassungen";
/// File in a snapshot folder that describes it.
pub const VERSION_FILE: &str = "fassung.yml";
/// A longer name is refused, in characters.
pub const MAX_NAME_CHARS: usize = 80;
/// A longer `fassung.yml` is not read, in bytes.
pub const MAX_VERSION_FILE_BYTES: u64 = 64 * 1024;

const SERIES_FILE: &str = "reihe.yml";
const BOOK_FILE: &str = "band.yml";
/// Start of the folder a snapshot is written to until it is whole.
const UNFINISHED: &str = ".neu-";
/// Start of the folder a snapshot is moved to while it is deleted.
const DELETING: &str = ".weg-";
/// A folder of [`UNFINISHED`] or [`DELETING`] left unchanged this long, with everything
/// in it, is a leftover of a run that broke off. Long enough that a snapshot another
/// device is still writing, brought in late by a paused sync, is not taken for one.
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// End of the file a restored file is written to until it is whole; its name starts
/// with a dot.
const RESTORING: &str = ".wiederherstellen";
/// Name of the snapshot [`restore`] makes of the current state before it writes.
pub const BACKUP_NAME: &str = "Vor Wiederherstellung";
/// [`MAX_SERIES_BYTES`] in megabytes, for messages.
const MAX_SERIES_MB: u64 = MAX_SERIES_BYTES / (1024 * 1024);
/// Folders below `almanach/` deeper than this are not copied.
const MAX_ALMANAC_DEPTH: usize = 16;
/// How deep [`newest_change`] looks into a leftover folder. The deepest file Writer
/// writes into a snapshot lies under `almanach/` and [`MAX_ALMANAC_DEPTH`] folders; a
/// few levels more leave room. A leftover deeper than this is not Writer's and stays.
const MAX_LEFTOVER_DEPTH: usize = MAX_ALMANAC_DEPTH + 4;
const CREATED_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";
/// A diff of two files takes no longer; after that it gets coarser instead.
const DIFF_TIMEOUT: Duration = Duration::from_secs(2);
/// A diff has no more lines than this; the rest is cut off.
pub const MAX_DIFF_LINES: usize = 5000;

/// What a snapshot holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// `reihe.yml`, every book and the texts of the almanac.
    Series,
    /// `band.yml` and the chapters of the book folder `book` under `baende/`.
    Book { book: String },
    /// The chapter file `file` in `manuskript/` of the book folder `book`.
    Chapter { book: String, file: String },
}

/// A snapshot under `fassungen/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Name of its folder under `fassungen/`.
    pub id: String,
    /// The name the author gave it; `None` for a plain snapshot.
    pub name: Option<String>,
    pub scope: Scope,
    /// When it was made, in the local time of the machine that made it.
    pub created: NaiveDateTime,
    /// How many files of the series it holds.
    pub files: usize,
}

/// What [`restore`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// The snapshot of the state before; `None` if nothing was written or there was
    /// nothing to hold.
    pub backup: Option<Snapshot>,
    /// How many files were written. Files that already held the content of the snapshot
    /// do not count.
    pub restored: usize,
    /// How many files of the scope the series has that the snapshot does not; they are
    /// left as they are. Always 0 for a single file.
    pub left: usize,
}

/// One side of a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Side {
    /// The files of the series as they are now.
    Current,
    /// The snapshot with this id.
    Snapshot(String),
}

/// How a file differs between the older and the newer side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// On both sides, with different content.
    Changed,
    /// Only on the newer side.
    Added,
    /// Only on the older side.
    Removed,
}

/// A file that differs between two sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Relative to the series folder, parts joined with `/`.
    pub path: String,
    pub kind: ChangeKind,
}

/// The files that differ between two sides, within the scope both share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// The scope both sides share; only its files were compared.
    pub scope: Scope,
    /// In the order of their paths.
    pub changes: Vec<FileChange>,
    /// How many files are the same on both sides.
    pub unchanged: usize,
}

/// What a line of a diff is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// On both sides.
    Same,
    /// Only on the older side.
    Removed,
    /// Only on the newer side.
    Added,
}

/// A piece of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    /// Whether this piece is what changed within the line.
    pub emphasized: bool,
}

/// A line of a diff, or the lines left out between two changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    /// `lines` lines that are the same on both sides are left out here.
    Gap { lines: usize },
    /// A line without its line break.
    Line { kind: LineKind, parts: Vec<Part> },
    /// The diff has more than [`MAX_DIFF_LINES`] lines and ends here.
    Truncated,
    /// The two sides differ only in their line endings (`\r\n` or `\n`, or one at the
    /// very end); the lines themselves are the same.
    LineEndingsOnly,
}

/// Why a snapshot cannot be made, read or compared. `Display` is German, for the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionError {
    /// What was asked for makes no sense: a bad name, an empty scope, sides that share
    /// nothing.
    Invalid(String),
    /// There is no snapshot with this id.
    Missing(String),
    /// A file or folder cannot be read.
    Read(String),
    /// The snapshot cannot be written; nothing of it is left behind.
    Write(String),
    /// A file could not be written back. Files written before it stay restored; what
    /// they held is in the snapshot made before.
    Restore(String),
    /// The snapshot could not be removed, or not all of it: the text says which, in
    /// full.
    Delete(String),
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(reason) => f.write_str(reason),
            Self::Missing(id) => write!(f, "Die Fassung „{id}“ gibt es nicht (mehr)."),
            Self::Read(reason) => write!(f, "Lesen fehlgeschlagen: {reason}"),
            Self::Write(reason) => write!(f, "Die Fassung wurde nicht angelegt: {reason}"),
            Self::Restore(reason) => write!(f, "Wiederherstellen fehlgeschlagen: {reason}"),
            Self::Delete(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for VersionError {}

fn invalid(reason: impl Into<String>) -> VersionError {
    VersionError::Invalid(reason.into())
}

fn read_error(path: &Path, e: &io::Error) -> VersionError {
    VersionError::Read(format!("{}: {e}", path.display()))
}

fn write_error(path: &Path, e: &io::Error) -> VersionError {
    VersionError::Write(format!("{}: {e}", path.display()))
}

/// Whether `name` is one plain part of a path that does not start with a dot.
fn is_single(name: &str) -> bool {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\0']) {
        return false;
    }
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

impl Scope {
    fn check(&self) -> Result<(), VersionError> {
        let ok = match self {
            Self::Series => true,
            Self::Book { book } => is_single(book),
            Self::Chapter { book, file } => is_single(book) && is_single(file),
        };
        if ok {
            Ok(())
        } else {
            Err(invalid("Band oder Kapitel haben keinen gültigen Namen."))
        }
    }

    /// The scope both share, the narrower of the two; `None` if they share nothing.
    fn common(&self, other: &Self) -> Option<Self> {
        match (self, other) {
            (Self::Series, scope) | (scope, Self::Series) => Some(scope.clone()),
            (Self::Book { book: a }, Self::Book { book: b }) => (a == b).then(|| self.clone()),
            (Self::Book { book: a }, chapter @ Self::Chapter { book: b, .. })
            | (chapter @ Self::Chapter { book: b, .. }, Self::Book { book: a }) => {
                (a == b).then(|| chapter.clone())
            }
            (Self::Chapter { .. }, Self::Chapter { .. }) => (self == other).then(|| self.clone()),
        }
    }
}

/// Opens the series folder `root` once; every file of the series and of `fassungen/` is
/// reached from it without following a link (see [`OpenDir`]). `root` itself may be a
/// link.
fn open_series(root: &Path) -> Result<OpenDir, VersionError> {
    OpenDir::below(root, Path::new("")).map_err(|refusal| series_error(root, refusal))
}

fn series_error(root: &Path, refusal: OpenRefusal) -> VersionError {
    match refusal {
        OpenRefusal::Unreadable(e) if e.kind() != io::ErrorKind::NotFound => read_error(root, &e),
        _ => VersionError::Read(format!(
            "{}: Der Reihenordner ist nicht da.",
            root.display()
        )),
    }
}

fn versions_link() -> VersionError {
    invalid(format!(
        "„{VERSIONS}“ ist eine Verknüpfung, Writer legt dort nichts ab und liest dort nichts."
    ))
}

/// `fassungen/` of the open series folder, `None` if it is not there. A link there is
/// refused: Writer follows no link out of the series, as the loader does not either.
fn versions_of(root: &OpenDir) -> Result<Option<OpenDir>, VersionError> {
    let path = root.path().join(VERSIONS);
    match root.folder(VERSIONS) {
        Ok(versions) => Ok(Some(versions)),
        Err(OpenRefusal::Link) => Err(versions_link()),
        Err(OpenRefusal::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(OpenRefusal::Unreadable(e)) => Err(read_error(&path, &e)),
        Err(_) => Err(VersionError::Read(format!(
            "{}: Das ist kein Ordner.",
            path.display()
        ))),
    }
}

/// The folder part of `relative` and its file name, if the name is valid UTF-8.
fn split(relative: &Path) -> Option<(&Path, &str)> {
    Some((relative.parent()?, relative.file_name()?.to_str()?))
}

/// Reads the file `relative` below `base`, at most `limit` bytes, without following a
/// link on the way or at the file.
fn read_file(base: &OpenDir, relative: &Path, limit: u64) -> Result<Vec<u8>, OpenRefusal> {
    let (way, name) = split(relative).ok_or(OpenRefusal::NotPlainFile)?;
    base.folder_below(way)?.read(name, limit)
}

/// The error for a file `relative` below `base` that cannot be read: gone (also a link
/// or no plain file now), a second name, or the error of the system.
fn unreadable(base: &OpenDir, relative: &Path, refusal: OpenRefusal) -> VersionError {
    let path = base.path().join(relative);
    match refusal {
        OpenRefusal::Unreadable(e) if e.kind() != io::ErrorKind::NotFound => read_error(&path, &e),
        OpenRefusal::SecondName => {
            VersionError::Read(format!("{}: {SECOND_NAME_MESSAGE}", path.display()))
        }
        _ => VersionError::Read(format!("{}: Die Datei ist nicht mehr da.", path.display())),
    }
}

/// The folder `way` below `dir`, each missing part made on the way; a link or anything
/// else that is no folder is refused.
fn make_dirs(dir: &OpenDir, way: &Path) -> Result<OpenDir, WriteRefusal> {
    let mut current = dir.try_clone().map_err(WriteRefusal::Failed)?;
    for part in way.components() {
        let Component::Normal(part) = part else {
            return Err(WriteRefusal::NotPlainFile);
        };
        let part = part.to_str().ok_or(WriteRefusal::NotPlainFile)?;
        current = current.create_folder(part, false)?;
    }
    Ok(current)
}

/// What a [`WriteRefusal`] means for a message.
fn refusal_error(refusal: WriteRefusal) -> io::Error {
    match refusal {
        WriteRefusal::Link => io::Error::other("Dort liegt eine Verknüpfung"),
        WriteRefusal::NotPlainFile => io::Error::other("Dort liegt kein Ordner"),
        WriteRefusal::Failed(e) => e,
    }
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The names in `folder` that do not start with a dot and are valid UTF-8, with what
/// lies there.
fn children(folder: &OpenDir) -> Result<Vec<(String, DirEntryKind)>, VersionError> {
    let mut names = folder
        .entries()
        .map_err(|e| read_error(folder.path(), &e))?;
    names.retain(|(name, _)| !name.starts_with('.'));
    Ok(names)
}

/// The opened folder at `path`, `None` if nothing, a link or no folder lies there. A
/// folder Writer may not read is an error, so that no snapshot misses it unnoticed.
fn present(
    opened: Result<OpenDir, OpenRefusal>,
    path: &Path,
) -> Result<Option<OpenDir>, VersionError> {
    match opened {
        Ok(folder) => Ok(Some(folder)),
        Err(OpenRefusal::Unreadable(e))
            if !matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Err(read_error(path, &e))
        }
        Err(_) => Ok(None),
    }
}

/// Collects the files of a scope below `base`, which is the series folder or a snapshot
/// folder: both have the same layout. Paths are relative to `base`. Links are never
/// followed or taken.
struct Collector<'a> {
    base: &'a OpenDir,
    files: BTreeSet<PathBuf>,
}

impl Collector<'_> {
    /// The folder `relative` below the base, if it is a plain folder all the way.
    fn folder(&self, relative: &Path) -> Result<Option<OpenDir>, VersionError> {
        present(
            self.base.folder_below(relative),
            &self.base.path().join(relative),
        )
    }

    /// Takes `relative` if its last part is a plain file in `folder`.
    fn file(&mut self, folder: &OpenDir, relative: PathBuf) {
        let plain = split(&relative)
            .is_some_and(|(_, name)| matches!(folder.kind(name), Ok(Some(DirEntryKind::File))));
        if plain {
            self.files.insert(relative);
        }
    }

    fn book(&mut self, book: &str) -> Result<(), VersionError> {
        let relative = Path::new(BOOKS).join(book);
        let Some(folder) = self.folder(&relative)? else {
            return Ok(());
        };
        self.file(&folder, relative.join(BOOK_FILE));
        let Some(manuscript) = present(folder.folder(MANUSCRIPT), &folder.path().join(MANUSCRIPT))?
        else {
            return Ok(());
        };
        for (name, kind) in children(&manuscript)? {
            let chapter = relative.join(MANUSCRIPT).join(name);
            if kind == DirEntryKind::File && has_extension(&chapter, &["md"]) {
                self.files.insert(chapter);
            }
        }
        Ok(())
    }

    fn almanac(
        &mut self,
        folder: &OpenDir,
        relative: &Path,
        depth: usize,
    ) -> Result<(), VersionError> {
        if depth > MAX_ALMANAC_DEPTH {
            return Ok(());
        }
        for (name, kind) in children(folder)? {
            let child = relative.join(&name);
            match kind {
                DirEntryKind::Folder => {
                    if let Some(inner) = present(folder.folder(&name), &folder.path().join(&name))?
                    {
                        self.almanac(&inner, &child, depth + 1)?;
                    }
                }
                DirEntryKind::File if has_extension(&child, &["md", "yml", "yaml"]) => {
                    self.files.insert(child);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn scope(&mut self, scope: &Scope) -> Result<(), VersionError> {
        match scope {
            Scope::Chapter { book, file } => {
                let manuscript = Path::new(BOOKS).join(book).join(MANUSCRIPT);
                if let Some(folder) = self.folder(&manuscript)? {
                    self.file(&folder, manuscript.join(file));
                }
            }
            Scope::Book { book } => self.book(book)?,
            Scope::Series => {
                let base = self.base;
                self.file(base, PathBuf::from(SERIES_FILE));
                if let Some(books) = self.folder(Path::new(BOOKS))? {
                    for (book, _) in children(&books)? {
                        self.book(&book)?;
                    }
                }
                if let Some(almanac) = self.folder(Path::new(ALMANAC))? {
                    self.almanac(&almanac, Path::new(ALMANAC), 0)?;
                }
            }
        }
        Ok(())
    }
}

fn files_of(base: &OpenDir, scope: &Scope) -> Result<BTreeSet<PathBuf>, VersionError> {
    let mut collector = Collector {
        base,
        files: BTreeSet::new(),
    };
    collector.scope(scope)?;
    Ok(collector.files)
}

/// `name` as the author typed it, ready to store: trimmed, `None` if nothing is left.
///
/// # Errors
///
/// `Invalid` if it is longer than [`MAX_NAME_CHARS`] or holds a line break or another
/// control character.
pub fn clean_name(name: Option<&str>) -> Result<Option<String>, VersionError> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(invalid(format!(
            "Der Name ist zu lang, höchstens {MAX_NAME_CHARS} Zeichen."
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(invalid(
            "Der Name darf keinen Zeilenumbruch und keine Steuerzeichen enthalten.",
        ));
    }
    Ok(Some(name.to_owned()))
}

/// `name` for a folder name: lower case letters and digits of ASCII, German umlauts
/// written out, everything else a hyphen, at most 40 characters.
fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => slug.push(c),
            'ä' => slug.push_str("ae"),
            'ö' => slug.push_str("oe"),
            'ü' => slug.push_str("ue"),
            'ß' => slug.push_str("ss"),
            _ if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
            _ => {}
        }
    }
    slug.truncate(40);
    slug.trim_end_matches('-').to_owned()
}

fn version_file(snapshot: &Snapshot) -> String {
    let mut text = String::new();
    if let Some(name) = &snapshot.name {
        text.push_str(&format!("name: {}\n", quoted(name)));
    }
    match &snapshot.scope {
        Scope::Series => text.push_str("umfang: reihe\n"),
        Scope::Book { book } => {
            text.push_str(&format!("umfang: band\nband: {}\n", quoted(book)));
        }
        Scope::Chapter { book, file } => text.push_str(&format!(
            "umfang: kapitel\nband: {}\nkapitel: {}\n",
            quoted(book),
            quoted(file)
        )),
    }
    text.push_str(&format!(
        "erstellt: {}\ndateien: {}\n",
        quoted(&snapshot.created.format(CREATED_FORMAT).to_string()),
        snapshot.files
    ));
    text
}

/// The value of a line of `fassung.yml` after the colon: plain, or in double or single
/// quotes. `None` if it is not one of these.
fn scalar(value: &str) -> Option<String> {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => match chars.next()? {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    // Every escape `writer_model::yaml_quoted` writes.
                    escape @ ('u' | 'U') => {
                        let digits = if escape == 'u' { 4 } else { 8 };
                        let code: String = chars.by_ref().take(digits).collect();
                        if code.len() != digits || !code.chars().all(|c| c.is_ascii_hexdigit()) {
                            return None;
                        }
                        out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
                    }
                    _ => return None,
                },
                c => out.push(c),
            }
        }
        let rest = chars.as_str().trim_start();
        return (rest.is_empty() || rest.starts_with('#')).then_some(out);
    }
    if let Some(rest) = value.strip_prefix('\'') {
        let inner = rest.strip_suffix('\'')?;
        if inner.replace("''", "").contains('\'') {
            return None;
        }
        return Some(inner.replace("''", "'"));
    }
    // Plain: up to a comment, which starts with a blank and `#`.
    let value = value.find(" #").map_or(value, |at| value[..at].trim_end());
    Some(value.to_owned())
}

/// The fields of a `fassung.yml`. Writer reads only what it writes itself: one
/// `schluessel: wert` per line, empty lines and lines with `#` at the start aside. Of
/// two equal keys the first counts. `None` if a line is anything else, so that no
/// nested or referring YAML is ever followed.
fn fields(text: &str) -> Option<Vec<(String, String)>> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(':')?;
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        let value = scalar(value)?;
        if !fields.iter().any(|(k, _)| k == key) {
            fields.push((key.to_owned(), value));
        }
    }
    Some(fields)
}

/// Reads the text of a `fassung.yml`; `None` if it does not describe a snapshot.
fn parse_version_file(id: &str, text: &str) -> Option<Snapshot> {
    let fields = fields(text)?;
    let field = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.clone())
    };
    let scope = match field("umfang")?.as_str() {
        "reihe" => Scope::Series,
        "band" => Scope::Book {
            book: field("band")?,
        },
        "kapitel" => Scope::Chapter {
            book: field("band")?,
            file: field("kapitel")?,
        },
        _ => return None,
    };
    scope.check().ok()?;
    let created = NaiveDateTime::parse_from_str(&field("erstellt")?, CREATED_FORMAT).ok()?;
    let name = match field("name") {
        None => None,
        Some(name) => clean_name(Some(&name)).ok()?,
    };
    let files = field("dateien")
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    Some(Snapshot {
        id: id.to_owned(),
        name,
        scope,
        created,
        files,
    })
}

/// Makes a snapshot of `scope` in the series folder `root`, with `name` if the author
/// gave one, at the local time `now`.
///
/// The snapshot is the folder `fassungen/<JJJJ-MM-TT-HHMMSS>[-<name>]`, with `-2`, `-3` …
/// if that exists. It appears only when it is whole: it is written under a name that
/// starts with a dot and renamed at the end. Never overwrites a file. The series folder
/// is opened once and every folder and file below it reached from there without
/// following a link.
///
/// # Errors
///
/// `Invalid` for a bad name or scope and if the scope holds no file, `Read` if a file of
/// the scope cannot be read, `Write` if the snapshot cannot be written. No part of the
/// snapshot is left behind then.
pub fn create(
    root: &Path,
    scope: &Scope,
    name: Option<&str>,
    now: NaiveDateTime,
) -> Result<Snapshot, VersionError> {
    scope.check()?;
    let name = clean_name(name)?;
    let series = open_series(root)?;
    create_in(&series, scope, name, now)
}

/// [`create`] in the open series folder, with a name already cleaned.
fn create_in(
    series: &OpenDir,
    scope: &Scope,
    name: Option<String>,
    now: NaiveDateTime,
) -> Result<Snapshot, VersionError> {
    let files = files_of(series, scope)?;
    if files.is_empty() {
        return Err(invalid(match scope {
            Scope::Chapter { .. } => "Die Kapiteldatei ist nicht da.",
            Scope::Book { .. } => "Der Band hat keine Dateien, die Writer festhalten kann.",
            Scope::Series => "Die Reihe hat keine Dateien, die Writer festhalten kann.",
        }));
    }

    store(series, scope, name, &files, now, SystemTime::now())
}

/// Writes the snapshot of `files` for [`create`]; `clock` is the time leftovers are
/// measured against. If it fails and `fassungen/` was made for it, `fassungen/` is
/// removed again when it is empty.
fn store(
    root: &OpenDir,
    scope: &Scope,
    name: Option<String>,
    files: &BTreeSet<PathBuf>,
    now: NaiveDateTime,
    clock: SystemTime,
) -> Result<Snapshot, VersionError> {
    let path = root.path().join(VERSIONS);
    let missing = match root.kind(VERSIONS) {
        Ok(None) => true,
        Ok(Some(DirEntryKind::Link)) => return Err(versions_link()),
        Ok(Some(_)) => false,
        Err(e) => return Err(write_error(&path, &e)),
    };
    let versions = root
        .create_folder(VERSIONS, false)
        .map_err(|refusal| match refusal {
            WriteRefusal::Link => versions_link(),
            refusal => write_error(&path, &refusal_error(refusal)),
        })?;
    let stored = store_in(root, &versions, scope, name, files, now, clock);
    if stored.is_err() && missing {
        drop(versions);
        // Removes only an empty folder, never one that holds anything.
        let _ = root.remove_folder(VERSIONS);
    }
    stored
}

/// The part of [`store`] after `fassungen/` is open: cleans up leftovers and writes the
/// snapshot. Split off so that [`store`] can undo making `fassungen/` after any error
/// here.
fn store_in(
    root: &OpenDir,
    versions: &OpenDir,
    scope: &Scope,
    name: Option<String>,
    files: &BTreeSet<PathBuf>,
    now: NaiveDateTime,
    clock: SystemTime,
) -> Result<Snapshot, VersionError> {
    clean_up(versions, clock);

    let mut base = now.format("%Y-%m-%d-%H%M%S").to_string();
    if let Some(slug) = name.as_deref().map(slug).filter(|s| !s.is_empty()) {
        base = format!("{base}-{slug}");
    }
    for n in 1u32.. {
        let id = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        let target = versions.path().join(&id);
        match versions.kind(&id) {
            Ok(None) => {}
            Ok(Some(_)) => continue,
            Err(e) => return Err(write_error(&target, &e)),
        }
        let unfinished_name = format!("{UNFINISHED}{id}");
        let unfinished = match versions.create_folder(&unfinished_name, true) {
            Ok(unfinished) => unfinished,
            Err(WriteRefusal::Failed(e)) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(refusal) => {
                return Err(write_error(
                    &versions.path().join(&unfinished_name),
                    &refusal_error(refusal),
                ));
            }
        };
        let snapshot = Snapshot {
            id: id.clone(),
            name,
            scope: scope.clone(),
            created: now,
            files: files.len(),
        };
        let written = fill(root, files, &unfinished, &snapshot).and_then(|()| {
            // A folder that appeared meanwhile is never replaced.
            versions
                .rename_exclusive(&unfinished_name, &id)
                .map_err(|e| {
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        VersionError::Write(format!(
                            "{}: Der Ordner ist inzwischen belegt.",
                            target.display()
                        ))
                    } else {
                        write_error(&target, &e)
                    }
                })
        });
        if let Err(e) = written {
            drop(unfinished);
            let _ = versions.remove_tree(&unfinished_name);
            return Err(e);
        }
        return Ok(snapshot);
    }
    unreachable!("u32 names run out")
}

/// The latest change time of `name` in `dir` and, for a folder, of everything in it;
/// links are not followed, their own time counts. `None` if anything cannot be read or
/// the folders go deeper than Writer ever writes.
fn newest_change(dir: &OpenDir, name: &str, depth: usize) -> Option<SystemTime> {
    let info = dir.info(name).ok()??;
    let mut newest = info.modified?;
    if info.kind == DirEntryKind::Folder {
        if depth > MAX_LEFTOVER_DEPTH {
            return None;
        }
        let inner = dir.folder(name).ok()?;
        for (child, _) in inner.entries().ok()? {
            newest = newest.max(newest_change(&inner, &child, depth + 1)?);
        }
    }
    Some(newest)
}

/// Removes the folders of snapshots and deletions in `versions` that broke off: those
/// unchanged for [`STALE_AFTER`] before `clock`. Anything newer, or with a time after
/// `clock` or one that cannot be read, stays, so a snapshot still being written here or
/// on another device is never touched. Links and files are left alone; errors are passed
/// over, the next snapshot tries again.
fn clean_up(versions: &OpenDir, clock: SystemTime) {
    let Ok(listing) = versions.entries() else {
        return;
    };
    for (name, kind) in listing {
        if !name.starts_with(UNFINISHED) && !name.starts_with(DELETING) {
            continue;
        }
        if kind != DirEntryKind::Folder {
            continue;
        }
        let stale = newest_change(versions, &name, 0)
            .and_then(|changed| clock.duration_since(changed).ok())
            .is_some_and(|age| age >= STALE_AFTER);
        if stale {
            // Removes links themselves, never what they point to.
            let _ = versions.remove_tree(&name);
        }
    }
}

/// Copies `files` of `root` into the open folder `into` and writes its `fassung.yml`
/// last. Only that file forces everything written before it out of the cache of the disk:
/// once for all files, as a series has thousands. The caller renames `into` after that, so
/// a snapshot appears only when all of it is on disk.
fn fill(
    root: &OpenDir,
    files: &BTreeSet<PathBuf>,
    into: &OpenDir,
    snapshot: &Snapshot,
) -> Result<(), VersionError> {
    let mut budget = MAX_SERIES_BYTES;
    for relative in files {
        // Read with the budget as limit: a huge file is never taken into memory, and a
        // link put on the way since is not followed.
        let bytes = match read_file(root, relative, budget) {
            Ok(bytes) => bytes,
            Err(OpenRefusal::TooLarge) => {
                return Err(invalid(format!(
                    "Die Reihe ist zu groß für eine Fassung (über {MAX_SERIES_MB} MB)."
                )));
            }
            Err(refusal) => return Err(unreadable(root, relative, refusal)),
        };
        budget = budget.saturating_sub(bytes.len() as u64);
        let target = into.path().join(relative);
        let (way, name) = split(relative)
            .ok_or_else(|| write_error(&target, &io::Error::other("kein Dateiname")))?;
        let folder = make_dirs(into, way).map_err(|r| write_error(&target, &refusal_error(r)))?;
        folder
            .create_file_in_group(name, &bytes)
            .map_err(|e| write_error(&target, &e))?;
    }
    into.create_file(VERSION_FILE, version_file(snapshot).as_bytes())
        .map_err(|e| write_error(&into.path().join(VERSION_FILE), &e))
}

fn read_snapshot(versions: &OpenDir, id: &str) -> Option<Snapshot> {
    let folder = versions.folder(id).ok()?;
    let bytes = folder.read(VERSION_FILE, MAX_VERSION_FILE_BYTES).ok()?;
    parse_version_file(id, &String::from_utf8(bytes).ok()?)
}

/// The snapshots of the series folder `root`, the newest first. Folders under
/// `fassungen/` without a readable `fassung.yml` are passed over; without `fassungen/`
/// or the series folder there are none. Writes nothing.
///
/// # Errors
///
/// `Read` if `fassungen/` cannot be read, `Invalid` if it is a link.
pub fn list(root: &Path) -> Result<Vec<Snapshot>, VersionError> {
    let series = match OpenDir::below(root, Path::new("")) {
        Ok(series) => series,
        Err(OpenRefusal::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(refusal) => return Err(series_error(root, refusal)),
    };
    let Some(versions) = versions_of(&series)? else {
        return Ok(Vec::new());
    };
    let mut snapshots: Vec<Snapshot> = children(&versions)?
        .iter()
        .filter_map(|(id, _)| read_snapshot(&versions, id))
        .collect();
    snapshots.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
    Ok(snapshots)
}

/// The narrowest scope that holds the file `relative` of a snapshot with `scope`: its
/// chapter, its book, else `scope`.
fn scope_of_file(relative: &Path, scope: &Scope) -> Scope {
    let parts: Vec<&str> = relative
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    match parts.as_slice() {
        [books, book, manuscript, file] if *books == BOOKS && *manuscript == MANUSCRIPT => {
            Scope::Chapter {
                book: (*book).to_owned(),
                file: (*file).to_owned(),
            }
        }
        [books, book, ..] if *books == BOOKS && parts.len() > 2 => Scope::Book {
            book: (*book).to_owned(),
        },
        _ => scope.clone(),
    }
}

/// Whether the file `relative` can be written below `root` without following a link:
/// every part of the way that exists is a plain folder, and the file itself, if it
/// exists, a plain file. `Ok(true)` if the file exists.
fn check_target(root: &OpenDir, relative: &Path) -> Result<bool, VersionError> {
    let refused = || {
        invalid(format!(
            "{}: Am Ziel liegt eine Verknüpfung oder etwas anderes als eine Datei, Writer überschreibt es nicht.",
            shown(relative)
        ))
    };
    let (way, name) = split(relative).ok_or_else(refused)?;
    let mut dir = root.try_clone().map_err(|e| read_error(root.path(), &e))?;
    for part in way.components() {
        let Component::Normal(part) = part else {
            return Err(refused());
        };
        let part = part.to_str().ok_or_else(refused)?;
        dir = match dir.folder(part) {
            Ok(next) => next,
            Err(OpenRefusal::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(false);
            }
            Err(OpenRefusal::Unreadable(e)) => return Err(read_error(&dir.path().join(part), &e)),
            Err(_) => return Err(refused()),
        };
    }
    match dir.kind(name) {
        Ok(Some(DirEntryKind::File)) => Ok(true),
        Ok(None) => Ok(false),
        Ok(Some(_)) => Err(refused()),
        Err(e) => Err(read_error(&dir.path().join(name), &e)),
    }
}

/// Puts `bytes` in the place of the file `relative` below `root` with
/// [`OpenDir::write`]: written whole into a temporary file beside it first, which then
/// takes its place, so the file holds the old or the new content at any moment. Folders
/// on the way that are missing are made; none of them is reached through a link.
fn write_back(root: &OpenDir, relative: &Path, bytes: &[u8]) -> io::Result<()> {
    let link = || io::Error::other("Am Ziel liegt inzwischen eine Verknüpfung");
    let (way, name) = split(relative).ok_or_else(|| io::Error::other("kein Dateiname"))?;
    let folder = make_dirs(root, way).map_err(|refusal| match refusal {
        WriteRefusal::Failed(e) => e,
        _ => link(),
    })?;
    // Left over from a restore that broke off in an earlier version of Writer; it is
    // Writer's own.
    let beside = format!(".{name}{RESTORING}");
    if folder.kind(&beside)? == Some(DirEntryKind::File) {
        folder.remove_file(&beside)?;
    }
    folder.write(name, bytes).map_err(|refusal| match refusal {
        WriteRefusal::Failed(e) => e,
        _ => link(),
    })
}

/// Writes the files of the snapshot `id` back into the series folder `root`: the one
/// file `file` (relative to the series folder, parts joined with `/`), or without it
/// every file the snapshot holds. Files that already hold the content of the snapshot
/// are not touched.
///
/// Before the first file is written, the current state is held in a snapshot named
/// [`BACKUP_NAME`], made at `now`: of the chapter or the book of `file`, else of the
/// scope of the snapshot. So no text is lost. No file is removed: what the series has
/// and the snapshot does not stays as it is and is counted in [`Restored::left`]. No
/// link is followed or replaced, and a write-protected file is not replaced.
///
/// # Errors
///
/// `Missing` if the snapshot does not exist; `Invalid` if `file` is no file of it, if a
/// link or a folder lies where a file belongs or if the snapshot is too large; `Read`
/// and `Write` if the snapshot before cannot be made. Nothing was changed in all these
/// cases. `Restore` if a file cannot be written: files before it stay restored, and the
/// message names the snapshot that holds the state before.
pub fn restore(
    root: &Path,
    id: &str,
    file: Option<&str>,
    now: NaiveDateTime,
) -> Result<Restored, VersionError> {
    let series = open_series(root)?;
    let (folder, scope) = resolve(&series, &Side::Snapshot(id.to_owned()))?;
    let Some(scope) = scope else {
        return Err(VersionError::Missing(id.to_owned()));
    };
    let held = files_of(&folder, &scope)?;
    // The scope comes from a `fassung.yml` anybody may have written: a chapter is a
    // Markdown file, nothing else in `manuskript/` is written to.
    if matches!(scope, Scope::Chapter { .. }) && held.iter().any(|f| !has_extension(f, &["md"])) {
        return Err(invalid(
            "Die Fassung hält keine Kapiteldatei mit der Endung .md, Writer stellt sie nicht wieder her.",
        ));
    }
    let wanted: BTreeSet<PathBuf> = match file {
        None => held.clone(),
        Some(path) => {
            let relative: PathBuf = path.split('/').collect();
            if path.is_empty() || !path.split('/').all(is_single) || !held.contains(&relative) {
                return Err(invalid(format!(
                    "{path}: Die Datei gehört nicht zu dieser Fassung."
                )));
            }
            BTreeSet::from([relative])
        }
    };

    // Everything is checked before anything is written.
    let mut differing = Vec::new();
    let mut existing = Vec::new();
    let mut size: u64 = 0;
    for relative in wanted {
        if check_target(&series, &relative)? {
            if same_content(&folder, &series, &relative)? {
                continue;
            }
            existing.push(relative.clone());
        }
        size = size.saturating_add(size_of(&folder, &relative)?);
        differing.push(relative);
    }
    if size > MAX_SERIES_BYTES {
        return Err(invalid(format!(
            "Die Fassung ist zu groß zum Wiederherstellen (über {MAX_SERIES_MB} MB)."
        )));
    }
    let left = match file {
        None => files_of(&series, &scope)?.difference(&held).count(),
        Some(_) => 0,
    };
    if differing.is_empty() {
        return Ok(Restored {
            backup: None,
            restored: 0,
            left,
        });
    }

    let backup_scope = match differing.as_slice() {
        [only] if file.is_some() => scope_of_file(only, &scope),
        _ => scope.clone(),
    };
    let current = files_of(&series, &backup_scope)?;
    if let Some(outside) = existing.iter().find(|path| !current.contains(*path)) {
        return Err(invalid(format!(
            "{}: Writer kann den aktuellen Stand dieser Datei nicht festhalten und überschreibt sie deshalb nicht. Das kommt vor, wenn sich seit der Fassung nur die Groß- und Kleinschreibung des Namens geändert hat.",
            shown(outside)
        )));
    }
    let backup = if current.is_empty() {
        None
    } else {
        Some(create_in(
            &series,
            &backup_scope,
            Some(BACKUP_NAME.to_owned()),
            now,
        )?)
    };

    let before = backup.as_ref().map_or_else(String::new, |b| {
        format!(" Der Stand davor liegt unter {VERSIONS}/{}.", b.id)
    });
    let mut budget = MAX_SERIES_BYTES;
    let mut restored = 0;
    for relative in &differing {
        let failed = |reason: String| {
            VersionError::Restore(format!(
                "{}: {reason}. {restored} von {} Dateien sind wiederhergestellt.{before}",
                shown(relative),
                differing.len()
            ))
        };
        let bytes = match read_file(&folder, relative, budget) {
            Ok(bytes) => bytes,
            Err(OpenRefusal::TooLarge) => {
                return Err(failed(format!(
                    "Die Fassung ist zu groß (über {MAX_SERIES_MB} MB)"
                )));
            }
            Err(OpenRefusal::Unreadable(e)) if e.kind() != io::ErrorKind::NotFound => {
                return Err(failed(e.to_string()));
            }
            Err(_) => return Err(failed("Die Datei ist nicht mehr in der Fassung".to_owned())),
        };
        budget = budget.saturating_sub(bytes.len() as u64);
        write_back(&series, relative, &bytes).map_err(|e| failed(e.to_string()))?;
        restored += 1;
    }
    Ok(Restored {
        backup,
        restored,
        left,
    })
}

/// The size of the plain file `relative` below `base`, without following a link.
fn size_of(base: &OpenDir, relative: &Path) -> Result<u64, VersionError> {
    let gone = || unreadable(base, relative, OpenRefusal::NotPlainFile);
    let (way, name) = split(relative).ok_or_else(gone)?;
    let folder = base
        .folder_below(way)
        .map_err(|refusal| unreadable(base, relative, refusal))?;
    match folder.info(name) {
        Ok(Some(info)) if info.kind == DirEntryKind::File => Ok(info.len),
        Ok(_) => Err(gone()),
        Err(e) => Err(read_error(&base.path().join(relative), &e)),
    }
}

/// Removes the snapshot `id` of the series folder `root` with everything in it. Only a
/// folder directly under `fassungen/` that [`list`] shows is removed, no link is
/// followed, and no file of the series outside `fassungen/` is touched. The snapshot
/// leaves the list at once: its folder is renamed first and emptied after.
///
/// # Errors
///
/// `Missing` if there is no such snapshot, `Invalid` if `fassungen/` is a link, `Delete`
/// if the folder cannot be removed. If only emptying it failed, the snapshot is gone
/// from the list and the message names what is left.
pub fn delete(root: &Path, id: &str) -> Result<(), VersionError> {
    let series = open_series(root)?;
    let (folder, _) = resolve(&series, &Side::Snapshot(id.to_owned()))?;
    drop(folder);
    let versions = versions_of(&series)?.ok_or_else(|| VersionError::Missing(id.to_owned()))?;
    let failed = |path: &Path, e: &io::Error| {
        VersionError::Delete(format!(
            "Die Fassung wurde nicht gelöscht: {}: {e}",
            path.display()
        ))
    };
    let going_name = format!("{DELETING}{id}");
    let going = versions.path().join(&going_name);
    match versions.kind(&going_name) {
        // Left over from a deletion that broke off; it is Writer's own.
        Ok(Some(DirEntryKind::Folder)) => {
            versions
                .remove_tree(&going_name)
                .map_err(|e| failed(&going, &e))?;
        }
        Ok(Some(_)) => {
            return Err(VersionError::Delete(format!(
                "Die Fassung wurde nicht gelöscht: {}: Der Name ist belegt.",
                going.display()
            )));
        }
        Ok(None) | Err(_) => {}
    }
    versions
        .rename_exclusive(id, &going_name)
        .map_err(|e| failed(&versions.path().join(id), &e))?;
    // Removes links themselves, never what they point to.
    versions.remove_tree(&going_name).map_err(|e| {
        VersionError::Delete(format!(
            "Die Fassung ist gelöscht und steht nicht mehr in der Liste, ein Rest ihres Ordners liegt aber noch unter {VERSIONS}/{DELETING}{id}: {e}"
        ))
    })
}

/// The open folder that holds the files of `side`, and the scope of a snapshot.
fn resolve(root: &OpenDir, side: &Side) -> Result<(OpenDir, Option<Scope>), VersionError> {
    match side {
        Side::Current => Ok((
            root.try_clone().map_err(|e| read_error(root.path(), &e))?,
            None,
        )),
        Side::Snapshot(id) => {
            let missing = || VersionError::Missing(id.clone());
            let versions = versions_of(root)?.ok_or_else(missing)?;
            let snapshot = is_single(id)
                .then(|| read_snapshot(&versions, id))
                .flatten()
                .ok_or_else(missing)?;
            let folder = versions.folder(id).map_err(|_| missing())?;
            Ok((folder, Some(snapshot.scope)))
        }
    }
}

struct Pair {
    older: OpenDir,
    newer: OpenDir,
    scope: Scope,
}

fn pair(root: &OpenDir, older: &Side, newer: &Side) -> Result<Pair, VersionError> {
    let (older, older_scope) = resolve(root, older)?;
    let (newer, newer_scope) = resolve(root, newer)?;
    let scope = match (older_scope, newer_scope) {
        (None, None) => {
            return Err(invalid(
                "Der aktuelle Stand lässt sich nicht mit sich selbst vergleichen.",
            ));
        }
        (Some(scope), None) | (None, Some(scope)) => scope,
        (Some(a), Some(b)) => a.common(&b).ok_or_else(|| {
            invalid("Die beiden Fassungen haben keinen gemeinsamen Umfang, es gibt nichts zu vergleichen.")
        })?,
    };
    Ok(Pair {
        older,
        newer,
        scope,
    })
}

fn shown(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Compares the files of `older` and `newer` in the series folder `root`, within the
/// scope both share: the narrower of the two, and for the current state the scope of the
/// other side. Writes nothing.
///
/// # Errors
///
/// `Missing` if a snapshot does not exist, `Invalid` if both sides are the current state
/// or share no scope, `Read` if a file cannot be read.
pub fn compare(root: &Path, older: &Side, newer: &Side) -> Result<Comparison, VersionError> {
    let series = open_series(root)?;
    let pair = pair(&series, older, newer)?;
    let old_files = files_of(&pair.older, &pair.scope)?;
    let new_files = files_of(&pair.newer, &pair.scope)?;
    let mut changes = Vec::new();
    let mut unchanged = 0;
    for path in old_files.union(&new_files) {
        let kind = match (old_files.contains(path), new_files.contains(path)) {
            (true, false) => ChangeKind::Removed,
            (false, true) => ChangeKind::Added,
            _ => {
                if same_content(&pair.older, &pair.newer, path)? {
                    unchanged += 1;
                    continue;
                }
                ChangeKind::Changed
            }
        };
        changes.push(FileChange {
            path: shown(path),
            kind,
        });
    }
    Ok(Comparison {
        scope: pair.scope,
        changes,
        unchanged,
    })
}

/// Fills `buffer` from `file` as far as it goes; less than its length only at the end.
fn read_full(file: &mut fs::File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// Whether the file `relative` holds the same bytes below `older` and `newer`. Reads
/// piece by piece, so the size of the files does not matter.
fn same_content(older: &OpenDir, newer: &OpenDir, relative: &Path) -> Result<bool, VersionError> {
    let open = |base: &OpenDir| {
        let path = base.path().join(relative);
        let file = split(relative)
            .ok_or(OpenRefusal::NotPlainFile)
            .and_then(|(way, name)| base.folder_below(way)?.open(name))
            .map_err(|refusal| unreadable(base, relative, refusal))?;
        let size = file.metadata().map_err(|e| read_error(&path, &e))?.len();
        Ok((path, file, size))
    };
    let (old_path, mut old, old_size) = open(older)?;
    let (new_path, mut new, new_size) = open(newer)?;
    if old_size != new_size {
        return Ok(false);
    }
    let mut a = vec![0u8; 64 * 1024];
    let mut b = vec![0u8; 64 * 1024];
    loop {
        let n = read_full(&mut old, &mut a).map_err(|e| read_error(&old_path, &e))?;
        let m = read_full(&mut new, &mut b).map_err(|e| read_error(&new_path, &e))?;
        if n != m || a[..n] != b[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

/// The text of the file `relative` below `base`; empty if `present` says it is not there.
fn text_of(base: &OpenDir, relative: &Path, present: bool) -> Result<String, VersionError> {
    if !present {
        return Ok(String::new());
    }
    let bytes = match read_file(base, relative, MAX_MARKDOWN_BYTES) {
        Ok(bytes) => bytes,
        Err(OpenRefusal::TooLarge) => {
            return Err(invalid(format!(
                "{}: Die Datei ist zu groß für den Vergleich.",
                shown(relative)
            )));
        }
        Err(refusal) => return Err(unreadable(base, relative, refusal)),
    };
    String::from_utf8(bytes).map_err(|_| {
        invalid(format!(
            "{}: Die Datei ist kein UTF-8-Text und lässt sich nicht vergleichen.",
            shown(relative)
        ))
    })
}

/// How the file `path` (relative to the series folder, parts joined with `/`) differs
/// between `older` and `newer`: its changed lines with one unchanged line around them,
/// and what changed within a line marked. A file on one side only is all added or all
/// removed. Writes nothing.
///
/// # Errors
///
/// Like [`compare`]; `Invalid` also if `path` is no file of the scope both sides share,
/// is no UTF-8 text or is larger than a Markdown file may be.
pub fn diff(
    root: &Path,
    older: &Side,
    newer: &Side,
    path: &str,
) -> Result<Vec<DiffLine>, VersionError> {
    let series = open_series(root)?;
    let pair = pair(&series, older, newer)?;
    let not_there = || {
        invalid(format!(
            "{path}: Die Datei gehört nicht zu diesem Vergleich."
        ))
    };
    if path.is_empty() || !path.split('/').all(is_single) {
        return Err(not_there());
    }
    let relative: PathBuf = path.split('/').collect();
    let in_old = files_of(&pair.older, &pair.scope)?.contains(&relative);
    let in_new = files_of(&pair.newer, &pair.scope)?.contains(&relative);
    if !in_old && !in_new {
        return Err(not_there());
    }
    let old = text_of(&pair.older, &relative, in_old)?;
    let new = text_of(&pair.newer, &relative, in_new)?;
    if in_old && in_new && old != new && same_lines(&old, &new) {
        return Ok(vec![DiffLine::LineEndingsOnly]);
    }
    // With `\r\n` on one side only, every line would count as changed.
    Ok(diff_text(
        &old.replace("\r\n", "\n"),
        &new.replace("\r\n", "\n"),
    ))
}

/// Whether two texts have the same lines, whatever ends them.
fn same_lines(old: &str, new: &str) -> bool {
    old.lines().eq(new.lines())
}

/// The diff of two texts, see [`diff`]. Texts that take too long to compare get a
/// coarser diff, and a diff with more than [`MAX_DIFF_LINES`] lines ends with
/// [`DiffLine::Truncated`].
#[must_use]
pub fn diff_text(old: &str, new: &str) -> Vec<DiffLine> {
    // One limit for the lines and for what changed within them.
    let deadline = Instant::now().checked_add(DIFF_TIMEOUT);
    let mut config = similar::TextDiff::configure();
    config.timeout(DIFF_TIMEOUT);
    let diff = config.diff_lines(old, new);
    let mut lines = Vec::new();
    let gap = |lines: &mut Vec<DiffLine>, from: usize, to: usize| {
        if to > from {
            lines.push(DiffLine::Gap { lines: to - from });
        }
    };
    let mut at = 0;
    for group in diff.grouped_ops(1) {
        if let Some(first) = group.first() {
            gap(&mut lines, at, first.old_range().start);
        }
        for op in &group {
            at = op.old_range().end;
            for change in diff.iter_inline_changes_deadline(op, deadline) {
                if lines.len() >= MAX_DIFF_LINES {
                    lines.push(DiffLine::Truncated);
                    return lines;
                }
                let kind = match change.tag() {
                    similar::ChangeTag::Equal => LineKind::Same,
                    similar::ChangeTag::Delete => LineKind::Removed,
                    similar::ChangeTag::Insert => LineKind::Added,
                };
                let mut parts: Vec<Part> = change
                    .iter_strings_lossy()
                    .map(|(emphasized, text)| Part {
                        text: text.into_owned(),
                        emphasized,
                    })
                    .collect();
                if let Some(last) = parts.last_mut() {
                    let cut = last.text.trim_end_matches(['\n', '\r']).len();
                    last.text.truncate(cut);
                }
                parts.retain(|part| !part.text.is_empty());
                lines.push(DiffLine::Line { kind, parts });
            }
        }
    }
    gap(&mut lines, at, diff.old_len());
    lines
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_LEFTOVER_DEPTH, STALE_AFTER, Scope, Snapshot, clean_name, clean_up, newest_change,
        parse_version_file, scalar, slug, store, store_in, version_file,
    };
    use chrono::NaiveDate;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};
    use writer_core::OpenDir;

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 12)
            .and_then(|d| d.and_hms_opt(14, 30, 0))
            .expect("date")
    }

    /// A file of the series with a second name outside is not copied into a snapshot;
    /// the snapshot is refused with the reason.
    #[cfg(unix)]
    #[test]
    fn a_file_with_a_second_name_is_not_held() {
        let dir = tempfile::tempdir().expect("dir");
        let outside = tempfile::tempdir().expect("outside");
        let private = outside.path().join("privat.yml");
        fs::write(&private, "titel: Privat\n").expect("file");
        if fs::hard_link(&private, dir.path().join("reihe.yml")).is_err() {
            // Another volume; nothing to test.
            return;
        }
        match super::create(dir.path(), &Scope::Series, None, now()) {
            Err(super::VersionError::Read(message)) => {
                assert!(
                    message.ends_with(writer_core::SECOND_NAME_MESSAGE),
                    "{message}"
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(!dir.path().join("fassungen").exists());
    }

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(clean_name(None), Ok(None));
        assert_eq!(clean_name(Some("   ")), Ok(None));
        assert_eq!(
            clean_name(Some("  Rohfassung ")),
            Ok(Some("Rohfassung".into()))
        );
        assert!(clean_name(Some("zwei\nZeilen")).is_err());
        assert!(clean_name(Some(&"x".repeat(81))).is_err());
        assert!(clean_name(Some(&"ä".repeat(80))).is_ok());
    }

    #[test]
    fn slugs_are_plain_folder_names() {
        assert_eq!(slug("Rohfassung"), "rohfassung");
        assert_eq!(slug("  Für Lektorat (2. Runde)!"), "fuer-lektorat-2-runde");
        assert_eq!(slug("Größe"), "groesse");
        assert_eq!(slug("../.."), "");
        assert_eq!(slug("日本"), "");
        assert!(slug(&"ab ".repeat(40)).len() <= 40);
        assert!(!slug(&"ab ".repeat(40)).ends_with('-'));
    }

    #[test]
    fn the_version_file_is_read_back_as_written() {
        for (name, scope) in [
            (None, Scope::Series),
            (
                Some("Sagt \"Lektorat\" \\ fertig: ja #1".to_owned()),
                Scope::Book {
                    book: "01-eins".into(),
                },
            ),
            (
                Some("Probelese".to_owned()),
                Scope::Chapter {
                    book: "01-eins".into(),
                    file: "01 \"k\": a.md".into(),
                },
            ),
        ] {
            let snapshot = Snapshot {
                id: "x".into(),
                name,
                scope,
                created: now(),
                files: 3,
            };
            let text = version_file(&snapshot);
            assert_eq!(parse_version_file("x", &text), Some(snapshot), "{text}");
        }
    }

    #[test]
    fn a_version_file_that_describes_nothing_is_not_read() {
        for text in [
            "",
            "- a\n",
            "umfang: welt\nerstellt: \"2026-12-12T14:30:00\"\n",
            "umfang: band\nerstellt: \"2026-12-12T14:30:00\"\n",
            "umfang: band\nband: \"../x\"\nerstellt: \"2026-12-12T14:30:00\"\n",
            "umfang: kapitel\nband: \"a\"\nkapitel: \"b/c.md\"\nerstellt: \"2026-12-12T14:30:00\"\n",
            "umfang: reihe\nerstellt: \"gestern\"\n",
            "umfang: reihe\n",
            "umfang: reihe\nname: \"a\\nb\"\nerstellt: \"2026-12-12T14:30:00\"\n",
            "{{{",
            "umfang: reihe\nerstellt: \"2026-12-12T14:30:00\"\nmehr:\n  tief: 1\n",
            "umfang: reihe\nerstellt: \"2026-12-12T14:30:00\" \"x\"\n",
            "umfang: reihe\nerstellt: \"2026-12-12T14:30:00\n",
        ] {
            assert_eq!(parse_version_file("x", text), None, "{text}");
        }
    }

    #[test]
    fn a_version_file_written_by_hand_is_read() {
        let text = "# von Hand\r\n\r\numfang: kapitel\r\nband: 01-eins\r\nkapitel: 'a''b.md'\r\nname: Lektorat # zweite Runde\r\nerstellt: 2026-12-12T14:30:00\r\nunbekannt: [1, 2]\r\n";
        let snapshot = parse_version_file("x", text).expect("read");
        assert_eq!(
            snapshot.scope,
            Scope::Chapter {
                book: "01-eins".into(),
                file: "a'b.md".into()
            }
        );
        assert_eq!(snapshot.name.as_deref(), Some("Lektorat"));
        assert_eq!(snapshot.files, 0);
    }

    #[test]
    fn escapes_are_read_only_when_whole() {
        assert_eq!(
            scalar(r#""a\u0041\U0001F600\r""#).as_deref(),
            Some("aA\u{1f600}\r")
        );
        for broken in [
            r#""\u+041""#,
            r#""\u04""#,
            r#""\U0001F""#,
            r#""\U+001F600""#,
            r#""\uD800""#,
            r#""\U00110000""#,
            r#""\x41""#,
        ] {
            assert_eq!(scalar(broken), None, "{broken}");
        }
    }

    #[test]
    fn control_and_hidden_characters_survive_the_version_file() {
        let snapshot = Snapshot {
            id: "x".into(),
            // A name holds no control characters, but other hidden ones, also above
            // U+FFFF.
            name: Some(
                "a\u{200b}b \"c\"\u{2028}d\u{feff}e \u{2764}\u{fe0f} f\u{e0041}\u{1d173}"
                    .to_owned(),
            ),
            // A file name may hold a carriage return.
            scope: Scope::Chapter {
                book: "01-eins".into(),
                file: "a\rb.md".into(),
            },
            created: now(),
            files: 1,
        };
        let text = version_file(&snapshot);
        assert!(
            !text.contains('\u{200b}')
                && !text.contains('\u{2028}')
                && !text.contains('\u{e0041}')
                && !text.contains('\r'),
            "{text}"
        );
        assert_eq!(parse_version_file("x", &text), Some(snapshot), "{text}");
    }

    #[test]
    fn the_common_scope_is_the_narrower_one() {
        let book = |b: &str| Scope::Book { book: b.into() };
        let chapter = |b: &str, f: &str| Scope::Chapter {
            book: b.into(),
            file: f.into(),
        };
        assert_eq!(Scope::Series.common(&book("a")), Some(book("a")));
        assert_eq!(book("a").common(&Scope::Series), Some(book("a")));
        assert_eq!(book("a").common(&book("a")), Some(book("a")));
        assert_eq!(book("a").common(&book("b")), None);
        assert_eq!(
            book("a").common(&chapter("a", "1.md")),
            Some(chapter("a", "1.md"))
        );
        assert_eq!(
            chapter("a", "1.md").common(&book("a")),
            Some(chapter("a", "1.md"))
        );
        assert_eq!(chapter("a", "1.md").common(&book("b")), None);
        assert_eq!(chapter("a", "1.md").common(&chapter("a", "2.md")), None);
        assert_eq!(Scope::Series.common(&Scope::Series), Some(Scope::Series));
    }

    fn open(path: &Path) -> OpenDir {
        OpenDir::below(path, Path::new("")).expect("open")
    }

    fn set_time(path: &Path, time: SystemTime) {
        fs::File::open(path)
            .and_then(|f| f.set_modified(time))
            .expect("set time");
    }

    /// A folder `name` under `versions` with one file, all of it last changed at `time`.
    fn leftover(versions: &Path, name: &str, time: SystemTime) -> PathBuf {
        let folder = versions.join(name);
        fs::create_dir_all(folder.join("baende")).expect("folder");
        fs::write(folder.join("baende/a.md"), "Text").expect("file");
        set_time(&folder.join("baende/a.md"), time);
        set_time(&folder.join("baende"), time);
        set_time(&folder, time);
        folder
    }

    #[test]
    fn leftovers_unchanged_for_a_day_are_removed() {
        let dir = tempfile::tempdir().expect("dir");
        let versions = dir.path().join("fassungen");
        let clock = SystemTime::now();
        let old = clock - STALE_AFTER - Duration::from_secs(3600);
        let unfinished = leftover(&versions, ".neu-x", old);
        let deleting = leftover(&versions, ".weg-z", old);
        // Old folder, but a file in it changed a minute ago: still being written.
        let busy = leftover(&versions, ".neu-y", old);
        fs::write(busy.join("baende/b.md"), "neu").expect("file");
        set_time(&busy.join("baende/b.md"), clock - Duration::from_secs(60));
        set_time(&busy.join("baende"), old);
        set_time(&busy, old);
        // Changed just now on this device.
        let fresh = leftover(&versions, ".neu-frisch", clock);
        // A time after the clock is not taken as old.
        let future = leftover(&versions, ".neu-zukunft", clock + STALE_AFTER);
        // A snapshot and a file with the start of a leftover stay.
        let snapshot = leftover(&versions, "2026-12-12-143000", old);
        fs::write(versions.join(".neu-datei"), "x").expect("file");
        set_time(&versions.join(".neu-datei"), old);

        clean_up(&open(&versions), clock);

        assert!(!unfinished.exists());
        assert!(!deleting.exists());
        assert!(busy.join("baende/a.md").exists());
        assert!(busy.join("baende/b.md").exists());
        assert!(fresh.exists());
        assert!(future.exists());
        assert!(snapshot.join("baende/a.md").exists());
        assert!(versions.join(".neu-datei").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_among_leftovers_are_never_followed() {
        let dir = tempfile::tempdir().expect("dir");
        let versions = dir.path().join("fassungen");
        let outside = dir.path().join("draussen");
        let now = SystemTime::now();
        let target = leftover(&outside, "ziel", now);
        fs::create_dir_all(&versions).expect("folder");
        std::os::unix::fs::symlink(&target, versions.join(".neu-link")).expect("link");
        let stale = leftover(&versions, ".neu-alt", now);
        std::os::unix::fs::symlink(&target, stale.join("verweis")).expect("link");

        // A day later everything above is old, the links included.
        clean_up(
            &open(&versions),
            now + STALE_AFTER + Duration::from_secs(3600),
        );

        assert!(!stale.exists());
        assert!(
            fs::symlink_metadata(versions.join(".neu-link")).is_ok(),
            "a link is left alone"
        );
        assert!(target.join("baende/a.md").exists());
    }

    #[test]
    fn a_leftover_too_deep_to_read_stays() {
        let dir = tempfile::tempdir().expect("dir");
        let versions = dir.path().join("fassungen");
        let deep = versions.join(".neu-tief");
        let mut path = deep.clone();
        for _ in 0..=MAX_LEFTOVER_DEPTH + 1 {
            path.push("u");
        }
        fs::create_dir_all(&path).expect("folders");
        let now = SystemTime::now();
        assert_eq!(newest_change(&open(&versions), ".neu-tief", 0), None);

        clean_up(
            &open(&versions),
            now + STALE_AFTER + Duration::from_secs(3600),
        );

        assert!(path.is_dir());
    }

    #[test]
    fn a_snapshot_cleans_up_leftovers() {
        let dir = tempfile::tempdir().expect("dir");
        fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("file");
        let versions = dir.path().join("fassungen");
        let clock = SystemTime::now();
        let old = clock - STALE_AFTER - Duration::from_secs(3600);
        let unfinished = leftover(&versions, ".neu-x", old);
        let files = BTreeSet::from([PathBuf::from("reihe.yml")]);

        let made = store(
            &open(dir.path()),
            &Scope::Series,
            None,
            &files,
            now(),
            clock,
        )
        .expect("made");

        assert!(!unfinished.exists());
        assert!(versions.join(&made.id).join("reihe.yml").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_versions_folder_swapped_for_a_link_meanwhile_keeps_the_snapshot_inside() {
        let dir = tempfile::tempdir().expect("dir");
        fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("file");
        fs::create_dir(dir.path().join("fassungen")).expect("folder");
        let root = open(dir.path());
        let versions = root.folder("fassungen").expect("versions");
        // Another program moves `fassungen` away and puts a link out of the series there.
        let outside = tempfile::tempdir().expect("outside");
        fs::rename(dir.path().join("fassungen"), dir.path().join("weg")).expect("move");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("fassungen")).expect("link");
        let files = BTreeSet::from([PathBuf::from("reihe.yml")]);

        let made = store_in(
            &root,
            &versions,
            &Scope::Series,
            None,
            &files,
            now(),
            SystemTime::now(),
        )
        .expect("made");

        assert!(
            dir.path()
                .join("weg")
                .join(&made.id)
                .join("reihe.yml")
                .is_file()
        );
        assert_eq!(fs::read_dir(outside.path()).expect("read").count(), 0);
    }

    fn series() -> (tempfile::TempDir, BTreeSet<PathBuf>) {
        let dir = tempfile::tempdir().expect("dir");
        fs::write(dir.path().join("reihe.yml"), "titel: Reihe\n").expect("file");
        // The second file is gone by the time it is copied.
        let files = BTreeSet::from([PathBuf::from("reihe.yml"), PathBuf::from("weg.md")]);
        (dir, files)
    }

    #[test]
    fn a_failed_first_snapshot_leaves_no_versions_folder() {
        let (dir, files) = series();
        let made = store(
            &open(dir.path()),
            &Scope::Series,
            None,
            &files,
            now(),
            SystemTime::now(),
        );
        assert!(made.is_err());
        assert!(!dir.path().join("fassungen").exists());
    }

    #[test]
    fn a_failed_snapshot_keeps_an_existing_versions_folder() {
        let (dir, files) = series();
        let versions = dir.path().join("fassungen");
        fs::create_dir(&versions).expect("folder");
        let made = store(
            &open(dir.path()),
            &Scope::Series,
            None,
            &files,
            now(),
            SystemTime::now(),
        );
        assert!(made.is_err());
        assert!(versions.is_dir());
        assert_eq!(fs::read_dir(&versions).expect("read").count(), 0);
    }
}
