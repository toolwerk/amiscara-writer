//! Reads a source of an import and takes it apart: a Markdown file into sections,
//! entries and field lines, a CSV file into columns. Nothing here decides what becomes
//! of them, [`super::plan`] does.

use std::collections::HashSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use super::csv::{self, Table};
use super::{
    ColumnOutline, ColumnTarget, CsvOutline, GroupOutline, HeadingOutline, ImportError,
    LabelMapping, LabelOutline, LabelPart, MAX_GROUPS, MAX_IMPORT_ENTRIES, MAX_LISTED,
    MAX_SOURCE_MB, Mapping, MarkdownOutline, OutlineContent, SourceOutline, Target, fingerprint,
};
use crate::entry::{EntryKind, Hidden};
use crate::entry_file::file_id;
use crate::folder::MAX_MARKDOWN_BYTES;
use crate::form::ValueKind;
use crate::text::lines;
use crate::yaml;

/// Most lines of a Markdown file.
pub(crate) const MAX_SOURCE_LINES: usize = 200_000;
/// Longest name of a field line in characters.
const MAX_LABEL_CHARS: usize = 80;
/// Most different names of field lines one file is asked about; further ones stay prose.
pub(crate) const MAX_LABELS: usize = 300;
/// Longest name of an entry in characters, as the plan takes it.
pub(crate) const MAX_ENTRY_NAME_CHARS: usize = 200;

/// The file name of an entry called `name`; `None` if the name gives none or is longer
/// than [`MAX_ENTRY_NAME_CHARS`].
pub(crate) fn file_name_of(name: &str) -> Option<String> {
    file_id(name).filter(|_| name.chars().count() <= MAX_ENTRY_NAME_CHARS)
}

/// A file as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    /// File name with extension.
    pub file: String,
    /// Without byte order mark.
    pub text: String,
    pub fingerprint: String,
    pub csv: bool,
}

fn refuse(file: &str, reason: impl Into<String>) -> ImportError {
    ImportError::Source {
        file: file.to_owned(),
        reason: reason.into(),
    }
}

