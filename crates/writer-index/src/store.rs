//! The SQLite cache of the mentions of a series.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, Transaction, params};
use sha2::{Digest, Sha256};
use writer_model::{
    BOOKS, ChapterMention, Entry, EntryKind, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES,
    MentionRules, SeriesFolder, read_text,
};

use crate::decision::{Decisions, read_decisions};
use crate::recognize::{Certainty, Recognizer};

/// Marks the file as an index of Writer ("AWIx").
const APPLICATION: i32 = 0x4157_4978;

/// The version of tables and recognition. To be raised with every change to either, so that
/// an older index is built anew.
const VERSION: i32 = 2;

const TABLES: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE chapter (
    id INTEGER PRIMARY KEY,
    book TEXT NOT NULL,
    file TEXT NOT NULL,
    position INTEGER NOT NULL,
    hash TEXT NOT NULL,
    UNIQUE (book, file)
);
CREATE TABLE mention (
    id INTEGER PRIMARY KEY,
    chapter INTEGER NOT NULL REFERENCES chapter (id) ON DELETE CASCADE,
    start INTEGER NOT NULL,
    stop INTEGER NOT NULL,
    line INTEGER NOT NULL,
    certainty INTEGER NOT NULL
);
CREATE INDEX mention_chapter ON mention (chapter);
CREATE TABLE candidate (
    mention INTEGER NOT NULL REFERENCES mention (id) ON DELETE CASCADE,
    rank INTEGER NOT NULL,
    kind TEXT NOT NULL,
    entry TEXT NOT NULL,
    PRIMARY KEY (mention, rank)
) WITHOUT ROWID;
CREATE INDEX candidate_entry ON candidate (kind, entry);
";

/// What the author reads when another program was writing the index for longer than Writer
/// waits ([`IndexError::is_busy`]).
pub const BUSY_TEXT: &str = "Ein anderes Programm schreibt gerade am Index. Bitte erneut aufrufen.";

/// How long Writer waits for another program that writes the index.
const WAIT: Duration = Duration::from_secs(5);

/// Why the index cannot be used. The text is for the author.
#[derive(Debug)]
pub enum IndexError {
    /// The place for the file cannot be used; the text says why.
    Location(String),
    Io(PathBuf, io::Error),
    Database(rusqlite::Error),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Location(why) => f.write_str(why),
            Self::Io(path, e) => write!(f, "{}: {e}", path.display()),
            Self::Database(_) if self.is_busy() => f.write_str(BUSY_TEXT),
            Self::Database(e) => write!(f, "Der Index lässt sich nicht lesen oder schreiben: {e}"),
        }
    }
}

impl IndexError {
    /// Whether another program was writing the index for longer than Writer waits.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Database(e) if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy))
    }
}

impl std::error::Error for IndexError {}

impl From<rusqlite::Error> for IndexError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Database(e)
    }
}

/// An entry of the almanac by kind and id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntryRef {
    pub kind: EntryKind,
    pub id: String,
}

/// A place in the manuscript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Folder of the book under `baende/`.
    pub book: String,
    /// File of the chapter in `manuskript/`.
    pub file: String,
    /// 1-based line.
    pub line: usize,
}

/// How often an entry is mentioned in a chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterAppearance {
    /// Folder of the book under `baende/`.
    pub book: String,
    /// File of the chapter in `manuskript/`.
    pub file: String,
    /// Places that surely mean the entry.
    pub certain: usize,
    /// Places that may mean it.
    pub suggested: usize,
}

/// Where an entry is mentioned, in the order of the series.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Appearances {
    /// The chapters with a certain place or a suggestion.
    pub chapters: Vec<ChapterAppearance>,
    /// The first certain place.
    pub first: Option<Place>,
    /// The last certain place.
    pub last: Option<Place>,
}

/// The mentions of a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookMentions {
    /// Folder of the book under `baende/`.
    pub book: String,
    /// Chapters that were read.
    pub chapters: usize,
    pub certain: usize,
    pub suggested: usize,
}

