//! The writing log of a series: the words written per day, in the folder `schreibverlauf/`
//! of the series, one file for each device.
//!
//! A device writes only its own file `<id>.yml`; [`read_writing_log`] adds up all of them.
//! So two devices never write over each other when the folder is synchronized. The id is
//! random, says nothing about the device or its owner, and is another one in every series,
//! so two series do not show that they were written on the same device. The caller keeps it
//! and asks [`has_writing_log`] whether it belongs to the folder. A file counts only if its name
//! is an id and its content names the same one: a copy a synchronization puts beside it
//! after a conflict has another name and does not count twice.
//!
//! The folder may come from someone else: no link is followed, a file above
//! [`MAX_LOG_BYTES`] or one that is not understood is skipped and never written over.

use std::collections::BTreeMap;
use std::path::Path;

use writer_core::{DirEntryKind, OpenDir, OpenRefusal, WriteRefusal};
use yaml_rust2::Event;
use yaml_rust2::parser::Parser;

use crate::folder::{NotWritable, SERIES_FILE, check_writable};

/// The folder of the writing log in the series folder.
pub const LOG_FOLDER: &str = "schreibverlauf";

/// Largest file of one device; [`MAX_LOG_DAYS`] days take a fraction of it.
pub const MAX_LOG_BYTES: u64 = 64 * 1024;

/// Most files that are read; the own one always is.
pub const MAX_LOG_FILES: usize = 200;

/// Most days a device keeps; the oldest go when a new one comes.
pub const MAX_LOG_DAYS: usize = 400;

/// Balance of the words written per day, key `JJJJ-MM-TT`.
pub type LogDays = BTreeMap<String, i64>;

/// The writing log of all devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WritingLog {
    /// The words per day, all devices together.
    pub days: LogDays,
    /// The id of the last booking in the file of the own device, if there is one that is
    /// understood.
    pub last_booking: Option<String>,
}

/// Why the log was not read or nothing was booked. The file is as before then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    /// Device or booking is no id, or a day is no day.
    Input,
    /// There is no `reihe.yml` in the folder.
    NoSeries,
    /// The file of the device or its folder is there but is not what Writer wrote.
    NotUnderstood(String),
    /// The series folder or the folder of the log cannot be read right now.
    Read(String),
    /// Writing failed.
    Write(String),
}

impl std::fmt::Display for LogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input => f.write_str("Kennung oder Tag des Schreibverlaufs sind ungültig."),
            Self::NoSeries => f.write_str("Im Ordner liegt keine `reihe.yml`."),
            Self::NotUnderstood(reason) => write!(
                f,
                "Der Schreibverlauf dieses Geräts ist nicht lesbar und bleibt unverändert: {reason}"
            ),
            Self::Read(reason) => write!(f, "Der Schreibverlauf ist nicht lesbar: {reason}"),
            Self::Write(reason) => {
                write!(f, "Der Schreibverlauf wurde nicht gesichert: {reason}")
            }
        }
    }
}

impl std::error::Error for LogError {}

/// Whether `id` is an id of a device or a booking: 32 characters `0-9a-f`.
#[must_use]
pub fn is_log_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `day` has the form `JJJJ-MM-TT` with a month and day that can exist.
fn is_day(day: &str) -> bool {
    let bytes = day.as_bytes();
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = &bytes[range];
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0, |n, b| n * 10 + u32::from(b - b'0')))
    };
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && number(0..4).is_some()
        && number(5..7).is_some_and(|month| (1..=12).contains(&month))
        && number(8..10).is_some_and(|day| (1..=31).contains(&day))
}

/// Whether the series folder `root` holds a file of `device`, understood or not. If not,
/// another series may lie at the path by now, and the id must not go into it.
///
/// # Errors
///
/// [`LogError::Input`] if `device` is no id; [`LogError::NoSeries`] and [`LogError::Read`]
/// as in [`read_writing_log`].
pub fn has_writing_log(root: &Path, device: &str) -> Result<bool, LogError> {
    if !is_log_id(device) {
        return Err(LogError::Input);
    }
    let Some(folder) = open_log_folder(root)? else {
        return Ok(false);
    };
    folder
        .kind(&format!("{device}.yml"))
        .map(|kind| kind.is_some())
        .map_err(|e| LogError::Read(e.to_string()))
}

/// The file of one device.
#[derive(Debug, Default)]
struct DeviceLog {
    booking: Option<String>,
    days: LogDays,
}

