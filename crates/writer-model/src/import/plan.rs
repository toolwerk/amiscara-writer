//! Turns sources and their mappings into the plan of an import: the entries that would
//! be created, each with its whole text, and everything the author has to know before.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use super::source::{self, Document, Source, Title, takes_text};
use super::{
    ColumnTarget, Conflict, ConflictValue, ImportError, ImportPlan, LabelPart, MAX_FIELD_CHARS,
    MAX_IMPORT_ENTRIES, MAX_LISTED, MAX_SOURCES, MappedSource, Mapping, PlanStatus, PlannedEntry,
    Skipped, SourceSummary, Target, fingerprint,
};
use crate::entry::{Entry, EntryKind, read_entry};
use crate::entry_edit::{self, FieldValue};
use crate::entry_file::{file_id, taken_name};
use crate::folder::{ALMANAC, MAX_MARKDOWN_BYTES, load_series};
use crate::form::{FormField, ValueKind};

/// Most notes one entry carries.
const MAX_NOTES: usize = 20;

/// Longest name of an entry in characters.
const MAX_NAME_CHARS: usize = 200;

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
    let raw = crate::one_line(raw);
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().count() > MAX_FIELD_CHARS || !takes_text(field.value) {
        return None;
    }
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
    sections: Vec<(&'static str, String)>,
    /// Paragraphs of the prose: as written into the entry, and the words of the source
    /// in them, which is what another source is compared with.
    prose: Vec<(String, String)>,
    places: Vec<String>,
    notes: Vec<String>,
    /// Whether every source names it only in a paragraph with a bold start: a draft.
    paragraph: bool,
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
        self.prose.iter().map(|(text, _)| text.len()).sum::<usize>()
            + self
                .sections
                .iter()
                .map(|(_, text)| text.len())
                .sum::<usize>()
    }

    /// Sets `field` unless it has a value; says whether it was set.
    fn set(&mut self, field: &'static FormField, value: FieldValue, place: &str) -> bool {
        if self.fields.iter().any(|(f, ..)| f.key == field.key) {
            return false;
        }
        self.fields.push((field, value, place.to_owned()));
        true
    }

    fn add_section(&mut self, title: &'static str, text: &str) {
        match self.sections.iter_mut().find(|(t, _)| *t == title) {
            Some((_, present)) => {
                present.push_str("\n\n");
                present.push_str(text);
            }
            None => self.sections.push((title, text.to_owned())),
        }
    }

    /// What it says in text so far, paragraph by paragraph and each text as a whole.
    fn said(&self) -> Said {
        Said::new(
            self.prose
                .iter()
                .flat_map(|(written, said)| [written.as_str(), said.as_str()])
                .chain(self.sections.iter().map(|(_, text)| text.as_str()))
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

    /// Takes the entry `draft` of the source `summary` is about. `line` is where it
    /// stands. Says whether the source added something by it.
    fn take(
        &mut self,
        mut draft: Draft,
        line: usize,
        seen: &mut HashSet<(EntryKind, String)>,
        summary: &mut SourceSummary,
    ) -> Result<bool, ImportError> {
        self.total += 1;
        if self.total > MAX_IMPORT_ENTRIES {
            return Err(ImportError::TooManyEntries);
        }
        summary.entries += 1;
        let file = summary.file.clone();
        let id = file_id(&draft.name).filter(|_| draft.name.chars().count() <= MAX_NAME_CHARS);
        let Some(id) = id else {
            summary.not_imported += 1;
            let reason = if draft.name.chars().count() > MAX_NAME_CHARS {
                "Der Name ist länger als 200 Zeichen."
            } else {
                "Aus dem Namen lässt sich kein Dateiname bilden."
            };
            self.skip(&file, Some(line), &draft.name, reason);
            return Ok(false);
        };
        draft.id.clone_from(&id);
        let key = (draft.kind, id);
        if !seen.insert(key.clone()) {
            summary.not_imported += 1;
            self.skip(
                &file,
                Some(line),
                &draft.name,
                "Ein Eintrag dieses Typs mit demselben Dateinamen steht weiter oben in der Datei.",
            );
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
            .any(|(written, source)| !said.holds(written) && !said.holds(source));
        if new_prose || draft.sections.iter().any(|(_, text)| !said.holds(text)) {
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
        for (title, text) in draft.sections {
            if !said.holds(&text) {
                target.add_section(title, &text);
                added = true;
            }
        }
        for part in draft.prose {
            if !said.holds(&part.1) {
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
    let document = Document::new(&source.text);
    // Only paragraphs of sections with a kind become entries.
    let take: Vec<bool> = (mapping.paragraphs.iter().zip(&mapping.groups))
        .map(|(on, kind)| *on && kind.is_some())
        .collect();
    let parts = document.parts_taking(mapping.entry_level, Some(&take));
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
    if !mapping.paragraphs.is_empty() && mapping.paragraphs.len() != mapping.groups.len() {
        return Err(mapping_error(
            &source.file,
            "Die Zuordnung passt nicht zu den Abschnitten der Datei.",
        ));
    }
    // The kind of the entries of the paragraphs with a bold start of a section, if they
    // are entries.
    let bold = |group: usize| {
        mapping.groups[group].filter(|_| mapping.paragraphs.get(group) == Some(&true))
    };
    let chosen: usize = (0..parts.groups.len())
        .filter(|group| bold(*group).is_some())
        .map(|group| parts.groups[group].paragraphs)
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
            .filter(|(group, _)| bold(*group).is_some())
            .map(|(_, n)| n)
            .sum::<usize>();
    summary.text_blocks = unlisted;
    for block in &parts.blocks {
        let shown = match (block.group.and_then(bold), &block.rest) {
            (None, _) => Some((block.line, &block.shown)),
            (Some(_), rest) => rest.as_ref().map(|(line, start)| (*line, start)),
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
    let targets = Targets::new(mapping);
    let mut seen = HashSet::new();
    let mut added = false;
    // The paragraphs with a bold start that are entries, in the order of the file.
    let mut paragraphs = parts
        .paragraphs
        .iter()
        .filter_map(|p| bold(p.group).map(|kind| (p, kind)))
        .peekable();
    for (index_of_raw, raw) in parts.entries.iter().enumerate() {
        while let Some((p, kind)) = paragraphs.next_if(|(p, _)| p.line < raw.line) {
            added |= run.take(
                paragraph_draft(p, kind, index, &source.file, &parts.groups[p.group].title),
                p.line,
                &mut seen,
                summary,
            )?;
        }
        // Lines of paragraphs that become entries of their own leave this one.
        let inner: Vec<(usize, usize)> = parts
            .paragraphs
            .iter()
            .filter(|p| p.inside == Some(index_of_raw) && bold(p.group).is_some())
            .map(|p| (p.line, p.last_line))
            .collect();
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
        let title = Title::of(raw.title);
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
        let mut draft = Draft::new(kind, name.trim().to_owned(), index, at.clone());
        for (field, value) in dash.into_iter().chain(brackets) {
            draft.set(field, value, &at);
        }
        let mut kept: Vec<&str> = Vec::new();
        // Whether a line was taken out since the last one kept.
        let mut gap = false;
        for line in &raw.body {
            if inner
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&line.line))
            {
                gap = true;
                continue;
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
                            .map(|title| draft.add_section(title, value))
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
        } else {
            added |= heading_entry(
                run,
                draft,
                kept,
                raw,
                &parts.groups,
                kind,
                &at,
                &mut seen,
                summary,
            )?;
        }
        while let Some((p, kind)) = paragraphs.next_if(|(p, _)| p.inside == Some(index_of_raw)) {
            added |= run.take(
                paragraph_draft(p, kind, index, &source.file, &parts.groups[p.group].title),
                p.line,
                &mut seen,
                summary,
            )?;
        }
    }
    for (p, kind) in paragraphs {
        added |= run.take(
            paragraph_draft(p, kind, index, &source.file, &parts.groups[p.group].title),
            p.line,
            &mut seen,
            summary,
        )?;
    }
    Ok(added)
}

/// Adds the category and the prose `kept` to `draft` of the heading `raw` and takes it.
#[allow(clippy::too_many_arguments)]
fn heading_entry(
    run: &mut Run<'_>,
    mut draft: Draft,
    kept: Vec<&str>,
    raw: &source::RawEntry<'_>,
    groups: &[super::GroupOutline],
    kind: EntryKind,
    at: &str,
    seen: &mut HashSet<(EntryKind, String)>,
    summary: &mut SourceSummary,
) -> Result<bool, ImportError> {
    {
        // The heading of the section is the category, unless a line names one; as a
        // field it is compared like any other.
        let group = &groups[raw.group].title;
        if let Some(field) = field_of(kind, "kategorie")
            && let Some(value) = value_for(field, group)
        {
            draft.set(field, value, at);
        }
    }
    let prose = crate::entry::without_blank_edges(&kept.join("\n")).to_owned();
    if !prose.is_empty() {
        draft.prose.push((prose.clone(), prose));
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
    if let Some(field) = field_of(kind, "kategorie")
        && let Some(value) = value_for(field, group)
    {
        draft.set(field, value, &at);
    }
    draft.prose.push((p.text.clone(), p.text.clone()));
    draft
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
    let mut seen = HashSet::new();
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
                    .map(|title| draft.add_section(title, cell))
                    .is_some(),
                ColumnTarget::Prose => false,
            };
            if !taken {
                let glue = if cell.contains('\n') { "\n\n" } else { " " };
                draft
                    .prose
                    .push((format!("**{header}:**{glue}{cell}"), cell.clone()));
            }
        }
        added |= run.take(draft, row.line, &mut seen, summary)?;
    }
    Ok(added)
}

/// The text of the file of `draft`, built field by field with the functions the form
/// uses, so that the file reads back as what the plan shows.
fn render(draft: &Draft) -> Result<(String, Vec<String>), String> {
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
    let mut prose: Vec<String> = draft.prose.iter().map(|(text, _)| text.clone()).collect();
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
    for (title, section) in &draft.sections {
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
    if text.len() as u64 > MAX_MARKDOWN_BYTES {
        return Err("Der Eintrag wäre größer, als Writer Dateien liest.".into());
    }
    let read = read_entry(kind, &draft.id, &text);
    let kept = read
        .value
        .as_ref()
        .is_some_and(|entry| entry.name == draft.name);
    if !kept || read.has_errors() {
        return Err("Aus dem Eintrag wird kein Text, den Writer wieder lesen kann.".into());
    }
    Ok((text, notes))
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

    let mut entries: Vec<PlannedEntry> = Vec::new();
    for draft in run.drafts {
        match render(&draft) {
            Ok((text, mut notes)) => {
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
    let order = |kind: EntryKind| EntryKind::ALL.iter().position(|k| *k == kind);
    entries.sort_by_key(|e| order(e.kind));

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
    })
}
