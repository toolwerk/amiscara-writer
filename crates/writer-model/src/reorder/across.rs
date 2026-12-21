//! Moving a chapter into another book.
//!
//! Both books follow the rules of reordering within a book. In the book the chapter leaves,
//! the chapters behind it close up: the numbers of the file names stay at their places and
//! the last one gets free, of the whole numbers in `kapitel` the highest. The book it comes
//! to gets the number after its last one, and the highest whole number plus one. Chapters
//! whose file name starts with no number keep their names. Sources in the almanac follow
//! (module `sources`). The way back takes exactly the remembered names
//! and numbers, so gaps between the numbers come back as they were.

use std::cmp::Ordering;
use std::path::Path;
use std::rc::Rc;

use writer_core::{Document, OpenDir};

use super::sources::{BookNumbers, KeptSource, SourcePlan, plan_sources};
use super::{
    FileChange, Renumbered, ReorderError, Stage, Step, chapter_names, check_change_folders,
    check_new_names, check_order, is_chapter_name, is_plain_name, is_whole_number,
    manuscript_folder, names_at_places, next_number, numbered, read_numbers, rename_all,
    renumbered, renumbered_times, take_back_steps,
};
use crate::folder::natural;

/// A new whole number in `kapitel`, for the way back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberChange {
    /// The folder of the book the chapter is in since the move.
    pub book: String,
    /// The file name of the chapter since the move.
    pub file: String,
    pub before: String,
    pub after: String,
}

/// A chapter that went into another book, and all that takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterMove {
    /// The folder of the book the chapter left and its file name there.
    pub from_book: String,
    pub from_file: String,
    /// The folder of the book the chapter came to and its file name there.
    pub to_book: String,
    pub to_file: String,
    /// The other files renamed in both books, as old and new name.
    pub from_renames: Vec<(String, String)>,
    pub to_renames: Vec<(String, String)>,
    /// The chapters of both books since the move, in their order.
    pub from_files: Vec<String>,
    pub to_files: Vec<String>,
    pub numbers: Vec<NumberChange>,
    /// The names of the entries of the almanac whose sources changed.
    pub sources_changed: Vec<String>,
    /// The sources that no longer name their chapter, as Writer could not change them.
    pub sources_kept: Vec<KeptSource>,
    /// The sources that named no chapter before and name one since. The way back leaves
    /// them alone.
    pub sources_found: Vec<KeptSource>,
    /// The chapters of both books written anew for their number.
    pub renumbered: Vec<Renumbered>,
}

/// What [`undo_move_chapter`] changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MoveUndone {
    /// The sources that no longer name their chapter.
    pub sources_kept: Vec<KeptSource>,
    /// The chapters of both books written anew for their number.
    pub renumbered: Vec<Renumbered>,
}

/// The new names of a move, see [`plan_move`].
#[derive(Debug, PartialEq, Eq)]
struct MoveNames {
    /// The file name of the chapter in its new book.
    file: String,
    /// The place it comes to stand before there.
    at: usize,
    from: Vec<(String, String)>,
    to: Vec<(String, String)>,
}

