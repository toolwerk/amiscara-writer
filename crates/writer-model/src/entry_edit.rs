//! Changes the text of an almanac entry the way the form does: one field, the prose or
//! one named section at a time.
//!
//! Everything the change does not touch stays as it was, character by character: other
//! fields, their order, comments in the front matter and the text under it. Every change
//! is read back; if anything else would change, the text is left alone and
//! [`EditError::NotKept`] says so. The text uses `\n` as line ending; nothing here reads
//! or writes files, [`crate::entry_file`] does.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;

use crate::entry::{Entry, EntryKind, read_entry, split_text_with_spans, without_blank_edges};
use crate::form::{FormField, Need, ValueKind};
use crate::text::lines;
use crate::yaml::{self, Fields, Map, Value, quoted};

/// The new value of a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    /// For fields with text, a date, a reference or a choice.
    Text(String),
    /// For lists of texts or references.
    List(Vec<String>),
    /// For `true` or `false`.
    Flag(bool),
    /// Removes the field.
    Empty,
}

/// Why a change was not made. The text stays unchanged then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The text is no readable entry, e.g. without front matter or name.
    NotAnEntry,
    /// The form of the kind has no such field.
    UnknownField(String),
    /// The name cannot be emptied.
    NameRequired,
    /// The value does not fit the field.
    InvalidValue { key: String, reason: String },
    /// The front matter is written in a way this module does not change, e.g. as one
    /// table in braces or with quoted keys.
    UnusualFrontMatter,
    /// The field holds a value of another kind in the file, e.g. a table where the form
    /// expects text; the form cannot show it, so it is not overwritten.
    UnexpectedValue(String),
    /// The form of the kind has no such section.
    UnknownSection(String),
    /// The change would have changed more than the field, prose or section, or not given
    /// it the wanted value.
    NotKept,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnEntry => f.write_str("Der Text ist kein lesbarer Eintrag."),
            Self::UnknownField(key) => {
                write!(f, "Das Formular kennt kein Feld `{}`.", yaml::shown(key))
            }
            Self::NameRequired => f.write_str("Der Name darf nicht leer sein."),
            Self::InvalidValue { key, reason } => {
                write!(f, "Der Wert passt nicht zum Feld `{key}`: {reason}")
            }
            Self::UnusualFrontMatter => f.write_str(
                "Die Angaben über dem Text sind so geschrieben, dass Writer sie nicht ändern kann.",
            ),
            Self::UnexpectedValue(key) => write!(
                f,
                "Das Feld `{}` hat in der Datei einen Wert, den das Formular nicht darstellen kann; Writer ändert es nicht.",
                yaml::shown(key)
            ),
            Self::UnknownSection(title) => {
                write!(
                    f,
                    "Das Formular kennt keinen Abschnitt `{}`.",
                    yaml::shown(title)
                )
            }
            Self::NotKept => f.write_str(
                "Die Änderung ließe sich nicht so speichern, dass der übrige Eintrag gleich bleibt.",
            ),
        }
    }
}

impl std::error::Error for EditError {}

/// The field other Markdown programs resolve links by name with. Writer writes it (see
/// [`with_aliases`]) but never reads it, so it is no field of the form.
const ALIASES: FormField = FormField {
    key: "aliases",
    label: "aliases",
    value: ValueKind::List,
    need: Need::Optional,
};

/// Sets the field `key` of an entry of `kind` in `text` to `value`, or removes it with
/// [`FieldValue::Empty`], an empty text or an empty list. Returns the new text; with the
/// value the field already has, `text` unchanged.
///
/// # Errors
///
/// See [`EditError`]; `typ` and fields outside the form are [`EditError::UnknownField`].
pub fn set_field(
    kind: EntryKind,
    text: &str,
    key: &str,
    value: FieldValue,
) -> Result<String, EditError> {
    entry_of(kind, text)?;
    let field = kind
        .form()
        .fields
        .iter()
        .find(|f| f.key == key)
        .ok_or_else(|| EditError::UnknownField(key.to_owned()))?;
    set(kind, text, field, value)
}

/// [`set_field`] for a `field` that need not be part of the form.
fn set(
    kind: EntryKind,
    text: &str,
    field: &FormField,
    value: FieldValue,
) -> Result<String, EditError> {
    let key = field.key;
    let wanted = wanted(field, value)?;
    let map = fields_of(text).ok_or(EditError::NotAnEntry)?;
    let (present, unexpected) = current(&map, field);
    if unexpected {
        return Err(EditError::UnexpectedValue(key.to_owned()));
    }
    if present == wanted {
        return Ok(text.to_owned());
    }
    let region = yaml::fields_span(text).ok_or(EditError::NotAnEntry)?;
    let lines = Lines::of(text, region.clone());
    // Comments inside a value of several lines go with it, all others have to stay.
    let mut droppable = Vec::new();
    let changed = match lines.key_line(key) {
        Some(i) if map.get(key).is_some() => {
            let range = lines.field(i);
            // An emptied field goes with the comment of its key line.
            let first = if wanted == FieldValue::Empty {
                range.start
            } else {
                range.start + 1
            };
            droppable = comments((first..range.end).map(|l| lines.line(l)));
            let comment = head_comment(key, &text[lines.bytes(range.clone())])?;
            let rendered = render(field, &wanted, Some((&lines, range.clone())), comment);
            replace(text, lines.bytes(range), &rendered)
        }
        _ if map.get(key).is_some() => return Err(EditError::UnusualFrontMatter),
        _ => {
            if wanted == FieldValue::Empty {
                return Ok(text.to_owned());
            }
            // Without `name` in a line of its own the fields are not written line by line.
            if lines.key_line("name").is_none() {
                return Err(EditError::UnusualFrontMatter);
            }
            let at = insertion(kind, field, &map, &lines);
            replace(text, at..at, &render(field, &wanted, None, ""))
        }
    };
    check_field(kind, text, &changed, field, &wanted)?;
    check_comments(text, &changed, droppable)?;
    Ok(changed)
}

/// `text`, a changed or new entry, with its name and other names in the field `aliases`:
/// first those, then the values the author put there, in their order. `before` is the
/// text before the change; a name only it has goes from the list. If the field holds all
/// names and none of the old ones, or cannot be changed without losing something of the
/// author (e.g. a comment in the list), `text` comes back unchanged.
pub(crate) fn with_aliases(kind: EntryKind, before: Option<&str>, text: &str) -> String {
    changed_aliases(kind, before, text).unwrap_or_else(|| text.to_owned())
}

