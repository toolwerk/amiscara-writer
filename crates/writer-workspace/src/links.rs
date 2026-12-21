//! Links between the files of the workspace: resolving wikilinks and
//! Markdown links to a file and a place in it, the backlinks of a file,
//! the content of an embed and creating the note a wikilink names.
//!
//! Only entries of the tree count: hidden entries (such as `.obsidian/`
//! or `.trash/`) and ignored ones are never the target of a link, are
//! never read for the index and are never changed. Paths in and out are
//! relative to the root.
//!
//! The backlinks come from an index of the links per Markdown file. It
//! is built on the first call of [`Workspace::backlinks`], in memory
//! only, and kept up to date by `refresh` (added and removed files) and
//! the watcher (changed files). Targets are resolved when asking, so a
//! new or renamed file counts at once. The index reads the files on
//! disk: unsaved text of an open document counts after saving.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering as AtomicOrdering;
use std::sync::{Arc, MutexGuard, PoisonError};

use unicode_normalization::UnicodeNormalization;
use writer_markdown::links::{decode, is_external};
use writer_markdown::{LinkKind, parse};

use crate::search::{in_parallel, read_text, utf16_len};
use crate::tree::{State, is_markdown, natural_cmp};
use crate::{Changes, EntryKind, Workspace, WorkspaceError};

/// How a link names its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkSyntax {
    /// `[[name]]`, `[[name#anchor|alias]]`, `![[name]]`: a file name
    /// anywhere in the workspace.
    Wiki,
    /// `[text](path#anchor)`: a path relative to the document, or to the
    /// root with a leading `/`.
    Markdown,
}

/// A place in a file. `line` counts from 1, `start` and `end` are UTF-16
/// code units within the line, like [`crate::SearchHit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LinkTarget {
    /// File relative to the root.
    pub path: PathBuf,
    /// The heading or block the anchor names; `None` without anchor, if
    /// the anchor is not found or the file cannot be read as text.
    pub place: Option<Place>,
}

/// Kind of a link pointing at a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BacklinkKind {
    /// `[[page]]`.
    WikiLink,
    /// `![[page]]`.
    Embed,
    /// `[text](page.md)`.
    Link,
}

/// A place in another file that links to a file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Backlink {
    /// The file with the link, relative to the root.
    pub path: PathBuf,
    /// Line of the start of the link, from 1.
    pub line: usize,
    /// The whole line, without line ending; shared by the links of the
    /// line.
    pub line_text: Arc<str>,
    /// Start of the link within `line_text`, in UTF-16 code units.
    pub start: usize,
    /// End of the link within `line_text` (at most its end), in UTF-16
    /// code units.
    pub end: usize,
    pub kind: BacklinkKind,
}

/// What an embed `![[target]]` shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Embed {
    /// A Markdown file: its text without front matter, with an anchor
    /// only the section of the heading or the line of the block.
    Note { path: PathBuf, text: String },
    /// Any other file, e.g. an image.
    File { path: PathBuf },
}

/// A link of a file as kept in the index.
#[derive(Debug, Clone)]
pub(crate) struct IndexedLink {
    kind: BacklinkKind,
    target: String,
    line: usize,
    /// Shared by the links of one line.
    line_text: Arc<str>,
    start: usize,
    end: usize,
}

/// Links per Markdown file, relative to the root. Shared, so a question
/// takes a copy of the index and resolves without holding its lock.
pub(crate) type LinkIndex = HashMap<PathBuf, Arc<[IndexedLink]>>;

