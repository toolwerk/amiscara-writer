//! Turning an existing book repository into a series folder, in place.
//!
//! The repository has its books in a folder of its own name, each with a book file of its
//! own name ([`Source`]). [`plan`] says what would change and writes nothing; [`apply`]
//! makes exactly these changes: values in the front matter of chapters that are no
//! readable YAML get quotes, the book files become `band.yml`, `reihe.yml` is created and
//! the folder with the books becomes `baende/`. No field is renamed and no text behind the
//! front matter changes.
//!
//! Nothing is written while the plan has a problem. No link is followed, no file is
//! replaced by a rename and a file changed since it was read is not overwritten (see
//! [`writer_core::OpenDir`]). If a step fails, the steps before it stay and a new run goes
//! on from there. Rules for authors: `docs/format.md`, section "Buch-Repo umwandeln".

use std::fmt;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use writer_core::{DirEntryKind, OpenDir, OpenRefusal, ReplaceError};

use crate::book::read_book;
use crate::chapter::{self, read_chapter};
use crate::diagnostic::{Diagnostic, Severity, write_located};
use crate::folder::{
    BOOK_FILE, BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, NotWritable, SERIES_FILE, check_writable,
    is_markdown, natural, printable_path, size,
};
use crate::goal::{after_key, split_comment};
use crate::series::read_series;
use crate::text::lines;
use crate::wiki::fold;
use crate::yaml::{self, MAX_YAML_BYTES, Value, quoted, shown};

const NO_FOLDER: &str = "Unter diesem Pfad liegt kein Ordner.";
const LOCKED: &str = "Die Datei ist schreibgeschützt, Writer kann sie nicht ändern.";
const LINK: &str = "Verknüpfung, Writer ändert dort nichts.";

/// How the repository names what a series folder calls `baende/` and `band.yml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The folder with the books.
    pub books: String,
    /// The file with the facts of a book in the folder of the book.
    pub book_file: String,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            books: "buecher".into(),
            book_file: "buch.yml".into(),
        }
    }
}

/// One change; its text is German for the author. Paths are relative to the folder as it
/// is before the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertStep {
    /// The values of `fields` in the front matter of the chapter get quotes.
    QuoteFrontMatter { path: PathBuf, fields: Vec<String> },
    /// The book file at `path` becomes `band.yml`.
    RenameBookFile { path: PathBuf },
    /// `reihe.yml` is created with the title.
    CreateSeries { title: String },
    /// The folder with the books becomes `baende/`.
    RenameBooks { from: String },
}

impl fmt::Display for ConvertStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QuoteFrontMatter { path, fields } => {
                let fields: Vec<String> =
                    fields.iter().map(|f| format!("`{}`", shown(f))).collect();
                write!(
                    f,
                    "{}: Kopfdaten in Anführungszeichen setzen ({})",
                    printable_path(path),
                    fields.join(", ")
                )
            }
            Self::RenameBookFile { path } => {
                write!(f, "{}: umbenennen in `{BOOK_FILE}`", printable_path(path))
            }
            Self::CreateSeries { title } => {
                write!(f, "{SERIES_FILE}: anlegen mit dem Titel {}", quoted(title))
            }
            Self::RenameBooks { from } => write!(
                f,
                "{}/: umbenennen in `{BOOKS}/`",
                printable_path(Path::new(from))
            ),
        }
    }
}

/// What keeps the repository from being converted; its text is German for the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertProblem {
    /// Relative to the folder.
    pub path: PathBuf,
    /// 1-based line and field, if the problem has a place in the file.
    pub line: Option<usize>,
    pub field: Option<String>,
    pub message: String,
}

