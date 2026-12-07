//! An entry of the almanac: its front matter and the text under it.
//!
//! Every entry has a name; the other fields are optional. Unknown fields are passed over
//! without a message. Dates stay text until the calendar reads them. [`crate::form`]
//! says which fields and sections a kind has.

use std::ops::Range;

use crate::diagnostic::{Diagnostic, Read, push};
use crate::form::Need;
use crate::yaml::{self, Fields, lines};

/// The eight kinds of entries, each with its folder under `almanach/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Figure,
    Place,
    Item,
    Group,
    Term,
    Event,
    Rule,
    Thread,
}

impl EntryKind {
    pub const ALL: [EntryKind; 8] = [
        EntryKind::Figure,
        EntryKind::Place,
        EntryKind::Item,
        EntryKind::Group,
        EntryKind::Term,
        EntryKind::Event,
        EntryKind::Rule,
        EntryKind::Thread,
    ];

    /// Folder of the kind under `almanach/`.
    #[must_use]
    pub fn folder(self) -> &'static str {
        match self {
            EntryKind::Figure => "figuren",
            EntryKind::Place => "orte",
            EntryKind::Item => "gegenstaende",
            EntryKind::Group => "gruppen",
            EntryKind::Term => "lexikon",
            EntryKind::Event => "ereignisse",
            EntryKind::Rule => "regeln",
            EntryKind::Thread => "straenge",
        }
    }

    /// The kind whose folder is `folder`.
    #[must_use]
    pub fn from_folder(folder: &str) -> Option<EntryKind> {
        Self::ALL.into_iter().find(|k| k.folder() == folder)
    }

    /// Value of the field `typ` for the kind.
    #[must_use]
    pub fn type_name(self) -> &'static str {
        match self {
            EntryKind::Figure => "figur",
            EntryKind::Place => "ort",
            EntryKind::Item => "gegenstand",
            EntryKind::Group => "gruppe",
            EntryKind::Term => "begriff",
            EntryKind::Event => "ereignis",
            EntryKind::Rule => "regel",
            EntryKind::Thread => "strang",
        }
    }
}

/// An entry of the almanac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// From the folder, never from `typ`.
    pub kind: EntryKind,
    /// File name without extension, unique within the kind.
    pub id: String,
    /// `name`, mandatory.
    pub name: String,
    /// `aliase`.
    pub aliases: Vec<String>,
    /// `stand`.
    pub stage: Option<EntryStage>,
    /// `quelle`: where the entry is told or mentioned.
    pub sources: Vec<String>,
    /// `kategorie`.
    pub category: Option<String>,
    /// `modul`: theme module the entry belongs to.
    pub module: Option<String>,
    /// `typ_pruefen`: the kind still has to be checked, for example after an import.
    pub check_kind: bool,
    pub details: EntryDetails,
    /// The text under the front matter without the sections in `sections`, without blank
    /// lines at its edges.
    pub prose: String,
    /// The sections the form of the kind knows, in the order of the file.
    pub sections: Vec<EntrySection>,
}

/// A section `## Name` of the text that the form of the kind knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySection {
    /// Name of the section as the form spells it.
    pub title: &'static str,
    /// 1-based line of the heading in the whole file.
    pub line: usize,
    /// The text below the heading up to the next heading `#` or `##`, without blank
    /// lines at its edges.
    pub text: String,
    /// 1-based line in the whole file of the first line of `text`; for an empty `text`
    /// the line below the heading.
    pub text_line: usize,
}

/// How far an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryStage {
    /// `entwurf`
    Draft,
    /// `importiert`
    Imported,
    /// `fertig`
    Done,
}

/// Values of the field `stand`.
pub(crate) const STAGE_NAMES: [&str; 3] = ["entwurf", "importiert", "fertig"];

const STAGES: &[(&str, EntryStage)] = &[
    (STAGE_NAMES[0], EntryStage::Draft),
    (STAGE_NAMES[1], EntryStage::Imported),
    (STAGE_NAMES[2], EntryStage::Done),
];