/// Reads the file at `path`. A link is not followed, and no more than
/// [`MAX_MARKDOWN_BYTES`] are read whatever the file says about its size.
pub(crate) fn read(path: &Path) -> Result<Source, ImportError> {
    let csv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    // The name goes into messages and places: on one line, without characters that
    // change the direction of text.
    let file = path.file_name().map_or_else(String::new, |n| {
        crate::one_line(&n.to_string_lossy()).trim().to_owned()
    });
    let plain = |file: &str| -> Result<fs::Metadata, ImportError> {
        let meta = fs::symlink_metadata(path)
            .map_err(|e| refuse(file, format!("Die Datei ist nicht lesbar: {e}.")))?;
        if meta.file_type().is_symlink() {
            return Err(refuse(
                file,
                "Die Datei ist eine Verknüpfung, Writer folgt ihr nicht.",
            ));
        }
        if !meta.file_type().is_file() {
            return Err(refuse(file, "Das ist keine Datei."));
        }
        Ok(meta)
    };
    let looked_at = plain(&file)?;
    let opened = fs::File::open(path)
        .map_err(|e| refuse(&file, format!("Die Datei ist nicht lesbar: {e}.")))?;
    // What was opened is the file that was looked at, not a link put there meanwhile.
    plain(&file)?;
    let same_file = opened
        .metadata()
        .is_ok_and(|m| m.is_file() && same_file(&m, &looked_at));
    if !same_file {
        return Err(refuse(
            &file,
            "Die Datei wurde beim Lesen ausgetauscht, Writer liest sie nicht.",
        ));
    }
    let mut bytes = Vec::new();
    opened
        .take(MAX_MARKDOWN_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| refuse(&file, format!("Die Datei ist nicht lesbar: {e}.")))?;
    if bytes.len() as u64 > MAX_MARKDOWN_BYTES {
        return Err(refuse(
            &file,
            format!("Die Datei ist größer als {MAX_SOURCE_MB} MB."),
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        refuse(
            &file,
            "Die Datei ist kein Text in UTF-8. Bitte in UTF-8 sichern und erneut wählen.",
        )
    })?;
    let fingerprint = fingerprint([text.as_str()]);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
    if text.contains('\0') {
        return Err(refuse(&file, "Die Datei ist kein Text."));
    }
    // Every line costs memory several times over while a file is taken apart.
    if !csv && lines(&text).nth(MAX_SOURCE_LINES).is_some() {
        return Err(refuse(
            &file,
            format!("Die Datei hat mehr als {MAX_SOURCE_LINES} Zeilen."),
        ));
    }
    Ok(Source {
        file,
        text,
        fingerprint,
        csv,
    })
}

/// Whether `a` and `b` are about one file.
#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// Level (1 to 6) and text of a heading written with `#`, without a closing run of `#`,
/// by the rule of the entries.
fn heading(line: &str) -> Option<(u8, &str)> {
    crate::entry::heading_up_to(line, 6)
        .and_then(|(level, title)| u8::try_from(level).ok().map(|level| (level, title)))
}

/// A Markdown file line by line.
pub(crate) struct Document<'a> {
    /// The lines under the front matter, without their line breaks.
    rows: Vec<&'a str>,
    /// Number of the first of them in the file.
    first_line: usize,
    /// The heading of every row that is one outside code blocks and comments.
    headings: Vec<Option<(u8, &'a str)>>,
    hidden: Hidden,
}

impl<'a> Document<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let (body, first_line) = yaml::body(text);
        let hidden = Hidden::new(body);
        let rows: Vec<&str> = lines(body)
            .map(|l| l.trim_end_matches(['\r', '\n']))
            .collect();
        let headings = rows
            .iter()
            .enumerate()
            .map(|(i, row)| if hidden.holds(i) { None } else { heading(row) })
            .collect();
        Self {
            rows,
            first_line,
            headings,
            hidden,
        }
    }

    /// Number of headings of the levels 1 to 6.
    pub(crate) fn heading_counts(&self) -> [usize; 6] {
        let mut counts = [0; 6];
        for (level, _) in self.headings.iter().flatten() {
            counts[usize::from(*level) - 1] += 1;
        }
        counts
    }

    /// The level with the most headings, the deeper one of two; `None` without headings.
    pub(crate) fn suggested_level(&self) -> Option<u8> {
        let counts = self.heading_counts();
        (1..=6u8)
            .filter(|level| counts[usize::from(*level) - 1] > 0)
            .max_by_key(|level| (counts[usize::from(*level) - 1], *level))
    }

    /// The file with the headings of `level` as entries.
    pub(crate) fn parts(&self, level: u8) -> Parts<'a> {
        self.parts_taking(level, None)
    }

    /// Like [`Self::parts`], but keeps only the paragraphs that `take` chooses; `None`
    /// keeps all.
    pub(crate) fn parts_taking(&self, level: u8, take: Option<Take>) -> Parts<'a> {
        let mut parts = Parts {
            take,
            ..Parts::default()
        };
        // Row of the nearest heading above with a lower level, and its group once it has one.
        let mut above: Option<usize> = None;
        let mut group_of_above: Option<usize> = None;
        let mut open: Option<RawEntry<'a>> = None;
        // Rows of the loose text since the last heading of the entry level or above.
        let mut loose: Vec<usize> = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            let line = self.first_line + i;
            match self.headings[i] {
                Some((found, title)) if found == level => {
                    self.loose_text(&loose, &mut parts, above, &mut group_of_above);
                    loose.clear();
                    parts.keep(open.take());
                    parts.entries_total += 1;
                    let group = parts.group_of(self, above, &mut group_of_above);
                    parts.groups[group].entries += 1;
                    open = Some(RawEntry {
                        group,
                        title,
                        line,
                        body: Vec::new(),
                        collection: false,
                    });
                }
                Some((found, _)) if found < level => {
                    self.loose_text(&loose, &mut parts, above, &mut group_of_above);
                    loose.clear();
                    parts.keep(open.take());
                    above = Some(i);
                    group_of_above = None;
                }
                _ => match open.as_mut() {
                    Some(entry) => entry.body.push(BodyLine {
                        text: row,
                        line,
                        field: None,
                    }),
                    None => loose.push(i),
                },
            }
        }
        self.loose_text(&loose, &mut parts, above, &mut group_of_above);
        parts.keep(open.take());
        for index in 0..parts.entries.len() {
            let mut entry = std::mem::replace(
                &mut parts.entries[index],
                RawEntry {
                    group: 0,
                    title: "",
                    line: 0,
                    body: Vec::new(),
                    collection: false,
                },
            );
            self.mark_fields(&mut entry);
            self.bold_in_entry(&entry, index, &mut parts);
            entry.collection = self.collection(&entry);
            parts.groups[entry.group].headings.push(HeadingOutline {
                line: entry.line,
                title: crate::one_line(entry.title).trim().to_owned(),
                collection: entry.collection,
            });
            parts.entries[index] = entry;
        }
        // Loose paragraphs were found before those within entries; the plan takes them
        // in the order of the file.
        parts.paragraphs.sort_by_key(|p| p.line);
        parts
    }

    /// Reads the loose text `rows` between two headings: its paragraphs with a bold
    /// start belong to the section above, the rest is one block of text without entry.
    fn loose_text(
        &self,
        rows: &[usize],
        parts: &mut Parts<'a>,
        above: Option<usize>,
        group_of_above: &mut Option<usize>,
    ) {
        let mut block: Option<Block> = None;
        for unit in self.units(rows) {
            let first = unit[0];
            let line = self.first_line + first;
            let found = self.bold_unit(&unit);
            let block = block.get_or_insert_with(|| Block {
                line,
                shown: crate::shown(self.rows[first].trim()),
                group: None,
                rest: None,
            });
            if found.is_empty() {
                block
                    .rest
                    .get_or_insert_with(|| (line, crate::shown(self.rows[first].trim())));
                continue;
            }
            let group = parts.group_of(self, above, group_of_above);
            block.group = Some(group);
            parts.add_paragraphs(
                Start::Name,
                group,
                None,
                (line, self.first_line + unit[unit.len() - 1]),
                found,
            );
        }
        if let Some(block) = block {
            parts.blocks_total += 1;
            if parts.blocks.len() < MAX_LISTED {
                parts.blocks.push(block);
            } else if let (Some(group), None) = (block.group, &block.rest) {
                if parts.unlisted_paragraphs_only.len() <= group {
                    parts.unlisted_paragraphs_only.resize(group + 1, 0);
                }
                parts.unlisted_paragraphs_only[group] += 1;
            }
        }
    }

    /// The paragraphs with a bold start in the text of the entry at `index`: those with a
    /// label, among them every field line, and the others.
    fn bold_in_entry(&self, entry: &RawEntry<'a>, index: usize, parts: &mut Parts<'a>) {
        let first_row = entry.line + 1 - self.first_line;
        let rows: Vec<usize> = entry
            .body
            .iter()
            .enumerate()
            .filter(|(_, line)| line.field.is_none())
            .map(|(i, _)| first_row + i)
            .collect();
        let mut units = Vec::new();
        for unit in self.units(&rows) {
            if label_start(self.rows[unit[0]]) {
                // Each label begins its own paragraph, also without a blank line before.
                units.extend(
                    unit.chunk_by(|_, next| !label_start(self.rows[*next]))
                        .map(<[usize]>::to_vec),
                );
            } else {
                units.push(unit);
            }
        }
        // A field line ends with its value, so it is a paragraph of its own.
        units.extend(
            entry
                .body
                .iter()
                .enumerate()
                .filter(|(_, line)| line.field.is_some())
                .map(|(i, _)| vec![first_row + i]),
        );
        for unit in units {
            // Within an entry `**Name:** value` is a note of the entry unless the author
            // says otherwise, even where it is no field line because text follows or the
            // value begins on the next line.
            let (start, found) = if label_start(self.rows[unit[0]]) {
                (Start::Label, self.labelled_unit(&unit))
            } else {
                (Start::Name, self.bold_unit(&unit))
            };
            if !found.is_empty() {
                let (first, last) = (unit[0], unit[unit.len() - 1]);
                parts.add_paragraphs(
                    start,
                    entry.group,
                    Some(index),
                    (self.first_line + first, self.first_line + last),
                    found,
                );
            }
        }
    }

    /// Whether `row` is a unit of its own that never begins with a bold name: a hidden
    /// row or a heading below the entry level.
    fn apart(&self, row: usize) -> bool {
        self.hidden.holds(row) || self.headings[row].is_some()
    }

    /// `rows` in paragraphs and list items: a blank row, a gap, a hidden row or a heading
    /// ends one, a row that begins a list item starts a new one. Hidden rows and
    /// headings are units of their own.
    fn units(&self, rows: &[usize]) -> Vec<Vec<usize>> {
        let mut units: Vec<Vec<usize>> = Vec::new();
        let mut current: Vec<usize> = Vec::new();
        for &row in rows {
            let text = self.rows[row];
            let ends = text.trim().is_empty()
                || self.apart(row)
                || current.last().is_some_and(|last| last + 1 != row)
                || list_item(text).is_some()
                || current.first().is_some_and(|first| self.apart(*first));
            if ends && !current.is_empty() {
                units.push(std::mem::take(&mut current));
            }
            if !text.trim().is_empty() {
                current.push(row);
            }
        }
        if !current.is_empty() {
            units.push(current);
        }
        units
    }

    /// The text of `unit`; `None` for a hidden row or a heading.
    fn unit_text(&self, unit: &[usize]) -> Option<String> {
        if unit.iter().any(|row| self.apart(*row)) {
            return None;
        }
        let rows: Vec<&str> = unit.iter().map(|row| self.rows[*row]).collect();
        Some(rows.join("\n"))
    }

    /// The name of the label `unit` begins with and all of its text, as one part: what
    /// follows a label is running text, not a list of names. A label without text of its
    /// own, as before a list, is none: it stays with what follows it.
    fn labelled_unit(&self, unit: &[usize]) -> Vec<(usize, String, String)> {
        let Some(text) = self.unit_text(unit) else {
            return Vec::new();
        };
        let body = list_item(&text).unwrap_or(text.trim_start()).trim_end();
        let name = label(self.rows[unit[0]])
            .filter(|(_, rest)| unit.len() > 1 || !rest.trim().is_empty())
            .map(|(bold, _)| label_name(bold))
            .filter(|name| !name.is_empty() && !name.contains('*'));
        name.map(|name| (0, name, body.to_owned()))
            .into_iter()
            .collect()
    }

    /// The names and their parts of `unit`, if it begins with a bold name.
    fn bold_unit(&self, unit: &[usize]) -> Vec<(usize, String, String)> {
        let Some(text) = self.unit_text(unit) else {
            return Vec::new();
        };
        let start = text.len() - text.trim_start().len();
        let body = list_item(&text).unwrap_or(&text[start..]);
        if !body.starts_with("**") {
            return Vec::new();
        }
        split_bold(&text)
    }

    /// Whether the heading of `entry` only gathers other things. With a date in its
    /// title: below it stand, after at most one paragraph of introduction, at least two
    /// list items or paragraphs with a bold start and nothing else. Without one: nothing
    /// but such units, which name at least two entries in bold. A label such as
    /// `**Beruf:** Lotsin` names nothing, so a figure of field lines stays one.
    fn collection(&self, entry: &RawEntry<'a>) -> bool {
        let first_row = entry.line + 1 - self.first_line;
        let rows: Vec<usize> = (first_row..first_row + entry.body.len()).collect();
        let units = self.units(&rows);
        if units.iter().flatten().any(|row| self.apart(*row)) {
            return false;
        }
        let gathered = |unit: &Vec<usize>| {
            let line = self.rows[unit[0]];
            list_item(line).is_some() || line.trim_start().starts_with("**")
        };
        if has_date(entry.title) {
            let rest = match units.split_first() {
                Some((first, rest)) if !gathered(first) => rest,
                _ => &units[..],
            };
            return rest.len() >= 2 && rest.iter().all(gathered);
        }
        if units.is_empty() || !units.iter().all(gathered) {
            return false;
        }
        let names = units
            .iter()
            .filter(|unit| !label_start(self.rows[unit[0]]))
            .flat_map(|unit| self.bold_unit(unit))
            .filter(|(_, name, _)| file_name_of(name).is_some())
            .count();
        names >= 2
    }

    /// Finds the field lines of `entry`: a line `**Name:** value` whose value ends with
    /// the line, so that no sentence is cut in two.
    fn mark_fields(&self, entry: &mut RawEntry<'a>) {
        let first_row = entry.line + 1 - self.first_line;
        let found: Vec<Option<(&str, &str)>> = entry
            .body
            .iter()
            .enumerate()
            .map(|(i, line)| {
                if self.hidden.holds(first_row + i) {
                    None
                } else {
                    field_line(line.text)
                }
            })
            .collect();
        for i in 0..entry.body.len() {
            let Some(field) = found[i] else { continue };
            let alone = entry.body.get(i + 1).is_none_or(|next| {
                next.text.trim().is_empty()
                    || found[i + 1].is_some()
                    || self.headings[first_row + i + 1].is_some()
            });
            if alone {
                entry.body[i].field = Some(field);
            }
        }
    }
}