impl fmt::Display for ConvertProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", printable_path(&self.path))?;
        match self.line {
            Some(line) => write_located(f, line, self.field.as_deref(), &self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// What [`apply`] would do, in this order, and what stands in the way.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConvertPlan {
    pub steps: Vec<ConvertStep>,
    pub problems: Vec<ConvertProblem>,
    /// What the series will complain about afterwards; does not stop the conversion.
    pub notes: Vec<ConvertProblem>,
}

/// Why the folder was not converted. Unless it is [`ConvertError::Stopped`], nothing was
/// changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// The folder cannot be opened or listed; holds the reason.
    Folder(String),
    /// The plan has problems.
    Problems,
    /// The folder no longer gives the plan.
    Changed,
    /// In the folder at the path no files can be created, or none removed: then the empty
    /// file `left` stays there.
    NotWritable {
        path: PathBuf,
        reason: String,
        left: Option<String>,
    },
    /// A step failed; the steps in `done` are made and stay.
    Stopped {
        done: Vec<ConvertStep>,
        failed: ConvertStep,
        reason: String,
    },
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Folder(reason) => f.write_str(reason),
            Self::Problems => f.write_str(
                "Die Umwandlung hat noch offene Probleme. Nichts wurde geändert.",
            ),
            Self::Changed => f.write_str(
                "Der Ordner hat sich seit der Vorschau geändert. Nichts wurde geändert, bitte noch einmal versuchen.",
            ),
            Self::NotWritable { path, reason, left } => {
                let folder = if path.as_os_str().is_empty() {
                    printable_path(Path::new("."))
                } else {
                    printable_path(path)
                };
                match left {
                    None => write!(
                        f,
                        "Im Ordner `{folder}/` lassen sich keine Dateien anlegen ({reason}). Nichts wurde geändert."
                    ),
                    Some(left) => write!(
                        f,
                        "Im Ordner `{folder}/` lassen sich keine Dateien entfernen ({reason}). Dort liegt jetzt die leere Datei `{left}`, sie kann gelöscht werden. Sonst wurde nichts geändert."
                    ),
                }
            }
            Self::Stopped { failed, reason, .. } => write!(
                f,
                "Abgebrochen bei \"{failed}\": {reason} Die Schritte davor sind erledigt, ein neuer Aufruf macht danach weiter."
            ),
        }
    }
}

impl std::error::Error for ConvertError {}

/// A chapter whose front matter changes.
struct Edit {
    /// The folder `manuskript` and the file in it.
    folder: PathBuf,
    file: String,
    before: String,
    after: String,
}

/// Says what converting the folder `root` changes. Writes nothing. `title` is the title
/// for `reihe.yml`, needed only if that file is missing.
///
/// # Errors
///
/// [`ConvertError::Folder`] if `root` is no folder or cannot be read.
pub fn plan(
    root: &Path,
    source: &Source,
    title: Option<&str>,
) -> Result<ConvertPlan, ConvertError> {
    let dir = open_root(root)?;
    Ok(survey(&dir, source, title)?.0)
}

/// Converts the folder `root` as `plan` says; it must be the one [`plan`] gives for the
/// same arguments. Returns the steps made.
///
/// # Errors
///
/// See [`ConvertError`]. Only [`ConvertError::Stopped`] leaves anything changed.
pub fn apply(
    root: &Path,
    source: &Source,
    title: Option<&str>,
    plan: &ConvertPlan,
) -> Result<Vec<ConvertStep>, ConvertError> {
    apply_with(root, source, title, plan, &mut |_| {})
}

/// [`apply`], calling `before` ahead of every step; for tests that change the folder in
/// between.
///
/// # Errors
///
/// See [`apply`].
#[doc(hidden)]
pub fn apply_with(
    root: &Path,
    source: &Source,
    title: Option<&str>,
    plan: &ConvertPlan,
    before: &mut dyn FnMut(&ConvertStep),
) -> Result<Vec<ConvertStep>, ConvertError> {
    let dir = open_root(root)?;
    let (now, edits) = survey(&dir, source, title)?;
    if now != *plan {
        return Err(ConvertError::Changed);
    }
    if !now.problems.is_empty() {
        return Err(ConvertError::Problems);
    }
    for step in &now.steps {
        let folder = match step {
            ConvertStep::QuoteFrontMatter { path, .. } | ConvertStep::RenameBookFile { path } => {
                path.parent().unwrap_or(Path::new(""))
            }
            ConvertStep::CreateSeries { .. } | ConvertStep::RenameBooks { .. } => Path::new(""),
        };
        let refused = |reason, left| ConvertError::NotWritable {
            path: folder.to_owned(),
            reason,
            left,
        };
        let open = dir
            .folder_below(folder)
            .map_err(|e| refused(refusal(&e), None))?;
        // Without that right a chapter would be written in place, where a failure midway
        // cuts the text short.
        check_writable(&open, "umwandeln").map_err(|e| match e {
            NotWritable::Create(e) => refused(e.to_string(), None),
            NotWritable::Remove { error, left } => refused(error.to_string(), Some(left)),
        })?;
    }
    let mut edits = edits.iter();
    let mut done = Vec::new();
    for step in now.steps {
        before(&step);
        if let Err(reason) = run(&dir, source, &step, &mut edits) {
            return Err(ConvertError::Stopped {
                done,
                failed: step,
                reason,
            });
        }
        done.push(step);
    }
    Ok(done)
}

