//! Keeping the sources in the almanac right when the numbers of chapters change.
//!
//! A source such as `Band 1, Kapitel 3` finds its chapter by the field `kapitel`. When
//! that number changes or the chapter goes into another book, the source gets the new one, in entries of every kind and only in
//! the field `quelle`. A source Writer cannot change safely stays as it is and is named
//! ([`KeptSource`]).

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path};
use std::rc::Rc;

use writer_core::OpenDir;

use super::{FileChange, ReorderError, below, open_file};
use crate::entry::{Entry, EntryKind, read_entry};
use crate::entry_edit::replace_sources;
use crate::event::{
    BookIndex, NumberedBook, chapter_key, chapter_part, with_book_number, with_chapter_number,
};
use crate::folder::{ALMANAC, MAX_MARKDOWN_BYTES, SeriesFolder, load_series};
use crate::text::lines;
use crate::yaml::MAX_YAML_BYTES;

/// The longest number written into a source; a longer one is no number of a chapter.
const MAX_NUMBER_BYTES: usize = 32;

/// A source that no longer names the chapter it named before, as Writer could not change
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSource {
    /// The file of the entry relative to the series folder, with `/`.
    pub path: String,
    /// `name` of the entry; the file name if the entry cannot be read.
    pub name: String,
    /// The place in the list `quelle`, from 0; 0 if the entry cannot be read.
    pub index: u32,
    /// The source as read; empty if the entry cannot be read.
    pub source: String,
}

/// The value of `kapitel` and the file name of a chapter.
pub(super) type Numbered<'a> = (Option<&'a str>, &'a str);

/// The chapters of a book before and after a change, each in the order of the book. A
/// chapter has the same name in both, from before the change: its file name, with the folder
/// of the book if more than one book changes.
pub(super) struct BookNumbers<'a> {
    pub folder: &'a str,
    pub before: Vec<Numbered<'a>>,
    pub after: Vec<Numbered<'a>>,
}

/// The files of the almanac to write and the sources that stay wrong.
#[derive(Default)]
pub(super) struct SourcePlan {
    pub changes: Vec<FileChange>,
    /// The names of the entries in `changes`, in their order.
    pub changed: Vec<String>,
    pub kept: Vec<KeptSource>,
    /// The sources that named no chapter before and name one after the change.
    pub found: Vec<KeptSource>,
}

/// The chapter every number leads to; of two with the same number the first counts.
fn leads_to<'a>(chapters: &[Numbered<'a>]) -> HashMap<String, &'a str> {
    let mut found = HashMap::new();
    for (number, file) in chapters {
        if let Some(number) = number {
            found.entry(chapter_key(number)).or_insert(*file);
        }
    }
    found
}

/// The index of the books of `series` in which only those of `books` have chapters, the
/// ones `chapters` gives.
fn index<'a>(
    series: &'a SeriesFolder,
    books: &[BookNumbers<'a>],
    chapters: impl Fn(&BookNumbers<'a>) -> Vec<Numbered<'a>>,
) -> BookIndex<'a> {
    BookIndex::of(series.books.iter().filter_map(|book| {
        let mut numbered = NumberedBook::of(book)?;
        numbered.chapters = books
            .iter()
            .filter(|numbers| numbers.folder == book.folder)
            .flat_map(&chapters)
            .filter_map(|(number, file)| Some((number?, file)))
            .collect();
        Some(numbered)
    }))
}

/// Plans the change of every source that names a chapter of `books`. Writes nothing.
/// Passes over the sources in `left`, which the change that is now taken back kept or
/// found: they are right again without a change.
///
/// # Errors
///
/// [`ReorderError::Read`] if the series cannot be loaded.
pub(super) fn plan_sources(
    root: &Path,
    books: &[BookNumbers<'_>],
    left: &[KeptSource],
) -> Result<SourcePlan, ReorderError> {
    let mut plan = SourcePlan::default();
    let leads: Vec<_> = books
        .iter()
        .map(|book| (leads_to(&book.before), leads_to(&book.after)))
        .collect();
    if leads.iter().all(|(before, after)| before == after) {
        return Ok(plan);
    }
    let series = load_series(root).map_err(|e| ReorderError::Read(e.to_string()))?;
    let band = |folder: &str| {
        let book = series.books.iter().find(|book| book.folder == folder)?;
        NumberedBook::of(book).map(|book| book.number)
    };
    let targets = Targets {
        before: index(&series, books, |book| book.before.clone()),
        after: index(&series, books, |book| book.after.clone()),
        places: books
            .iter()
            .flat_map(|book| {
                let band = band(book.folder);
                book.after.iter().filter_map(move |(number, file)| {
                    let place = Place {
                        folder: book.folder,
                        band,
                        number: (*number)?,
                    };
                    Some((*file, place))
                })
            })
            .collect(),
    };

    let left = Left::of(left);
    let mut dirs: HashMap<EntryKind, Option<Rc<OpenDir>>> = HashMap::new();
    for entry in &series.entries {
        if entry
            .sources
            .iter()
            .all(|source| matches!(targets.wanted(source), Wanted::Same))
        {
            continue;
        }
        let dir = dirs
            .entry(entry.kind)
            .or_insert_with(|| {
                below(root, &[ALMANAC, entry.kind.folder()])
                    .ok()
                    .map(Rc::new)
            })
            .clone();
        plan_entry(entry, dir, &targets, &left, &mut plan);
    }
    for (book, (before, after)) in books.iter().zip(&leads) {
        // A number that leads to another chapter than before.
        let moved: HashSet<&str> = before
            .iter()
            .filter(|(number, file)| after.get(*number) != Some(file))
            .map(|(number, _)| number.as_str())
            .collect();
        unread(root, &series, book.folder, &moved, &left, &mut plan);
    }
    Ok(plan)
}

/// The sources a change before kept, found at once.
struct Left<'a> {
    sources: HashSet<(&'a str, u32, &'a str)>,
    paths: HashSet<&'a str>,
}