/// The names when the chapter `file` of the book with the chapters `source` comes to stand
/// before place `at` (from 0, up to their number) of the chapters `target` of another book.
/// `None` is the end: behind the last chapter with a number in its name. Chapters without
/// one keep their names in both books.
///
/// # Errors
///
/// [`ReorderError::Changed`] if there is no such chapter or place,
/// [`ReorderError::NoNumber`] if `file` starts with no number and `target` has chapters, or
/// if a chapter without a number would have to make room,
/// [`ReorderError::Taken`] if another chapter has the name the chapter would get,
/// [`ReorderError::Ambiguous`] if the new names would not stand in order.
fn plan_move(
    source: &[String],
    file: &str,
    target: &[String],
    at: Option<usize>,
) -> Result<MoveNames, ReorderError> {
    if !source.iter().any(|name| name == file) || at.is_some_and(|at| at > target.len()) {
        return Err(ReorderError::Changed);
    }
    let staying: Vec<String> = source
        .iter()
        .filter(|name| *name != file)
        .cloned()
        .collect();
    let places = with_number(source);
    let closing = with_number(&staying);
    let from = pairs(
        &closing,
        &names_at_places(&places[..closing.len()], &closing)?,
    );
    check_order(&renamed(&staying, &from))?;

    if target.is_empty() {
        return Ok(MoveNames {
            file: file.to_owned(),
            at: 0,
            from,
            to: Vec::new(),
        });
    }
    let (_, rest) = numbered(file).ok_or_else(|| ReorderError::NoNumber(file.to_owned()))?;
    let mut places = with_number(target);
    let new = match places.last().and_then(|last| numbered(last)) {
        Some((number, _)) => format!("{}{rest}", next_number(number)),
        None => file.to_owned(),
    };
    // Without a place: behind the last number, else where the name stands in order.
    let at = at.unwrap_or_else(|| {
        target
            .iter()
            .rposition(|name| numbered(name).is_some())
            .map_or_else(
                || target.partition_point(|name| natural(name, &new).is_lt()),
                |last| last + 1,
            )
    });
    let moving = with_number(target);
    let place = with_number(&target[..at]).len();
    let mut order = moving.clone();
    order.insert(place, new.clone());
    places.push(new);
    let mut names = names_at_places(&places, &order)?;
    let file = names.remove(place);
    let to = pairs(&moving, &names);

    // A chapter without a number stays, so nothing can come to stand on its other side.
    let wrong_side = |name: &&String, wanted: Ordering| {
        numbered(name).is_none() && natural(name, &file) != wanted
    };
    let before = target[..at]
        .last()
        .filter(|n| wrong_side(n, Ordering::Less));
    let behind = target.get(at).filter(|n| wrong_side(n, Ordering::Greater));
    if let Some(name) = before.or(behind) {
        return Err(ReorderError::NoNumber(name.clone()));
    }
    let mut all = renamed(target, &to);
    let folded = file.to_lowercase();
    if all.iter().any(|name| name.to_lowercase() == folded) {
        return Err(ReorderError::Taken(file));
    }
    all.insert(at, file.clone());
    check_order(&all)?;
    Ok(MoveNames { file, at, from, to })
}

/// The names of `names` that start with a number.
fn with_number(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| numbered(name).is_some())
        .cloned()
        .collect()
}

/// `names` with the new names of `renames`.
fn renamed(names: &[String], renames: &[(String, String)]) -> Vec<String> {
    names
        .iter()
        .map(|name| new_name(renames, name).to_owned())
        .collect()
}

/// The name of the file `name` after `renames`.
fn new_name<'a>(renames: &'a [(String, String)], name: &'a str) -> &'a str {
    renames
        .iter()
        .find(|(old, _)| old == name)
        .map_or(name, |(_, new)| new)
}

fn pairs(old: &[String], new: &[String]) -> Vec<(String, String)> {
    old.iter()
        .zip(new)
        .filter(|(old, new)| old != new)
        .map(|(old, new)| (old.clone(), new.clone()))
        .collect()
}

/// The values of `kapitel` in both books when the chapter at `moved` of `source` comes to
/// stand before place `at` of `target`: those of `source` (at `moved` the new one of the
/// chapter) and those of `target`, each in the old order.
fn plan_numbers(
    source: &[Option<String>],
    moved: usize,
    target: &[Option<String>],
    at: usize,
) -> (Vec<Option<String>>, Vec<Option<String>>) {
    let whole = |value: &Option<String>| value.clone().filter(|v| is_whole_number(v));
    let (mut left, mut right) = (source.to_vec(), target.to_vec());
    let Some(Some(_)) = source.get(moved).map(whole) else {
        return (left, right);
    };
    let highest = |numbers: &[String]| {
        numbers
            .iter()
            .enumerate()
            .max_by_key(|(_, number)| size(number))
            .map(|(i, _)| i)
    };

    let mut numbers: Vec<String> = source.iter().filter_map(whole).collect();
    if let Some(index) = highest(&numbers) {
        numbers.remove(index);
    }
    let mut numbers = numbers.into_iter();
    for (index, value) in left.iter_mut().enumerate() {
        if index != moved && whole(value).is_some() {
            *value = numbers.next();
        }
    }

    // Without a whole number in the other book there is nothing to count on from.
    let mut numbers: Vec<String> = target.iter().filter_map(whole).collect();
    if let Some(index) = highest(&numbers) {
        numbers.push(next_number(size(&numbers[index]).1));
        let mut numbers = numbers.into_iter();
        for value in &mut right[..at] {
            if whole(value).is_some() {
                *value = numbers.next();
            }
        }
        left[moved] = numbers.next();
        for value in &mut right[at..] {
            if whole(value).is_some() {
                *value = numbers.next();
            }
        }
    }
    (left, right)
}