/// A mention as the index knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedMention {
    /// Where the name stands in the file, as it was when the index was updated.
    pub bytes: Range<usize>,
    /// 1-based line of its start.
    pub line: usize,
    pub certainty: Certainty,
    /// The entries it may mean; exactly one if it is certain.
    pub entries: Vec<EntryRef>,
}

/// The mentions of all chapters of a series in a file outside of its folder.
pub struct MentionIndex {
    db: Connection,
    path: PathBuf,
}

impl MentionIndex {
    /// Opens the index of the series in `root` in the folder `cache_dir`, which is created if
    /// it is missing; [`cache_dir()`] is the usual one. The name of the file follows from the
    /// path of the series.
    ///
    /// A file that is damaged or of another version is replaced by an empty index; the next
    /// [`MentionIndex::update`] fills it. Reading never waits for another program that is
    /// building the index (write-ahead log); only creating a new file may wait for one that
    /// creates it at the same time.
    ///
    /// # Errors
    ///
    /// If the folder lies inside the series, which Writer must not change, if a link or a
    /// folder stands where the file belongs, or if it cannot be written.
    pub fn open(cache_dir: &Path, root: &Path) -> Result<Self, IndexError> {
        let path = file_for(cache_dir, root)?;
        match fs::symlink_metadata(&path) {
            Ok(found) if !found.is_file() => {
                return Err(IndexError::Location(format!(
                    "{}: Hier liegt keine gewöhnliche Datei, Writer schreibt den Index nicht.",
                    path.display()
                )));
            }
            Ok(_) => match usable(&path)? {
                Found::Fits(db) => {
                    use_wal(&db);
                    return Ok(Self { db, path });
                }
                // Another program may be creating it right now: deleting would pull the file
                // away under its feet. Creating below checks again under the lock.
                Found::Fresh => {}
                Found::Foreign => discard(&path)?,
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(IndexError::Io(path, e)),
        }
        let mut db = connect(&path)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // Another process may have been faster.
        if version(&tx)? != (APPLICATION, VERSION) {
            tx.execute_batch(TABLES)?;
            tx.pragma_update(None, "application_id", APPLICATION)?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        tx.commit()?;
        use_wal(&db);
        Ok(Self { db, path })
    }

    /// The file of the index.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the index holds no chapter: new, replaced, never filled, or the series has
    /// no chapter Writer can read. Then the next [`MentionIndex::update`] reads every
    /// chapter of the series, which takes a while on a large one.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn is_empty(&self) -> Result<bool, IndexError> {
        let found: Option<i64> = self
            .db
            .query_row("SELECT 1 FROM chapter LIMIT 1", [], |row| row.get(0))
            .optional()?;
        Ok(found.is_none())
    }

    /// Brings the index to the state of the files: chapters whose text changed are read
    /// anew, all of them if the almanac or the rules of the series changed. Chapters that
    /// are gone or that Writer cannot read leave the index. Changes no file of the series.
    ///
    /// # Errors
    ///
    /// If the index cannot be written; then it stays as it was.
    pub fn update(&mut self, folder: &SeriesFolder) -> Result<(), IndexError> {
        self.write(folder, false)
    }

    /// Like [`MentionIndex::update`], but reads every chapter anew.
    ///
    /// # Errors
    ///
    /// If the index cannot be written; then it stays as it was.
    pub fn rebuild(&mut self, folder: &SeriesFolder) -> Result<(), IndexError> {
        self.write(folder, true)
    }

    /// Like [`MentionIndex::update`], but without waiting for another program that is
    /// writing the index, as a build started for an earlier load or `amiscara-writer index`
    /// may be. Returns `false` if one is: then the index stays as it was, and its mentions are
    /// those of the last finished update.
    ///
    /// # Errors
    ///
    /// If the index cannot be written for another reason; then it stays as it was.
    pub fn try_update(&mut self, folder: &SeriesFolder) -> Result<bool, IndexError> {
        self.db.busy_timeout(Duration::ZERO)?;
        let updated = self.write(folder, false);
        self.db.busy_timeout(WAIT)?;
        match updated {
            Ok(()) => Ok(true),
            Err(e) if e.is_busy() => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Whether the index was made with the names, rules and decisions of `folder` and holds
    /// a chapter. If not, the next [`MentionIndex::update`] reads every chapter of the
    /// series, which takes a while on a large one. Changed chapters do not count: updating
    /// reads only them.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn is_current(&self, folder: &SeriesFolder) -> Result<bool, IndexError> {
        if self.is_empty()? {
            return Ok(false);
        }
        let (names, _, _) = names_of(folder);
        Ok(self
            .db
            .prepare_cached("SELECT 1 FROM meta WHERE key = 'names' AND value = ?1")?
            .exists([&names])?)
    }

    fn write(&mut self, folder: &SeriesFolder, all: bool) -> Result<(), IndexError> {
        let (names, rules, decisions) = names_of(folder);
        let recognizer = Recognizer::new(&folder.entries, rules);
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let same_names = tx
            .prepare("SELECT 1 FROM meta WHERE key = 'names' AND value = ?1")?
            .exists([&names])?;
        if all || !same_names {
            tx.execute("DELETE FROM chapter", [])?;
        }
        let mut known: HashMap<(String, String), (i64, String)> = tx
            .prepare("SELECT id, book, file, hash FROM chapter")?
            .query_map([], |row| {
                Ok(((row.get(1)?, row.get(2)?), (row.get(0)?, row.get(3)?)))
            })?
            .collect::<Result<_, _>>()?;
        // Like loading: no more than the largest series in all.
        let mut budget = MAX_SERIES_BYTES;
        let mut position = 0_i64;
        for book in &folder.books {
            for chapter in &book.chapters {
                let path = Path::new(BOOKS)
                    .join(&book.folder)
                    .join(MANUSCRIPT)
                    .join(&chapter.file);
                let Ok(text) = read_text(&folder.root, &path, MAX_MARKDOWN_BYTES.min(budget))
                else {
                    continue;
                };
                budget -= text.len() as u64;
                position += 1;
                let hash = hex(&Sha256::digest(text.as_bytes()));
                let key = (book.folder.clone(), chapter.file.clone());
                if let Some((id, old)) = known.get(&key)
                    && *old == hash
                {
                    tx.prepare_cached("UPDATE chapter SET position = ?2 WHERE id = ?1")?
                        .execute(params![id, position])?;
                    known.remove(&key);
                    continue;
                }
                if let Some((id, _)) = known.remove(&key) {
                    tx.execute("DELETE FROM chapter WHERE id = ?1", [id])?;
                }
                tx.prepare_cached(
                    "INSERT INTO chapter (book, file, position, hash) VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute(params![key.0, key.1, position, hash])?;
                let id = tx.last_insert_rowid();
                add_mentions(&tx, id, &recognizer, &decisions, &folder.entries, &text)?;
            }
        }
        for (id, _) in known.into_values() {
            tx.execute("DELETE FROM chapter WHERE id = ?1", [id])?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('names', ?1)",
            [&names],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The mentions of the chapter `file` of the book folder `book`, by their start; empty
    /// for a chapter the index does not know.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn chapter(&self, book: &str, file: &str) -> Result<Vec<IndexedMention>, IndexError> {
        let mut statement = self.db.prepare_cached(
            "SELECT m.id, m.start, m.stop, m.line, m.certainty, c.kind, c.entry
             FROM chapter ch
             JOIN mention m ON m.chapter = ch.id
             JOIN candidate c ON c.mention = m.id
             WHERE ch.book = ?1 AND ch.file = ?2
             ORDER BY m.start, m.id, c.rank",
        )?;
        let mut rows = statement.query([book, file])?;
        let mut found: Vec<IndexedMention> = Vec::new();
        let mut last = None;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            if last != Some(id) {
                last = Some(id);
                let certainty: usize = row.get(4)?;
                found.push(IndexedMention {
                    bytes: row.get(1)?..row.get(2)?,
                    line: row.get(3)?,
                    // Written by this version, so it is one of them.
                    certainty: (Certainty::ALL.get(certainty).copied())
                        .unwrap_or(Certainty::Ambiguous),
                    entries: Vec::new(),
                });
            }
            if let (Some(mention), Some(entry)) = (found.last_mut(), entry_ref(row, 5)?) {
                mention.entries.push(entry);
            }
        }
        Ok(found)
    }

    /// Where the entry is mentioned; empty if nowhere.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn appearances(&self, kind: EntryKind, id: &str) -> Result<Appearances, IndexError> {
        let found = self.find_appearances(Some((kind, id)))?;
        Ok(found.into_iter().next().map(|(_, a)| a).unwrap_or_default())
    }

    /// Every entry that is mentioned with its appearances, by kind and id.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn register(&self) -> Result<Vec<(EntryRef, Appearances)>, IndexError> {
        self.find_appearances(None)
    }

    fn find_appearances(
        &self,
        only: Option<(EntryKind, &str)>,
    ) -> Result<Vec<(EntryRef, Appearances)>, IndexError> {
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT c.kind, c.entry, ch.book, ch.file,
                    sum(m.certainty < {FIRST_SUGGESTION}), sum(m.certainty >= {FIRST_SUGGESTION}),
                    min(CASE WHEN m.certainty < {FIRST_SUGGESTION} THEN m.line END),
                    max(CASE WHEN m.certainty < {FIRST_SUGGESTION} THEN m.line END)
             FROM candidate c
             JOIN mention m ON m.id = c.mention
             JOIN chapter ch ON ch.id = m.chapter
             WHERE ?1 IS NULL OR (c.kind = ?1 AND c.entry = ?2)
             GROUP BY c.kind, c.entry, ch.id
             ORDER BY c.kind, c.entry, ch.position"
        ))?;
        let mut rows = statement.query(params![
            only.map(|(kind, _)| kind.folder()),
            only.map(|(_, id)| id)
        ])?;
        let mut found: Vec<(EntryRef, Appearances)> = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(entry) = entry_ref(row, 0)? else {
                continue;
            };
            if found.last().is_none_or(|(last, _)| *last != entry) {
                found.push((entry, Appearances::default()));
            }
            let Some((_, appearances)) = found.last_mut() else {
                continue;
            };
            let (book, file): (String, String) = (row.get(2)?, row.get(3)?);
            let place = |line: Option<usize>| {
                line.map(|line| Place {
                    book: book.clone(),
                    file: file.clone(),
                    line,
                })
            };
            let (first, last) = (place(row.get(6)?), place(row.get(7)?));
            appearances.first = appearances.first.take().or(first);
            appearances.last = last.or(appearances.last.take());
            appearances.chapters.push(ChapterAppearance {
                book,
                file,
                certain: row.get(4)?,
                suggested: row.get(5)?,
            });
        }
        Ok(found)
    }

    /// Every certain mention, wiki-links included, with its entry, in the order of the
    /// series and by line, as the register of the figures takes them
    /// ([`SeriesFolder::figure_register`]). Suggestions are left out. Empty for an empty
    /// index.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn certain_places(&self) -> Result<Vec<ChapterMention>, IndexError> {
        self.certain_from(LINK)
    }

    /// Like [`MentionIndex::certain_places`], but without wiki-links, as the timeline takes
    /// them ([`SeriesFolder::timeline_with`]): whoever loads the series reads the links
    /// already ([`SeriesFolder::links`]), and on a large series they are most of the rows.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn certain_names(&self) -> Result<Vec<ChapterMention>, IndexError> {
        self.certain_from(LINK + 1)
    }

    /// The certain mentions from the certainty `first` on.
    fn certain_from(&self, first: usize) -> Result<Vec<ChapterMention>, IndexError> {
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT c.kind, c.entry, ch.book, ch.file, m.line
             FROM mention m
             JOIN chapter ch ON ch.id = m.chapter
             JOIN candidate c ON c.mention = m.id
             WHERE m.certainty >= {first} AND m.certainty < {FIRST_SUGGESTION}
             ORDER BY ch.position, m.line, m.start, c.rank"
        ))?;
        let mut rows = statement.query([])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(EntryRef { kind, id }) = entry_ref(row, 0)? else {
                continue;
            };
            found.push(ChapterMention {
                book: row.get(2)?,
                chapter: row.get(3)?,
                line: row.get(4)?,
                kind,
                id,
            });
        }
        Ok(found)
    }

    /// The mentions of every book with a chapter in the index, in the order of the series.
    ///
    /// # Errors
    ///
    /// If the index cannot be read.
    pub fn books(&self) -> Result<Vec<BookMentions>, IndexError> {
        let mut statement = self.db.prepare(&format!(
            "SELECT ch.book, count(DISTINCT ch.id),
                    count(CASE WHEN m.certainty < {FIRST_SUGGESTION} THEN 1 END),
                    count(CASE WHEN m.certainty >= {FIRST_SUGGESTION} THEN 1 END)
             FROM chapter ch LEFT JOIN mention m ON m.chapter = ch.id
             GROUP BY ch.book ORDER BY min(ch.position)"
        ))?;
        let books = statement.query_map([], |row| {
            Ok(BookMentions {
                book: row.get(0)?,
                chapters: row.get(1)?,
                certain: row.get(2)?,
                suggested: row.get(3)?,
            })
        })?;
        Ok(books.collect::<Result<_, _>>()?)
    }
}

