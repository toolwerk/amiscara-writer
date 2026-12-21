//! Reordering the chapters of a book and the scenes of a chapter.
//!
//! Chapters stand in the order of their file names. Putting them in another order hands
//! the numbers at the start of the names on in the new order and leaves the rest of every
//! name alone (`03-abschied.md` becomes `02-abschied.md`). The whole numbers in the field
//! `kapitel` of the front matter are handed on the same way; other values (`Prolog`,
//! `9.5`) and chapters without the field stay. Sources in the almanac that name a chapter
//! by such a number get its new one (module `sources`). A chapter can also go into another
//! book (module `across`). Moving a scene makes the texts of the
//! scenes change places in the chapter file; its head, the breaks and the workshop stay.
//! Both ways are their own reverse: the old order gives back the old names, numbers and
//! text byte by byte (but for mixed line endings, see below).
//!
//! Nothing is written before the whole change is planned and checked. The folder
//! `manuskript` is opened once without following a link ([`writer_core::OpenDir`]), and
//! every read, save and rename after that names its file relative to that open folder:
//! another program that swaps a folder or a file for a link, a pipe or a very large file
//! meanwhile cannot lead Writer elsewhere or make it wait. A file changed from outside is
//! never overwritten, no link is followed, and no file is replaced by a rename (where the
//! file system cannot rename exclusively, e.g. SMB or exFAT, the name is checked right
//! before, see [`writer_core::OpenDir::rename_exclusive`]). A folder in which no files can be
//! created is refused before anything is written, so every save replaces its file whole.
//! If a step fails, the steps before it are taken back. If the machine stops in
//! the middle, every file lies under its old name, its new name or, for names that swap,
//! under a name ending in `.umordnen.md`, with its whole text. As with every save of a
//! `Document`, a file that mixes line endings gets the most frequent one in every line.

use std::fmt;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use writer_core::{DirEntryKind, Document, DocumentError, OpenDir, OpenRefusal};

use crate::chapter::read_chapter;
use crate::folder::{BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, NotWritable, check_writable, natural};
use crate::goal::{after_key, split_comment};
use crate::scene::{read_scenes, scene_bodies};
use crate::stats::manuscript_words;
use crate::yaml;

mod across;
mod sources;
mod transfer;

pub use across::{
    ChapterMove, MoveUndone, NumberChange, move_chapter, move_chapter_with, undo_move_chapter,
    undo_move_chapter_with,
};
pub use sources::KeptSource;
use sources::{BookNumbers, plan_sources};
pub use transfer::{
    SceneAt, TextStep, move_scene_out, move_scene_to, move_scene_to_with, take_back_texts,
};

/// Key of the chapter number in the front matter.
const NUMBER_KEY: &str = "kapitel";
/// What the name of a file ends in while it waits for a name another file still has.
const WAITING: &str = "umordnen";
/// Names tried for a waiting file before giving up.
const MAX_WAITING: u32 = 100;

/// Why nothing was reordered. Unless it is [`ReorderError::Partial`], every file is as
/// before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReorderError {
    /// The order names other chapters than the book has, or the scene does not exist, or
    /// the text is not the one expected.
    Changed,
    /// The file has to change its number, but its name starts with none.
    NoNumber(String),
    /// The numbers of the names do not give the wanted order.
    Ambiguous,
    /// Something else lies at the name a chapter would get.
    Taken(String),
    /// The field `kapitel` of the file is written in a way Writer does not change.
    Number(String),
    /// The scenes of the chapter would not stay the same when moved, or a footnote would
    /// point elsewhere.
    Scenes,
    /// The scene is the only one of its chapter and cannot leave it.
    LastScene,
    /// The other chapter has no scene yet, but a line with the information of one, which
    /// would then count for the moved scene.
    PlannedScene,
    /// The footnote with this name belongs to the scene and to other text of the chapter.
    Footnote(String),
    /// A link lies on the way to the file; the name says where.
    Link(String),
    /// The book or its folder `manuskript` is missing, or a name is no plain name.
    NoBook,
    /// The file was changed from outside meanwhile.
    ChangedOnDisk(String),
    /// The entry of the almanac at this path was changed from outside meanwhile; the next
    /// try reads it anew.
    EntryChanged(String),
    Read(String),
    Write(String),
    /// A step failed and the steps before it could not all be taken back; `files` names
    /// what to look at.
    Partial {
        reason: String,
        files: Vec<String>,
    },
}

impl fmt::Display for ReorderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed => f.write_str(
                "Die Gliederung hat sich inzwischen geändert, Writer hat nichts umgeordnet. Bitte noch einmal versuchen.",
            ),
            Self::NoNumber(file) => write!(
                f,
                "„{file}“ hat keine Nummer am Anfang des Dateinamens, Writer kann das Kapitel so nicht einordnen. Nichts wurde geändert."
            ),
            Self::Ambiguous => f.write_str(
                "Die Nummern der Dateinamen ergeben die gewünschte Reihenfolge nicht, etwa weil zwei Kapitel dieselbe Nummer tragen. Nichts wurde geändert.",
            ),
            Self::Taken(name) => write!(
                f,
                "Der Name „{name}“ ist im Ordner „manuskript“ schon vergeben. Nichts wurde geändert."
            ),
            Self::Number(file) => write!(
                f,
                "Das Feld `kapitel` in „{file}“ ist so geschrieben, dass Writer es nicht ändert. Nichts wurde geändert."
            ),
            Self::Scenes => f.write_str(
                "Die Szenen lassen sich so nicht umstellen, ohne dass sich der Text ändert. Eine Szene, die mit einer Überschrift, einem Zitat, einer Liste oder einem gewöhnlichen Kommentar beginnt, kann nicht die erste eines Kapitels werden, vor einem Kommentar unter dem Motto muss eine Leerzeile stehen, und eine Fußnote muss danach auf denselben Text zeigen wie vorher. Nichts wurde geändert.",
            ),
            Self::PlannedScene => f.write_str(
                "Im anderen Kapitel steht noch keine Szene, aber schon eine Zeile mit Angaben (`<!-- ... -->`), die dann für die verschobene Szene gälte. Bitte die Zeile dort zuerst löschen. Nichts wurde geändert.",
            ),
            Self::LastScene => f.write_str(
                "Die einzige Szene eines Kapitels lässt sich nicht in ein anderes verschieben, sonst bliebe ein Kapitel ohne Szene. Nichts wurde geändert.",
            ),
            Self::Footnote(label) => write!(
                f,
                "Die Fußnote „[^{label}]“ gehört zu dieser Szene und zu anderem Text des Kapitels, sie kann nicht mitwandern. Nichts wurde geändert."
            ),
            Self::Link(name) => write!(
                f,
                "„{name}“ ist eine Verknüpfung, Writer ändert dort nichts."
            ),
            Self::NoBook => {
                f.write_str("Der Band oder sein Ordner „manuskript“ ist nicht da.")
            }
            Self::ChangedOnDisk(file) | Self::EntryChanged(file) => write!(
                f,
                "„{file}“ wurde inzwischen von außen geändert, Writer hat nichts umgeordnet. Bitte noch einmal versuchen."
            ),
            Self::Read(reason) => write!(f, "Nichts wurde umgeordnet: {reason}"),
            Self::Write(reason) => write!(f, "Nichts wurde umgeordnet: {reason}"),
            Self::Partial { reason, files } => write!(
                f,
                "Das Umordnen ist abgebrochen ({reason}) und ließ sich nicht ganz zurücknehmen. Kein Text ist verloren, bitte diese Dateien prüfen: {}.",
                files.join(", ")
            ),
        }
    }
}