/// Key for comparing names: composed (NFC, file names on macOS may come
/// decomposed) and in lower case.
pub(crate) fn fold(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

impl Workspace {
    /// Resolves `target` of a link in the file `from`.
    ///
    /// Wiki: the name before the first `#`, without blanks at its edges;
    /// an empty name is `from` itself. A name with `/` must match the end
    /// of the path, otherwise the file name (any file) or the name without
    /// ending (Markdown files), upper and lower case alike. Of several
    /// matches the one in the folder of `from` wins, then the one with the
    /// fewest path parts, then the first in natural order.
    ///
    /// Markdown: `None` for a link with a scheme (`https:`, `mailto:`) or
    /// starting with `//`; only `#anchor` is `from`; otherwise the path is
    /// percent-decoded and taken relative to the folder of `from` (to the
    /// root with a leading `/`). If no file has exactly that path, a file
    /// whose path differs only in upper and lower case counts.
    ///
    /// The anchor is the part after the last `#`: `^id` names the first
    /// line ending in ` ^id`, any other anchor the heading with the same
    /// text (case and runs of blanks ignored) or the same GFM anchor.
    ///
    /// `None` if nothing in the tree matches or the path leaves the root.
    #[must_use]
    pub fn resolve(&self, from: &Path, target: &str, syntax: LinkSyntax) -> Option<LinkTarget> {
        let (path, anchor) = resolve_in(&self.state(), from, target, syntax)?;
        let place = anchor.and_then(|anchor| {
            if !is_markdown(&path) {
                return None;
            }
            let text = read_text(&self.root().join(&path))?;
            find_place(&text, &anchor)
        });
        Some(LinkTarget { path, place })
    }

    /// All places in other Markdown files that link to `path` (wikilinks,
    /// embeds and Markdown links, not images), sorted by file, line and
    /// start. Links of `path` to itself are left out. Files over 32 MiB or
    /// not in UTF-8 are not read.
    #[must_use]
    pub fn backlinks(&self, path: &Path) -> Vec<Backlink> {
        // A copy of the shared lists: changes to the index (also from the
        // main thread) do not wait while the links are resolved.
        let index: Vec<(PathBuf, Arc<[IndexedLink]>)> = {
            let guard = self.link_index();
            let Some(index) = guard.as_ref() else {
                return Vec::new();
            };
            index
                .iter()
                .filter(|(source, _)| source.as_path() != path)
                .map(|(source, links)| (source.clone(), Arc::clone(links)))
                .collect()
        };
        let state = self.state();
        let mut found = Vec::new();
        for (source, links) in &index {
            for link in links.iter() {
                let resolved = match link.kind {
                    BacklinkKind::Link => markdown_target(&state, source, &link.target),
                    BacklinkKind::WikiLink | BacklinkKind::Embed => {
                        wiki_target(&state, source, &link.target)
                    }
                };
                if resolved.is_some_and(|(target, _)| target == path) {
                    found.push(Backlink {
                        path: source.clone(),
                        line: link.line,
                        line_text: Arc::clone(&link.line_text),
                        start: link.start,
                        end: link.end,
                        kind: link.kind,
                    });
                }
            }
        }
        found.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then(a.line.cmp(&b.line))
                .then(a.start.cmp(&b.start))
        });
        found
    }

    /// What the embed `![[target]]` in `from` shows; `None` if the target
    /// is not found or the note cannot be read as text.
    #[must_use]
    pub fn embed(&self, from: &Path, target: &str) -> Option<Embed> {
        let (path, anchor) = wiki_target(&self.state(), from, target)?;
        if !is_markdown(&path) {
            return Some(Embed::File { path });
        }
        let text = read_text(&self.root().join(&path))?;
        let text = note_text(&text, anchor.as_deref());
        Some(Embed::Note { path, text })
    }

    /// Creates the note a wikilink `[[target]]` in `from` names, next to
    /// `from`, and returns its path relative to the root.
    ///
    /// The anchor is dropped; a name without Markdown ending gets `.md`.
    /// A name with `/` creates the folders on the way. If the file exists
    /// already, its path comes back without error.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] if the name is empty, absolute,
    /// contains `..` or a part starting with `.` or ends in another file
    /// ending (such as `.png`), or if a folder on the way is not part of
    /// the tree (e.g. a link to a folder); [`WorkspaceError::Exists`] if a folder has
    /// that path; [`WorkspaceError::Write`] if it cannot be created.
    pub fn create_note(&self, from: &Path, target: &str) -> Result<PathBuf, WorkspaceError> {
        let name = target.split('#').next().unwrap_or_default().trim();
        if name.is_empty() || name.starts_with('/') || name.contains(['\\', '\0']) {
            return Err(WorkspaceError::InvalidName);
        }
        let mut rel = from.parent().map(Path::to_path_buf).unwrap_or_default();
        for part in name.split('/') {
            let part = part.trim();
            if part.is_empty() || part.starts_with('.') {
                return Err(WorkspaceError::InvalidName);
            }
            rel.push(part);
        }
        if !is_markdown(&rel) {
            if has_file_ending(&rel) {
                return Err(WorkspaceError::InvalidName);
            }
            let mut file = rel.into_os_string();
            file.push(".md");
            rel = PathBuf::from(file);
        }
        let plain = rel.components().all(|part| match part {
            Component::Normal(name) => !name.to_string_lossy().starts_with('.'),
            _ => false,
        });
        if !plain {
            return Err(WorkspaceError::InvalidName);
        }
        // Every folder on the way that exists must be one of the tree: a
        // link to a folder (left out of the tree) could lead out of the root.
        let mut prefix = PathBuf::new();
        if let Some(parent) = rel.parent() {
            for part in parent.components() {
                prefix.push(part);
                let on_disk = fs::symlink_metadata(self.root().join(&prefix));
                match on_disk {
                    Err(e) if e.kind() == ErrorKind::NotFound => break,
                    Ok(meta)
                        if meta.is_dir()
                            && self.state().kind(&prefix) == Some(EntryKind::Folder) => {}
                    _ => return Err(WorkspaceError::InvalidName),
                }
            }
        }
        let full = self.root().join(&rel);
        if fs::symlink_metadata(&full).is_ok_and(|meta| !meta.is_file()) {
            return Err(WorkspaceError::Exists);
        }
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| WorkspaceError::Write(e.to_string()))?;
        }
        match OpenOptions::new().write(true).create_new(true).open(&full) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(WorkspaceError::Write(e.to_string())),
        }
        self.refresh_after_change();
        Ok(rel)
    }

    /// The image at `path` (relative to the root, `/` between the parts)
    /// as a canonical path ready to be read, for the editor surface:
    /// previews and embeds of a document in the workspace.
    ///
    /// `None` unless `path` names a file with an image ending inside the
    /// root; a part starting with `.` (hidden), `..` and empty parts are
    /// refused, and so is a link leading out of the root.
    #[must_use]
    pub fn image_file(&self, path: &str) -> Option<PathBuf> {
        let mut rel = PathBuf::new();
        for part in path.split('/') {
            if part.is_empty() || part == "." || part == ".." || part.starts_with('.') {
                return None;
            }
            rel.push(part);
        }
        // Asked on disk, not in the tree: an image saved a moment ago is
        // there before the watcher reports it, and ignored folders count
        // like next to a document without folder.
        if !writer_core::is_image(&rel) {
            return None;
        }
        let file = fs::canonicalize(self.root().join(&rel)).ok()?;
        (file.starts_with(self.root()) && file.is_file()).then_some(file)
    }

    /// The index, built on first use. The files are read without holding
    /// the lock, so `refresh` (also after an own change on the main
    /// thread) never waits for the first reading of a large folder. If the
    /// tree changed meanwhile, the reading starts again (at most three
    /// times, then the last one counts and the watcher brings it up to date).
    fn link_index(&self) -> MutexGuard<'_, Option<LinkIndex>> {
        let lock = || {
            self.inner
                .links
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        for attempt in 0..3 {
            let before = self.inner.tree_changes.load(AtomicOrdering::SeqCst);
            {
                let index = lock();
                if index.is_some() {
                    return index;
                }
            }
            let built = self.read_index();
            let mut index = lock();
            if index.is_some() {
                return index;
            }
            if attempt == 2 || before == self.inner.tree_changes.load(AtomicOrdering::SeqCst) {
                *index = Some(built);
                return index;
            }
        }
        lock()
    }

    fn read_index(&self) -> LinkIndex {
        let files = self.markdown_files();
        let root = self.root();
        let parts = in_parallel(&files, |chunk| {
            let found: Vec<_> = chunk
                .iter()
                .filter_map(|rel| Some((rel.clone(), file_links(&root.join(rel))?)))
                .collect();
            (found, 0)
        });
        parts.into_iter().flat_map(|(found, _)| found).collect()
    }

    /// Takes added and removed files into a built index.
    pub(crate) fn index_tree_changes(&self, changes: &Changes) {
        self.inner.tree_changes.fetch_add(1, AtomicOrdering::SeqCst);
        if !self.has_link_index() {
            return;
        }
        let added: Vec<PathBuf> = changes
            .added
            .iter()
            .filter(|path| is_markdown(path))
            .cloned()
            .collect();
        let read = self.read_files(&added);
        let mut guard = self
            .inner
            .links
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(index) = guard.as_mut() else { return };
        for path in &changes.removed {
            index.remove(path);
        }
        store(index, read);
    }

    /// Drops the index after lost events: it is read anew on the next
    /// question, so no file keeps links it no longer has.
    pub(crate) fn forget_link_index(&self) {
        self.inner.tree_changes.fetch_add(1, AtomicOrdering::SeqCst);
        *self
            .inner
            .links
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Reads changed files into a built index anew.
    pub(crate) fn index_modified(&self, modified: &[PathBuf]) {
        self.inner.tree_changes.fetch_add(1, AtomicOrdering::SeqCst);
        if !self.has_link_index() {
            return;
        }
        let read = self.read_files(modified);
        let mut guard = self
            .inner
            .links
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(index) = guard.as_mut() {
            store(index, read);
        }
    }

    fn has_link_index(&self) -> bool {
        self.inner
            .links
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// The links of `paths`, read without holding the lock of the index;
    /// `None` for a path that is no Markdown file of the tree (any more)
    /// or cannot be read as text.
    fn read_files(&self, paths: &[PathBuf]) -> Vec<(PathBuf, Option<Arc<[IndexedLink]>>)> {
        let root = self.root();
        paths
            .iter()
            .map(|path| {
                let markdown = self.state().kind(path) == Some(EntryKind::Markdown);
                let links = markdown.then(|| file_links(&root.join(path))).flatten();
                (path.clone(), links)
            })
            .collect()
    }
}

/// The links of the file at `path`; `None` if it cannot be read as text.
fn file_links(path: &Path) -> Option<Arc<[IndexedLink]>> {
    Some(text_links(&read_text(path)?).into())
}

/// Takes files read by [`Workspace::read_files`] into the index.
fn store(index: &mut LinkIndex, read: Vec<(PathBuf, Option<Arc<[IndexedLink]>>)>) {
    for (path, links) in read {
        match links {
            Some(links) => {
                index.insert(path, links);
            }
            None => {
                index.remove(&path);
            }
        }
    }
}

/// Wikilinks, embeds and Markdown links of `text` (without byte order
/// mark), in document order.
fn text_links(text: &str) -> Vec<IndexedLink> {
    let mut cursor = LineCursor::new(text);
    parse(text)
        .links
        .into_iter()
        .filter_map(|link| {
            let kind = match link.kind {
                LinkKind::WikiLink => BacklinkKind::WikiLink,
                LinkKind::Embed => BacklinkKind::Embed,
                LinkKind::Link => BacklinkKind::Link,
                LinkKind::Image => return None,
            };
            let (place, line_text) = cursor.place(link.pos.bytes.start, link.pos.bytes.end);
            Some(IndexedLink {
                kind,
                target: link.target,
                line: place.line,
                line_text,
                start: place.start,
                end: place.end,
            })
        })
        .collect()
}

/// Line and UTF-16 range within the line of byte ranges of a text, asked
/// in the order of their starts: every part of the text is read only once,
/// and ranges in the same line share its text.
pub(crate) struct LineCursor<'a> {
    text: &'a str,
    /// Number of the current line, from 1.
    line: usize,
    line_start: usize,
    /// Start of the following line, past the end for the last one.
    next_start: usize,
    /// The current line, without line ending.
    line_text: Arc<str>,
    /// Byte in the current line up to which `units` counts.
    at: usize,
    /// UTF-16 code units between `line_start` and `at`.
    units: usize,
}