fn changed_aliases(kind: EntryKind, before: Option<&str>, text: &str) -> Option<String> {
    let names = |text: &str| -> Option<Vec<String>> {
        let entry = entry_of(kind, text).ok()?;
        let mut names: Vec<String> = Vec::new();
        for name in std::iter::once(entry.name).chain(entry.aliases) {
            let name = name.trim();
            if !name.is_empty() && !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
        Some(names)
    };
    let now = names(text)?;
    let old = before.and_then(names).unwrap_or_default();
    let map = fields_of(text)?;
    // Several names in one text: other programs split it at the commas.
    if let Some(Value::Text(t)) = map.get(ALIASES.key).map(|n| &n.value)
        && t.contains(',')
    {
        return None;
    }
    let present = match current(&map, &ALIASES) {
        (_, true) => return None,
        (FieldValue::List(items), _) => items,
        _ => Vec::new(),
    };
    let outdated = |value: &String| {
        let value = value.trim();
        old.iter().any(|n| n == value) && !now.iter().any(|n| n == value)
    };
    let holds = |name: &String| present.iter().any(|p| p.trim() == name);
    if now.iter().all(holds) && !present.iter().any(outdated) {
        return None;
    }
    let own = |value: &String| now.iter().any(|n| n == value.trim());
    let others = present.iter().filter(|p| !own(p) && !outdated(p)).cloned();
    let list = now.iter().cloned().chain(others).collect();
    let changed = set(kind, text, &ALIASES, FieldValue::List(list)).ok()?;
    // The author did not touch this field: no comment in it may go.
    check_comments(text, &changed, Vec::new()).ok()?;
    Some(changed)
}

/// Sets the prose of an entry, the text outside the named sections. An empty `prose`
/// removes it. Prose in one piece is replaced where it stands; prose spread between the
/// sections is gathered above the first section, the sections keep their order.
///
/// # Errors
///
/// See [`EditError`].
pub fn set_prose(kind: EntryKind, text: &str, prose: &str) -> Result<String, EditError> {
    let entry = entry_of(kind, text)?;
    let wanted = without_blank_edges(prose);
    if entry.prose == wanted {
        return Ok(text.to_owned());
    }
    let (body, start, spans) = layout(kind, text);
    let gaps = gaps(body.len(), &spans);
    let filled: Vec<_> = gaps
        .iter()
        .filter(|g| !body[(*g).clone()].trim().is_empty())
        .collect();
    let mut candidates = Vec::new();
    if filled.len() <= 1 {
        let gap = filled
            .first()
            .map_or_else(|| gaps[0].clone(), |g| (*g).clone());
        candidates.push(prose_in_place(body, gap, wanted));
    }
    candidates.push(prose_on_top(body, &spans, wanted));
    for new_body in candidates {
        let changed = join(text, start, &new_body);
        if check_text(kind, &entry, &changed, Target::Prose(wanted)) {
            return Ok(changed);
        }
    }
    Err(EditError::NotKept)
}

/// Sets the section `title` (any case) of an entry. A missing section is added in the
/// order of the form, an empty `section_text` removes the section with its heading.
///
/// # Errors
///
/// See [`EditError`]; a section outside the form is [`EditError::UnknownSection`].
pub fn set_section(
    kind: EntryKind,
    text: &str,
    title: &str,
    section_text: &str,
) -> Result<String, EditError> {
    let entry = entry_of(kind, text)?;
    let known = kind.form().sections;
    let name = *known
        .iter()
        .find(|n| n.eq_ignore_ascii_case(title.trim()))
        .ok_or_else(|| EditError::UnknownSection(title.to_owned()))?;
    let wanted = without_blank_edges(section_text);
    let present = entry.sections.iter().position(|s| s.title == name);
    if present.map_or("", |i| entry.sections[i].text.as_str()) == wanted {
        return Ok(text.to_owned());
    }
    let (body, start, spans) = layout(kind, text);
    let new_body = match present {
        Some(i) => {
            let span = spans[i].clone();
            let replacement = if wanted.is_empty() {
                String::new()
            } else {
                let heading = lines(&body[span.clone()]).next().unwrap_or_default();
                let mut block = heading.to_owned();
                if !block.ends_with('\n') {
                    block.push('\n');
                }
                block.push('\n');
                block.push_str(wanted);
                block.push('\n');
                if span.end < body.len() {
                    block.push('\n');
                }
                block
            };
            if replacement.is_empty() && span.end == body.len() {
                without_blank_end(&body[..span.start])
            } else {
                replace(body, span, &replacement)
            }
        }
        None => {
            let order = |t: &str| known.iter().position(|n| *n == t).unwrap_or(usize::MAX);
            let me = order(name);
            let placed = || entry.sections.iter().zip(&spans);
            let at = placed()
                .filter(|(s, _)| order(s.title) < me)
                .max_by_key(|(s, _)| order(s.title))
                .map(|(_, span)| span.end)
                .or_else(|| {
                    placed()
                        .filter(|(s, _)| order(s.title) > me)
                        .min_by_key(|(s, _)| order(s.title))
                        .map(|(_, span)| span.start)
                })
                .unwrap_or(body.len());
            insert_block(body, at, &format!("## {name}\n\n{wanted}\n"))
        }
    };
    let changed = join(text, start, &new_body);
    if check_text(kind, &entry, &changed, Target::Section(name, wanted)) {
        Ok(changed)
    } else {
        Err(EditError::NotKept)
    }
}

/// Writes other sources into the field `quelle` of an entry: for each pair of `changes`
/// the source at that place of [`Entry::sources`] becomes the given text. Only the
/// characters of these sources change; quotes, blanks, comments and the form of the list
/// stay. `None` if a source is written in a way that leaves its place unclear (escapes,
/// several lines, a block of text) or anything else of the entry would read differently.
pub(crate) fn replace_sources(
    kind: EntryKind,
    text: &str,
    changes: &[(usize, String)],
) -> Option<String> {
    const KEY: &str = "quelle";
    let before = read_entry(kind, "", text);
    let mut wanted = before.value.clone()?;
    let field = kind.form().fields.iter().find(|f| f.key == KEY)?;
    let region = yaml::fields_span(text)?;
    let lines = Lines::of(text, region);
    let first = lines.key_line(KEY)?;
    // Unlike [`Lines::field`], a comment in column 1 between two items does not end it.
    let end = (first + 1..lines.spans.len())
        .find(|&i| !continues(lines.line(i)) && !lines.line(i).starts_with('#'))
        .unwrap_or(lines.spans.len());
    // The values that stand whole in one line, as byte ranges in `text`.
    let written: Vec<Range<usize>> = (first..end)
        .flat_map(|i| {
            let start = lines.spans[i].start;
            values_in(lines.line(i), i == first, KEY)
                .into_iter()
                .map(move |value| start + value.start..start + value.end)
        })
        .collect();
    // The same source may stand there twice: the places count in their order.
    let mut equal: HashMap<&str, (Vec<usize>, Vec<&Range<usize>>)> = HashMap::new();
    let sources = &before.value.as_ref()?.sources;
    for (index, source) in sources.iter().enumerate() {
        equal.entry(source.trim()).or_default().0.push(index);
    }
    for value in &written {
        if let Some((_, places)) = equal.get_mut(text[value.clone()].trim()) {
            places.push(value);
        }
    }
    let mut edits: Vec<(Range<usize>, &str)> = Vec::with_capacity(changes.len());
    for (index, new) in changes {
        let source = sources.get(*index)?;
        let old = source.trim();
        let (indices, places) = equal.get(old)?;
        if indices.len() != places.len() {
            return None;
        }
        let place = places[indices.binary_search(index).ok()?];
        let value = &text[(*place).clone()];
        let start = place.start + value.len() - value.trim_start().len();
        edits.push((start..start + old.len(), new.trim()));
        wanted.sources[*index] = source.replacen(old, new.trim(), 1);
    }
    edits.sort_by_key(|(place, _)| place.start);
    let mut changed = String::with_capacity(text.len());
    let mut copied = 0;
    for (place, new) in edits {
        changed.push_str(text.get(copied..place.start)?);
        changed.push_str(new);
        copied = place.end;
    }
    changed.push_str(&text[copied..]);
    let after = read_entry(kind, "", &changed);
    let messages = |read: &crate::Read<Entry>| -> Vec<_> {
        read.diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone(), d.message.clone()))
            .collect()
    };
    let list = FieldValue::List(wanted.sources.clone());
    (after.value.as_ref() == Some(&wanted)
        && messages(&before) == messages(&after)
        && check_field(kind, text, &changed, field, &list).is_ok())
    .then_some(changed)
}

/// The values in `line` of a list or a single text that begin and end in it, without
/// their quotes, as byte ranges in it. Values in quotes are found anywhere, a plain one
/// only as all the line holds; `key_line` says that `key:` stands in front of it.
fn values_in(line: &str, key_line: bool, key: &str) -> Vec<Range<usize>> {
    let line = line.trim_end_matches(['\r', '\n']);
    let code = &line[..line.len() - behind(line, 0).len()];
    let mut values = Vec::new();
    let mut quoted = false;
    let mut at = 0;
    while let Some(found) = code[at..].find(['"', '\'']) {
        let open = at + found;
        at = open + 1;
        if !starts_value(&code[..open]) {
            continue;
        }
        quoted = true;
        let quote = &code[open..=open];
        let Some(length) = code[at..].find(quote) else {
            break;
        };
        let content = at..at + length;
        at = content.end + 1;
        // With an escape in it the value is not what is written here.
        let doubled = quote == "'" && code[at..].starts_with('\'');
        if doubled || (quote == "\"" && code[content.clone()].contains('\\')) {
            break;
        }
        values.push(content);
    }
    if !quoted {
        let mut start = if key_line { key.len() + 1 } else { 0 };
        let blanks = |from: usize| code[from..].len() - code[from..].trim_start().len();
        start += blanks(start.min(code.len()));
        if !key_line && code[start..].starts_with('-') {
            start += 1;
            start += blanks(start);
        }
        if start < code.len() {
            values.push(start..code.len());
        }
    }
    values
}

