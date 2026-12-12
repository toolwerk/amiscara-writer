//! The findings of the checks, in one form for every check.

use std::fmt;
use std::path::PathBuf;

use writer_model::{Message, Severity};

/// What a check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FindingKind {
    /// An age in the history does not fit the birth or the other ages.
    Age,
    /// A figure appears before its birth or after its death, or its dates of birth and
    /// death do not fit.
    Lifetime,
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
}

impl FindingKind {
    /// Stable name of the kind, for example to remember a finding as intended.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            FindingKind::Age => "alter",
            FindingKind::Lifetime => "lebenszeit",
            FindingKind::Repetition => "wortwiederholung",
            FindingKind::Filler => "fuellwort",
            FindingKind::SentenceLength => "satzlaenge",
            FindingKind::DialogueShare => "dialogquote",
            FindingKind::StyleRule => "stilregel",
        }
    }

    /// The check the kind comes from.
    #[must_use]
    pub fn origin(self) -> Origin {
        match self {
            FindingKind::Age | FindingKind::Lifetime => Origin::Consistency,
            FindingKind::Repetition
            | FindingKind::Filler
            | FindingKind::SentenceLength
            | FindingKind::DialogueShare
            | FindingKind::StyleRule => Origin::Style,
        }
    }
}

/// The check a finding comes from, as the list of findings groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Ages and lifetimes, see [`crate::consistency`].
    Consistency,
    /// The style rules of the series, see [`crate::style`].
    Style,
}

impl Origin {
    /// Stable name of the origin.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Origin::Consistency => "konsistenz",
            Origin::Style => "stil",
        }
    }

    /// The name for the author.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Origin::Consistency => "Konsistenz",
            Origin::Style => "Stil",
        }
    }
}

/// What Writer proposes to settle a finding: a new value for a line of the history.
///
/// The line is `- am <Datum> | Aussage | Wert | Quelle`; the proposal replaces the value
/// `old` in line `line` of the file of the finding with `new` and leaves everything else.
/// [`crate::review::apply_suggestion`] does that, only on the wish of the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// 1-based line in the file of the finding.
    pub line: usize,
    /// The value as it stands in the line.
    pub old: String,
    /// The value Writer proposes.
    pub new: String,
}

impl Suggestion {
    /// The proposal in German for the author.
    #[must_use]
    pub fn text(&self) -> String {
        format!("Alter {} statt {} eintragen.", self.new, self.old)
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
        let suggestion = Suggestion {
            line: 3,
            old: "31".to_owned(),
            new: "35".to_owned(),
        };
        assert_eq!(suggestion.text(), "Alter 35 statt 31 eintragen.");
        assert_eq!(FindingKind::Filler.origin(), Origin::Style);
        assert_eq!(Origin::Style.id(), "stil");
        assert_eq!(Origin::Style.label(), "Stil");
    }
}
