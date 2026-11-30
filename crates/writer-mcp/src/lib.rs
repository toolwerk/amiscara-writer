//! MCP of Amiscara Writer (`docs/konzept.md`, section MCP-Server;
//! `docs/mcp.md`): the server with its tools ([`server`]), the documents
//! open in the editor with their suggestions ([`documents`]), changes of
//! agents to files waiting for the app ([`files`]), the rights
//! of agents per folder, the clients with their tokens ([`clients`]) and
//! the log of every access. Every tool calls
//! [`check_and_log`] before it touches a path.
//!
//! # Provenance
//!
//! Copied from Amiscara Edit
//! (<https://github.com/toolwerk/amiscara-edit>), `crates/edit-mcp`,
//! commit `e793f83921bf6d2112e4925eb064bed02e57cc7e`. References to
//! `docs/...` and to issue numbers in this crate mean that repository.

pub mod clients;
pub mod documents;
pub mod files;
pub mod log;
pub mod rights;
pub mod server;

use std::path::Path;

use writer_core::McpRight;

pub use clients::{ClientInfo, ClientsError, Issued};
pub use documents::{OpenDocuments, Stream, SuggestFailure, Summary};
pub use files::{FileChange, FileChangeKind, FileChanges, FileResult};
pub use log::{KEEP_DAYS, LogEntry, append, prune, read_recent};
pub use rights::{Access, AppFolders, Denial, Rights, normalize};
pub use server::{Config, Running, SharedWorkspace, StartError, Tools, start};

/// Checks an access of `client` with `tool` to `path` and logs it in
/// `data_dir`. If the log cannot be written, the access is denied with
/// [`Denial::LogFailed`]: no access without a log.
#[must_use]
pub fn check_and_log(
    rights: &Rights,
    data_dir: &Path,
    client: &str,
    tool: &str,
    path: &Path,
    needed: McpRight,
) -> Access {
    log_access(
        data_dir,
        client,
        tool,
        path,
        needed,
        rights.check(path, needed),
    )
}

/// Writes the result `access` of a check of `client` with `tool` to `path`
/// into the log in `data_dir`, like [`check_and_log`] for checks other than
/// [`Rights::check`] (such as [`Rights::check_tree`]).
#[must_use]
pub fn log_access(
    data_dir: &Path,
    client: &str,
    tool: &str,
    path: &Path,
    needed: McpRight,
    access: Access,
) -> Access {
    let entry = LogEntry {
        time: LogEntry::now(),
        client: client.to_owned(),
        tool: tool.to_owned(),
        path: Some(path.to_string_lossy().into_owned()),
        needed,
        allowed: access.is_allowed(),
        reason: match &access {
            Access::Allowed { .. } => None,
            Access::Denied(denial) => Some(denial.code().to_owned()),
        },
    };
    match append(data_dir, &entry) {
        Ok(()) => access,
        Err(_) => Access::Denied(Denial::LogFailed),
    }
}

/// Removes log files older than [`KEEP_DAYS`] days, counted from today.
///
/// # Errors
///
/// As [`prune`].
pub fn prune_now(data_dir: &Path) -> std::io::Result<usize> {
    prune(data_dir, chrono::Local::now().date_naive(), KEEP_DAYS)
}

#[cfg(test)]
mod tests {
    use super::{Access, AppFolders, Denial, Rights, check_and_log, read_recent};
    use std::fs;
    use writer_core::{McpFolder, McpRight};

    #[test]
    fn every_check_is_logged() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        let notes = root.join("notizen");
        fs::create_dir_all(&notes).expect("dir");
        let data = root.join("data");
        let app = AppFolders {
            config: root.join("config"),
            data: data.clone(),
            cache: root.join("cache"),
        };
        let rights = Rights::new(
            vec![McpFolder {
                path: notes.to_string_lossy().into_owned(),
                right: McpRight::Read,
            }],
            &app,
        );
        let file = notes.join("a.md");
        assert!(
            check_and_log(&rights, &data, "claude", "lesen", &file, McpRight::Read).is_allowed()
        );
        let denied = check_and_log(
            &rights,
            &data,
            "claude",
            "vorschlagen",
            &file,
            McpRight::Suggest,
        );
        assert!(matches!(denied, Access::Denied(Denial::TooLow { .. })));
        let outside = root.join("anderes.md");
        assert_eq!(
            check_and_log(&rights, &data, "codex", "lesen", &outside, McpRight::Read),
            Access::Denied(Denial::NoRule)
        );

        let log = read_recent(&data, 10).expect("read");
        assert_eq!(log.len(), 3);
        assert_eq!(log[0].client, "codex");
        assert_eq!(log[0].reason.as_deref(), Some("no-rule"));
        assert_eq!(log[1].tool, "vorschlagen");
        assert_eq!(log[1].needed, McpRight::Suggest);
        assert!(!log[1].allowed);
        assert_eq!(log[1].reason.as_deref(), Some("too-low"));
        assert_eq!(
            log[2].path.as_deref(),
            Some(file.to_string_lossy().as_ref())
        );
        assert!(log[2].allowed);
        assert_eq!(log[2].reason, None);
    }

    #[test]
    fn an_unwritable_log_denies_the_access() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        let notes = root.join("notizen");
        fs::create_dir_all(&notes).expect("dir");
        // A file where the data folder belongs: the log cannot be created.
        let data = root.join("data");
        fs::write(&data, "kein Ordner").expect("write");
        let app = AppFolders {
            config: root.join("config"),
            data: data.clone(),
            cache: root.join("cache"),
        };
        let rights = Rights::new(
            vec![McpFolder {
                path: notes.to_string_lossy().into_owned(),
                right: McpRight::Manage,
            }],
            &app,
        );
        assert_eq!(
            check_and_log(
                &rights,
                &data,
                "claude",
                "lesen",
                &notes.join("a.md"),
                McpRight::Read
            ),
            Access::Denied(Denial::LogFailed)
        );
    }
}
