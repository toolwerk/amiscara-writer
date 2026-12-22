//! The findings of the checks, in one form for every check.

use std::fmt;
use std::path::PathBuf;

use writer_index::{EntryRef, MentionPlace};
use writer_model::{Message, Severity};

/// What a check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FindingKind {
    /// An age in the history does not fit the birth or the other ages.
    Age,
    /// A figure appears before its birth or after its death, or its dates of birth and
    /// death do not fit.
    Lifetime,
    /// A chapter or scene plays before what comes earlier in its book.
    Chronology,
    /// A chapter plays outside the story time of its book, or a scene outside that of its
    /// chapter.
    StoryFrame,
    /// A jump in time told at the start of a chapter or scene does not fit the days since
    /// what comes right before.
    TimeJump,
    /// A word of the text is almost a name of the almanac.
    NameVariant,
    /// A wiki-link leads to no entry but almost names one.
    LinkVariant,
    /// A word stands again within the distance the style rules allow.
    Repetition,
    /// A filler word of the style rules.
    Filler,
    /// A sentence is longer than the style rules allow.
    SentenceLength,
    /// The share of dialogue of a chapter is outside the bounds of the style rules.
    DialogueShare,
    /// A text that a rule of the author forbids.
    StyleRule,
    /// A quotation mark that is not the one the series writes at this place.
    Quotes,
    /// A dash, or a hyphen written for one, that is not the dash of the series.
    Dash,
    /// A place the recognition only suggests: several entries may be meant, or a name
    /// stands inside a word with hyphens.
    Mention,
    /// A decision in `pruefung/erwaehnungen.yml` that no longer finds its place.
    MentionOrphan,
}

impl FindingKind {
    /// Stable name of the kind, for example to remember a finding as intended.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            FindingKind::Age => "alter",
            FindingKind::Lifetime => "lebenszeit",
            FindingKind::Chronology => "chronologie",
            FindingKind::StoryFrame => "erzaehlzeit",
            FindingKind::TimeJump => "zeitsprung",
            FindingKind::NameVariant => "schreibweise",
            FindingKind::LinkVariant => "verweis",
            FindingKind::Repetition => "wortwiederholung",
            FindingKind::Filler => "fuellwort",
            FindingKind::SentenceLength => "satzlaenge",
            FindingKind::DialogueShare => "dialogquote",
            FindingKind::StyleRule => "stilregel",
            FindingKind::Quotes => "anfuehrungszeichen",
            FindingKind::Dash => "gedankenstrich",
            FindingKind::Mention => "erwaehnung",
            FindingKind::MentionOrphan => "erwaehnung-ohne-stelle",
        }
    }

    /// The check the kind comes from.
    #[must_use]
    pub fn origin(self) -> Origin {
        match self {
            FindingKind::Age | FindingKind::Lifetime => Origin::Consistency,
            FindingKind::Chronology | FindingKind::StoryFrame | FindingKind::TimeJump => {
                Origin::Time
            }
            FindingKind::NameVariant | FindingKind::LinkVariant => Origin::Names,
            FindingKind::Repetition
            | FindingKind::Filler
            | FindingKind::SentenceLength
            | FindingKind::DialogueShare
            | FindingKind::StyleRule => Origin::Style,
            FindingKind::Quotes | FindingKind::Dash => Origin::Typography,
            FindingKind::Mention | FindingKind::MentionOrphan => Origin::Mentions,
        }
    }
}

/// The check a finding comes from, as the list of findings groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Ages and lifetimes, see [`crate::consistency`].
    Consistency,
    /// The order of the story times and the time between them, see [`crate::time`].
    Time,
    /// Spellings close to the names of the almanac, see [`crate::names`].
    Names,
    /// The style rules of the series, see [`crate::style`].
    Style,
    /// The suggestions of the recognition of names, see [`crate::mentions`].
    Mentions,
    /// The quotation marks and the dash of the series, see [`crate::typography`].
    Typography,
}

impl Origin {
    /// Every check, in the order in which they run and share the room in the list.
    pub const ALL: [Origin; 6] = [
        Origin::Consistency,
        Origin::Time,
        Origin::Names,
        Origin::Style,
        Origin::Mentions,
        Origin::Typography,
    ];

    /// The check with the stable name `id` ([`Origin::id`]).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Origin> {
        Self::ALL.into_iter().find(|origin| origin.id() == id)
    }

    /// Stable name of the origin.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Origin::Consistency => "konsistenz",
            Origin::Time => "zeit",
            Origin::Names => "namen",
            Origin::Style => "stil",
            Origin::Mentions => "erwaehnungen",
            Origin::Typography => "typografie",
        }
    }

    /// The name for the author.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Origin::Consistency => "Konsistenz",
            Origin::Time => "Zeit",
            Origin::Names => "Namen",
            Origin::Style => "Stil",
            Origin::Mentions => "Erwähnungen",
            Origin::Typography => "Typografie",
        }
    }
}