/// What the index of `folder` is made with: the fingerprint of names, rules and decisions,
/// the rules and the decisions.
fn names_of(folder: &SeriesFolder) -> (String, &MentionRules, Decisions) {
    static DEFAULT: std::sync::LazyLock<MentionRules> =
        std::sync::LazyLock::new(MentionRules::default);
    let rules = folder.series.as_ref().map_or(&*DEFAULT, |s| &s.mentions);
    // Unreadable decisions count as none; the list of findings says why.
    let decisions = Decisions::new(&read_decisions(&folder.root).unwrap_or_default());
    let mut names = fingerprint(&folder.entries, rules);
    if !decisions.is_empty() {
        names = format!("{names}:{}", decisions.fingerprint());
    }
    (names, rules, decisions)
}

/// The number of the first certainty in [`Certainty::ALL`] that is a suggestion; a mention
/// is stored with its position there.
const FIRST_SUGGESTION: usize = 4;
const _: () = assert!(matches!(
    Certainty::ALL[FIRST_SUGGESTION],
    Certainty::Ambiguous
));
const _: () = assert!(matches!(
    Certainty::ALL[FIRST_SUGGESTION - 1],
    Certainty::Confirmed
));

/// The number of [`Certainty::Link`] in [`Certainty::ALL`].
const LINK: usize = 0;
const _: () = assert!(matches!(Certainty::ALL[LINK], Certainty::Link));

