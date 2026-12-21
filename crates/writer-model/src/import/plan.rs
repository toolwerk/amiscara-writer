//! Turns sources and their mappings into the plan of an import: the entries that would
//! be created, each with its whole text, and everything the author has to know before.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use super::source::{self, Document, Source, Title, takes_text};
use super::{
    ColumnTarget, Conflict, ConflictValue, ImportError, ImportPlan, LabelPart, MAX_FIELD_CHARS,
    MAX_IMPORT_ENTRIES, MAX_LISTED, MAX_SOURCES, MappedSource, Mapping, OpenLink, PlanStatus,
    PlannedEntry, Skipped, SourceSummary, Target, fingerprint,
};
use crate::entry::{Entry, EntryKind, read_entry};
use crate::entry_edit::{self, FieldValue};
use crate::entry_file::{file_id, taken_name};
use crate::folder::{ALMANAC, MAX_MARKDOWN_BYTES, load_series};
use crate::form::{FormField, ValueKind};
use crate::wiki::{Resolution, Resolver};
use writer_markdown::relink::{TargetKind, targets};

/// Most notes one entry carries.
const MAX_NOTES: usize = 20;

/// Longest name of an entry in characters.
const MAX_NAME_CHARS: usize = source::MAX_ENTRY_NAME_CHARS;

/// `text` with every run of blanks and line breaks as one blank, for comparing.
fn norm(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Fewest words of a text that counts as there already when it is only part of another.
const MIN_REPEATED_WORDS: usize = 4;

/// What an entry says in text, for asking whether a source repeats it: every paragraph
/// and section on its own and all of it together, each as [`norm`] gives it.
struct Said {
    pieces: HashSet<String>,
    all: String,
}

impl Said {
    fn new<'t>(texts: impl IntoIterator<Item = &'t str>) -> Self {
        let mut said = Self {
            pieces: HashSet::new(),
            all: String::new(),
        };
        for text in texts {
            let text = norm(text);
            said.all.push_str(&text);
            // Two texts in a row are not one sentence.
            said.all.push_str(" \u{0} ");
            said.pieces.insert(text);
        }
        said
    }

    /// Whether `text` is there already: as a whole paragraph or section, or, if it has
    /// at least [`MIN_REPEATED_WORDS`] words, as whole words within one. A short value
    /// such as `alt` is not lost because a sentence happens to hold the letters.
    fn holds(&self, text: &str) -> bool {
        let text = norm(text);
        if text.is_empty() || self.pieces.contains(&text) {
            return true;
        }
        if text.split(' ').count() < MIN_REPEATED_WORDS {
            return false;
        }
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        self.all.match_indices(&text).any(|(at, found)| {
            edge(self.all[..at].chars().next_back())
                && edge(self.all[at + found.len()..].chars().next())
        })
    }
}

fn place(file: &str, line: usize) -> String {
    format!("{file}, Zeile {line}")
}

/// A value as a conflict shows it.
fn shown(value: &FieldValue) -> String {
    match value {
        FieldValue::Text(text) => crate::one_line(text),
        FieldValue::List(items) => crate::one_line(&items.join(", ")),
        FieldValue::Flag(flag) => flag.to_string(),
        FieldValue::Empty => String::new(),
    }
}

/// Whether two values say the same but for blanks.
fn same(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Text(a), FieldValue::Text(b)) => norm(a) == norm(b),
        (FieldValue::List(a), FieldValue::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| norm(a) == norm(b))
        }
        (a, b) => a == b,
    }
}

/// `raw` as a value of `field`, if one line of a source can fill it.
fn value_for(field: &FormField, raw: &str) -> Option<FieldValue> {
    // Measured before it is copied: the heading of a section comes here for every entry.
    let raw = raw.trim_matches(|c: char| c.is_whitespace() || crate::yaml::invisible(c));
    if raw.is_empty() || raw.chars().nth(MAX_FIELD_CHARS).is_some() || !takes_text(field.value) {
        return None;
    }
    let raw = crate::one_line(raw);
    Some(match field.value {
        ValueKind::List | ValueKind::References => {
            let items: Vec<String> = raw
                .split([',', ';'])
                .map(str::trim)
                .filter(|i| !i.is_empty())
                .map(str::to_owned)
                .collect();
            if items.is_empty() {
                return None;
            }
            FieldValue::List(items)
        }
        _ => FieldValue::Text(raw.to_owned()),
    })
}

fn field_of(kind: EntryKind, key: &str) -> Option<&'static FormField> {
    kind.form()
        .fields
        .iter()
        .find(|f| f.key == key && super::not_the_name(f))
}

fn section_of(kind: EntryKind, title: &str) -> Option<&'static str> {
    super::targets(kind)
        .sections
        .into_iter()
        .find(|s| *s == title)
}

/// An entry as one source gives it, or several sources together.
struct Draft {
    kind: EntryKind,
    id: String,
    name: String,
    /// Index of the source that named it first.
    source: usize,
    /// Field, value and where the value stands.
    fields: Vec<(&'static FormField, FieldValue, String)>,
    sections: Vec<Section>,
    prose: Vec<Prose>,
    places: Vec<String>,
    notes: Vec<String>,
    /// Whether every source names it only in a paragraph with a bold start: a draft.
    paragraph: bool,
}

/// A paragraph of the prose of a draft.
struct Prose {
    /// As written into the entry.
    written: String,
    /// The words of the source in it, which is what another source is compared with.
    said: String,
    /// Where it stands in its source.
    origin: Origin,
}

/// The text of a section of a draft, from one or more sources.
struct Section {
    title: &'static str,
    text: String,
    /// Lines of `text`.
    lines: usize,
    /// Where the parts of `text` stand: first line of the part within `text`, rising,
    /// and its source.
    origins: Vec<(usize, Origin)>,
}

/// Where the lines of a text of a draft stand in a source.
#[derive(Debug, Clone)]
enum Lines {
    /// All at this line, as a cell of a table.
    Fixed(usize),
    /// Line n at this line plus n - 1.
    From(usize),
    /// Line n at the n-th of these.
    Each(Vec<usize>),
}

/// The source of a text of a draft and its lines there.
#[derive(Debug, Clone)]
struct Origin {
    /// Index of the source.
    source: usize,
    lines: Lines,
}

impl Origin {
    fn new(source: usize, lines: Lines) -> Self {
        Self { source, lines }
    }

    /// The line in the source of line `n` of the text, counted from 1.
    fn line(&self, n: usize) -> usize {
        let n = n.max(1);
        match &self.lines {
            Lines::Fixed(line) => *line,
            Lines::From(first) => first + n - 1,
            Lines::Each(lines) => lines.get(n - 1).or(lines.last()).copied().unwrap_or(0),
        }
    }
}

impl Draft {
    fn new(kind: EntryKind, name: String, source: usize, place: String) -> Self {
        Self {
            kind,
            id: String::new(),
            name,
            source,
            fields: Vec::new(),
            sections: Vec::new(),
            prose: Vec::new(),
            places: vec![place],
            notes: Vec::new(),
            paragraph: false,
        }
    }