/// Whether `title` holds a date `2026-12-12` or `12.12.2026`, not only a year and not
/// one end of a span such as the dates of a life `(12.03.1921-04.05.2003)`.
fn has_date(title: &str) -> bool {
    let bytes = title.as_bytes();
    let digits = |from: usize, n: usize| {
        bytes
            .get(from..from + n)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
    };
    let free = |at: Option<usize>| {
        at.and_then(|i| bytes.get(i))
            .is_none_or(|b| !b.is_ascii_digit())
    };
    let dash = ['-', '\u{2013}', '\u{2014}'];
    // A date at `i..end` stands alone unless a dash joins it to another one.
    let alone = |i: usize, end: usize| {
        !title[..i].trim_end().ends_with(dash) && !title[end..].trim_start().starts_with(dash)
    };
    (0..bytes.len()).any(|i| {
        if !free(i.checked_sub(1)) {
            return false;
        }
        let iso = digits(i, 4)
            && bytes.get(i + 4) == Some(&b'-')
            && digits(i + 5, 2)
            && bytes.get(i + 7) == Some(&b'-')
            && digits(i + 8, 2)
            && free(Some(i + 10))
            && alone(i, i + 10);
        let german = (1..=2).any(|day| {
            digits(i, day)
                && bytes.get(i + day) == Some(&b'.')
                && (1..=2).any(|month| {
                    let year = i + day + 1 + month;
                    digits(i + day + 1, month)
                        && bytes.get(year) == Some(&b'.')
                        && digits(year + 1, 4)
                        && free(Some(year + 5))
                        && alone(i, year + 5)
                })
        });
        iso || german
    })
}

