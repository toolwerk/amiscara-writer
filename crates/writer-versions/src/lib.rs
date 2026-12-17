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
use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use chrono::NaiveDateTime;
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

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

/// What the last part of a path has to be.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Folder,
}

/// Whether `relative` below `base` is a plain file or folder (as `kind` says) and every
/// part on the way to it a plain folder. A link anywhere below `base` makes it `false`,
/// so nothing is read from outside `base`.
fn is_plain(base: &Path, relative: &Path, kind: Kind) -> bool {
    let mut path = base.to_owned();
    let mut parts = relative.components().peekable();
    if parts.peek().is_none() {
        return false;
    }
    while let Some(part) = parts.next() {
        if !matches!(part, Component::Normal(_)) {
            return false;
        }
        path.push(part);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return false;
        };
        let wanted = if parts.peek().is_some() {
            Kind::Folder
        } else {
            kind
        };
        let found = meta.file_type();
        let fits = match wanted {
            Kind::File => found.is_file(),
            Kind::Folder => found.is_dir(),
        };
        if !fits {
            return false;
        }
    }
    true
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The names in `folder` that do not start with a dot and are valid UTF-8; none if the
/// folder is missing.
fn children(folder: &Path) -> Result<Vec<String>, VersionError> {
    let listing = match fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read_error(folder, &e)),
    };
    let mut names = Vec::new();
    for item in listing {
        let item = item.map_err(|e| read_error(folder, &e))?;
        if let Ok(name) = item.file_name().into_string()
            && !name.starts_with('.')
        {
            names.push(name);
        }
    }
    Ok(names)
}

/// Collects the files of a scope below `base`, which is the series folder or a snapshot
/// folder: both have the same layout. Paths are relative to `base`. Links are never
/// followed or taken.
struct Collector<'a> {
    base: &'a Path,
    files: BTreeSet<PathBuf>,
}

impl Collector<'_> {
    fn file(&mut self, relative: PathBuf) {
        if is_plain(self.base, &relative, Kind::File) {
            self.files.insert(relative);
        }
    }

    fn book(&mut self, book: &str) -> Result<(), VersionError> {
        let folder = Path::new(BOOKS).join(book);
        if !is_plain(self.base, &folder, Kind::Folder) {
            return Ok(());
        }
        self.file(folder.join(BOOK_FILE));
        let manuscript = folder.join(MANUSCRIPT);
        if !is_plain(self.base, &manuscript, Kind::Folder) {
            return Ok(());
        }
        for name in children(&self.base.join(&manuscript))? {
            let chapter = manuscript.join(name);
            if has_extension(&chapter, &["md"]) {
                self.file(chapter);
            }
        }
        Ok(())
    }

    fn almanac(&mut self, folder: &Path, depth: usize) -> Result<(), VersionError> {
        if depth > MAX_ALMANAC_DEPTH || !is_plain(self.base, folder, Kind::Folder) {
            return Ok(());
        }
        for name in children(&self.base.join(folder))? {
            let child = folder.join(name);
            if is_plain(self.base, &child, Kind::Folder) {
                self.almanac(&child, depth + 1)?;
            } else if has_extension(&child, &["md", "yml", "yaml"]) {
                self.file(child);
            }
        }
        Ok(())
    }

    fn scope(&mut self, scope: &Scope) -> Result<(), VersionError> {
        match scope {
            Scope::Chapter { book, file } => {
                let manuscript = Path::new(BOOKS).join(book).join(MANUSCRIPT);
                if is_plain(self.base, &manuscript, Kind::Folder) {
                    self.file(manuscript.join(file));
                }
            }
            Scope::Book { book } => self.book(book)?,
            Scope::Series => {
                self.file(PathBuf::from(SERIES_FILE));
                if is_plain(self.base, Path::new(BOOKS), Kind::Folder) {
                    for book in children(&self.base.join(BOOKS))? {
                        self.book(&book)?;
                    }
                }
                self.almanac(Path::new(ALMANAC), 0)?;
            }
        }
        Ok(())
    }
}

