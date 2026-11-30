//! MCP clients with their tokens (`docs/mcp.md`, section Schutz): one
//! token per client, issued and revoked in the settings. The list lies in
//! `mcp-clients.json` of the data folder and holds only a SHA-256 hash of
//! each token; the token itself is shown once when it is issued and kept
//! nowhere. The server lets a request in only with a token of this list
//! and logs it under the name of the client.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::log::LogEntry;

/// File of the list inside the data folder.
pub const CLIENTS_FILE: &str = "mcp-clients.json";

/// Start of every token, so it can be recognised as one of this app.
pub const TOKEN_PREFIX: &str = "amw_";

/// A client as the settings show it, without its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    pub id: String,
    pub name: String,
    /// Local time in RFC 3339, as [`LogEntry::time`].
    pub created: String,
}

/// A client just issued, with its token in plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issued {
    pub client: ClientInfo,
    /// The token; it is not stored and can not be read again.
    pub token: String,
}

/// Why the list could not be read or changed.
#[derive(Debug)]
pub enum ClientsError {
    /// The file exists but cannot be read.
    Read(io::Error),
    /// The file is no list of clients.
    Invalid(String),
    /// The name is empty.
    EmptyName,
    /// A client with this name exists (upper and lower case alike).
    NameTaken(String),
    /// The file cannot be written.
    Write(io::Error),
    /// The system gave no random bytes.
    Random(String),
}

impl fmt::Display for ClientsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(e) => write!(f, "Die Liste der MCP-Clients lässt sich nicht lesen: {e}"),
            Self::Invalid(e) => write!(
                f,
                "Die Liste der MCP-Clients ({CLIENTS_FILE}) ist beschädigt: {e}"
            ),
            Self::EmptyName => f.write_str("Der Name des Clients fehlt."),
            Self::NameTaken(name) => write!(f, "Einen Client „{name}“ gibt es schon."),
            Self::Write(e) => write!(f, "Die Liste der MCP-Clients lässt sich nicht sichern: {e}"),
            Self::Random(e) => write!(f, "Es ließ sich kein Token erzeugen: {e}"),
        }
    }
}

impl std::error::Error for ClientsError {}

/// One entry of the file.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    id: String,
    name: String,
    created: String,
    /// SHA-256 of the token, lowercase hex.
    hash: String,
}

impl Stored {
    fn info(&self) -> ClientInfo {
        ClientInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            created: self.created.clone(),
        }
    }
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join(CLIENTS_FILE)
}

/// The entries of the file; without a file there are none.
fn load(data_dir: &Path) -> Result<Vec<Stored>, ClientsError> {
    let text = match fs::read_to_string(file(data_dir)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(ClientsError::Read(e)),
    };
    serde_json::from_str(&text).map_err(|e| ClientsError::Invalid(e.to_string()))
}

/// Writes the entries through a temporary file, so the server never reads
/// half a list. Only the user may read it.
fn store(data_dir: &Path, clients: &[Stored]) -> Result<(), ClientsError> {
    let mut text = serde_json::to_string_pretty(clients)
        .map_err(|e| ClientsError::Write(io::Error::other(e)))?;
    text.push('\n');
    fs::create_dir_all(data_dir).map_err(ClientsError::Write)?;
    let target = file(data_dir);
    let temp = data_dir.join(format!("{CLIENTS_FILE}.tmp"));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&temp)
        .and_then(|mut out| {
            out.write_all(text.as_bytes())?;
            out.sync_all()
        })
        .and_then(|()| restrict(&temp))
        .and_then(|()| fs::rename(&temp, &target));
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(ClientsError::Write(e));
    }
    Ok(())
}

/// Rights 0600 also for a temporary file left from before with others.
#[cfg(unix)]
fn restrict(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn restrict(_path: &Path) -> io::Result<()> {
    Ok(())
}

fn random_hex(bytes: usize) -> Result<String, ClientsError> {
    let mut buffer = vec![0_u8; bytes];
    getrandom::fill(&mut buffer).map_err(|e| ClientsError::Random(e.to_string()))?;
    Ok(hex(&buffer))
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// The clients in the order they were issued.
///
/// # Errors
///
/// [`ClientsError::Read`] or [`ClientsError::Invalid`].
pub fn list(data_dir: &Path) -> Result<Vec<ClientInfo>, ClientsError> {
    Ok(load(data_dir)?.iter().map(Stored::info).collect())
}

/// Issues a token for a new client `name` (trimmed).
///
/// # Errors
///
/// [`ClientsError::EmptyName`], [`ClientsError::NameTaken`], an unreadable
/// list, no random bytes or a list that cannot be written.
pub fn issue(data_dir: &Path, name: &str) -> Result<Issued, ClientsError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ClientsError::EmptyName);
    }
    let mut clients = load(data_dir)?;
    let lower = name.to_lowercase();
    if clients.iter().any(|c| c.name.to_lowercase() == lower) {
        return Err(ClientsError::NameTaken(name.to_owned()));
    }
    let token = format!("{TOKEN_PREFIX}{}", random_hex(32)?);
    let stored = Stored {
        id: random_hex(8)?,
        name: name.to_owned(),
        created: LogEntry::now(),
        hash: hash(&token),
    };
    let client = stored.info();
    clients.push(stored);
    store(data_dir, &clients)?;
    Ok(Issued { client, token })
}