impl std::error::Error for ReorderError {}

/// The digits at the start of a file name and what follows them; `None` without digits.
fn numbered(name: &str) -> Option<(&str, &str)> {
    let end = name
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(name.len());
    (end > 0).then(|| name.split_at(end))
}

/// The names the chapters `current` (in their order) get when they are to stand in
/// `order`: at every place the number of the name that stood there, with the rest of the
/// name that stands there now. Returns the pairs of old and new name that differ.
///
/// # Errors
///
/// [`ReorderError::Changed`] if `order` is no other order of exactly `current`,
/// [`ReorderError::NoNumber`] if a name that has to change starts with no number,
/// [`ReorderError::Ambiguous`] if the new names would not stand in `order`.
pub fn plan_names(
    current: &[String],
    order: &[String],
) -> Result<Vec<(String, String)>, ReorderError> {
    let mut a: Vec<&String> = current.iter().collect();
    let mut b: Vec<&String> = order.iter().collect();
    a.sort();
    b.sort();
    if a != b || a.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(ReorderError::Changed);
    }
    let names = names_at_places(current, order)?;
    check_order(&names)?;
    Ok(order
        .iter()
        .zip(names)
        .filter(|(old, new)| *old != new)
        .map(|(old, new)| (old.clone(), new))
        .collect())
}

/// The names of the chapters `order` when they stand at the places of the names `places`:
/// the number of the place with the rest of the name.
fn names_at_places(places: &[String], order: &[String]) -> Result<Vec<String>, ReorderError> {
    let mut names = Vec::with_capacity(order.len());
    for (place, moved) in places.iter().zip(order) {
        if place == moved {
            names.push(moved.clone());
            continue;
        }
        let (number, _) = numbered(place).ok_or_else(|| ReorderError::NoNumber(place.clone()))?;
        let (_, rest) = numbered(moved).ok_or_else(|| ReorderError::NoNumber(moved.clone()))?;
        names.push(format!("{number}{rest}"));
    }
    Ok(names)
}

/// Checks that chapters named `names` stand in this order.
fn check_order(names: &[String]) -> Result<(), ReorderError> {
    // Also where the file system ignores case, no two chapters may share a name.
    let mut folded: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    folded.sort();
    let distinct = folded.windows(2).all(|pair| pair[0] != pair[1]);
    let in_order = names
        .windows(2)
        .all(|pair| natural(&pair[0], &pair[1]).is_lt());
    if distinct && in_order {
        Ok(())
    } else {
        Err(ReorderError::Ambiguous)
    }
}

/// The number after `digits`, at least as wide.
fn next_number(digits: &str) -> String {
    let kept = digits.trim_end_matches('9');
    let zeros = "0".repeat(digits.len() - kept.len());
    match kept.as_bytes().last() {
        Some(last) => format!("{}{}{zeros}", &kept[..kept.len() - 1], char::from(last + 1)),
        None => format!("1{zeros}"),
    }
}

fn is_whole_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

/// The values of `kapitel` after reordering. `numbers` are the values of the chapters in
/// their old order, `order` says for every new place which old place stands there now.
/// The whole numbers keep their sequence and go to the chapters that had a whole number,
/// in the new order; every other value stays with its chapter. Returns the values in the
/// new order.
#[must_use]
pub fn renumber(numbers: &[Option<String>], order: &[usize]) -> Vec<Option<String>> {
    let mut whole = numbers
        .iter()
        .flatten()
        .filter(|value| is_whole_number(value));
    order
        .iter()
        .map(|&old| match numbers.get(old).cloned().flatten() {
            Some(value) if is_whole_number(&value) => whole.next().cloned().or(Some(value)),
            other => other,
        })
        .collect()
}

/// Sets the whole number in `kapitel` in the front matter of `text` to `value`, changing
/// only its digits; quotes, blanks and a comment behind it stay. `None` if the field is
/// missing, stands twice, runs over several lines, holds no whole number or the chapter
/// would not read as before but for the number.
#[must_use]
pub fn set_chapter_number(text: &str, value: &str) -> Option<String> {
    let (front, offset) = yaml::front_matter(text)?;
    let before = read_chapter(text);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let end = (offset + front.split_inclusive('\n').count()).min(lines.len());
    let mut found = (offset..end).filter_map(|i| Some((i, after_key(lines[i], NUMBER_KEY)?)));
    let (index, rest) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let (written, _) = split_comment(rest);
    let continued = lines
        .get(index + 1)
        .is_some_and(|next| next.starts_with([' ', '\t']) && !next.trim().is_empty());
    // Only a whole number, plain or in quotes, is replaced, and only its digits: blanks,
    // quotes and a comment stay, so the way back gives the same bytes.
    let digits = [
        written.strip_prefix('"').and_then(|w| w.strip_suffix('"')),
        written
            .strip_prefix('\'')
            .and_then(|w| w.strip_suffix('\'')),
    ]
    .into_iter()
    .flatten()
    .next()
    .unwrap_or(written);
    if continued || !is_whole_number(digits) {
        return None;
    }
    // `digits` is a part of `text`: its place is where it starts in there.
    let start = digits.as_ptr() as usize - text.as_ptr() as usize;
    let mut out = String::with_capacity(text.len() + value.len());
    out.push_str(&text[..start]);
    out.push_str(value);
    out.push_str(&text[start + digits.len()..]);

    let after = read_chapter(&out);
    let mut wanted = before.value.clone()?;
    wanted.number = Some(value.to_owned());
    let messages = |read: &crate::Read<crate::Chapter>| -> Vec<_> {
        read.diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone(), d.message.clone()))
            .collect()
    };
    (after.value.as_ref() == Some(&wanted) && messages(&before) == messages(&after)).then_some(out)
}

