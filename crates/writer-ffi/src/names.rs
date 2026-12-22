//! The names of the almanac in the text the editor shows, for the marks in the editor and
//! the cards beside it.
//!
//! The rules of recognition stay in `writer_index::Recognizer`, those of new names in
//! `writer_index::unknown_names`. Here the text comes from
//! the editor as it stands now, not from the file, and nothing is written: the mention
//! index keeps the places of the saved files, which no longer fit while the author types.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use writer_index::{
    Certainty, Decisions, Mention, Places, Recognizer, UnknownName, Vocabulary, read_decisions,
    unknown_names,
};
use writer_model::{BOOKS, Entry, FieldValue, MANUSCRIPT, MAX_MARKDOWN_BYTES, MentionRules};

use crate::SeriesError;
use crate::almanac::{EntryRef, EntryType};
use crate::review::MentionPlace;

/// Most marks one scan returns; far more than a chapter has names.
pub const MAX_NAME_MARKS: usize = 20_000;

/// Longest word of a place handed to the editor; the surface takes a place of at most 1000
/// UTF-16 units with the fingerprint of the line and the number.
const MAX_PLACE_WORD_BYTES: usize = 900;

/// Characters of the start of the text an entry card shows at most, before "…".
const SUMMARY_CHARS: usize = 240;

/// Fields every kind has that a card does not show: the name is its title, the rest says
/// nothing about the entry in the story.
const HIDDEN_FIELDS: [&str; 6] = [
    "name",
    "stand",
    "quelle",
    "kategorie",
    "modul",
    "typ_pruefen",
];

/// Knows the names of the almanac of a series and finds them in a text.
///
/// Made once when the series opens and again after the almanac changed; it holds no text
/// of a chapter, only which words the chapters use as ordinary words.
#[derive(uniffi::Object)]
pub struct NameScanner {
    entries: Vec<Entry>,
    rules: MentionRules,
    /// The ordinary words of all chapters, as saved when it was made.
    vocabulary: Vocabulary,
    /// What the author decided about suggestions; none if the file cannot be read.
    decisions: Decisions,
}

/// A name in the text the almanac does not know yet, which the author may add as a draft.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UnknownMark {
    /// Start in UTF-16 units of the text scanned.
    pub from: u64,
    /// End in UTF-16 units, exclusive.
    pub to: u64,
    /// The name as an entry would have it.
    pub name: String,
    /// The kind it is offered as first: `Place` if it stands somewhere behind "in",
    /// "nach" or "aus", else `Figure`.
    pub kind: EntryType,
}

/// Where the editor shows a name and which entries it may mean.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NameMark {
    /// Start in UTF-16 units of the text scanned; of a wiki-link the whole link.
    pub from: u64,
    /// End in UTF-16 units, exclusive.
    pub to: u64,
    /// A mention of exactly one entry; if not, a suggestion (several entries, or a name in
    /// a word with hyphens).
    pub certain: bool,
    /// The entries it may mean, at least one, at most `writer_index::MAX_CANDIDATES`.
    pub entries: Vec<EntryRef>,
    /// The place as the decisions know it, of a suggestion and of a confirmed place;
    /// `None` of a place that is certain by itself.
    pub place: Option<MentionPlace>,
    /// The author confirmed the entry for this place (`pruefung/erwaehnungen.yml`).
    pub confirmed: bool,
}

/// A filled field of the form of an entry, for its card.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CardField {
    /// Label of the field for the author, in German.
    pub label: String,
    /// The value; the items of a list joined with ", ". Shortened like the summary.
    pub value: String,
}

/// What the card of an entry shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EntryCard {
    pub entry: EntryRef,
    pub name: String,
    /// `stand` as written in the file (`entwurf`, `importiert`, `fertig`).
    pub stage: Option<String>,
    /// The filled fields in the order of the form, without name, stage, sources, category,
    /// module and the check of the kind.
    pub fields: Vec<CardField>,
    /// The first paragraph of the text under the front matter, its white space joined and
    /// wiki-links as their text,
    /// shortened at a word to about 240 characters with "…"; `None` without text.
    pub summary: Option<String>,
}

/// The names in a text and the cards of the entries they mean.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizedNames {
    /// By their start; no two overlap. At most [`MAX_NAME_MARKS`].
    pub marks: Vec<NameMark>,
    /// One card per entry of `marks`, in the order of their first mark; at most
    /// [`MAX_NAME_MARKS`].
    pub cards: Vec<EntryCard>,
    /// The new names, by their start; none overlaps a mark. At most [`MAX_NAME_MARKS`].
    pub unknown: Vec<UnknownMark>,
}