impl<'a> LineCursor<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let (next_start, line_text) = read_line(text, 0);
        LineCursor {
            text,
            line: 1,
            line_start: 0,
            next_start,
            line_text,
            at: 0,
            units: 0,
        }
    }

    /// Place and line of the bytes `start..end`; the end stops at the end
    /// of the line. `start` is never before that of the call before.
    pub(crate) fn place(&mut self, start: usize, end: usize) -> (Place, Arc<str>) {
        let start = floor_char(self.text, start.min(self.text.len()));
        let end = floor_char(self.text, end.clamp(start, self.text.len()));
        while self.next_start <= start {
            self.line += 1;
            self.line_start = self.next_start;
            (self.next_start, self.line_text) = read_line(self.text, self.line_start);
            (self.at, self.units) = (self.line_start, 0);
        }
        let content_end = self.line_start + self.line_text.len();
        let from = start.min(content_end);
        self.units += utf16_len(&self.text[self.at..from]);
        self.at = from;
        let to = end.min(content_end).max(from);
        let place = Place {
            line: self.line,
            start: self.units,
            end: self.units + utf16_len(&self.text[from..to]),
        };
        (place, Arc::clone(&self.line_text))
    }
}

/// Start of the line after the one at `start` (past the end of the text for
/// the last line) and that line without line ending.
fn read_line(text: &str, start: usize) -> (usize, Arc<str>) {
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let line = &text[start..end];
    (end + 1, line.strip_suffix('\r').unwrap_or(line).into())
}

