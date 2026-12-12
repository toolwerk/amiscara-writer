//! The settings a series keeps in its `reihe.yml`, for the Mac app: the typography
//! rules and the calendar file.
//!
//! The rules stay in `writer_model::setting`; here the file is read, changed in the
//! lines of the setting and saved, never over a change from outside and never through
//! a link (`goals::set_goal`). Settings of the app itself are kept by the app on the
//! Mac and never in the series folder.

use std::path::PathBuf;

use writer_model::SERIES_FILE;

use crate::goals::{GoalFailure, set_goal};
use crate::{DashStyle, QuoteStyle, SeriesTypography};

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

impl From<SeriesTypography> for writer_model::Typography {
    fn from(typography: SeriesTypography) -> Self {
        Self {
            quotes: match typography.quotes {
                QuoteStyle::Off => writer_model::Quotes::Off,
                QuoteStyle::German => writer_model::Quotes::German,
                QuoteStyle::French => writer_model::Quotes::French,
                QuoteStyle::Swiss => writer_model::Quotes::Swiss,
            },
            dash: match typography.dash {
                DashStyle::Off => writer_model::Dash::Off,
                DashStyle::EnDash => writer_model::Dash::EnDash,
                DashStyle::EmDash => writer_model::Dash::EmDash,
            },
        }
    }
}

/// Sets `typografie` in the `reihe.yml` of the series folder at `series_path`. Changes
/// only the lines of the two rules.
///
/// # Errors
///
/// See [`SettingFailure`]; nothing is written then.
#[uniffi::export]
pub fn set_series_typography(
    series_path: String,
    typography: SeriesTypography,
) -> Result<(), SettingFailure> {
    let root = PathBuf::from(series_path);
    let typography = writer_model::Typography::from(typography);
    set_goal(&root, &[SERIES_FILE], |text| {
        writer_model::set_typography(text, typography)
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
    set_goal(&root, &[SERIES_FILE], |text| {
        writer_model::set_calendar(text, path.as_deref())
    })?;
    Ok(())
}