    /// Adds a paragraph of prose, as written and as the source says it, from `origin`.
    fn add_prose(&mut self, written: String, said: String, origin: Origin) {
        self.prose.push(Prose {
            written,
            said,
            origin,
        });
    }

    /// The wiki-links of its prose and sections: name as written, index of the source
    /// and line there, by source and line.
    fn links(&self) -> Vec<(String, usize, usize)> {
        let mut found = Vec::new();
        for part in &self.prose {
            for (n, target) in crate::wiki::links_in(&part.written) {
                found.push((target, part.origin.source, part.origin.line(n)));
            }
        }
        for section in &self.sections {
            let origins = &section.origins;
            for (n, target) in crate::wiki::links_in(&section.text) {
                let at = origins.partition_point(|(start, _)| *start <= n);
                if let Some((start, origin)) = at.checked_sub(1).map(|i| &origins[i]) {
                    found.push((target, origin.source, origin.line(n - start + 1)));
                }
            }
        }
        found.sort_by_key(|(_, source, line)| (*source, *line));
        found
    }

    /// Adds a note for the author; beyond [`MAX_NOTES`] only one that says so.
    fn note(&mut self, note: String) {
        match self.notes.len() {
            n if n < MAX_NOTES => self.notes.push(note),
            MAX_NOTES => self
                .notes
                .push("Weitere Hinweise zu diesem Eintrag sind nicht aufgeführt.".to_owned()),
            _ => {}
        }
    }

    /// Bytes of its texts, to notice an entry that grows beyond what a file may hold.
    fn text_bytes(&self) -> usize {
        self.prose.iter().map(|p| p.written.len()).sum::<usize>()
            + self.sections.iter().map(|s| s.text.len()).sum::<usize>()
    }

    /// Sets `field` unless it has a value; says whether it was set.
    fn set(&mut self, field: &'static FormField, value: FieldValue, place: &str) -> bool {
        if self.fields.iter().any(|(f, ..)| f.key == field.key) {
            return false;
        }
        self.fields.push((field, value, place.to_owned()));
        true
    }

    /// Adds `text` to the section `title`, with where its parts stand counted from its
    /// own first line.
    fn add_section(&mut self, title: &'static str, text: &str, origins: Vec<(usize, Origin)>) {
        let lines = text.matches('\n').count() + 1;
        let Some(section) = self.sections.iter_mut().find(|s| s.title == title) else {
            self.sections.push(Section {
                title,
                text: text.to_owned(),
                lines,
                origins,
            });
            return;
        };
        section.text.push_str("\n\n");
        section.text.push_str(text);
        let start = section.lines + 2;
        section.lines = start + lines - 1;
        section.origins.extend(
            origins
                .into_iter()
                .map(|(from, origin)| (start + from - 1, origin)),
        );
    }

    /// Adds `text` from `origin` to the section `title`.
    fn add_section_from(&mut self, title: &'static str, text: &str, origin: Origin) {
        self.add_section(title, text, vec![(1, origin)]);
    }

    /// What it says in text so far, paragraph by paragraph and each text as a whole.
    fn said(&self) -> Said {
        Said::new(
            self.prose
                .iter()
                .flat_map(|p| [p.written.as_str(), p.said.as_str()])
                .chain(self.sections.iter().map(|s| s.text.as_str()))
                .flat_map(|text| text.split("\n\n").chain(std::iter::once(text))),
        )
    }
}

/// What the series holds already, by kind and file name without extension in small
/// letters.
struct Present<'a> {
    entries: HashMap<(EntryKind, String), &'a Entry>,
    /// Markdown files in the folders of the kinds, also those that do not load.
    files: HashSet<(EntryKind, String)>,
}

impl<'a> Present<'a> {
    fn new(root: &Path, entries: &'a [Entry]) -> Self {
        let mut files = HashSet::new();
        for kind in EntryKind::ALL {
            let Ok(children) = fs::read_dir(root.join(ALMANAC).join(kind.folder())) else {
                continue;
            };
            for child in children.flatten() {
                files.extend(taken_name(&child.file_name()).map(|name| (kind, name)));
            }
        }
        Self {
            entries: entries
                .iter()
                .map(|e| ((e.kind, e.id.to_lowercase()), e))
                .collect(),
            files,
        }
    }

    fn has(&self, key: &(EntryKind, String)) -> bool {
        self.files.contains(key) || self.entries.contains_key(key)
    }
}

/// Kind and file name of an entry, by which two of them are the same.
type Key = (EntryKind, String);

/// The key of an entry of `kind` called `name`; `None` if the name gives no file name or
/// is too long.
fn key_of(kind: EntryKind, name: &str) -> Option<Key> {
    file_id(name)
        .filter(|_| name.chars().count() <= MAX_NAME_CHARS)
        .map(|id| (kind, id))
}

/// The entries of one source so far.
#[derive(Default)]
struct Seen {
    taken: HashSet<Key>,
    /// Those with a heading of their own and its line, wherever it stands in the file: no
    /// paragraph and no other heading takes their place.
    headings: HashMap<Key, usize>,
}

/// The plan under way.
struct Run<'a> {
    present: Present<'a>,
    drafts: Vec<Draft>,
    index: HashMap<(EntryKind, String), usize>,
    /// Entries the series has: what the plan says about each.
    existing: Vec<PlannedEntry>,
    existing_index: HashMap<(EntryKind, String), usize>,
    conflicts: Vec<Conflict>,
    skipped: Vec<Skipped>,
    summaries: Vec<SourceSummary>,
    /// Entries of all sources so far.
    total: usize,
    /// All that was left out and all conflicts, also those beyond [`MAX_LISTED`].
    skipped_total: usize,
    conflicts_total: usize,
    /// Conflicts beyond the list, by entry.
    unlisted: HashMap<(EntryKind, String), usize>,
    /// Headings whose entry has a shorter name, folded, with kind and file name of the
    /// entry; `None` where one heading stands for two entries.
    retitled: HashMap<String, Option<(EntryKind, String)>>,
}