/// A whole number for comparing, by its length and digits without zeros in front.
fn size(number: &str) -> (usize, &str) {
    let digits = number.trim_start_matches('0');
    (digits.len(), digits)
}

/// One of the two books of a move with what changes in it.
struct Side<'a> {
    folder: &'a str,
    dir: Rc<OpenDir>,
    /// The chapters in their order before the change.
    names: Vec<String>,
    documents: Vec<Option<Document>>,
    /// `kapitel` of the chapters before and after the change.
    numbers: Vec<Option<String>>,
    wanted: Vec<Option<String>>,
    /// Without the chapter that goes into the other book.
    renames: Vec<(String, String)>,
}

impl<'a> Side<'a> {
    fn open(root: &Path, folder: &'a str) -> Result<Self, ReorderError> {
        let dir = Rc::new(manuscript_folder(root, folder)?);
        let names = chapter_names(&dir)?;
        Ok(Self {
            folder,
            dir,
            names,
            documents: Vec::new(),
            numbers: Vec::new(),
            wanted: Vec::new(),
            renames: Vec::new(),
        })
    }

    fn read(&mut self) {
        (self.documents, self.numbers) = read_numbers(&self.dir, &self.names);
        self.wanted.clone_from(&self.numbers);
    }

    /// What messages call the file `name`; both books may have one of that name.
    fn label(&self, name: &str) -> String {
        format!("{}/{name}", self.folder)
    }

    /// The name of the file `name` after the change.
    fn new_name<'b>(&'b self, name: &'b str) -> &'b str {
        new_name(&self.renames, name)
    }

    /// The chapters with a new number, to be saved under their old names.
    fn renumbered(&mut self) -> Result<Vec<FileChange>, ReorderError> {
        let mut changes = Vec::new();
        for index in 0..self.names.len() {
            let Some(value) = self.wanted[index].clone() else {
                continue;
            };
            if self.numbers[index].as_ref() == Some(&value) {
                continue;
            }
            let Some(document) = self.documents[index].take() else {
                continue;
            };
            let name = &self.names[index];
            changes.push(renumbered(
                &self.dir,
                name,
                self.label(name),
                document,
                &value,
            )?);
        }
        Ok(changes)
    }

    /// Renames the files of the book and notes the steps in `steps`.
    fn rename(&self, steps: &mut Vec<Step>) -> Result<(), ReorderError> {
        let mut done = Vec::new();
        let result = rename_all(&self.dir, &self.renames, &mut done);
        steps.extend(done.into_iter().map(|(from, to)| Step {
            label: self.label(&to),
            from: (Rc::clone(&self.dir), from),
            to: (Rc::clone(&self.dir), to),
        }));
        result
    }
}

/// Moves the chapter `file` of the book `from_book` of the series at `root` into the book
/// `to_book`, before place `at` (from 0) of its chapters `seen`, `None` for the end: behind
/// its last chapter with a number in the file name. `seen` are the file names the outline
/// shows: with others by now, `at` would mean another place, and nothing is moved.
///
/// # Errors
///
/// See [`ReorderError`]. Only [`ReorderError::Partial`] leaves anything changed.
pub fn move_chapter(
    root: &Path,
    (from_book, file): (&str, &str),
    to_book: &str,
    seen: &[String],
    at: Option<usize>,
) -> Result<ChapterMove, ReorderError> {
    move_chapter_with(root, (from_book, file), (to_book, seen, at), &mut |_| {})
}