fn entry_ref(row: &rusqlite::Row, at: usize) -> Result<Option<EntryRef>, rusqlite::Error> {
    let folder: String = row.get(at)?;
    let id = row.get(at + 1)?;
    Ok(EntryKind::from_folder(&folder).map(|kind| EntryRef { kind, id }))
}

fn add_mentions(
    tx: &Transaction,
    chapter: i64,
    recognizer: &Recognizer,
    decisions: &Decisions,
    entries: &[Entry],
    text: &str,
) -> Result<(), rusqlite::Error> {
    let mut mention = tx.prepare_cached(
        "INSERT INTO mention (chapter, start, stop, line, certainty) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut candidate = tx.prepare_cached(
        "INSERT INTO candidate (mention, rank, kind, entry) VALUES (?1, ?2, ?3, ?4)",
    )?;
    let found = recognizer.mentions(text);
    for found in decisions.apply(text, found, entries).mentions {
        let certainty = Certainty::ALL.iter().position(|c| *c == found.certainty);
        mention.execute(params![
            chapter,
            found.bytes.start,
            found.bytes.end,
            found.line,
            certainty
        ])?;
        let id = tx.last_insert_rowid();
        for (rank, at) in found.entries.iter().enumerate() {
            let entry = &entries[*at];
            candidate.execute(params![id, rank, entry.kind.folder(), entry.id])?;
        }
    }
    Ok(())
}