/// Name and value of a line `**Name:** value` or `**Name**: value`, also as a list item.
fn field_line(line: &str) -> Option<(&str, &str)> {
    let text = list_item(line).unwrap_or(line.trim_start());
    let inner = text.strip_prefix("**")?;
    let end = inner.find("**")?;
    let (name, rest) = (&inner[..end], &inner[end + 2..]);
    let (name, value) = match name.strip_suffix(':') {
        Some(name) => (name, rest),
        None => (name, rest.trim_start().strip_prefix(':')?),
    };
    let (name, value) = (name.trim(), value.trim());
    let fits = !name.is_empty()
        && !name.contains('*')
        // The name is shown to the author and is the key of the mapping.
        && !name.chars().any(yaml::invisible)
        && name.chars().count() <= MAX_LABEL_CHARS
        && !value.is_empty();
    fits.then_some((name, value))
}

/// The name in the bold text `bold`, without the colon of a label.
pub(crate) fn label_name(bold: &str) -> String {
    crate::one_line(bold.trim().trim_end_matches(':').trim())
}

/// Whether `line` begins with a label `**Name:**`, `**Name**:` or `**Name** (…):`, also
/// as a list item and with the value on the next line.
fn label_start(line: &str) -> bool {
    label(line).is_some()
}

/// The bold text of the label `line` begins with and what follows the label.
fn label(line: &str) -> Option<(&str, &str)> {
    let text = list_item(line).unwrap_or(line.trim_start());
    let inner = text.strip_prefix("**")?;
    let end = inner.find("**")?;
    let (bold, rest) = (&inner[..end], inner[end + 2..].trim_start());
    if bold.trim_end().ends_with(':') {
        return Some((bold, rest));
    }
    let rest = match rest.strip_prefix('(') {
        Some(bracket) => bracket.find(')').map_or("", |close| &bracket[close + 1..]),
        None => rest,
    };
    let rest = rest.trim_start().strip_prefix(':')?;
    Some((bold, rest))
}

/// The text of a list item without its marker.
fn list_item(line: &str) -> Option<&str> {
    let text = line.trim_start();
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| text.strip_prefix(marker))
        .map(str::trim_start)
}

/// Bytes of a part `**Name** (bracket)` before a comma, beyond which it is no name alone.
const MAX_NAME_PART: usize = 500;

/// The bold names of a paragraph and the part of it each begins: a name stands at the
/// start or after `·` or a comma. The parts are taken from the paragraph as written,
/// without the separator after them, each with the number of line breaks before it.
fn split_bold(paragraph: &str) -> Vec<(usize, String, String)> {
    let mut starts: Vec<(usize, String)> = Vec::new();
    // Where the text begins after the blank and the list marker at the start.
    let lead = paragraph.len() - list_item(paragraph).unwrap_or(paragraph.trim_start()).len();
    let mut from = 0;
    while let Some(i) = paragraph[from..].find("**").map(|i| from + i) {
        let Some(end) = paragraph[i + 2..].find("**").map(|e| i + 2 + e) else {
            break;
        };
        let before = paragraph[..i].trim_end();
        let at_start = i == lead;
        // After a comma only if the part before is a name alone, perhaps with brackets:
        // `**Bo**, **Cy**`, not a sentence that names something in bold. A longer part
        // is no name alone and is not read, so that each comma costs little.
        let after_name = before.strip_suffix(',').is_some_and(|before| {
            starts.last().is_some_and(|(start, _)| {
                before.len() - start <= MAX_NAME_PART
                    && only_a_name(&paragraph[*start..before.len()])
            })
        });
        if at_start || before.ends_with('\u{b7}') || after_name {
            let name = label_name(&paragraph[i + 2..end]);
            if !name.is_empty() && !name.contains('*') {
                starts.push((i, name));
            }
        }
        from = end + 2;
    }
    // Without a name at the start the paragraph is no entry, whatever follows.
    if starts.first().is_none_or(|(i, _)| *i != lead) {
        return Vec::new();
    }
    let mut breaks = 0;
    let mut counted = 0;
    starts
        .iter()
        .enumerate()
        .map(|(n, (i, name))| {
            breaks += paragraph[counted..*i].matches('\n').count();
            counted = *i;
            let to = starts.get(n + 1).map_or(paragraph.len(), |s| s.0);
            let part = paragraph[*i..to]
                .trim_end()
                .trim_end_matches(['\u{b7}', ','])
                .trim_end();
            (breaks, name.clone(), part.to_owned())
        })
        .collect()
}

/// Whether `part` is `**Name**`, perhaps as a list item and followed by one bracket,
/// and nothing else.
fn only_a_name(part: &str) -> bool {
    let text = part.trim();
    let text = list_item(text).unwrap_or(text);
    let Some(inner) = text.strip_prefix("**") else {
        return false;
    };
    let Some(end) = inner.find("**") else {
        return false;
    };
    let after = inner[end + 2..].trim();
    after.is_empty()
        || (after.starts_with('(') && after.ends_with(')') && after.matches('(').count() == 1)
}

/// A block of text outside the entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    /// Line and shortened first line.
    pub line: usize,
    pub shown: String,
    /// The section its paragraphs with a bold start belong to, if it has any.
    pub group: Option<usize>,
    /// Line and shortened start of its first other text; `None` if it has none.
    pub rest: Option<(usize, String)>,
}

/// How a paragraph with a bold start begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// With a name: `**Ada** (cat)`; outside the entries also with a label.
    Name,
    /// In the text of an entry, with a label: `**Name:** value`.
    Label,
}