/// [`move_chapter`], calling `between` at every [`Stage`]; for tests.
///
/// # Errors
///
/// As [`move_chapter`].
#[doc(hidden)]
pub fn move_chapter_with(
    root: &Path,
    (from_book, file): (&str, &str),
    (to_book, seen, at): (&str, &[String], Option<usize>),
    between: &mut dyn FnMut(Stage),
) -> Result<ChapterMove, ReorderError> {
    let mut leaving = Side::open(root, from_book)?;
    let mut coming = Side::open(root, to_book)?;
    check_two_books(&leaving, &coming)?;
    between(Stage::Listed);
    if coming.names != seen {
        return Err(ReorderError::Changed);
    }
    let plan = plan_move(&leaving.names, file, &coming.names, at)?;
    let moved = position(&leaving.names, file)?;
    leaving.read();
    coming.read();
    (leaving.wanted, coming.wanted) =
        plan_numbers(&leaving.numbers, moved, &coming.numbers, plan.at);
    leaving.renames.clone_from(&plan.from);
    coming.renames.clone_from(&plan.to);

    let mut numbers = Vec::new();
    for side in [&leaving, &coming] {
        for (index, name) in side.names.iter().enumerate() {
            let (Some(before), Some(after)) = (&side.numbers[index], &side.wanted[index]) else {
                continue;
            };
            if before == after {
                continue;
            }
            let (book, file) = if side.folder == from_book && index == moved {
                (to_book, plan.file.as_str())
            } else {
                (side.folder, side.new_name(name))
            };
            numbers.push(NumberChange {
                book: book.to_owned(),
                file: file.to_owned(),
                before: before.clone(),
                after: after.clone(),
            });
        }
    }
    let (from_files, to_files) = order_after(&leaving, &coming, file, &plan.file);
    let (sources, renumbered) = carry_out(
        root,
        [&mut leaving, &mut coming],
        (file, &plan.file),
        &[],
        between,
    )?;
    Ok(ChapterMove {
        from_book: from_book.to_owned(),
        from_file: file.to_owned(),
        to_book: to_book.to_owned(),
        to_file: plan.file,
        from_renames: plan.from,
        to_renames: plan.to,
        from_files,
        to_files,
        numbers,
        sources_changed: sources.changed,
        sources_kept: sources.kept,
        sources_found: sources.found,
        renumbered,
    })
}

/// Takes the move `done` back: every file gets its name and its number in `kapitel` from
/// before, and the sources follow. What was written into the chapters since stays.
///
/// # Errors
///
/// [`ReorderError::Changed`] if one of the books has other chapters than the move left,
/// [`ReorderError::ChangedOnDisk`] if a chapter has another number, else see
/// [`ReorderError`]. Only [`ReorderError::Partial`] leaves anything changed.
pub fn undo_move_chapter(root: &Path, done: &ChapterMove) -> Result<MoveUndone, ReorderError> {
    undo_move_chapter_with(root, done, &mut |_| {})
}

