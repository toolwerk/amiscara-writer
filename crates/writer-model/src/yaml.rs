//! A small YAML tree with the line and column of every key and value, and the helpers
//! that read fields from it.
//!
//! `yaml-rust2` 0.13 keeps no positions in its tree, so this module builds its own from
//! the events of the parser.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::str::Chars;

use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::scanner::{Marker, ScanError, TScalarStyle};

use crate::diagnostic::{Diagnostic, push};
pub(crate) use crate::text::lines;

/// Longer YAML (`reihe.yml`, `band.yml`, front matter) is refused, in bytes.
pub const MAX_YAML_BYTES: usize = 64 * 1024;

/// Deeper nesting is refused, so that a hostile file cannot exhaust the stack.
const MAX_DEPTH: usize = 64;

/// Start of the message for YAML that cannot be read.
pub(crate) const UNREADABLE: &str = "YAML ist nicht lesbar";

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    /// A quoted or block scalar, or a plain one that is neither number, truth value nor empty.
    Text(String),
    /// A plain scalar that reads as a number, as written (`9.5`, `012`).
    Number(String),
    /// Only plain `true` or `false`.
    Bool(bool),
    List(Vec<Node>),
    Map(Map),
    /// Nothing, `~` or `null`.
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub value: Value,
    /// 1-based line in the whole file.
    pub line: usize,
    /// 1-based column.
    pub column: usize,
    /// Written as a reference with `*`, whose value stays empty.
    pub alias: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Key {
    pub name: String,
    pub line: usize,
    pub column: usize,
}

/// A table in the order of the file. Of two equal keys only the first is kept.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Map {
    pub entries: Vec<(Key, Node)>,
    /// A field was passed over because its name is no text.
    pub unnamed: bool,
}

impl Map {
    pub(crate) fn get(&self, key: &str) -> Option<&Node> {
        self.entries
            .iter()
            .find(|(k, _)| k.name == key)
            .map(|(_, n)| n)
    }
}

/// Reads a whole YAML text whose first line is line `line_offset + 1` of the file.
///
/// The top level must be a table; an empty text is an empty table. `Err` holds the
/// messages if there is no table to read fields from.
pub(crate) fn document(
    text: &str,
    line_offset: usize,
) -> Result<(Map, usize, Vec<Diagnostic>), Vec<Diagnostic>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.len() > MAX_YAML_BYTES {
        return Err(vec![Diagnostic::error(
            line_offset + 1,
            None,
            None,
            format!(
                "{UNREADABLE}: Die Angaben sind größer als {} KB.",
                MAX_YAML_BYTES / 1024
            ),
        )]);
    }
    // The parser takes a lone `\r` for a line break too.
    if let Some(i) = lines(text).position(|l| l.starts_with('%')) {
        return Err(vec![Diagnostic::error(
            line_offset + i + 1,
            Some(1),
            None,
            format!("{UNREADABLE}: Angaben mit `%` am Zeilenanfang werden nicht unterstützt."),
        )]);
    }
    let (root, mut diagnostics) = load(text, line_offset).map_err(|d| vec![d])?;
    match root.value {
        Value::Map(map) => Ok((map, root.line, diagnostics)),
        Value::Empty => Ok((Map::default(), root.line, diagnostics)),
        _ => {
            push(
                &mut diagnostics,
                Diagnostic::error(
                    root.line,
                    Some(root.column),
                    None,
                    "Die oberste Ebene muss aus Feldern der Form `name: wert` bestehen.",
                ),
            );
            Err(diagnostics)
        }
    }
}

/// Builds the tree of the first document.
fn load(text: &str, line_offset: usize) -> Result<(Node, Vec<Diagnostic>), Diagnostic> {
    let mut b = Builder {
        parser: Parser::new_from_str(text),
        text,
        offset: line_offset,
        diagnostics: Vec::new(),
        last_key: None,
    };
    let empty = Node {
        value: Value::Empty,
        line: line_offset + 1,
        column: 1,
        alias: false,
    };
    let (event, _) = b.next()?;
    if event != Event::StreamStart {
        return Ok((empty, b.diagnostics));
    }
    let (event, _) = b.next()?;
    if event != Event::DocumentStart {
        return Ok((empty, b.diagnostics));
    }
    let (event, mark) = b.next()?;
    let root = b.node(event, mark, "", 0)?;
    let (_, _) = b.next()?; // DocumentEnd
    if let Ok((Event::DocumentStart, mark)) = b.parser.next_token() {
        let (line, column) = b.pos(mark);
        b.push(Diagnostic::hint(
            line,
            Some(column),
            None,
            "Nur das erste YAML-Dokument wird gelesen, der Rest nach `---` nicht.",
        ));
    }
    Ok((root, b.diagnostics))
}

struct Builder<'a> {
    parser: Parser<Chars<'a>>,
    text: &'a str,
    offset: usize,
    diagnostics: Vec<Diagnostic>,
    /// Line and path of the last key read, to name the field of a syntax error.
    last_key: Option<(usize, String)>,
}