fn entry_of(kind: EntryKind, text: &str) -> Result<Entry, EditError> {
    read_entry(kind, "", text)
        .value
        .ok_or(EditError::NotAnEntry)
}

/// The fields of the front matter of `text`.
fn fields_of(text: &str) -> Option<Map> {
    let (fields, offset) = yaml::fields_before_body(text)?;
    yaml::document(&fields, offset).ok().map(|(map, ..)| map)
}

/// `value` checked against the field and brought into the form it is compared in.
fn wanted(field: &FormField, value: FieldValue) -> Result<FieldValue, EditError> {
    let invalid = |reason: &str| EditError::InvalidValue {
        key: field.key.to_owned(),
        reason: reason.to_owned(),
    };
    let value = match value {
        FieldValue::Text(t) if t.trim().is_empty() => FieldValue::Empty,
        FieldValue::Text(t) => FieldValue::Text(t.trim().to_owned()),
        FieldValue::List(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|i| i.trim())
                .filter(|i| !i.is_empty())
                .map(str::to_owned)
                .collect();
            if items.is_empty() {
                FieldValue::Empty
            } else {
                FieldValue::List(items)
            }
        }
        other => other,
    };
    match (field.value, &value) {
        (_, FieldValue::Empty) if field.key == "name" => Err(EditError::NameRequired),
        (_, FieldValue::Empty)
        | (ValueKind::Text | ValueKind::Date | ValueKind::Reference, FieldValue::Text(_))
        | (ValueKind::List | ValueKind::References, FieldValue::List(_))
        | (ValueKind::Flag, FieldValue::Flag(_)) => Ok(value),
        (ValueKind::Choice(options), FieldValue::Text(t)) => {
            if options.contains(&t.as_str()) {
                Ok(value)
            } else {
                let names: Vec<_> = options.iter().map(|o| format!("`{o}`")).collect();
                Err(invalid(&format!("Erlaubt sind {}.", names.join(", "))))
            }
        }
        (ValueKind::List | ValueKind::References, _) => Err(invalid("Eine Liste erwartet.")),
        (ValueKind::Flag, _) => Err(invalid("`true` oder `false` erwartet.")),
        _ => Err(invalid("Text erwartet.")),
    }
}

/// The value of `field` in `map`, in the form [`wanted`] gives, and whether the file
/// holds a value of another kind there.
fn current(map: &Map, field: &FormField) -> (FieldValue, bool) {
    let f = Fields::new(map, 1);
    let mut d = Vec::new();
    let value = match field.value {
        ValueKind::List | ValueKind::References => {
            let items = f.list(field.key, &mut d);
            if items.is_empty() {
                FieldValue::Empty
            } else {
                FieldValue::List(items)
            }
        }
        ValueKind::Flag => f
            .boolean(field.key, &mut d)
            .map_or(FieldValue::Empty, FieldValue::Flag),
        _ => f
            .text(field.key, &mut d)
            .map_or(FieldValue::Empty, FieldValue::Text),
    };
    (value, !d.is_empty())
}

/// The lines of the fields between the lines `---`, with their place in the text.
struct Lines<'a> {
    text: &'a str,
    /// Byte range of each line in the text, with its line break.
    spans: Vec<Range<usize>>,
    end: usize,
}

impl<'a> Lines<'a> {
    fn of(text: &'a str, region: Range<usize>) -> Self {
        let mut at = region.start;
        let spans = lines(&text[region.clone()])
            .map(|line| {
                let span = at..at + line.len();
                at = span.end;
                span
            })
            .collect();
        Self {
            text,
            spans,
            end: region.end,
        }
    }

    fn line(&self, i: usize) -> &'a str {
        &self.text[self.spans[i].clone()]
    }

    /// The first line that starts with `key:` in column 1.
    fn key_line(&self, key: &str) -> Option<usize> {
        (0..self.spans.len()).find(|&i| {
            self.line(i)
                .strip_prefix(key)
                .and_then(|rest| rest.strip_prefix(':'))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', '\r', '\n']))
        })
    }

    /// The lines of the field whose key is in line `i`: up to the next line that starts
    /// with something other than blanks or a list item in column 1, a comment in column 1
    /// included, without blank lines and comment lines at its end. In a block scalar
    /// (`|` or `>`) a line with `#` is text and stays in the field.
    fn field(&self, i: usize) -> Range<usize> {
        let mut end = i + 1;
        while end < self.spans.len() && continues(self.line(end)) {
            end += 1;
        }
        let block = (i..end).any(|l| opens_block_scalar(self.line(l), l == i));
        while end > i + 1 && {
            let content = self.line(end - 1).trim_start();
            content.is_empty() || (!block && content.starts_with('#'))
        } {
            end -= 1;
        }
        i..end
    }

    /// Byte range of the lines `range`.
    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        let start = self.spans[range.start].start;
        let end = self
            .spans
            .get(range.end)
            .map_or(self.end, |span| span.start);
        start..end
    }
}

/// Whether `line`, the key line of a field or a line in it, starts a block scalar: its
/// value (behind `key:` or `- `) begins with `|` or `>`.
fn opens_block_scalar(line: &str, key_line: bool) -> bool {
    let value = if key_line {
        line.split_once(':').map_or("", |(_, rest)| rest)
    } else {
        let item = line.trim_start();
        match item.strip_prefix('-') {
            Some(rest) if rest.is_empty() || rest.starts_with([' ', '\t']) => rest,
            _ => return false,
        }
    };
    value.trim_start().starts_with(['|', '>'])
}

/// Whether `line` still belongs to the field above it.
fn continues(line: &str) -> bool {
    match line.chars().next() {
        None | Some(' ' | '\t' | '\r' | '\n') => true,
        Some('-') => line[1..].is_empty() || line[1..].starts_with([' ', '\t', '\r', '\n']),
        Some(_) => false,
    }
}

/// Byte offset at which a new `field` goes: behind the last field of the form before it,
/// else in front of the first one behind it, else in front of the closing line.
fn insertion(kind: EntryKind, field: &FormField, map: &Map, lines: &Lines<'_>) -> usize {
    let mut fields: Vec<&FormField> = kind.form().fields.iter().collect();
    // Right behind the other names.
    let names = fields.iter().position(|f| f.key == "aliase");
    fields.insert(names.map_or(0, |i| i + 1), &ALIASES);
    let me = fields.iter().position(|f| f.key == field.key).unwrap_or(0);
    let placed = |f: &&FormField| {
        map.get(f.key)
            .and(lines.key_line(f.key))
            .map(|i| lines.field(i))
    };
    if let Some(range) = fields[..me].iter().rev().find_map(placed) {
        return lines.bytes(range).end;
    }
    if let Some(range) = fields[me + 1..].iter().find_map(placed) {
        // In front of the comment lines that belong to that field.
        let mut start = range.start;
        while start > 0 && lines.line(start - 1).starts_with('#') {
            start -= 1;
        }
        return lines.spans[start].start;
    }
    lines.end
}

/// The lines of `field` with `value`; `old` are the lines it had. A comment behind a
/// value of one line stays, a list keeps its form.
fn render(
    field: &FormField,
    value: &FieldValue,
    old: Option<(&Lines<'_>, Range<usize>)>,
    comment: &str,
) -> String {
    let key = field.key;
    match value {
        FieldValue::Empty => String::new(),
        FieldValue::Text(t) => format!("{key}: {}{comment}\n", scalar(t)),
        FieldValue::Flag(b) => format!("{key}: {b}{comment}\n"),
        FieldValue::List(items) => {
            let list_item = if key == ALIASES.key {
                alias_item
            } else {
                list_item
            };
            if let Some((lines, range)) = &old
                && let Some(indent) = block_indent(key, lines, range.clone())
            {
                let mut out = lines.line(range.start).to_owned();
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                for item in items {
                    out.push_str(&format!("{indent}- {}\n", list_item(item)));
                }
                return out;
            }
            let items: Vec<_> = items.iter().map(|i| list_item(i)).collect();
            format!("{key}: [{}]{comment}\n", items.join(", "))
        }
    }
}

/// The indentation in front of `-` if the lines `range` hold a list in block form.
fn block_indent<'a>(key: &str, lines: &Lines<'a>, range: Range<usize>) -> Option<&'a str> {
    let head = lines.line(range.start);
    let (value, _) = split_comment(key, head);
    let after = value[key.len() + 1..].trim();
    if !after.is_empty() {
        return None;
    }
    (range.start + 1..range.end).find_map(|i| {
        let line = lines.line(i);
        let text = line.trim_start_matches([' ', '\t']);
        text.starts_with('-')
            .then(|| &line[..line.len() - text.len()])
    })
}

