//! Creates the files of a plan. Every file is written whole under another name first and
//! then gets its name in one step that fails if the name is taken, so no file is ever
//! overwritten and none is left half written. Only on a file system without hard links
//! the file is created under its name at once; a crash in that moment can leave it
//! incomplete. A helper file (`.<name>.<number>.import`) left by a killed import is never
//! read or replaced and can be deleted.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use super::{ImportPlan, ImportReport, PlanStatus};
use crate::entry::EntryKind;
use crate::entry_file::folder_in;
use crate::folder::ALMANAC;

/// The Markdown files of `folder` by name without extension, in small letters.
fn names(folder: &Path) -> io::Result<HashSet<String>> {
    let mut names = HashSet::new();
    for child in fs::read_dir(folder)? {
        let name = child?.file_name();
        if let Some((stem, extension)) = name.to_str().and_then(|f| f.rsplit_once('.'))
            && extension.eq_ignore_ascii_case("md")
        {
            names.insert(stem.to_lowercase());
        }
    }
    Ok(names)
}

/// Most names tried for the helper file of one entry.
const DRAFT_NAMES: u32 = 20;

/// A new, empty helper file in `folder` for the entry `id`. A name that is taken,
/// such as the rest of an import that was killed, is passed over, never opened.
fn draft_file(folder: &Path, id: &str) -> io::Result<(PathBuf, fs::File)> {
    let mut last = None;
    for attempt in 0..DRAFT_NAMES {
        let path = folder.join(format!(".{id}.{}-{attempt}.import", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("kein Name für die Hilfsdatei frei")))
}

/// Creates `path` with `text`; `Ok(false)` if a file of the name is there.
fn create(folder: &Path, path: &Path, id: &str, text: &str) -> io::Result<bool> {
    // The folder was checked when it was opened; it must still be a folder and no link.
    if !fs::symlink_metadata(folder).is_ok_and(|m| m.file_type().is_dir()) {
        return Err(io::Error::other(
            "Der Ordner ist kein Ordner mehr oder eine Verknüpfung",
        ));
    }
    let (draft, mut file) = draft_file(folder, id)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        // Created by this call a moment ago.
        let _ = fs::remove_file(&draft);
        return Err(e);
    }
    let linked = fs::hard_link(&draft, path);
    let _ = fs::remove_file(&draft);
    match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        // A file system without hard links: create the file under its name.
        Err(_) => direct(path, text),
    }
}

/// Creates `path` with `text` without the step in between; `Ok(false)` if it is there.
fn direct(path: &Path, text: &str) -> io::Result<bool> {
    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e),
    };
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    if let Err(e) = written {
        drop(file);
        // Created by this call a moment ago, so nothing of the author goes with it.
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(true)
}

/// Writes the new entries of `plan` into the series folder `root`, in its order, and
/// stops at the first one that cannot be written.
pub(crate) fn write(root: &Path, plan: &ImportPlan) -> ImportReport {
    let mut report = ImportReport {
        created: Vec::new(),
        skipped: Vec::new(),
        failure: None,
    };
    let mut folders: HashMap<EntryKind, (PathBuf, HashSet<String>)> = HashMap::new();
    for entry in plan.entries.iter().filter(|e| e.status == PlanStatus::New) {
        let file = format!("{}.md", entry.id);
        let relative = Path::new(ALMANAC).join(entry.kind.folder()).join(&file);
        let (folder, names) = match folders.entry(entry.kind) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(free) => {
                let opened = folder_in(root, ALMANAC)
                    .and_then(|almanac| folder_in(&almanac, entry.kind.folder()))
                    .map_err(|e| e.to_string())
                    .and_then(|folder| {
                        let names = names(&folder).map_err(|e| {
                            format!("Der Ordner `{}` ist nicht lesbar: {e}.", folder.display())
                        })?;
                        Ok((folder, names))
                    });
                match opened {
                    Ok(opened) => free.insert(opened),
                    Err(reason) => {
                        report.failure = Some(reason);
                        return report;
                    }
                }
            }
        };
        // Also a file that differs only in case: on most Macs it is the same file.
        if !names.insert(entry.id.to_lowercase()) {
            report.skipped.push(relative);
            continue;
        }
        match create(folder, &folder.join(&file), &entry.id, &entry.text) {
            Ok(true) => report.created.push(relative),
            Ok(false) => report.skipped.push(relative),
            Err(e) => {
                report.failure = Some(format!(
                    "`{}` konnte nicht angelegt werden: {e}.",
                    relative.display()
                ));
                return report;
            }
        }
    }
    report
}
