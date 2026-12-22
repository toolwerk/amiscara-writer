//! What the author decided about suggestions of the recognition: which entry a place
//! means, or that it means none.
//!
//! The decisions live in `pruefung/erwaehnungen.yml` in the series folder, beside the
//! findings marked as intended, so that they travel with the series and outlast the
//! index. A place is known again by its line (the fingerprint `pruefung/gewollt.yml` uses
//! as well), the word as it stands and which occurrence of that word in the line it is.
//! The file of the chapter is kept only as a hint: reordering renames files and moves
//! scenes. [`Decisions::apply`] turns a suggestion with a decision into a confirmed
//! mention of the chosen entry or drops it. This module reads the file; the list of
//! findings writes it (`writer_check::decide_mention`). The file is described for authors
//! in `docs/format.md`, section "Erwähnungen".

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;

use writer_model::text::{fingerprint, line_print, line_starts};
use writer_model::{Entry, EntryKind, ReadRefused, one_line, read_text, yaml_quoted as quoted};
use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::scanner::TScalarStyle;

use crate::recognize::{Certainty, Mention};
use crate::store::EntryRef;

/// Folder of the series with what the author decided about findings and mentions.
pub const DECISIONS_FOLDER: &str = "pruefung";

/// File in [`DECISIONS_FOLDER`] with the decisions about mentions.
pub const DECISIONS_FILE: &str = "erwaehnungen.yml";

/// Most decisions Writer reads or keeps.
pub const MAX_DECISIONS: usize = 10_000;

/// Largest file of decisions Writer reads or writes; small for the same reason as
/// `pruefung/gewollt.yml`.
pub const MAX_DECISIONS_BYTES: u64 = 1024 * 1024;

/// The word `gemeint` holds when no entry is meant.
const NONE_MEANT: &str = "keiner";

/// What tells a place in the manuscript from another, also after the text around it
/// changed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MentionPlace {
    /// Fingerprint of the line without blanks at its edges, 16 hex digits.
    pub line: String,
    /// The word as it stands in the text.
    pub word: String,
    /// Which occurrence of the word in the line, from 1.
    pub nr: usize,
}

impl MentionPlace {
    /// The place in one text, e.g. to hand it through the editor and back.
    #[must_use]
    pub fn token(&self) -> String {
        format!("{}:{}:{}", self.line, self.nr, self.word)
    }
}

/// A decision of the author about one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionDecision {
    pub place: MentionPlace,
    /// The entry meant; `None` if none is meant.
    pub entry: Option<EntryRef>,
    /// The file of the chapter, relative to the series folder, where the decision was
    /// made; only a hint for the author, it does not count when the place is looked for.
    pub file: String,
}

/// Where counting a word in a line goes on, and how many were before.
type Counted = (usize, usize);

/// The places of the mentions in one text. Asked by their start in ascending order, each
/// line is fingerprinted once and each word counted from where it was counted last, so a
/// long line costs no more than once.
pub struct Places<'t> {
    text: &'t str,
    starts: Vec<usize>,
    /// The fingerprints of the lines asked for, by their index.
    prints: RefCell<HashMap<usize, String>>,
    /// Per line and word: where counting goes on (behind the last occurrence counted) and
    /// how many there were before.
    counted: RefCell<HashMap<(usize, &'t str), Counted>>,
}

impl<'t> Places<'t> {
    #[must_use]
    pub fn new(text: &'t str) -> Self {
        Self {
            text,
            starts: line_starts(text),
            prints: RefCell::default(),
            counted: RefCell::default(),
        }
    }

    /// The place of the text at `bytes`. A word over a line break counts with `\n` there,
    /// whatever ends the line in the file, and belongs to the line it starts in.
    #[must_use]
    pub fn at(&self, bytes: &Range<usize>) -> MentionPlace {
        let index = self.starts.partition_point(|&s| s <= bytes.start) - 1;
        let start = self.starts[index];
        let line = self
            .prints
            .borrow_mut()
            .entry(index)
            .or_insert_with(|| {
                let end = self
                    .starts
                    .get(index + 1)
                    .copied()
                    .unwrap_or(self.text.len());
                line_print(self.text[start..end].trim_start_matches('\u{feff}'))
            })
            .clone();
        let word = &self.text[bytes.clone()];
        let mut counted = self.counted.borrow_mut();
        let (from, before) = counted.entry((index, word)).or_insert((start, 0));
        if *from > bytes.start {
            // Asked out of order: count anew from the start of the line.
            (*from, *before) = (start, 0);
        }
        let base = *from;
        for (at, _) in self.text[base..bytes.start].match_indices(word) {
            *before += 1;
            *from = base + at + word.len();
        }
        let nr = *before + 1;
        let shown = if word.contains('\r') {
            word.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            word.to_owned()
        };
        MentionPlace {
            line,
            word: shown,
            nr,
        }
    }
}