/// Adds up the writing logs of all devices in the series folder `root`; `device` is the id
/// of the own one. A series without the folder has an empty log, and a file or folder that
/// is not understood is skipped.
///
/// # Errors
///
/// [`LogError::NoSeries`] and [`LogError::Read`]: the series is not there or not readable
/// right now, which says nothing about its log.
pub fn read_writing_log(root: &Path, device: &str) -> Result<WritingLog, LogError> {
    let mut log = WritingLog::default();
    let Some(folder) = open_log_folder(root)? else {
        return Ok(log);
    };
    let mut devices: Vec<String> = folder
        .entries()
        .map_err(|e| LogError::Read(e.to_string()))?
        .into_iter()
        .filter(|(_, kind)| *kind == DirEntryKind::File)
        .filter_map(|(name, _)| Some(name.strip_suffix(".yml")?.to_owned()))
        .filter(|id| is_log_id(id))
        .collect();
    // The own file first, so the limit never leaves it out.
    devices.sort_by(|a, b| (a != device, a).cmp(&(b != device, b)));
    for id in devices.iter().take(MAX_LOG_FILES) {
        let Ok(Some(file)) = read_device(&folder, id) else {
            continue;
        };
        for (day, words) in file.days {
            let sum = log.days.entry(day).or_default();
            *sum = sum.saturating_add(words);
        }
        if id == device {
            log.last_booking = file.booking;
        }
    }
    Ok(log)
}

/// Opens the folder of the logs in the series folder `root`; `None` if there is none, or a
/// link or file in its place. Not readable right now is an error: that says nothing.
fn open_log_folder(root: &Path) -> Result<Option<OpenDir>, LogError> {
    match open_series(root)?.folder(LOG_FOLDER) {
        Ok(folder) => Ok(Some(folder)),
        Err(OpenRefusal::Unreadable(e)) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(LogError::Read(e.to_string()))
        }
        Err(_) => Ok(None),
    }
}

/// Opens the series folder `root`. Another folder may lie at the path by now, e.g. the
/// empty place of a volume, so its `reihe.yml` must be there.
fn open_series(root: &Path) -> Result<OpenDir, LogError> {
    let series = OpenDir::below(root, Path::new("")).map_err(|_| LogError::NoSeries)?;
    match series.kind(SERIES_FILE) {
        Ok(Some(DirEntryKind::File | DirEntryKind::Link)) => Ok(series),
        _ => Err(LogError::NoSeries),
    }
}

/// Adds `days` to the file of `device` in the series folder `root` and creates it if
/// needed. `booking` names this step: if it is the last one the file knows, it was booked
/// before and nothing happens, so a step repeated after a crash never counts twice.
///
/// # Errors
///
/// See [`LogError`]; nothing is written then.
pub fn book_writing(
    root: &Path,
    device: &str,
    booking: &str,
    days: &LogDays,
) -> Result<(), LogError> {
    if !is_log_id(device) || !is_log_id(booking) || !days.keys().all(|day| is_day(day)) {
        return Err(LogError::Input);
    }
    let folder = open_series(root)?
        .create_folder(LOG_FOLDER, false)
        .map_err(|refusal| match refusal {
            WriteRefusal::Link => {
                LogError::NotUnderstood(format!("`{LOG_FOLDER}` ist eine Verknüpfung."))
            }
            WriteRefusal::NotPlainFile => {
                LogError::NotUnderstood(format!("`{LOG_FOLDER}` ist kein Ordner."))
            }
            WriteRefusal::Failed(e) => LogError::Write(e.to_string()),
        })?;
    let mut file = read_device(&folder, device)
        .map_err(LogError::NotUnderstood)?
        .unwrap_or_default();
    if file.booking.as_deref() == Some(booking) {
        return Ok(());
    }
    for (day, words) in days {
        let sum = file.days.entry(day.clone()).or_default();
        *sum = sum.saturating_add(*words);
    }
    while file.days.len() > MAX_LOG_DAYS {
        // Never a day booked just now while others are left: days in the future, from a
        // wrong clock or another hand, would push out today.
        let oldest = file.days.keys().find(|day| !days.contains_key(*day));
        match oldest.cloned() {
            Some(day) => drop(file.days.remove(&day)),
            None => drop(file.days.pop_first()),
        }
    }
    // Without the right to create files the file would be written in place, and a failure
    // midway would lose what no other place holds anymore. The file tried stays behind if
    // it cannot be removed: then it has to go first, or every attempt would leave one more.
    remove_tried(&folder).map_err(|e| LogError::Write(e.to_string()))?;
    check_writable(&folder, LOG_FOLDER).map_err(|refusal| match refusal {
        NotWritable::Create(e) | NotWritable::Remove { error: e, .. } => {
            LogError::Write(e.to_string())
        }
    })?;
    let text = written(device, booking, &file.days);
    folder
        .write(&format!("{device}.yml"), text.as_bytes())
        .map_err(|refusal| match refusal {
            WriteRefusal::Link => LogError::NotUnderstood("Sie ist eine Verknüpfung.".to_owned()),
            WriteRefusal::NotPlainFile => {
                LogError::NotUnderstood("Sie ist keine gewöhnliche Datei.".to_owned())
            }
            WriteRefusal::Failed(e) => LogError::Write(e.to_string()),
        })
}

