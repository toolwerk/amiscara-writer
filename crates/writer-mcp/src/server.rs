//! The MCP server of the app (`docs/konzept.md`, section MCP-Server;
//! `docs/mcp.md`): Streamable HTTP on `127.0.0.1`, path `/mcp`, with the
//! tools `list_documents`, `read_document`, `suggest_edit`,
//! `search_workspace`, `create_file` and `rename_file`. Every tool checks
//! the rights per folder and writes the log ([`crate::check_and_log`]); a
//! denied access comes back to the agent as a tool error.
//!
//! Only requests from this computer with a token get in: the server
//! listens on `127.0.0.1` only and refuses every request with an `Origin`
//! header (a page in a browser) or a `Host` other than `127.0.0.1:<port>`
//! or `localhost:<port>` (DNS rebinding) with 403. Every request then needs
//! `Authorization: Bearer <token>` with a token of [`crate::clients`];
//! without one it gets 401 and goes into the log. The log and the
//! suggestions name the client of the token, not the name a client gives
//! itself, because any program can choose that freely.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{RoleServer, ServerHandler, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use writer_core::{AiRule, McpRight};
use writer_workspace::{SearchQuery, Workspace};

use crate::clients;
use crate::documents::OpenDocuments;
use crate::files::{FileChangeKind, FileChanges};
use crate::log::{LogEntry, append};
use crate::rights::{Access, AppFolders, Denial, Rights};
use crate::{check_and_log, log_access};

/// Path of the MCP endpoint.
pub const ENDPOINT: &str = "/mcp";

/// Files larger than this are not read for an agent.
pub const MAX_READ_BYTES: u64 = 32 * 1024 * 1024;

/// Most hits `search_workspace` returns at once.
pub const MAX_SEARCH_LIMIT: usize = 200;

/// Hits `search_workspace` returns without `limit`.
pub const DEFAULT_SEARCH_LIMIT: usize = 50;

/// Code in the log for `search_workspace` without an open folder.
pub const NO_WORKSPACE: &str = "no-workspace";

/// Code in the log when `settings.toml` cannot be read.
pub const SETTINGS_INVALID: &str = "settings-invalid";

/// How long a client allowed to manage files waits for the app to carry
/// out its change.
pub const DIRECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Code in the log for a request without a valid token.
pub const NO_TOKEN: &str = "no-token";

/// Code in the log when the list of clients cannot be read.
pub const CLIENTS_INVALID: &str = "clients-invalid";

/// Client name in the log when no token names one.
pub const UNKNOWN_CLIENT: &str = "unbekannt";

/// Tool name in the log for a request refused before any tool.
pub const CONNECT: &str = "connect";

/// Name of the client whose token a request carries; the guard puts it
/// into the extensions of the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientName(pub String);

/// The open workspace, shared with the shell; `None` without one.
pub type SharedWorkspace = Arc<Mutex<Option<Workspace>>>;

/// What the server needs from the shell.
#[derive(Debug, Clone)]
pub struct Config {
    /// Port on `127.0.0.1`; 0 takes a free one ([`Running::port`]).
    pub port: u16,
    /// Folders of the app: the settings with the rights lie in `config`,
    /// the log in `data`.
    pub app: AppFolders,
}

/// Why the server did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The port could not be bound, usually because another program has it.
    Bind { port: u16, message: String },
    /// The thread or runtime of the server could not be started.
    Runtime(String),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bind { port, message } => write!(
                f,
                "Port {port} ist belegt oder nicht nutzbar ({message}), der MCP-Server ist aus."
            ),
            Self::Runtime(message) => {
                write!(f, "Der MCP-Server ließ sich nicht starten: {message}")
            }
        }
    }
}

impl std::error::Error for StartError {}

/// The running server. Dropping it stops the server.
#[derive(Debug)]
pub struct Running {
    port: u16,
    stop: CancellationToken,
}