/// [`undo_move_chapter`], calling `between` at every [`Stage`]; for tests.
///
/// # Errors
///
/// As [`undo_move_chapter`].
#[doc(hidden)]
pub fn undo_move_chapter_with(
    root: &Path,
    done: &ChapterMove,
    between: &mut dyn FnMut(Stage),
) -> Result<MoveUndone, ReorderError> {
    // The names from before come from the record alone, no folder has them now.
    let named_before = done.from_renames.iter().chain(&done.to_renames);
    if !named_before
        .map(|(old, _)| old)
        .chain([&done.from_file])
        .all(|name| is_plain_name(name) && is_chapter_name(name))
    {
        return Err(ReorderError::Changed);
    }
    let mut leaving = Side::open(root, &done.to_book)?;
    let mut coming = Side::open(root, &done.from_book)?;
    check_two_books(&leaving, &coming)?;
    between(Stage::Listed);
    if leaving.names != done.to_files || coming.names != done.from_files {
        return Err(ReorderError::Changed);
    }
    let back = |renames: &[(String, String)]| -> Vec<(String, String)> {
        renames
            .iter()
            .map(|(old, new)| (new.clone(), old.clone()))
            .collect()
    };
    leaving.renames = back(&done.to_renames);
    coming.renames = back(&done.from_renames);
    leaving.read();
    coming.read();
    for change in &done.numbers {
        let side = if change.book == leaving.folder {
            &mut leaving
        } else {
            &mut coming
        };
        let index = position(&side.names, &change.file)?;
        if side.numbers[index].as_ref() != Some(&change.after) {
            return Err(ReorderError::ChangedOnDisk(side.label(&change.file)));
        }
        side.wanted[index] = Some(change.before.clone());
    }
    let left: Vec<KeptSource> = done
        .sources_kept
        .iter()
        .chain(&done.sources_found)
        .cloned()
        .collect();
    let (sources, renumbered) = carry_out(
        root,
        [&mut leaving, &mut coming],
        (&done.to_file, &done.from_file),
        &left,
        between,
    )?;
    Ok(MoveUndone {
        sources_kept: sources.kept,
        renumbered,
    })
}

/// Checks that the sides are two books: two names can mean one folder where the file
/// system ignores case.
fn check_two_books(a: &Side<'_>, b: &Side<'_>) -> Result<(), ReorderError> {
    match a.dir.is_same_folder(&b.dir) {
        Ok(false) => Ok(()),
        Ok(true) => Err(ReorderError::Changed),
        Err(e) => Err(ReorderError::Read(format!(
            "Der Ordner „manuskript“ ist nicht lesbar ({e})."
        ))),
    }
}

fn position(names: &[String], file: &str) -> Result<usize, ReorderError> {
    names
        .iter()
        .position(|name| name == file)
        .ok_or(ReorderError::Changed)
}

/// The file names of both books after the change, in their order; `file` of `leaving` is
/// `to` in `coming` then.
fn order_after(
    leaving: &Side<'_>,
    coming: &Side<'_>,
    file: &str,
    to: &str,
) -> (Vec<String>, Vec<String>) {
    let list = |side: &Side<'_>, more: Option<&str>| {
        let mut names: Vec<String> = side
            .names
            .iter()
            .filter(|name| side.folder != leaving.folder || *name != file)
            .map(|name| side.new_name(name).to_owned())
            .chain(more.map(str::to_owned))
            .collect();
        names.sort_by(|a, b| natural(a, b));
        names
    };
    (list(leaving, None), list(coming, Some(to)))
}

