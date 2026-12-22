//! What the card of an entry says at the date of a scene: the age of a figure and what holds
//! after its history. The rules of the history stay in [`state_at`].

use crate::calendar::{Anchors, DateSpan};
use crate::entry::{Entry, EntryDetails};
use crate::folder::SeriesFolder;
use crate::history::{HistoryLine, StateLine, state_at};

/// What a card shows of an entry at a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardAt {
    /// The age of a figure as a whole line for the author: "Alter 31", "Alter 31 oder 32",
    /// "Alter 31 bis 33", "verstorben" or "noch nicht geboren". `None` for other kinds, a
    /// figure without a readable `geburt` or an age that cannot be worked out.
    pub age: Option<String>,
    /// What holds after the history, see [`state_at`].
    pub states: Vec<StateLine>,
}

/// What the card of `entry` shows at `on`, with its readable history `history` and the
/// anchors of [`SeriesFolder::anchors`]; `None` if it has neither an age nor a state there,
/// or if the series has no readable calendar.
///
/// The age counts only `geburt` and `tod`, not `alter_angabe`. Someone is dead at `on` if
/// `tod` surely lies before it, and not yet born if `geburt` surely lies after it; dates
/// with the same book (`Band <n>`) are the same point in time. Otherwise the age is as
/// sharp as both dates allow.
#[must_use]
pub fn card_at(
    folder: &SeriesFolder,
    entry: &Entry,
    history: &[HistoryLine],
    on: &DateSpan,
    anchors: &Anchors,
) -> Option<CardAt> {
    let calendar = folder.calendar.as_ref()?;
    let age = match &entry.details {
        EntryDetails::Figure(figure) => figure
            .birth
            .as_deref()
            .and_then(|birth| calendar.parse_date(birth, anchors).ok())
            .and_then(|birth| {
                let death = figure
                    .death
                    .as_deref()
                    .and_then(|death| calendar.parse_date(death, anchors).ok());
                if death.is_some_and(|death| !death.same_anchor(on) && death.last < on.first) {
                    return Some("verstorben".to_owned());
                }
                if !birth.same_anchor(on) && on.last < birth.first {
                    return Some("noch nicht geboren".to_owned());
                }
                let (min, max) = calendar.age_span(&birth, on).ok()?;
                Some(age_text(min, max))
            }),
        _ => None,
    };
    let states = state_at(history, on);
    (age.is_some() || !states.is_empty()).then_some(CardAt { age, states })
}

/// The age from `min` to `max` years as a line.
fn age_text(min: i64, max: i64) -> String {
    if min >= max {
        format!("Alter {min}")
    } else if max == min + 1 {
        format!("Alter {min} oder {max}")
    } else {
        format!("Alter {min} bis {max}")
    }
}

#[cfg(test)]
mod tests {
    use super::age_text;

    #[test]
    fn an_age_is_a_number_or_a_span() {
        assert_eq!(age_text(31, 31), "Alter 31");
        assert_eq!(age_text(31, 32), "Alter 31 oder 32");
        assert_eq!(age_text(31, 33), "Alter 31 bis 33");
    }
}