/// What Writer proposes to settle a finding: a new text for one place of a line.
///
/// Without `column` the place is the age of a line of the history,
/// `- am <Datum> | Aussage | Wert | Quelle`: the proposal replaces the value `old` in line
/// `line` of the file of the finding with `new`. With `column` it is the text `old` that
/// starts at that column of line `line` of a chapter, a quotation mark or a dash. Either
/// way everything else stays. [`crate::review::apply_suggestion`] carries the proposal
/// out, only on the wish of the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// 1-based line in the file of the finding.
    pub line: usize,
    /// 1-based column in the line at which `old` starts, counted in characters; `None`
    /// for the age of a line of the history.
    pub column: Option<usize>,
    /// The text as it stands in the line.
    pub old: String,
    /// The text Writer proposes.
    pub new: String,
}

impl Suggestion {
    /// The proposal in German for the author.
    #[must_use]
    pub fn text(&self) -> String {
        match self.column {
            None => format!("Alter {} statt {} eintragen.", self.new, self.old),
            Some(_) => format!("{} statt {} schreiben.", self.new, self.old),
        }
    }
}

/// A place where the series contradicts itself or breaks its style rules, in German for
/// the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: FindingKind,
    /// Relative to the series folder.
    pub path: PathBuf,
    /// 1-based line in the file; `None` if the finding is about the file as a whole.
    pub line: Option<usize>,
    pub message: String,
    /// What Writer proposes; most findings have no proposal.
    pub suggestion: Option<Suggestion>,
    /// Of a finding of the check "Erwähnungen": the place and the entries it may mean.
    pub mention: Option<MentionFinding>,
}

/// A place the recognition only suggests, or a decision about one that no longer finds its
/// place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionFinding {
    pub place: MentionPlace,
    /// The entries the place may mean, as the recognition offers them; empty for a decision
    /// without its place.
    pub candidates: Vec<EntryRef>,
}

/// `pfad: Zeile 3: text`, without a line `pfad: text`, like a [`Message`].
impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Message {
            path: self.path.clone(),
            severity: Severity::Hint,
            line: self.line,
            column: None,
            field: None,
            message: self.message.clone(),
        }
        .fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_path_and_line() {
        let mut finding = Finding {
            kind: FindingKind::Age,
            path: PathBuf::from("almanach/figuren/merle.md"),
            line: Some(3),
            message: "Text.".to_owned(),
            suggestion: None,
            mention: None,
        };
        assert_eq!(
            finding.to_string(),
            "almanach/figuren/merle.md: Zeile 3: Text."
        );
        finding.line = None;
        assert_eq!(finding.to_string(), "almanach/figuren/merle.md: Text.");
        assert_eq!(FindingKind::Lifetime.id(), "lebenszeit");
        assert_eq!(FindingKind::StyleRule.id(), "stilregel");
        assert_eq!(FindingKind::Age.origin().label(), "Konsistenz");
        assert_eq!(Origin::Consistency.id(), "konsistenz");
        let mut suggestion = Suggestion {
            line: 3,
            column: None,
            old: "31".to_owned(),
            new: "35".to_owned(),
        };
        assert_eq!(suggestion.text(), "Alter 35 statt 31 eintragen.");
        suggestion.column = Some(7);
        assert_eq!(suggestion.text(), "35 statt 31 schreiben.");
        assert_eq!(FindingKind::Quotes.id(), "anfuehrungszeichen");
        assert_eq!(FindingKind::Dash.id(), "gedankenstrich");
        assert_eq!(FindingKind::Dash.origin(), Origin::Typography);
        assert_eq!(Origin::Typography.id(), "typografie");
        assert_eq!(Origin::Typography.label(), "Typografie");
        assert_eq!(FindingKind::Chronology.id(), "chronologie");
        assert_eq!(FindingKind::StoryFrame.id(), "erzaehlzeit");
        assert_eq!(FindingKind::TimeJump.id(), "zeitsprung");
        assert_eq!(FindingKind::TimeJump.origin(), Origin::Time);
        assert_eq!(Origin::from_id("zeit"), Some(Origin::Time));
        assert_eq!(Origin::Time.label(), "Zeit");
        assert_eq!(FindingKind::NameVariant.id(), "schreibweise");
        assert_eq!(FindingKind::LinkVariant.id(), "verweis");
        assert_eq!(FindingKind::LinkVariant.origin(), Origin::Names);
        assert_eq!(Origin::from_id("namen"), Some(Origin::Names));
        assert_eq!(Origin::Names.label(), "Namen");
        assert_eq!(FindingKind::Filler.origin(), Origin::Style);
        assert_eq!(Origin::Style.id(), "stil");
        assert_eq!(Origin::Style.label(), "Stil");
    }
}