/// Makes one step; the edits come in the order of their steps.
fn run<'e>(
    dir: &OpenDir,
    source: &Source,
    step: &ConvertStep,
    edits: &mut impl Iterator<Item = &'e Edit>,
) -> Result<(), String> {
    match step {
        ConvertStep::QuoteFrontMatter { .. } => {
            let edit = edits.next().ok_or("Die Datei gehört nicht zum Plan.")?;
            dir.folder_below(&edit.folder)
                .map_err(|e| refusal(&e))?
                .replace(
                    &edit.file,
                    edit.after.as_bytes(),
                    MAX_MARKDOWN_BYTES,
                    |now| now == edit.before.as_bytes(),
                )
                .map_err(|e| match e {
                    ReplaceError::Changed => {
                        "Die Datei wurde inzwischen von außen geändert.".to_owned()
                    }
                    ReplaceError::Refused(e) => refusal(&e),
                    ReplaceError::Write(e) => format!("{e}."),
                })
        }
        ConvertStep::RenameBookFile { path } => {
            let folder = dir
                .folder_below(path.parent().unwrap_or(Path::new("")))
                .map_err(|e| refusal(&e))?;
            if folder.kind(&source.book_file).ok().flatten() != Some(DirEntryKind::File) {
                return Err("Die Datei wurde inzwischen von außen geändert.".into());
            }
            folder
                .rename_exclusive(&source.book_file, BOOK_FILE)
                .map_err(|e| format!("{e}."))
        }
        ConvertStep::CreateSeries { title } => dir
            .create_file(
                SERIES_FILE,
                format!("titel: {}\n", quoted(title)).as_bytes(),
            )
            .map_err(|e| format!("{e}.")),
        ConvertStep::RenameBooks { from } => {
            // Opening it checks that it is a folder and no link put in place meanwhile.
            dir.folder(from).map_err(|e| refusal(&e))?;
            dir.rename_exclusive(from, BOOKS)
                .map_err(|e| format!("{e}."))
        }
    }
}

fn open_root(root: &Path) -> Result<OpenDir, ConvertError> {
    OpenDir::below(root, Path::new("")).map_err(|e| {
        ConvertError::Folder(match e {
            OpenRefusal::NotPlainFile => NO_FOLDER.into(),
            OpenRefusal::Unreadable(e)
                if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                NO_FOLDER.into()
            }
            other => refusal(&other),
        })
    })
}

fn refusal(refusal: &OpenRefusal) -> String {
    match refusal {
        OpenRefusal::Link => LINK.into(),
        OpenRefusal::NotPlainFile => "Keine gewöhnliche Datei oder kein Ordner.".into(),
        OpenRefusal::SecondName => {
            "Zweiter Name einer Datei (harte Verknüpfung), Writer liest sie nicht.".into()
        }
        OpenRefusal::TooLarge => "Die Datei ist zu groß.".into(),
        OpenRefusal::Unreadable(e) => format!("Nicht lesbar: {e}."),
    }
}

/// Collects the steps and problems of a folder.
struct Survey {
    plan: ConvertPlan,
    edits: Vec<Edit>,
    /// Folders that look like a book.
    books: usize,
}

impl Survey {
    fn problem(&mut self, path: &Path, message: impl Into<String>) {
        self.plan.problems.push(ConvertProblem {
            path: path.to_owned(),
            line: None,
            field: None,
            message: message.into(),
        });
    }

    /// What lies at exactly `name` among `entries`. A name that differs only in case or in
    /// the way its umlauts are stored is a problem: it is another name to Writer, and on
    /// many disks the same file.
    fn named(
        &mut self,
        parent: &Path,
        entries: &[(String, DirEntryKind)],
        name: &str,
    ) -> Option<DirEntryKind> {
        if let Some((_, kind)) = entries.iter().find(|(n, _)| n == name) {
            return Some(*kind);
        }
        if let Some((other, _)) = entries.iter().find(|(n, _)| fold(n) == fold(name)) {
            self.problem(
                &parent.join(other),
                format!("Anders geschrieben als `{name}`, bitte von Hand umbenennen."),
            );
        }
        None
    }

    /// Whether the folder `name` is there; a link or a file at its place is a problem.
    fn has_folder(
        &mut self,
        parent: &Path,
        entries: &[(String, DirEntryKind)],
        name: &str,
    ) -> bool {
        match self.named(parent, entries, name) {
            Some(DirEntryKind::Folder) => true,
            Some(DirEntryKind::Link) => {
                self.problem(&parent.join(name), LINK);
                false
            }
            Some(_) => {
                self.problem(&parent.join(name), "Hier liegt kein Ordner.");
                false
            }
            None => false,
        }
    }