impl Builder<'_> {
    fn pos(&self, mark: Marker) -> (usize, usize) {
        (mark.line() + self.offset, mark.col() + 1)
    }

    fn push(&mut self, d: Diagnostic) {
        push(&mut self.diagnostics, d);
    }

    fn next(&mut self) -> Result<(Event, Marker), Diagnostic> {
        let result = self.parser.next_token();
        result.map_err(|e| {
            let mut d = unreadable(&e, self.offset);
            // The parser reports a tab at the end of the value before it.
            if is_tab_error(e.info())
                && let Some((line, column)) = tab_at_or_after(self.text, e.marker())
            {
                d.line = line + self.offset;
                d.column = Some(column);
            }
            // The parser reports tabs behind a colon at the character after the last one.
            if is_colon_error(e.info())
                && let Some(c) = e.marker().col().checked_sub(1)
                && char_at(self.text, e.marker().line(), c) == Some('\t')
            {
                d.column = Some(c + 1);
            }
            // Only this error points into the value of the key on its line.
            if e.info().contains("mapping values are not allowed")
                && let Some((line, path)) = &self.last_key
                && *line == d.line
            {
                d.field = Some(path.clone());
            }
            d
        })
    }

    fn node(
        &mut self,
        event: Event,
        mark: Marker,
        path: &str,
        depth: usize,
    ) -> Result<Node, Diagnostic> {
        let (line, column) = self.pos(mark);
        let field = (!path.is_empty()).then_some(path);
        if depth > MAX_DEPTH {
            return Err(Diagnostic::error(
                line,
                Some(column),
                field,
                format!("{UNREADABLE}: zu tief verschachtelt."),
            ));
        }
        let alias = matches!(event, Event::Alias(_));
        let value = match event {
            Event::Scalar(text, style, _, _) => scalar(text, style),
            Event::SequenceStart(_, _) => {
                let mut items = Vec::new();
                loop {
                    let (event, mark) = self.next()?;
                    if event == Event::SequenceEnd {
                        break;
                    }
                    items.push(self.node(event, mark, path, depth + 1)?);
                }
                Value::List(items)
            }
            Event::MappingStart(_, _) => Value::Map(self.map(path, depth)?),
            Event::Alias(_) => {
                self.push(Diagnostic::error(
                    line,
                    Some(column),
                    field,
                    "Verweise mit `*` werden nicht unterstützt, der Wert bleibt leer.",
                ));
                Value::Empty
            }
            _ => {
                return Err(Diagnostic::error(
                    line,
                    Some(column),
                    field,
                    format!("{UNREADABLE}: unerwarteter Aufbau."),
                ));
            }
        };
        Ok(Node {
            value,
            line,
            column,
            alias,
        })
    }

    fn map(&mut self, path: &str, depth: usize) -> Result<Map, Diagnostic> {
        let mut map = Map::default();
        let mut names = HashSet::new();
        loop {
            let (event, mark) = self.next()?;
            if event == Event::MappingEnd {
                break;
            }
            let (line, column) = self.pos(mark);
            let name = match event {
                Event::Scalar(name, _, _, _) => Some(name),
                other => {
                    self.push(Diagnostic::error(
                        line,
                        Some(column),
                        (!path.is_empty()).then_some(path),
                        "Ein Feldname muss Text sein, das Feld wird übergangen.",
                    ));
                    self.node(other, mark, path, depth + 1)?;
                    map.unnamed = true;
                    None
                }
            };
            let child = match &name {
                Some(name) if !path.is_empty() => format!("{path}.{}", shown(name)),
                Some(name) => shown(name),
                None => path.to_owned(),
            };
            if name.is_some() {
                self.last_key = Some((line, child.clone()));
            }
            let (event, mark) = self.next()?;
            let value = self.node(event, mark, &child, depth + 1)?;
            let Some(name) = name else { continue };
            if !names.insert(name.clone()) {
                self.push(Diagnostic::error(
                    line,
                    Some(column),
                    Some(&child),
                    "Das Feld steht doppelt, es gilt das erste.",
                ));
                continue;
            }
            map.entries.push((Key { name, line, column }, value));
        }
        Ok(map)
    }
}

fn scalar(text: String, style: TScalarStyle) -> Value {
    if style != TScalarStyle::Plain {
        return Value::Text(text);
    }
    match text.as_str() {
        "" | "~" | "null" | "Null" | "NULL" => Value::Empty,
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        t if is_number(t) => Value::Number(text),
        _ => Value::Text(text),
    }
}

fn is_number(text: &str) -> bool {
    text.bytes().any(|b| b.is_ascii_digit())
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
        && text.parse::<f64>().is_ok()
}

/// The message for a tab behind the colon of a field.
const COLON_TAB: &str =
    "Tabulator nach dem Doppelpunkt. Zwischen Doppelpunkt und Wert ein Leerzeichen setzen.";

/// The parser raises this only for tabs behind the colon, followed by `-` or a letter.
fn is_colon_error(info: &str) -> bool {
    info.starts_with("':' must be followed by a valid YAML whitespace")
}

/// The character at `line` (1-based) and `column` (0-based, in characters), with the
/// lines as the parser counts them.
fn char_at(text: &str, line: usize, column: usize) -> Option<char> {
    lines(text)
        .nth(line.checked_sub(1)?)?
        .trim_end_matches(['\n', '\r'])
        .chars()
        .nth(column)
}

fn is_tab_error(info: &str) -> bool {
    info.contains("tab") && !info.contains("tag")
}

/// Line and column (both 1-based, column in characters) of the first tab at or after
/// `mark`.
fn tab_at_or_after(text: &str, mark: &Marker) -> Option<(usize, usize)> {
    let (mut line, mut column) = (1, 0);
    for c in text.chars() {
        if c == '\n' {
            line += 1;
            column = 0;
            continue;
        }
        if c == '\t' && (line, column) >= (mark.line(), mark.col()) {
            return Some((line, column + 1));
        }
        column += 1;
    }
    None
}

fn unreadable(e: &ScanError, offset: usize) -> Diagnostic {
    let mark = e.marker();
    Diagnostic::error(
        mark.line() + offset,
        Some(mark.col() + 1),
        None,
        format!("{UNREADABLE}: {}", explain(e.info())),
    )
}

/// A value or key of the file as shown in a message: control characters and line breaks
/// become blanks, and it is cut after 40 characters.
pub(crate) fn shown(value: &str) -> String {
    let value = crate::one_line(value);
    let value = value.trim();
    match value.char_indices().nth(40) {
        Some((end, _)) => format!("{}…", &value[..end]),
        None => value.to_owned(),
    }
}

/// Variation selectors: they choose the look (text or emoji) of the character before.
pub(crate) const VARIATION_SELECTORS: RangeInclusive<char> = '\u{fe00}'..='\u{fe0f}';

/// Tag characters that spell a region behind the flag U+1F3F4 and end with U+E007F.
pub(crate) const EMOJI_TAGS: RangeInclusive<char> = '\u{e0020}'..='\u{e007f}';

/// The flag that a sequence of [`EMOJI_TAGS`] follows.
pub(crate) const TAG_BASE: char = '\u{1f3f4}';

/// The tag character that ends a sequence of [`EMOJI_TAGS`].
pub(crate) const CANCEL_TAG: char = '\u{e007f}';

/// Control characters, line and paragraph separators, and characters that are invisible
/// or change the direction of text: the soft hyphen, joiners, fillers, variation
/// selectors, tag characters, interlinear annotation and the other characters Unicode
/// marks as default ignorable.
pub(crate) fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{061c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{034f}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// The parser's English reason as a German hint for the author.
fn explain(info: &str) -> &'static str {
    let has = |s: &str| info.contains(s);
    if has("mapping values are not allowed") {
        "Doppelpunkt mit Leerzeichen in einem Wert ohne Anführungszeichen. Den Wert in Anführungszeichen setzen."
    } else if is_colon_error(info) {
        COLON_TAB
    } else if is_tab_error(info) {
        "Tabulator in der Einrückung. Mit Leerzeichen einrücken."
    } else if has("quoted scalar") && (has("end of stream") || has("document indicator")) {
        "Anführungszeichen nicht geschlossen."
    } else if has("quoted scalar") {
        "Fehler in einem Wert in Anführungszeichen."
    } else if has("flow sequence") {
        "Liste in eckigen Klammern nicht richtig getrennt oder geschlossen."
    } else if has("flow mapping") {
        "Felder in geschweiften Klammern nicht richtig getrennt oder geschlossen."
    } else if has("anchor") || has("alias") {
        "Fehler bei einem Verweis mit `&` oder `*`."
    } else if has("tag") || has("directive") || has("TAG") {
        "Fehler bei einer Angabe mit `!` oder `%`."
    } else if has("recursion limit") {
        "zu tief verschachtelt."
    } else if has("indentation") || has("block mapping") || has("block collection") || has("key") {
        "Einrückung oder Feldname passt nicht."
    } else {
        "Aufbau ungültig."
    }
}