impl Running {
    /// The port the server listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Address for MCP clients, e.g. `http://127.0.0.1:47322/mcp`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}{ENDPOINT}", self.port)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Starts the server on its own thread with its own runtime. The port is
/// bound before this returns, so a taken port is an error here.
///
/// # Errors
///
/// [`StartError::Bind`] if the port cannot be bound, [`StartError::Runtime`]
/// if the runtime or thread cannot be started.
pub fn start(
    config: Config,
    docs: OpenDocuments,
    workspace: SharedWorkspace,
    files: FileChanges,
) -> Result<Running, StartError> {
    let bind_error = |e: std::io::Error| StartError::Bind {
        port: config.port,
        message: e.to_string(),
    };
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))
        .map_err(bind_error)?;
    listener.set_nonblocking(true).map_err(bind_error)?;
    let port = listener.local_addr().map_err(bind_error)?.port();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("amiscara-writer-mcp")
        .enable_all()
        .build()
        .map_err(|e| StartError::Runtime(e.to_string()))?;
    let stop = CancellationToken::new();
    let tools = Tools {
        app: config.app,
        docs,
        workspace,
        files,
        answer_timeout: DIRECT_TIMEOUT,
    };
    let app = router(tools, port, stop.child_token());
    let listener = {
        let _context = runtime.enter();
        tokio::net::TcpListener::from_std(listener).map_err(bind_error)?
    };
    let token = stop.clone();
    thread::Builder::new()
        .name("amiscara-writer-mcp".to_owned())
        .spawn(move || {
            runtime.block_on(async move {
                let serve = axum::serve(listener, app)
                    .with_graceful_shutdown(token.clone().cancelled_owned());
                // Open streams of clients would hold a graceful stop forever.
                tokio::select! {
                    _ = serve => {}
                    () = async {
                        token.cancelled().await;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    } => {}
                }
            });
        })
        .map_err(|e| StartError::Runtime(e.to_string()))?;
    Ok(Running { port, stop })
}

/// What the guard needs: the port for `Host`, the data folder for the
/// clients and the log.
#[derive(Debug, Clone)]
struct GuardState {
    port: u16,
    data: PathBuf,
}

/// The HTTP routes: the MCP endpoint behind the check of `Origin`, `Host`
/// and the token.
fn router(tools: Tools, port: u16, stop: CancellationToken) -> Router {
    let guard_state = GuardState {
        port,
        data: tools.app.data.clone(),
    };
    let tools = Arc::new(tools);
    let service: StreamableHttpService<McpHandler, LocalSessionManager> =
        StreamableHttpService::new(
            move || Ok(McpHandler::new(Arc::clone(&tools))),
            Arc::default(),
            StreamableHttpServerConfig::default()
                .with_allowed_hosts([format!("127.0.0.1:{port}"), format!("localhost:{port}")])
                .with_cancellation_token(stop),
        );
    Router::new()
        .nest_service(ENDPOINT, service)
        // Only on the endpoint: probes of other paths (OAuth discovery)
        // get 404 and stay out of the log.
        .route_layer(middleware::from_fn_with_state(guard_state, guard))
}

/// Refuses requests from a browser (`Origin`) and with a foreign `Host`
/// with 403, requests without a valid token with 401. A valid token puts
/// [`ClientName`] into the request.
async fn guard(State(state): State<GuardState>, mut request: Request, next: Next) -> Response {
    if !allowed(&request, state.port) {
        return (
            StatusCode::FORBIDDEN,
            "Zugriff nur von diesem Rechner ohne Browser.\n",
        )
            .into_response();
    }
    let token = bearer(&request);
    let data = state.data.clone();
    let checked = tokio::task::spawn_blocking(move || {
        let found = match token {
            Some(token) => clients::verify(&data, &token).map_err(|_| CLIENTS_INVALID),
            None => Ok(None),
        };
        if let Ok(Some(name)) = found {
            return Some(name);
        }
        let entry = LogEntry {
            time: LogEntry::now(),
            client: UNKNOWN_CLIENT.to_owned(),
            tool: CONNECT.to_owned(),
            path: None,
            needed: McpRight::Read,
            allowed: false,
            reason: Some(found.err().unwrap_or(NO_TOKEN).to_owned()),
        };
        // Refused either way; a log that cannot be written changes nothing.
        let _ = append(&data, &entry);
        None
    })
    .await
    .ok()
    .flatten();
    let Some(name) = checked else {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "Kein gültiges Token. Ein Token für diesen Client stellt Amiscara Writer unter Einstellungen > Agenten aus.\n",
        )
            .into_response();
    };
    request.extensions_mut().insert(ClientName(name));
    next.run(request).await
}