    /// Whether the file `name` is there; a link or a folder at its place is a problem.
    fn has_file(&mut self, parent: &Path, entries: &[(String, DirEntryKind)], name: &str) -> bool {
        match self.named(parent, entries, name) {
            Some(DirEntryKind::File) => true,
            Some(DirEntryKind::Link) => {
                self.problem(&parent.join(name), LINK);
                false
            }
            Some(_) => {
                self.problem(&parent.join(name), "Keine gewöhnliche Datei.");
                false
            }
            None => false,
        }
    }

    /// The open folder at `path` with its names in the order of the series loader.
    fn list(&mut self, parent: &OpenDir, path: &Path, name: &str) -> Option<Listed> {
        let listed = parent
            .folder(name)
            .map_err(|e| refusal(&e))
            .and_then(|dir| {
                let mut entries = dir.entries().map_err(|e| format!("Nicht lesbar: {e}."))?;
                entries.sort_by(|a, b| natural(&a.0, &b.0));
                Ok(Listed { dir, entries })
            });
        listed.map_err(|message| self.problem(path, message)).ok()
    }

    /// The book in the folder `name` of `books`.
    fn book(&mut self, books: &Listed, path: &Path, name: &str, source: &Source) {
        let path = path.join(name);
        let Some(book) = self.list(&books.dir, &path, name) else {
            return;
        };
        let old =
            source.book_file != BOOK_FILE && self.has_file(&path, &book.entries, &source.book_file);
        let new = self.has_file(&path, &book.entries, BOOK_FILE);
        let manuscript = self.has_folder(&path, &book.entries, MANUSCRIPT);
        self.books += usize::from(old || new || manuscript);
        if old && new {
            self.problem(
                &path.join(&source.book_file),
                format!("Daneben liegt schon `{BOOK_FILE}`, eine der beiden Dateien muss weg."),
            );
        } else if old || new {
            let name = if old { &source.book_file } else { BOOK_FILE };
            let file = path.join(name);
            if let Some(text) = self.text(&book.dir, &file, name, MAX_YAML_BYTES as u64) {
                self.errors(&file, read_book(&text).diagnostics);
            }
            if old && is_locked(&book.dir, name) {
                self.problem(&file, LOCKED);
            } else if old {
                self.plan
                    .steps
                    .push(ConvertStep::RenameBookFile { path: file });
            }
        } else if manuscript && !book.entries.iter().any(|(n, _)| is_book_file(n, source)) {
            self.problem(
                &path.join(&source.book_file),
                "Die Datei mit den Angaben des Bandes fehlt.",
            );
        } else if !manuscript {
            self.plan.notes.push(ConvertProblem {
                path: path.clone(),
                line: None,
                field: None,
                message: format!(
                    "Hier liegt weder `{}` noch `{MANUSCRIPT}/`, Writer zeigt den Ordner als Band ohne Angaben.",
                    source.book_file
                ),
            });
        }
        if !manuscript {
            return;
        }
        let path = path.join(MANUSCRIPT);
        let Some(manuscript) = self.list(&book.dir, &path, MANUSCRIPT) else {
            return;
        };
        for (file, kind) in &manuscript.entries {
            if !is_markdown(Path::new(file)) || file.starts_with('.') {
                continue;
            }
            match kind {
                DirEntryKind::Folder => {}
                DirEntryKind::Link => self.problem(&path.join(file), LINK),
                _ => self.chapter(&manuscript.dir, &path, file),
            }
        }
    }

    fn chapter(&mut self, manuscript: &OpenDir, folder: &Path, file: &str) {
        let path = folder.join(file);
        let Some(before) = self.text(manuscript, &path, file, MAX_MARKDOWN_BYTES) else {
            return;
        };
        let errors = |text: &str| {
            let mut found = read_chapter(text).diagnostics;
            found.retain(|d| d.severity == Severity::Error);
            found
        };
        let mut left = errors(&before);
        if left.is_empty() {
            return;
        }
        if let Some((after, fields)) = quote_values(&before) {
            let still = errors(&after);
            if still.is_empty() {
                if is_locked(manuscript, file) {
                    return self.problem(&path, LOCKED);
                }
                self.plan
                    .steps
                    .push(ConvertStep::QuoteFrontMatter { path, fields });
                self.edits.push(Edit {
                    folder: folder.to_owned(),
                    file: file.to_owned(),
                    before,
                    after,
                });
                return;
            }
            // Quotes heal a part: what is left is what the author has to change.
            left = still;
        }
        self.errors(&path, left);
    }