/// Writes the change planned in both sides: the entries of the almanac, the numbers, then
/// the names. `coming` makes room first, then the chapter `file` goes there as `to`, then
/// `leaving` closes up. If a step fails, the steps before it are taken back. Returns with
/// the sources the chapters written anew.
fn carry_out(
    root: &Path,
    [leaving, coming]: [&mut Side<'_>; 2],
    (file, to): (&str, &str),
    left: &[KeptSource],
    between: &mut dyn FnMut(Stage),
) -> Result<(SourcePlan, Vec<Renumbered>), ReorderError> {
    let moved = position(&leaving.names, file)?;
    check_new_names(&leaving.dir, &leaving.renames, Some(file), None)?;
    check_new_names(&coming.dir, &coming.renames, None, Some(to))?;
    let sources = {
        let (from, there) = numbers_of(leaving, coming, moved, to);
        plan_sources(root, &[from.borrowed(), there.borrowed()], left)?
    };
    let mut changes = leaving.renumbered()?;
    changes.extend(coming.renumbered()?);

    between(Stage::Planned);
    check_change_folders(&[&leaving.dir, &coming.dir], &sources.changes)?;
    let mut saved: Vec<&FileChange> = Vec::new();
    let mut times = Vec::new();
    for change in sources.changes.iter().chain(&changes) {
        match change.save_after() {
            Ok(changed) => times.push((change, changed)),
            Err(e) => return Err(take_back_steps(e, &saved, &[])),
        }
        saved.push(change);
    }
    between(Stage::Saved);
    let mut steps = Vec::new();
    let result = coming
        .rename(&mut steps)
        .and_then(|()| hand_over(leaving, file, coming, to, &mut steps))
        .and_then(|()| leaving.rename(&mut steps));
    if let Err(e) = result {
        return Err(take_back_steps(e, &saved, &steps));
    }
    let renumbered = renumbered_times(&times, |change| {
        if Rc::ptr_eq(&change.dir, &coming.dir) {
            (
                coming.folder.to_owned(),
                coming.new_name(&change.name).to_owned(),
            )
        } else if change.name == file {
            (coming.folder.to_owned(), to.to_owned())
        } else {
            (
                leaving.folder.to_owned(),
                leaving.new_name(&change.name).to_owned(),
            )
        }
    });
    Ok((sources, renumbered))
}

/// Renames the chapter `file` of `leaving` to `to` in `coming`.
fn hand_over(
    leaving: &Side<'_>,
    file: &str,
    coming: &Side<'_>,
    to: &str,
    steps: &mut Vec<Step>,
) -> Result<(), ReorderError> {
    leaving
        .dir
        .rename_exclusive_into(file, &coming.dir, to)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                ReorderError::Taken(to.to_owned())
            } else {
                ReorderError::Write(format!(
                    "„{}“ ließ sich nicht in den anderen Band verschieben ({e}).",
                    leaving.label(file)
                ))
            }
        })?;
    steps.push(Step {
        label: coming.label(to),
        from: (Rc::clone(&leaving.dir), file.to_owned()),
        to: (Rc::clone(&coming.dir), to.to_owned()),
    });
    Ok(())
}

/// The chapters of a book before and after the move with their numbers, every chapter
/// named by its book and file name before.
struct Numbers<'a> {
    folder: &'a str,
    before: Vec<(Option<&'a str>, String)>,
    after: Vec<(Option<&'a str>, String)>,
}

impl Numbers<'_> {
    fn borrowed(&self) -> BookNumbers<'_> {
        BookNumbers {
            folder: self.folder,
            before: self
                .before
                .iter()
                .map(|(n, id)| (*n, id.as_str()))
                .collect(),
            after: self.after.iter().map(|(n, id)| (*n, id.as_str())).collect(),
        }
    }
}