impl<'a> Left<'a> {
    fn of(kept: &'a [KeptSource]) -> Self {
        Self {
            sources: kept
                .iter()
                .map(|k| (k.path.as_str(), k.index, k.source.as_str()))
                .collect(),
            paths: kept.iter().map(|k| k.path.as_str()).collect(),
        }
    }
}

/// Where a chapter stands after the change.
struct Place<'a> {
    folder: &'a str,
    /// `band` of the book, if it has one.
    band: Option<&'a str>,
    /// `kapitel` of the chapter.
    number: &'a str,
}

/// What the sources lead to before and after the change.
struct Targets<'a> {
    before: BookIndex<'a>,
    after: BookIndex<'a>,
    /// Every chapter with a number after the change.
    places: HashMap<&'a str, Place<'a>>,
}

/// What a source has to become.
enum Wanted {
    /// It names no chapter of the books or still the same one.
    Same,
    /// It named no chapter and names one now.
    Found,
    Changed(String),
    /// No source would lead to the chapter for sure.
    Unclear,
}

impl Targets<'_> {
    fn wanted(&self, source: &str) -> Wanted {
        let after = |text: &str| self.after.place(text)?.chapter;
        let Some((folder, file)) = self
            .before
            .place(source)
            .and_then(|place| Some((place.book, place.chapter?)))
        else {
            return if after(source).is_some() {
                Wanted::Found
            } else {
                Wanted::Same
            };
        };
        if after(source).as_ref() == Some(&file) {
            return Wanted::Same;
        }
        self.places
            .get(file.as_str())
            .and_then(|place| place.source(source, &folder))
            .filter(|new| after(new).as_ref() == Some(&file))
            .map_or(Wanted::Unclear, Wanted::Changed)
    }
}

impl Place<'_> {
    /// `source`, which names the chapter in the book `folder`, with the numbers it has here.
    fn source(&self, source: &str, folder: &str) -> Option<String> {
        let short = |number: &str| number.len() <= MAX_NUMBER_BYTES;
        let number = Some(self.number.trim()).filter(|n| short(n))?;
        let new = if chapter_key(chapter_part(source)?) == chapter_key(number) {
            source.to_owned()
        } else {
            with_chapter_number(source, number)?
        };
        if self.folder == folder {
            return Some(new);
        }
        with_book_number(&new, self.band.map(str::trim).filter(|n| short(n))?)
    }
}

/// Plans the change of the sources of `entry`, whose folder is `dir`. The file is read
/// again here: what is written comes from the text it holds now.
fn plan_entry(
    entry: &Entry,
    dir: Option<Rc<OpenDir>>,
    targets: &Targets<'_>,
    left: &Left<'_>,
    plan: &mut SourcePlan,
) {
    let path = slashed(&entry.path());
    let place = |index: usize| u32::try_from(index).unwrap_or(u32::MAX);
    let kept = |index: usize, source: &str| KeptSource {
        path: path.clone(),
        name: entry.name.clone(),
        index: place(index),
        source: source.to_owned(),
    };
    let open = dir.and_then(|dir| {
        let document = open_file(&dir, &entry.file, &path).ok()?;
        Some((dir, document))
    });
    let text = open.as_ref().map(|(_, document)| document.text());
    let sources = text
        .as_ref()
        .and_then(|text| read_entry(entry.kind, "", text).value)
        .map_or_else(|| entry.sources.clone(), |read| read.sources);

    let mut changes: Vec<(usize, String)> = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        match targets.wanted(source) {
            Wanted::Same => {}
            Wanted::Found => plan.found.push(kept(index, source)),
            _ if left
                .sources
                .contains(&(path.as_str(), place(index), source.as_str())) => {}
            Wanted::Changed(new) => changes.push((index, new)),
            Wanted::Unclear => plan.kept.push(kept(index, source)),
        }
    }
    if changes.is_empty() {
        return;
    }
    let changed = text
        .as_ref()
        .and_then(|text| replace_sources(entry.kind, text, &changes))
        // With two bytes at every end of a line and a byte order mark; a file above the
        // limit would no longer be read as an entry.
        .filter(|new| (new.len() + lines(new).count() + 3) as u64 <= MAX_MARKDOWN_BYTES);
    match (open, text, changed) {
        (Some((dir, document)), Some(before), Some(after)) => {
            plan.changes.push(FileChange {
                dir,
                name: entry.file.clone(),
                label: path,
                entry: true,
                document,
                before,
                after,
            });
            plan.changed.push(entry.name.clone());
        }
        _ => plan.kept.extend(
            changes
                .iter()
                .map(|(index, _)| kept(*index, &sources[*index])),
        ),
    }
}