fn floor_char(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// File and anchor of the link `target` in `from` against the tree
/// `state` (rules at [`Workspace::resolve`]), also a tree that is not the
/// current one.
pub(crate) fn resolve_in(
    state: &State,
    from: &Path,
    target: &str,
    syntax: LinkSyntax,
) -> Option<(PathBuf, Option<String>)> {
    match syntax {
        LinkSyntax::Wiki => wiki_target(state, from, target),
        LinkSyntax::Markdown => markdown_target(state, from, target),
    }
}

/// Name and anchor of a wikilink target: the name before the first `#`
/// and the part after the last `#`, both without blanks at the edges; an
/// empty anchor is none.
fn split_wiki(target: &str) -> (&str, Option<String>) {
    match target.split_once('#') {
        Some((name, rest)) => {
            let anchor = rest.rsplit('#').next().unwrap_or_default().trim();
            (name.trim(), (!anchor.is_empty()).then(|| anchor.to_owned()))
        }
        None => (target.trim(), None),
    }
}

/// File and anchor of a wikilink in `from` (rules at [`Workspace::resolve`]).
fn wiki_target(state: &State, from: &Path, target: &str) -> Option<(PathBuf, Option<String>)> {
    let (name, anchor) = split_wiki(target);
    if name.is_empty() {
        return is_file(state, from).then(|| (from.to_path_buf(), anchor));
    }
    let key = fold(name.trim_start_matches('/'));
    let (folder, last) = key.rsplit_once('/').unwrap_or(("", key.as_str()));
    let folder = folder.trim_end_matches('/');
    let home = from.parent().unwrap_or(Path::new(""));
    let best = state
        .named(last)
        .iter()
        .filter(|path| folder.is_empty() || in_folder_path(path, folder))
        .min_by(|a, b| {
            let near = |p: &PathBuf| p.parent().unwrap_or(Path::new("")) != home;
            near(a)
                .cmp(&near(b))
                .then_with(|| a.components().count().cmp(&b.components().count()))
                .then_with(|| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()))
                .then_with(|| a.cmp(b))
        })?;
    Some((best.clone(), anchor))
}

/// `true` if the folder of `path` ends with the folded parts `folder`.
fn in_folder_path(path: &Path, folder: &str) -> bool {
    let parent: Vec<String> = path
        .parent()
        .unwrap_or(Path::new(""))
        .components()
        .map(|part| fold(&part.as_os_str().to_string_lossy()))
        .collect();
    let wanted: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    parent.len() >= wanted.len()
        && parent[parent.len() - wanted.len()..]
            .iter()
            .zip(&wanted)
            .all(|(have, want)| have == want)
}

/// File and anchor of a Markdown link in `from` (rules at [`Workspace::resolve`]).
fn markdown_target(state: &State, from: &Path, target: &str) -> Option<(PathBuf, Option<String>)> {
    let target = target.trim();
    if target.is_empty() || is_external(target) {
        return None;
    }
    let (path, anchor) = match target.split_once('#') {
        Some((path, anchor)) => (path, Some(decode(anchor)).filter(|a| !a.is_empty())),
        None => (target, None),
    };
    let path = decode(path.split_once('?').map_or(path, |(path, _)| path));
    if path.is_empty() {
        return is_file(state, from).then(|| (from.to_path_buf(), anchor));
    }
    let base = if path.starts_with('/') {
        PathBuf::new()
    } else {
        from.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let mut joined = base;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if !joined.pop() {
                    return None;
                }
            }
            part => joined.push(part),
        }
    }
    if is_file(state, &joined) {
        return Some((joined, anchor));
    }
    // Without exact match: the same path ignoring case, looked up by the
    // folded name instead of walking the whole tree.
    let wanted = fold(&joined.to_string_lossy());
    let name = fold(&joined.file_name()?.to_string_lossy());
    let mut matches: Vec<&PathBuf> = state
        .named(&name)
        .iter()
        .filter(|path| fold(&path.to_string_lossy()) == wanted)
        .collect();
    matches.sort();
    matches.dedup();
    matches.first().map(|path| ((*path).clone(), anchor))
}