/// The decisions of a series, ready to look up.
#[derive(Debug, Default)]
pub struct Decisions {
    by_place: HashMap<MentionPlace, Option<EntryRef>>,
    print: String,
}

/// Mentions of a text with the decisions applied.
#[derive(Debug)]
pub struct Decided {
    pub mentions: Vec<Mention>,
    /// The places of decisions that took effect.
    pub hits: HashSet<MentionPlace>,
}

impl Decisions {
    /// Of a later decision for the same place, the later one counts.
    #[must_use]
    pub fn new(list: &[MentionDecision]) -> Self {
        let mut by_place = HashMap::new();
        let mut text = String::new();
        for decision in list {
            by_place.insert(decision.place.clone(), decision.entry.clone());
            text.push_str(&render_one(decision));
        }
        Self {
            by_place,
            print: if list.is_empty() {
                String::new()
            } else {
                fingerprint(&text)
            },
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_place.is_empty()
    }

    /// Empty without decisions, else a fingerprint of all of them.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.print
    }

    /// The decision for `place`: `Some(None)` if no entry is meant.
    #[must_use]
    pub fn get(&self, place: &MentionPlace) -> Option<&Option<EntryRef>> {
        self.by_place.get(place)
    }

    /// The `mentions` of `text`, found with `entries`, with the decisions applied: a
    /// suggestion decided for one of its entries becomes a [`Certainty::Confirmed`]
    /// mention of exactly that entry, one decided for none is left out. A decision for an
    /// entry that is no candidate of the place changes nothing and does not count as hit.
    #[must_use]
    pub fn apply(&self, text: &str, mentions: Vec<Mention>, entries: &[Entry]) -> Decided {
        let mut hits = HashSet::new();
        if self.is_empty() {
            return Decided { mentions, hits };
        }
        let places = Places::new(text);
        let mut kept = Vec::with_capacity(mentions.len());
        for mut mention in mentions {
            if mention.certainty.is_certain() {
                kept.push(mention);
                continue;
            }
            let place = places.at(&mention.bytes);
            match self.by_place.get(&place) {
                None => kept.push(mention),
                Some(None) => {
                    hits.insert(place);
                }
                Some(Some(meant)) => {
                    let chosen =
                        mention.entries.iter().copied().find(|&at| {
                            entries[at].kind == meant.kind && entries[at].id == meant.id
                        });
                    if let Some(at) = chosen {
                        mention.certainty = Certainty::Confirmed;
                        mention.entries = vec![at];
                        hits.insert(place);
                    }
                    kept.push(mention);
                }
            }
        }
        Decided {
            mentions: kept,
            hits,
        }
    }
}