/// Which paragraphs with a bold start become entries, by index of their section.
#[derive(Default)]
pub(crate) struct Take {
    /// Those that begin with a name, see [`Mapping::paragraphs`].
    pub named: Vec<bool>,
    /// Those that begin with a label, see [`Mapping::labelled`].
    pub labelled: Vec<bool>,
    /// The labels that have a field or section, as [`label_name`] gives them: their
    /// paragraphs stay with the entry and are not counted.
    pub mapped: HashSet<String>,
}

/// A name with its part of a paragraph with a bold start.
pub(crate) struct BoldParagraph {
    /// Index in [`Parts::groups`].
    pub group: usize,
    /// Index in [`Parts::entries`] of the entry whose text holds it; `None` for loose text.
    pub inside: Option<usize>,
    /// First and last line of the paragraph.
    pub line: usize,
    pub last_line: usize,
    /// First line of its part.
    pub text_line: usize,
    pub name: String,
    /// Its part of the paragraph, as written.
    pub text: String,
}

/// A Markdown file taken apart for one entry level.
#[derive(Default)]
pub(crate) struct Parts<'a> {
    pub groups: Vec<GroupOutline>,
    /// The entries, at most one more than an import takes.
    pub entries: Vec<RawEntry<'a>>,
    /// The blocks of text outside the entries, at most [`MAX_LISTED`].
    pub blocks: Vec<Block>,
    /// The names of paragraphs with a bold start of the sections kept, at most one more
    /// than an import takes.
    pub paragraphs: Vec<BoldParagraph>,
    /// Number of all entries and of all such blocks.
    pub entries_total: usize,
    pub blocks_total: usize,
    /// By section, the number of blocks beyond those listed that hold nothing but
    /// paragraphs with a bold start.
    pub unlisted_paragraphs_only: Vec<usize>,
    /// The paragraphs that are kept; `None` for all.
    take: Option<Take>,
}

impl<'a> Parts<'a> {
    /// Keeps `entry` unless there are more already than an import takes: a file of
    /// nothing but headings must not cost memory for each of them.
    fn keep(&mut self, entry: Option<RawEntry<'a>>) {
        if self.entries.len() <= MAX_IMPORT_ENTRIES {
            self.entries.extend(entry);
        }
    }

    /// The group of the section under the heading at row `above`, made on first use.
    fn group_of(
        &mut self,
        document: &Document<'a>,
        above: Option<usize>,
        group_of_above: &mut Option<usize>,
    ) -> usize {
        *group_of_above.get_or_insert_with(|| {
            // Beyond the limit the file is refused; until then every further section
            // counts into the last one.
            if self.groups.len() > MAX_GROUPS {
                return self.groups.len() - 1;
            }
            self.groups.push(GroupOutline {
                title: above
                    .and_then(|row| document.headings[row])
                    // Trimmed once here: it is the category of every entry below it.
                    .map_or_else(String::new, |(_, t)| crate::one_line(t).trim().to_owned()),
                line: above.map(|row| document.first_line + row),
                entries: 0,
                paragraphs: 0,
                labelled: 0,
                headings: Vec::new(),
            });
            self.groups.len() - 1
        })
    }

    fn add_paragraphs(
        &mut self,
        start: Start,
        group: usize,
        inside: Option<usize>,
        (line, last_line): (usize, usize),
        mut found: Vec<(usize, String, String)>,
    ) {
        if let (Start::Label, Some(take)) = (start, &self.take) {
            found.retain(|(_, name, _)| !take.mapped.contains(name));
        }
        let outline = &mut self.groups[group];
        let (count, chosen) = match start {
            Start::Name => (
                &mut outline.paragraphs,
                self.take.as_ref().map(|t| &t.named),
            ),
            Start::Label => (
                &mut outline.labelled,
                self.take.as_ref().map(|t| &t.labelled),
            ),
        };
        *count += found.len();
        let kept = chosen.is_none_or(|chosen| chosen.get(group) == Some(&true));
        for (breaks, name, text) in found {
            if kept && self.paragraphs.len() <= MAX_IMPORT_ENTRIES {
                self.paragraphs.push(BoldParagraph {
                    group,
                    inside,
                    line,
                    last_line,
                    text_line: line + breaks,
                    name,
                    text,
                });
            }
        }
    }
}

pub(crate) struct RawEntry<'a> {
    /// Index in [`Parts::groups`].
    pub group: usize,
    /// Text of its heading.
    pub title: &'a str,
    /// Line of its heading.
    pub line: usize,
    pub body: Vec<BodyLine<'a>>,
    /// Whether the heading only gathers other things, see [`HeadingOutline::collection`].
    pub collection: bool,
}

pub(crate) struct BodyLine<'a> {
    pub text: &'a str,
    pub line: usize,
    /// Name and value if it is a field line.
    pub field: Option<(&'a str, &'a str)>,
}

/// A heading in its parts: `Name - addition (brackets)`.
pub(crate) struct Title<'a> {
    pub base: &'a str,
    pub dash: Option<&'a str>,
    pub brackets: Option<&'a str>,
}

impl<'a> Title<'a> {
    pub(crate) fn of(title: &'a str) -> Self {
        let mut rest = title.trim();
        let mut brackets = None;
        if rest.ends_with(')')
            && let Some(at) = rest.rfind(" (")
        {
            let inner = rest[at + 2..rest.len() - 1].trim();
            if !inner.is_empty() && !inner.contains(['(', ')']) && !rest[..at].trim().is_empty() {
                brackets = Some(inner);
                rest = rest[..at].trim_end();
            }
        }
        let mut dash = None;
        let cut = [" - ", " \u{2013} ", " \u{2014} "]
            .iter()
            .filter_map(|mark| rest.find(mark).map(|at| (at, mark.len())))
            .min();
        if let Some((at, len)) = cut {
            let (before, after) = (rest[..at].trim(), rest[at + len..].trim());
            if !before.is_empty() && !after.is_empty() {
                dash = Some(after);
                rest = before;
            }
        }
        Self {
            base: rest,
            dash,
            brackets,
        }
    }

    /// The name of the entry: the heading without the parts that go elsewhere.
    pub(crate) fn name(&self, keep_dash: bool, keep_brackets: bool) -> String {
        let mut name = self.base.to_owned();
        if let (true, Some(dash)) = (keep_dash, self.dash) {
            name.push_str(" - ");
            name.push_str(dash);
        }
        if let (true, Some(brackets)) = (keep_brackets, self.brackets) {
            name.push_str(" (");
            name.push_str(brackets);
            name.push(')');
        }
        name
    }
}