impl Run<'_> {
    fn skip(&mut self, file: &str, line: Option<usize>, what: &str, reason: &str) {
        self.skipped_total += 1;
        if self.skipped.len() < MAX_LISTED {
            self.skipped.push(Skipped {
                file: file.to_owned(),
                line,
                what: crate::shown(what),
                reason: reason.to_owned(),
            });
        }
    }

    fn conflict(&mut self, conflict: Conflict) {
        self.conflicts_total += 1;
        if self.conflicts.len() < MAX_LISTED {
            self.conflicts.push(conflict);
        } else {
            *self
                .unlisted
                .entry((conflict.kind, conflict.id))
                .or_default() += 1;
        }
    }

    /// Counts `more` names towards what an import takes at most.
    fn count(&mut self, more: usize) -> Result<(), ImportError> {
        self.total += more;
        if self.total > MAX_IMPORT_ENTRIES {
            return Err(ImportError::TooManyEntries);
        }
        Ok(())
    }

    /// Takes the entry `draft` of the source `summary` is about. `line` is where it
    /// stands. Says whether the source added something by it.
    fn take(
        &mut self,
        mut draft: Draft,
        line: usize,
        seen: &mut Seen,
        summary: &mut SourceSummary,
    ) -> Result<bool, ImportError> {
        self.count(1)?;
        summary.entries += 1;
        let file = summary.file.clone();
        let Some(key) = key_of(draft.kind, &draft.name) else {
            summary.not_imported += 1;
            let reason = if draft.name.chars().count() > MAX_NAME_CHARS {
                "Der Name ist länger als 200 Zeichen."
            } else {
                "Aus dem Namen lässt sich kein Dateiname bilden."
            };
            self.skip(&file, Some(line), &draft.name, reason);
            return Ok(false);
        };
        draft.id.clone_from(&key.1);
        let reason = if seen.taken.contains(&key) {
            Some("Ein Eintrag dieses Typs mit demselben Dateinamen steht weiter oben in der Datei.")
        } else if seen.headings.get(&key).is_some_and(|own| *own != line) {
            Some(
                "Ein Eintrag dieses Typs mit demselben Dateinamen hat weiter unten in der Datei eine eigene Überschrift.",
            )
        } else {
            seen.taken.insert(key.clone());
            None
        };
        if let Some(reason) = reason {
            summary.not_imported += 1;
            self.skip(&file, Some(line), &draft.name, reason);
            return Ok(false);
        }
        if self.present.has(&key) {
            summary.existing += 1;
            return Ok(self.against_series(draft, &key));
        }
        if let Some(&at) = self.index.get(&key) {
            summary.merged += 1;
            return Ok(self.merge(at, draft));
        }
        summary.new_entries += 1;
        self.index.insert(key, self.drafts.len());
        self.drafts.push(draft);
        Ok(true)
    }

    /// Compares `draft` with the entry the series has under its file name. The entry
    /// stays as it is; says whether the source knows more than it.
    fn against_series(&mut self, draft: Draft, key: &(EntryKind, String)) -> bool {
        let entry = self.present.entries.get(key).copied();
        let at = *self.existing_index.entry(key.clone()).or_insert_with(|| {
            self.existing.push(PlannedEntry {
                kind: draft.kind,
                id: entry.map_or_else(|| draft.id.clone(), |e| e.id.clone()),
                name: entry.map_or_else(|| draft.name.clone(), |e| e.name.clone()),
                status: PlanStatus::Existing,
                text: String::new(),
                places: Vec::new(),
                notes: Vec::new(),
            });
            self.existing.len() - 1
        });
        self.existing[at]
            .places
            .extend(draft.places.iter().cloned());
        let Some(entry) = entry else {
            let note =
                "Die Datei dieses Eintrags lässt sich nicht laden, Writer vergleicht sie nicht.";
            if !self.existing[at].notes.iter().any(|n| n == note) {
                self.existing[at].notes.push(note.to_owned());
            }
            return false;
        };
        let path = entry.path().to_string_lossy().replace('\\', "/");
        let mut more: Vec<&str> = Vec::new();
        for (field, value, place) in &draft.fields {
            match entry.field_value(field.key) {
                Some(FieldValue::Empty) | None => more.push(field.label),
                Some(present) if same(&present, value) => {}
                Some(present) => self.conflict(Conflict {
                    kind: draft.kind,
                    id: entry.id.clone(),
                    name: crate::one_line(&entry.name),
                    field: field.label.to_owned(),
                    kept: ConflictValue {
                        value: shown(&present),
                        place: path.clone(),
                    },
                    other: ConflictValue {
                        value: shown(value),
                        place: place.clone(),
                    },
                }),
            }
        }
        // The prose of the entry paragraph by paragraph, as a source gives it.
        let said =
            Said::new(
                entry
                    .prose
                    .split("\n\n")
                    .chain(std::iter::once(entry.prose.as_str()))
                    .chain(entry.sections.iter().flat_map(|s| {
                        s.text.split("\n\n").chain(std::iter::once(s.text.as_str()))
                    })),
            );
        // A paragraph an import wrote is there as written, with the head of its column.
        let new_prose = draft
            .prose
            .iter()
            .any(|p| !said.holds(&p.written) && !said.holds(&p.said));
        if new_prose || draft.sections.iter().any(|s| !said.holds(&s.text)) {
            more.push("Text");
        }
        if more.is_empty() {
            return false;
        }
        self.existing[at].notes.push(format!(
            "{} nennt mehr als der vorhandene Eintrag ({}). Writer ändert ihn nicht.",
            draft.places.first().map_or("", String::as_str),
            more.join(", ")
        ));
        true
    }

    /// Adds what `draft` knows to the draft at `at` from an earlier source; says whether
    /// that was anything.
    fn merge(&mut self, at: usize, draft: Draft) -> bool {
        let mut added = false;
        // An entry already too large for a file is refused when it is written out;
        // comparing every further text with all of it would only cost time.
        let oversized = self.drafts[at].text_bytes() as u64 > MAX_MARKDOWN_BYTES;
        let said = if oversized {
            Said::new([])
        } else {
            self.drafts[at].said()
        };
        let mut conflicts = Vec::new();
        let target = &mut self.drafts[at];
        target.places.extend(draft.places);
        target.paragraph &= draft.paragraph;
        for (field, value, place) in draft.fields {
            let found = target
                .fields
                .iter()
                .find(|(f, ..)| f.key == field.key)
                .map(|(_, present, at)| (present.clone(), at.clone()));
            match found {
                None => {
                    target.fields.push((field, value, place));
                    added = true;
                }
                Some((present, _)) if same(&present, &value) => {}
                Some((present, kept_at)) => conflicts.push(Conflict {
                    kind: target.kind,
                    id: target.id.clone(),
                    name: target.name.clone(),
                    field: field.label.to_owned(),
                    kept: ConflictValue {
                        value: shown(&present),
                        place: kept_at,
                    },
                    other: ConflictValue {
                        value: shown(&value),
                        place,
                    },
                }),
            }
        }
        for section in draft.sections {
            if !said.holds(&section.text) {
                target.add_section(section.title, &section.text, section.origins);
                added = true;
            }
        }
        for part in draft.prose {
            if !said.holds(&part.said) {
                target.prose.push(part);
                added = true;
            }
        }
        for note in draft.notes {
            target.note(note);
        }
        for conflict in conflicts {
            self.conflict(conflict);
        }
        added
    }
}

/// Where the named values of a Markdown file go.
struct Targets<'a> {
    lines: HashMap<&'a str, &'a Target>,
    dash: Option<&'a str>,
    brackets: Option<&'a str>,
}