    /// The text of the file `name` of `folder`; `path` is its place for a problem.
    fn text(&mut self, folder: &OpenDir, path: &Path, name: &str, limit: u64) -> Option<String> {
        match folder.read(name, limit).map(String::from_utf8) {
            Ok(Ok(text)) => return Some(text),
            Ok(Err(_)) => self.problem(path, "Die Datei ist kein gültiges UTF-8."),
            Err(OpenRefusal::TooLarge) => {
                self.problem(
                    path,
                    format!(
                        "Die Datei ist größer als {}, Writer liest sie nicht.",
                        size(limit)
                    ),
                );
            }
            Err(e) => self.problem(path, refusal(&e)),
        }
        None
    }

    /// The errors among `found` as problems the author has to solve.
    fn errors(&mut self, path: &Path, found: Vec<Diagnostic>) {
        for d in found {
            if d.severity == Severity::Error {
                self.plan.problems.push(ConvertProblem {
                    path: path.to_owned(),
                    line: Some(d.line),
                    field: d.field,
                    message: format!("{} Bitte von Hand ändern.", d.message),
                });
            }
        }
    }
}

/// Whether `name` stands for a book file in some case; what is wrong with it is a problem
/// already.
fn is_book_file(name: &str, source: &Source) -> bool {
    [source.book_file.as_str(), BOOK_FILE]
        .iter()
        .any(|file| fold(file) == fold(name))
}

/// Whether the file `name` of `folder` can be opened for writing. Asked before anything is
/// changed, because other steps are made by the time it is written; nothing is written
/// here, so going by path does no harm.
fn is_locked(folder: &OpenDir, name: &str) -> bool {
    OpenOptions::new()
        .write(true)
        .open(folder.path().join(name))
        .is_err()
}

struct Listed {
    dir: OpenDir,
    entries: Vec<(String, DirEntryKind)>,
}

fn survey(
    dir: &OpenDir,
    source: &Source,
    title: Option<&str>,
) -> Result<(ConvertPlan, Vec<Edit>), ConvertError> {
    let entries = dir
        .entries()
        .map_err(|e| ConvertError::Folder(format!("Nicht lesbar: {e}.")))?;
    let mut s = Survey {
        plan: ConvertPlan::default(),
        edits: Vec::new(),
        books: 0,
    };
    let here = Path::new("");
    if source.books.starts_with('.') {
        s.problem(
            Path::new(&source.books),
            "Ein versteckter Ordner enthält keine Bände.",
        );
        return Ok((s.plan, s.edits));
    }
    let renames = source.books != BOOKS;
    let old = renames && s.has_folder(here, &entries, &source.books);
    let new = s.has_folder(here, &entries, BOOKS);
    let series = s.has_file(here, &entries, SERIES_FILE);
    if series
        && let Some(text) = s.text(
            dir,
            Path::new(SERIES_FILE),
            SERIES_FILE,
            MAX_YAML_BYTES as u64,
        )
    {
        s.errors(Path::new(SERIES_FILE), read_series(&text).diagnostics);
    }
    if old && new {
        s.problem(
            Path::new(&source.books),
            format!("Daneben liegt schon der Ordner `{BOOKS}/`, einer der beiden muss weg."),
        );
        return Ok((s.plan, s.edits));
    }
    if old || new {
        let name = if old { source.books.as_str() } else { BOOKS };
        let path = Path::new(name);
        if let Some(books) = s.list(dir, path, name) {
            for (book, kind) in &books.entries {
                if book.starts_with('.') {
                    continue;
                }
                match kind {
                    DirEntryKind::Folder => s.book(&books, path, book, source),
                    DirEntryKind::Link => s.problem(&path.join(book), LINK),
                    _ => {}
                }
            }
            if old && s.books == 0 && s.plan.problems.is_empty() {
                s.problem(
                    path,
                    format!(
                        "In keinem Unterordner liegt `{}` oder `{MANUSCRIPT}/`, hier liegen keine Bände.",
                        source.book_file
                    ),
                );
            }
        }
    } else if s.plan.problems.is_empty() {
        s.problem(
            Path::new(&source.books),
            format!("Weder dieser Ordner noch `{BOOKS}/` ist da, hier liegen keine Bände."),
        );
    }
    // Chapters come before book files: a stable order of the kinds of steps.
    s.plan
        .steps
        .sort_by_key(|step| !matches!(step, ConvertStep::QuoteFrontMatter { .. }));
    // Anything else at the name is a problem already.
    if !series && !entries.iter().any(|(n, _)| fold(n) == SERIES_FILE) {
        match title.map(str::trim).filter(|t| !t.is_empty()) {
            Some(title) => s.plan.steps.push(ConvertStep::CreateSeries {
                title: title.to_owned(),
            }),
            None => s.problem(
                Path::new(SERIES_FILE),
                "Die Datei fehlt. Writer legt sie an, dafür fehlt der Titel der Reihe (`--titel`).",
            ),
        }
    }
    if old {
        s.plan.steps.push(ConvertStep::RenameBooks {
            from: source.books.clone(),
        });
    }
    Ok((s.plan, s.edits))
}