/// The comment behind the value in the line `key: value # comment`, with the blanks in
/// front of it, or `""`.
fn comment<'a>(key: &str, line: &'a str) -> &'a str {
    split_comment(key, line).1
}

/// `line` without its line break, split into `key: value` and the comment behind it.
/// A ` #` counts as start of the comment if the line without it gives the same value.
fn split_comment<'a>(key: &str, line: &'a str) -> (&'a str, &'a str) {
    let line = line.trim_end_matches(['\r', '\n']);
    let whole = parse(line).and_then(|map| map.get(key).map(|n| n.value.clone()));
    if let Some(whole) = whole {
        let mut from = key.len() + 1;
        while let Some(found) = line[from..].find(['#']) {
            let at = from + found;
            if line[..at].ends_with([' ', '\t']) {
                let before = line[..at].trim_end();
                let same = parse(before)
                    .and_then(|map| map.get(key).map(|n| same(&n.value, &whole)))
                    .unwrap_or(false);
                if same {
                    return (before, &line[before.len()..]);
                }
            }
            from = at + 1;
        }
    }
    (line, "")
}

/// The comment behind the key line of a field whose lines are `field`, with the blanks
/// in front of it, or `""`. A ` #` counts if the field without it has the same value;
/// one that cannot be checked that way refuses the change.
fn head_comment<'a>(key: &str, field: &'a str) -> Result<&'a str, EditError> {
    let (head, rest) = field.split_at(lines(field).next().map_or(0, str::len));
    if rest.is_empty() {
        return Ok(comment(key, head));
    }
    let head = head.trim_end_matches(['\r', '\n']);
    let starts: Vec<_> = head
        .char_indices()
        .filter(|&(i, c)| c == '#' && i > key.len() && head[..i].ends_with([' ', '\t']))
        .map(|(i, _)| i)
        .collect();
    if starts.is_empty() {
        return Ok("");
    }
    let value = |text: &str| parse(text).and_then(|map| map.get(key).map(|n| n.value.clone()));
    let Some(whole) = value(field) else {
        return Err(EditError::NotKept);
    };
    for at in starts {
        let before = head[..at].trim_end();
        if value(&format!("{before}\n{rest}")).is_some_and(|v| same(&v, &whole)) {
            return Ok(&head[before.len()..]);
        }
    }
    Ok("")
}

/// The comment in `line` behind column `from`, with the blanks in front of it, or `""`:
/// a `#` behind a blank outside quotes. A quote opens only where a value begins (behind
/// `:`, `[`, `{`, `,`, `-`, `?` or at the start); `\"` and `''` stay inside.
fn behind(line: &str, from: usize) -> &str {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut quote = None;
    let mut chars = line.char_indices().filter(|(i, _)| *i >= from).peekable();
    while let Some((i, c)) = chars.next() {
        match quote {
            Some('"') if c == '\\' => {
                chars.next();
            }
            Some('\'') if c == '\'' && chars.peek().is_some_and(|&(_, n)| n == '\'') => {
                chars.next();
            }
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' if starts_value(&line[..i]) => quote = Some(c),
                '#' if i == 0 || line[..i].ends_with([' ', '\t']) => {
                    return &line[line[..i].trim_end().len()..];
                }
                _ => {}
            },
        }
    }
    ""
}

/// Whether a value may begin behind `before`.
fn starts_value(before: &str) -> bool {
    let before = before.trim_end();
    before.is_empty() || before.ends_with([':', '[', '{', ',', '-', '?'])
}

/// The comments in `lines`, without the blanks around them: whole comment lines and
/// comments behind a value.
fn comments<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    lines
        .map(|line| behind(line, 0).trim())
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether every comment of the front matter of `old` is still in `changed`, but for
/// `droppable`, the comments inside the changed value.
fn check_comments(old: &str, changed: &str, droppable: Vec<String>) -> Result<(), EditError> {
    let of = |text: &str| {
        yaml::fields_span(text).map_or_else(Vec::new, |region| comments(lines(&text[region])))
    };
    let mut left = of(changed);
    let mut droppable = droppable;
    for comment in of(old) {
        if let Some(i) = left.iter().position(|c| *c == comment) {
            left.swap_remove(i);
        } else if let Some(i) = droppable.iter().position(|c| *c == comment) {
            droppable.swap_remove(i);
        } else {
            return Err(EditError::NotKept);
        }
    }
    Ok(())
}

/// The fields of `text` read as YAML, if that works without errors.
fn parse(text: &str) -> Option<Map> {
    let (map, _, d) = yaml::document(text, 0).ok()?;
    d.iter()
        .all(|d| d.severity != crate::Severity::Error)
        .then_some(map)
}

/// `text` as a YAML value: plain if it reads back as exactly the text, else in double
/// quotes.
fn scalar(text: &str) -> String {
    let plain = !text.contains(['\n', '\r'])
        && parse(&format!("k: {text}\n")).is_some_and(|map| {
            matches!(map.get("k").map(|n| &n.value),
                Some(Value::Text(t) | Value::Number(t)) if t == text)
        });
    if plain { text.to_owned() } else { quoted(text) }
}

/// The value of the field `name` for `name`, as [`set_field`] writes it.
pub(crate) fn name_value(name: &str) -> String {
    scalar(name)
}

/// `text` as an item of a list in flow form.
fn list_item(text: &str) -> String {
    let plain = !text.contains(['\n', '\r'])
        && parse(&format!("k: [{text}]\n")).is_some_and(|map| {
            match map.get("k").map(|n| &n.value) {
                Some(Value::List(items)) => {
                    items.len() == 1
                        && matches!(&items[0].value, Value::Text(t) | Value::Number(t) if t == text)
                }
                _ => false,
            }
        });
    if plain { text.to_owned() } else { quoted(text) }
}

/// `text` as an item of `aliases`, which other programs read: in quotes also where they
/// could take it for a number, a date or `true` and `false` (`007`, `1984`, `yes`).
fn alias_item(text: &str) -> String {
    let word = text.starts_with(char::is_alphabetic)
        && !["yes", "no", "on", "off"]
            .iter()
            .any(|w| text.eq_ignore_ascii_case(w));
    if word { list_item(text) } else { quoted(text) }
}

/// Whether two values are equal, whatever their place in the text.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(&a.value, &b.value))
        }
        (Value::Map(a), Value::Map(b)) => same_maps(a, b),
        _ => a == b,
    }
}

fn same_maps(a: &Map, b: &Map) -> bool {
    a.entries.len() == b.entries.len()
        && a.entries
            .iter()
            .zip(&b.entries)
            .all(|((ka, va), (kb, vb))| ka.name == kb.name && same(&va.value, &vb.value))
}

/// Whether `changed` holds the old text with only `field` set to `wanted`.
fn check_field(
    kind: EntryKind,
    old: &str,
    changed: &str,
    field: &FormField,
    wanted: &FieldValue,
) -> Result<(), EditError> {
    let kept = || -> Option<bool> {
        entry_of(kind, changed).ok()?;
        if yaml::body(old).0 != yaml::body(changed).0 {
            return Some(false);
        }
        let before = fields_of(old)?;
        let after = fields_of(changed)?;
        let others = |map: &Map| Map {
            entries: map
                .entries
                .iter()
                .filter(|(k, _)| k.name != field.key)
                .cloned()
                .collect(),
            unnamed: map.unnamed,
        };
        Some(same_maps(&others(&before), &others(&after)) && current(&after, field).0 == *wanted)
    };
    if kept().unwrap_or(false) {
        Ok(())
    } else {
        Err(EditError::NotKept)
    }
}

