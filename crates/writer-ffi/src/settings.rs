//! The settings a series keeps in its `reihe.yml`, for the Mac app: the typography
//! rules, the calendar file and the words never offered as a new name.
//!
//! The rules stay in `writer_model::setting`; here the file is read, changed in the
//! lines of the setting and saved, never over a change from outside and never through
//! a link (`goals::change_file`). Settings of the app itself are kept by the app on the
//! Mac and never in the series folder.

use std::path::PathBuf;

use writer_model::SERIES_FILE;

use crate::goals::{GoalFailure, change_file};
use crate::{DashStyle, QuoteStyle};

/// Why a setting of a series was not changed. Nothing was written then.
///
/// Flat: in Swift every case carries `message`, the German text for the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum SettingFailure {
    /// `reihe.yml` is missing, a link, too large or cannot be read.
    Read { reason: String },
    /// `reihe.yml` is written in a way Writer does not change, or the value is refused.
    Refused { reason: String },
    /// `reihe.yml` changed on disk while the setting was changed.
    ChangedOnDisk,
    /// `reihe.yml` cannot be written.
    Write { reason: String },
}

impl std::fmt::Display for SettingFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read { reason } => {
                write!(f, "Die Einstellung wurde nicht geändert: {reason}")
            }
            Self::Refused { reason } => f.write_str(reason),
            Self::ChangedOnDisk => f.write_str(
                "Die Datei wurde inzwischen von außen geändert, die Einstellung wurde nicht geändert. Bitte noch einmal versuchen.",
            ),
            Self::Write { reason } => {
                write!(f, "Die Einstellung wurde nicht gesichert: {reason}")
            }
        }
    }
}

impl std::error::Error for SettingFailure {}

impl From<GoalFailure> for SettingFailure {
    fn from(failure: GoalFailure) -> Self {
        match failure {
            GoalFailure::Read { reason } => Self::Read { reason },
            // `NoBook` cannot happen for `reihe.yml`; its text would still be shown.
            GoalFailure::NoBook => Self::Refused {
                reason: failure.to_string(),
            },
            GoalFailure::Refused { reason } => Self::Refused { reason },
            GoalFailure::ChangedOnDisk => Self::ChangedOnDisk,
            GoalFailure::Write { reason } => Self::Write { reason },
        }
    }
}

impl From<QuoteStyle> for writer_model::Quotes {
    fn from(quotes: QuoteStyle) -> Self {
        match quotes {
            QuoteStyle::Off => Self::Off,
            QuoteStyle::German => Self::German,
            QuoteStyle::French => Self::French,
            QuoteStyle::Swiss => Self::Swiss,
        }
    }
}

impl From<DashStyle> for writer_model::Dash {
    fn from(dash: DashStyle) -> Self {
        match dash {
            DashStyle::Off => Self::Off,
            DashStyle::EnDash => Self::EnDash,
            DashStyle::EmDash => Self::EmDash,
        }
    }
}

/// Sets rules of `typografie` in the `reihe.yml` of the series folder at `series_path`.
/// A rule given as `None` keeps its line as the file has it at this moment, so a change
/// made outside meanwhile is not written back. Changes only the lines of the rules set.
///
/// # Errors
///
/// See [`SettingFailure`]; nothing is written then.
#[uniffi::export]
pub fn set_series_typography(
    series_path: String,
    quotes: Option<QuoteStyle>,
    dash: Option<DashStyle>,
) -> Result<(), SettingFailure> {
    let root = PathBuf::from(series_path);
    let quotes = quotes.map(writer_model::Quotes::from);
    let dash = dash.map(writer_model::Dash::from);
    change_file(&root, &[SERIES_FILE], |text| {
        writer_model::set_typography_rules(text, quotes, dash)
    })?;
    Ok(())
}

/// Sets `kalender` in the `reihe.yml` of the series folder at `series_path` to `path`,
/// relative to the series folder; `None` removes it, so the Gregorian calendar applies.
/// Changes only that line. Whether the file exists and reads as a calendar is said by
/// the messages of the series after loading it again.
///
/// # Errors
///
/// See [`SettingFailure`]; nothing is written then. A path that could leave the series
/// folder is refused.
#[uniffi::export]
pub fn set_series_calendar(
    series_path: String,
    path: Option<String>,
) -> Result<(), SettingFailure> {
    let root = PathBuf::from(series_path);
    change_file(&root, &[SERIES_FILE], |text| {
        writer_model::set_calendar(text, path.as_deref())
    })?;
    Ok(())
}

/// Adds `word` to `erwaehnungen.ignoriert` in the `reihe.yml` of the series folder at
/// `series_path`, so that it is never offered as a new name: "Ignorieren" at a new name.
/// As a mention of an entry it still counts. Changes only the lines of that list; a word
/// the list has already changes nothing.
///
/// # Errors
///
/// See [`SettingFailure`]; nothing is written then. A text that is not a single word is
/// refused.
#[uniffi::export]
pub fn add_series_ignored_name(series_path: String, word: String) -> Result<(), SettingFailure> {
    let root = PathBuf::from(series_path);
    change_file(&root, &[SERIES_FILE], |text| {
        writer_model::add_ignored_name(text, &word)
    })?;
    Ok(())
}
