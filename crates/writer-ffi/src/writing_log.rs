//! The writing log for the Mac app: the words written per day, in the folder
//! `schreibverlauf/` of the series, one file for each device.
//!
//! The rules stay in `writer_model::writing_log`.

use std::collections::HashMap;
use std::path::Path;

use writer_model::LogError;

/// The words written in a series, all devices together.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SeriesWritingLog {
    /// Balance of the words per day, key `JJJJ-MM-TT`.
    pub days: HashMap<String, i64>,
    /// The id of the last booking in the file of the own device.
    pub last_booking: Option<String>,
}

/// Why the log was not read or nothing was booked. The file is as before then.
///
/// Flat: in Swift every case carries `message`, the German text for the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum WritingLogFailure {
    /// Device or booking is no id, or a day is no day.
    Input { reason: String },
    /// There is no `reihe.yml` in the folder.
    NoSeries { reason: String },
    /// The file of the device or its folder is not what Writer wrote.
    NotUnderstood { reason: String },
    /// The folder cannot be read right now.
    Read { reason: String },
    /// Writing failed.
    Write { reason: String },
}

impl std::fmt::Display for WritingLogFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input { reason }
            | Self::NoSeries { reason }
            | Self::NotUnderstood { reason }
            | Self::Read { reason }
            | Self::Write { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for WritingLogFailure {}

impl From<LogError> for WritingLogFailure {
    fn from(err: LogError) -> Self {
        let reason = err.to_string();
        match err {
            LogError::Input => Self::Input { reason },
            LogError::NoSeries => Self::NoSeries { reason },
            LogError::NotUnderstood(_) => Self::NotUnderstood { reason },
            LogError::Read(_) => Self::Read { reason },
            LogError::Write(_) => Self::Write { reason },
        }
    }
}

/// Adds up the writing logs of all devices in the series folder at `path`; `device` is
/// the id of the own one. A file that is not understood counts nothing.
///
/// # Errors
///
/// [`WritingLogFailure::NoSeries`] and [`WritingLogFailure::Read`] if the series is not
/// there or not readable right now.
#[uniffi::export]
pub fn read_writing_log(
    path: String,
    device: String,
) -> Result<SeriesWritingLog, WritingLogFailure> {
    let log = writer_model::read_writing_log(Path::new(&path), &device)?;
    Ok(SeriesWritingLog {
        days: log.days.into_iter().collect(),
        last_booking: log.last_booking,
    })
}

/// Whether the series folder at `path` holds a file of `device`, understood or not.
///
/// # Errors
///
/// [`WritingLogFailure::Input`], [`WritingLogFailure::NoSeries`] and
/// [`WritingLogFailure::Read`]: nothing is known then.
#[uniffi::export]
pub fn has_writing_log(path: String, device: String) -> Result<bool, WritingLogFailure> {
    Ok(writer_model::has_writing_log(Path::new(&path), &device)?)
}

/// Adds `days` to the file of `device` in the series folder at `path`. The same `booking`
/// twice in a row counts once.
///
/// # Errors
///
/// See [`WritingLogFailure`]; nothing is written then.
#[uniffi::export]
pub fn book_writing(
    path: String,
    device: String,
    booking: String,
    days: HashMap<String, i64>,
) -> Result<(), WritingLogFailure> {
    let days = days.into_iter().collect();
    Ok(writer_model::book_writing(
        Path::new(&path),
        &device,
        &booking,
        &days,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn books_once_and_says_why_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().to_str().expect("path").to_owned();
        let (device, booking) = ("a".repeat(32), "b".repeat(32));
        let days = HashMap::from([("2026-12-21".to_owned(), 7)]);
        let book = || book_writing(path.clone(), device.clone(), booking.clone(), days.clone());
        let failure = book().expect_err("no series");
        assert_eq!(failure.to_string(), "Im Ordner liegt keine `reihe.yml`.");

        std::fs::write(dir.path().join("reihe.yml"), "titel: Test\n").expect("reihe.yml");
        book().expect("booked");
        book().expect("booked before");
        assert_eq!(has_writing_log(path.clone(), device.clone()), Ok(true));
        assert_eq!(has_writing_log(path.clone(), booking.clone()), Ok(false));
        assert_eq!(
            read_writing_log(path.clone(), device.clone()),
            Ok(SeriesWritingLog {
                days: days.clone(),
                last_booking: Some(booking.clone())
            })
        );
    }
}