#[uniffi::export]
impl NameScanner {
    /// Loads the almanac and the rules for names (`erwaehnungen` in `reihe.yml`) of the
    /// series folder at `path`, and the ordinary words of all its chapters; a chapter that
    /// cannot be read is left out. Writes nothing.
    ///
    /// # Errors
    ///
    /// As [`crate::load_series`].
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>, SeriesError> {
        let folder = writer_model::load_series(std::path::Path::new(&path))?;
        let rules = folder
            .series
            .map(|series| series.mentions)
            .unwrap_or_default();
        let files: Vec<PathBuf> = folder
            .books
            .iter()
            .flat_map(|book| {
                book.chapters.iter().map(|chapter| {
                    Path::new(BOOKS)
                        .join(&book.folder)
                        .join(MANUSCRIPT)
                        .join(&chapter.file)
                })
            })
            .collect();
        let vocabulary = vocabulary(Path::new(&path), &files);
        let decisions = Decisions::new(&read_decisions(Path::new(&path)).unwrap_or_default());
        Ok(Arc::new(Self {
            entries: folder.entries,
            rules,
            vocabulary,
            decisions,
        }))
    }

    /// The names in `text`, a chapter as the editor shows it, the cards of their entries
    /// and the new names. Workshop, comments, code and front matter have none.
    #[must_use]
    pub fn scan(&self, text: String) -> RecognizedNames {
        if text.is_empty() {
            return RecognizedNames {
                marks: Vec::new(),
                cards: Vec::new(),
                unknown: Vec::new(),
            };
        }
        let found = if self.entries.is_empty() {
            Vec::new()
        } else {
            Recognizer::new(&self.entries, &self.rules).mentions(&text)
        };
        // A place decided for no entry is still a known name, never a new one.
        let mut unknown = unknown_names(&text, &found, &self.vocabulary, &self.rules);
        unknown.truncate(MAX_NAME_MARKS);
        let mentions = self.decisions.apply(&text, found, &self.entries).mentions;
        let mut names = self.names(&text, &mentions[..mentions.len().min(MAX_NAME_MARKS)]);
        names.unknown = unknown_marks(&text, &unknown);
        names
    }
}

/// The ordinary words of the chapter `files` below `root`, read in parallel; a file that
/// cannot be read, or whose thread failed, is left out.
fn vocabulary(root: &Path, files: &[PathBuf]) -> Vocabulary {
    let mut vocabulary = Vocabulary::new();
    if files.is_empty() {
        return vocabulary;
    }
    let threads = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(files.len());
    let parts: Vec<Vocabulary> = thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(files.len().div_ceil(threads))
            .map(|chunk| {
                scope.spawn(move || {
                    let mut part = Vocabulary::new();
                    for file in chunk {
                        if let Ok(text) = writer_model::read_text(root, file, MAX_MARKDOWN_BYTES) {
                            part.add(&text);
                        }
                    }
                    part
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect()
    });
    for part in parts {
        vocabulary.merge(part);
    }
    vocabulary
}

/// The new names as marks in UTF-16 units of `text`.
fn unknown_marks(text: &str, unknown: &[UnknownName]) -> Vec<UnknownMark> {
    let mut units = Utf16Units::new(text);
    unknown
        .iter()
        .map(|name| UnknownMark {
            from: units.at(name.bytes.start),
            to: units.at(name.bytes.end),
            name: name.name.clone(),
            kind: if name.place {
                EntryType::Place
            } else {
                EntryType::Figure
            },
        })
        .collect()
}

impl NameScanner {
    fn names(&self, text: &str, mentions: &[Mention]) -> RecognizedNames {
        let mut units = Utf16Units::new(text);
        let places = Places::new(text);
        let mut shown = vec![false; self.entries.len()];
        let mut cards = Vec::new();
        let marks = mentions
            .iter()
            .map(|mention| {
                for &at in &mention.entries {
                    if !shown[at] && cards.len() < MAX_NAME_MARKS {
                        shown[at] = true;
                        cards.push(card(&self.entries[at]));
                    }
                }
                NameMark {
                    from: units.at(mention.bytes.start),
                    to: units.at(mention.bytes.end),
                    certain: mention.certainty.is_certain(),
                    // A word longer than the surface takes as a place is not decided here.
                    place: (!mention.certainty.is_certain()
                        || mention.certainty == Certainty::Confirmed)
                        .then(|| places.at(&mention.bytes))
                        .filter(|place| place.word.len() <= MAX_PLACE_WORD_BYTES)
                        .map(Into::into),
                    confirmed: mention.certainty == Certainty::Confirmed,
                    entries: mention
                        .entries
                        .iter()
                        .map(|&at| entry_ref(&self.entries[at]))
                        .collect(),
                }
            })
            .collect();
        RecognizedNames {
            marks,
            cards,
            unknown: Vec::new(),
        }
    }
}

fn entry_ref(entry: &Entry) -> EntryRef {
    EntryRef {
        kind: entry.kind.into(),
        id: entry.id.clone(),
    }
}

fn card(entry: &Entry) -> EntryCard {
    let fields = entry
        .kind
        .form()
        .fields
        .iter()
        .filter(|field| !HIDDEN_FIELDS.contains(&field.key))
        .filter_map(|field| {
            let value = match entry.field_value(field.key)? {
                FieldValue::Text(text) => text.trim().to_owned(),
                FieldValue::List(items) => items
                    .iter()
                    .map(|item| item.trim())
                    .filter(|item| !item.is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
                FieldValue::Flag(_) | FieldValue::Empty => String::new(),
            };
            (!value.is_empty()).then(|| CardField {
                label: field.label.to_owned(),
                value: shortened(value),
            })
        })
        .collect();
    EntryCard {
        entry: entry_ref(entry),
        name: shortened(entry.name.clone()),
        stage: entry.stage.map(|stage| stage.name().to_owned()),
        fields,
        summary: summary(&entry.prose),
    }
}

/// The first paragraph of `prose` on one line, wiki-links as their text, shortened to
/// [`SUMMARY_CHARS`].
fn summary(prose: &str) -> Option<String> {
    let paragraph = prose
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| !line.trim().is_empty())
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    let paragraph = link_texts(&paragraph);
    if paragraph.is_empty() {
        return None;
    }
    Some(shortened(paragraph))
}

/// `text` shortened at a word to about [`SUMMARY_CHARS`] characters with "…", so that a
/// card stays small whatever a file holds.
fn shortened(text: String) -> String {
    if text.chars().count() <= SUMMARY_CHARS {
        return text;
    }
    let cut = text
        .char_indices()
        .nth(SUMMARY_CHARS)
        .map_or(text.len(), |(at, _)| at);
    // At the last white space before the cut; a single long word is cut inside.
    let end = text[..cut]
        .rfind(char::is_whitespace)
        .filter(|&at| at > 0)
        .unwrap_or(cut);
    format!("{}…", text[..end].trim_end())
}

/// `text` with every wiki-link `[[Ziel]]` or `[[Ziel|Text]]` as the text it shows.
fn link_texts(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(end) = rest[start + 2..].find("]]") else {
            break;
        };
        let inner = &rest[start + 2..start + 2 + end];
        out.push_str(&rest[..start]);
        out.push_str(inner.rsplit_once('|').map_or(inner, |(_, shown)| shown));
        rest = &rest[start + 2 + end + 2..];
    }
    out.push_str(rest);
    out
}

/// Turns byte offsets of a text into UTF-16 offsets, for offsets that never go back.
struct Utf16Units<'t> {
    text: &'t str,
    byte: usize,
    unit: u64,
}