/// What lies at the place of the index.
enum Found {
    /// An index of this version.
    Fits(Connection),
    /// A database without application id, version and tables: empty, or being created by
    /// another program right now.
    Fresh,
    /// Damaged, of another version or no index at all.
    Foreign,
}

/// What the file at `path` is.
fn usable(path: &Path) -> Result<Found, IndexError> {
    let checked = connect(path).and_then(|db| {
        let found = version(&db)?;
        // Writer creates tables and version in one transaction: tables without a version
        // are not its own.
        if found == (0, 0)
            && db.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
                row.get::<_, i64>(0)
            })? == 0
        {
            return Ok(Found::Fresh);
        }
        let fits = found == (APPLICATION, VERSION)
            && db.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0))? == "ok";
        Ok(if fits {
            Found::Fits(db)
        } else {
            Found::Foreign
        })
    });
    match checked {
        Err(e)
            if matches!(
                e.sqlite_error_code(),
                Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
            ) =>
        {
            Ok(Found::Foreign)
        }
        other => Ok(other?),
    }
}

/// Keeps the index in a write-ahead log, so that reading never waits for another program
/// that is building it. Switching needs the file for a moment alone; if another program
/// holds it, the index stays as it is and the next opening tries again. It works either way.
fn use_wal(db: &Connection) {
    let mode = db.busy_timeout(Duration::ZERO).ok().and_then(|()| {
        db.query_row("PRAGMA journal_mode = WAL", [], |row| {
            row.get::<_, String>(0)
        })
        .ok()
    });
    if mode.is_some_and(|mode| mode.eq_ignore_ascii_case("wal")) {
        // A cache: with the write-ahead log a crash of the system may lose the last update,
        // but never damages the file, and no commit waits for the disk. Without it the
        // file keeps the safe default.
        let _ = db.pragma_update(None, "synchronous", "NORMAL");
    }
    let _ = db.busy_timeout(WAIT);
}

