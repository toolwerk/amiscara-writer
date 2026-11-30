//! Log of every access by agents, as JSON Lines in `mcp-log/` of the data
//! folder, one file per local day (`2026-11-10.jsonl`). It holds who
//! accessed which path how, never contents.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDate, SecondsFormat};
use serde::{Deserialize, Serialize};
use writer_core::McpRight;

/// Folder of the log inside the data folder.
pub const LOG_DIR: &str = "mcp-log";

/// Log files older than this many days are removed when the app starts.
pub const KEEP_DAYS: u32 = 30;

/// One access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Local time in RFC 3339, e.g. `2026-11-10T10:42:13+01:00`.
    pub time: String,
    /// Name of the MCP client, e.g. `claude`.
    pub client: String,
    /// Name of the tool.
    pub tool: String,
    /// Path the tool asked for; `None` for tools without a path.
    pub path: Option<String>,
    /// Right the tool needs.
    #[serde(with = "right")]
    pub needed: McpRight,
    pub allowed: bool,
    /// Code of the denial (see [`crate::Denial::code`]), `None` if allowed.
    pub reason: Option<String>,
}

impl LogEntry {
    /// The current local time in the form of [`LogEntry::time`].
    #[must_use]
    pub fn now() -> String {
        Local::now().to_rfc3339_opts(SecondsFormat::Secs, false)
    }

    /// Local day of the entry, from its time.
    fn day(&self) -> NaiveDate {
        DateTime::parse_from_rfc3339(&self.time)
            .map_or_else(|_| Local::now().date_naive(), |time| time.date_naive())
    }
}

mod right {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use writer_core::McpRight;

    pub(super) fn serialize<S: Serializer>(right: &McpRight, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(right.as_str())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<McpRight, D::Error> {
        let text = String::deserialize(d)?;
        McpRight::parse(&text).ok_or_else(|| D::Error::custom(format!("unknown right {text}")))
    }
}

fn log_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(LOG_DIR)
}