/// Fields of one table, with the path of the table for messages.
pub(crate) struct Fields<'a> {
    pub map: &'a Map,
    /// 1-based line of the table, for missing fields.
    pub line: usize,
    pub prefix: String,
}

impl<'a> Fields<'a> {
    pub(crate) fn new(map: &'a Map, line: usize) -> Self {
        Self {
            map,
            line,
            prefix: String::new(),
        }
    }

    pub(crate) fn path(&self, key: &str) -> String {
        if self.prefix.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.prefix)
        }
    }

    fn wrong(&self, node: &Node, key: &str, expected: &str, d: &mut Vec<Diagnostic>) {
        let found = match node.value {
            Value::Text(_) => "Text",
            Value::Number(_) => "eine Zahl",
            Value::Bool(_) => "ein Wahrheitswert",
            Value::List(_) => "eine Liste",
            Value::Map(_) => "Felder",
            Value::Empty => "nichts",
        };
        push(
            d,
            Diagnostic::error(
                node.line,
                Some(node.column),
                Some(&self.path(key)),
                format!("{expected} erwartet, gefunden {found}. Das Feld bleibt leer."),
            ),
        );
    }

    /// Text, a number or truth value as written; `None` if missing, empty or blank.
    pub(crate) fn text(&self, key: &str, d: &mut Vec<Diagnostic>) -> Option<String> {
        let node = self.map.get(key)?;
        let text = match &node.value {
            Value::Text(t) | Value::Number(t) => t.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Empty => return None,
            Value::List(_) | Value::Map(_) => {
                self.wrong(node, key, "Text", d);
                return None;
            }
        };
        (!text.trim().is_empty()).then_some(text)
    }

    /// A list of texts; a single text is a list with one element.
    pub(crate) fn list(&self, key: &str, d: &mut Vec<Diagnostic>) -> Vec<String> {
        let Some(node) = self.map.get(key) else {
            return Vec::new();
        };
        match &node.value {
            Value::Text(t) | Value::Number(t) => vec![t.clone()],
            Value::Bool(b) => vec![b.to_string()],
            Value::Empty => Vec::new(),
            Value::Map(_) => {
                self.wrong(node, key, "Eine Liste", d);
                Vec::new()
            }
            Value::List(items) => items
                .iter()
                .filter_map(|item| match &item.value {
                    Value::Text(t) | Value::Number(t) => Some(t.clone()),
                    Value::Bool(b) => Some(b.to_string()),
                    Value::Empty => None,
                    Value::List(_) | Value::Map(_) => {
                        self.wrong(item, key, "Text als Listeneintrag", d);
                        None
                    }
                })
                .collect(),
        }
    }

    /// `true` or `false`.
    pub(crate) fn boolean(&self, key: &str, d: &mut Vec<Diagnostic>) -> Option<bool> {
        let node = self.map.get(key)?;
        match node.value {
            Value::Bool(b) => Some(b),
            Value::Empty => None,
            _ => {
                self.wrong(node, key, "`true` oder `false`", d);
                None
            }
        }
    }

    /// A whole number not below zero, without sign.
    pub(crate) fn count(&self, key: &str, d: &mut Vec<Diagnostic>) -> Option<u64> {
        let node = self.map.get(key)?;
        let expected =
            "Eine ganze Zahl ab 0 ohne Punkt, Komma oder Vorzeichen erwartet, zum Beispiel `90000`";
        let found = match &node.value {
            Value::Number(t) => {
                if !t.starts_with('+')
                    && let Ok(n) = t.parse::<u64>()
                {
                    return Some(n);
                }
                format!("gefunden `{}`", shown(t))
            }
            Value::Text(t)
                if t.trim().bytes().all(|b| b.is_ascii_digit())
                    && t.trim().parse::<u64>().is_ok() =>
            {
                format!(
                    "gefunden Text in Anführungszeichen `{}`. Die Zahl ohne Anführungszeichen schreiben",
                    shown(t)
                )
            }
            Value::Text(t) => format!("gefunden `{}`", shown(t)),
            Value::Empty => return None,
            _ => {
                self.wrong(node, key, "Eine ganze Zahl ab 0", d);
                return None;
            }
        };
        push(
            d,
            Diagnostic::error(
                node.line,
                Some(node.column),
                Some(&self.path(key)),
                format!("{expected}; {found}. Das Feld bleibt leer."),
            ),
        );
        None
    }

    /// Whether `key` has a value, a reference with `*` included.
    pub(crate) fn is_filled(&self, key: &str) -> bool {
        self.map
            .get(key)
            .is_some_and(|node| node.alias || !matches!(node.value, Value::Empty))
    }

    /// Whether `key` has a value that [`Fields::text`] cannot take: a list, a table or a
    /// reference with `*`.
    pub(crate) fn is_no_text(&self, key: &str) -> bool {
        self.map
            .get(key)
            .is_some_and(|node| node.alias || matches!(node.value, Value::List(_) | Value::Map(_)))
    }

    /// The fields of a nested table.
    pub(crate) fn table(&self, key: &str, d: &mut Vec<Diagnostic>) -> Option<Fields<'a>> {
        let node = self.map.get(key)?;
        match &node.value {
            Value::Map(map) => Some(Fields {
                map,
                line: node.line,
                prefix: self.path(key),
            }),
            Value::Empty => None,
            _ => {
                self.wrong(node, key, "Felder der Form `name: wert`", d);
                None
            }
        }
    }

    /// The fields of every table in the list `key`, each with the path `key[i]` (0-based)
    /// and the line of its element. An element that is no table is an error and passed
    /// over; a single table is no list and an error too.
    pub(crate) fn tables(&self, key: &str, d: &mut Vec<Diagnostic>) -> Vec<Fields<'a>> {
        let Some(node) = self.map.get(key) else {
            return Vec::new();
        };
        let items = match &node.value {
            Value::List(items) => items,
            Value::Empty => return Vec::new(),
            _ => {
                self.wrong(node, key, "Eine Liste", d);
                return Vec::new();
            }
        };
        let mut tables = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let element = format!("{key}[{i}]");
            match &item.value {
                Value::Map(map) => tables.push(Fields {
                    map,
                    line: item.line,
                    prefix: self.path(&element),
                }),
                _ => self.wrong(item, &element, "Felder der Form `name: wert`", d),
            }
        }
        tables
    }

    /// Line and column of `key`, or the line of the table if it is not there.
    pub(crate) fn key_position(&self, key: &str) -> (usize, Option<usize>) {
        self.map
            .entries
            .iter()
            .find(|(k, _)| k.name == key)
            .map_or((self.line, None), |(k, _)| (k.line, Some(k.column)))
    }

    /// Whether `key` is missing, empty or blank; a value of the wrong kind is not absent.
    pub(crate) fn absent(&self, key: &str) -> bool {
        match self.map.get(key).map(|n| &n.value) {
            None | Some(Value::Empty) => true,
            Some(Value::Text(t)) => t.trim().is_empty(),
            Some(_) => false,
        }
    }

    /// A field with a fixed choice of `options`: `None` if missing, the option if the value
    /// is one, else a hint that ends in `fallback` and the value as written in `Err`.
    pub(crate) fn choice<T: Clone>(
        &self,
        key: &str,
        options: &[(&str, T)],
        fallback: &str,
        d: &mut Vec<Diagnostic>,
    ) -> Option<Result<T, String>> {
        let value = self.text(key, d)?;
        let value = value.trim();
        if let Some((_, v)) = options.iter().find(|(name, _)| *name == value) {
            return Some(Ok(v.clone()));
        }
        let names: Vec<String> = options
            .iter()
            .map(|(name, _)| format!("`{name}`"))
            .collect();
        let node = self.map.get(key);
        push(
            d,
            Diagnostic::hint(
                node.map_or(self.line, |n| n.line),
                node.map(|n| n.column),
                Some(&self.path(key)),
                format!(
                    "Unbekannter Wert `{}`, bekannt sind {}. {fallback}",
                    shown(value),
                    names.join(", ")
                ),
            ),
        );
        Some(Err(value.to_owned()))
    }

    /// The error for a missing mandatory field; nothing if the field is there with a value
    /// of the wrong kind, which has its own error.
    pub(crate) fn missing(&self, key: &str, d: &mut Vec<Diagnostic>) {
        if !self.absent(key) {
            return;
        }
        let (line, column) = self.key_position(key);
        push(
            d,
            Diagnostic::error(
                line,
                column,
                Some(&self.path(key)),
                "Pflichtfeld fehlt oder ist leer.",
            ),
        );
    }

    /// A hint for every key not in `known`.
    pub(crate) fn unknown(&self, known: &[&str], d: &mut Vec<Diagnostic>) {
        for (key, _) in &self.map.entries {
            if !known.contains(&key.name.as_str()) {
                push(
                    d,
                    Diagnostic::hint(
                        key.line,
                        Some(key.column),
                        Some(&self.path(&shown(&key.name))),
                        "Unbekanntes Feld, Writer wertet es nicht aus.",
                    ),
                );
            }
        }
    }
}