/// `text` with quotes around the values of its front matter that are no plain YAML text,
/// and the fields changed. `None` if there is no such value or the result does not read
/// back as the same fields.
fn quote_values(text: &str) -> Option<(String, Vec<String>)> {
    let span = yaml::fields_span(text)?;
    let front: Vec<&str> = lines(&text[span.clone()]).collect();
    // A text that begins with a rule `---` reads as front matter too, for example a
    // dialogue `Merle: Komm: jetzt.`: without a field of a chapter it stays as it is.
    let known = |line: &&str| {
        chapter::FIELDS
            .iter()
            .any(|key| after_key(line, key).is_some())
    };
    if !front.iter().any(known) {
        return None;
    }
    let mut changed = String::with_capacity(text.len() + 32);
    changed.push_str(&text[..span.start]);
    let mut fields = Vec::new();
    for (i, line) in front.iter().enumerate() {
        let continued = front
            .get(i + 1)
            .is_some_and(|next| next.starts_with([' ', '\t']) && !next.trim().is_empty());
        match unreadable_value(line).filter(|_| !continued) {
            Some((key, value)) => {
                // `value` is a part of `line`: its place is where it starts in there.
                let start = value.as_ptr() as usize - line.as_ptr() as usize;
                changed.push_str(&line[..start]);
                changed.push_str(&quoted(value));
                changed.push_str(&line[start + value.len()..]);
                // The opening line is line 1.
                fields.push((i + 2, key.to_owned(), value.to_owned()));
            }
            None => changed.push_str(line),
        }
    }
    if fields.is_empty() {
        return None;
    }
    let end = changed.len();
    changed.push_str(&text[span.end..]);
    // The front matter must end where it did, so that the text of the chapter stays.
    if yaml::fields_span(&changed)? != (span.start..end) {
        return None;
    }
    if let Some((front, offset)) = yaml::front_matter(&changed)
        && let Ok((map, ..)) = yaml::document(&front, offset)
    {
        let same = fields.iter().all(|(line, key, value)| {
            map.entries.iter().any(|(k, node)| {
                k.line == *line
                    && k.name == *key
                    && matches!(&node.value, Value::Text(t) if t == value)
            })
        });
        if !same {
            return None;
        }
    }
    Some((changed, fields.into_iter().map(|(_, key, _)| key).collect()))
}

/// Key and value of a line `key: value` of the top level whose plain value cannot be read
/// as YAML: it holds a colon with a blank, ends in a colon or starts with a character
/// YAML keeps for itself.
///
/// Two lines are left to the author. With ` #` behind such a value nobody knows whether a
/// comment starts there or the value goes on. And a key with a blank in it may be the
/// start of a sentence: a text that begins with a rule `---` reads as front matter.
fn unreadable_value(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_end();
    if line.starts_with([
        ' ', '\t', '#', '-', '"', '\'', '[', '{', '?', '&', '*', '!', '|', '>', '%', '@', '`',
    ]) {
        return None;
    }
    let colon = [": ", ":\t"].iter().filter_map(|c| line.find(c)).min()?;
    let key = &line[..colon];
    let (value, comment) = split_comment(&line[colon + 1..]);
    if value.is_empty()
        || !comment.is_empty()
        || key.contains([' ', '\t'])
        || value.starts_with(['"', '\'', '[', '{', '|', '>', '&', '*', '!', '#'])
    {
        return None;
    }
    let broken = value.contains(": ")
        || value.contains(":\t")
        || value.ends_with(':')
        || value.starts_with(['%', '@', '`']);
    broken.then_some((key, value))
}