/// The token of exactly one `Authorization: Bearer <token>` header.
fn bearer(request: &Request) -> Option<String> {
    let mut values = request.headers().get_all(header::AUTHORIZATION).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return None;
    };
    let value = value.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then(|| token.to_owned())
}

fn allowed(request: &Request, port: u16) -> bool {
    let headers = request.headers();
    if headers.contains_key(header::ORIGIN) {
        return false;
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return false;
    };
    let Ok(host) = host.to_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

/// A document in the answer of `list_documents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedDocument {
    pub path: String,
    pub name: String,
    /// Open suggestions over it.
    pub suggestions: usize,
}

/// A hit in the answer of `search_workspace`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundLine {
    /// Absolute path.
    pub path: String,
    /// Line number, from 1.
    pub line: usize,
    pub line_text: String,
    /// Start and end of the hit within `line_text`, UTF-16 units.
    pub start: usize,
    pub end: usize,
}

/// Answer of `search_workspace`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchAnswer {
    pub hits: Vec<FoundLine>,
    /// More hits than `limit` exist.
    pub truncated: bool,
}

/// The tools without the protocol: each call gets the name of the client
/// and returns the text for the agent, `Err` as a tool error.
#[derive(Debug, Clone)]
pub struct Tools {
    pub app: AppFolders,
    pub docs: OpenDocuments,
    pub workspace: SharedWorkspace,
    /// Changes of files waiting for the app.
    pub files: FileChanges,
    /// How long a direct change waits for the app ([`DIRECT_TIMEOUT`]).
    pub answer_timeout: Duration,
}

impl Tools {
    /// Read anew for every call, so a change in the settings holds at
    /// once. Settings that cannot be read lock every folder: the call is
    /// logged with [`SETTINGS_INVALID`] and the agent learns why.
    fn rights(&self, client: &str, tool: &str, path: Option<&Path>) -> Result<Rights, String> {
        Rights::load(&self.app.config, &self.app).map_err(|e| {
            let logged = self.log_call(client, tool, path, Some(SETTINGS_INVALID));
            logged.err().unwrap_or_else(|| {
                let reason = e.to_string().replace('\n', " ");
                format!(
                    "{}. Bis die Datei korrigiert ist, sind alle Ordner gesperrt. ({SETTINGS_INVALID})",
                    reason.trim_end().trim_end_matches('.')
                )
            })
        })
    }

    fn check(
        &self,
        rights: &Rights,
        client: &str,
        tool: &str,
        path: &Path,
        needed: McpRight,
    ) -> Result<(), String> {
        granted(
            check_and_log(rights, &self.app.data, client, tool, path, needed),
            needed,
        )
    }

    /// Like [`Tools::check`] for a folder with everything below it
    /// ([`Rights::check_tree`]).
    fn check_tree(
        &self,
        rights: &Rights,
        client: &str,
        tool: &str,
        path: &Path,
        needed: McpRight,
    ) -> Result<(), String> {
        let access = rights.check_tree(path, needed);
        granted(
            log_access(&self.app.data, client, tool, path, needed, access),
            needed,
        )
    }

    /// The open workspace; without one the call of `tool` is logged with
    /// [`NO_WORKSPACE`] and refused.
    fn open_workspace(&self, client: &str, tool: &str) -> Result<Workspace, String> {
        let workspace = self
            .workspace
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(workspace) = workspace else {
            self.log_call(client, tool, None, Some(NO_WORKSPACE))?;
            return Err("Kein Ordner geöffnet.".to_owned());
        };
        Ok(workspace)
    }

    /// Logs a call that checks no single path: allowed without `reason`,
    /// denied with it.
    fn log_call(
        &self,
        client: &str,
        tool: &str,
        path: Option<&Path>,
        reason: Option<&str>,
    ) -> Result<(), String> {
        let entry = LogEntry {
            time: LogEntry::now(),
            client: client.to_owned(),
            tool: tool.to_owned(),
            path: path.map(|p| p.to_string_lossy().into_owned()),
            needed: McpRight::Read,
            allowed: reason.is_none(),
            reason: reason.map(str::to_owned),
        };
        append(&self.app.data, &entry).map_err(|_| denial_text(&Denial::LogFailed, McpRight::Read))
    }