/// Names the files of the almanac that Writer reads as no entry (e.g. with an error in
/// the front matter) but whose front matter speaks of a chapter of the book `folder` by a
/// number in `moved`.
fn unread(
    root: &Path,
    series: &SeriesFolder,
    folder: &str,
    moved: &HashSet<&str>,
    left: &Left<'_>,
    plan: &mut SourcePlan,
) {
    // Of two books with the same number sources mean the first.
    let numbers = || series.books.iter().filter_map(NumberedBook::of);
    let Some(book) = numbers().find(|book| book.folder == folder) else {
        return;
    };
    let number = book.number.trim();
    if numbers()
        .find(|other| other.number.trim() == number)
        .is_none_or(|first| first.folder != folder)
    {
        return;
    }
    let entries: HashSet<_> = series.entries.iter().map(Entry::path).collect();
    let mut seen = HashSet::new();
    for message in &series.messages {
        if entries.contains(&message.path) || !seen.insert(&message.path) {
            continue;
        }
        let parts: Vec<&str> = message
            .path
            .components()
            .filter_map(|part| match part {
                Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect();
        let [ALMANAC, kind, file] = parts[..] else {
            continue;
        };
        let path = slashed(&message.path);
        if EntryKind::from_folder(kind).is_none() || left.paths.contains(path.as_str()) {
            continue;
        }
        let Ok(bytes) = below(root, &[ALMANAC, kind])
            .map_err(drop)
            .and_then(|dir| dir.read(file, MAX_MARKDOWN_BYTES).map_err(drop))
        else {
            continue;
        };
        // It may speak of both books of a move.
        let named = |kept: &KeptSource| kept.path == path && kept.source.is_empty();
        if speaks_of(&String::from_utf8_lossy(&bytes), number, moved)
            && !plan.kept.iter().any(named)
        {
            plan.kept.push(KeptSource {
                path,
                name: file.to_owned(),
                index: 0,
                source: String::new(),
            });
        }
    }
}

/// Whether the front matter of `text` has something like `Band <book>, Kapitel <n>` with
/// `n` in `moved`, also over two lines. Looks at no more than a front matter can hold and
/// at a short piece behind every `Band`, so its effort grows with the text only.
fn speaks_of(text: &str, book: &str, moved: &HashSet<&str>) -> bool {
    let text = text.trim_start_matches('\u{feff}');
    let mut front = 0;
    let mut open = false;
    for line in lines(text) {
        let rule = line.trim_end() == "---";
        // Empty lines before the front matter are an error the author may mend later.
        if !open && !rule && !line.trim().is_empty() {
            return false;
        }
        if (open && rule) || front > MAX_YAML_BYTES {
            break;
        }
        open |= rule;
        front += line.len();
    }
    if !open {
        return false;
    }
    let front = start_of(text, front.min(MAX_YAML_BYTES));
    let piece = book.len() + MAX_NUMBER_BYTES + 64;
    front.match_indices("Band").any(|(at, word)| {
        let behind = start_of(&front[at + word.len()..], piece);
        if !behind.starts_with(char::is_whitespace) {
            return false;
        }
        let Some((number, chapter)) = behind.split_once(',') else {
            return false;
        };
        let chapter = chapter.trim_start();
        let chapter = chapter
            .strip_prefix("Kapitel")
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .unwrap_or(chapter)
            .trim_start();
        let end = chapter.find(['"', '\'', ',', ']', '#', '\n']);
        let chapter = &chapter[..end.unwrap_or(chapter.len())];
        number.trim() == book && moved.contains(chapter_key(chapter).as_str())
    })
}

/// The start of `text`, at most `bytes` long and cut between two characters.
fn start_of(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn slashed(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