/// Day of a log file from its name, `None` for other files.
fn day_of(name: &str) -> Option<NaiveDate> {
    let day = name.strip_suffix(".jsonl")?;
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// Log files with their day, newest first.
fn log_files(data_dir: &Path) -> io::Result<Vec<(NaiveDate, PathBuf)>> {
    let entries = match fs::read_dir(log_dir(data_dir)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files: Vec<(NaiveDate, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let day = day_of(entry.file_name().to_str()?)?;
            entry.path().is_file().then(|| (day, entry.path()))
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    Ok(files)
}

/// Appends `entry` to the file of its day, creating the folder if needed.
///
/// # Errors
///
/// If the folder or the file cannot be created or written.
pub fn append(data_dir: &Path, entry: &LogEntry) -> io::Result<()> {
    let dir = log_dir(data_dir);
    fs::create_dir_all(&dir)?;
    let mut line = serde_json::to_string(entry).map_err(io::Error::other)?;
    line.push('\n');
    let path = dir.join(format!("{}.jsonl", entry.day().format("%Y-%m-%d")));
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    // One write per line, so lines of parallel accesses do not mix.
    file.write_all(line.as_bytes())
}

/// The newest `limit` entries over all days, newest first. Lines that are
/// no entry are skipped; without a log there are none.
///
/// # Errors
///
/// If the folder or a file exists but cannot be read.
pub fn read_recent(data_dir: &Path, limit: usize) -> io::Result<Vec<LogEntry>> {
    let mut recent = Vec::new();
    for (_, path) in log_files(data_dir)? {
        if recent.len() >= limit {
            break;
        }
        // Lossy: a line cut off mid character only spoils itself.
        let bytes = fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes);
        recent.extend(
            text.lines()
                .rev()
                .filter_map(|line| serde_json::from_str::<LogEntry>(line).ok())
                .take(limit - recent.len()),
        );
    }
    Ok(recent)
}

/// Removes the log files of days more than `keep_days` before `today`.
/// Other files in the folder stay. Returns how many were removed.
///
/// # Errors
///
/// If the folder exists but cannot be read, or the first error removing a
/// file; the other old files are removed anyway.
pub fn prune(data_dir: &Path, today: NaiveDate, keep_days: u32) -> io::Result<usize> {
    let Some(oldest) = today.checked_sub_days(chrono::Days::new(u64::from(keep_days))) else {
        return Ok(0);
    };
    let mut removed = 0;
    let mut first_error = None;
    for (day, path) in log_files(data_dir)? {
        if day < oldest {
            match fs::remove_file(path) {
                Ok(()) => removed += 1,
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
    }
    first_error.map_or(Ok(removed), Err)
}

#[cfg(test)]
mod tests {
    use super::{KEEP_DAYS, LOG_DIR, LogEntry, append, prune, read_recent};
    use chrono::NaiveDate;
    use std::fs;
    use writer_core::McpRight;

    fn entry(time: &str, tool: &str) -> LogEntry {
        LogEntry {
            time: time.to_owned(),
            client: "claude".to_owned(),
            tool: tool.to_owned(),
            path: Some("/Users/a/Notizen/a.md".to_owned()),
            needed: McpRight::Read,
            allowed: true,
            reason: None,
        }
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("date")
    }

    #[test]
    fn entries_go_to_the_file_of_their_day() {
        let dir = tempfile::tempdir().expect("temp dir");
        append(dir.path(), &entry("2026-11-10T10:42:13+01:00", "lesen")).expect("append");
        append(dir.path(), &entry("2026-11-10T23:59:59+01:00", "suchen")).expect("append");
        append(dir.path(), &entry("2026-11-11T00:00:01+01:00", "lesen")).expect("append");
        let day1 =
            fs::read_to_string(dir.path().join(LOG_DIR).join("2026-11-10.jsonl")).expect("read");
        assert_eq!(day1.lines().count(), 2);
        assert_eq!(
            day1.lines().next().expect("line"),
            r#"{"time":"2026-11-10T10:42:13+01:00","client":"claude","tool":"lesen","path":"/Users/a/Notizen/a.md","needed":"read","allowed":true,"reason":null}"#
        );
        assert!(dir.path().join(LOG_DIR).join("2026-11-11.jsonl").is_file());
    }

    #[test]
    fn recent_entries_come_newest_first_over_all_days() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(read_recent(dir.path(), 10).expect("empty"), Vec::new());
        append(dir.path(), &entry("2026-11-09T09:00:00+01:00", "a")).expect("append");
        append(dir.path(), &entry("2026-11-10T09:00:00+01:00", "b")).expect("append");
        append(dir.path(), &entry("2026-11-10T10:00:00+01:00", "c")).expect("append");
        let tools = |limit| -> Vec<String> {
            read_recent(dir.path(), limit)
                .expect("read")
                .into_iter()
                .map(|e| e.tool)
                .collect()
        };
        assert_eq!(tools(10), ["c", "b", "a"]);
        assert_eq!(tools(2), ["c", "b"]);
        assert_eq!(tools(0), Vec::<String>::new());
    }

    #[test]
    fn broken_lines_and_other_files_are_skipped() {
        let dir = tempfile::tempdir().expect("temp dir");
        append(dir.path(), &entry("2026-11-10T09:00:00+01:00", "a")).expect("append");
        let log = dir.path().join(LOG_DIR);
        let file = log.join("2026-11-10.jsonl");
        let mut text = fs::read_to_string(&file).expect("read");
        text.push_str("{kaputt\n\n{\"time\":1}\n");
        let mut bytes = text.into_bytes();
        bytes.extend_from_slice(b"{\"time\":\"\xC3\n");
        fs::write(&file, bytes).expect("write");
        fs::write(log.join("notiz.txt"), "x").expect("write");
        fs::write(log.join("kein-datum.jsonl"), "x").expect("write");
        let read = read_recent(dir.path(), 10).expect("read");
        assert_eq!(read, vec![entry("2026-11-10T09:00:00+01:00", "a")]);
    }

    #[test]
    fn prune_removes_only_old_log_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log = dir.path().join(LOG_DIR);
        assert_eq!(
            prune(dir.path(), day("2026-11-10"), KEEP_DAYS).expect("none"),
            0
        );
        fs::create_dir_all(&log).expect("dir");
        for name in [
            "2026-10-10.jsonl",
            "2026-10-11.jsonl",
            "2026-11-10.jsonl",
            "2025-01-01.jsonl",
            "notiz.txt",
        ] {
            fs::write(log.join(name), "").expect("write");
        }
        assert_eq!(
            prune(dir.path(), day("2026-11-10"), KEEP_DAYS).expect("prune"),
            2
        );
        let mut left: Vec<String> = fs::read_dir(&log)
            .expect("dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["2026-10-11.jsonl", "2026-11-10.jsonl", "notiz.txt"]);
    }

    #[test]
    fn now_is_rfc3339() {
        let now = LogEntry::now();
        assert!(chrono::DateTime::parse_from_rfc3339(&now).is_ok(), "{now}");
    }
}