    /// `list_documents`: the open documents the client may read.
    ///
    /// # Errors
    ///
    /// Only if the answer cannot be written as JSON.
    pub fn list_documents(&self, client: &str) -> Result<String, String> {
        let rights = self.rights(client, "list_documents", None)?;
        let open = self.docs.list();
        if open.is_empty() {
            // No document to check: the call itself goes into the log.
            self.log_call(client, "list_documents", None, None)?;
        }
        let mut readable = Vec::new();
        for path in open {
            match check_and_log(
                &rights,
                &self.app.data,
                client,
                "list_documents",
                &path,
                McpRight::Read,
            ) {
                Access::Allowed { .. } => readable.push(path),
                Access::Denied(Denial::LogFailed) => {
                    return Err(denial_text(&Denial::LogFailed, McpRight::Read));
                }
                Access::Denied(_) => {}
            }
        }
        let listed: Vec<ListedDocument> = readable
            .into_iter()
            .map(|path| ListedDocument {
                suggestions: self.docs.summary(&path).count,
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        to_json(&listed)
    }

    /// `read_document`: the text of `path`, for an open document as the
    /// editor shows it (also unsaved).
    ///
    /// # Errors
    ///
    /// Denied access, a file that is too large, missing or no text.
    pub fn read_document(&self, client: &str, path: &str) -> Result<String, String> {
        let path = PathBuf::from(path);
        self.check(
            &self.rights(client, "read_document", Some(&path))?,
            client,
            "read_document",
            &path,
            McpRight::Read,
        )?;
        if let Some(text) = self.docs.text(&path) {
            return Ok(text);
        }
        // Read what the rights were checked for, not a link swapped since.
        let path = crate::rights::normalize(&path).unwrap_or(path);
        let size = fs::metadata(&path)
            .map_err(|e| format!("Die Datei lässt sich nicht lesen: {e}"))?
            .len();
        if size > MAX_READ_BYTES {
            return Err(format!(
                "Die Datei ist größer als {} MiB und wird nicht gelesen.",
                MAX_READ_BYTES / 1024 / 1024
            ));
        }
        writer_core::Document::open(&path)
            .map(|doc| doc.text())
            .map_err(|e| e.to_string())
    }

    /// `suggest_edit`: a suggestion to replace `old` by `new` in the open
    /// document `path`. Also with the right to write it stays a
    /// suggestion; the file is not touched.
    ///
    /// # Errors
    ///
    /// Denied access, a document that is not open, `old` not exactly once.
    pub fn suggest_edit(
        &self,
        client: &str,
        path: &str,
        old: &str,
        new: &str,
    ) -> Result<String, String> {
        let path = PathBuf::from(path);
        self.check(
            &self.rights(client, "suggest_edit", Some(&path))?,
            client,
            "suggest_edit",
            &path,
            McpRight::Suggest,
        )?;
        let id = self
            .docs
            .suggest(&path, old, new, client)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "Vorschlag {} liegt über dem Dokument. Die Datei bleibt unverändert, bis der Mensch ihn annimmt.",
            id.0
        ))
    }