/// Moves scene `from` of the chapter `text` to place `to` (both from 1, `to` counted in
/// the new order): the texts of the scenes change places, everything between them stays.
/// With `from == to` the text comes back unchanged.
///
/// # Errors
///
/// [`ReorderError::Changed`] if the chapter has no such scene, [`ReorderError::Scenes`]
/// if the result would not have the same scenes in the new order.
pub fn move_scene_in(text: &str, from: u32, to: u32) -> Result<String, ReorderError> {
    let bodies = scene_bodies(text);
    let place = |number: u32| {
        usize::try_from(number)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&i| i < bodies.len())
            .ok_or(ReorderError::Changed)
    };
    let (from, to) = (place(from)?, place(to)?);
    if from == to {
        return Ok(text.to_owned());
    }
    let mut order: Vec<usize> = (0..bodies.len()).collect();
    let moved = order.remove(from);
    order.insert(to, moved);

    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (slot, &scene) in bodies.iter().zip(&order) {
        out.push_str(&text[copied..slot.start]);
        out.push_str(&text[bodies[scene].clone()]);
        copied = slot.end;
    }
    out.push_str(&text[copied..]);

    // Read again, the result must have the same scenes in the new order. That fails for
    // example if a scene that starts with a heading comes first: its heading would join
    // the head of the chapter, and the way back would no longer give the old text.
    let texts = |text: &str| -> Vec<String> {
        scene_bodies(text)
            .into_iter()
            .map(|body| text[body].to_owned())
            .collect()
    };
    let before = texts(text);
    let wanted: Vec<&String> = order.iter().map(|&scene| &before[scene]).collect();
    let after = texts(&out);
    let same = after.iter().collect::<Vec<_>>() == wanted
        && manuscript_words(&out) == manuscript_words(text)
        && read_chapter(&out) == read_chapter(text);
    if same {
        Ok(out)
    } else {
        Err(ReorderError::Scenes)
    }
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
}

/// The folder `manuskript` of the book, opened without following a link on the way to it
/// below `root`.
fn manuscript_folder(root: &Path, book_folder: &str) -> Result<OpenDir, ReorderError> {
    if !is_plain_name(book_folder) {
        return Err(ReorderError::NoBook);
    }
    below(root, &[BOOKS, book_folder, MANUSCRIPT])
}

/// The folder at `parts` below `root`, opened without following a link on the way.
fn below(root: &Path, parts: &[&str]) -> Result<OpenDir, ReorderError> {
    let mut dir = OpenDir::below(root, Path::new("")).map_err(|_| ReorderError::NoBook)?;
    for &part in parts {
        dir = dir.folder(part).map_err(|refusal| match refusal {
            OpenRefusal::Link => ReorderError::Link(part.to_owned()),
            _ => ReorderError::NoBook,
        })?;
    }
    Ok(dir)
}

/// What lies at `name` in `manuscript`; `None` for nothing or what cannot be asked.
fn kind(manuscript: &OpenDir, name: &str) -> Option<DirEntryKind> {
    manuscript.kind(name).ok().flatten()
}

/// Whether a file named `name` is a chapter for the loader.
fn is_chapter_name(name: &str) -> bool {
    let markdown = name
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("md"));
    markdown && !name.starts_with('.')
}

/// The names of the chapters in `manuscript` the way the loader lists them: no names with
/// a dot at the start, no links, no folders, extension `md` in any case, in the order of
/// [`natural`].
fn chapter_names(manuscript: &OpenDir) -> Result<Vec<String>, ReorderError> {
    let mut names: Vec<String> = manuscript
        .entries()
        .map_err(|e| {
            ReorderError::Read(format!("Der Ordner „manuskript“ ist nicht lesbar ({e})."))
        })?
        .into_iter()
        .filter(|(_, kind)| !matches!(kind, DirEntryKind::Link | DirEntryKind::Folder))
        .map(|(name, _)| name)
        .filter(|name| is_chapter_name(name))
        .collect();
    names.sort_by(|a, b| natural(a, b));
    Ok(names)
}

/// Opens the chapter `name` in `manuscript`, see [`open_file`].
fn open_chapter(manuscript: &OpenDir, name: &str) -> Result<Document, ReorderError> {
    open_file(manuscript, name, name)
}

/// Opens the file `name` in `dir` if it is a plain file of at most
/// [`MAX_MARKDOWN_BYTES`]; never through a link, and a pipe does not block. Messages call
/// it `label`.
fn open_file(dir: &OpenDir, name: &str, label: &str) -> Result<Document, ReorderError> {
    let bytes = dir
        .read(name, MAX_MARKDOWN_BYTES)
        .map_err(|refusal| match refusal {
            OpenRefusal::Link => ReorderError::Link(label.to_owned()),
            OpenRefusal::NotPlainFile => {
                ReorderError::Read(format!("„{label}“ ist keine gewöhnliche Datei."))
            }
            OpenRefusal::SecondName => ReorderError::Read(format!(
                "„{label}“ hat einen zweiten Namen (harte Verknüpfung), Writer liest die Datei nicht."
            )),
            OpenRefusal::TooLarge => ReorderError::Read(format!(
                "„{label}“ ist größer als {} MB.",
                MAX_MARKDOWN_BYTES / 1024 / 1024
            )),
            OpenRefusal::Unreadable(e) => {
                ReorderError::Read(format!("„{label}“ ist nicht zu lesen ({e})."))
            }
        })?;
    Document::from_bytes(dir.path().join(name), &bytes)
        .map_err(|e| ReorderError::Read(format!("„{label}“: {e}")))
}

/// Saves `text` to the chapter `name`, see [`save_file`].
fn save_chapter(
    manuscript: &OpenDir,
    name: &str,
    document: &Document,
    text: &str,
) -> Result<(), ReorderError> {
    save_file(manuscript, name, name, document, text)
}

/// Saves `text` to the file `name` in `dir`, never over a change from outside or through a
/// link put in place since it was opened. Messages call the file `label`.
fn save_file(
    dir: &OpenDir,
    name: &str,
    label: &str,
    document: &Document,
    text: &str,
) -> Result<(), ReorderError> {
    // Only for the message: the save itself follows no link.
    if kind(dir, name) == Some(DirEntryKind::Link) {
        return Err(ReorderError::Link(label.to_owned()));
    }
    document.save_in_dir(dir, name, text).map_err(|e| match e {
        DocumentError::ChangedOnDisk | DocumentError::Read(_) => {
            ReorderError::ChangedOnDisk(label.to_owned())
        }
        other => ReorderError::Write(format!("„{label}“: {other}")),
    })
}

/// Checks that files can be created and removed in `dir`. Nothing of the series is changed.
fn check_folder_writable(dir: &OpenDir) -> Result<(), ReorderError> {
    let folder = dir
        .path()
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    check_writable(dir, WAITING).map_err(|e| {
        ReorderError::Write(match e {
            NotWritable::Create(e) => {
                format!("Im Ordner „{folder}“ lassen sich keine Dateien anlegen ({e}).")
            }
            NotWritable::Remove { error, left } => format!(
                "Im Ordner „{folder}“ lassen sich keine Dateien entfernen ({error}). Dort liegt jetzt die leere Datei „{left}“, sie kann gelöscht werden."
            ),
        })
    })
}

/// Where [`reorder_chapters_with`] and [`move_scene_with`] stand when they call back, for
/// tests that change the folder in between.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The chapters are listed, none is read yet.
    Listed,
    /// Everything is planned and read, nothing written yet.
    Planned,
    /// The numbers are saved, nothing renamed yet (when reordering chapters), or the
    /// chapter the scene comes to is saved, the one it leaves not yet (when moving a scene
    /// into another chapter).
    Saved,
}