impl<'a> Targets<'a> {
    fn new(mapping: &'a Mapping) -> Self {
        let mut targets = Self {
            lines: HashMap::new(),
            dash: None,
            brackets: None,
        };
        for label in &mapping.labels {
            match (label.part, &label.target) {
                (LabelPart::Line, target) => {
                    targets.lines.entry(label.label.as_str()).or_insert(target);
                }
                (LabelPart::HeadingDash, Target::Field(key)) => {
                    targets.dash.get_or_insert(key.as_str());
                }
                (LabelPart::HeadingBrackets, Target::Field(key)) => {
                    targets.brackets.get_or_insert(key.as_str());
                }
                _ => {}
            }
        }
        targets
    }
}

/// A heading of the entry level as an entry of `kind`: its name and the parts that go into
/// a field.
struct Heading {
    name: String,
    dash: Option<(&'static FormField, FieldValue)>,
    brackets: Option<(&'static FormField, FieldValue)>,
}

impl Heading {
    fn of(title: &str, kind: EntryKind, targets: &Targets<'_>) -> Self {
        let title = Title::of(title);
        let part = |text: Option<&str>, key: Option<&str>| {
            let field = field_of(kind, key?)?;
            Some((field, value_for(field, text?)?))
        };
        let dash = part(title.dash, targets.dash);
        // Two parts for one field: the first fills it, the second stays in the name.
        let brackets = part(title.brackets, targets.brackets).filter(|(field, _)| {
            dash.as_ref()
                .is_none_or(|(taken, _)| taken.key != field.key)
        });
        let name = crate::one_line(&title.name(dash.is_none(), brackets.is_none()));
        Self {
            name: name.trim().to_owned(),
            dash,
            brackets,
        }
    }
}

/// Which of the paragraphs of `parts` become entries of their own, and the entries that
/// have a heading, each with the line of it. Decided for the whole file before any text leaves its entry: a heading
/// goes before a paragraph of the same name, else the first paragraph takes the name.
/// A paragraph within an entry that gets none stays there, which makes the heading above
/// it an entry even if nothing else stands below it. Such a heading steps back behind
/// one of the same name that is an entry anyway.
fn own_entries(
    parts: &source::Parts<'_>,
    mapping: &Mapping,
    targets: &Targets<'_>,
    left_out: &HashSet<usize>,
) -> (Vec<bool>, HashMap<Key, usize>) {
    let mut own = vec![false; parts.paragraphs.len()];
    let mut headings: HashMap<Key, usize> = HashMap::new();
    if parts.paragraphs.is_empty() {
        return (own, headings);
    }
    let mut by_key: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, p) in parts.paragraphs.iter().enumerate() {
        if let Some(key) = mapping.groups[p.group].and_then(|kind| key_of(kind, p.name.trim())) {
            let same = by_key.entry(key).or_default();
            own[i] = same.is_empty();
            same.push(i);
        }
    }
    let mut is_entry = vec![false; parts.entries.len()];
    // The entries whose names no paragraph has given way to yet.
    let mut open: Vec<usize> = Vec::new();
    // The key of every heading.
    let mut names: Vec<Option<Key>> = Vec::with_capacity(parts.entries.len());
    let mut rest = &parts.paragraphs[..];
    for (index, raw) in parts.entries.iter().enumerate() {
        rest = &rest[rest.partition_point(|p| p.line < raw.line)..];
        let inner = &rest[..rest.partition_point(|p| p.inside == Some(index))];
        // A heading left out takes no name from a paragraph.
        let Some(kind) = mapping.groups[raw.group].filter(|_| !left_out.contains(&raw.line)) else {
            names.push(None);
            continue;
        };
        let heading = Heading::of(raw.title, kind, targets);
        names.push(key_of(kind, &heading.name));
        let mut next = 0;
        let other_text = raw.body.iter().any(|line| {
            while inner.get(next).is_some_and(|p| p.last_line < line.line) {
                next += 1;
            }
            !line.text.trim().is_empty() && inner.get(next).is_none_or(|p| line.line < p.line)
        });
        if inner.is_empty() || heading.dash.is_some() || heading.brackets.is_some() || other_text {
            is_entry[index] = true;
            open.push(index);
        }
    }
    // First the headings that are entries in any case, in the order of the file.
    for index in &open {
        if let Some(key) = &names[*index] {
            headings
                .entry(key.clone())
                .or_insert(parts.entries[*index].line);
        }
    }
    let mut stays = |i: usize, open: &mut Vec<usize>| {
        if let Some(entry) = parts.paragraphs[i].inside
            && !std::mem::replace(&mut is_entry[entry], true)
        {
            open.push(entry);
        }
    };
    for i in (0..own.len()).filter(|i| !own[*i]) {
        stays(i, &mut open);
    }
    while let Some(entry) = open.pop() {
        let Some(key) = &names[entry] else {
            continue;
        };
        for i in by_key.remove(key).unwrap_or_default() {
            if std::mem::take(&mut own[i]) {
                stays(i, &mut open);
            }
        }
    }
    for (index, key) in names.into_iter().enumerate() {
        if let Some(key) = key.filter(|_| is_entry[index]) {
            headings.entry(key).or_insert(parts.entries[index].line);
        }
    }
    (own, headings)
}

/// The note that the paragraph `p` stays in the entry whose text holds it.
fn no_entry_of_its_own(p: &source::BoldParagraph, kind: EntryKind, file: &str) -> String {
    let reason = if key_of(kind, p.name.trim()).is_some() {
        "Einen Eintrag dieses Typs mit demselben Dateinamen gibt es in der Datei schon."
    } else {
        "Aus dem Namen lässt sich kein Eintrag bilden."
    };
    format!(
        "Der Absatz `{}` aus {} bleibt im Freitext: {reason}",
        crate::shown(&p.name),
        place(file, p.text_line)
    )
}

/// The note that a value mapped to `field` stays in the prose: the field has a value
/// already or the value does not fit it.
fn stays(field: &FormField, label: &str, file: &str, line: usize) -> String {
    format!(
        "`{}` aus {} bleibt im Freitext: Das Feld `{}` ist schon belegt oder der Wert passt nicht hinein.",
        crate::shown(label),
        place(file, line),
        field.label
    )
}

fn mapping_error(file: &str, reason: &str) -> ImportError {
    ImportError::Mapping {
        file: file.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Reads the entries of a Markdown source into `run`.
fn markdown(
    run: &mut Run<'_>,
    index: usize,
    source: &Source,
    mapping: &Mapping,
    summary: &mut SourceSummary,
) -> Result<bool, ImportError> {
    if !(1..=6).contains(&mapping.entry_level) {
        return Err(mapping_error(
            &source.file,
            "Die Zuordnung nennt keine Ebene für die Einträge.",
        ));
    }
    for chosen in [&mapping.paragraphs, &mapping.labelled] {
        if !chosen.is_empty() && chosen.len() != mapping.groups.len() {
            return Err(mapping_error(
                &source.file,
                "Die Zuordnung passt nicht zu den Abschnitten der Datei.",
            ));
        }
    }
    let targets = Targets::new(mapping);
    // Paragraphs are entries only in a section with a kind.
    let with_kind = |chosen: &[bool]| -> Vec<bool> {
        mapping
            .groups
            .iter()
            .enumerate()
            .map(|(group, kind)| kind.is_some() && chosen.get(group) == Some(&true))
            .collect()
    };
    let named = with_kind(&mapping.paragraphs);
    let labelled = with_kind(&mapping.labelled);
    let take = source::Take {
        named: named.clone(),
        labelled: labelled.clone(),
        mapped: targets
            .lines
            .iter()
            .filter(|(_, target)| !matches!(target, Target::Prose))
            .map(|(label, _)| source::label_name(label))
            .collect(),
    };
    let document = Document::new(&source.text);
    let parts = document.parts_taking(mapping.entry_level, Some(take));
    source::check_groups(source, &parts)?;
    if parts.groups.len() != mapping.groups.len() {
        return Err(mapping_error(
            &source.file,
            "Die Zuordnung passt nicht zu den Abschnitten der Datei.",
        ));
    }
    if parts.entries_total > MAX_IMPORT_ENTRIES {
        return Err(ImportError::TooManyEntries);
    }
    let left_out: HashSet<usize> = mapping.left_out.iter().copied().collect();
    let heading_lines: HashSet<usize> = parts.entries.iter().map(|raw| raw.line).collect();
    if !left_out.is_subset(&heading_lines) {
        return Err(mapping_error(
            &source.file,
            "Die Zuordnung passt nicht zu den Überschriften der Datei.",
        ));
    }
    let chosen: usize = parts
        .groups
        .iter()
        .enumerate()
        .map(|(i, group)| {
            usize::from(named[i]) * group.paragraphs + usize::from(labelled[i]) * group.labelled
        })
        .sum();
    if chosen > MAX_IMPORT_ENTRIES {
        return Err(ImportError::TooManyEntries);
    }
    // Blocks beyond those listed are only counted, without those that become entries.
    let unlisted = parts.blocks_total
        - parts.blocks.len()
        - parts
            .unlisted_paragraphs_only
            .iter()
            .enumerate()
            .filter(|(group, _)| named[*group])
            .map(|(_, n)| n)
            .sum::<usize>();
    summary.text_blocks = unlisted;
    for block in &parts.blocks {
        let shown = if block.group.is_some_and(|group| named[group]) {
            block.rest.as_ref().map(|(line, start)| (*line, start))
        } else {
            Some((block.line, &block.shown))
        };
        if let Some((line, start)) = shown {
            summary.text_blocks += 1;
            run.skip(
                &source.file,
                Some(line),
                start,
                "Text ohne Eintrag: Er steht unter keiner Überschrift der Eintragsebene.",
            );
        }
    }
    run.skipped_total += unlisted;
    let (own, headings) = own_entries(&parts, mapping, &targets, &left_out);
    let mut seen = Seen {
        taken: HashSet::new(),
        headings,
    };
    let mut added = false;
    let draft_of = |p: &source::BoldParagraph| {
        mapping.groups[p.group]
            .map(|kind| paragraph_draft(p, kind, index, &source.file, &parts.groups[p.group].title))
    };
    // The chosen paragraphs not yet reached, in the order of the file; `own` says which of
    // them are entries.
    let mut paragraphs = &parts.paragraphs[..];
    for (index_of_raw, raw) in parts.entries.iter().enumerate() {
        let (before, rest) = paragraphs.split_at(paragraphs.partition_point(|p| p.line < raw.line));
        for p in before {
            if let Some(draft) = draft_of(p) {
                added |= run.take(draft, p.line, &mut seen, summary)?;
            }
        }
        // Lines of paragraphs that become entries of their own leave this one. They come
        // first of the rest: loose text has no place before the next heading.
        let first_inner = parts.paragraphs.len() - rest.len();
        let (inner, rest) = rest.split_at(rest.partition_point(|p| p.inside == Some(index_of_raw)));
        let own = &own[first_inner..first_inner + inner.len()];
        paragraphs = rest;
        let Some(kind) = mapping.groups[raw.group] else {
            summary.left_out += 1;
            run.skip(
                &source.file,
                Some(raw.line),
                raw.title,
                "Der Abschnitt wird nicht übernommen.",
            );
            continue;
        };
        let at = place(&source.file, raw.line);
        let Heading {
            name,
            dash,
            brackets,
        } = Heading::of(raw.title, kind, &targets);
        let heading = raw.title.trim();
        // A heading longer than the name of its entry, noted once the entry is taken.
        let retitle = file_id(&name)
            .filter(|_| name != heading)
            .map(|id| (crate::wiki::fold(heading), (kind, id)));
        let mut draft = Draft::new(kind, name, index, at.clone());
        for (field, value) in dash.into_iter().chain(brackets) {
            draft.set(field, value, &at);
        }
        let mut kept: Vec<&str> = Vec::new();
        // The line in the source of each line kept.
        let mut kept_lines: Vec<usize> = Vec::new();
        // Whether a line was taken out since the last one kept.
        let mut gap = false;
        // The first name of `inner` in a paragraph not yet reached, and the last line of
        // the paragraph that is dealt with already.
        let mut next = 0;
        let mut done = 0;
        // The names that stay in this entry.
        let mut stayed: Vec<&source::BoldParagraph> = Vec::new();
        for line in &raw.body {
            if line.line <= done {
                continue;
            }
            let names = inner[next..]
                .iter()
                .take_while(|p| p.line == line.line)
                .count();
            if names > 0 {
                let unit = inner[next..next + names]
                    .iter()
                    .zip(&own[next..next + names]);
                next += names;
                let staying: Vec<_> = unit.filter(|(_, own)| !**own).map(|(p, _)| p).collect();
                run.count(staying.len())?;
                stayed.extend(&staying);
                for p in &staying {
                    draft.note(no_entry_of_its_own(p, kind, &source.file));
                }
                // All of its names stay: its lines are text like any other.
                if staying.len() < names {
                    done = inner[next - 1].last_line;
                    gap = staying.is_empty();
                    for p in staying {
                        if kept.last().is_some_and(|l| !l.trim().is_empty()) {
                            kept.push("");
                            kept_lines.push(p.text_line);
                        }
                        for (n, text) in p.text.split('\n').enumerate() {
                            kept.push(text);
                            kept_lines.push(p.text_line + n);
                        }
                    }
                    continue;
                }
            }
            let taken =
                line.field
                    .is_some_and(|(label, value)| match targets.lines.get(label).copied() {
                        Some(Target::Field(key)) => field_of(kind, key).is_some_and(|field| {
                            let set = value_for(field, value).is_some_and(|value| {
                                draft.set(field, value, &place(&source.file, line.line))
                            });
                            if !set {
                                draft.note(stays(field, label, &source.file, line.line));
                            }
                            set
                        }),
                        Some(Target::Section(title)) => section_of(kind, title)
                            .map(|title| {
                                draft.add_section_from(
                                    title,
                                    value,
                                    Origin::new(index, Lines::Fixed(line.line)),
                                );
                            })
                            .is_some(),
                        Some(Target::Prose) | None => false,
                    });
            if taken {
                gap = true;
                continue;
            }
            // No second blank line where a line was taken out between two.
            let blank = line.text.trim().is_empty();
            if !(blank && gap && kept.last().is_none_or(|l| l.trim().is_empty())) {
                kept.push(line.text);
                kept_lines.push(line.line);
            }
            gap = false;
        }
        // A heading over nothing but such paragraphs is no entry itself.
        if !inner.is_empty()
            && draft.fields.is_empty()
            && draft.sections.is_empty()
            && kept.iter().all(|l| l.trim().is_empty())
        {
            summary.not_imported += 1;
            run.skip(
                &source.file,
                Some(raw.line),
                raw.title,
                "Die Überschrift steht über Absätzen mit fettem Anfang, die eigene Einträge sind.",
            );
        } else if left_out.contains(&raw.line) {
            // The heading gives no entry; its paragraphs that are entries still are.
            summary.left_out += 1;
            run.skip(
                &source.file,
                Some(raw.line),
                raw.title,
                if raw.collection {
                    "Sammelüberschrift: Darunter stehen nur eine Liste oder Absätze mit fettem Anfang. In der Zuordnung lässt sie sich doch übernehmen."
                } else {
                    "In der Zuordnung ausgenommen."
                },
            );
            for p in stayed {
                run.skip(
                    &source.file,
                    Some(p.text_line),
                    &p.name,
                    "Der Absatz steht unter einer Überschrift, die nicht übernommen wird, und sein Name gibt keinen eigenen Eintrag.",
                );
            }
        } else {
            // The prose leaves out blank lines at its start.
            let lead = kept.iter().take_while(|l| l.trim().is_empty()).count();
            let origin = Origin::new(index, Lines::Each(kept_lines.split_off(lead)));
            let not_imported = summary.not_imported;
            added |= heading_entry(
                run,
                draft,
                (kept, origin),
                raw,
                &parts.groups,
                kind,
                &at,
                &mut seen,
                summary,
            )?;
            // The heading is not taken: its paragraphs go with it and are named.
            if summary.not_imported > not_imported {
                for p in stayed {
                    run.skip(
                        &source.file,
                        Some(p.text_line),
                        &p.name,
                        "Der Absatz steht unter einer Überschrift, die nicht übernommen wird, und sein Name gibt keinen eigenen Eintrag.",
                    );
                }
            }
            if let Some((heading, found)) = retitle.filter(|_| summary.not_imported == not_imported)
            {
                let found = Some(found);
                run.retitled
                    .entry(heading)
                    .and_modify(|known| {
                        if *known != found {
                            *known = None;
                        }
                    })
                    .or_insert(found);
            }
        }
        for (p, _) in inner.iter().zip(own).filter(|(_, own)| **own) {
            if let Some(draft) = draft_of(p) {
                added |= run.take(draft, p.line, &mut seen, summary)?;
            }
        }
    }
    for p in paragraphs {
        if let Some(draft) = draft_of(p) {
            added |= run.take(draft, p.line, &mut seen, summary)?;
        }
    }
    Ok(added)
}

/// Adds the category and the prose `kept` to `draft` of the heading `raw` and takes it.
#[allow(clippy::too_many_arguments)]
fn heading_entry(
    run: &mut Run<'_>,
    mut draft: Draft,
    (kept, origin): (Vec<&str>, Origin),
    raw: &source::RawEntry<'_>,
    groups: &[super::GroupOutline],
    kind: EntryKind,
    at: &str,
    seen: &mut Seen,
    summary: &mut SourceSummary,
) -> Result<bool, ImportError> {
    // The heading of the section is the category, unless a line names one; as a field
    // it is compared like any other.
    set_category(&mut draft, kind, &groups[raw.group].title, at);
    let prose = crate::entry::without_blank_edges(&kept.join("\n")).to_owned();
    if !prose.is_empty() {
        draft.add_prose(prose.clone(), prose, origin);
    }
    run.take(draft, raw.line, seen, summary)
}

/// The entry of the name `p` of a paragraph with a bold start: its part of the paragraph
/// as prose, the heading of its section as category, and the stage of a draft.
fn paragraph_draft(
    p: &source::BoldParagraph,
    kind: EntryKind,
    index: usize,
    file: &str,
    group: &str,
) -> Draft {
    let at = place(file, p.line);
    let mut draft = Draft::new(kind, p.name.trim().to_owned(), index, at.clone());
    draft.paragraph = true;
    set_category(&mut draft, kind, group, &at);
    draft.add_prose(
        p.text.clone(),
        p.text.clone(),
        Origin::new(index, Lines::From(p.text_line)),
    );
    draft
}

/// Sets the heading `group` of its section as category of `draft`, if `kind` has one.
fn set_category(draft: &mut Draft, kind: EntryKind, group: &str, at: &str) {
    if let Some(field) = field_of(kind, "kategorie")
        && let Some(value) = value_for(field, group)
    {
        draft.set(field, value, at);
    }
}

/// Reads the rows of a CSV source into `run`.
fn csv(
    run: &mut Run<'_>,
    index: usize,
    source: &Source,
    mapping: &Mapping,
    summary: &mut SourceSummary,
) -> Result<bool, ImportError> {
    let table = source::table(source)?;
    if mapping.columns.len() != table.headers.len() {
        return Err(mapping_error(
            &source.file,
            "Die Zuordnung passt nicht zu den Spalten der Datei.",
        ));
    }
    let kind = mapping
        .csv_kind
        .ok_or_else(|| mapping_error(&source.file, "Für die Datei ist kein Typ gewählt."))?;
    let mut names = mapping
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == ColumnTarget::Name)
        .map(|(i, _)| i);
    let (Some(name_column), None) = (names.next(), names.next()) else {
        return Err(mapping_error(
            &source.file,
            "Genau eine Spalte muss der Name des Eintrags sein.",
        ));
    };
    let mut seen = Seen::default();
    let mut added = false;
    for row in &table.rows {
        let name = crate::one_line(&row.cells[name_column]);
        let name = name.trim();
        if name.is_empty() {
            summary.left_out += 1;
            run.skip(
                &source.file,
                Some(row.line),
                "",
                "Die Zeile hat keinen Namen.",
            );
            continue;
        }
        let at = place(&source.file, row.line);
        let mut draft = Draft::new(kind, name.to_owned(), index, at.clone());
        for ((cell, target), header) in row.cells.iter().zip(&mapping.columns).zip(&table.headers) {
            if cell.is_empty() {
                continue;
            }
            let taken = match target {
                ColumnTarget::Skip | ColumnTarget::Name => true,
                ColumnTarget::Field(key) => field_of(kind, key).is_some_and(|field| {
                    let set =
                        value_for(field, cell).is_some_and(|value| draft.set(field, value, &at));
                    if !set {
                        draft.note(stays(field, header, &source.file, row.line));
                    }
                    set
                }),
                ColumnTarget::Section(title) => section_of(kind, title)
                    .map(|title| {
                        draft.add_section_from(
                            title,
                            cell,
                            Origin::new(index, Lines::Fixed(row.line)),
                        );
                    })
                    .is_some(),
                ColumnTarget::Prose => false,
            };
            if !taken {
                let glue = if cell.contains('\n') { "\n\n" } else { " " };
                draft.add_prose(
                    format!("**{header}:**{glue}{cell}"),
                    cell.clone(),
                    Origin::new(index, Lines::Fixed(row.line)),
                );
            }
        }
        added |= run.take(draft, row.line, &mut seen, summary)?;
    }
    Ok(added)
}

/// The text of an entry, its notes and the entry as Writer reads it.
type Rendered = (String, Vec<String>, Entry);

/// The text of the file of `draft`, built field by field with the functions the form
/// uses, so that the file reads back as what the plan shows.
fn render(draft: &Draft) -> Result<Rendered, String> {
    let kind = draft.kind;
    let unreadable = |_| "Aus dem Eintrag wird kein Text, den Writer wieder lesen kann.".to_owned();
    let mut text = format!("---\nname: {}\n---\n", entry_edit::name_value(&draft.name));
    let stage = if draft.paragraph {
        "entwurf"
    } else {
        "importiert"
    };
    text = entry_edit::set_field(kind, &text, "stand", FieldValue::Text(stage.into()))
        .map_err(unreadable)?;
    let mut notes = Vec::new();
    if draft.paragraph {
        notes.push("Aus einem Absatz mit fettem Anfang, angelegt als Entwurf.".to_owned());
    }
    let mut prose: Vec<String> = draft.prose.iter().map(|p| p.written.clone()).collect();
    for (field, value, _) in &draft.fields {
        match entry_edit::set_field(kind, &text, field.key, value.clone()) {
            Ok(changed) => text = changed,
            Err(_) => {
                prose.push(format!("**{}:** {}", field.label, shown(value)));
                notes.push(format!(
                    "Der Wert für `{}` passt nicht ins Feld und steht im Freitext.",
                    field.label
                ));
            }
        }
    }
    for Section {
        title,
        text: section,
        ..
    } in &draft.sections
    {
        match entry_edit::set_section(kind, &text, title, section) {
            Ok(changed) => text = changed,
            Err(_) => {
                prose.push(format!("**{title}:**\n\n{section}"));
                notes.push(format!(
                    "Der Text für den Abschnitt `{title}` steht im Freitext."
                ));
            }
        }
    }
    text = entry_edit::set_prose(kind, &text, &prose.join("\n\n")).map_err(|_| {
        "Der Text enthält Überschriften, die Writer als Abschnitt des Formulars lesen würde."
            .to_owned()
    })?;
    text = entry_edit::with_aliases(kind, None, &text);
    if text.len() as u64 > MAX_MARKDOWN_BYTES {
        return Err("Der Eintrag wäre größer, als Writer Dateien liest.".into());
    }
    let read = read_entry(kind, &draft.id, &text);
    let has_errors = read.has_errors();
    match read.value {
        Some(entry) if entry.name == draft.name && !has_errors => Ok((text, notes, entry)),
        _ => Err("Aus dem Eintrag wird kein Text, den Writer wieder lesen kann.".into()),
    }
}

/// `text` with the name of every wiki-link in `new` replaced by its new name; the
/// section after `#` and the text after `|` stay.
fn relink(text: &str, new: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for target in targets(text) {
        let Some(name) = (target.kind == TargetKind::WikiLink)
            .then(|| new.get(&target.raw))
            .flatten()
        else {
            continue;
        };
        let span = target.path.bytes;
        if span.start < at || text.get(span.start..span.end) != Some(target.raw.as_str()) {
            continue;
        }
        out.push_str(&text[at..span.start]);
        out.push_str(name);
        at = span.end;
    }
    out.push_str(&text[at..]);
    out
}

/// What the links of `draft` lead to after the import, among the entries `resolver`
/// knows: the new names of links to a heading whose entry has a shorter name, and the
/// links that lead to no entry, at most `room` of them as [`OpenLink`] with `files`
/// naming the sources, and how many there are.
fn check_links(
    draft: &Draft,
    resolver: &Resolver<'_>,
    retitled: &HashMap<String, Option<(EntryKind, String)>>,
    files: &[String],
    room: usize,
) -> (HashMap<String, String>, Vec<OpenLink>, usize) {
    let mut new: HashMap<String, String> = HashMap::new();
    let mut open = Vec::new();
    let mut count = 0;
    for (target, source, line) in draft.links() {
        if new.contains_key(&target) {
            continue;
        }
        let ambiguous = match resolver.resolve(&target) {
            Resolution::Entry { .. } => continue,
            Resolution::Ambiguous(_) => true,
            Resolution::Missing => false,
        };
        let renamed = retitled
            .get(&crate::wiki::fold(target.trim()))
            .cloned()
            .flatten()
            .filter(|_| !ambiguous)
            .and_then(|(kind, id)| {
                let entry = resolver.entry(kind, &id)?;
                let wanted = Resolution::Entry {
                    kind,
                    id: entry.id.clone(),
                };
                // The name if it leads there alone and reads as a name in a link, else
                // the path.
                let plain = !entry.name.contains(['|', '#', '[', ']', '\n']);
                Some(if plain && resolver.resolve(&entry.name) == wanted {
                    entry.name.clone()
                } else {
                    format!("{}/{}", kind.folder(), entry.id)
                })
            });
        if let Some(name) = renamed {
            new.insert(target, name);
            continue;
        }
        count += 1;
        if open.len() < room {
            open.push(OpenLink {
                file: files.get(source).cloned().unwrap_or_default(),
                line,
                entry: draft.name.clone(),
                target,
                ambiguous,
            });
        }
    }
    (new, open, count)
}

/// Checks the links of a draft that renders and renames those to a shortened heading,
/// as [`check_links`] does. Returns the draft rendered again after a rename, the open
/// links up to `room` and their number. When the renamed draft does not render, it is
/// left as it was and its renamed links count as open.
fn relink_draft(
    draft: &mut Draft,
    resolver: &Resolver<'_>,
    retitled: &HashMap<String, Option<(EntryKind, String)>>,
    files: &[String],
    room: usize,
) -> (Option<Rendered>, Vec<OpenLink>, usize) {
    let (new, open, count) = check_links(draft, resolver, retitled, files, room);
    if new.is_empty() {
        return (None, open, count);
    }
    let prose: Vec<String> = draft.prose.iter().map(|p| p.written.clone()).collect();
    let sections: Vec<String> = draft.sections.iter().map(|s| s.text.clone()).collect();
    let notes = draft.notes.len();
    let mut renamed: Vec<_> = new.iter().collect();
    renamed.sort();
    for (old, name) in renamed {
        draft.note(format!(
            "Der Verweis [[{old}]] heißt jetzt [[{name}]], weil der Import den Namen gekürzt hat."
        ));
    }
    for part in &mut draft.prose {
        part.written = relink(&part.written, &new);
    }
    for section in &mut draft.sections {
        section.text = relink(&section.text, &new);
    }
    if let Ok(again) = render(draft) {
        return (Some(again), open, count);
    }
    for (part, written) in draft.prose.iter_mut().zip(prose) {
        part.written = written;
    }
    for (section, text) in draft.sections.iter_mut().zip(sections) {
        section.text = text;
    }
    draft.notes.truncate(notes);
    let (_, open, count) = check_links(draft, resolver, &HashMap::new(), files, room);
    (None, open, count)
}

pub(crate) fn plan(root: &Path, sources: &[MappedSource]) -> Result<ImportPlan, ImportError> {
    if sources.len() > MAX_SOURCES {
        return Err(ImportError::TooManySources);
    }
    let folder = load_series(root)?;
    let mut run = Run {
        present: Present::new(root, &folder.entries),
        drafts: Vec::new(),
        index: HashMap::new(),
        existing: Vec::new(),
        existing_index: HashMap::new(),
        conflicts: Vec::new(),
        skipped: Vec::new(),
        summaries: Vec::new(),
        total: 0,
        skipped_total: 0,
        conflicts_total: 0,
        unlisted: HashMap::new(),
        retitled: HashMap::new(),
    };
    let mut prints: Vec<String> = Vec::new();
    let mut paths: HashSet<&Path> = HashSet::new();
    let mut names: HashSet<String> = HashSet::new();
    for (index, mapped) in sources.iter().enumerate() {
        let read = source::read(&mapped.path)?;
        if !paths.insert(mapped.path.as_path()) {
            return Err(ImportError::SameSourceTwice(read.file));
        }
        // Places name a source by its file name, so two of one name could not be told apart.
        if !names.insert(read.file.to_lowercase()) {
            return Err(ImportError::SameName(read.file));
        }
        if read.fingerprint != mapped.mapping.fingerprint {
            return Err(ImportError::SourceChanged(read.file));
        }
        let mut summary = SourceSummary {
            file: read.file.clone(),
            entries: 0,
            new_entries: 0,
            merged: 0,
            existing: 0,
            not_imported: 0,
            left_out: 0,
            text_blocks: 0,
            adds_nothing: false,
        };
        let conflicts_before = run.conflicts_total;
        let added = if read.csv {
            csv(&mut run, index, &read, &mapped.mapping, &mut summary)?
        } else {
            markdown(&mut run, index, &read, &mapped.mapping, &mut summary)?
        };
        // A copy repeats: every entry is known and none says anything else.
        summary.adds_nothing = summary.entries > 0
            && !added
            && summary.not_imported == 0
            && run.conflicts_total == conflicts_before;
        prints.push(read.fingerprint);
        run.summaries.push(summary);
    }

    // Every draft once, to know the entries after the import.
    let first: Vec<_> = run.drafts.iter().map(render).collect();
    let resolver = Resolver::new(
        folder.entries.iter().chain(
            first
                .iter()
                .filter_map(|r| r.as_ref().ok().map(|(.., e)| e)),
        ),
    );
    let files: Vec<String> = run.summaries.iter().map(|s| s.file.clone()).collect();
    let order = |kind: EntryKind| EntryKind::ALL.iter().position(|k| *k == kind);
    // Open links by kind, in the order the entries are shown.
    let mut open_by_kind: Vec<Vec<OpenLink>> = vec![Vec::new(); EntryKind::ALL.len()];
    let mut open_links_total = 0;
    let mut checked = Vec::with_capacity(first.len());
    for (draft, rendered) in run.drafts.iter_mut().zip(first.iter()) {
        if rendered.is_err() {
            checked.push(None);
            continue;
        }
        let list = order(draft.kind).and_then(|at| open_by_kind.get_mut(at));
        let room = list
            .as_ref()
            .map_or(0, |l| MAX_LISTED.saturating_sub(l.len()));
        let (again, open, count) = relink_draft(draft, &resolver, &run.retitled, &files, room);
        open_links_total += count;
        if let Some(list) = list {
            list.extend(open);
        }
        checked.push(again);
    }
    let mut entries: Vec<PlannedEntry> = Vec::new();
    for ((draft, rendered), again) in run.drafts.into_iter().zip(first).zip(checked) {
        let rendered = again.map_or(rendered, Ok);
        match rendered {
            Ok((text, mut notes, _)) => {
                notes.splice(0..0, draft.notes.iter().cloned());
                entries.push(PlannedEntry {
                    kind: draft.kind,
                    id: draft.id,
                    name: draft.name,
                    status: PlanStatus::New,
                    text,
                    places: draft.places,
                    notes,
                });
            }
            Err(reason) => {
                let summary = &mut run.summaries[draft.source];
                summary.new_entries = summary.new_entries.saturating_sub(1);
                summary.not_imported += 1;
                let file = summary.file.clone();
                // No source that named it is a copy of something that is there, and
                // none of the later ones adds to it.
                for (at, summary) in run.summaries.iter_mut().enumerate() {
                    let named = format!("{}, Zeile ", summary.file);
                    if draft.places.iter().any(|p| p.starts_with(&named)) {
                        summary.adds_nothing = false;
                        if at != draft.source {
                            summary.merged = summary.merged.saturating_sub(1);
                            summary.not_imported += 1;
                        }
                    }
                }
                run.skipped_total += 1;
                if run.skipped.len() < MAX_LISTED {
                    run.skipped.push(Skipped {
                        file,
                        line: None,
                        what: crate::shown(&draft.name),
                        reason,
                    });
                }
                // What other sources said about it is no conflict of an entry any more.
                let before = run.conflicts.len();
                run.conflicts
                    .retain(|c| !(c.kind == draft.kind && c.id == draft.id));
                let beyond = run
                    .unlisted
                    .remove(&(draft.kind, draft.id.clone()))
                    .unwrap_or(0);
                run.conflicts_total -= before - run.conflicts.len() + beyond;
            }
        }
    }
    entries.extend(run.existing);
    entries.sort_by_key(|e| order(e.kind));
    let mut open_links: Vec<OpenLink> = open_by_kind.into_iter().flatten().collect();
    open_links.truncate(MAX_LISTED);

    let mut parts: Vec<&str> = prints.iter().map(String::as_str).collect();
    for entry in &entries {
        parts.push(entry.kind.folder());
        parts.push(&entry.id);
        parts.push(match entry.status {
            PlanStatus::New => "neu",
            PlanStatus::Existing => "vorhanden",
        });
        parts.push(&entry.text);
    }
    Ok(ImportPlan {
        fingerprint: fingerprint(parts),
        sources: run.summaries,
        entries,
        conflicts: run.conflicts,
        conflicts_total: run.conflicts_total,
        skipped: run.skipped,
        skipped_total: run.skipped_total,
        open_links,
        open_links_total,
    })
}