/// Removes files [`check_writable`] left behind earlier.
fn remove_tried(folder: &OpenDir) -> std::io::Result<()> {
    let prefix = format!(".{LOG_FOLDER}-");
    for (name, kind) in folder.entries()? {
        if kind == DirEntryKind::File
            && name.starts_with(&prefix)
            && name.ends_with(".amiscara-tmp")
        {
            folder.remove_file(&name)?;
        }
    }
    Ok(())
}

/// The text of the file of `device`.
fn written(device: &str, booking: &str, days: &LogDays) -> String {
    let mut text = format!(
        "# Wörter je Tag, auf einem Gerät geschrieben. Writer pflegt diese Datei und schreibt sie neu.\nversion: 1\ngeraet: \"{device}\"\nbuchung: \"{booking}\"\n"
    );
    if days.is_empty() {
        text.push_str("tage: {}\n");
    } else {
        text.push_str("tage:\n");
    }
    for (day, words) in days {
        text.push_str(&format!("  \"{day}\": {words}\n"));
    }
    text
}

/// Reads the file of `device` in `folder`; `None` if there is none. The error is the
/// reason in German.
fn read_device(folder: &OpenDir, device: &str) -> Result<Option<DeviceLog>, String> {
    let bytes = match folder.read(&format!("{device}.yml"), MAX_LOG_BYTES) {
        Ok(bytes) => bytes,
        Err(OpenRefusal::Unreadable(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(OpenRefusal::Unreadable(e)) => return Err(e.to_string()),
        Err(OpenRefusal::Link) => return Err("Sie ist eine Verknüpfung.".to_owned()),
        Err(OpenRefusal::NotPlainFile) => {
            return Err("Sie ist keine gewöhnliche Datei.".to_owned());
        }
        Err(OpenRefusal::SecondName) => {
            return Err("Sie hat einen zweiten Namen (eine harte Verknüpfung).".to_owned());
        }
        Err(OpenRefusal::TooLarge) => {
            return Err(format!("Sie ist größer als {} KB.", MAX_LOG_BYTES / 1024));
        }
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| "Sie ist kein UTF-8.".to_owned())?;
    let log = parse(text, device).ok_or("Sie hat nicht die Form, in der Writer sie schreibt.")?;
    Ok(Some(log))
}

/// Reads the text of the file of `device`; `None` if it is not what Writer writes.
///
/// Read event by event and never built as a tree: an anchor, an alias or anything nested
/// deeper ends the reading at once, so a small file cannot grow without bound.
fn parse(text: &str, device: &str) -> Option<DeviceLog> {
    let mut parser = Parser::new_from_str(text);
    let mut next = || parser.next_token().ok().map(|(event, _)| event);
    // A plain text without anchor.
    let scalar = |event: Event| match event {
        Event::Scalar(value, _, 0, _) => Some(value),
        _ => None,
    };
    if next()? != Event::StreamStart
        || next()? != Event::DocumentStart
        || !matches!(next()?, Event::MappingStart(0, _))
    {
        return None;
    }
    let (mut version, mut owner, mut booking, mut days) = (None, None, None, None);
    loop {
        let key = match next()? {
            Event::MappingEnd => break,
            event => scalar(event)?,
        };
        let field = match key.as_str() {
            "version" => &mut version,
            "geraet" => &mut owner,
            "buchung" => &mut booking,
            "tage" if days.is_none() => {
                days = Some(parse_days(&mut next)?);
                continue;
            }
            // Never drop on writing what Writer does not understand.
            _ => return None,
        };
        if field.replace(scalar(next()?)?).is_some() {
            return None;
        }
    }
    if next()? != Event::DocumentEnd || next()? != Event::StreamEnd {
        return None;
    }
    if version? != "1" || owner? != device || !is_log_id(booking.as_deref()?) {
        return None;
    }
    Some(DeviceLog {
        booking,
        days: days?,
    })
}

/// The table `tage`: a day once, each with a whole number, at most [`MAX_LOG_DAYS`].
fn parse_days(next: &mut impl FnMut() -> Option<Event>) -> Option<LogDays> {
    let mut days = LogDays::new();
    if !matches!(next()?, Event::MappingStart(0, _)) {
        return None;
    }
    loop {
        let day = match next()? {
            Event::MappingEnd => return Some(days),
            Event::Scalar(day, _, 0, _) if is_day(&day) && days.len() < MAX_LOG_DAYS => day,
            _ => return None,
        };
        let Event::Scalar(words, _, 0, _) = next()? else {
            return None;
        };
        if days.insert(day, words.parse().ok()?).is_some() {
            return None;
        }
    }
}