/// Whether a field of this kind of value can be filled from one line of a source.
pub(crate) fn takes_text(value: ValueKind) -> bool {
    matches!(
        value,
        ValueKind::Text
            | ValueKind::Date
            | ValueKind::Reference
            | ValueKind::List
            | ValueKind::References
    )
}

/// Without regard to case, for comparing names of fields and columns.
fn folded(text: &str) -> String {
    text.trim().to_lowercase()
}

/// The kind a title or file name speaks of, if it names one.
fn kind_named(text: &str) -> Option<EntryKind> {
    let text = folded(text);
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let part = |stems: &[&str]| words.iter().any(|w| stems.iter().any(|s| w.contains(s)));
    let whole = |names: &[&str]| words.iter().any(|w| names.contains(w));
    if part(&["figur", "person", "charakter"]) {
        Some(EntryKind::Figure)
    } else if whole(&["ort", "orte", "orten"]) || part(&["schaupl", "geografie"]) {
        Some(EntryKind::Place)
    } else if part(&["gegenst"]) {
        Some(EntryKind::Item)
    } else if part(&["gruppe", "behörde", "organisation"]) || whole(&["ämter"]) {
        Some(EntryKind::Group)
    } else if part(&["ereignis", "feiertag"]) {
        Some(EntryKind::Event)
    } else if part(&["regel", "gesetz"]) {
        Some(EntryKind::Rule)
    } else if part(&["strang", "sträng", "straeng"]) {
        Some(EntryKind::Thread)
    } else if part(&["begriff", "lexikon", "glossar"]) {
        Some(EntryKind::Term)
    } else {
        None
    }
}

/// Field or section of the forms of `kinds` that is called `name`.
fn target_named(name: &str, kinds: &[EntryKind]) -> Option<Target> {
    let name = folded(name);
    for kind in kinds {
        let targets = super::targets(*kind);
        if let Some(field) = targets
            .fields
            .iter()
            .find(|f| folded(f.label) == name || f.key == name.as_str())
        {
            return Some(Target::Field(field.key.to_owned()));
        }
        if let Some(section) = targets.sections.iter().find(|s| folded(s) == name) {
            return Some(Target::Section((*section).to_owned()));
        }
    }
    None
}

/// The kinds to look for targets in: those the mapping names, else all.
fn kinds_or_all(named: impl IntoIterator<Item = Option<EntryKind>>) -> Vec<EntryKind> {
    let mut kinds: Vec<EntryKind> = Vec::new();
    for kind in named.into_iter().flatten() {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        EntryKind::ALL.to_vec()
    } else {
        kinds
    }
}

/// What `source` holds and a mapping that fits it.
pub(crate) fn outline(
    source: &Source,
    entry_level: Option<u8>,
) -> Result<SourceOutline, ImportError> {
    let stem = Path::new(&source.file)
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let of_file = kind_named(&stem);
    let mut suggestion = Mapping {
        fingerprint: source.fingerprint.clone(),
        entry_level: 0,
        groups: Vec::new(),
        paragraphs: Vec::new(),
        labelled: Vec::new(),
        labels: Vec::new(),
        left_out: Vec::new(),
        csv_kind: None,
        columns: Vec::new(),
    };
    let content = if source.csv {
        let table = table(source)?;
        let kinds = kinds_or_all([of_file]);
        suggestion.csv_kind = of_file;
        let mut named = false;
        suggestion.columns = table
            .headers
            .iter()
            .map(|header| {
                if !named && ["name", "namen"].contains(&folded(header).as_str()) {
                    named = true;
                    return ColumnTarget::Name;
                }
                match target_named(header, &kinds) {
                    Some(Target::Field(key)) => ColumnTarget::Field(key),
                    Some(Target::Section(title)) => ColumnTarget::Section(title),
                    _ => ColumnTarget::Skip,
                }
            })
            .collect();
        OutlineContent::Csv(CsvOutline {
            delimiter: table.delimiter,
            columns: table
                .headers
                .iter()
                .enumerate()
                .map(|(i, header)| ColumnOutline {
                    header: header.clone(),
                    filled: table.rows.iter().filter(|r| !r.cells[i].is_empty()).count(),
                })
                .collect(),
            rows: table.rows.len(),
        })
    } else {
        let document = Document::new(&source.text);
        let level = match entry_level {
            Some(level) if (1..=6).contains(&level) => level,
            Some(_) => {
                return Err(refuse(
                    &source.file,
                    "Überschriften haben die Ebenen 1 bis 6.",
                ));
            }
            None => document.suggested_level().ok_or_else(|| {
                refuse(
                    &source.file,
                    "Die Datei hat keine Überschriften, Writer findet darin keine Einträge.",
                )
            })?,
        };
        let parts = document.parts(level);
        check_groups(source, &parts)?;
        let labels = labels(&parts);
        suggestion.entry_level = level;
        suggestion.groups = parts
            .groups
            .iter()
            .map(|group| kind_named(&group.title).or(of_file))
            .collect();
        // Paragraphs with a bold start become entries only when the author says so.
        suggestion.paragraphs = vec![false; parts.groups.len()];
        suggestion.labelled = vec![false; parts.groups.len()];
        // A heading that only gathers other things gives no entry of its own unless the
        // author takes it.
        suggestion.left_out = parts
            .groups
            .iter()
            .flat_map(|group| &group.headings)
            .filter(|heading| heading.collection)
            .map(|heading| heading.line)
            .collect();
        let kinds = kinds_or_all(suggestion.groups.iter().copied());
        suggestion.labels = labels
            .iter()
            .filter(|l| l.part == LabelPart::Line)
            .filter_map(|l| {
                target_named(&l.label, &kinds).map(|target| LabelMapping {
                    part: LabelPart::Line,
                    label: l.label.clone(),
                    target,
                })
            })
            .collect();
        // What follows the name of a figure in its heading is most often its role; other
        // kinds have no such field and keep their heading whole.
        if kinds.contains(&EntryKind::Figure)
            && labels.iter().any(|l| l.part == LabelPart::HeadingDash)
        {
            suggestion.labels.push(LabelMapping {
                part: LabelPart::HeadingDash,
                label: String::new(),
                target: Target::Field("rolle".into()),
            });
        }
        OutlineContent::Markdown(MarkdownOutline {
            heading_counts: document.heading_counts(),
            entry_level: level,
            groups: parts.groups,
            labels,
            text_blocks: parts.blocks_total,
        })
    };
    Ok(SourceOutline {
        file: source.file.clone(),
        fingerprint: source.fingerprint.clone(),
        content,
        suggestion,
    })
}