fn files_of(base: &Path, scope: &Scope) -> Result<BTreeSet<PathBuf>, VersionError> {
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

/// The folder `fassungen/` of `root`. A link there is refused: Writer follows no link
/// out of the series, as the loader does not either.
fn versions_folder(root: &Path) -> Result<PathBuf, VersionError> {
    let folder = root.join(VERSIONS);
    if fs::symlink_metadata(&folder).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(invalid(format!(
            "„{VERSIONS}“ ist eine Verknüpfung, Writer legt dort nichts ab und liest dort nichts."
        )));
    }
    Ok(folder)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Makes a snapshot of `scope` in the series folder `root`, with `name` if the author
/// gave one, at the local time `now`.
///
/// The snapshot is the folder `fassungen/<JJJJ-MM-TT-HHMMSS>[-<name>]`, with `-2`, `-3` …
/// if that exists. It appears only when it is whole: it is written under a name that
/// starts with a dot and renamed at the end. Never overwrites a file.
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
    if !fs::metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(VersionError::Read(format!(
            "{}: Der Reihenordner ist nicht da.",
            root.display()
        )));
    }
    let files = files_of(root, scope)?;
    if files.is_empty() {
        return Err(invalid(match scope {
            Scope::Chapter { .. } => "Die Kapiteldatei ist nicht da.",
            Scope::Book { .. } => "Der Band hat keine Dateien, die Writer festhalten kann.",
            Scope::Series => "Die Reihe hat keine Dateien, die Writer festhalten kann.",
        }));
    }

    store(root, scope, name, &files, now, SystemTime::now())
}

/// Writes the snapshot of `files` for [`create`]; `clock` is the time leftovers are
/// measured against. If it fails and `fassungen/` was made for it, `fassungen/` is
/// removed again when it is empty.
fn store(
    root: &Path,
    scope: &Scope,
    name: Option<String>,
    files: &BTreeSet<PathBuf>,
    now: NaiveDateTime,
    clock: SystemTime,
) -> Result<Snapshot, VersionError> {
    let versions = versions_folder(root)?;
    let missing =
        fs::symlink_metadata(&versions).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    fs::create_dir_all(&versions).map_err(|e| write_error(&versions, &e))?;
    let stored = store_in(root, &versions, scope, name, files, now, clock);
    if stored.is_err() && missing {
        // Removes only an empty folder, never one that holds anything.
        let _ = fs::remove_dir(&versions);
    }
    stored
}

/// The part of [`store`] after `fassungen/` exists: checks it, cleans up leftovers and
/// writes the snapshot. Split off so that [`store`] can undo making `fassungen/` after
/// any error here.
fn store_in(
    root: &Path,
    versions: &Path,
    scope: &Scope,
    name: Option<String>,
    files: &BTreeSet<PathBuf>,
    now: NaiveDateTime,
    clock: SystemTime,
) -> Result<Snapshot, VersionError> {
    // A link put in place meanwhile would lead out of the series.
    if !versions_inside(versions, root) {
        return Err(invalid(format!(
            "„{VERSIONS}“ führt aus der Reihe hinaus, Writer legt dort nichts ab."
        )));
    }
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
        let target = versions.join(&id);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        let unfinished = versions.join(format!("{UNFINISHED}{id}"));
        match fs::create_dir(&unfinished) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(write_error(&unfinished, &e)),
        }
        let snapshot = Snapshot {
            id,
            name,
            scope: scope.clone(),
            created: now,
            files: files.len(),
        };
        let written = fill(root, files, &unfinished, &snapshot).and_then(|()| {
            // A folder that appeared meanwhile is never replaced.
            if fs::symlink_metadata(&target).is_ok() {
                return Err(VersionError::Write(format!(
                    "{}: Der Ordner ist inzwischen belegt.",
                    target.display()
                )));
            }
            fs::rename(&unfinished, &target).map_err(|e| write_error(&target, &e))
        });
        if let Err(e) = written {
            let _ = fs::remove_dir_all(&unfinished);
            return Err(e);
        }
        return Ok(snapshot);
    }
    unreachable!("u32 names run out")
}

/// The latest change time of `path` and, for a folder, of everything in it; links are
/// not followed, their own time counts. `None` if anything cannot be read or the
/// folders go deeper than Writer ever writes.
fn newest_change(path: &Path, depth: usize) -> Option<SystemTime> {
    let meta = fs::symlink_metadata(path).ok()?;
    let mut newest = meta.modified().ok()?;
    if meta.file_type().is_dir() {
        if depth > MAX_LEFTOVER_DEPTH {
            return None;
        }
        for item in fs::read_dir(path).ok()? {
            let item = item.ok()?;
            newest = newest.max(newest_change(&item.path(), depth + 1)?);
        }
    }
    Some(newest)
}