/// Revokes the client `id`; the server refuses its token from the next
/// request on. `false` if there is no such client.
///
/// # Errors
///
/// An unreadable list or a list that cannot be written.
pub fn revoke(data_dir: &Path, id: &str) -> Result<bool, ClientsError> {
    let mut clients = load(data_dir)?;
    let before = clients.len();
    clients.retain(|c| c.id != id);
    if clients.len() == before {
        return Ok(false);
    }
    store(data_dir, &clients)?;
    Ok(true)
}

/// The name of the client `token` belongs to, `None` for an unknown or
/// revoked token. Reads the list anew for every call, so a revoke holds
/// at once.
///
/// # Errors
///
/// [`ClientsError::Read`] or [`ClientsError::Invalid`].
pub fn verify(data_dir: &Path, token: &str) -> Result<Option<String>, ClientsError> {
    let hash = hash(token);
    Ok(load(data_dir)?
        .into_iter()
        .find(|c| c.hash == hash)
        .map(|c| c.name))
}

#[cfg(test)]
mod tests {
    use super::{CLIENTS_FILE, ClientsError, TOKEN_PREFIX, issue, list, revoke, verify};
    use std::fs;

    #[test]
    fn issued_tokens_are_verified_until_revoked() {
        let dir = tempfile::tempdir().expect("temp dir");
        let data = dir.path().join("data");
        assert!(list(&data).expect("list").is_empty());
        assert_eq!(verify(&data, "amw_x").expect("verify"), None);

        let claude = issue(&data, "  Claude Code ").expect("issue");
        assert_eq!(claude.client.name, "Claude Code");
        assert!(claude.token.starts_with(TOKEN_PREFIX));
        assert!(claude.token.starts_with("amw_"));
        assert_eq!(claude.token.len(), TOKEN_PREFIX.len() + 64);
        assert_eq!(claude.client.id.len(), 16);
        let script = issue(&data, "Skript").expect("issue");
        assert_ne!(claude.token, script.token);

        let names: Vec<String> = list(&data)
            .expect("list")
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["Claude Code", "Skript"]);
        assert_eq!(
            verify(&data, &claude.token).expect("verify").as_deref(),
            Some("Claude Code")
        );
        assert_eq!(verify(&data, "amw_falsch").expect("verify"), None);

        assert!(revoke(&data, &claude.client.id).expect("revoke"));
        assert!(!revoke(&data, &claude.client.id).expect("revoke again"));
        assert_eq!(verify(&data, &claude.token).expect("verify"), None);
        assert_eq!(
            verify(&data, &script.token).expect("verify").as_deref(),
            Some("Skript")
        );
    }

    #[test]
    fn the_token_is_not_stored() {
        let dir = tempfile::tempdir().expect("temp dir");
        let issued = issue(dir.path(), "Claude Code").expect("issue");
        let text = fs::read_to_string(dir.path().join(CLIENTS_FILE)).expect("read");
        assert!(!text.contains(&issued.token), "{text}");
        assert!(
            !text.contains(&issued.token[TOKEN_PREFIX.len()..]),
            "{text}"
        );
        assert!(text.contains("Claude Code"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join(CLIENTS_FILE))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn names_must_be_given_and_unique() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(matches!(
            issue(dir.path(), "  "),
            Err(ClientsError::EmptyName)
        ));
        issue(dir.path(), "Claude Code").expect("issue");
        let err = issue(dir.path(), "claude code").expect_err("taken");
        assert!(matches!(err, ClientsError::NameTaken(_)), "{err:?}");
        assert!(err.to_string().contains("claude code"), "{err}");
        assert_eq!(list(dir.path()).expect("list").len(), 1);
    }

    #[test]
    fn a_broken_list_is_an_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join(CLIENTS_FILE), "kein JSON").expect("write");
        assert!(matches!(list(dir.path()), Err(ClientsError::Invalid(_))));
        assert!(matches!(
            verify(dir.path(), "amw_x"),
            Err(ClientsError::Invalid(_))
        ));
        assert!(matches!(
            issue(dir.path(), "Claude Code"),
            Err(ClientsError::Invalid(_))
        ));
        // The broken file stays for the human to look at.
        assert_eq!(
            fs::read_to_string(dir.path().join(CLIENTS_FILE)).expect("read"),
            "kein JSON"
        );
    }
}