/// A file whose text changes: open in its folder, its text before and after.
struct FileChange {
    dir: Rc<OpenDir>,
    name: String,
    /// What messages call it: the name of a chapter, the path of an entry.
    label: String,
    /// Whether it is an entry of the almanac.
    entry: bool,
    document: Document,
    before: String,
    after: String,
}

impl FileChange {
    fn save(&self, text: &str) -> Result<(), ReorderError> {
        save_file(&self.dir, &self.name, &self.label, &self.document, text).map_err(|e| match e {
            ReorderError::ChangedOnDisk(label) if self.entry => ReorderError::EntryChanged(label),
            other => other,
        })
    }

    /// Saves the text after. Returns when the file last changed before and since, `None`
    /// if the system does not say or another program wrote into it right after.
    fn save_after(&self) -> Result<Option<(SystemTime, SystemTime)>, ReorderError> {
        self.save_after_with(|| {})
    }

    /// [`FileChange::save_after`], calling `saved` right after the save; for tests.
    fn save_after_with(
        &self,
        saved: impl FnOnce(),
    ) -> Result<Option<(SystemTime, SystemTime)>, ReorderError> {
        let modified = || self.dir.info(&self.name).ok()??.modified;
        // The save refuses a file changed since it was read, so this is the time of the
        // text before.
        let before = modified();
        self.save(&self.after)?;
        saved();
        let after = modified();
        // Read after the time was taken: with the text of this save the time is its own.
        let own = open_file(&self.dir, &self.name, &self.label)
            .is_ok_and(|now| now.text() == self.document.text());
        Ok(before.zip(after).filter(|_| own))
    }
}

/// A chapter file that was written anew only for its number in `kapitel`, and when it last
/// changed before and since. The file has the new time, so a synchronization by time takes
/// the new number over; what shows when a chapter was worked on needs the one before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renumbered {
    /// The folder of the book and the file name, both since the change.
    pub book: String,
    pub file: String,
    pub before: SystemTime,
    pub after: SystemTime,
}

/// The name of the file `name` after `renames`.
fn new_name<'a>(renames: &'a [(String, String)], name: &'a str) -> &'a str {
    renames
        .iter()
        .find(|(old, _)| old == name)
        .map_or(name, |(_, new)| new)
}

/// The chapters in `saved`, of one or both books, with their times; `place` gives the
/// folder of the book and the file name a chapter has since.
fn renumbered_times(
    saved: &[(&FileChange, Option<(SystemTime, SystemTime)>)],
    place: impl Fn(&FileChange) -> (String, String),
) -> Vec<Renumbered> {
    saved
        .iter()
        .filter(|(change, _)| !change.entry)
        .filter_map(|(change, times)| {
            let (before, after) = (*times)?;
            let (book, file) = place(change);
            Some(Renumbered {
                book,
                file,
                before,
                after,
            })
        })
        .collect()
}

/// What [`reorder_chapters`] changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reordered {
    /// The files renamed, as old and new name.
    pub renames: Vec<(String, String)>,
    /// The names of the entries of the almanac whose sources got new numbers.
    pub sources_changed: Vec<String>,
    /// The sources that no longer name their chapter, as Writer could not change them.
    pub sources_kept: Vec<KeptSource>,
    /// The chapters written anew for their number.
    pub renumbered: Vec<Renumbered>,
}

/// Puts the chapters of the book `book_folder` of the series at `root` into `order` (the
/// file names of all its chapters). The sources in the almanac that name a chapter by a
/// number it loses follow, or are in [`Reordered::sources_kept`]. If `order` is the order
/// they stand in, nothing is written and the result is empty.
///
/// # Errors
///
/// See [`ReorderError`]. Only [`ReorderError::Partial`] leaves anything changed.
pub fn reorder_chapters(
    root: &Path,
    book_folder: &str,
    order: &[String],
) -> Result<Reordered, ReorderError> {
    reorder_chapters_with(root, book_folder, order, &[], &mut |_| {})
}

/// Takes a [`reorder_chapters`] back: as that, with the order from before in the names
/// the chapters have now. `kept` are the [`Reordered::sources_kept`] of the change taken
/// back; they stay as they are.
///
/// # Errors
///
/// As [`reorder_chapters`].
pub fn reorder_chapters_back(
    root: &Path,
    book_folder: &str,
    order: &[String],
    kept: &[KeptSource],
) -> Result<Reordered, ReorderError> {
    reorder_chapters_with(root, book_folder, order, kept, &mut |_| {})
}

/// [`reorder_chapters_back`], calling `between` at every [`Stage`]; for tests.
///
/// # Errors
///
/// As [`reorder_chapters`].
#[doc(hidden)]
pub fn reorder_chapters_with(
    root: &Path,
    book_folder: &str,
    order: &[String],
    kept: &[KeptSource],
    between: &mut dyn FnMut(Stage),
) -> Result<Reordered, ReorderError> {
    let manuscript = Rc::new(manuscript_folder(root, book_folder)?);
    let current = chapter_names(&manuscript)?;
    between(Stage::Listed);
    let renames = plan_names(&current, order)?;
    if current == order {
        return Ok(Reordered::default());
    }
    check_new_names(&manuscript, &renames, None, None)?;

    let (mut documents, numbers) = read_numbers(&manuscript, &current);
    let places: Vec<usize> = order
        .iter()
        .filter_map(|name| current.iter().position(|c| c == name))
        .collect();
    let wanted = renumber(&numbers, &places);
    let mut chapters = Vec::new();
    for (&old, value) in places.iter().zip(&wanted) {
        let Some(value) = value else { continue };
        if numbers[old].as_deref() == Some(value.as_str()) {
            continue;
        }
        let name = &current[old];
        let Some(document) = documents[old].take() else {
            continue;
        };
        chapters.push(renumbered(
            &manuscript,
            name,
            name.clone(),
            document,
            value,
        )?);
    }

    let numbers = BookNumbers {
        folder: book_folder,
        before: numbers
            .iter()
            .map(Option::as_deref)
            .zip(current.iter().map(String::as_str))
            .collect(),
        after: wanted
            .iter()
            .map(Option::as_deref)
            .zip(places.iter().map(|&old| current[old].as_str()))
            .collect(),
    };
    let sources = plan_sources(root, &[numbers], kept)?;

    between(Stage::Planned);
    check_change_folders(&[&manuscript], &sources.changes)?;
    // The entries first: each has its new text whole or its old one at any moment.
    let mut saved: Vec<&FileChange> = Vec::new();
    let mut times = Vec::new();
    for change in sources.changes.iter().chain(&chapters) {
        match change.save_after() {
            Ok(changed) => times.push((change, changed)),
            Err(e) => return Err(take_back(&manuscript, e, &saved, &[])),
        }
        saved.push(change);
    }
    between(Stage::Saved);
    let mut done: Vec<(String, String)> = Vec::new();
    if let Err(e) = rename_all(&manuscript, &renames, &mut done) {
        return Err(take_back(&manuscript, e, &saved, &done));
    }
    let renumbered = renumbered_times(&times, |change| {
        let file = new_name(&renames, &change.name);
        (book_folder.to_owned(), file.to_owned())
    });
    Ok(Reordered {
        renames,
        sources_changed: sources.changed,
        sources_kept: sources.kept,
        renumbered,
    })
}