/// The decisions in `pruefung/erwaehnungen.yml` of the series in `root`; empty if there is
/// no such file.
///
/// # Errors
///
/// Why the file cannot be read as the list Writer writes, in German: a link, no file, too
/// large, no UTF-8, unreadable or not the expected YAML.
pub fn read_decisions(root: &Path) -> Result<Vec<MentionDecision>, String> {
    let path = Path::new(DECISIONS_FOLDER).join(DECISIONS_FILE);
    let text = match read_text(root, &path, MAX_DECISIONS_BYTES) {
        Ok(text) => text,
        Err(ReadRefused::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(ReadRefused::Link) => {
            let folder = fs::symlink_metadata(root.join(DECISIONS_FOLDER));
            return Err(if folder.is_ok_and(|m| m.file_type().is_symlink()) {
                format!("`{DECISIONS_FOLDER}` ist eine Verknüpfung.")
            } else {
                "Die Datei ist eine Verknüpfung.".to_owned()
            });
        }
        Err(ReadRefused::NotPlainFile) => {
            return Err(if root.join(DECISIONS_FOLDER).is_dir() {
                "Sie ist keine Datei.".to_owned()
            } else {
                format!("`{DECISIONS_FOLDER}` ist kein Ordner.")
            });
        }
        Err(ReadRefused::SecondName) => {
            return Err("Die Datei hat einen zweiten Namen (eine harte Verknüpfung).".to_owned());
        }
        Err(ReadRefused::TooLarge) => {
            return Err(format!(
                "Die Datei ist größer als {} MB.",
                MAX_DECISIONS_BYTES / 1024 / 1024
            ));
        }
        Err(ReadRefused::NotUtf8) => return Err("Die Datei ist kein UTF-8.".to_owned()),
        Err(ReadRefused::Unreadable(e)) => return Err(e.to_string()),
    };
    parse_decisions(&text)
}

/// The decisions in the text of `pruefung/erwaehnungen.yml`.
///
/// # Errors
///
/// Why the text is not the list Writer writes, in German.
pub fn parse_decisions(text: &str) -> Result<Vec<MentionDecision>, String> {
    const NO_LIST: &str = "Erwartet ist eine Liste.";
    const NO_ENTRY: &str =
        "Ein Eintrag hat nicht die Felder `wort`, `stelle`, `nr` und `gemeint` als Text.";
    let mut parser = Parser::new_from_str(text);
    let mut next = || {
        parser
            .next_token()
            .map(|(event, _)| event)
            .map_err(|e| format!("Das YAML ist nicht lesbar ({}).", one_line(&e.to_string())))
    };
    if next()? != Event::StreamStart {
        return Err(NO_LIST.to_owned());
    }
    match next()? {
        Event::StreamEnd => return Ok(Vec::new()),
        Event::DocumentStart => {}
        _ => return Err(NO_LIST.to_owned()),
    }
    let mut decisions = Vec::new();
    match next()? {
        Event::SequenceStart(0, _) => {}
        Event::Scalar(value, TScalarStyle::Plain, 0, _) if is_null(&value) => {
            return Ok(decisions);
        }
        _ => return Err(NO_LIST.to_owned()),
    }
    loop {
        match next()? {
            Event::SequenceEnd => break,
            Event::MappingStart(0, _) => {}
            _ => return Err(NO_ENTRY.to_owned()),
        }
        if decisions.len() >= MAX_DECISIONS {
            return Err(format!("Die Liste hat mehr als {MAX_DECISIONS} Einträge."));
        }
        let (mut word, mut line, mut nr, mut meant, mut file) = (None, None, None, None, None);
        loop {
            let key = match next()? {
                Event::MappingEnd => break,
                Event::Scalar(key, _, 0, _) => key,
                _ => return Err(NO_ENTRY.to_owned()),
            };
            let Event::Scalar(value, style, 0, _) = next()? else {
                return Err(NO_ENTRY.to_owned());
            };
            let empty = style == TScalarStyle::Plain && is_null(&value);
            match key.as_str() {
                "datei" => file = (!empty).then_some(value),
                _ if empty => return Err(NO_ENTRY.to_owned()),
                "wort" => word = Some(value),
                "stelle" => line = Some(value),
                "nr" => {
                    let number = value.parse::<usize>().ok().filter(|n| *n >= 1);
                    let Some(number) = number else {
                        return Err(format!(
                            "`nr` ist keine Zahl ab 1: {}.",
                            writer_model::shown(&value)
                        ));
                    };
                    nr = Some(number);
                }
                "gemeint" => meant = Some(meant_entry(&value)?),
                _ => {
                    return Err(format!(
                        "Ein Eintrag hat das unbekannte Feld `{}`.",
                        writer_model::shown(&key)
                    ));
                }
            }
        }
        let (Some(word), Some(line), Some(nr), Some(entry)) = (word, line, nr, meant) else {
            return Err(NO_ENTRY.to_owned());
        };
        decisions.push(MentionDecision {
            place: MentionPlace { line, word, nr },
            entry,
            file: file.unwrap_or_default(),
        });
    }
    if next()? != Event::DocumentEnd || next()? != Event::StreamEnd {
        return Err(NO_LIST.to_owned());
    }
    Ok(decisions)
}

fn meant_entry(value: &str) -> Result<Option<EntryRef>, String> {
    if value == NONE_MEANT {
        return Ok(None);
    }
    let entry = value.split_once('/').and_then(|(folder, id)| {
        let kind = EntryKind::from_folder(folder)?;
        (!id.is_empty() && !id.contains('/')).then(|| EntryRef {
            kind,
            id: id.to_owned(),
        })
    });
    match entry {
        Some(entry) => Ok(Some(entry)),
        None => Err(format!(
            "`gemeint` ist weder `{NONE_MEANT}` noch `<ordner>/<datei>` eines Eintrags: {}.",
            writer_model::shown(value)
        )),
    }
}

fn is_null(value: &str) -> bool {
    matches!(value, "" | "~" | "null" | "Null" | "NULL")
}

/// The text of `pruefung/erwaehnungen.yml` with `decisions`.
#[must_use]
pub fn render_decisions(decisions: &[MentionDecision]) -> String {
    let mut text = String::from(
        "# Entscheidungen zu erkannten Namen: welcher Eintrag an einer Stelle gemeint ist.\n# Writer pflegt diese Liste und schreibt sie neu, eigene Kommentare bleiben dabei nicht erhalten.\n",
    );
    if decisions.is_empty() {
        text.push_str("[]\n");
    }
    for decision in decisions {
        text.push_str(&render_one(decision));
    }
    text
}

fn render_one(decision: &MentionDecision) -> String {
    let meant = match &decision.entry {
        None => NONE_MEANT.to_owned(),
        Some(entry) => format!("{}/{}", entry.kind.folder(), entry.id),
    };
    let mut text = format!(
        "- wort: {}\n  stelle: {}\n  nr: {}\n  gemeint: {}\n",
        quoted(&decision.place.word),
        quoted(&decision.place.line),
        decision.place.nr,
        quoted(&meant)
    );
    if !decision.file.is_empty() {
        text.push_str(&format!("  datei: {}\n", quoted(&decision.file)));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(word: &str, nr: usize) -> MentionPlace {
        MentionPlace {
            line: line_print("Aktenberg sah Aktenberg."),
            word: word.to_owned(),
            nr,
        }
    }

    #[test]
    fn counts_the_occurrence_in_the_line() {
        let text = "Erste Zeile.\n  Aktenberg sah Aktenberg.\r\nDritte.";
        let places = Places::new(text);
        let second = text.rfind("Aktenberg").unwrap_or_default();
        assert_eq!(places.at(&(second..second + 9)), place("Aktenberg", 2));
        let first = text.find("Aktenberg").unwrap_or_default();
        assert_eq!(places.at(&(first..first + 9)), place("Aktenberg", 1));
        assert_eq!(
            place("Aktenberg", 2).token(),
            format!("{}:2:Aktenberg", place("x", 1).line)
        );
    }

    #[test]
    fn counts_the_same_in_any_order_and_over_a_line_break() {
        let text = "Tann und Tann, Tanne, Tann.\r\nKonrad von\r\nAktenberg kam.";
        let starts: Vec<usize> = text.match_indices("Tann").map(|(at, _)| at).collect();
        let forward = Places::new(text);
        let nrs: Vec<usize> = starts
            .iter()
            .map(|&at| forward.at(&(at..at + 4)).nr)
            .collect();
        assert_eq!(nrs, [1, 2, 3, 4]);
        let backward = Places::new(text);
        let last = starts[3];
        assert_eq!(backward.at(&(last..last + 4)).nr, 4);
        assert_eq!(backward.at(&(starts[1]..starts[1] + 4)).nr, 2);
        let name = text.find("Konrad").unwrap_or_default();
        let end = text.find(" kam").unwrap_or_default();
        let crlf = Places::new(text).at(&(name..end));
        let lf_text = text.replace("\r\n", "\n");
        let lf_name = lf_text.find("Konrad").unwrap_or_default();
        let lf_end = lf_text.find(" kam").unwrap_or_default();
        assert_eq!(crlf, Places::new(&lf_text).at(&(lf_name..lf_end)));
        assert_eq!(crlf.word, "Konrad von\nAktenberg");
    }

    #[test]
    fn reads_what_it_writes() {
        let decisions = vec![
            MentionDecision {
                place: place("Aktenberg", 1),
                entry: Some(EntryRef {
                    kind: EntryKind::Figure,
                    id: "konrad".to_owned(),
                }),
                file: "baende/band-1/manuskript/03.md".to_owned(),
            },
            MentionDecision {
                place: place("Akte: \"x\"", 2),
                entry: None,
                file: String::new(),
            },
        ];
        assert_eq!(
            parse_decisions(&render_decisions(&decisions)),
            Ok(decisions)
        );
        assert_eq!(parse_decisions(&render_decisions(&[])), Ok(Vec::new()));
        assert_eq!(parse_decisions(""), Ok(Vec::new()));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        let entry = "- wort: A\n  stelle: \"1\"\n  nr: 1\n  gemeint: ";
        assert!(parse_decisions(&format!("{entry}figuren/a\n")).is_ok());
        for wrong in ["orte", "zauber/a", "figuren/", "figuren/a/b"] {
            assert!(
                parse_decisions(&format!("{entry}{wrong}\n")).is_err(),
                "{wrong}"
            );
        }
        assert!(parse_decisions("- wort: A\n  stelle: x\n  nr: 0\n  gemeint: keiner\n").is_err());
        assert!(parse_decisions("- wort: A\n  nr: 1\n  gemeint: keiner\n").is_err());
        assert!(
            parse_decisions("- wort: A\n  stelle: x\n  nr: 1\n  gemeint: keiner\n  neu: 1\n")
                .is_err()
        );
        assert!(parse_decisions("wort: A\n").is_err());
    }
}