fn connect(path: &Path) -> Result<Connection, rusqlite::Error> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(WAIT)?;
    db.pragma_update(None, "foreign_keys", true)?;
    Ok(db)
}

/// `application_id` and `user_version`.
fn version(db: &Connection) -> Result<(i32, i32), rusqlite::Error> {
    let get = |name| db.pragma_query_value(None, name, |row| row.get(0));
    Ok((get("application_id")?, get("user_version")?))
}

/// Deletes the file `path` and what SQLite keeps beside it.
fn discard(path: &Path) -> Result<(), IndexError> {
    for suffix in ["-journal", "-wal", "-shm", ""] {
        let mut name = OsString::from(path);
        name.push(suffix);
        match fs::remove_file(&name) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(IndexError::Io(name.into(), e));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The file for the series in `root` in the folder `cache_dir`, which is created.
fn file_for(cache_dir: &Path, root: &Path) -> Result<PathBuf, IndexError> {
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |e| IndexError::Io(path, e)
    };
    let root = root.canonicalize().map_err(io(root))?;
    let wanted = std::path::absolute(cache_dir).map_err(io(cache_dir))?;
    // Nothing may be created in the series, not even the folder: look at the part that is
    // there already.
    let there = wanted.ancestors().find(|p| p.exists());
    let there = there.unwrap_or(&wanted);
    let rest = wanted.strip_prefix(there).unwrap_or(Path::new(""));
    let real = there.canonicalize().map_err(io(there))?;
    if lies_in(&real, &root) {
        return Err(IndexError::Location(format!(
            "{}: Der Index darf nicht im Ordner der Reihe liegen.",
            cache_dir.display()
        )));
    }
    if rest.components().any(|c| c == Component::ParentDir) {
        return Err(IndexError::Location(format!(
            "{}: `..` hinter einem Ordner, den es nicht gibt.",
            cache_dir.display()
        )));
    }
    let folder = real.join(rest);
    fs::create_dir_all(&folder).map_err(io(&folder))?;
    let name = hex(&Sha256::digest(root.as_os_str().as_encoded_bytes()));
    Ok(folder.join(format!("{name}.sqlite")))
}

/// Whether `path` is the folder `root` or lies below it. Asks the system as well: macOS
/// reaches the same folder under two paths (`/Users` and `/System/Volumes/Data/Users`).
fn lies_in(path: &Path, root: &Path) -> bool {
    if path.starts_with(root) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let same = |path: &Path| fs::metadata(path).map(|m| (m.dev(), m.ino())).ok();
        let root = same(root);
        root.is_some() && path.ancestors().any(|above| same(above) == root)
    }
    #[cfg(not(unix))]
    false
}