fn is_file(state: &State, path: &Path) -> bool {
    state
        .kind(path)
        .is_some_and(|kind| kind != EntryKind::Folder)
}

/// Endings of files that are no note, lower case: a wikilink naming one
/// of them is not created as `<name>.md`.
const OTHER_ENDINGS: [&str; 34] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "heic", "tif", "tiff", "bmp", "pdf", "txt",
    "csv", "json", "html", "htm", "xml", "yaml", "yml", "toml", "canvas", "mp3", "mp4", "mov",
    "wav", "m4a", "webm", "zip", "docx", "xlsx", "pptx", "odt", "epub",
];

/// `true` if the name ends like a file of another kind (`Bild.png`), not
/// for a dot inside a name (`Version 1.2`, `Kapitel 1.a`).
fn has_file_ending(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| OTHER_ENDINGS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Collapses runs of whitespace and folds the case.
fn heading_key(text: &str) -> String {
    fold(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The place `anchor` names in `text` (rules at [`Workspace::resolve`]).
fn find_place(text: &str, anchor: &str) -> Option<Place> {
    if let Some(id) = anchor.strip_prefix('^') {
        let (start, end) = block_line(text, id)?;
        return Some(LineCursor::new(text).place(start, end).0);
    }
    let key = heading_key(anchor);
    let heading = parse(text)
        .headings
        .into_iter()
        .find(|h| heading_key(&h.text) == key || h.anchor == anchor)?;
    let bytes = heading.pos.bytes;
    Some(LineCursor::new(text).place(bytes.start, bytes.end).0)
}

/// Bytes of the first line ending in ` ^id` (blanks after it allowed),
/// without line ending.
fn block_line(text: &str, id: &str) -> Option<(usize, usize)> {
    if id.is_empty() {
        return None;
    }
    let marker = format!(" ^{id}");
    let mut start = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        if line.trim_end().ends_with(&marker) {
            return Some((start, start + line.len()));
        }
        start += raw.len();
    }
    None
}

/// Text an embed of a note shows: without front matter; with `^id` the
/// line of the block without the marker, with another anchor the section
/// of the heading. An anchor that is not found shows the whole note.
fn note_text(text: &str, anchor: Option<&str>) -> String {
    let model = parse(text);
    let body_start = model
        .front_matter
        .as_ref()
        .map_or(0, |front| front.pos.bytes.end.min(text.len()));
    let body = text.get(body_start..).unwrap_or_default();
    let whole = || body.trim_start_matches(['\n', '\r']).to_owned();
    let Some(anchor) = anchor else {
        return whole();
    };
    if let Some(id) = anchor.strip_prefix('^') {
        return match block_line(text, id) {
            Some((start, end)) => {
                let line = text[start..end].trim_end();
                line.strip_suffix(&format!("^{id}"))
                    .unwrap_or(line)
                    .trim_end()
                    .to_owned()
            }
            None => whole(),
        };
    }
    let key = heading_key(anchor);
    match model
        .headings
        .iter()
        .find(|h| heading_key(&h.text) == key || h.anchor == anchor)
    {
        Some(heading) => text
            .get(heading.section.bytes.start..heading.section.bytes.end)
            .unwrap_or_default()
            .trim_end()
            .to_owned(),
        None => whole(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{TempDir, assert_linear_time};
    use std::time::SystemTime;

    fn open(dir: &TempDir) -> Workspace {
        Workspace::open(dir.path()).expect("open")
    }

    fn wiki(ws: &Workspace, from: &str, target: &str) -> Option<String> {
        ws.resolve(Path::new(from), target, LinkSyntax::Wiki)
            .map(|t| t.path.to_string_lossy().into_owned())
    }

    fn md(ws: &Workspace, from: &str, target: &str) -> Option<String> {
        ws.resolve(Path::new(from), target, LinkSyntax::Markdown)
            .map(|t| t.path.to_string_lossy().into_owned())
    }

    #[test]
    fn wiki_name_matches_stem_or_file_name_without_case() {
        let dir = TempDir::new("links-names");
        dir.write("Index.md", "");
        dir.write("Notizen/Kapitel 1.md", "");
        dir.write("Bilder/Foto.PNG", "");
        let ws = open(&dir);
        assert_eq!(
            wiki(&ws, "Index.md", "kapitel 1").as_deref(),
            Some("Notizen/Kapitel 1.md")
        );
        assert_eq!(
            wiki(&ws, "Index.md", " Kapitel 1.md ").as_deref(),
            Some("Notizen/Kapitel 1.md")
        );
        assert_eq!(
            wiki(&ws, "Index.md", "foto.png").as_deref(),
            Some("Bilder/Foto.PNG")
        );
        // Only Markdown files match without ending.
        assert_eq!(wiki(&ws, "Index.md", "Foto"), None);
        assert_eq!(wiki(&ws, "Index.md", "Fehlt"), None);
    }

    #[test]
    fn wiki_name_in_composed_and_decomposed_form() {
        let dir = TempDir::new("links-nfc");
        dir.write("U\u{308}bersicht.md", "");
        let ws = open(&dir);
        assert!(wiki(&ws, "", "\u{dc}bersicht").is_some());
    }

    #[test]
    fn wiki_several_matches_prefer_own_folder_then_short_path() {
        let dir = TempDir::new("links-several");
        dir.write("a/b/Seite.md", "");
        dir.write("c/Seite.md", "");
        dir.write("z/Seite.md", "");
        dir.write("a/b/Von.md", "");
        dir.write("x/Von.md", "");
        let ws = open(&dir);
        assert_eq!(
            wiki(&ws, "a/b/Von.md", "Seite").as_deref(),
            Some("a/b/Seite.md")
        );
        assert_eq!(
            wiki(&ws, "x/Von.md", "Seite").as_deref(),
            Some("c/Seite.md")
        );
        assert_eq!(
            wiki(&ws, "x/Von.md", "b/Seite").as_deref(),
            Some("a/b/Seite.md")
        );
        assert_eq!(
            wiki(&ws, "x/Von.md", "A/B/Seite").as_deref(),
            Some("a/b/Seite.md")
        );
        assert_eq!(wiki(&ws, "x/Von.md", "q/Seite"), None);
    }

    #[test]
    fn wiki_empty_name_is_the_document_itself() {
        let dir = TempDir::new("links-self");
        dir.write("Seite.md", "# Eins\n\n## Zwei\n");
        let ws = open(&dir);
        let target = ws
            .resolve(Path::new("Seite.md"), "#Zwei", LinkSyntax::Wiki)
            .expect("self");
        assert_eq!(target.path, Path::new("Seite.md"));
        assert_eq!(
            target.place,
            Some(Place {
                line: 3,
                start: 0,
                end: 7
            })
        );
    }

    #[test]
    fn anchors_heading_text_gfm_anchor_and_block_id() {
        let dir = TempDir::new("links-anchors");
        dir.write(
            "Ziel.md",
            "---\ntitel: x\n---\n# Start\n\n## Das   Ziel\nText\nEin Block ^abc12\nmehr\n",
        );
        dir.write("Von.md", "");
        let ws = open(&dir);
        let place = |target: &str, syntax| {
            ws.resolve(Path::new("Von.md"), target, syntax)
                .expect("found")
                .place
        };
        assert_eq!(
            place("Ziel#das ziel", LinkSyntax::Wiki),
            Some(Place {
                line: 6,
                start: 0,
                end: 13
            })
        );
        assert_eq!(
            place("Ziel.md#das---ziel", LinkSyntax::Markdown),
            Some(Place {
                line: 6,
                start: 0,
                end: 13
            })
        );
        assert_eq!(
            place("Ziel#Start#^abc12", LinkSyntax::Wiki),
            Some(Place {
                line: 8,
                start: 0,
                end: 16
            })
        );
        assert_eq!(place("Ziel#Fehlt", LinkSyntax::Wiki), None);
        assert_eq!(place("Ziel", LinkSyntax::Wiki), None);
    }

    #[test]
    fn markdown_paths_relative_decoded_and_without_scheme() {
        let dir = TempDir::new("links-markdown");
        dir.write("Notizen/Kapitel 2.md", "");
        dir.write("Notizen/Unter/Von.md", "");
        dir.write("Wurzel.md", "");
        let ws = open(&dir);
        let from = "Notizen/Unter/Von.md";
        assert_eq!(
            md(&ws, from, "../Kapitel%202.md").as_deref(),
            Some("Notizen/Kapitel 2.md")
        );
        assert_eq!(
            md(&ws, from, "../kapitel%202.md?x=1").as_deref(),
            Some("Notizen/Kapitel 2.md")
        );
        assert_eq!(md(&ws, from, "/Wurzel.md").as_deref(), Some("Wurzel.md"));
        assert_eq!(md(&ws, from, "#oben").as_deref(), Some(from));
        assert_eq!(md(&ws, from, "../../../Wurzel.md"), None);
        assert_eq!(md(&ws, from, "https://example.org/Wurzel.md"), None);
        assert_eq!(md(&ws, from, "mailto:a@b.de"), None);
        assert_eq!(md(&ws, from, "../Fehlt.md"), None);
        // Folders are no target.
        assert_eq!(md(&ws, from, ".."), None);
    }

    #[test]
    fn backlinks_from_wiki_embed_and_markdown_links() {
        let dir = TempDir::new("links-backlinks");
        dir.write("Notizen/Kapitel 2.md", "Selbst [[Kapitel 2]]\n");
        dir.write(
            "Notizen/Index.md",
            "# Index\n\nSiehe [[Kapitel 2|hier]] und ![[Kapitel 2#Ziel]].\n",
        );
        dir.write(
            "Notizen/Kapitel 3.md",
            "Erst\n[zurück](Kapitel%202.md) ![Bild](Kapitel%202.md)\n```\n[[Kapitel 2]]\n```\n",
        );
        dir.write("Anderes.md", "[[Kapitel 1]] [x](https://example.org)\n");
        let ws = open(&dir);
        let found = ws.backlinks(Path::new("Notizen/Kapitel 2.md"));
        let got: Vec<_> = found
            .iter()
            .map(|b| {
                (
                    b.path.to_string_lossy().into_owned(),
                    b.line,
                    b.start,
                    b.end,
                    b.kind,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (
                    "Notizen/Index.md".to_owned(),
                    3,
                    6,
                    24,
                    BacklinkKind::WikiLink
                ),
                (
                    "Notizen/Index.md".to_owned(),
                    3,
                    29,
                    48,
                    BacklinkKind::Embed
                ),
                (
                    "Notizen/Kapitel 3.md".to_owned(),
                    2,
                    0,
                    24,
                    BacklinkKind::Link
                ),
            ]
        );
        assert_eq!(
            &*found[2].line_text,
            "[zurück](Kapitel%202.md) ![Bild](Kapitel%202.md)"
        );
    }

    #[test]
    fn places_and_lines_of_links_across_lines() {
        let found = text_links("ä [[a]] 😀 [b](c)\r\n\r\n[[d]] [lang\r\nzeile](e)\n[[f]]");
        let got: Vec<_> = found
            .iter()
            .map(|l| (l.line, l.start, l.end, &*l.line_text))
            .collect();
        assert_eq!(
            got,
            [
                (1, 2, 7, "ä [[a]] 😀 [b](c)"),
                (1, 11, 17, "ä [[a]] 😀 [b](c)"),
                (3, 0, 5, "[[d]] [lang"),
                // A link over two lines ends at the end of its first line.
                (3, 6, 11, "[[d]] [lang"),
                (5, 0, 5, "[[f]]"),
            ]
        );
    }

    #[test]
    fn many_links_in_one_line_share_it_and_take_linear_time() {
        // About 160 KB in one line, below the limit on marks, above which the text is
        // plain text without links.
        let count = 160_000 / "ä [[Ziel]] ".len();
        let text = "ä [[Ziel]] ".repeat(count);
        let found = text_links(&text);
        assert_eq!(found.len(), count);
        let last = &found[count - 1];
        assert_eq!((last.line, last.start), (1, 11 * (count - 1) + 2));
        assert!(Arc::ptr_eq(&found[0].line_text, &last.line_text));
        assert_linear_time(
            |bytes| "ä [[Ziel]] ".repeat(bytes / "ä [[Ziel]] ".len()),
            |text| drop(text_links(&text)),
        );
    }

    #[test]
    fn backlinks_from_one_long_line_share_it() {
        let dir = TempDir::new("links-long-line");
        dir.write("Ziel.md", "");
        // Below the limit on marks, above which the text is plain text without links.
        let count = 160_000 / "[[Ziel]] ".len();
        dir.write("Von.md", "[[Ziel]] ".repeat(count));
        let ws = open(&dir);
        let found = ws.backlinks(Path::new("Ziel.md"));
        assert_eq!(found.len(), count);
        assert!(Arc::ptr_eq(
            &found[0].line_text,
            &found[count - 1].line_text
        ));
        assert_linear_time(
            |bytes| {
                dir.write("Von.md", "[[Ziel]] ".repeat(bytes / "[[Ziel]] ".len()));
                open(&dir)
            },
            |ws| drop(ws.backlinks(Path::new("Ziel.md"))),
        );
    }

    #[test]
    fn index_follows_refresh_and_changes() {
        let dir = TempDir::new("links-index");
        dir.write("Ziel.md", "");
        dir.write("A.md", "[[Ziel]]\n");
        let ws = open(&dir);
        assert_eq!(ws.backlinks(Path::new("Ziel.md")).len(), 1);

        dir.write("B.md", "[[Ziel]]\n");
        ws.refresh().expect("refresh");
        assert_eq!(ws.backlinks(Path::new("Ziel.md")).len(), 2);

        dir.write("A.md", "nichts mehr\n");
        ws.index_modified(&[PathBuf::from("A.md")]);
        let found = ws.backlinks(Path::new("Ziel.md"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, Path::new("B.md"));

        fs::remove_file(dir.path().join("B.md")).expect("remove");
        ws.refresh().expect("refresh");
        assert!(ws.backlinks(Path::new("Ziel.md")).is_empty());

        // Lost events: the index is read anew, also for a changed file.
        dir.write("A.md", "[[Ziel]]\n");
        ws.forget_link_index();
        assert_eq!(ws.backlinks(Path::new("Ziel.md")).len(), 1);
    }

    #[test]
    fn embeds_note_section_block_and_file() {
        let dir = TempDir::new("links-embed");
        dir.write(
            "Notiz.md",
            "---\ntitel: x\n---\n\nVorne\n\n## Ziel\nText im Ziel\n\n## Weiter\nEin Satz ^satz\n",
        );
        dir.write("Bild.png", "png");
        let ws = open(&dir);
        let note = |target: &str| match ws.embed(Path::new(""), target) {
            Some(Embed::Note { text, .. }) => text,
            other => panic!("{other:?}"),
        };
        assert!(note("Notiz").starts_with("Vorne\n"));
        assert!(!note("Notiz").contains("titel"));
        assert_eq!(note("Notiz#Ziel"), "## Ziel\nText im Ziel");
        assert_eq!(note("Notiz#^satz"), "Ein Satz");
        assert_eq!(
            ws.embed(Path::new(""), "Bild.png"),
            Some(Embed::File {
                path: PathBuf::from("Bild.png")
            })
        );
        assert_eq!(ws.embed(Path::new(""), "Fehlt"), None);
    }

    #[test]
    fn create_note_next_to_document() {
        let dir = TempDir::new("links-create");
        dir.write("Notizen/Von.md", "");
        let ws = open(&dir);
        let from = Path::new("Notizen/Von.md");
        let made = ws.create_note(from, "Neu#Abschnitt").expect("create");
        assert_eq!(made, Path::new("Notizen/Neu.md"));
        assert!(dir.path().join("Notizen/Neu.md").is_file());
        assert_eq!(
            wiki(&ws, "Notizen/Von.md", "Neu").as_deref(),
            Some("Notizen/Neu.md")
        );

        dir.write("Notizen/Da.md", "Inhalt");
        assert_eq!(
            ws.create_note(from, "Da").expect("exists"),
            Path::new("Notizen/Da.md")
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("Notizen/Da.md")).expect("read"),
            "Inhalt"
        );

        assert_eq!(
            ws.create_note(from, "Unter/Tief.markdown").expect("folder"),
            Path::new("Notizen/Unter/Tief.markdown")
        );
        assert_eq!(
            ws.create_note(from, "Version 1.2").expect("dot"),
            Path::new("Notizen/Version 1.2.md")
        );
        assert_eq!(
            ws.create_note(from, "Kapitel 1.a").expect("dot"),
            Path::new("Notizen/Kapitel 1.a.md")
        );
        for bad in [
            "",
            " ",
            "/abs",
            "../raus",
            "a/../b",
            ".versteckt",
            "Bild.png",
            "a\\b",
        ] {
            assert_eq!(
                ws.create_note(from, bad),
                Err(WorkspaceError::InvalidName),
                "{bad}"
            );
        }
    }

    #[test]
    fn image_file_inside_the_root_and_never_hidden() {
        let dir = TempDir::new("links-images");
        dir.write("Bilder/Foto.PNG", "png");
        dir.write("Bilder/text.md", "");
        dir.write(".obsidian/geheim.png", "png");
        let ws = open(&dir);
        let found = ws.image_file("Bilder/Foto.PNG").expect("image");
        assert!(found.is_absolute() && found.ends_with("Bilder/Foto.PNG"));
        for bad in [
            "Bilder/text.md",
            "Bilder/fehlt.png",
            ".obsidian/geheim.png",
            "Bilder/../Bilder/Foto.PNG",
            "/Bilder/Foto.PNG",
            "",
        ] {
            assert_eq!(ws.image_file(bad), None, "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn create_note_never_through_a_linked_folder() {
        use std::os::unix::fs::symlink;
        let outside = TempDir::new("links-outside");
        let dir = TempDir::new("links-symlink");
        dir.write("Von.md", "");
        symlink(outside.path(), dir.path().join("raus")).expect("link");
        let ws = open(&dir);
        assert_eq!(
            ws.create_note(Path::new("Von.md"), "raus/Neu"),
            Err(WorkspaceError::InvalidName)
        );
        assert!(!outside.path().join("Neu.md").exists());
    }

    #[test]
    fn foreign_config_folders_untouched() {
        let dir = TempDir::new("links-foreign");
        dir.write(".obsidian/app.json", "{\"a\":1}");
        dir.write(".obsidian/Seite.md", "[[Ziel]]");
        dir.write(".trash/x.md", "[[Ziel]]");
        dir.write("Ziel.md", "");
        dir.write("Von.md", "[[Seite]] [[x]]");
        let stamp = |rel: &str| -> (Vec<u8>, SystemTime) {
            let path = dir.path().join(rel);
            (
                fs::read(&path).expect("read"),
                fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .expect("modified"),
            )
        };
        let before: Vec<_> = [".obsidian/app.json", ".obsidian/Seite.md", ".trash/x.md"]
            .iter()
            .map(|rel| stamp(rel))
            .collect();
        let ws = open(&dir);

        assert_eq!(wiki(&ws, "Von.md", "Seite"), None);
        assert_eq!(wiki(&ws, "Von.md", "x"), None);
        assert_eq!(md(&ws, "Von.md", ".obsidian/Seite.md"), None);
        assert!(ws.backlinks(Path::new("Ziel.md")).is_empty());
        assert_eq!(ws.embed(Path::new("Von.md"), "Seite"), None);
        assert_eq!(
            ws.create_note(Path::new("Von.md"), ".obsidian/Neu"),
            Err(WorkspaceError::InvalidName)
        );
        ws.create_note(Path::new("Von.md"), "Seite")
            .expect("create");

        let after: Vec<_> = [".obsidian/app.json", ".obsidian/Seite.md", ".trash/x.md"]
            .iter()
            .map(|rel| stamp(rel))
            .collect();
        assert_eq!(before, after);
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .expect("list")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [".obsidian", ".trash", "Seite.md", "Von.md", "Ziel.md"]
        );
        let in_config = fs::read_dir(dir.path().join(".obsidian"))
            .expect("list")
            .count();
        assert_eq!(in_config, 2);
    }
}