/// The fields of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryDetails {
    Figure(Figure),
    Place(Place),
    Item(Item),
    Group(Group),
    Term,
    Event(Event),
    Rule(Rule),
    Thread,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Figure {
    /// `rolle`
    pub role: Option<String>,
    /// `art`, recommended.
    pub species: Option<String>,
    /// `beruf`, recommended.
    pub occupation: Option<String>,
    /// `wohnort`
    pub residence: Option<String>,
    /// `herkunft`
    pub origin: Option<String>,
    /// `geburtsname`
    pub birth_name: Option<String>,
    /// `geburt`, recommended; a date in the calendar of the series.
    pub birth: Option<String>,
    /// `tod`
    pub death: Option<String>,
    /// `alter_angabe`: an age as told, if there is no date of birth.
    pub age_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Place {
    /// `art`
    pub kind: Option<String>,
    /// `liegt_in`: the place this one lies in.
    pub within: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Item {
    /// `art`
    pub kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Group {
    /// `sitz`
    pub seat: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Event {
    /// `datum`
    pub date: Option<String>,
    /// `ende`
    pub end: Option<String>,
    /// `ort`
    pub place: Option<String>,
    /// `beteiligte`
    pub participants: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rule {
    /// `gilt_ab`
    pub valid_from: Option<String>,
}

/// Reads an entry of `kind` with the file name `id` (without extension): the front matter
/// and the text under it.
#[must_use]
pub fn read_entry(kind: EntryKind, id: &str, markdown: &str) -> Read<Entry> {
    let front = yaml::fields_before_body(markdown);
    if front.is_none()
        && let Some(reason) = yaml::no_front_matter_reason(markdown)
    {
        // The missing `name` would only be what follows from this.
        let message = format!("Writer erkennt kein Front Matter. {reason}");
        return Read {
            value: None,
            diagnostics: vec![Diagnostic::error(1, None, None, message)],
        };
    }
    let (text, offset) = front.unwrap_or_default();
    let (map, line, mut d) = match yaml::document(&text, offset) {
        Ok(doc) => doc,
        Err(diagnostics) => {
            return Read {
                value: None,
                diagnostics,
            };
        }
    };
    let f = Fields::new(&map, line);
    let name = f.text("name", &mut d).map(|n| n.trim().to_owned());
    if name.is_none() {
        f.missing("name", &mut d);
    }
    if let Some(typ) = f.text("typ", &mut d)
        && typ.trim() != kind.type_name()
        && let Some(node) = map.get("typ")
    {
        push(
            &mut d,
            Diagnostic::error(
                node.line,
                Some(node.column),
                Some("typ"),
                format!(
                    "Der Typ `{}` passt nicht zum Ordner `{}`, es gilt der Ordner (`{}`).",
                    yaml::shown(&typ),
                    kind.folder(),
                    kind.type_name()
                ),
            ),
        );
    }
    let aliases = f.list("aliase", &mut d);
    let stage = f
        .choice("stand", STAGES, "Das Feld bleibt leer.", &mut d)
        .and_then(Result::ok);
    let sources = f.list("quelle", &mut d);
    let category = f.text("kategorie", &mut d);
    let module = f.text("modul", &mut d);
    let check_kind = f.boolean("typ_pruefen", &mut d).unwrap_or(false);
    let details = details(kind, &f, &mut d);
    gaps(kind, &f, &mut d);
    let (body, first_line) = yaml::body(markdown);
    let (prose, sections) = split_text(body, first_line, kind.form().sections, &mut d);
    Read {
        value: name.map(|name| Entry {
            kind,
            id: id.to_owned(),
            name,
            aliases,
            stage,
            sources,
            category,
            module,
            check_kind,
            details,
            prose,
            sections,
        }),
        diagnostics: d,
    }
}

/// A hint for every recommended field of the form that is missing.
fn gaps(kind: EntryKind, f: &Fields<'_>, d: &mut Vec<Diagnostic>) {
    let recommended = kind.form().fields.iter();
    for field in recommended.filter(|field| field.need == Need::Recommended) {
        if f.absent(field.key) {
            let (line, column) = f.key_position(field.key);
            push(
                d,
                Diagnostic::hint(
                    line,
                    column,
                    Some(field.key),
                    "Lücke: empfohlenes Feld fehlt.",
                ),
            );
        }
    }
}

fn details(kind: EntryKind, f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> EntryDetails {
    match kind {
        EntryKind::Figure => EntryDetails::Figure(Figure {
            role: f.text("rolle", d),
            species: f.text("art", d),
            occupation: f.text("beruf", d),
            residence: f.text("wohnort", d),
            origin: f.text("herkunft", d),
            birth_name: f.text("geburtsname", d),
            birth: f.text("geburt", d),
            death: f.text("tod", d),
            age_note: f.text("alter_angabe", d),
        }),
        EntryKind::Place => EntryDetails::Place(Place {
            kind: f.text("art", d),
            within: f.text("liegt_in", d),
        }),
        EntryKind::Item => EntryDetails::Item(Item {
            kind: f.text("art", d),
        }),
        EntryKind::Group => EntryDetails::Group(Group {
            seat: f.text("sitz", d),
        }),
        EntryKind::Term => EntryDetails::Term,
        EntryKind::Event => EntryDetails::Event(Event {
            date: f.text("datum", d),
            end: f.text("ende", d),
            place: f.text("ort", d),
            participants: f.list("beteiligte", d),
        }),
        EntryKind::Rule => EntryDetails::Rule(Rule {
            valid_from: f.text("gilt_ab", d),
        }),
        EntryKind::Thread => EntryDetails::Thread,
    }
}

/// Splits the text under the front matter, which starts in line `first_line` of the file,
/// into the prose and the sections named in `known`. A section reaches up to the next
/// heading `#` or `##`; headings in code fences and in comments `<!-- -->` do not count. A
/// known section that comes again stays in the prose and gets a hint.
fn split_text(
    body: &str,
    first_line: usize,
    known: &'static [&'static str],
    d: &mut Vec<Diagnostic>,
) -> (String, Vec<EntrySection>) {
    let (prose, sections, _) = split_text_with_spans(body, first_line, known, d);
    (prose, sections)
}

/// Like [`split_text`], with the span of every section in `body`: from the start of its
/// heading to the start of the next heading `#` or `##`, or to the end of `body`.
pub(crate) fn split_text_with_spans(
    body: &str,
    first_line: usize,
    known: &'static [&'static str],
    d: &mut Vec<Diagnostic>,
) -> (String, Vec<EntrySection>, Vec<Range<usize>>) {
    let mut prose = String::new();
    let mut sections: Vec<EntrySection> = Vec::new();
    let mut spans: Vec<Range<usize>> = Vec::new();
    // Whether the lines belong to the last section.
    let mut in_section = false;
    let mut hidden = Hidden::default();
    let mut at = 0;
    for (number, line) in (first_line..).zip(lines(body)) {
        let start = at;
        at += line.len();
        let content = line.trim_end_matches(['\r', '\n']);
        if !hidden.holds(content)
            && let Some((level, title)) = heading(content)
        {
            if in_section && let Some(span) = spans.last_mut() {
                span.end = start;
            }
            in_section = false;
            let name = known
                .iter()
                .find(|name| level == 2 && name.eq_ignore_ascii_case(title));
            if let Some(&name) = name {
                if sections.iter().any(|s| s.title == name) {
                    push(
                        d,
                        Diagnostic::hint(
                            number,
                            None,
                            None,
                            format!(
                                "Der Abschnitt `{name}` steht doppelt, der zweite bleibt im Freitext."
                            ),
                        ),
                    );
                } else {
                    sections.push(EntrySection {
                        title: name,
                        line: number,
                        text: String::new(),
                        text_line: number + 1,
                    });
                    spans.push(start..body.len());
                    in_section = true;
                    continue;
                }
            }
        }
        match sections.last_mut() {
            Some(section) if in_section => section.text.push_str(line),
            _ => prose.push_str(line),
        }
    }
    for section in &mut sections {
        let text = without_blank_edges(&section.text);
        if !text.is_empty() {
            section.text_line += lines(&section.text)
                .take_while(|line| line.trim().is_empty())
                .count();
        }
        section.text = text.to_owned();
    }
    (without_blank_edges(&prose).to_owned(), sections, spans)
}

/// `text` from its first to its last line that is not blank, without the line break behind
/// the last one.
pub(crate) fn without_blank_edges(text: &str) -> &str {
    let mut start = None;
    let mut end = 0;
    let mut at = 0;
    for line in lines(text) {
        if !line.trim().is_empty() {
            start.get_or_insert(at);
            end = at + line.trim_end_matches(['\r', '\n']).len();
        }
        at += line.len();
    }
    start.map_or("", |start| &text[start..end])
}

/// `line` without its indentation, if that is at most three blanks.
fn indented(line: &str) -> Option<&str> {
    let text = line.trim_start_matches(' ');
    (line.len() - text.len() <= 3).then_some(text)
}

/// Level (1 or 2) and text of a heading written with `#`, without a closing run of `#`.
fn heading(line: &str) -> Option<(usize, &str)> {
    let text = indented(line)?;
    let rest = text.trim_start_matches('#');
    let level = text.len() - rest.len();
    if !(1..=2).contains(&level) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let title = rest.trim();
    // A closing run counts only behind a blank, `C#` keeps its sign.
    let open = title.trim_end_matches('#');
    let title = if open.is_empty() || open.ends_with([' ', '\t']) {
        open.trim_end()
    } else {
        title
    };
    Some((level, title))
}

/// The code fences and comments `<!-- -->` of a text, followed line by line. The same rule
/// decides which headings of an entry count and which lines of its history.
#[derive(Default)]
pub(crate) struct Hidden {
    code: Code,
    comment: Comment,
}

impl Hidden {
    /// Whether `line`, the next one of the text without its line break, opens a code fence
    /// or comment or lies in one.
    pub(crate) fn holds(&mut self, line: &str) -> bool {
        // Code fences do not open inside a comment, nor comments inside a fence.
        let code_line = !self.comment.open && self.code.holds(line);
        if !code_line && self.comment.holds(line) {
            // Behind a comment no paragraph goes on.
            self.code.ended = true;
            return true;
        }
        code_line
    }
}

/// The code fences of a text, followed line by line, with the list items they lie in.
#[derive(Default)]
struct Code {
    fence: Option<Fence>,
    /// Columns at which the text of the open list items begins, the innermost last.
    items: Vec<usize>,
    /// Whether the line before ended a block, as a blank line or a closing fence do.
    ended: bool,
}

#[derive(Clone, Copy)]
struct Fence {
    /// Mark and length.
    run: (char, usize),
    /// Column of the list item the fence lies in, 0 outside a list. A line with less
    /// indentation ends the item and the fence with it.
    column: usize,
}

impl Code {
    /// Whether `line`, the next one of the text, opens a code fence or lies in one.
    fn holds(&mut self, line: &str) -> bool {
        let text = line.trim_start_matches([' ', '\t']);
        let indent = column_behind(0, &line[..line.len() - text.len()]);
        let blank = text.trim().is_empty();
        let mut ended = std::mem::replace(&mut self.ended, blank);
        if let Some(fence) = self.fence {
            if blank || indent >= fence.column {
                if indent <= fence.column + 3 && closes_fence(text, fence.run) {
                    self.fence = None;
                    self.ended = true;
                }
                return true;
            }
            self.fence = None;
            ended = true;
        }
        if blank {
            return false;
        }
        let rule = is_rule(text);
        // A line of a paragraph continues the item, however far it is indented.
        let goes_on =
            !ended && !rule && opens_fence(text).is_none() && !text.starts_with(['#', '>']);
        let marked = !rule && list_item(text).is_some();
        if marked || !goes_on {
            while self.items.last().is_some_and(|&column| indent < column) {
                self.items.pop();
            }
        }
        let mut column = self.items.last().copied().unwrap_or(0);
        // Further in, the line is code of its own and opens nothing.
        if indent > column + 3 {
            return false;
        }
        let (mut text, mut at) = (text, indent);
        while !rule && let Some(behind) = list_item(text) {
            at = column_behind(at, &text[..text.len() - behind.len()]);
            column = at;
            self.items.push(column);
            text = behind;
        }
        self.fence = opens_fence(text).map(|run| Fence { run, column });
        self.fence.is_some()
    }
}

/// The comments `<!-- -->` of a text, followed line by line. A comment opens with a line
/// that begins with `<!--` behind at most three blanks and reaches to the line with `-->`,
/// or to the end of the text if there is none.
#[derive(Default)]
struct Comment {
    open: bool,
}

impl Comment {
    /// Whether `line`, the next one of the text outside code fences, opens a comment or
    /// lies in one.
    fn holds(&mut self, line: &str) -> bool {
        if self.open {
            self.open = !line.contains("-->");
            return true;
        }
        let Some(rest) = indented(line).and_then(|text| text.strip_prefix("<!--")) else {
            return false;
        };
        // `<!-->` and `<!--->` are comments of their own.
        self.open = !(rest.starts_with('>') || rest.starts_with("->") || rest.contains("-->"));
        true
    }
}

/// The column behind `text` that begins at `column`; a tab reaches to the next fourth.
fn column_behind(column: usize, text: &str) -> usize {
    text.chars().fold(column, |at, c| match c {
        '\t' => at / 4 * 4 + 4,
        _ => at + 1,
    })
}

/// The text behind the marker of a list item (`-`, `*`, `+`, `1.`, `1)`) that `text`
/// begins with.
fn list_item(text: &str) -> Option<&str> {
    let number = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let behind = if number.len() < text.len() {
        number.strip_prefix(['.', ')'])
    } else {
        text.strip_prefix(['-', '*', '+'])
    };
    let behind = behind.filter(|b| b.starts_with([' ', '\t']))?;
    Some(behind.trim_start_matches([' ', '\t']))
}

/// Whether `text` is a rule like `---` or `* * *`.
fn is_rule(text: &str) -> bool {
    let mut marks = text.chars().filter(|c| !c.is_whitespace());
    marks.next().is_some_and(|first| {
        matches!(first, '-' | '*' | '_')
            && marks.try_fold(1, |count, c| (c == first).then_some(count + 1)) >= Some(3)
    })
}

/// Mark and length of the code fence that `line` opens.
fn opens_fence(line: &str) -> Option<(char, usize)> {
    let text = indented(line)?;
    let mark = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = text.trim_start_matches(mark);
    let length = text.len() - rest.len();
    // Behind backticks, another one makes it inline code.
    (length >= 3 && !(mark == '`' && rest.contains('`'))).then_some((mark, length))
}

/// Whether `line` closes the code fence of `length` times `mark`.
fn closes_fence(line: &str, (mark, length): (char, usize)) -> bool {
    indented(line).is_some_and(|text| {
        let rest = text.trim_start_matches(mark);
        text.len() - rest.len() >= length && rest.trim().is_empty()
    })
}

#[cfg(test)]
mod tests {
    use super::{
        EntryDetails, EntryKind, EntryStage, Event, Figure, Group, Item, Place, Rule, read_entry,
    };
    use crate::diagnostic::{Diagnostic, Severity};
    use crate::yaml::{MAX_YAML_BYTES, UNREADABLE};

    #[test]
    fn folders_round_trip() {
        let folders: Vec<_> = EntryKind::ALL.iter().map(|k| k.folder()).collect();
        assert_eq!(
            folders,
            vec![
                "figuren",
                "orte",
                "gegenstaende",
                "gruppen",
                "lexikon",
                "ereignisse",
                "regeln",
                "straenge"
            ]
        );
        for kind in EntryKind::ALL {
            assert_eq!(EntryKind::from_folder(kind.folder()), Some(kind));
        }
        assert_eq!(EntryKind::from_folder("zeit"), None);
    }

    #[test]
    fn common_fields() {
        let read = read_entry(
            EntryKind::Term,
            "gezeitenglocke",
            "---\nname: Gezeitenglocke\naliase: [Tidenruf, TG]\nstand: importiert\nquelle: [\"Heft 9, Abschnitt 14\"]\nkategorie: Mole\nmodul: Schifffahrt\ntyp_pruefen: true\ntyp: begriff\neigenes_feld: x\n---\nText.\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let e = read.value.expect("entry");
        assert_eq!(e.kind, EntryKind::Term);
        assert_eq!(e.id, "gezeitenglocke");
        assert_eq!(e.name, "Gezeitenglocke");
        assert_eq!(e.aliases, vec!["Tidenruf", "TG"]);
        assert_eq!(e.stage, Some(EntryStage::Imported));
        assert_eq!(e.sources, vec!["Heft 9, Abschnitt 14"]);
        assert_eq!(e.category.as_deref(), Some("Mole"));
        assert_eq!(e.module.as_deref(), Some("Schifffahrt"));
        assert!(e.check_kind);
        assert_eq!(e.details, EntryDetails::Term);
    }

    #[test]
    fn wrong_list_entries_are_limited() {
        let wrong = vec!["[x]"; 300].join(", ");
        let read = read_entry(
            EntryKind::Figure,
            "f",
            &format!("---\nname: N\naliase: [{wrong}]\n---\n"),
        );
        assert!(read.value.is_some());
        assert_eq!(read.diagnostics.len(), crate::diagnostic::MAX_MESSAGES + 1);
        assert!(
            read.diagnostics[..100]
                .iter()
                .all(|d| d.field.as_deref() == Some("aliase"))
        );
        let last = &read.diagnostics[100];
        assert_eq!(last.severity, Severity::Error);
        assert_eq!(last.message, crate::diagnostic::OMITTED_ERRORS);
        assert!(read.has_errors());
    }

    #[test]
    fn defaults_and_single_alias() {
        let read = read_entry(
            EntryKind::Thread,
            "s",
            "---\nname: Die Driftlinie\naliase: Driftlinie\n---\n",
        );
        assert!(read.diagnostics.is_empty());
        let e = read.value.expect("entry");
        assert_eq!(e.aliases, vec!["Driftlinie"]);
        assert_eq!(e.stage, None);
        assert!(e.sources.is_empty());
        assert!(!e.check_kind);
        assert_eq!(e.details, EntryDetails::Thread);
        for (text, stage) in [
            ("entwurf", EntryStage::Draft),
            ("importiert", EntryStage::Imported),
            ("fertig", EntryStage::Done),
        ] {
            let e = read_entry(
                EntryKind::Thread,
                "s",
                &format!("---\nname: N\nstand: {text}\n---\n"),
            );
            assert_eq!(e.value.expect("entry").stage, Some(stage));
        }
    }

    #[test]
    fn wrong_kind_is_no_gap() {
        let read = read_entry(
            EntryKind::Figure,
            "x",
            "---\nname: N\nart: [a]\nberuf: \"\"\ngeburt: 1\n---\n",
        );
        let found: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone()))
            .collect();
        assert_eq!(
            found,
            vec![
                (Severity::Error, 3, Some("art".into())),
                (Severity::Hint, 4, Some("beruf".into()))
            ]
        );
        let read = read_entry(EntryKind::Figure, "x", "---\nname: [a]\n---\n");
        assert!(read.value.is_none());
        assert_eq!(read.diagnostics.len(), 4);
        assert_eq!(read.errors().count(), 1);
    }

    #[test]
    fn figure_fields_and_gaps() {
        let read = read_entry(
            EntryKind::Figure,
            "merle",
            "---\nname: Merle Fanholt\nrolle: Lotsin\nart: Robbenvolk\nberuf: Leuchtturmwärterin\nwohnort: Muschelhafen\nherkunft: Nebelmoor\ngeburtsname: Merle Brack\ngeburt: 1170-03-01\ntod: 1532\nalter_angabe: um die dreißig\n---\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        assert_eq!(
            read.value.expect("entry").details,
            EntryDetails::Figure(Figure {
                role: Some("Lotsin".into()),
                species: Some("Robbenvolk".into()),
                occupation: Some("Leuchtturmwärterin".into()),
                residence: Some("Muschelhafen".into()),
                origin: Some("Nebelmoor".into()),
                birth_name: Some("Merle Brack".into()),
                birth: Some("1170-03-01".into()),
                death: Some("1532".into()),
                age_note: Some("um die dreißig".into()),
            })
        );

        let read = read_entry(
            EntryKind::Figure,
            "b",
            "---\nname: Oskar\nberuf: Fährmann\n---\n",
        );
        assert!(read.value.is_some());
        let gaps: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone()))
            .collect();
        assert_eq!(
            gaps,
            vec![
                (Severity::Hint, 2, Some("art".into())),
                (Severity::Hint, 2, Some("geburt".into()))
            ]
        );
        assert!(read.diagnostics[0].message.starts_with("Lücke"));
    }

    #[test]
    fn fields_of_the_other_kinds() {
        let detail = |kind, text: &str| {
            let read = read_entry(kind, "x", &format!("---\nname: N\n{text}---\n"));
            assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
            read.value.expect("entry").details
        };
        assert_eq!(
            detail(EntryKind::Place, "art: Küstenort\nliegt_in: Nebelmoor\n"),
            EntryDetails::Place(Place {
                kind: Some("Küstenort".into()),
                within: Some("Nebelmoor".into())
            })
        );
        assert_eq!(
            detail(EntryKind::Item, "art: Kompass\n"),
            EntryDetails::Item(Item {
                kind: Some("Kompass".into())
            })
        );
        assert_eq!(
            detail(EntryKind::Group, "sitz: Muschelhafen\n"),
            EntryDetails::Group(Group {
                seat: Some("Muschelhafen".into())
            })
        );
        assert_eq!(
            detail(
                EntryKind::Event,
                "datum: 1488-04-01\nende: 1488-04-02\nort: Mole\nbeteiligte: [Merle, Oskar]\n"
            ),
            EntryDetails::Event(Event {
                date: Some("1488-04-01".into()),
                end: Some("1488-04-02".into()),
                place: Some("Mole".into()),
                participants: vec!["Merle".into(), "Oskar".into()],
            })
        );
        assert_eq!(
            detail(EntryKind::Rule, "gilt_ab: 917\n"),
            EntryDetails::Rule(Rule {
                valid_from: Some("917".into())
            })
        );
        assert_eq!(detail(EntryKind::Term, ""), EntryDetails::Term);
    }

    #[test]
    fn blanks_behind_the_closing_line_change_nothing() {
        let exact = read_entry(EntryKind::Term, "x", "---\nname: N\n---\nText.\n");
        for closing in ["--- ", "---\t", "--- \t  "] {
            for end in ["\n", "\r\n"] {
                let text = ["---", "name: N", closing, "Text.", ""].join(end);
                let read = read_entry(EntryKind::Term, "x", &text);
                assert!(read.diagnostics.is_empty(), "{text:?}");
                assert_eq!(read.value, exact.value, "{text:?}");
            }
        }
    }

    #[test]
    fn unrecognized_front_matter_names_the_cause() {
        for (text, cause) in [
            ("Nur Text.\n", "beginnt nicht mit einer Zeile `---`"),
            ("--- \nname: N\n---\n", "noch Leerraum"),
            ("---\nname: N\n", "fehlt die schließende Zeile"),
        ] {
            let read = read_entry(EntryKind::Place, "x", text);
            assert!(read.value.is_none(), "{text:?}");
            assert_eq!(read.diagnostics.len(), 1, "{text:?}");
            let d = &read.diagnostics[0];
            assert_eq!((d.severity, d.line), (Severity::Error, 1), "{text:?}");
            assert!(d.message.contains("kein Front Matter"), "{}", d.message);
            assert!(d.message.contains(cause), "{}", d.message);
        }
    }

    #[test]
    fn missing_or_empty_name_is_an_error() {
        for text in [
            "---\nart: Küstenort\n---\n",
            "---\nname: \"  \"\n---\n",
            "---\n---\n",
        ] {
            let read = read_entry(EntryKind::Place, "x", text);
            assert!(read.value.is_none(), "{text}");
            assert_eq!(read.errors().count(), 1, "{text}");
            let d = read.errors().next().expect("error");
            assert_eq!(d.field.as_deref(), Some("name"));
        }
        let read = read_entry(EntryKind::Place, "x", "---\nart: Küstenort\n---\n");
        assert_eq!(read.diagnostics[0].line, 2);
        let read = read_entry(EntryKind::Place, "x", "---\nart: Küstenort\nname:\n---\n");
        assert_eq!(read.diagnostics[0].line, 3);
    }

    #[test]
    fn kind_against_folder() {
        let read = read_entry(
            EntryKind::Place,
            "x",
            "---\nname: N\ntyp: figur\nart: Bucht\n---\n",
        );
        let e = read.value.as_ref().expect("entry");
        assert_eq!(e.kind, EntryKind::Place);
        assert!(matches!(e.details, EntryDetails::Place(_)));
        assert_eq!(read.diagnostics.len(), 1);
        let d = &read.diagnostics[0];
        assert_eq!(
            (d.severity, d.line, d.field.as_deref()),
            (Severity::Error, 3, Some("typ"))
        );
        assert!(d.message.contains("`orte`"), "{}", d.message);
    }

    #[test]
    fn wrong_types_and_unreadable() {
        let read = read_entry(
            EntryKind::Event,
            "x",
            "---\nname: N\nbeteiligte:\n  a: b\ntyp_pruefen: ja\n---\n",
        );
        assert!(read.value.is_some());
        let lines: Vec<_> = read.errors().map(|d| (d.line, d.field.clone())).collect();
        assert_eq!(
            lines,
            vec![
                (5, Some("typ_pruefen".into())),
                (4, Some("beteiligte".into()))
            ]
        );

        let read = read_entry(
            EntryKind::Event,
            "x",
            "---\nname: N\nort: Mole: Keller\n---\n",
        );
        assert!(read.value.is_none());
        assert_eq!(read.diagnostics.len(), 1);
        assert_eq!(read.diagnostics[0].line, 3);
        assert!(read.diagnostics[0].message.starts_with(UNREADABLE));
    }

    #[test]
    fn every_kind_accepts_its_own_type_only() {
        for kind in EntryKind::ALL {
            let read = read_entry(
                kind,
                "x",
                &format!("---\nname: N\ntyp: {}\n---\n", kind.type_name()),
            );
            assert!(
                read.diagnostics
                    .iter()
                    .all(|d| d.severity == Severity::Hint),
                "{kind:?}"
            );
            assert_eq!(read.value.expect("entry").kind, kind);
            for other in EntryKind::ALL.into_iter().filter(|o| *o != kind) {
                let read = read_entry(
                    kind,
                    "x",
                    &format!("---\nname: N\ntyp: {}\n---\n", other.type_name()),
                );
                assert_eq!(read.errors().count(), 1, "{kind:?} {other:?}");
                let d = read.errors().next().expect("error");
                assert_eq!((d.line, d.field.as_deref()), (3, Some("typ")));
                assert!(d.message.contains(kind.folder()), "{}", d.message);
                assert_eq!(read.value.expect("entry").kind, kind);
            }
        }
        let names: Vec<_> = EntryKind::ALL.iter().map(|k| k.type_name()).collect();
        assert_eq!(
            names,
            vec![
                "figur",
                "ort",
                "gegenstand",
                "gruppe",
                "begriff",
                "ereignis",
                "regel",
                "strang"
            ]
        );
    }

    /// Prose, sections as `(title, line, text)` and messages of an entry with `body`
    /// under a front matter of three lines.
    fn text_of(kind: EntryKind, body: &str) -> (String, Vec<Found>, Vec<Diagnostic>) {
        let read = read_entry(kind, "x", &format!("---\nname: N\n---\n{body}"));
        let entry = read.value.expect("entry");
        let sections = entry.sections.into_iter();
        let diagnostics = read.diagnostics.into_iter();
        (
            entry.prose,
            sections.map(|s| (s.title, s.line, s.text)).collect(),
            diagnostics
                .filter(|d| !d.message.starts_with("Lücke"))
                .collect(),
        )
    }

    type Found = (&'static str, usize, String);

    fn section(title: &'static str, line: usize, text: &str) -> Found {
        (title, line, text.to_owned())
    }

    #[test]
    fn prose_and_known_sections() {
        let (prose, sections, messages) = text_of(
            EntryKind::Figure,
            "\nMerle hütet das Feuer.\n\n## Aussehen\n\nGraues Fell.\n\n### Narben\n\nEine.\n\n##  stimme ##\nRau.\n\n## EIGENARTEN\nZählt Wellen.\n## Verlauf\n- ab 1488 | Beruf | Lotsin\n\n",
        );
        assert_eq!(prose, "Merle hütet das Feuer.");
        assert_eq!(
            sections,
            vec![
                section("Aussehen", 7, "Graues Fell.\n\n### Narben\n\nEine."),
                section("Stimme", 15, "Rau."),
                section("Eigenarten", 18, "Zählt Wellen."),
                section("Verlauf", 20, "- ab 1488 | Beruf | Lotsin"),
            ]
        );
        assert!(messages.is_empty(), "{messages:?}");
    }

    #[test]
    fn the_text_of_a_section_knows_its_first_line() {
        let read = read_entry(
            EntryKind::Figure,
            "x",
            "---\nname: N\n---\n## Stimme\nRau.\n## Aussehen\n\n \r\n\nGroß.\n\n## Verlauf\n\n\n",
        );
        let entry = read.value.expect("entry");
        let found: Vec<_> = entry
            .sections
            .iter()
            .map(|s| (s.title, s.line, s.text_line))
            .collect();
        assert_eq!(
            found,
            vec![("Stimme", 4, 5), ("Aussehen", 6, 10), ("Verlauf", 12, 13)]
        );
    }

    #[test]
    fn other_headings_stay_in_the_prose() {
        let (prose, sections, messages) = text_of(
            EntryKind::Place,
            "Vorweg.\n\n## Verlauf\nAlt.\n# Verlauf\nOben.\n\n## Aussehen\nKahl.\n### Verlauf\nTief.\n## Sagen\nViele.\n",
        );
        assert_eq!(
            prose,
            "Vorweg.\n\n# Verlauf\nOben.\n\n## Aussehen\nKahl.\n### Verlauf\nTief.\n## Sagen\nViele."
        );
        assert_eq!(sections, vec![section("Verlauf", 6, "Alt.")]);
        assert!(messages.is_empty(), "{messages:?}");

        let (prose, sections, _) = text_of(
            EntryKind::Figure,
            "##Verlauf\n    ## Verlauf\n\t## Verlauf\n## Verlauf#\n\\## Verlauf\n> ## Verlauf\n",
        );
        assert!(sections.is_empty(), "{sections:?}");
        assert_eq!(prose.lines().count(), 6);

        let (_, sections, _) = text_of(EntryKind::Figure, "   ## Verlauf  ## \nA.\n##\nB.\n");
        assert_eq!(sections, vec![section("Verlauf", 4, "A.")]);
    }

    #[test]
    fn headings_in_code_fences_do_not_count() {
        for (open, close) in [
            ("```", "```"),
            ("~~~ text", "~~~~"),
            ("````", "````"),
            ("  ```", "   ```  "),
        ] {
            let body = format!("{open}\n## Verlauf\n``\n{close}\n## Verlauf\nA.\n");
            let (prose, sections, messages) = text_of(EntryKind::Item, &body);
            assert_eq!(
                prose,
                format!("{open}\n## Verlauf\n``\n{close}").trim_end_matches('\n'),
                "{open}"
            );
            assert_eq!(sections, vec![section("Verlauf", 8, "A.")], "{open}");
            assert!(messages.is_empty(), "{messages:?}");
        }
        // A fence closes only with its own mark and at least its length, without text.
        let (_, sections, _) = text_of(
            EntryKind::Item,
            "## Verlauf\n````\n```\n~~~~\n```` x\n## Sagen\n",
        );
        assert_eq!(
            sections,
            vec![section("Verlauf", 4, "````\n```\n~~~~\n```` x\n## Sagen")]
        );
        // Inline code is no fence.
        let (_, sections, _) = text_of(EntryKind::Item, "``` a ```\n## Verlauf\n");
        assert_eq!(sections, vec![section("Verlauf", 5, "")]);
    }

    #[test]
    fn code_fences_in_lists_end_with_the_list() {
        for list in [
            // Opened behind the marker.
            "- ```\n  ## Verlauf\n  ```\n",
            "10. ~~~\n\n    ## Verlauf\n    ~~~\n",
            "- - ```\n    ## Verlauf\n    ```\n",
            // Opened on a line of its own.
            "* Punkt\n\n      ```\n      ## Verlauf\n      ```\n",
            // Never closed.
            "- Punkt\n\n  ```\n  code\n\n",
            "1) ```\n   code\n",
            // A line without indentation continues the item.
            "- Punkt\nweiter\n\n  ```\n  code\n\n",
            // Behind an inner item the outer one goes on.
            "- a\n  - b\n\n  ```\n  code\n",
            "-\ta\n\n\t```\n\t## Verlauf\n\t```\n",
        ] {
            let (prose, sections, _) = text_of(EntryKind::Item, &format!("{list}## Verlauf\nA.\n"));
            assert_eq!(prose, list.trim_end(), "{list}");
            let found: Vec<_> = sections.iter().map(|s| s.2.as_str()).collect();
            assert_eq!(found, ["A."], "{list}");
        }
        // Outside a list the lines of a fence need no indentation, so it holds the
        // heading and ends with its closing line.
        for open in [
            "1. Schritt:\n  ```",
            "- Punkt\n\n ```",
            "10. Schritt\n   ```",
            "* * *\n  ```",
            "- - -\n  ```",
            // Behind a closing fence no paragraph goes on.
            "- ```\n  ```\nText\n  ```",
            "- ```\ncode\n  ```",
            "- Punkt\n\nText\n  ```",
            "- Punkt\n# Titel\n  ```",
            // Behind a comment no paragraph goes on either.
            "- Punkt\n<!-- Notiz -->\nText\n  ```",
            "- Punkt\n<!--\n-->\nText\n  ```",
            "-\u{a0}x\n  ```",
            "**fett**\n ```",
        ] {
            let body = format!("{open}\n## Verlauf\ncode\n```\n\n## Verlauf\nA.\n");
            let (_, sections, messages) = text_of(EntryKind::Item, &body);
            let found: Vec<_> = sections.iter().map(|s| s.2.as_str()).collect();
            assert_eq!(found, ["A."], "{open}");
            assert!(messages.is_empty(), "{open}: {messages:?}");
        }
    }

    #[test]
    fn headings_in_comments_do_not_count() {
        for comment in [
            "<!--\n## Verlauf\nAlt.\n-->",
            "<!-- alt\n## Verlauf\nAlt. -->",
            "   <!--\n## Verlauf\n-->",
            "<!--\n```\n## Verlauf\n-->",
            "Vorweg.\n<!--\n\n## Verlauf\n\nAlt.\n-- -->",
            "<!--\n## Verlauf\n--> Rest",
        ] {
            let body = format!("{comment}\n\n## Verlauf\nNeu.\n");
            let (prose, sections, messages) = text_of(EntryKind::Figure, &body);
            assert_eq!(prose, comment, "{comment}");
            let line = 5 + comment.lines().count();
            assert_eq!(
                sections,
                vec![section("Verlauf", line, "Neu.")],
                "{comment}"
            );
            assert!(messages.is_empty(), "{comment}: {messages:?}");
        }
        // A comment on one line hides nothing behind it, nor does one that does not
        // begin the line or stands deeper.
        for line in [
            "<!-- Notiz -->",
            "<!-->",
            "<!--->",
            "<!---->",
            "Text <!--",
            "    <!--",
            "## Aussehen <!--",
        ] {
            let body = format!("{line}\n## Verlauf\nA.\n");
            let (_, sections, _) = text_of(EntryKind::Figure, &body);
            assert_eq!(sections.last().map(|s| s.2.as_str()), Some("A."), "{line}");
        }
        // Lines may end with `\r\n`.
        let (_, sections, _) = text_of(
            EntryKind::Figure,
            "<!--\r\n## Verlauf\r\n-->\r\n## Verlauf\r\nA.\r\n",
        );
        assert_eq!(sections, vec![section("Verlauf", 7, "A.")]);
        // In a code fence `<!--` opens no comment.
        let (_, sections, _) = text_of(EntryKind::Figure, "```\n<!--\n```\n## Verlauf\nA.\n");
        assert_eq!(sections, vec![section("Verlauf", 7, "A.")]);
        // A comment that never closes reaches to the end.
        let (prose, sections, _) = text_of(EntryKind::Figure, "<!--\n## Verlauf\nA.\n");
        assert!(sections.is_empty(), "{sections:?}");
        assert_eq!(prose, "<!--\n## Verlauf\nA.");
        // Inside a section a comment stays part of its text.
        let (_, sections, _) = text_of(
            EntryKind::Figure,
            "## Aussehen\nGrau.\n<!--\n## Stimme\n-->\n## Stimme\nRau.\n",
        );
        assert_eq!(
            sections,
            vec![
                section("Aussehen", 4, "Grau.\n<!--\n## Stimme\n-->"),
                section("Stimme", 9, "Rau."),
            ]
        );
    }

    #[test]
    fn the_text_begins_behind_the_first_closing_line() {
        // Text that is no YAML and more than the YAML may be long.
        let long = format!(
            "---\nname: N\n--- \nEins.\n\n## Aussehen\nGrau.\n## Sagen\n\"offen: [\n{}\n---\nEnde.\n",
            "x".repeat(MAX_YAML_BYTES)
        );
        for text in [
            // Blanks behind the closing line and a rule further down.
            "---\nname: N\n--- \nEins.\n\n## Aussehen\nGrau.\n## Sagen\n---\nEnde.\n",
            // A closing line `\n` and a rule `\r\n`.
            "---\nname: N\n---\nEins.\n\n## Aussehen\nGrau.\n## Sagen\n---\r\nEnde.\n",
            // A byte order mark, a tab and two rules.
            "\u{feff}---\nname: N\n---\t\nEins.\n\n## Aussehen\nGrau.\n## Sagen\n--- \n---\nEnde.\n",
            &long,
        ] {
            let read = read_entry(EntryKind::Figure, "x", text);
            // Nothing is said to be left unread.
            assert!(
                read.diagnostics
                    .iter()
                    .all(|d| d.message.starts_with("Lücke")),
                "{:?}",
                read.diagnostics
            );
            let entry = read.value.expect("entry");
            assert!(entry.prose.starts_with("Eins."), "{:?}", entry.prose);
            assert!(entry.prose.ends_with("Ende."), "{:?}", entry.prose);
            let found: Vec<_> = entry.sections.iter().map(|s| (s.line, &*s.text)).collect();
            assert_eq!(found, vec![(6, "Grau.")], "{text:?}");
        }
    }

    #[test]
    fn a_second_document_in_the_front_matter_stays_a_hint() {
        let read = read_entry(
            EntryKind::Term,
            "x",
            "---\nname: N\n--- x\nmodul: M\n---\nText.\n",
        );
        let found: Vec<_> = read.diagnostics.iter().map(|d| d.line).collect();
        assert_eq!(found, vec![3]);
        assert!(read.diagnostics[0].message.starts_with("Nur das erste"));
        assert_eq!(read.value.expect("entry").prose, "Text.");

        // A `---` in front of the fields starts their document and ends nothing.
        for text in [
            "---\n---\nname: N\n---\nText.\n",
            "---\n--- \nname: N\n---\nText.\n",
        ] {
            let read = read_entry(EntryKind::Term, "x", text);
            assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
            assert_eq!(read.value.expect("entry").prose, "Text.", "{text:?}");
        }
    }

    #[test]
    fn a_second_section_of_a_name_stays_in_the_prose() {
        let (prose, sections, messages) = text_of(
            EntryKind::Figure,
            "## Stimme\nRau.\n## stimme\nHell.\n## Aussehen\nGroß.\n",
        );
        assert_eq!(prose, "## stimme\nHell.");
        assert_eq!(
            sections,
            vec![
                section("Stimme", 4, "Rau."),
                section("Aussehen", 8, "Groß.")
            ]
        );
        assert_eq!(messages.len(), 1, "{messages:?}");
        let d = &messages[0];
        assert_eq!(
            (d.severity, d.line, d.column, d.field.as_deref()),
            (Severity::Hint, 6, None, None)
        );
        assert_eq!(
            d.message,
            "Der Abschnitt `Stimme` steht doppelt, der zweite bleibt im Freitext."
        );

        let read = read_entry(
            EntryKind::Thread,
            "x",
            &format!("---\nname: N\n---\n{}", "## Verlauf\n".repeat(200)),
        );
        assert_eq!(read.diagnostics.len(), 101);
        assert_eq!(read.value.expect("entry").sections.len(), 1);
    }

    #[test]
    fn line_breaks_and_empty_text() {
        let read = read_entry(
            EntryKind::Figure,
            "x",
            "\u{feff}---\r\nname: N\r\n---\r\n\r\n  Eins.\r\nZwei.\r\n\r\n## Stimme\r\n\r\nRau.\r\nTief.\r\n\r\n",
        );
        let entry = read.value.expect("entry");
        assert_eq!(entry.prose, "  Eins.\r\nZwei.");
        let found: Vec<_> = entry.sections.iter().map(|s| (s.line, &*s.text)).collect();
        assert_eq!(found, vec![(8, "Rau.\r\nTief.")]);

        for text in ["---\nname: N\n---", "---\nname: N\n---\n\n  \n"] {
            let read = read_entry(EntryKind::Figure, "x", text);
            let entry = read.value.expect("entry");
            assert_eq!((entry.prose.as_str(), entry.sections.len()), ("", 0));
        }

        // A rule in the text is not the end of the front matter.
        let (prose, _, _) = text_of(EntryKind::Term, "Oben.\n\n---\n\nUnten.\n");
        assert_eq!(prose, "Oben.\n\n---\n\nUnten.");
    }

    #[test]
    fn text_without_front_matter_is_split_whole() {
        let (body, first_line) = crate::yaml::body("Nur Text.\n## Verlauf\nA.\n");
        let mut d = Vec::new();
        let (prose, sections) =
            super::split_text(body, first_line, EntryKind::Term.form().sections, &mut d);
        assert_eq!(prose, "Nur Text.");
        assert_eq!(sections.len(), 1);
        assert_eq!((sections[0].line, sections[0].text.as_str()), (2, "A."));
        assert!(d.is_empty());
    }

    #[test]
    fn unknown_stage_and_long_type_are_hints_with_line() {
        let value = "t".repeat(60);
        let read = read_entry(
            EntryKind::Thread,
            "x",
            &format!("---\nname: N\nstand: halbfertig\ntyp: {value}\n---\n"),
        );
        let e = read.value.as_ref().expect("entry");
        assert_eq!(e.stage, None);
        let found: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone()))
            .collect();
        assert_eq!(
            found,
            vec![
                (Severity::Error, 4, Some("typ".into())),
                (Severity::Hint, 3, Some("stand".into()))
            ]
        );
        assert!(
            read.diagnostics[0]
                .message
                .contains(&format!("`{}…`", "t".repeat(40)))
        );
        assert!(!read.diagnostics[0].message.contains(&value));
    }
}