/// The front matter of a Markdown file and the number of lines before it. Blanks and tabs
/// behind the closing line change nothing.
pub(crate) fn front_matter(markdown: &str) -> Option<(String, usize)> {
    let markdown = &*writer_markdown::trim_closing_line(markdown);
    let front = writer_markdown::parse(front_part(markdown)?).front_matter?;
    let before = markdown
        .get(..front.content.bytes.start)
        .unwrap_or_default();
    Some((front.text, line_breaks(before)))
}

/// Like [`front_matter`], for a file whose text behind it is read by [`body`]: the front
/// matter ends where that text begins, so nothing of the text is taken for YAML.
pub(crate) fn fields_before_body(markdown: &str) -> Option<(String, usize)> {
    let (mut text, offset) = front_matter(markdown)?;
    if let Some((end, ..)) = closing_line(&text) {
        text.truncate(end);
    }
    Some((text, offset))
}

/// The text of a Markdown file behind its front matter and the number of its first line
/// in the file; without front matter the whole text.
pub(crate) fn body(markdown: &str) -> (&str, usize) {
    if front_matter(markdown).is_some() {
        let open = lines(markdown).next().map_or(0, str::len);
        let rest = &markdown[open..];
        if let Some((_, end, number)) = closing_line(rest) {
            // The opening line and the first of `rest` are the lines 1 and 2.
            return (&rest[end..], number + 3);
        }
    }
    (markdown, 1)
}

/// The bytes between the opening line of the front matter and its closing line, as
/// [`body`] finds them; `None` without front matter.
pub(crate) fn fields_span(markdown: &str) -> Option<std::ops::Range<usize>> {
    front_matter(markdown)?;
    let open = lines(markdown).next().map_or(0, str::len);
    let (start, ..) = closing_line(&markdown[open..])?;
    Some(open..open + start)
}

/// Start and end in bytes and the 0-based number of the first line `---` behind the
/// fields in `text`, where their YAML document ends. A `---` in front of the fields only
/// starts the document.
///
/// The Markdown parser may take the front matter further, to a rule in the text, if the
/// line break of that line differs.
fn closing_line(text: &str) -> Option<(usize, usize, usize)> {
    let mut at = 0;
    let mut fields = false;
    for (number, line) in lines(text).enumerate() {
        let start = at;
        at += line.len();
        if line.trim_end() == "---" {
            if fields {
                return Some((start, at, number));
            }
        } else {
            let content = line.trim_start();
            fields |= !content.is_empty() && !content.starts_with('#');
        }
    }
    None
}