    /// `search_workspace`: lines with `text` in the Markdown files of the
    /// open folder, only in files the client may read. One log entry for
    /// the root of the folder.
    ///
    /// # Errors
    ///
    /// No folder open, empty text, `limit` out of range, the log cannot be
    /// written.
    pub fn search_workspace(
        &self,
        client: &str,
        text: &str,
        case_sensitive: bool,
        limit: usize,
    ) -> Result<String, String> {
        // Every call goes into the log once, with the root as path.
        let workspace = self.open_workspace(client, "search_workspace")?;
        let root = workspace.root().to_path_buf();
        let rights = self.rights(client, "search_workspace", Some(&root))?;
        self.log_call(client, "search_workspace", Some(&root), None)?;
        if !(1..=MAX_SEARCH_LIMIT).contains(&limit) {
            return Err(format!(
                "limit muss zwischen 1 und {MAX_SEARCH_LIMIT} liegen."
            ));
        }
        if text.is_empty() {
            return Err("Der Suchtext ist leer.".to_owned());
        }
        // Open documents count with the text in the editor, as
        // `read_document` and `suggest_edit` see them.
        // Looked up per file of the list like `read_document` does, so
        // the text belongs to the path the rights are checked for (also
        // for a file that is a symbolic link).
        // Only files named like an open document or that are links can be
        // one; the others are not resolved, which costs in large folders.
        let open_names: HashSet<OsString> = self
            .docs
            .list()
            .into_iter()
            .filter_map(|path| path.file_name().map(ToOwned::to_owned))
            .collect();
        let editor_texts: HashMap<PathBuf, String> = if open_names.is_empty() {
            HashMap::new()
        } else {
            workspace
                .markdown_files()
                .into_iter()
                .filter_map(|rel| {
                    let path = root.join(&rel);
                    let candidate = rel.file_name().is_some_and(|n| open_names.contains(n))
                        || fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
                    if !candidate {
                        return None;
                    }
                    let text = self.docs.text(&path)?;
                    Some((rel, text))
                })
                .collect()
        };
        // Hits in locked files do not count: ask for more until enough
        // readable ones are found or there are no more. One more than
        // `limit` tells whether there are more in one round.
        let mut asked = limit + 1;
        let hits = loop {
            let result = workspace.search_with(
                &SearchQuery {
                    text: text.to_owned(),
                    case_sensitive,
                    limit: asked,
                },
                &editor_texts,
            );
            let readable: Vec<FoundLine> = result
                .hits
                .into_iter()
                .map(|hit| (root.join(&hit.path), hit))
                .filter(|(path, _)| rights.check(path, McpRight::Read).is_allowed())
                .map(|(path, hit)| FoundLine {
                    path: path.to_string_lossy().into_owned(),
                    line: hit.line,
                    line_text: hit.line_text,
                    start: hit.start,
                    end: hit.end,
                })
                .collect();
            if readable.len() > limit || !result.truncated || asked == usize::MAX {
                break readable;
            }
            asked = asked.saturating_mul(4);
        };
        let truncated = hits.len() > limit;
        let mut hits = hits;
        hits.truncate(limit);
        to_json(&SearchAnswer { hits, truncated })
    }

    /// `create_file`: a new Markdown file `path` in the open folder with
    /// `text`. A suggestion for the human, carried out at once only where
    /// the client may manage files.
    ///
    /// # Errors
    ///
    /// No folder open, denied access, a path outside the folder, taken or
    /// not allowed, a text that is too large, no answer of the app in time.
    pub fn create_file(&self, client: &str, path: &str, text: &str) -> Result<String, String> {
        const TOOL: &str = "create_file";
        let workspace = self.open_workspace(client, TOOL)?;
        let path = PathBuf::from(path);
        let rights = self.rights(client, TOOL, Some(&path))?;
        self.check(&rights, client, TOOL, &path, McpRight::Suggest)?;
        let (full, rel) = inside(&workspace, &path)?;
        check_new_file(&rel)?;
        if text.len() as u64 > MAX_READ_BYTES {
            return Err(format!(
                "Der Text ist größer als {} MiB.",
                MAX_READ_BYTES / 1024 / 1024
            ));
        }
        if fs::symlink_metadata(&full).is_ok() {
            return Err(format!("{} gibt es schon.", rel.display()));
        }
        let direct = rights.check(&full, McpRight::Manage).is_allowed();
        let what = format!("{} anlegen", rel.display());
        let kind = FileChangeKind::Create {
            path: full,
            text: text.to_owned(),
        };
        self.hand_over(client, kind, direct, &what)
    }