impl<'t> Utf16Units<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            byte: 0,
            unit: 0,
        }
    }

    /// The UTF-16 offset of the byte offset `byte`, a char boundary not before the last one
    /// asked for.
    fn at(&mut self, byte: usize) -> u64 {
        if byte >= self.byte {
            let passed: usize = self.text[self.byte..byte]
                .chars()
                .map(char::len_utf16)
                .sum();
            self.unit += passed as u64;
            self.byte = byte;
            return self.unit;
        }
        // Never needed for marks by their start; counted from the start to stay right.
        self.text[..byte]
            .chars()
            .map(char::len_utf16)
            .sum::<usize>() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_is_the_first_paragraph_on_one_line() {
        assert_eq!(summary(""), None);
        assert_eq!(summary("\n  \n"), None);
        assert_eq!(
            summary("\nErste  Zeile\nzweite Zeile\n\nZweiter Absatz"),
            Some("Erste Zeile zweite Zeile".to_owned())
        );
    }

    #[test]
    fn a_summary_shows_wiki_links_as_their_text() {
        assert_eq!(
            summary("Für das [[Reichsfinanzamt]] und [[Ort 1|den Hafen]], [[offen"),
            Some("Für das Reichsfinanzamt und den Hafen, [[offen".to_owned())
        );
    }

    #[test]
    fn a_long_summary_ends_at_a_word() {
        let long = "Wort ".repeat(100);
        let short = summary(&long).expect("summary");
        assert!(short.ends_with("Wort…"), "{short}");
        assert!(short.chars().count() <= SUMMARY_CHARS + 1);
        let word = "x".repeat(300);
        let cut = summary(&word).expect("summary");
        assert_eq!(cut.chars().count(), SUMMARY_CHARS + 1);
    }

    #[test]
    fn long_values_are_shortened() {
        assert_eq!(shortened("kurz".to_owned()), "kurz");
        let long = shortened("Zeile\n".repeat(100));
        assert!(long.ends_with("Zeile…"), "{long}");
        assert!(long.chars().count() <= SUMMARY_CHARS + 1);
    }

    #[test]
    fn utf16_offsets_count_surrogates() {
        let text = "Ä😀b";
        let mut units = Utf16Units::new(text);
        assert_eq!(units.at(0), 0);
        assert_eq!(units.at(2), 1);
        assert_eq!(units.at(6), 3);
        assert_eq!(units.at(7), 4);
        assert_eq!(units.at(2), 1);
    }
}