/// Checks that every file of `renames` lies in `manuscript` and that nothing lies at a new
/// name but a file that moves away: one of `renames` or `leaving`. `coming` is the name of
/// a file from elsewhere.
fn check_new_names(
    manuscript: &OpenDir,
    renames: &[(String, String)],
    leaving: Option<&str>,
    coming: Option<&str>,
) -> Result<(), ReorderError> {
    let leaves = |name: &str| {
        renames
            .iter()
            .map(|(old, _)| old.as_str())
            .chain(leaving)
            .any(|old| old.to_lowercase() == name.to_lowercase())
    };
    for old in renames.iter().map(|(old, _)| old.as_str()).chain(leaving) {
        match kind(manuscript, old) {
            Some(DirEntryKind::Link) => return Err(ReorderError::Link(old.to_owned())),
            Some(DirEntryKind::File) => {}
            _ => return Err(ReorderError::Changed),
        }
    }
    for new in renames.iter().map(|(_, new)| new.as_str()).chain(coming) {
        if !leaves(new) && kind(manuscript, new).is_some() {
            return Err(ReorderError::Taken(new.to_owned()));
        }
    }
    Ok(())
}

/// The chapters `names` in `manuscript` with the values of `kapitel`; a file that cannot
/// be read has none, as in the outline.
fn read_numbers(
    manuscript: &OpenDir,
    names: &[String],
) -> (Vec<Option<Document>>, Vec<Option<String>>) {
    names
        .iter()
        .map(|name| {
            let document = open_chapter(manuscript, name).ok();
            let number = document
                .as_ref()
                .and_then(|document| read_chapter(&document.text()).value?.number);
            (document, number)
        })
        .unzip()
}

/// The change that gives the chapter `name` the number `value`.
fn renumbered(
    manuscript: &Rc<OpenDir>,
    name: &str,
    label: String,
    document: Document,
    value: &str,
) -> Result<FileChange, ReorderError> {
    let before = document.text();
    let after =
        set_chapter_number(&before, value).ok_or_else(|| ReorderError::Number(label.clone()))?;
    Ok(FileChange {
        dir: Rc::clone(manuscript),
        name: name.to_owned(),
        label,
        entry: false,
        document,
        before,
        after,
    })
}

/// Checks that files can be created in the folders `manuscripts` and those of `entries`.
fn check_change_folders(
    manuscripts: &[&Rc<OpenDir>],
    entries: &[FileChange],
) -> Result<(), ReorderError> {
    let mut checked: Vec<&Rc<OpenDir>> = Vec::new();
    for dir in manuscripts
        .iter()
        .copied()
        .chain(entries.iter().map(|entry| &entry.dir))
    {
        if !checked.iter().any(|done| Rc::ptr_eq(done, dir)) {
            check_folder_writable(dir)?;
            checked.push(dir);
        }
    }
    Ok(())
}

/// Renames every pair of `renames` in `manuscript` and notes each step in `done`. A name
/// still held by a file that moves on later is waited for under a name of its own.
fn rename_all(
    manuscript: &OpenDir,
    renames: &[(String, String)],
    done: &mut Vec<(String, String)>,
) -> Result<(), ReorderError> {
    let mut pending: Vec<(String, String)> = renames.to_vec();
    while !pending.is_empty() {
        let free = pending.iter().position(|(_, target)| {
            !pending
                .iter()
                .any(|(held, _)| held.to_lowercase() == target.to_lowercase())
        });
        if let Some(index) = free {
            let (from, to) = pending.remove(index);
            rename_step(manuscript, &from, &to)?;
            done.push((from, to));
            continue;
        }
        // Only rings are left: one file steps aside.
        let (from, target) = pending[0].clone();
        let waiting = step_aside(manuscript, &from, &target)?;
        done.push((from, waiting.clone()));
        pending[0].0 = waiting;
    }
    Ok(())
}

fn rename_step(manuscript: &OpenDir, from: &str, to: &str) -> Result<(), ReorderError> {
    manuscript.rename_exclusive(from, to).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            ReorderError::Taken(to.to_owned())
        } else {
            ReorderError::Write(format!("„{from}“ ließ sich nicht umbenennen ({e})."))
        }
    })
}