    /// `rename_file`: renames or moves the file or folder `path` to
    /// `new_path` in the open folder, the links to it with it. A
    /// suggestion for the human, carried out at once only where the
    /// client may manage the entry, everything below it and the target,
    /// and may write every file whose links change.
    ///
    /// # Errors
    ///
    /// No folder open, denied access (also for a locked folder below
    /// `path`), paths outside the folder, the same, missing or taken, no
    /// answer of the app in time.
    pub fn rename_file(&self, client: &str, path: &str, new_path: &str) -> Result<String, String> {
        const TOOL: &str = "rename_file";
        let workspace = self.open_workspace(client, TOOL)?;
        let (from, to) = (PathBuf::from(path), PathBuf::from(new_path));
        let rights = self.rights(client, TOOL, Some(&from))?;
        self.check_tree(&rights, client, TOOL, &from, McpRight::Suggest)?;
        self.check(&rights, client, TOOL, &to, McpRight::Suggest)?;
        if fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("Verknüpfungen lassen sich nicht umbenennen.".to_owned());
        }
        let (from_full, from_rel) = inside(&workspace, &from)?;
        let (_, to_resolved) = inside(&workspace, &to)?;
        if from_rel.as_os_str().is_empty() || to_resolved.as_os_str().is_empty() {
            return Err("Der geöffnete Ordner selbst lässt sich nicht umbenennen.".to_owned());
        }
        let (to_full, to_rel) = inside_as_named(&workspace, &to)?;
        // Names that differ only in the Unicode form of their letters are
        // the same name to the file system.
        if nfc(&from_rel) == nfc(&to_rel) {
            return Err("Alter und neuer Pfad sind gleich.".to_owned());
        }
        // The open document counts with the text in the editor.
        let root = workspace.root().to_path_buf();
        let open = self.docs.list().into_iter().find_map(|path| {
            let rel = crate::rights::normalize(&path)?
                .strip_prefix(&root)
                .ok()?
                .to_path_buf();
            Some((rel, self.docs.text(&path)?))
        });
        let preview = workspace
            .preview_move(&from_rel, &to_rel, open)
            .map_err(|e| e.to_string())?;
        // Links in files the client may not write are not changed behind
        // the human's back: then it becomes a suggestion.
        let direct = rights.check_tree(&from_full, McpRight::Manage).is_allowed()
            && rights.check(&to_full, McpRight::Manage).is_allowed()
            && preview.files.iter().all(|file| {
                rights
                    .check(&root.join(&file.path), McpRight::Write)
                    .is_allowed()
            });
        let links = preview.link_count();
        let what = match links {
            0 => format!("{} in {} umbenennen", from_rel.display(), to_rel.display()),
            1 => format!(
                "{} in {} umbenennen, 1 Link wird angepasst",
                from_rel.display(),
                to_rel.display()
            ),
            n => format!(
                "{} in {} umbenennen, {n} Links werden angepasst",
                from_rel.display(),
                to_rel.display()
            ),
        };
        let kind = FileChangeKind::Rename {
            from: from_full,
            to: to_full,
            links,
            files: preview.files.len(),
        };
        self.hand_over(client, kind, direct, &what)
    }

    /// Puts the change into the list for the app. A suggestion is answered
    /// at once; a direct change waits for the app's result.
    fn hand_over(
        &self,
        client: &str,
        kind: FileChangeKind,
        direct: bool,
        what: &str,
    ) -> Result<String, String> {
        let (id, waiting) = self.files.propose(client, kind, direct);
        let Some(waiting) = waiting else {
            return Ok(format!(
                "Vorschlag {id}: {what} liegt in Amiscara Writer zur Freigabe. Bis der Mensch annimmt, bleibt der Ordner unverändert."
            ));
        };
        match waiting.recv_timeout(self.answer_timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                Err("Amiscara Writer hat nicht rechtzeitig geantwortet. Die Änderung wartet dort noch und wird ausgeführt, sobald die App frei ist; prüfe vor einem neuen Versuch, ob sie schon geschehen ist.".to_owned())
            }
            Err(RecvTimeoutError::Disconnected) => {
                Err("Amiscara Writer hat die Änderung nicht ausgeführt.".to_owned())
            }
        }
    }
}

/// `path` resolved and relative to the root of `workspace`, for the
/// workspace; both the resolved and the relative path.
fn inside(workspace: &Workspace, path: &Path) -> Result<(PathBuf, PathBuf), String> {
    const OUTSIDE: &str = "Der Pfad liegt nicht im geöffneten Ordner.";
    let full = crate::rights::normalize(path).ok_or_else(|| OUTSIDE.to_owned())?;
    let rel = full
        .strip_prefix(workspace.root())
        .map_err(|_| OUTSIDE.to_owned())?
        .to_path_buf();
    Ok((full, rel))
}