/// The folder for the indexes of all series of this user, or `None` if the system names no
/// place for it. Nothing in it is worth a backup.
#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    let set = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = if cfg!(target_os = "macos") {
        set("HOME")?
            .join("Library/Caches")
            .join("net.staude.amiscara.writer")
    } else if cfg!(windows) {
        set("LOCALAPPDATA")?.join("amiscara-writer")
    } else {
        set("XDG_CACHE_HOME")
            .or_else(|| Some(set("HOME")?.join(".cache")))?
            .join("amiscara-writer")
    };
    Some(base.join("erwaehnungen"))
}

/// Tells whether the names and rules are the ones the index was made with.
fn fingerprint(entries: &[Entry], rules: &MentionRules) -> String {
    let mut hash = Sha256::new();
    let mut add = |text: &str| {
        // With its length, so that no two lists look the same.
        hash.update((text.len() as u64).to_le_bytes());
        hash.update(text);
    };
    for entry in entries {
        add(entry.kind.folder());
        add(&entry.id);
        add(&entry.name);
        for alias in &entry.aliases {
            add(alias);
        }
        add("");
    }
    // The order of the rules says nothing. `ignored` only holds back new names and
    // changes no mention, so ignoring a word keeps the index.
    for words in [&rules.titles, &rules.exceptions] {
        let words: HashSet<&str> = words.iter().map(String::as_str).collect();
        let mut words: Vec<&str> = words.into_iter().collect();
        words.sort_unstable();
        add(&words.len().to_string());
        for word in words {
            add(word);
        }
    }
    hex(&hash.finalize())
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(test)]
mod tests {
    use writer_model::MentionRules;

    use super::{FIRST_SUGGESTION, fingerprint};
    use crate::Certainty;

    #[test]
    fn ignored_words_keep_the_fingerprint() {
        let rules = MentionRules {
            exceptions: vec!["stempel".to_owned()],
            ..MentionRules::default()
        };
        let ignoring = MentionRules {
            ignored: vec!["quastenfels".to_owned()],
            ..rules.clone()
        };
        assert_eq!(fingerprint(&[], &rules), fingerprint(&[], &ignoring));
        let excepting = MentionRules {
            exceptions: vec!["stempel".to_owned(), "quastenfels".to_owned()],
            ..rules.clone()
        };
        assert_ne!(fingerprint(&[], &rules), fingerprint(&[], &excepting));
    }

    #[test]
    fn certain_mentions_come_first() {
        for (at, certainty) in Certainty::ALL.iter().enumerate() {
            assert_eq!(certainty.is_certain(), at < FIRST_SUGGESTION);
        }
    }
}