fn numbers_of<'a>(
    leaving: &'a Side<'_>,
    coming: &'a Side<'_>,
    moved: usize,
    to: &'a str,
) -> (Numbers<'a>, Numbers<'a>) {
    let list = |side: &'a Side<'_>| {
        let is_moved = |index: usize| side.folder == leaving.folder && index == moved;
        let ids: Vec<String> = side.names.iter().map(|name| side.label(name)).collect();
        let before = side
            .numbers
            .iter()
            .map(Option::as_deref)
            .zip(ids.iter().cloned())
            .collect();
        let after: Vec<(&str, Option<&str>, String)> = ids
            .iter()
            .enumerate()
            .filter(|(index, _)| !is_moved(*index))
            .map(|(index, id)| {
                let name = side.new_name(&side.names[index]);
                (name, side.wanted[index].as_deref(), id.clone())
            })
            .collect();
        (before, after)
    };
    // The first of two chapters with the same number counts, so the order matters.
    let numbers = |folder: &'a str,
                   before: Vec<(Option<&'a str>, String)>,
                   mut after: Vec<(&'a str, Option<&'a str>, String)>| {
        after.sort_by(|a, b| natural(a.0, b.0));
        Numbers {
            folder,
            before,
            after: after.into_iter().map(|(_, n, id)| (n, id)).collect(),
        }
    };
    let (before_from, after_from) = list(leaving);
    let (before_to, mut after_to) = list(coming);
    after_to.push((
        to,
        leaving.wanted[moved].as_deref(),
        leaving.label(&leaving.names[moved]),
    ));
    (
        numbers(leaving.folder, before_from, after_from),
        numbers(coming.folder, before_to, after_to),
    )
}

#[cfg(test)]
mod tests {
    use super::{MoveNames, ReorderError, plan_move, plan_numbers};

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|&n| n.to_owned()).collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|&(a, b)| (a.to_owned(), b.to_owned()))
            .collect()
    }

    fn plan(
        source: &[&str],
        file: &str,
        target: &[&str],
        at: impl Into<Option<usize>>,
    ) -> Result<MoveNames, ReorderError> {
        plan_move(&names(source), file, &names(target), at.into())
    }

    const SOURCE: [&str; 4] = [
        "00-prolog.md",
        "01-ankunft.md",
        "02-abschied.md",
        "03-flut.md",
    ];

    #[test]
    fn the_source_closes_up_and_the_target_makes_room() {
        let closed = pairs(&[("03-flut.md", "02-flut.md")]);
        for (at, file, to) in [
            (
                0,
                "01-abschied.md",
                vec![("01-ebbe.md", "02-ebbe.md"), ("02-sturm.md", "03-sturm.md")],
            ),
            (1, "02-abschied.md", vec![("02-sturm.md", "03-sturm.md")]),
            (2, "03-abschied.md", vec![]),
        ] {
            assert_eq!(
                plan(
                    &SOURCE,
                    "02-abschied.md",
                    &["01-ebbe.md", "02-sturm.md"],
                    at
                ),
                Ok(MoveNames {
                    file: file.into(),
                    at,
                    from: closed.clone(),
                    to: pairs(&to),
                }),
                "{at}"
            );
        }
    }

    #[test]
    fn an_empty_book_keeps_the_name_and_gaps_stay_at_their_places() {
        assert_eq!(
            plan(&["01-a.md", "05-b.md", "9-c.md"], "01-a.md", &[], 0),
            Ok(MoveNames {
                file: "01-a.md".into(),
                at: 0,
                from: pairs(&[("05-b.md", "01-b.md"), ("9-c.md", "05-c.md")]),
                to: vec![],
            })
        );
        // The number behind the last one is written like that one.
        for (last, next) in [
            ("7-x.md", "8-a.md"),
            ("009-x.md", "010-a.md"),
            ("99-x.md", "100-a.md"),
        ] {
            let plan = plan(&["01-a.md"], "01-a.md", &[last], 1).expect("plan");
            assert_eq!(plan.file, next);
            assert_eq!((plan.from, plan.to), (vec![], vec![]));
        }
    }

    #[test]
    fn chapters_without_a_number_stay_and_the_others_close_up() {
        let moved = |file: &str, at, from: &[(&str, &str)], to: &[(&str, &str)]| {
            Ok(MoveNames {
                file: file.into(),
                at,
                from: pairs(from),
                to: pairs(to),
            })
        };
        // In the book the chapter leaves, before and behind the numbers.
        assert_eq!(
            plan(
                &["(motto).md", "01-a.md", "02-b.md", "anhang.md"],
                "01-a.md",
                &[],
                0
            ),
            moved("01-a.md", 0, &[("02-b.md", "01-b.md")], &[])
        );
        assert_eq!(
            plan(&["01-a.md", "02-b.md", "anhang.md"], "anhang.md", &[], None),
            moved("anhang.md", 0, &[], &[])
        );
        // In the book it comes to.
        let target = ["(motto).md", "01-x.md", "02-y.md", "anhang.md", "dank.md"];
        let into = |at: Option<usize>| plan(&["05-a.md"], "05-a.md", &target, at);
        assert_eq!(
            into(Some(0)),
            Err(ReorderError::NoNumber("(motto).md".into()))
        );
        assert_eq!(
            into(Some(1)),
            moved(
                "01-a.md",
                1,
                &[],
                &[("01-x.md", "02-x.md"), ("02-y.md", "03-y.md")]
            )
        );
        assert_eq!(
            into(Some(2)),
            moved("02-a.md", 2, &[], &[("02-y.md", "03-y.md")])
        );
        assert_eq!(into(Some(3)), moved("03-a.md", 3, &[], &[]));
        assert_eq!(into(None), into(Some(3)));
        assert_eq!(
            into(Some(4)),
            Err(ReorderError::NoNumber("anhang.md".into()))
        );
        assert_eq!(into(Some(5)), Err(ReorderError::NoNumber("dank.md".into())));
        // Without any number there the chapter keeps its name.
        let bare = ["(motto).md", "anhang.md"];
        for at in [None, Some(1)] {
            assert_eq!(
                plan(&["05-a.md"], "05-a.md", &bare, at),
                moved("05-a.md", 1, &[], &[])
            );
        }
        assert_eq!(
            plan(&["05-a.md"], "05-a.md", &bare, 2),
            Err(ReorderError::NoNumber("anhang.md".into()))
        );
    }

    #[test]
    fn what_has_no_clear_place_is_refused() {
        let no_number = |name: &str| Err(ReorderError::NoNumber(name.into()));
        assert_eq!(plan(&SOURCE, "09-x.md", &[], 0), Err(ReorderError::Changed));
        assert_eq!(
            plan(&SOURCE, "03-flut.md", &["01-a.md"], 2),
            Err(ReorderError::Changed)
        );
        assert_eq!(
            plan(&["01-a.md", "b.md"], "b.md", &["01-a.md"], 1),
            no_number("b.md")
        );
        // Without the first one, the two behind it would change places.
        assert_eq!(
            plan(&["01-a.md", "01-b.md", "02-0.md"], "01-a.md", &[], 0),
            Err(ReorderError::Ambiguous)
        );
        // Two chapters with one number: the same name, also in another case, or no order.
        assert_eq!(
            plan(&["01-A.md"], "01-A.md", &["01-a.md", "01-b.md"], 1),
            Err(ReorderError::Taken("01-A.md".into()))
        );
        assert_eq!(
            plan(&["01-0.md"], "01-0.md", &["01-a.md", "01-b.md"], 1),
            Err(ReorderError::Ambiguous)
        );
    }

    #[test]
    fn whole_numbers_close_up_and_go_on() {
        let values = |list: &[&str]| -> Vec<Option<String>> {
            list.iter()
                .map(|v| (*v != "-").then(|| (*v).to_owned()))
                .collect()
        };
        for (source, moved, target, at, from, to) in [
            // The value of the moved chapter stands at its old place.
            (
                vec!["Prolog", "1", "2", "3"],
                2,
                vec!["1", "2"],
                1,
                vec!["Prolog", "1", "2", "2"],
                vec!["1", "3"],
            ),
            (
                vec!["1", "2"],
                0,
                vec!["1", "2"],
                2,
                vec!["3", "1"],
                vec!["1", "2"],
            ),
            (
                vec!["1", "2"],
                0,
                vec!["09", "-"],
                0,
                vec!["09", "1"],
                vec!["10", "-"],
            ),
            (
                vec!["4", "5"],
                0,
                vec!["Prolog", "-"],
                1,
                vec!["4", "4"],
                vec!["Prolog", "-"],
            ),
            (vec!["4", "5"], 0, vec![], 0, vec!["4", "4"], vec![]),
            (
                vec!["Prolog", "1"],
                0,
                vec!["1"],
                0,
                vec!["Prolog", "1"],
                vec!["1"],
            ),
            (vec!["-", "1"], 0, vec!["1"], 1, vec!["-", "1"], vec!["1"]),
            (vec!["1", "2"], 1, vec!["0"], 1, vec!["1", "1"], vec!["0"]),
        ] {
            assert_eq!(
                plan_numbers(&values(&source), moved, &values(&target), at),
                (values(&from), values(&to)),
                "{source:?} {moved} {target:?} {at}"
            );
        }
    }
}