/// Removes the folders of snapshots and deletions under `versions` that broke off: those
/// unchanged for [`STALE_AFTER`] before `clock`. Anything newer, or with a time after
/// `clock` or one that cannot be read, stays, so a snapshot still being written here or
/// on another device is never touched. Links and files are left alone; errors are passed
/// over, the next snapshot tries again.
fn clean_up(versions: &Path, clock: SystemTime) {
    let Ok(listing) = fs::read_dir(versions) else {
        return;
    };
    for item in listing.flatten() {
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if !name.starts_with(UNFINISHED) && !name.starts_with(DELETING) {
            continue;
        }
        let path = item.path();
        if !is_real_dir(&path) {
            continue;
        }
        let stale = newest_change(&path, 0)
            .and_then(|changed| clock.duration_since(changed).ok())
            .is_some_and(|age| age >= STALE_AFTER);
        if stale {
            // Removes links themselves, never what they point to.
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Copies `files` of `root` into the folder `into` and writes its `fassung.yml` last.
fn fill(
    root: &Path,
    files: &BTreeSet<PathBuf>,
    into: &Path,
    snapshot: &Snapshot,
) -> Result<(), VersionError> {
    let mut budget = MAX_SERIES_BYTES;
    for relative in files {
        let source = root.join(relative);
        let too_large = || {
            invalid(format!(
                "Die Reihe ist zu groß für eine Fassung (über {MAX_SERIES_MB} MB)."
            ))
        };
        // Collected as a plain file; a link put on the way since is not followed.
        let size = fs::symlink_metadata(&source)
            .ok()
            .filter(|_| is_plain(root, relative, Kind::File))
            .map(|meta| meta.len())
            .ok_or_else(|| {
                VersionError::Read(format!(
                    "{}: Die Datei ist nicht mehr da.",
                    source.display()
                ))
            })?;
        // Before reading: a huge file is never taken into memory.
        if size > budget {
            return Err(too_large());
        }
        let bytes = fs::read(&source).map_err(|e| read_error(&source, &e))?;
        budget = budget
            .checked_sub(bytes.len() as u64)
            .ok_or_else(too_large)?;
        let target = into.join(relative);
        write_new(&target, &bytes).map_err(|e| write_error(&target, &e))?;
    }
    let target = into.join(VERSION_FILE);
    write_new(&target, version_file(snapshot).as_bytes()).map_err(|e| write_error(&target, &e))
}

fn read_snapshot(versions: &Path, id: &str) -> Option<Snapshot> {
    let folder = versions.join(id);
    if !is_real_dir(&folder) {
        return None;
    }
    let file = folder.join(VERSION_FILE);
    let meta = fs::symlink_metadata(&file).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_VERSION_FILE_BYTES {
        return None;
    }
    parse_version_file(id, &fs::read_to_string(&file).ok()?)
}

/// The snapshots of the series folder `root`, the newest first. Folders under
/// `fassungen/` without a readable `fassung.yml` are passed over; without `fassungen/`
/// there are none. Writes nothing.
///
/// # Errors
///
/// `Read` if `fassungen/` cannot be read, `Invalid` if it is a link.
pub fn list(root: &Path) -> Result<Vec<Snapshot>, VersionError> {
    let versions = versions_folder(root)?;
    let mut snapshots: Vec<Snapshot> = children(&versions)?
        .iter()
        .filter_map(|id| read_snapshot(&versions, id))
        .collect();
    snapshots.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
    Ok(snapshots)
}

/// Whether `fassungen/` lies inside the series folder once links are resolved.
fn versions_inside(versions: &Path, root: &Path) -> bool {
    match (fs::canonicalize(versions), fs::canonicalize(root)) {
        (Ok(versions), Ok(root)) => versions.starts_with(root),
        _ => false,
    }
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
fn check_target(root: &Path, relative: &Path) -> Result<bool, VersionError> {
    let refused = || {
        invalid(format!(
            "{}: Am Ziel liegt eine Verknüpfung oder etwas anderes als eine Datei, Writer überschreibt es nicht.",
            shown(relative)
        ))
    };
    let mut path = root.to_owned();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        if !matches!(part, Component::Normal(_)) {
            return Err(refused());
        }
        path.push(part);
        let last = parts.peek().is_none();
        match fs::symlink_metadata(&path) {
            Ok(meta) if last && meta.file_type().is_file() => return Ok(true),
            Ok(meta) if !last && meta.file_type().is_dir() => {}
            Ok(_) => return Err(refused()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(read_error(&path, &e)),
        }
    }
    Err(refused())
}

/// Puts `bytes` in the place of the file `relative` below `root`: written whole beside
/// it first, then renamed onto it, so the file holds the old or the new content at any
/// moment. Folders on the way that are missing are made.
fn write_back(root: &Path, relative: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = root.join(relative);
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io::Error::other("kein Dateiname"))?;
    let folder = target
        .parent()
        .ok_or_else(|| io::Error::other("kein Ordner"))?;
    // A link put on the way since the first check is not written through.
    if check_target(root, relative).is_err() {
        return Err(io::Error::other(
            "Am Ziel liegt inzwischen eine Verknüpfung",
        ));
    }
    fs::create_dir_all(folder)?;
    let beside = folder.join(format!(".{name}{RESTORING}"));
    // Left over from a run that broke off; it is Writer's own.
    if fs::symlink_metadata(&beside).is_ok_and(|m| m.file_type().is_file()) {
        fs::remove_file(&beside)?;
    }
    // The file keeps the rights it had.
    let rights = fs::symlink_metadata(&target).ok().map(|m| m.permissions());
    match write_new(&beside, bytes) {
        Ok(()) => {}
        // Something else lies there (a link, a folder): not Writer's own, it stays.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
        Err(e) => {
            let _ = fs::remove_file(&beside);
            return Err(e);
        }
    }
    let moved = rights
        .map_or(Ok(()), |rights| fs::set_permissions(&beside, rights))
        .and_then(|()| fs::rename(&beside, &target));
    if moved.is_err() {
        let _ = fs::remove_file(&beside);
    }
    moved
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
/// link is followed or replaced.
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
    let (folder, scope) = resolve(root, &Side::Snapshot(id.to_owned()))?;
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
        if check_target(root, &relative)? {
            if same_content(&folder, root, &relative)? {
                continue;
            }
            existing.push(relative.clone());
        }
        let source = folder.join(&relative);
        let meta = fs::symlink_metadata(&source).map_err(|e| read_error(&source, &e))?;
        size = size.saturating_add(meta.len());
        differing.push(relative);
    }
    if size > MAX_SERIES_BYTES {
        return Err(invalid(format!(
            "Die Fassung ist zu groß zum Wiederherstellen (über {MAX_SERIES_MB} MB)."
        )));
    }
    let left = match file {
        None => files_of(root, &scope)?.difference(&held).count(),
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
    let current = files_of(root, &backup_scope)?;
    if let Some(outside) = existing.iter().find(|path| !current.contains(*path)) {
        return Err(invalid(format!(
            "{}: Writer kann den aktuellen Stand dieser Datei nicht festhalten und überschreibt sie deshalb nicht. Das kommt vor, wenn sich seit der Fassung nur die Groß- und Kleinschreibung des Namens geändert hat.",
            shown(outside)
        )));
    }
    let backup = if current.is_empty() {
        None
    } else {
        Some(create(root, &backup_scope, Some(BACKUP_NAME), now)?)
    };

    let before = backup.as_ref().map_or_else(String::new, |b| {
        format!(" Der Stand davor liegt unter {VERSIONS}/{}.", b.id)
    });
    let mut budget = MAX_SERIES_BYTES;
    let mut restored = 0;
    for relative in &differing {
        let source = folder.join(relative);
        let failed = |reason: String| {
            VersionError::Restore(format!(
                "{}: {reason}. {restored} von {} Dateien sind wiederhergestellt.{before}",
                shown(relative),
                differing.len()
            ))
        };
        let size = fs::symlink_metadata(&source)
            .ok()
            .filter(|_| is_plain(&folder, relative, Kind::File))
            .map(|meta| meta.len())
            .ok_or_else(|| failed("Die Datei ist nicht mehr in der Fassung".to_owned()))?;
        if size > budget {
            return Err(failed(format!(
                "Die Fassung ist zu groß (über {MAX_SERIES_MB} MB)"
            )));
        }
        let bytes = fs::read(&source).map_err(|e| failed(e.to_string()))?;
        budget = budget.saturating_sub(bytes.len() as u64);
        write_back(root, relative, &bytes).map_err(|e| failed(e.to_string()))?;
        restored += 1;
    }
    Ok(Restored {
        backup,
        restored,
        left,
    })
}

/// Removes the snapshot `id` of the series folder `root` with everything in it. Only a
/// folder directly under `fassungen/` that [`list`] shows is removed, no link is
/// followed, and no file of the series outside `fassungen/` is touched. The snapshot
/// leaves the list at once: its folder is renamed first and emptied after.
///
/// # Errors
///
/// `Missing` if there is no such snapshot, `Invalid` if `fassungen/` is a link or leads
/// out of the series, `Delete` if the folder cannot be removed. If only emptying it
/// failed, the snapshot is gone from the list and the message names what is left.
pub fn delete(root: &Path, id: &str) -> Result<(), VersionError> {
    let (folder, _) = resolve(root, &Side::Snapshot(id.to_owned()))?;
    let versions = versions_folder(root)?;
    if !versions_inside(&versions, root) {
        return Err(invalid(format!(
            "„{VERSIONS}“ führt aus der Reihe hinaus, Writer löscht dort nichts."
        )));
    }
    let failed = |path: &Path, e: &io::Error| {
        VersionError::Delete(format!(
            "Die Fassung wurde nicht gelöscht: {}: {e}",
            path.display()
        ))
    };
    let going = versions.join(format!("{DELETING}{id}"));
    match fs::symlink_metadata(&going) {
        // Left over from a deletion that broke off; it is Writer's own.
        Ok(meta) if meta.file_type().is_dir() => {
            fs::remove_dir_all(&going).map_err(|e| failed(&going, &e))?;
        }
        Ok(_) => {
            return Err(VersionError::Delete(format!(
                "Die Fassung wurde nicht gelöscht: {}: Der Name ist belegt.",
                going.display()
            )));
        }
        Err(_) => {}
    }
    fs::rename(&folder, &going).map_err(|e| failed(&folder, &e))?;
    // Removes links themselves, never what they point to.
    fs::remove_dir_all(&going).map_err(|e| {
        VersionError::Delete(format!(
            "Die Fassung ist gelöscht und steht nicht mehr in der Liste, ein Rest ihres Ordners liegt aber noch unter {VERSIONS}/{DELETING}{id}: {e}"
        ))
    })
}

/// Where the files of `side` lie, and the scope of a snapshot.
fn resolve(root: &Path, side: &Side) -> Result<(PathBuf, Option<Scope>), VersionError> {
    match side {
        Side::Current => Ok((root.to_owned(), None)),
        Side::Snapshot(id) => {
            let versions = versions_folder(root)?;
            let snapshot = is_single(id)
                .then(|| read_snapshot(&versions, id))
                .flatten()
                .ok_or_else(|| VersionError::Missing(id.clone()))?;
            Ok((versions.join(id), Some(snapshot.scope)))
        }
    }
}

struct Pair {
    older: PathBuf,
    newer: PathBuf,
    scope: Scope,
}

fn pair(root: &Path, older: &Side, newer: &Side) -> Result<Pair, VersionError> {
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
    let pair = pair(root, older, newer)?;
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
fn same_content(older: &Path, newer: &Path, relative: &Path) -> Result<bool, VersionError> {
    let open = |base: &Path| {
        let path = base.join(relative);
        if !is_plain(base, relative, Kind::File) {
            return Err(VersionError::Read(format!(
                "{}: Die Datei ist nicht mehr da.",
                path.display()
            )));
        }
        let file = fs::File::open(&path).map_err(|e| read_error(&path, &e))?;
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
fn text_of(base: &Path, relative: &Path, present: bool) -> Result<String, VersionError> {
    if !present {
        return Ok(String::new());
    }
    let path = base.join(relative);
    if !is_plain(base, relative, Kind::File) {
        return Err(VersionError::Read(format!(
            "{}: Die Datei ist nicht mehr da.",
            path.display()
        )));
    }
    let meta = fs::symlink_metadata(&path).map_err(|e| read_error(&path, &e))?;
    if meta.len() > MAX_MARKDOWN_BYTES {
        return Err(invalid(format!(
            "{}: Die Datei ist zu groß für den Vergleich.",
            shown(relative)
        )));
    }
    let bytes = fs::read(&path).map_err(|e| read_error(&path, &e))?;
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
    let pair = pair(root, older, newer)?;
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
        parse_version_file, scalar, slug, store, version_file,
    };
    use chrono::NaiveDate;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 12)
            .and_then(|d| d.and_hms_opt(14, 30, 0))
            .expect("date")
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

        clean_up(&versions, clock);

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
        clean_up(&versions, now + STALE_AFTER + Duration::from_secs(3600));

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
        assert_eq!(newest_change(&deep, 0), None);

        clean_up(&versions, now + STALE_AFTER + Duration::from_secs(3600));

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

        let made = store(dir.path(), &Scope::Series, None, &files, now(), clock).expect("made");

        assert!(!unfinished.exists());
        assert!(versions.join(&made.id).join("reihe.yml").is_file());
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
            dir.path(),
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
            dir.path(),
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