/// Refuses a file with more sections than a mapping can sensibly hold.
pub(crate) fn check_groups(source: &Source, parts: &Parts<'_>) -> Result<(), ImportError> {
    if parts.groups.len() > MAX_GROUPS {
        return Err(refuse(
            &source.file,
            format!(
                "Auf dieser Ebene hat die Datei mehr als {MAX_GROUPS} Abschnitte, so viele ordnet ein Import nicht zu."
            ),
        ));
    }
    Ok(())
}

/// The CSV table of `source`.
pub(crate) fn table(source: &Source) -> Result<Table, ImportError> {
    csv::read(&source.text).map_err(|reason| refuse(&source.file, reason))
}

/// The names of the field lines of `parts` in the order they first come, then the parts
/// of headings that occur, each with the number of entries that have it.
fn labels(parts: &Parts<'_>) -> Vec<LabelOutline> {
    let mut found: Vec<LabelOutline> = Vec::new();
    let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let (mut dashes, mut brackets) = (0, 0);
    for entry in &parts.entries {
        let mut seen: Vec<usize> = Vec::new();
        for (name, _) in entry.body.iter().filter_map(|l| l.field) {
            let at = match index.get(name) {
                Some(at) => *at,
                None if found.len() < MAX_LABELS => {
                    found.push(LabelOutline {
                        part: LabelPart::Line,
                        label: name.to_owned(),
                        count: 0,
                    });
                    index.insert(name, found.len() - 1);
                    found.len() - 1
                }
                None => continue,
            };
            if !seen.contains(&at) {
                seen.push(at);
                found[at].count += 1;
            }
        }
        let title = Title::of(entry.title);
        dashes += usize::from(title.dash.is_some());
        brackets += usize::from(title.brackets.is_some());
    }
    for (part, count) in [
        (LabelPart::HeadingDash, dashes),
        (LabelPart::HeadingBrackets, brackets),
    ] {
        if count > 0 {
            found.push(LabelOutline {
                part,
                label: String::new(),
                count,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{Document, Title, field_line, heading, kind_named, label_start, split_bold};
    use crate::entry::EntryKind;

    #[test]
    fn headings_of_six_levels() {
        assert_eq!(heading("### Merle ###"), Some((3, "Merle")));
        assert_eq!(heading("###### Tief"), Some((6, "Tief")));
        assert_eq!(heading("   # C#"), Some((1, "C#")));
        assert_eq!(heading("####### Sieben"), None);
        assert_eq!(heading("    # Code"), None);
        assert_eq!(heading("#ohne"), None);
    }

    #[test]
    fn field_lines() {
        assert_eq!(field_line("**Beruf:** Lotsin"), Some(("Beruf", "Lotsin")));
        assert_eq!(field_line("**Beruf**: Lotsin"), Some(("Beruf", "Lotsin")));
        assert_eq!(field_line("- **Art :**  Robbe "), Some(("Art", "Robbe")));
        assert_eq!(field_line("**Beruf:**"), None);
        assert_eq!(field_line("**Merle** geht."), None);
        assert_eq!(field_line("Text **Beruf:** x"), None);
        assert_eq!(field_line(&format!("**{}:** x", "a".repeat(81))), None);
    }

    #[test]
    fn titles_in_parts() {
        let title = Title::of("Merle Fanholt - Lotsin (MF)");
        assert_eq!(
            (title.base, title.dash, title.brackets),
            ("Merle Fanholt", Some("Lotsin"), Some("MF"))
        );
        assert_eq!(title.name(true, true), "Merle Fanholt - Lotsin (MF)");
        assert_eq!(title.name(false, true), "Merle Fanholt (MF)");
        assert_eq!(title.name(false, false), "Merle Fanholt");
        let plain = Title::of("Nord-Süd-Mole");
        assert_eq!(
            (plain.base, plain.dash, plain.brackets),
            ("Nord-Süd-Mole", None, None)
        );
        let only = Title::of("(ohne)");
        assert_eq!((only.base, only.brackets), ("(ohne)", None));
    }

    #[test]
    fn kinds_from_names() {
        assert_eq!(kind_named("Hauptfiguren"), Some(EntryKind::Figure));
        assert_eq!(kind_named("4. Orte und Geografie"), Some(EntryKind::Place));
        assert_eq!(kind_named("Wortliste"), None);
        assert_eq!(kind_named("Ämter und Behörden"), Some(EntryKind::Group));
        assert_eq!(kind_named("Lexikon"), Some(EntryKind::Term));
        assert_eq!(kind_named("Gesetze"), Some(EntryKind::Rule));
        assert_eq!(kind_named("Handlungsstränge"), Some(EntryKind::Thread));
    }

    #[test]
    fn entries_groups_and_loose_text() {
        let text = "---\ntitel: x\n---\n# Welt\n\nVorwort.\nNoch eins.\n\n## Figuren\n\nZur Gruppe.\n\n### Merle\n**Beruf:** Lotsin\n**Art:** Robbe\nund mehr\n\n#### Detail\nText\n\n```\n### kein Eintrag\n```\n### Kai\n\n## Orte\n### Mole\n";
        let document = Document::new(text);
        assert_eq!(document.heading_counts(), [1, 2, 3, 1, 0, 0]);
        assert_eq!(document.suggested_level(), Some(3));
        let parts = document.parts(3);
        let groups: Vec<_> = parts
            .groups
            .iter()
            .map(|g| (g.title.as_str(), g.line, g.entries))
            .collect();
        assert_eq!(groups, [("Figuren", Some(9), 2), ("Orte", Some(26), 1)]);
        let entries: Vec<_> = parts
            .entries
            .iter()
            .map(|e| (e.title, e.line, e.group, e.body.len()))
            .collect();
        assert_eq!(
            entries,
            [("Merle", 13, 0, 10), ("Kai", 24, 0, 1), ("Mole", 27, 1, 0)]
        );
        // `Beruf` is followed by a field line, `Art` by text: only the first stands alone.
        let fields: Vec<_> = parts.entries[0]
            .body
            .iter()
            .filter_map(|l| l.field)
            .collect();
        assert_eq!(fields, [("Beruf", "Lotsin")]);
        let blocks: Vec<_> = parts
            .blocks
            .iter()
            .map(|b| (b.line, b.shown.as_str(), b.group))
            .collect();
        assert_eq!(blocks, [(6, "Vorwort.", None), (11, "Zur Gruppe.", None)]);
        let found: Vec<_> = parts
            .paragraphs
            .iter()
            .map(|p| (p.name.as_str(), p.line))
            .collect();
        assert_eq!(found.first().map(|p| p.0), Some("Beruf"), "{found:?}");
        assert!(parts.groups.iter().all(|g| g.paragraphs == 0));
    }

    #[test]
    fn a_paragraph_splits_at_its_bold_names() {
        assert_eq!(
            split_bold("**Ada** (Katze) \u{b7} **Bo**, **Cy** (Hund)"),
            [
                (0, "Ada".to_owned(), "**Ada** (Katze)".to_owned()),
                (0, "Bo".to_owned(), "**Bo**".to_owned()),
                (0, "Cy".to_owned(), "**Cy** (Hund)".to_owned()),
            ]
        );
        assert_eq!(
            split_bold("- **Hafenbuch:** Das Verzeichnis, **nicht** mehr."),
            [(
                0,
                "Hafenbuch".to_owned(),
                "**Hafenbuch:** Das Verzeichnis, **nicht** mehr.".to_owned()
            )]
        );
        assert!(split_bold("Ein Satz mit **fett** darin.").is_empty());
        assert!(split_bold("**** leer").is_empty());
        assert_eq!(split_bold("**A** (x) (z), **b** (y), **c**").len(), 1);
        // A part counts the line breaks before it.
        assert_eq!(
            split_bold("**Ada**,\n**Bo**\n\u{b7} **Cy**")
                .iter()
                .map(|(breaks, ..)| *breaks)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
        // A bracket may hold a comma and a bold word.
        assert_eq!(split_bold("**Bo** (Katze, **Cy**), **Dy**").len(), 2);
        // Long lines cost no more than their length.
        let started = std::time::Instant::now();
        for long in [
            format!("**A** (x) (z){}", ", **b** (y)".repeat(100_000)),
            format!("**A** (x){}", ", ****)".repeat(150_000)),
            format!(
                "{}**A**{}",
                "\u{3000}".repeat(100_000),
                " **x**".repeat(100_000)
            ),
        ] {
            assert_eq!(split_bold(&long).len(), 1);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn a_label_in_an_entry_is_no_paragraph_entry() {
        let text = "## Figuren\n\n### Merle\n\nText.\n\n**Rolle in der Reihe**:\nLotsin der Mole.\n\n**Eigenarten** (alt): pfeift.\n\n- **Hafen:** seit Band 1\n  und weiter\n\n**Ada** (Katze) \u{b7} **Bo**\n";
        let parts = Document::new(text).parts(3);
        assert_eq!(
            (parts.groups[0].paragraphs, parts.groups[0].labelled),
            (2, 3)
        );
        let names = |named: bool, labelled: bool, mapped: &[&str]| {
            let take = super::Take {
                named: vec![named],
                labelled: vec![labelled],
                mapped: mapped.iter().map(|m| (*m).to_owned()).collect(),
            };
            let parts = Document::new(text).parts_taking(3, Some(take));
            let names: Vec<_> = parts.paragraphs.iter().map(|p| p.name.clone()).collect();
            (names.join(", "), parts.groups[0].labelled)
        };
        assert_eq!(names(true, false, &[]), ("Ada, Bo".to_owned(), 3));
        assert_eq!(
            names(false, true, &[]),
            ("Rolle in der Reihe, Eigenarten, Hafen".to_owned(), 3)
        );
        assert_eq!(
            names(true, true, &["Eigenarten"]),
            ("Rolle in der Reihe, Hafen, Ada, Bo".to_owned(), 2)
        );
        assert!(!label_start("**Bo** (Hund, siehe: oben) bellt"));
    }

    #[test]
    fn paragraphs_with_a_bold_start_belong_to_their_section() {
        let text = "## Figuren\n\n### Merle\n**Beruf:** Lotsin\n\nText.\n\n### Weitere\n\n**Ada** (Katze) \u{b7} **Bo**\n\n- **Cy** wacht\n  am Tor\n\n## Nachtrag\n\nVorbemerkung.\n\n**Eule**: Vogel.\n\n```\n**Code** nicht\n```\n";
        let parts = Document::new(text).parts(3);
        let groups: Vec<_> = parts
            .groups
            .iter()
            .map(|g| (g.title.as_str(), g.entries, g.paragraphs))
            .collect();
        assert_eq!(groups, [("Figuren", 2, 3), ("Nachtrag", 0, 1)]);
        let found: Vec<_> = parts
            .paragraphs
            .iter()
            .map(|p| (p.name.as_str(), p.group, p.inside, p.line, p.last_line))
            .collect();
        assert_eq!(
            found,
            [
                ("Beruf", 0, Some(0), 4, 4),
                ("Ada", 0, Some(1), 10, 10),
                ("Bo", 0, Some(1), 10, 10),
                ("Cy", 0, Some(1), 12, 13),
                ("Eule", 1, None, 19, 19),
            ]
        );
        // The marker of the list item is no part of the text.
        assert_eq!(parts.paragraphs[3].text, "**Cy** wacht\n  am Tor");
        let blocks: Vec<_> = parts
            .blocks
            .iter()
            .map(|b| (b.line, b.group, b.rest.clone()))
            .collect();
        assert_eq!(
            blocks,
            [(17, Some(1), Some((17, "Vorbemerkung.".to_owned())))]
        );
    }
}
