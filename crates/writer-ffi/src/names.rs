//! The names of the almanac in the text the editor shows, for the marks in the editor and
//! the cards beside it.
//!
//! The rules of recognition stay in `writer_index::Recognizer`. Here the text comes from
//! the editor as it stands now, not from the file, and nothing is written: the mention
//! index keeps the places of the saved files, which no longer fit while the author types.

use std::sync::Arc;

use writer_index::{Mention, Recognizer};
use writer_model::{Entry, FieldValue, MentionRules};

use crate::SeriesError;
use crate::almanac::EntryRef;

/// Most marks one scan returns; far more than a chapter has names.
pub const MAX_NAME_MARKS: usize = 20_000;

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
/// of a chapter.
#[derive(uniffi::Object)]
pub struct NameScanner {
    entries: Vec<Entry>,
    rules: MentionRules,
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
}

#[uniffi::export]
impl NameScanner {
    /// Loads the almanac and the rules for names (`erwaehnungen` in `reihe.yml`) of the
    /// series folder at `path`. Writes nothing.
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
        Ok(Arc::new(Self {
            entries: folder.entries,
            rules,
        }))
    }

    /// The names in `text`, a chapter as the editor shows it, and the cards of their
    /// entries. Workshop, comments, code and front matter have none.
    #[must_use]
    pub fn scan(&self, text: String) -> RecognizedNames {
        if text.is_empty() || self.entries.is_empty() {
            return RecognizedNames {
                marks: Vec::new(),
                cards: Vec::new(),
            };
        }
        let mut mentions = Recognizer::new(&self.entries, &self.rules).mentions(&text);
        mentions.truncate(MAX_NAME_MARKS);
        self.names(&text, &mentions)
    }
}

impl NameScanner {
    fn names(&self, text: &str, mentions: &[Mention]) -> RecognizedNames {
        let mut units = Utf16Units::new(text);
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
                    entries: mention
                        .entries
                        .iter()
                        .map(|&at| entry_ref(&self.entries[at]))
                        .collect(),
                }
            })
            .collect();
        RecognizedNames { marks, cards }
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
