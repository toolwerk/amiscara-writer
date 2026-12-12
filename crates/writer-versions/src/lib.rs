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
//! of them differs.
//!
//! Identifiers are English, YAML keys and messages German.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};

use chrono::NaiveDateTime;
use writer_model::{ALMANAC, BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES};
use yaml_rust2::{Yaml, YamlLoader};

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
/// Folders below `almanach/` deeper than this are not copied.
const MAX_ALMANAC_DEPTH: usize = 16;
const CREATED_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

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
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(reason) => f.write_str(reason),
            Self::Missing(id) => write!(f, "Die Fassung „{id}“ gibt es nicht (mehr)."),
            Self::Read(reason) => write!(f, "Lesen fehlgeschlagen: {reason}"),
            Self::Write(reason) => write!(f, "Die Fassung wurde nicht angelegt: {reason}"),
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
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', '\0']) {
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

fn is_real_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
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
        if is_real_file(&self.base.join(&relative)) {
            self.files.insert(relative);
        }
    }

    fn book(&mut self, book: &str) -> Result<(), VersionError> {
        let folder = Path::new(BOOKS).join(book);
        if !is_real_dir(&self.base.join(&folder)) {
            return Ok(());
        }
        self.file(folder.join(BOOK_FILE));
        let manuscript = folder.join(MANUSCRIPT);
        if !is_real_dir(&self.base.join(&manuscript)) {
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
        if depth > MAX_ALMANAC_DEPTH || !is_real_dir(&self.base.join(folder)) {
            return Ok(());
        }
        for name in children(&self.base.join(folder))? {
            let child = folder.join(name);
            if is_real_dir(&self.base.join(&child)) {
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
                if is_real_dir(&self.base.join(&manuscript)) {
                    self.file(manuscript.join(file));
                }
            }
            Scope::Book { book } => self.book(book)?,
            Scope::Series => {
                self.file(PathBuf::from(SERIES_FILE));
                if is_real_dir(&self.base.join(BOOKS)) {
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

/// `text` as a double-quoted YAML scalar.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' || c == '\u{feff}' => {
                out.push_str(&format!("\\u{:04X}", u32::from(c) & 0xFFFF));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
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

/// Reads the text of a `fassung.yml`; `None` if it does not describe a snapshot.
fn parse_version_file(id: &str, text: &str) -> Option<Snapshot> {
    let docs = YamlLoader::load_from_str(text).ok()?;
    let doc = docs.first()?;
    let Yaml::Hash(_) = doc else { return None };
    let string = |key: &str| doc[key].as_str().map(str::to_owned);
    let scope = match doc["umfang"].as_str()? {
        "reihe" => Scope::Series,
        "band" => Scope::Book {
            book: string("band")?,
        },
        "kapitel" => Scope::Chapter {
            book: string("band")?,
            file: string("kapitel")?,
        },
        _ => return None,
    };
    scope.check().ok()?;
    let created = NaiveDateTime::parse_from_str(doc["erstellt"].as_str()?, CREATED_FORMAT).ok()?;
    let name = match &doc["name"] {
        Yaml::BadValue | Yaml::Null => None,
        value => clean_name(Some(value.as_str()?)).ok()?,
    };
    let files = doc["dateien"]
        .as_i64()
        .and_then(|n| usize::try_from(n).ok())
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
/// the scope cannot be read, `Write` if the snapshot cannot be written. Nothing is left
/// behind then.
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

    let versions = versions_folder(root)?;
    fs::create_dir_all(&versions).map_err(|e| write_error(&versions, &e))?;
    // A link put in place meanwhile would lead out of the series.
    let inside = match (fs::canonicalize(&versions), fs::canonicalize(root)) {
        (Ok(versions), Ok(root)) => versions.starts_with(root),
        _ => false,
    };
    if !inside {
        return Err(invalid(format!(
            "„{VERSIONS}“ führt aus der Reihe hinaus, Writer legt dort nichts ab."
        )));
    }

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
        let written = fill(root, &files, &unfinished, &snapshot).and_then(|()| {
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
        // Collected as a plain file; a link put there since is not followed.
        if !is_real_file(&source) {
            return Err(VersionError::Read(format!(
                "{}: Die Datei ist nicht mehr da.",
                source.display()
            )));
        }
        let bytes = fs::read(&source).map_err(|e| read_error(&source, &e))?;
        budget = budget
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| invalid("Die Reihe ist zu groß für eine Fassung (über 256 MB)."))?;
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
                let (a, b) = (pair.older.join(path), pair.newer.join(path));
                let same = fs::read(&a).map_err(|e| read_error(&a, &e))?
                    == fs::read(&b).map_err(|e| read_error(&b, &e))?;
                if same {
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

/// The text of the file `relative` below `base`; empty if `present` says it is not there.
fn text_of(base: &Path, relative: &Path, present: bool) -> Result<String, VersionError> {
    if !present {
        return Ok(String::new());
    }
    let path = base.join(relative);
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
    Ok(diff_text(&old, &new))
}

/// The diff of two texts, see [`diff`].
#[must_use]
pub fn diff_text(old: &str, new: &str) -> Vec<DiffLine> {
    let diff = similar::TextDiff::from_lines(old, new);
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
            for change in diff.iter_inline_changes(op) {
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
    use super::{Scope, Snapshot, clean_name, parse_version_file, quoted, slug, version_file};
    use chrono::NaiveDate;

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
        ] {
            assert_eq!(parse_version_file("x", text), None, "{text}");
        }
    }

    #[test]
    fn control_characters_are_escaped_in_yaml() {
        assert_eq!(quoted("a\tb"), "\"a\\u0009b\"");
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
}