/// Renames `from` to a free name made of `target` and [`WAITING`], which stays a chapter
/// in the outline. Returns that name.
fn step_aside(manuscript: &OpenDir, from: &str, target: &str) -> Result<String, ReorderError> {
    let (stem, extension) = target.rsplit_once('.').unwrap_or((target, "md"));
    for n in 1..=MAX_WAITING {
        let name = if n == 1 {
            format!("{stem}.{WAITING}.{extension}")
        } else {
            format!("{stem}.{WAITING}-{n}.{extension}")
        };
        match rename_step(manuscript, from, &name) {
            Ok(()) => return Ok(name),
            Err(ReorderError::Taken(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Err(ReorderError::Taken(format!("{stem}.{WAITING}.{extension}")))
}

/// A file that was renamed: its folder and name before and since.
struct Step {
    from: (Rc<OpenDir>, String),
    to: (Rc<OpenDir>, String),
    /// What messages call it since.
    label: String,
}

/// [`take_back_steps`] for the renames `done` within `manuscript`.
fn take_back(
    manuscript: &Rc<OpenDir>,
    cause: ReorderError,
    saved: &[&FileChange],
    done: &[(String, String)],
) -> ReorderError {
    let steps: Vec<Step> = done
        .iter()
        .map(|(from, to)| Step {
            from: (Rc::clone(manuscript), from.clone()),
            to: (Rc::clone(manuscript), to.clone()),
            label: to.clone(),
        })
        .collect();
    take_back_steps(cause, saved, &steps)
}

/// Takes back the renames `done` and the texts `saved`, last step first. Returns
/// `cause` if everything is as before, else [`ReorderError::Partial`].
fn take_back_steps(cause: ReorderError, saved: &[&FileChange], done: &[Step]) -> ReorderError {
    let mut left = Vec::new();
    for step in done.iter().rev() {
        let ((from_dir, from), (to_dir, to)) = (&step.from, &step.to);
        if to_dir.rename_exclusive_into(to, from_dir, from).is_err() {
            left.push(step.label.clone());
        }
    }
    // A file left under another name is not written to: its old name may hold another one.
    if left.is_empty() {
        for change in saved.iter().rev() {
            if change.save(&change.before).is_err() {
                left.push(change.label.clone());
            }
        }
    } else {
        left.extend(saved.iter().map(|change| change.label.clone()));
    }
    if left.is_empty() {
        cause
    } else {
        left.sort();
        left.dedup();
        ReorderError::Partial {
            reason: one_sentence(&cause),
            files: left,
        }
    }
}

/// The message of `cause` without its closing period, to stand in brackets.
fn one_sentence(cause: &ReorderError) -> String {
    cause.to_string().trim_end_matches('.').to_owned()
}

/// What a chapter file must hold for a scene to be moved in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedChapter<'a> {
    /// Exactly this text, as [`Document::text`] gives it.
    Text(&'a str),
    /// Scenes that begin with exactly these words, as `Scene::opening_text` of the outline
    /// gives them: the numbers of the move then mean the scenes the author saw.
    Openings(&'a [String]),
}

/// Moves scene `from` of the chapter `file` in the book `book_folder` of the series at
/// `root` to place `to` (both from 1) and saves the file, if it holds what `expected`
/// says. Returns the new text.
///
/// # Errors
///
/// See [`ReorderError`]; nothing is written then.
pub fn move_scene(
    root: &Path,
    book_folder: &str,
    file: &str,
    from: u32,
    to: u32,
    expected: ExpectedChapter<'_>,
) -> Result<String, ReorderError> {
    move_scene_with(root, book_folder, file, (from, to), expected, &mut |_| {})
}

/// [`move_scene`], calling `between` at [`Stage::Listed`] and [`Stage::Planned`]; for
/// tests.
///
/// # Errors
///
/// As [`move_scene`].
#[doc(hidden)]
pub fn move_scene_with(
    root: &Path,
    book_folder: &str,
    file: &str,
    (from, to): (u32, u32),
    expected: ExpectedChapter<'_>,
    between: &mut dyn FnMut(Stage),
) -> Result<String, ReorderError> {
    let manuscript = manuscript_folder(root, book_folder)?;
    listed(&manuscript, file)?;
    between(Stage::Listed);
    let document = open_chapter(&manuscript, file)?;
    let text = document.text();
    if !holds(&text, expected) {
        return Err(ReorderError::Changed);
    }
    let moved = move_scene_in(&text, from, to)?;
    if moved != text {
        between(Stage::Planned);
        check_folder_writable(&manuscript)?;
        save_chapter(&manuscript, file, &document, &moved)?;
    }
    Ok(moved)
}

/// Checks that `file` is a chapter the outline lists in `manuscript`, no other file of
/// the folder.
fn listed(manuscript: &OpenDir, file: &str) -> Result<(), ReorderError> {
    if !is_plain_name(file) {
        return Err(ReorderError::NoBook);
    }
    if chapter_names(manuscript)?.iter().any(|name| name == file) {
        Ok(())
    } else if kind(manuscript, file) == Some(DirEntryKind::Link) {
        Err(ReorderError::Link(file.to_owned()))
    } else {
        Err(ReorderError::Changed)
    }
}

/// Whether the chapter `text` holds what `expected` says.
fn holds(text: &str, expected: ExpectedChapter<'_>) -> bool {
    match expected {
        ExpectedChapter::Text(expected) => expected == text,
        ExpectedChapter::Openings(expected) => read_scenes(text)
            .iter()
            .map(|scene| &scene.opening_text)
            .eq(expected),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::rc::Rc;

    use writer_core::{Document, OpenDir};

    use super::{
        FileChange, ReorderError, move_scene_in, plan_names, rename_all, renumber, save_chapter,
        set_chapter_number, take_back,
    };

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|&n| n.to_owned()).collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|&(a, b)| (a.to_owned(), b.to_owned()))
            .collect()
    }

    #[test]
    fn numbers_stay_at_their_places_and_the_rest_of_the_names_moves() {
        let current = names(&[
            "00-prolog.md",
            "01-ankunft.md",
            "02-flut.md",
            "03-abschied.md",
        ]);
        let order = names(&[
            "00-prolog.md",
            "03-abschied.md",
            "01-ankunft.md",
            "02-flut.md",
        ]);
        assert_eq!(
            plan_names(&current, &order),
            Ok(pairs(&[
                ("03-abschied.md", "01-abschied.md"),
                ("01-ankunft.md", "02-ankunft.md"),
                ("02-flut.md", "03-flut.md"),
            ]))
        );
        assert_eq!(plan_names(&current, &current), Ok(Vec::new()));
    }

    #[test]
    fn the_old_order_gives_the_old_names_back() {
        let current = names(&["1-a.md", "02-b.md", "10-c.md"]);
        let order = names(&["10-c.md", "1-a.md", "02-b.md"]);
        let renames = plan_names(&current, &order).expect("plan");
        assert_eq!(
            renames,
            pairs(&[
                ("10-c.md", "1-c.md"),
                ("1-a.md", "02-a.md"),
                ("02-b.md", "10-b.md")
            ])
        );
        let now = names(&["1-c.md", "02-a.md", "10-b.md"]);
        let back = names(&["02-a.md", "10-b.md", "1-c.md"]);
        assert_eq!(
            plan_names(&now, &back),
            Ok(pairs(&[
                ("02-a.md", "1-a.md"),
                ("10-b.md", "02-b.md"),
                ("1-c.md", "10-c.md")
            ]))
        );
    }

    #[test]
    fn equal_rests_swap_their_names() {
        let current = names(&["01-kapitel.md", "02-kapitel.md"]);
        let order = names(&["02-kapitel.md", "01-kapitel.md"]);
        assert_eq!(
            plan_names(&current, &order),
            Ok(pairs(&[
                ("02-kapitel.md", "01-kapitel.md"),
                ("01-kapitel.md", "02-kapitel.md"),
            ]))
        );
    }

    #[test]
    fn names_without_a_number_stay_only_where_they_are() {
        let current = names(&["01-a.md", "02-b.md", "anhang.md"]);
        assert_eq!(
            plan_names(&current, &names(&["02-b.md", "01-a.md", "anhang.md"])),
            Ok(pairs(&[("02-b.md", "01-b.md"), ("01-a.md", "02-a.md")]))
        );
        assert_eq!(
            plan_names(&current, &names(&["01-a.md", "anhang.md", "02-b.md"])),
            Err(ReorderError::NoNumber("anhang.md".into()))
        );
    }

    #[test]
    fn other_chapters_and_equal_numbers_are_refused() {
        let current = names(&["01-a.md", "02-b.md"]);
        assert_eq!(
            plan_names(&current, &names(&["02-b.md"])),
            Err(ReorderError::Changed)
        );
        assert_eq!(
            plan_names(&current, &names(&["02-b.md", "03-c.md"])),
            Err(ReorderError::Changed)
        );
        assert_eq!(
            plan_names(&current, &names(&["02-b.md", "02-b.md"])),
            Err(ReorderError::Changed)
        );
        let equal = names(&["01-a.md", "01-b.md"]);
        assert_eq!(
            plan_names(&equal, &names(&["01-b.md", "01-a.md"])),
            Err(ReorderError::Ambiguous)
        );
    }

    #[test]
    fn whole_numbers_follow_the_order_other_values_stay() {
        let numbers = [
            Some("Prolog".to_owned()),
            Some("1".to_owned()),
            None,
            Some("2".to_owned()),
            Some("9.5".to_owned()),
            Some("5".to_owned()),
        ];
        // The last chapter comes first, the prologue second.
        let wanted = renumber(&numbers, &[5, 0, 1, 2, 3, 4]);
        let text = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
        assert_eq!(
            wanted.iter().map(text).collect::<Vec<_>>(),
            ["1", "Prolog", "2", "-", "5", "9.5"]
        );
    }

    #[test]
    fn only_the_digits_of_the_number_change() {
        let text =
            "---\ntitel: Flut\nkapitel:  3   # gezählt\nstand: skizze\n---\n# Flut\n\nkapitel: 3\n";
        assert_eq!(
            set_chapter_number(text, "12").as_deref(),
            Some(
                "---\ntitel: Flut\nkapitel:  12   # gezählt\nstand: skizze\n---\n# Flut\n\nkapitel: 3\n"
            )
        );
    }

    #[test]
    fn the_old_number_gives_the_old_bytes_back() {
        for line in [
            "kapitel: 3",
            "kapitel: \"3\"",
            "kapitel: '3'",
            "kapitel:   3   # drei",
            "kapitel : 3",
            "kapitel: 3  ",
            "kapitel: 03",
        ] {
            let text = format!("---\ntitel: A\n{line}\n---\nText.\n");
            let changed = set_chapter_number(&text, "12").unwrap_or_else(|| panic!("{line:?}"));
            assert_eq!(
                changed,
                text.replacen('3', "12", 1).replace("012", "12"),
                "{line:?}"
            );
            let number = if line.contains("03") { "03" } else { "3" };
            assert_eq!(
                set_chapter_number(&changed, number).as_deref(),
                Some(text.as_str())
            );
        }
    }

    #[test]
    fn an_unusual_number_is_not_changed() {
        for text in [
            "# Ohne Front Matter\n\nkapitel: 3\n",
            "---\ntitel: A\n---\nText.\n",
            "---\nkapitel: 3\nkapitel: 4\n---\n",
            "---\nkapitel: >\n  3\n---\n",
            "---\nkapitel: 3\nrandnotiz: Kiel: Wasser\n---\n",
            "---\nkapitel: Prolog\n---\n",
            "---\nkapitel: !!str 3\n---\n",
        ] {
            assert_eq!(set_chapter_number(text, "7"), None, "{text:?}");
        }
    }

    const CHAPTER: &str = "---\ntitel: A\n---\n# Titel\n\n> Motto\n\nEins.[^1]\n\n[^1]: Fußnote.\n\n---\n\n### Später\n\nZwei.\n\n***\n\nDrei.\n\n## Werkstatt\n\n- Notiz\n\n---\n\nKeine Szene.\n";

    #[test]
    fn the_texts_of_the_scenes_change_places() {
        let moved = move_scene_in(CHAPTER, 3, 1).expect("move");
        assert_eq!(
            moved,
            "---\ntitel: A\n---\n# Titel\n\n> Motto\n\nDrei.\n\n---\n\nEins.[^1]\n\n[^1]: Fußnote.\n\n***\n\n### Später\n\nZwei.\n\n## Werkstatt\n\n- Notiz\n\n---\n\nKeine Szene.\n"
        );
        assert_eq!(move_scene_in(&moved, 1, 3).as_deref(), Ok(CHAPTER));
        assert_eq!(move_scene_in(CHAPTER, 2, 2).as_deref(), Ok(CHAPTER));
    }

    #[test]
    fn an_indented_block_keeps_its_indentation_where_its_scene_goes() {
        let text = "Eins.\n\n---\n\n    eingerückt\n\nText.\n\n---\n\nDrei.\n";
        assert_eq!(
            move_scene_in(text, 3, 2).as_deref(),
            Ok("Eins.\n\n---\n\nDrei.\n\n---\n\n    eingerückt\n\nText.\n")
        );
        // As the first scene its block would join the head of the chapter.
        assert_eq!(move_scene_in(text, 2, 1), Err(ReorderError::Scenes));
        let tab = "Eins.\n\n---\n\n\teingerückt\n\nText.\n\n---\n\nDrei.\n";
        assert_eq!(
            move_scene_in(tab, 2, 3).as_deref(),
            Ok("Eins.\n\n---\n\nDrei.\n\n---\n\n\teingerückt\n\nText.\n")
        );
        // Before the first paragraph an indented block belongs to the head of the chapter
        // and stays there.
        let head = "# Titel\n\n    eingerückt\n\nText.\n\n---\n\nZwei.\n";
        assert_eq!(
            move_scene_in(head, 1, 2).as_deref(),
            Ok("# Titel\n\n    eingerückt\n\nZwei.\n\n---\n\nText.\n")
        );
    }

    #[test]
    fn every_move_has_its_reverse_or_is_refused() {
        let mut moved_some = 0;
        for from in 1..=3 {
            for to in 1..=3 {
                match move_scene_in(CHAPTER, from, to) {
                    Ok(moved) => {
                        moved_some += 1;
                        assert_eq!(move_scene_in(&moved, to, from).as_deref(), Ok(CHAPTER));
                    }
                    // Only the scene with the heading may not come first.
                    Err(e) => {
                        assert_eq!(e, ReorderError::Scenes);
                        assert!(
                            [(2, 1), (1, 2), (1, 3)].contains(&(from, to)),
                            "{from} {to}"
                        );
                    }
                }
            }
        }
        assert_eq!(moved_some, 6);
    }

    #[test]
    fn a_scene_with_a_heading_first_does_not_become_the_first() {
        assert_eq!(move_scene_in(CHAPTER, 2, 1), Err(ReorderError::Scenes));
        // Moving the first one behind it would do the same.
        assert_eq!(move_scene_in(CHAPTER, 1, 2), Err(ReorderError::Scenes));
    }

    #[test]
    fn double_breaks_and_parts_without_a_paragraph_stay_in_place() {
        let text =
            "Eins.\n\n---\n\n***\n\nZwei.\n\n---\n\n## Zwischentitel\n\n---\n\nDrei.\n\n---\n";
        let moved = move_scene_in(text, 3, 1).expect("move");
        assert_eq!(
            moved,
            "Drei.\n\n---\n\n***\n\nEins.\n\n---\n\n## Zwischentitel\n\n---\n\nZwei.\n\n---\n"
        );
        assert_eq!(move_scene_in(&moved, 1, 3).as_deref(), Ok(text));
    }

    #[test]
    fn a_scene_that_is_not_there_is_refused() {
        assert_eq!(move_scene_in(CHAPTER, 0, 1), Err(ReorderError::Changed));
        assert_eq!(move_scene_in(CHAPTER, 1, 4), Err(ReorderError::Changed));
        assert_eq!(move_scene_in("# Leer\n", 1, 1), Err(ReorderError::Changed));
    }

    #[test]
    fn a_scene_that_would_swallow_the_others_is_refused() {
        // The fence is never closed: moved up, it would take the first scene into its code.
        let text = "Eins.\n\n---\n\nZwei.\n\n```\noffen\n";
        assert_eq!(move_scene_in(text, 2, 1), Err(ReorderError::Scenes));
    }

    #[test]
    fn a_failed_step_takes_the_steps_before_it_back() {
        let dir = tempfile::tempdir().expect("temp");
        let folder = dir.path();
        fs::write(folder.join("01-a.md"), "---\nkapitel: 1\n---\nA.\n").expect("write");
        fs::write(folder.join("02-b.md"), "B.\n").expect("write");
        // Appears at a new name after the plan was checked.
        fs::write(folder.join("01-b.md"), "Fremd.\n").expect("write");

        let document = Document::open(folder.join("01-a.md")).expect("open");
        let before = document.text();
        let after = set_chapter_number(&before, "2").expect("number");
        document.save(&after, false).expect("save");
        let open = Rc::new(OpenDir::below(folder, Path::new("")).expect("open"));
        let chapter = FileChange {
            dir: Rc::clone(&open),
            name: "01-a.md".into(),
            label: "01-a.md".into(),
            entry: false,
            document,
            before,
            after,
        };

        let renames = pairs(&[("01-a.md", "02-a.md"), ("02-b.md", "01-b.md")]);
        let mut done = Vec::new();
        let cause = rename_all(&open, &renames, &mut done).expect_err("the name is taken");
        assert_eq!(cause, ReorderError::Taken("01-b.md".into()));
        assert_eq!(done, pairs(&[("01-a.md", "02-a.md")]));

        assert_eq!(take_back(&open, cause.clone(), &[&chapter], &done), cause);
        let read = |name: &str| fs::read_to_string(folder.join(name)).expect("read");
        assert_eq!(read("01-a.md"), "---\nkapitel: 1\n---\nA.\n");
        assert_eq!(read("02-b.md"), "B.\n");
        assert_eq!(read("01-b.md"), "Fremd.\n");
        assert!(!folder.join("02-a.md").exists());
    }

    #[test]
    fn a_file_changed_from_outside_is_not_overwritten_and_the_rest_goes_back() {
        let dir = tempfile::tempdir().expect("temp");
        let folder = dir.path();
        let texts = ["---\nkapitel: 1\n---\nA.\n", "---\nkapitel: 2\n---\nB.\n"];
        let open = Rc::new(OpenDir::below(folder, Path::new("")).expect("open"));
        let chapters: Vec<FileChange> = ["01-a.md", "02-b.md"]
            .iter()
            .zip(texts)
            .zip(["2", "1"])
            .map(|((name, text), number)| {
                fs::write(folder.join(name), text).expect("write");
                let document = Document::open(folder.join(name)).expect("open");
                let before = document.text();
                let after = set_chapter_number(&before, number).expect("number");
                FileChange {
                    dir: Rc::clone(&open),
                    name: (*name).to_owned(),
                    label: (*name).to_owned(),
                    entry: false,
                    document,
                    before,
                    after,
                }
            })
            .collect();
        // Planned, the first number saved; then the second file changes from outside.
        save_chapter(&open, "01-a.md", &chapters[0].document, &chapters[0].after).expect("save");
        fs::write(folder.join("02-b.md"), "Von außen.\n").expect("write");
        let cause = save_chapter(&open, "02-b.md", &chapters[1].document, &chapters[1].after)
            .expect_err("changed from outside");
        assert_eq!(cause, ReorderError::ChangedOnDisk("02-b.md".into()));

        assert_eq!(take_back(&open, cause.clone(), &[&chapters[0]], &[]), cause);
        let read = |name: &str| fs::read_to_string(folder.join(name)).expect("read");
        assert_eq!(read("01-a.md"), texts[0]);
        assert_eq!(read("02-b.md"), "Von außen.\n");
    }

    #[test]
    fn a_chapter_written_from_outside_right_after_the_save_tells_no_times() {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("01-a.md");
        let open = Rc::new(OpenDir::below(dir.path(), Path::new("")).expect("open"));
        let change = || {
            fs::write(&path, "---\nkapitel: 1\n---\nA.\n").expect("write");
            let document = Document::open(&path).expect("open");
            let before = document.text();
            let after = set_chapter_number(&before, "2").expect("number");
            FileChange {
                dir: Rc::clone(&open),
                name: "01-a.md".into(),
                label: "01-a.md".into(),
                entry: false,
                document,
                before,
                after,
            }
        };
        assert!(change().save_after().expect("save").is_some());
        // The time would be that of the other program, whose change is work on the chapter.
        let outside = || fs::write(&path, "Von außen.\n").expect("write");
        assert_eq!(change().save_after_with(outside), Ok(None));
        assert_eq!(fs::read_to_string(&path).expect("read"), "Von außen.\n");
        // Gone right after: no time either, and no failure.
        let gone = || fs::remove_file(&path).expect("remove");
        assert_eq!(change().save_after_with(gone), Ok(None));
    }

    #[test]
    fn what_cannot_be_taken_back_is_named() {
        let dir = tempfile::tempdir().expect("temp");
        let folder = dir.path();
        fs::write(folder.join("02-a.md"), "A.\n").expect("write");
        // The old name is taken meanwhile, so the file stays under its new one.
        fs::write(folder.join("01-a.md"), "Fremd.\n").expect("write");
        let done = pairs(&[("01-a.md", "02-a.md")]);
        let open = Rc::new(OpenDir::below(folder, Path::new("")).expect("open"));
        let error = take_back(&open, ReorderError::Write("voll".into()), &[], &done);
        assert_eq!(
            error,
            ReorderError::Partial {
                reason: "Nichts wurde umgeordnet: voll".into(),
                files: vec!["02-a.md".into()],
            }
        );
        assert_eq!(
            fs::read_to_string(folder.join("02-a.md")).expect("read"),
            "A.\n"
        );
        assert_eq!(
            fs::read_to_string(folder.join("01-a.md")).expect("read"),
            "Fremd.\n"
        );
    }

    #[test]
    fn names_in_a_ring_wait_under_a_name_of_their_own() {
        let dir = tempfile::tempdir().expect("temp");
        let folder = dir.path();
        fs::write(folder.join("01-k.md"), "Eins.\n").expect("write");
        fs::write(folder.join("02-k.md"), "Zwei.\n").expect("write");
        // The first waiting name is taken, the next one is used.
        fs::write(folder.join("02-k.umordnen.md"), "Rest.\n").expect("write");
        let renames = pairs(&[("01-k.md", "02-k.md"), ("02-k.md", "01-k.md")]);
        let mut done = Vec::new();
        let open = OpenDir::below(folder, Path::new("")).expect("open");
        rename_all(&open, &renames, &mut done).expect("rename");
        assert_eq!(
            done,
            pairs(&[
                ("01-k.md", "02-k.umordnen-2.md"),
                ("02-k.md", "01-k.md"),
                ("02-k.umordnen-2.md", "02-k.md"),
            ])
        );
        let read = |name: &str| fs::read_to_string(folder.join(name)).expect("read");
        assert_eq!(read("01-k.md"), "Zwei.\n");
        assert_eq!(read("02-k.md"), "Eins.\n");
        assert_eq!(read("02-k.umordnen.md"), "Rest.\n");
        assert!(!folder.join("02-k.umordnen-2.md").exists());
    }
}