/// `text` as a YAML scalar in double quotes with escapes, the way Writer writes every text
/// into a YAML file. Variation selectors and tag characters stay as
/// written only where they are part of an emoji, so that the emoji stays readable.
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    let mut before: Option<char> = None;
    let mut in_tags = false;
    for c in text.chars() {
        let emoji = emoji_part(c, before, in_tags);
        in_tags = emoji && EMOJI_TAGS.contains(&c) && c != CANCEL_TAG;
        before = Some(c);
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || (invisible(c) && !emoji) => {
                let code = u32::from(c);
                if code <= 0xFFFF {
                    out.push_str(&format!("\\u{code:04X}"));
                } else {
                    out.push_str(&format!("\\U{code:08X}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether `c` is part of an emoji: a variation selector behind a visible character
/// that is no ASCII letter, or a tag character behind the flag U+1F3F4 or inside its
/// sequence of tags (`in_tags`).
fn emoji_part(c: char, before: Option<char>, in_tags: bool) -> bool {
    if VARIATION_SELECTORS.contains(&c) {
        before.is_some_and(|b| {
            matches!(b, '#' | '*' | '0'..='9')
                || (!b.is_ascii() && !b.is_whitespace() && !invisible(b))
        })
    } else if EMOJI_TAGS.contains(&c) {
        in_tags || before == Some(TAG_BASE)
    } else {
        false
    }
}

/// Length of the line break at the start of `text`, as the Markdown parser knows it.
fn line_break(text: &str) -> Option<usize> {
    ["\n", "\r\n"]
        .into_iter()
        .find(|b| text.starts_with(b))
        .map(str::len)
}

/// `markdown` behind its byte order marks: the Markdown model and its parser each pass
/// over one.
fn without_bom(markdown: &str) -> &str {
    let once = |text: &'_ str| {
        text.strip_prefix('\u{feff}')
            .map_or(0, |_| '\u{feff}'.len_utf8())
    };
    let rest = &markdown[once(markdown)..];
    &rest[once(rest)..]
}

/// Why [`front_matter`] finds none in `markdown`. `None` if the closing line stands
/// directly behind the opening one and nothing follows: that front matter is only empty.
pub(crate) fn no_front_matter_reason(markdown: &str) -> Option<&'static str> {
    const NOT_CLOSED: &str = "Es fehlt die schließende Zeile `---`.";
    let only_cr = |line: &str| {
        line.strip_suffix('\r')
            .is_some_and(|content| content.trim_end_matches([' ', '\t']) == "---")
    };
    if let Some(open) = writer_markdown::fields_start(markdown) {
        let mut behind = lines(&markdown[open..]);
        // The parser takes the line directly behind the opening one for no closing line.
        if behind.next().is_some_and(|line| line.trim_end() == "---") {
            let nothing = behind.all(|line| line.trim().is_empty());
            return (!nothing).then_some(
                "Zwischen den ersten beiden Zeilen `---` steht kein Feld, und danach fehlt eine schließende Zeile.",
            );
        }
        return Some(if lines(&markdown[open..]).skip(1).any(only_cr) {
            "Die schließende Zeile `---` endet nur mit einem Wagenrücklauf (CR)."
        } else {
            NOT_CLOSED
        });
    }
    let first = lines(without_bom(markdown)).next().unwrap_or_default();
    let content = first.trim_end_matches(['\n', '\r']);
    Some(if only_cr(first) {
        "Die Zeile `---` am Anfang endet nur mit einem Wagenrücklauf (CR)."
    } else if content == "---" {
        NOT_CLOSED
    } else if content.trim_end() == "---" {
        "In der ersten Zeile steht hinter `---` noch Leerraum."
    } else {
        "Die Datei beginnt nicht mit einer Zeile `---`."
    })
}

/// The start of `markdown` up to the end of its front matter, found as the Markdown
/// parser finds it. The parser gets only this part, because its time grows with the
/// square of the length of a line full of links.
fn front_part(markdown: &str) -> Option<&str> {
    let open = writer_markdown::fields_start(markdown)?;
    let rest = markdown.get(open..)?;
    let close = ["\n---\r\n", "\n---\n", "\n---"]
        .into_iter()
        .find_map(|end| rest.find(end))?;
    let mut end = open + close + "\n---".len();
    // The break of the closing line is needed, one empty line behind it belongs to it.
    if end < markdown.len() {
        end += line_break(markdown.get(end..)?)?;
        end += markdown.get(end..).and_then(line_break).unwrap_or(0);
    }
    markdown.get(..end)
}

/// Line breaks of any kind (`\n`, `\r\n`, `\r`).
fn line_breaks(text: &str) -> usize {
    let bytes = text.as_bytes();
    bytes
        .iter()
        .enumerate()
        .filter(|&(i, &b)| b == b'\n' || (b == b'\r' && bytes.get(i + 1) != Some(&b'\n')))
        .count()
}

#[cfg(test)]
mod tests {
    use super::{
        Fields, MAX_YAML_BYTES, Map, UNREADABLE, Value, document, front_matter, load,
        no_front_matter_reason,
    };
    use crate::diagnostic::Severity;

    fn map(text: &str) -> Map {
        document(text, 0).expect("readable").0
    }

    #[test]
    fn scalars_get_their_kind() {
        let m = map(
            "a: x\nb: 9.5\nc: true\nd:\ne: \"12\"\nf: yes\ng: ~\nh: 2031-09-14\ni: ca. 3.750\n",
        );
        assert_eq!(m.get("a").map(|n| &n.value), Some(&Value::Text("x".into())));
        assert_eq!(
            m.get("b").map(|n| &n.value),
            Some(&Value::Number("9.5".into()))
        );
        assert_eq!(m.get("c").map(|n| &n.value), Some(&Value::Bool(true)));
        assert_eq!(m.get("d").map(|n| &n.value), Some(&Value::Empty));
        assert_eq!(
            m.get("e").map(|n| &n.value),
            Some(&Value::Text("12".into()))
        );
        assert_eq!(
            m.get("f").map(|n| &n.value),
            Some(&Value::Text("yes".into()))
        );
        assert_eq!(m.get("g").map(|n| &n.value), Some(&Value::Empty));
        assert_eq!(
            m.get("h").map(|n| &n.value),
            Some(&Value::Text("2031-09-14".into()))
        );
        assert_eq!(
            m.get("i").map(|n| &n.value),
            Some(&Value::Text("ca. 3.750".into()))
        );
    }

    #[test]
    fn positions_are_one_based_with_offset() {
        let (m, line, _) = document("a: 1\nliste:\n  - x\n", 1).expect("readable");
        assert_eq!(line, 2);
        let a = m.get("a").expect("a");
        assert_eq!((a.line, a.column), (2, 4));
        let Value::List(items) = &m.get("liste").expect("liste").value else {
            panic!("list expected");
        };
        assert_eq!((items[0].line, items[0].column), (4, 5));
        assert_eq!((m.entries[1].0.line, m.entries[1].0.column), (3, 1));
    }

    #[test]
    fn empty_text_is_an_empty_table() {
        let (m, line, d) = document("", 0).expect("readable");
        assert!(m.entries.is_empty());
        assert_eq!(line, 1);
        assert!(d.is_empty());
        assert!(
            document("# nur Kommentar\n", 0)
                .expect("readable")
                .0
                .entries
                .is_empty()
        );
    }

    #[test]
    fn unreadable_yaml_has_line_and_german_text() {
        let d = document("a: 1\nb: eins: zwei\n", 0).expect_err("unreadable");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].line, 2);
        assert!(d[0].message.starts_with(UNREADABLE), "{}", d[0].message);
        assert!(
            d[0].message.contains("Anführungszeichen"),
            "{}",
            d[0].message
        );
        assert_eq!(d[0].field.as_deref(), Some("b"));
        let d = document("t:\n  k: 1\n  b: eins: zwei\n", 1).expect_err("unreadable");
        assert_eq!((d[0].line, d[0].field.as_deref()), (4, Some("t.b")));

        let d = document("a: \"offen\n", 3).expect_err("unreadable");
        assert!(d[0].line >= 4, "{}", d[0]);
        assert!(
            d[0].message.contains("nicht geschlossen"),
            "{}",
            d[0].message
        );
    }

    #[test]
    fn top_level_must_be_a_table() {
        let d = document("- a\n- b\n", 0).expect_err("no table");
        assert_eq!(d[0].line, 1);
        assert!(d[0].message.contains("oberste Ebene"));
        assert!(document("nur Text\n", 0).is_err());
    }

    #[test]
    fn duplicate_key_keeps_the_first() {
        let (m, _, d) = document("a: 1\nb: 2\na: 3\n", 0).expect("readable");
        assert_eq!(
            m.get("a").map(|n| &n.value),
            Some(&Value::Number("1".into()))
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].line, 3);
        assert_eq!(d[0].field.as_deref(), Some("a"));
    }

    #[test]
    fn aliases_are_refused_and_nesting_is_limited() {
        let (m, _, d) = document("a: &x 1\nb: *x\n", 0).expect("readable");
        assert_eq!(m.get("b").map(|n| &n.value), Some(&Value::Empty));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].field.as_deref(), Some("b"));

        let deep = format!("a: {}{}\n", "[".repeat(100), "]".repeat(100));
        let d = load(&deep, 0).expect_err("too deep");
        assert!(d.message.starts_with(UNREADABLE));
    }

    #[test]
    fn second_document_is_a_hint() {
        let (m, _, d) = document("a: 1\n---\nb: 2\n", 0).expect("readable");
        assert!(m.get("b").is_none());
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Hint);
        assert_eq!(d[0].line, 2);
    }

    #[test]
    fn field_helpers() {
        let m = map(
            "t: 9.5\nl: [a, 2]\neins: x\nb: true\nbt: ja\nz: 12\nzn: -3\nzt: zwölf\nleer: \"  \"\nwrong: [x]\nnested: [[x], y]\ntab:\n  k: v\n",
        );
        let f = Fields::new(&m, 1);
        let mut d = Vec::new();
        assert_eq!(f.text("t", &mut d).as_deref(), Some("9.5"));
        assert_eq!(f.text("b", &mut d).as_deref(), Some("true"));
        assert_eq!(f.text("leer", &mut d), None);
        assert_eq!(f.text("fehlt", &mut d), None);
        assert_eq!(f.list("l", &mut d), vec!["a", "2"]);
        assert_eq!(f.list("eins", &mut d), vec!["x"]);
        assert_eq!(f.boolean("b", &mut d), Some(true));
        assert_eq!(f.count("z", &mut d), Some(12));
        let tab = f.table("tab", &mut d).expect("table");
        assert_eq!(tab.text("k", &mut d).as_deref(), Some("v"));
        assert_eq!(tab.path("k"), "tab.k");
        assert!(d.is_empty(), "{d:?}");

        assert_eq!(f.text("wrong", &mut d), None);
        assert_eq!(f.boolean("bt", &mut d), None);
        assert_eq!(f.count("zn", &mut d), None);
        assert_eq!(f.count("zt", &mut d), None);
        assert_eq!(f.list("nested", &mut d), vec!["y"]);
        assert!(f.table("t", &mut d).is_none());
        assert_eq!(d.len(), 6, "{d:?}");
        assert!(d.iter().all(|x| x.severity == Severity::Error));
        assert_eq!(d[0].field.as_deref(), Some("wrong"));
        assert_eq!(d[0].line, 10);
        assert!(
            d[0].message
                .starts_with("Text erwartet, gefunden eine Liste"),
            "{}",
            d[0].message
        );
    }

    #[test]
    fn list_of_tables() {
        let m = map("l:\n  - { a: 1 }\n  - x\n  - a: 2\n    b: 3\nt: { a: 1 }\nleer:\n");
        let f = Fields::new(&m, 1);
        let mut d = Vec::new();
        let tables = f.tables("l", &mut d);
        assert_eq!(tables.len(), 2);
        assert_eq!((tables[0].line, tables[0].prefix.as_str()), (2, "l[0]"));
        assert_eq!((tables[1].line, tables[1].path("b")), (4, "l[2].b".into()));
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!((d[0].line, d[0].field.as_deref()), (3, Some("l[1]")));
        assert!(f.tables("t", &mut d).is_empty());
        assert_eq!((d[1].line, d[1].field.as_deref()), (6, Some("t")));
        assert!(f.tables("leer", &mut d).is_empty());
        assert!(f.tables("fehlt", &mut d).is_empty());
        assert_eq!(d.len(), 2);
        let inner = tables[0].tables("x", &mut d);
        assert!(inner.is_empty());
    }

    #[test]
    fn missing_and_unknown() {
        let m = map("a: 1\nname: \"\"\n");
        let f = Fields::new(&m, 1);
        let mut d = Vec::new();
        f.missing("titel", &mut d);
        f.missing("name", &mut d);
        f.unknown(&["name"], &mut d);
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].line, d[0].column), (1, None));
        assert_eq!((d[1].line, d[1].field.as_deref()), (2, Some("name")));
        assert_eq!(
            (d[2].severity, d[2].field.as_deref()),
            (Severity::Hint, Some("a"))
        );
    }

    #[test]
    fn front_matter_with_lines_before() {
        assert_eq!(
            front_matter("---\na: 1\n---\n# T\n"),
            Some(("a: 1".into(), 1))
        );
        assert_eq!(
            front_matter("---\r\na: 1\r\n---\r\n"),
            Some(("a: 1".into(), 1))
        );
        assert_eq!(front_matter("# Ohne\n"), None);
    }

    #[test]
    fn front_matter_is_the_one_of_the_whole_document() {
        for text in [
            "",
            "---",
            "---\n",
            "---\n---",
            "---\n---\n",
            "---\n\n---\n",
            "---\na: 1\n---",
            "---\na: 1\n---\n",
            "---\na: 1\n---\n\n\nText\n",
            "---\na: 1\n---\nText\n---\n",
            "---\r\na: 1\r\n---\r\n\r\nText\r\n",
            "---\na: 1\n---\r\nText\n",
            "---\na: 1\n---\nText\n---\r\nMehr\n",
            "---\na: 1\n----\n---\nText\n",
            "---\na: 1\n----\nText\n",
            "---\na: 1\n--- x\nText\n",
            "---\na: 1\n---\rText\n",
            "---\ra: 1\r---\r",
            "--- \na: 1\n---\n",
            "----\na: 1\n---\n",
            "\n---\na: 1\n---\n",
            "\u{feff}---\na: 1\n---\nText\n",
            "\u{feff}\u{feff}---\na: 1\n---\n",
            "---\nä: ö\n---\nü\n",
        ] {
            let whole = writer_markdown::parse(text)
                .front_matter
                .map(|f| (f.text, super::line_breaks(&text[..f.content.bytes.start])));
            assert_eq!(front_matter(text), whole, "{text:?}");
        }
    }

    #[test]
    fn blanks_behind_the_closing_line_change_nothing() {
        for (exact, blanks) in [
            ("---\na: 1\n---\nText\n", "---\na: 1\n--- \nText\n"),
            ("---\na: 1\n---\n\nText\n", "---\na: 1\n---\t \t\n\nText\n"),
            (
                "---\r\na: 1\r\n---\r\nText\r\n",
                "---\r\na: 1\r\n---  \r\nText\r\n",
            ),
            ("---\na: 1\n---", "---\na: 1\n---  "),
            (
                "---\na: 1\n---\nText\n---\n",
                "---\na: 1\n--- \nText\n---\n",
            ),
            ("\u{feff}---\na: 1\n---\n", "\u{feff}---\na: 1\n--- \n"),
            ("---\n---\na: 1\n---\n", "---\n---\na: 1\n--- \n"),
            ("---\n\n---\n", "---\n\n--- \n"),
            ("---\n\n---\nText\n\n---\n", "---\n\n--- \nText\n\n---\n"),
            (
                "---\n# a: 1\n---\nText\n\n---\n",
                "---\n# a: 1\n--- \nText\n\n---\n",
            ),
        ] {
            assert!(front_matter(exact).is_some(), "{exact:?}");
            assert_eq!(front_matter(blanks), front_matter(exact), "{blanks:?}");
        }
        assert_eq!(front_matter("---\na: 1\n--- x\n"), None);
    }

    #[test]
    fn reason_for_missing_front_matter() {
        for (text, part) in [
            ("", "beginnt nicht"),
            ("Text\n", "beginnt nicht"),
            ("\n---\na: 1\n---\n", "beginnt nicht"),
            ("----\na: 1\n---\n", "beginnt nicht"),
            ("--- \na: 1\n---\n", "noch Leerraum"),
            ("---\ra: 1\r---\r", "(CR)"),
            ("---", "fehlt die schließende Zeile"),
            ("---\n", "fehlt die schließende Zeile"),
            ("---\na: 1\n", "fehlt die schließende Zeile"),
            ("---\na: 1\n--- x\n", "fehlt die schließende Zeile"),
            ("---\n---\na: 1\n", "steht kein Feld"),
            ("---\n---\nText.\n", "steht kein Feld"),
            ("---\n--- \nText.\n", "steht kein Feld"),
            (
                "---\na: 1\n---\rText\n",
                "schließende Zeile `---` endet nur",
            ),
            (
                "---\na: 1\n--- \rText\n",
                "schließende Zeile `---` endet nur",
            ),
            ("--- \t\ra: 1\r", "am Anfang endet nur"),
        ] {
            assert_eq!(front_matter(text), None, "{text:?}");
            let reason = no_front_matter_reason(text).expect("reason");
            assert!(reason.contains(part), "{text:?}: {reason}");
        }
        assert_eq!(no_front_matter_reason("---\n---\n"), None);
    }

    #[test]
    fn many_keys_and_long_values() {
        let text: String = (0..5_000).map(|i| format!("k{i}: 1\n")).collect();
        let (m, _, d) = document(&text, 0).expect("readable");
        assert_eq!(m.entries.len(), 5_000);
        assert!(d.is_empty());
        assert_eq!(super::shown(" kurz "), "kurz");
        assert_eq!(
            super::shown(&"ä".repeat(50)),
            format!("{}…", "ä".repeat(40))
        );
    }

    #[test]
    fn syntax_error_names_no_field_on_another_line() {
        let d = document("titel: x\n\tsprache: de\n", 0).expect_err("unreadable");
        assert_eq!(d[0].field, None, "{}", d[0]);
        assert_eq!((d[0].line, d[0].column), (2, Some(1)), "{}", d[0]);
        assert!(d[0].message.contains("Tabulator"), "{}", d[0].message);
        let d = document("a:\n  b: 1\n\tc: 2\n", 2).expect_err("unreadable");
        assert_eq!((d[0].line, d[0].column), (5, Some(1)), "{}", d[0]);
    }

    #[test]
    fn byte_order_mark_is_skipped() {
        let (m, line, d) = document("\u{feff}titel: x\n", 0).expect("readable");
        assert!(m.get("titel").is_some());
        assert_eq!(line, 1);
        assert!(d.is_empty());
    }

    #[test]
    fn directives_are_refused() {
        let d =
            document("%TAG !h! tag:beispiel,2000:\n---\na: !h!x 1\n", 3).expect_err("directive");
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].line, d[0].column), (4, Some(1)));
        assert!(d[0].message.starts_with(UNREADABLE));
        assert!(d[0].message.contains('%'));
        let d = document("a: 1\n%YAML 1.2\n", 0).expect_err("directive");
        assert_eq!(d[0].line, 2);
    }

    #[test]
    fn long_keys_and_many_messages_stay_bounded() {
        let key = "k".repeat(1000);
        let mut text = format!("{key}:\n");
        for _ in 0..5000 {
            text.push_str("  a: 1\n");
        }
        let (_, _, d) = document(&text, 0).expect("readable");
        assert_eq!(d.len(), 101);
        assert!(
            d.iter()
                .all(|x| x.field.as_ref().is_none_or(|f| f.chars().count() < 100))
        );
        // The keys that stand twice are errors, so the last message is one too.
        assert_eq!(d[100].severity, Severity::Error);
        assert_eq!(d[100].message, crate::diagnostic::OMITTED_ERRORS);
        assert_eq!(super::shown("a\nb\u{1b}c"), "a b c");
        assert_eq!(super::shown("a\u{2028}b\u{202e}c\u{200b}d"), "a b c d");
    }

    #[test]
    fn yaml_above_the_limit_is_refused() {
        let filled = |length: usize| format!("a: 1\n#{}", "x".repeat(length - 6));
        assert!(document(&filled(MAX_YAML_BYTES), 0).is_ok());
        // A byte order mark does not count.
        assert!(document(&format!("\u{feff}{}", filled(MAX_YAML_BYTES)), 0).is_ok());
        let d = document(&filled(MAX_YAML_BYTES + 1), 2).expect_err("too long");
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].line, d[0].column, d[0].field.as_deref()),
            (3, None, None)
        );
        assert_eq!(d[0].severity, Severity::Error);
        assert!(d[0].message.starts_with(UNREADABLE), "{}", d[0].message);
        assert!(d[0].message.contains("64 KB"), "{}", d[0].message);

        let long = filled(MAX_YAML_BYTES + 1);
        assert!(crate::read_series(&long).value.is_none());
        assert!(crate::read_book(&long).value.is_none());
        let markdown = format!("---\n{long}\n---\nText.\n");
        let chapter = crate::read_chapter(&markdown);
        assert_eq!(chapter.value, Some(crate::Chapter::default()));
        assert_eq!(
            (chapter.diagnostics.len(), chapter.diagnostics[0].line),
            (1, 2)
        );
        assert!(
            crate::read_entry(crate::EntryKind::Place, "x", &markdown)
                .value
                .is_none()
        );
    }

    #[test]
    fn nested_tables_are_limited() {
        let deep: String = (0..70).map(|i| format!("{}a:\n", "  ".repeat(i))).collect();
        let d = load(&deep, 0).expect_err("too deep");
        assert!(d.message.starts_with(UNREADABLE), "{}", d.message);
        assert!(d.message.contains("zu tief"), "{}", d.message);
        assert_eq!(d.line, 66);
        assert!(d.field.as_deref().is_some_and(|f| f.starts_with("a.a.")));
        let ok: String = (0..60).map(|i| format!("{}a:\n", "  ".repeat(i))).collect();
        assert!(load(&ok, 0).is_ok());
    }

    #[test]
    fn key_that_is_not_text_is_passed_over() {
        let (m, _, d) = document("? [a, b]\n: x\nc: 1\n", 4).expect("readable");
        assert_eq!(m.entries.len(), 1);
        assert!(m.get("c").is_some());
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].severity, d[0].line, d[0].field.as_deref()),
            (Severity::Error, 5, None)
        );
        assert!(d[0].message.starts_with("Ein Feldname muss Text sein"));
    }

    #[test]
    fn directives_after_a_lone_carriage_return_are_refused() {
        for (text, line) in [
            ("a: 1\r%YAML 1.2\r", 2),
            ("a: 1\r\n%YAML 1.2\r\n", 2),
            ("a: 1\rb: 2\r\n%TAG !h! tag:x,2000:\n", 3),
        ] {
            let d = document(text, 1).expect_err(text);
            assert_eq!(d.len(), 1, "{text:?}");
            assert_eq!((d[0].line, d[0].column), (line + 1, Some(1)), "{text:?}");
            assert!(d[0].message.contains('%'), "{}", d[0].message);
        }
        // A `%` inside a line is no directive.
        assert!(document("a: 1\rb: x%y\r", 0).is_ok());
    }

    #[test]
    fn a_tab_behind_the_colon_is_explained() {
        for (text, line, column) in [
            ("a:\tb\n", 3, 3),
            ("x: 1\ny:\n  b:\t1\n", 5, 5),
            ("größe:\t1\n", 3, 7),
            ("a:\t\tb\n", 3, 4),
            ("a: {b:\tc}\n", 3, 7),
        ] {
            let d = document(text, 2).expect_err(text);
            assert_eq!(d.len(), 1, "{text:?}");
            assert_eq!((d[0].line, d[0].column), (line, Some(column)), "{text:?}");
            assert_eq!(d[0].field, None);
            assert!(d[0].message.starts_with(UNREADABLE), "{}", d[0].message);
            assert!(
                d[0].message.contains("Tabulator nach dem Doppelpunkt"),
                "{}",
                d[0].message
            );
        }
        // A tab behind a dash is no tab behind a colon.
        let d = document("-\t- x\n", 0).expect_err("dash");
        assert!(!d[0].message.contains("Doppelpunkt"), "{}", d[0].message);
    }

    #[test]
    fn every_invisible_range_is_covered_to_its_edges() {
        let ranges = [
            ('\u{0}', '\u{1f}'),
            ('\u{7f}', '\u{9f}'),
            ('\u{ad}', '\u{ad}'),
            ('\u{34f}', '\u{34f}'),
            ('\u{61c}', '\u{61c}'),
            ('\u{115f}', '\u{1160}'),
            ('\u{17b4}', '\u{17b5}'),
            ('\u{180b}', '\u{180f}'),
            ('\u{200b}', '\u{200f}'),
            ('\u{2028}', '\u{202e}'),
            ('\u{2060}', '\u{206f}'),
            ('\u{3164}', '\u{3164}'),
            ('\u{fe00}', '\u{fe0f}'),
            ('\u{feff}', '\u{feff}'),
            ('\u{ffa0}', '\u{ffa0}'),
            ('\u{fff0}', '\u{fffb}'),
            ('\u{1bca0}', '\u{1bca3}'),
            ('\u{1d173}', '\u{1d17a}'),
            ('\u{e0000}', '\u{e0fff}'),
        ];
        for (first, last) in ranges {
            for c in (first..=last).filter(|c| *c == first || *c == last) {
                assert!(super::invisible(c), "U+{:04X}", c as u32);
            }
            if let Some(before) = (first as u32).checked_sub(1).and_then(char::from_u32) {
                let inside = ranges.iter().any(|(a, b)| (*a..=*b).contains(&before));
                assert_eq!(super::invisible(before), inside, "U+{:04X}", before as u32);
            }
            if let Some(after) = char::from_u32(last as u32 + 1) {
                let inside = ranges.iter().any(|(a, b)| (*a..=*b).contains(&after));
                assert_eq!(super::invisible(after), inside, "U+{:04X}", after as u32);
            }
        }
        for c in [
            'a',
            'ß',
            ' ',
            '\u{a0}',
            '\u{2010}',
            '\u{3165}',
            '\u{fffc}',
            '\u{e1000}',
        ] {
            assert!(!super::invisible(c), "U+{:04X}", c as u32);
        }
        for range in [super::VARIATION_SELECTORS, super::EMOJI_TAGS] {
            assert!(range.clone().all(super::invisible));
        }
        assert_eq!(
            super::shown("a\u{206a}b\u{fff9}c\u{3164}d\u{e0041}e"),
            "a b c d e"
        );
    }

    #[test]
    fn quoted_values_keep_emoji_and_escape_hidden_characters() {
        assert_eq!(
            super::quoted("Herz \u{2764}\u{fe0f}: X"),
            "\"Herz \u{2764}\u{fe0f}: X\""
        );
        let flag = "\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}";
        assert_eq!(super::quoted(flag), format!("\"{flag}\""));
        assert_eq!(super::quoted("1\u{fe0f}\u{20e3}"), "\"1\u{fe0f}\u{20e3}\"");
        assert_eq!(
            super::quoted("a\u{202e}b\u{3164}c\u{e0001}"),
            "\"a\\u202Eb\\u3164c\\U000E0001\""
        );
        // Without an emoji before them they are hidden text and escaped.
        assert_eq!(
            super::quoted("a\u{fe0f} \u{fe0f}\u{e0067}x\u{e0062}"),
            "\"a\\uFE0F \\uFE0F\\U000E0067x\\U000E0062\""
        );
        // Behind the end of a flag, tags are escaped again.
        assert_eq!(
            super::quoted(&format!("{flag}\u{e0067}")),
            format!("\"{flag}\\U000E0067\"")
        );
    }
}