/// The text under the front matter, where it starts in `text`, and the spans of the
/// named sections in it.
fn layout(kind: EntryKind, text: &str) -> (&str, usize, Vec<Range<usize>>) {
    let (body, first_line) = yaml::body(text);
    let (_, _, spans) =
        split_text_with_spans(body, first_line, kind.form().sections, &mut Vec::new());
    (body, text.len() - body.len(), spans)
}

/// The parts of a body of `len` bytes outside `spans`; the first one always, even empty.
fn gaps(len: usize, spans: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut gaps = Vec::new();
    let mut at = 0;
    for span in spans {
        if span.start > at || gaps.is_empty() {
            gaps.push(at..span.start);
        }
        at = span.end;
    }
    if at < len || gaps.is_empty() {
        gaps.push(at..len);
    }
    gaps
}

/// The body with the prose in `gap` replaced by `prose`.
fn prose_in_place(body: &str, gap: Range<usize>, prose: &str) -> String {
    let more = gap.end < body.len();
    let replacement = if prose.is_empty() {
        if gap.start == 0 && more {
            "\n".to_owned()
        } else if !more {
            return without_blank_end(&body[..gap.start]);
        } else {
            String::new()
        }
    } else {
        let before = &body[..gap.start];
        let lead = if gap.start == 0 || before.ends_with("\n\n") {
            if gap.start == 0 { "\n" } else { "" }
        } else if before.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        format!("{lead}{prose}\n{}", if more { "\n" } else { "" })
    };
    replace(body, gap, &replacement)
}

/// The body with `prose` above the sections in `spans` and nothing else.
fn prose_on_top(body: &str, spans: &[Range<usize>], prose: &str) -> String {
    if prose.is_empty() && spans.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n");
    if !prose.is_empty() {
        out.push_str(prose);
        out.push('\n');
    }
    for span in spans {
        if out != "\n" && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&body[span.clone()]);
    }
    format!("\n{}", without_blank_end(&out[1..]))
}

/// `body` with `block` inserted at `at`, the start of a heading or the end, with one blank
/// line in front of it and, if a heading follows, behind it.
fn insert_block(body: &str, at: usize, block: &str) -> String {
    let (before, after) = body.split_at(at);
    let mut out = if before.trim().is_empty() {
        String::new()
    } else {
        before.to_owned()
    };
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(block);
    if !after.is_empty() {
        out.push('\n');
    }
    out.push_str(after);
    out
}

/// `text` without blank lines at its end; blank text is empty.
fn without_blank_end(text: &str) -> String {
    let content = text.trim_end().len();
    if content == 0 {
        return String::new();
    }
    match text[content..].find('\n') {
        Some(i) => text[..=content + i].to_owned(),
        None => format!("{text}\n"),
    }
}

/// `text` up to `start`, where the body begins, followed by `body`.
fn join(text: &str, start: usize, body: &str) -> String {
    let mut out = text[..start].to_owned();
    if !body.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(body);
    out
}

fn replace(text: &str, range: Range<usize>, with: &str) -> String {
    let mut out = String::with_capacity(text.len() + with.len());
    out.push_str(&text[..range.start]);
    out.push_str(with);
    out.push_str(&text[range.end..]);
    out
}

/// What a change of the text under the front matter should give.
enum Target<'a> {
    Prose(&'a str),
    Section(&'static str, &'a str),
}