/// Like [`inside`], but the last part of `path` stays as given: resolving
/// an existing path takes the case on disk, which would turn a rename
/// that only changes upper and lower case into the same path.
fn inside_as_named(workspace: &Workspace, path: &Path) -> Result<(PathBuf, PathBuf), String> {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => {
            let (full, rel) = inside(workspace, parent)?;
            Ok((full.join(name), rel.join(name)))
        }
        _ => inside(workspace, path),
    }
}

/// `path` in composed Unicode form (NFC), for comparing names.
fn nfc(path: &Path) -> String {
    use unicode_normalization::UnicodeNormalization;
    path.to_string_lossy().nfc().collect()
}

/// A new file must be Markdown with visible names, as the workspace
/// creates it.
fn check_new_file(rel: &Path) -> Result<(), String> {
    let visible = rel.components().all(|part| match part {
        std::path::Component::Normal(name) => !name.to_string_lossy().starts_with('.'),
        _ => false,
    });
    if !visible || rel.as_os_str().is_empty() {
        return Err("Versteckte Dateien und Ordner legt Amiscara Writer nicht an.".to_owned());
    }
    let markdown = rel
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .is_some_and(|ext| ext == "md" || ext == "markdown");
    if markdown {
        Ok(())
    } else {
        Err("Angelegt werden nur Markdown-Dateien (.md oder .markdown).".to_owned())
    }
}

fn granted(access: Access, needed: McpRight) -> Result<(), String> {
    match access {
        Access::Allowed { .. } => Ok(()),
        Access::Denied(denial) => Err(denial_text(&denial, needed)),
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|e| e.to_string())
}

/// German text for the agent, with the code of the log at the end.
fn denial_text(denial: &Denial, needed: McpRight) -> String {
    let text = match denial {
        Denial::AppFolder => "Der Pfad gehört zu den Ordnern der App, Agenten haben dort keinen Zugriff.".to_owned(),
        Denial::InvalidPath => "Der Pfad ist ungültig, er muss absolut sein.".to_owned(),
        Denial::NoRule => "Der Ordner ist für Agenten nicht freigegeben. Freigeben lässt er sich in Amiscara Writer unter Einstellungen > Agenten.".to_owned(),
        Denial::TooLow { granted, rule } => format!(
            "Für {rule} gilt das Recht „{}“, nötig ist „{}“.",
            granted.as_str(),
            needed.as_str()
        ),
        Denial::LogFailed => "Das Protokoll lässt sich nicht schreiben, ohne Protokoll gibt es keinen Zugriff.".to_owned(),
        Denial::AiRule(rule) => format!(
            "Für diesen Ordner gilt unter Einstellungen > KI die Regel „{}“, Agenten haben dort keinen Zugriff.",
            match rule {
                AiRule::Local => "Nur lokal",
                AiRule::None | AiRule::All => "Keine KI",
            }
        ),
    };
    format!("{text} ({})", denial.code())
}

/// Arguments of `read_document`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadArgs {
    /// Absolute path of the file.
    pub path: String,
}

/// Arguments of `suggest_edit`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SuggestArgs {
    /// Absolute path of a document open in the editor.
    pub path: String,
    /// Text to replace; must occur exactly once in the current text.
    pub old: String,
    /// New text in its place.
    pub new: String,
}

/// Arguments of `create_file`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateArgs {
    /// Absolute path of the new Markdown file (`.md` or `.markdown`) in the
    /// folder open in Amiscara Writer; missing folders are created.
    pub path: String,
    /// Text of the new file.
    pub text: String,
}

/// Arguments of `rename_file`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RenameArgs {
    /// Absolute path of the file or folder.
    pub path: String,
    /// Absolute new path in the same open folder; its folder must exist.
    pub new_path: String,
}

fn default_limit() -> usize {
    DEFAULT_SEARCH_LIMIT
}

/// Arguments of `search_workspace`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchArgs {
    /// Text to find, taken literally.
    pub text: String,
    /// Tell upper and lower case apart; default no.
    #[serde(default)]
    pub case_sensitive: bool,
    /// Most hits, 1 to 200; default 50.
    #[serde(default = "default_limit")]
    pub limit: usize,
}