/// Whether `changed` holds `old` with only the target changed to its value.
fn check_text(kind: EntryKind, old: &Entry, changed: &str, target: Target<'_>) -> bool {
    let Ok(new) = entry_of(kind, changed) else {
        return false;
    };
    let sections = |e: &Entry, skip: Option<&str>| -> Vec<(&'static str, String)> {
        e.sections
            .iter()
            .filter(|s| Some(s.title) != skip)
            .map(|s| (s.title, s.text.clone()))
            .collect()
    };
    let mut fields = new.clone();
    fields.prose.clone_from(&old.prose);
    fields.sections.clone_from(&old.sections);
    if fields != *old {
        return false;
    }
    match target {
        Target::Prose(prose) => new.prose == prose && sections(&new, None) == sections(old, None),
        Target::Section(name, text) => {
            let found = new.sections.iter().find(|s| s.title == name);
            new.prose == old.prose
                && sections(&new, Some(name)) == sections(old, Some(name))
                && found.map_or("", |s| s.text.as_str()) == text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EditError, FieldValue, replace_sources, set_field, set_prose, set_section, with_aliases,
    };
    use crate::entry::{EntryKind, read_entry};

    const FIGURE: &str = "---\n# Notiz oben\nname: Merle Fanholt\naliase:\n  - Merle\n  - die Fanholt\n\n# zur Art\nart: Robbenvolk # vorläufig\neigenes: [x, y]\nberuf: Lotsin\n---\nMerle hütet das Feuer.\n";

    fn text(s: &str) -> FieldValue {
        FieldValue::Text(s.to_owned())
    }

    fn list(items: &[&str]) -> FieldValue {
        FieldValue::List(items.iter().map(|&i| i.to_owned()).collect())
    }

    fn figure(key: &str, value: FieldValue) -> String {
        set_field(EntryKind::Figure, FIGURE, key, value).expect("change")
    }

    #[test]
    fn aliases_hold_the_name_and_the_other_names() {
        for (fields, expected) in [
            (
                "name: N\nstand: fertig\n",
                "name: N\naliases: [N]\nstand: fertig\n",
            ),
            (
                "name: N\naliase: [A, N, \"B, C\"]\nart: x\n",
                "name: N\naliase: [A, N, \"B, C\"]\naliases: [N, A, \"B, C\"]\nart: x\n",
            ),
            // Values of the author stay behind them, in the form of the list.
            (
                "name: N\naliase: [A]\naliases:\n  - Eigen\n  - A\nart: x\n",
                "name: N\naliase: [A]\naliases:\n  - N\n  - A\n  - Eigen\nart: x\n",
            ),
            (
                "aliases: Eigen # meins\nname: N\n",
                "aliases: [N, Eigen] # meins\nname: N\n",
            ),
            ("aliases:\nname: N\n", "aliases: [N]\nname: N\n"),
            // No other program takes a name for a number, a date or a flag.
            (
                "name: 1984\naliases: [\"007\", \"yes\", 2020-01-01]\n",
                "name: 1984\naliases: [\"1984\", \"007\", \"yes\", \"2020-01-01\"]\n",
            ),
            // Complete already, in any order.
            (
                "name: N\naliase: [A]\naliases: [Eigen, A, N]\n",
                "name: N\naliase: [A]\naliases: [Eigen, A, N]\n",
            ),
        ] {
            let text = format!("---\n{fields}---\nText.\n");
            let changed = with_aliases(EntryKind::Place, None, &text);
            assert_eq!(changed, format!("---\n{expected}---\nText.\n"));
            assert_eq!(
                with_aliases(EntryKind::Place, Some(&text), &changed),
                changed
            );
        }
    }

    #[test]
    fn aliases_follow_a_changed_name() {
        let before = "---\nname: Alt\naliase: [A, B]\naliases: [Eigen, Alt, A, B]\n---\n";
        let text = "---\nname: Neu\naliase: [B, C]\naliases: [Eigen, Alt, A, B]\n---\n";
        assert_eq!(
            with_aliases(EntryKind::Figure, Some(before), text),
            "---\nname: Neu\naliase: [B, C]\naliases: [Neu, B, C, Eigen]\n---\n"
        );
        // The old name lives on as another name.
        let text = "---\nname: Neu\naliase: [Alt]\naliases: [Alt, A, B]\n---\n";
        assert_eq!(
            with_aliases(EntryKind::Figure, Some(before), text),
            "---\nname: Neu\naliase: [Alt]\naliases: [Neu, Alt]\n---\n"
        );
    }

    #[test]
    fn aliases_that_would_lose_something_stay() {
        for field in [
            "aliases: Eine, Andere\n",
            "aliases: {a: b}\n",
            "aliases: [[a], b]\n",
            "aliases:\n  - Eigen # wichtig\n",
            "aliases:\n  # wichtig\n  - Eigen\n",
            "\"aliases\": [Eigen]\n",
        ] {
            let text = format!("---\nname: N\n{field}art: x\n---\nText.\n");
            assert_eq!(with_aliases(EntryKind::Place, None, &text), text);
        }
        assert_eq!(with_aliases(EntryKind::Place, None, "Text."), "Text.");
    }

    #[test]
    fn a_text_field_is_changed_in_its_line_with_its_comment() {
        assert_eq!(
            figure("art", text("Mensch")),
            FIGURE.replace("art: Robbenvolk # vorläufig", "art: Mensch # vorläufig")
        );
        assert_eq!(
            figure("beruf", text(" Fährfrau ")),
            FIGURE.replace("beruf: Lotsin", "beruf: Fährfrau")
        );
        assert_eq!(
            figure("name", text("Merle")),
            FIGURE.replace("name: Merle Fanholt", "name: Merle")
        );
    }

    #[test]
    fn values_are_quoted_only_where_needed() {
        for (value, written) in [
            ("1488-04-01", "1488-04-01"),
            ("917", "917"),
            ("true", "\"true\""),
            ("a: b", "\"a: b\""),
            ("# x", "\"# x\""),
            ("x#y", "x#y"),
            ("x #y", "\"x #y\""),
            ("[x]", "\"[x]\""),
            ("Sie sagt \"nein\"", "Sie sagt \"nein\""),
            ("\"zitiert\"", "\"\\\"zitiert\\\"\""),
            ("zwei\nZeilen", "\"zwei\\nZeilen\""),
        ] {
            let changed = figure("rolle", text(value));
            assert!(
                changed.contains(&format!("\nrolle: {written}\n")),
                "{value:?}: {changed}"
            );
            let entry = read_entry(EntryKind::Figure, "x", &changed)
                .value
                .expect("entry");
            let crate::EntryDetails::Figure(f) = entry.details else {
                panic!("figure");
            };
            assert_eq!(f.role.as_deref(), Some(value));
        }
    }

    #[test]
    fn a_new_field_goes_into_the_order_of_the_form() {
        // Behind the last field of the form in front of it.
        assert_eq!(
            figure("rolle", text("Lotsin")),
            FIGURE.replace("  - die Fanholt\n", "  - die Fanholt\nrolle: Lotsin\n")
        );
        assert_eq!(
            figure("geburt", text("1170")),
            FIGURE.replace("beruf: Lotsin\n", "beruf: Lotsin\ngeburt: 1170\n")
        );
        // In front of the first one behind it, and behind `name` even far below.
        let text_ = "---\n# zum Stand\nstand: entwurf\nname: N\n---\n";
        assert_eq!(
            set_field(EntryKind::Term, text_, "aliase", list(&["A"])).expect("change"),
            "---\n# zum Stand\nstand: entwurf\nname: N\naliase: [A]\n---\n"
        );
        let text_ = "---\nmodul: M\nname: N\n---\n";
        assert_eq!(
            set_field(EntryKind::Term, text_, "kategorie", text("K")).expect("change"),
            "---\nmodul: M\nname: N\nkategorie: K\n---\n"
        );
    }

    #[test]
    fn emptying_removes_the_field_with_its_lines() {
        assert_eq!(
            figure("aliase", FieldValue::Empty),
            FIGURE.replace("aliase:\n  - Merle\n  - die Fanholt\n", "")
        );
        assert_eq!(
            figure("art", text("  ")),
            FIGURE.replace("art: Robbenvolk # vorläufig\n", "")
        );
        assert_eq!(
            figure("beruf", list(&[])),
            FIGURE.replace("beruf: Lotsin\n", "")
        );
        // A field that is not there stays away.
        assert_eq!(figure("tod", FieldValue::Empty), FIGURE);
    }

    #[test]
    fn lists_keep_their_form() {
        assert_eq!(
            figure("aliase", list(&[" Merle ", "", "Fanholt, die", "M."])),
            FIGURE.replace(
                "  - Merle\n  - die Fanholt\n",
                "  - Merle\n  - \"Fanholt, die\"\n  - M.\n"
            )
        );
        let text_ = "---\nname: N\nbeteiligte: [A, B] # alle\n---\n";
        assert_eq!(
            set_field(EntryKind::Event, text_, "beteiligte", list(&["C"])).expect("change"),
            "---\nname: N\nbeteiligte: [C] # alle\n---\n"
        );
        let text_ = "---\nname: N\naliase: Einer\n---\n";
        assert_eq!(
            set_field(EntryKind::Event, text_, "aliase", list(&["Einer", "Zwei"])).expect("change"),
            "---\nname: N\naliase: [Einer, Zwei]\n---\n"
        );
    }

    #[test]
    fn flags_and_choices() {
        let text_ = "---\nname: N\n---\n";
        let changed = set_field(
            EntryKind::Term,
            text_,
            "typ_pruefen",
            FieldValue::Flag(true),
        )
        .expect("change");
        assert_eq!(changed, "---\nname: N\ntyp_pruefen: true\n---\n");
        let changed = set_field(EntryKind::Term, text_, "stand", text("fertig")).expect("change");
        assert_eq!(changed, "---\nname: N\nstand: fertig\n---\n");
        assert!(matches!(
            set_field(EntryKind::Term, text_, "stand", text("halb")),
            Err(EditError::InvalidValue { .. })
        ));
        assert!(matches!(
            set_field(EntryKind::Term, text_, "typ_pruefen", text("ja")),
            Err(EditError::InvalidValue { .. })
        ));
        assert!(matches!(
            set_field(EntryKind::Term, text_, "aliase", text("A")),
            Err(EditError::InvalidValue { .. })
        ));
        assert!(matches!(
            set_field(EntryKind::Term, text_, "kategorie", FieldValue::Flag(false)),
            Err(EditError::InvalidValue { .. })
        ));
    }

    #[test]
    fn refused_changes() {
        assert_eq!(
            set_field(EntryKind::Figure, FIGURE, "name", FieldValue::Empty),
            Err(EditError::NameRequired)
        );
        assert_eq!(
            set_field(EntryKind::Figure, FIGURE, "name", text(" ")),
            Err(EditError::NameRequired)
        );
        assert_eq!(
            set_field(EntryKind::Figure, FIGURE, "typ", text("figur")),
            Err(EditError::UnknownField("typ".into()))
        );
        assert_eq!(
            set_field(EntryKind::Figure, FIGURE, "eigenes", text("z")),
            Err(EditError::UnknownField("eigenes".into()))
        );
        assert_eq!(
            set_field(EntryKind::Figure, "Nur Text.\n", "art", text("z")),
            Err(EditError::NotAnEntry)
        );
        assert_eq!(
            set_field(
                EntryKind::Term,
                "---\n\"name\": N\n---\n",
                "name",
                text("M")
            ),
            Err(EditError::UnusualFrontMatter)
        );
        assert_eq!(
            set_field(
                EntryKind::Term,
                "---\n{name: N, modul: M}\n---\n",
                "modul",
                text("K")
            ),
            Err(EditError::UnusualFrontMatter)
        );
        assert_eq!(
            set_field(EntryKind::Term, "---\n{name: N}\n---\n", "modul", text("K")),
            Err(EditError::UnusualFrontMatter)
        );
        // The same value leaves the text as it is.
        assert_eq!(figure("beruf", text("Lotsin")), FIGURE);
    }

    const BODY: &str = "---\nname: N\n---\nOben.\n\n## Aussehen\n\nGrau.\n\n```\n## Stimme\n```\n\n## Verlauf\n- 1488 Lotsin\n";

    fn figure_text(title: &str, value: &str) -> String {
        set_section(EntryKind::Figure, BODY, title, value).expect("change")
    }

    #[test]
    fn a_section_is_replaced_added_and_removed() {
        assert_eq!(
            figure_text("aussehen", "Weiß.\n\nGroß.\n"),
            BODY.replace("Grau.\n\n```\n## Stimme\n```\n", "Weiß.\n\nGroß.\n")
        );
        assert_eq!(
            figure_text("Verlauf", "- 1490 Wärterin"),
            BODY.replace("- 1488 Lotsin", "\n- 1490 Wärterin")
        );
        assert_eq!(
            figure_text("Stimme", "Rau."),
            BODY.replace("\n## Verlauf", "\n## Stimme\n\nRau.\n\n## Verlauf")
        );
        assert_eq!(
            figure_text("Aussehen", ""),
            BODY.replace("## Aussehen\n\nGrau.\n\n```\n## Stimme\n```\n\n", "")
        );
        assert_eq!(
            figure_text("Verlauf", "\n"),
            BODY.replace("\n## Verlauf\n- 1488 Lotsin\n", "")
        );
        assert_eq!(figure_text("Stimme", ""), BODY);
        // A section in front of all others and one at the end of an empty text.
        let text_ = "---\nname: N\n---\n## Stimme\nRau.\n";
        assert_eq!(
            set_section(EntryKind::Figure, text_, "Aussehen", "Grau.").expect("change"),
            "---\nname: N\n---\n\n## Aussehen\n\nGrau.\n\n## Stimme\nRau.\n"
        );
        assert_eq!(
            set_section(EntryKind::Term, "---\nname: N\n---", "Verlauf", "A.").expect("change"),
            "---\nname: N\n---\n\n## Verlauf\n\nA.\n"
        );
        assert_eq!(
            set_section(EntryKind::Term, BODY, "Aussehen", "A."),
            Err(EditError::UnknownSection("Aussehen".into()))
        );
        // A heading of a known section inside the text would split it.
        assert_eq!(
            set_section(
                EntryKind::Figure,
                BODY,
                "Aussehen",
                "Grau.\n\n## Verlauf\nx"
            ),
            Err(EditError::NotKept)
        );
    }

    #[test]
    fn prose_in_one_piece_is_replaced_where_it_stands() {
        assert_eq!(
            set_prose(EntryKind::Figure, BODY, "Neu.\n\nZweiter Absatz.").expect("change"),
            BODY.replace("Oben.\n", "\nNeu.\n\nZweiter Absatz.\n")
        );
        assert_eq!(
            set_prose(EntryKind::Figure, BODY, "").expect("change"),
            BODY.replace("Oben.\n\n", "\n")
        );
        let text_ = "---\nname: N\n---\n## Verlauf\nA.\n";
        assert_eq!(
            set_prose(EntryKind::Term, text_, "Oben.").expect("change"),
            "---\nname: N\n---\n\nOben.\n\n## Verlauf\nA.\n"
        );
        // Prose behind the sections stays there if it starts with a heading.
        let text_ = "---\nname: N\n---\n## Verlauf\nA.\n\n## Sagen\nViele.\n";
        assert_eq!(
            set_prose(EntryKind::Term, text_, "## Sagen\nWenige.").expect("change"),
            "---\nname: N\n---\n## Verlauf\nA.\n\n## Sagen\nWenige.\n"
        );
        // Otherwise it goes on top.
        assert_eq!(
            set_prose(EntryKind::Term, text_, "Wenige.").expect("change"),
            "---\nname: N\n---\n\nWenige.\n\n## Verlauf\nA.\n"
        );
    }

    #[test]
    fn spread_prose_is_gathered_on_top() {
        let text_ =
            "---\nname: N\n---\nEins.\n\n## Aussehen\nGrau.\n\n## Sagen\nZwei.\n\n## Verlauf\nA.\n";
        assert_eq!(
            set_prose(EntryKind::Figure, text_, "Alles.").expect("change"),
            "---\nname: N\n---\n\nAlles.\n\n## Aussehen\nGrau.\n\n## Verlauf\nA.\n"
        );
        assert_eq!(
            set_prose(EntryKind::Figure, text_, "").expect("change"),
            "---\nname: N\n---\n\n## Aussehen\nGrau.\n\n## Verlauf\nA.\n"
        );
        // A known heading in the prose would become a section.
        assert_eq!(
            set_prose(EntryKind::Figure, text_, "Alles.\n## Stimme\nRau."),
            Err(EditError::NotKept)
        );
        // Unchanged prose leaves the text alone.
        assert_eq!(
            set_prose(EntryKind::Figure, text_, "Eins.\n\n## Sagen\nZwei.\n").expect("same"),
            text_
        );
    }

    const COMMENTED: &str = "---\nname: N\n---\nOben.\n\n<!--\n## Verlauf\nAlt.\n-->\n\n## Aussehen\nGrau.\n<!--\n## Verlauf\n-->\n\n## Verlauf\nA.\n";

    fn commented(title: &str, value: &str) -> Result<String, EditError> {
        set_section(EntryKind::Figure, COMMENTED, title, value)
    }

    #[test]
    fn headings_in_comments_are_no_sections_when_changing() {
        // The real section changes, the comments in front of it stay.
        assert_eq!(
            commented("Verlauf", "B.").expect("change"),
            COMMENTED.replace("## Verlauf\nA.\n", "## Verlauf\n\nB.\n")
        );
        assert_eq!(
            commented("Aussehen", "Weiß.").expect("change"),
            COMMENTED.replace(
                "## Aussehen\nGrau.\n<!--\n## Verlauf\n-->\n",
                "## Aussehen\n\nWeiß.\n"
            )
        );
        assert_eq!(
            commented("Aussehen", "").expect("change"),
            COMMENTED.replace("## Aussehen\nGrau.\n<!--\n## Verlauf\n-->\n\n", "")
        );
        assert_eq!(
            commented("Stimme", "Rau.\n<!--\n## Verlauf\n-->").expect("change"),
            COMMENTED.replace(
                "-->\n\n## Verlauf\nA.",
                "-->\n\n## Stimme\n\nRau.\n<!--\n## Verlauf\n-->\n\n## Verlauf\nA."
            )
        );
        let prose = "Oben.\n\n<!--\n## Verlauf\nNeu.\n-->";
        let changed = set_prose(EntryKind::Figure, COMMENTED, prose).expect("change");
        assert_eq!(
            changed,
            COMMENTED
                .replace("---\nOben.", "---\n\nOben.")
                .replace("Alt.", "Neu.")
        );
        // A comment opened in a list item reaches to `-->`, its heading stays no section.
        let listed =
            "---\nname: N\n---\n- Punkt\n  <!--\n## Verlauf\nA.\n-->\n\n## Aussehen\nGrau.\n";
        assert_eq!(
            set_section(EntryKind::Figure, listed, "Aussehen", "Weiß.").expect("change"),
            listed.replace("## Aussehen\nGrau.\n", "## Aussehen\n\nWeiß.\n")
        );
        let changed = set_section(EntryKind::Figure, listed, "Verlauf", "B.").expect("change");
        assert!(changed.starts_with(listed), "{changed}");
        let sections = read_entry(EntryKind::Figure, "x", &changed)
            .value
            .expect("entry")
            .sections;
        let found: Vec<_> = sections
            .iter()
            .map(|s| (s.title, s.text.as_str()))
            .collect();
        assert_eq!(found, [("Aussehen", "Grau."), ("Verlauf", "B.")]);
        // A comment that never closes would hide the sections behind it.
        assert_eq!(
            commented("Aussehen", "Grau.\n<!--"),
            Err(EditError::NotKept)
        );
        assert_eq!(
            set_prose(EntryKind::Figure, COMMENTED, "<!--"),
            Err(EditError::NotKept)
        );
        // A new section would land in the comment, so nothing is saved.
        assert_eq!(
            set_section(
                EntryKind::Figure,
                "---\nname: N\n---\nOben.\n<!--\n## Verlauf\n",
                "Verlauf",
                "A."
            ),
            Err(EditError::NotKept)
        );
    }

    #[test]
    fn comment_lines_behind_a_value_stay_with_the_next_field() {
        let text_ = "---\nname: N\naliase:\n  - a\n\n# zur Art\n  # eingerückt\nart: X\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["b"])).expect("change"),
            "---\nname: N\naliase:\n  - b\n\n# zur Art\n  # eingerückt\nart: X\n---\n"
        );
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", FieldValue::Empty).expect("change"),
            "---\nname: N\n\n# zur Art\n  # eingerückt\nart: X\n---\n"
        );
    }

    #[test]
    fn the_comment_of_the_key_line_stays_with_values_of_several_lines() {
        let text_ = "---\nname: N\nberuf: | # Notiz\n  Erste Zeile\n  zweite\nart: X\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "beruf", text("Lotsin")).expect("change"),
            "---\nname: N\nberuf: Lotsin # Notiz\nart: X\n---\n"
        );
        let text_ = "---\nname: N\naliase: [a, # erste\n  b]\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["c"])).expect("change"),
            "---\nname: N\naliase: [c] # erste\n---\n"
        );
        // Comments behind items go with the old value.
        let text_ = "---\nname: N\naliase:\n  - a # erste\n  - b\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["c"])).expect("change"),
            "---\nname: N\naliase:\n  - c\n---\n"
        );
    }

    #[test]
    fn a_change_that_would_lose_more_is_refused() {
        // A comment line in column 1 inside a block list ends the field there; the rest of
        // the list would change its value, which `check_field` refuses.
        let text_ = "---\nname: N\naliase:\n# Kommentar\n  - a\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["b"])),
            Err(EditError::NotKept)
        );
        // `check_comments` on its own: in `set_field` the field range and the kept comment
        // of the key line leave it nothing to find, it guards against mistakes in them.
        assert_eq!(
            super::check_comments("---\nname: N\n# weg\n---\n", "---\nname: N\n---\n", vec![]),
            Err(EditError::NotKept)
        );
        assert_eq!(
            super::check_comments(
                "---\nname: N # a\n# b\n---\n",
                "---\n# b\nname: M # a\n---\n",
                vec![]
            ),
            Ok(())
        );
        assert_eq!(
            super::check_comments(
                "---\nname: N\naliase:\n  - a # weg\n---\n",
                "---\nname: N\naliase: [b]\n---\n",
                vec!["# weg".into()]
            ),
            Ok(())
        );
        // `#` inside quotes is no comment.
        assert!(super::comments(["name: \"a # b\"\n", "art: 'x #y' # c\n"].into_iter()) == ["# c"]);
    }

    #[test]
    fn a_value_of_another_kind_is_not_overwritten() {
        for (kind, text_, key, value) in [
            (
                EntryKind::Figure,
                "---\nname: N\naliase: {a: 1}\n---\n",
                "aliase",
                list(&["b"]),
            ),
            (
                EntryKind::Figure,
                "---\nname: N\nart:\n  x: y\n---\n",
                "art",
                text("Mensch"),
            ),
            (
                EntryKind::Figure,
                "---\nname: N\nart: [a, b]\n---\n",
                "art",
                FieldValue::Empty,
            ),
            (
                EntryKind::Term,
                "---\nname: N\ntyp_pruefen: ja\n---\n",
                "typ_pruefen",
                FieldValue::Flag(true),
            ),
        ] {
            assert_eq!(
                set_field(kind, text_, key, value),
                Err(EditError::UnexpectedValue(key.into())),
                "{text_}"
            );
        }
    }

    #[test]
    fn lines_with_a_hash_in_a_block_scalar_are_text() {
        for head in ["art: |", "art: >-", "art: | # Notiz"] {
            let text_ = format!("---\nname: N\n{head}\n  a\n  # kein Kommentar\nberuf: B\n---\n");
            let comment = head
                .split_once(" #")
                .map_or(String::new(), |(_, c)| format!(" #{c}"));
            assert_eq!(
                set_field(EntryKind::Figure, &text_, "art", text("X")).expect("change"),
                format!("---\nname: N\nart: X{comment}\nberuf: B\n---\n"),
                "{head}"
            );
            assert_eq!(
                set_field(EntryKind::Figure, &text_, "art", FieldValue::Empty).expect("change"),
                "---\nname: N\nberuf: B\n---\n",
                "{head}"
            );
        }
        // A block scalar as list item.
        let text_ = "---\nname: N\naliase:\n  - |\n    a\n    # kein Kommentar\nart: X\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["b"])).expect("change"),
            "---\nname: N\naliase:\n  - b\nart: X\n---\n"
        );
    }

    #[test]
    fn the_comment_of_the_key_line_is_checked_against_the_value() {
        // An apostrophe inside a plain value opens no quote.
        let text_ = "---\nname: N\naliase: [Merle's, # erste\n  b]\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["c"])).expect("change"),
            "---\nname: N\naliase: [c] # erste\n---\n"
        );
        // ` #` inside a quoted value of several lines is text, not a comment.
        let text_ = "---\nname: N\nart: \"a \\\" # b\n  c\"\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "art", text("X")).expect("change"),
            "---\nname: N\nart: X\n---\n"
        );
        let text_ = "---\nname: N\nart: 'it''s # b\n  c' # echt\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "art", text("X")).expect("change"),
            "---\nname: N\nart: X\n---\n"
        );
        // A comment that cannot be checked alone refuses the change.
        let text_ = "---\nname: &n N\naliase: [*n, # c\n  b]\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["c"])),
            Err(EditError::NotKept)
        );
        // The same rules when looking for comments.
        let found = super::comments(
            [
                "aliase: [Merle's, # c\n",
                "art: \"a \\\" # b\" # d\n",
                "rolle: 'it''s # x' # e\n",
                "beruf: O'Brien # f\n",
            ]
            .into_iter(),
        );
        assert_eq!(found, ["# c", "# d", "# e", "# f"]);
    }

    #[test]
    fn block_lists_without_indentation() {
        let text_ = "---\nname: N\naliase:\n- a\n- b\nart: X\n---\n";
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", list(&["c"])).expect("change"),
            "---\nname: N\naliase:\n- c\nart: X\n---\n"
        );
        assert_eq!(
            set_field(EntryKind::Figure, text_, "aliase", FieldValue::Empty).expect("change"),
            "---\nname: N\nart: X\n---\n"
        );
    }

    fn sources(text: &str, changes: &[(usize, &str)]) -> Option<String> {
        let changes: Vec<_> = changes
            .iter()
            .map(|&(i, new)| (i, new.to_owned()))
            .collect();
        replace_sources(EntryKind::Figure, text, &changes)
    }

    #[test]
    fn a_source_changes_where_it_stands() {
        for (field, changes, expected) in [
            (
                "quelle: \"Band 1, 3\" # drei",
                vec![(0, "Band 1, 12")],
                "quelle: \"Band 1, 12\" # drei",
            ),
            (
                "quelle: >-\n  Band 1, 3",
                vec![(0, "Band 1, 4")],
                "quelle: >-\n  Band 1, 4",
            ),
            (
                "quelle:   Band 1, 3   # Band 1, 3",
                vec![(0, "Band 1, 4")],
                "quelle:   Band 1, 4   # Band 1, 3",
            ),
            // Two sources change places.
            (
                "quelle: [\"Band 1, 3\", Brief, ' Band 1, 4 ']",
                vec![(0, "Band 1, 4"), (2, " Band 1, 3 ")],
                "quelle: [\"Band 1, 4\", Brief, ' Band 1, 3 ']",
            ),
            // The same source twice: only the one meant changes.
            (
                "quelle:\n- Band 1, 3\n# dazwischen\n-  \"Band 1, 3\"",
                vec![(1, "Band 1, 5")],
                "quelle:\n- Band 1, 3\n# dazwischen\n-  \"Band 1, 5\"",
            ),
            (
                "quelle: [\n  \"Band 1, 3\", # a\n  \"Band 1, 4\"\n  ]",
                vec![(1, "Band 1, 9")],
                "quelle: [\n  \"Band 1, 3\", # a\n  \"Band 1, 9\"\n  ]",
            ),
        ] {
            let text = |field: &str| format!("---\nname: N\n{field}\nart: X\n---\nBand 1, 3\n");
            assert_eq!(
                sources(&text(field), &changes),
                Some(text(expected)),
                "{field}"
            );
        }
    }

    #[test]
    fn a_source_in_an_unclear_form_does_not_change() {
        for field in [
            "quelle: [\"Band 1,\\x203\"]",
            "quelle: \"Band 1,\n  3\"",
            "quelle: &a Band 1, 3",
            "? quelle\n: Band 1, 3",
        ] {
            let text = format!("---\nname: N\n{field}\n---\n");
            assert_eq!(sources(&text, &[(0, "Band 1, 4")]), None, "{field}");
        }
        assert_eq!(sources("---\nname: N\n---\n", &[(0, "Band 1, 4")]), None);
    }
}