/// The protocol side: one per session, all on the same [`Tools`].
#[derive(Clone)]
struct McpHandler {
    tools: Arc<Tools>,
    tool_router: ToolRouter<Self>,
}

/// Name of the client from the token of the request ([`guard`]).
fn client_name(context: &RequestContext<RoleServer>) -> String {
    context
        .extensions
        .get::<axum::http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<ClientName>())
        .map_or_else(|| UNKNOWN_CLIENT.to_owned(), |name| name.0.clone())
}

/// Runs a tool on a thread that may block (files, search).
async fn blocking(
    work: impl FnOnce() -> Result<String, String> + Send + 'static,
) -> Result<String, String> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(format!("Interner Fehler: {e}")))
}

#[tool_router]
impl McpHandler {
    fn new(tools: Arc<Tools>) -> Self {
        Self {
            tools,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Lists the documents open in Amiscara Writer that you may read, with their absolute path, name and number of open suggestions. Returns JSON."
    )]
    async fn list_documents(&self, context: RequestContext<RoleServer>) -> Result<String, String> {
        let (tools, client) = (Arc::clone(&self.tools), client_name(&context));
        blocking(move || tools.list_documents(&client)).await
    }

    #[tool(
        description = "Reads a Markdown file by absolute path. For a document open in the editor this is the text the human sees, including unsaved changes."
    )]
    async fn read_document(
        &self,
        Parameters(args): Parameters<ReadArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<String, String> {
        let (tools, client) = (Arc::clone(&self.tools), client_name(&context));
        blocking(move || tools.read_document(&client, &args.path)).await
    }

    #[tool(
        description = "Suggests replacing `old` by `new` in a document open in the editor. `old` must occur exactly once in the current text (read it first). The change does not go into the file: it lands as a suggestion the human accepts or rejects."
    )]
    async fn suggest_edit(
        &self,
        Parameters(args): Parameters<SuggestArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<String, String> {
        let (tools, client) = (Arc::clone(&self.tools), client_name(&context));
        blocking(move || tools.suggest_edit(&client, &args.path, &args.old, &args.new)).await
    }

    #[tool(
        description = "Searches the Markdown files of the folder open in Amiscara Writer for a literal text. Returns JSON with absolute paths, line numbers and line texts; `truncated` tells whether there were more hits."
    )]
    async fn search_workspace(
        &self,
        Parameters(args): Parameters<SearchArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<String, String> {
        let (tools, client) = (Arc::clone(&self.tools), client_name(&context));
        blocking(move || {
            tools.search_workspace(&client, &args.text, args.case_sensitive, args.limit)
        })
        .await
    }

    #[tool(
        description = "Creates a Markdown file in the folder open in Amiscara Writer. Usually this is a suggestion the human accepts or rejects in the app, and the file does not exist until then; only in a folder set to manage files it is created at once."
    )]
    async fn create_file(
        &self,
        Parameters(args): Parameters<CreateArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<String, String> {
        let (tools, client) = (Arc::clone(&self.tools), client_name(&context));
        blocking(move || tools.create_file(&client, &args.path, &args.text)).await
    }

    #[tool(
        description = "Renames or moves a file or folder within the folder open in Amiscara Writer; links to it in the folder change with it. Usually this is a suggestion the human accepts or rejects in the app, and nothing changes until then; only in a folder set to manage files it happens at once."
    )]
    async fn rename_file(
        &self,
        Parameters(args): Parameters<RenameArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<String, String> {
        let (tools, client) = (Arc::clone(&self.tools), client_name(&context));
        blocking(move || tools.rename_file(&client, &args.path, &args.new_path)).await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for McpHandler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("amiscara-writer", writer_core::version()))
            .with_instructions(
                "Tools of the writing tool Amiscara Writer. Changes of text go in as suggestions (suggest_edit) that the human accepts or rejects; files are never written directly. Creating and renaming files (create_file, rename_file) is a suggestion too, except in folders the human set to manage files. Access is limited to the folders the human shared.",
            )
    }
}
