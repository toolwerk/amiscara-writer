//! Claude Code as provider: the `claude` the user installed and signed in
//! to, started unchanged in the background (`docs/konzept.md`, section
//! Claude Code im Hintergrund, and `docs/spikes/claude-code.md`).
//!
//! The editor never touches credentials: it reads nothing below
//! `~/.claude`, asks `claude auth status` only for `loggedIn` and
//! `authMethod`, and removes `ANTHROPIC_API_KEY` and `ANTHROPIC_AUTH_TOKEN`
//! from every call, so the subscription counts and no token costs arise.
//! A run has no built-in tools and no settings of the user; with an
//! [`McpServer`] only its tools are allowed.

mod stream;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::{Cancel, Event, McpServer, Outcome, Provider, ProviderError, Ready, Request};
use stream::Stream;

/// Key of the provider in settings.
pub const ID: &str = "claude-code";
/// Name in the interface; Claude Code itself is only named in plain text.
pub const NAME: &str = "Claude (über Claude Code)";
/// Oldest version that is allowed; newer ones are too. Flags and stream
/// are verified since 2.1.322 (spike #11), but `mcp add-json` reads the
/// entry from stdin only since 2.1.327 ([`mcp_add_args`]): 2.1.326 and
/// older take the `-` as the entry itself and fail.
pub const MIN_VERSION: (u32, u32, u32) = (2, 1, 327);

/// Name of the MCP server in the configuration; its tools are
/// `mcp__amiscara-writer__*`.
const MCP_NAME: &str = "amiscara-writer";
/// How long `claude --version` and `claude auth status` may take.
const PROBE_LIMIT: Duration = Duration::from_secs(5);
/// How long each of `claude mcp remove` and `claude mcp add-json` may take.
const MCP_SETUP_LIMIT: Duration = Duration::from_secs(30);
/// How long a run may take before Claude Code is ended, unless the
/// request sets its own [`Request::timeout`].
const RUN_LIMIT: Duration = Duration::from_secs(300);
/// How often a run looks at [`Cancel`] and the time limit.
const POLL: Duration = Duration::from_millis(100);
/// How long a run waits for the end of Claude Code after its result, and
/// for the end of stdout after Claude Code ended.
const GRACE: Duration = Duration::from_secs(2);
/// Characters of the error output kept in [`ProviderError::Failed`].
const STDERR_LIMIT: usize = 2000;
/// Variables removed from every call, so the subscription is used.
const KEY_VARS: [&str; 2] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];

#[cfg(windows)]
const PROGRAM: &str = "claude.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "claude";

/// The provider Claude Code.
#[derive(Debug)]
pub struct ClaudeCode {
    configured: Option<PathBuf>,
    extra_dirs: Vec<PathBuf>,
    /// `PATH` of the app when the provider was made.
    path_var: Option<OsString>,
    /// Program and version after a successful check.
    found: Mutex<Option<Found>>,
    /// End of a reached limit in Unix seconds, kept only in memory.
    blocked_until: Mutex<Option<u64>>,
    run_limit: Duration,
}

#[derive(Debug, Clone)]
struct Found {
    path: PathBuf,
    version: String,
}

impl ClaudeCode {
    /// With `configured` only that path counts. Otherwise the first
    /// executable `claude` in `PATH` wins, then in `extra_dirs` in their
    /// order, because an app started from the Finder does not see the
    /// search path of the shell.
    #[must_use]
    pub fn new(configured: Option<PathBuf>, extra_dirs: Vec<PathBuf>) -> Self {
        Self::with_path_var(configured, extra_dirs, std::env::var_os("PATH"), RUN_LIMIT)
    }

    fn with_path_var(
        configured: Option<PathBuf>,
        extra_dirs: Vec<PathBuf>,
        path_var: Option<OsString>,
        run_limit: Duration,
    ) -> Self {
        Self {
            configured,
            extra_dirs,
            path_var,
            found: Mutex::new(None),
            blocked_until: Mutex::new(None),
            run_limit,
        }
    }

    /// Looks for `claude` and checks its version.
    fn probe(&self) -> Result<Found, ProviderError> {
        let path = find_in(
            self.configured.as_deref(),
            self.path_var.as_deref(),
            &self.extra_dirs,
        )?;
        let mut command = self.base_command(&path);
        command.arg("--version");
        let out = capture(command, PROBE_LIMIT).map_err(|e| e.into_provider(&path))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let (version, number) = out
            .status
            .success()
            .then(|| parse_version(&text))
            .flatten()
            .ok_or_else(|| {
                ProviderError::Failed(format!("{} meldet keine lesbare Version", path.display()))
            })?;
        if number < MIN_VERSION {
            return Err(ProviderError::TooOld { version });
        }
        Ok(Found { path, version })
    }

    /// The program found by the last check, else a new search.
    fn program(&self) -> Result<PathBuf, ProviderError> {
        if let Some(found) = lock(&self.found).as_ref() {
            return Ok(found.path.clone());
        }
        let found = self.probe()?;
        let path = found.path.clone();
        *lock(&self.found) = Some(found);
        Ok(path)
    }

    /// `PATH` for the child: the inherited one, then the folder of `claude`,
    /// then the extra folders. An installation through npm starts with
    /// `env node` and needs to find `node` next to it.
    fn child_path(&self, program: &Path) -> Option<OsString> {
        let inherited = self
            .path_var
            .as_deref()
            .map(std::env::split_paths)
            .into_iter()
            .flatten()
            .filter(|dir| !dir.as_os_str().is_empty());
        let dirs: Vec<PathBuf> = inherited
            .chain(program.parent().map(Path::to_path_buf))
            .chain(self.extra_dirs.iter().cloned())
            // A folder with the separator in its name cannot be in `PATH`.
            .filter(|dir| std::env::join_paths([dir]).is_ok())
            .collect();
        std::env::join_paths(dirs).ok()
    }

    /// `program` without API keys and with [`Self::child_path`].
    fn base_command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        for var in KEY_VARS {
            command.env_remove(var);
        }
        if let Some(path) = self.child_path(program) {
            command.env("PATH", path);
        }
        command
    }

    /// The call for a run in `workdir`, with `mcp_config` if the request
    /// brings an MCP server. The prompt comes over stdin.
    fn command(
        &self,
        program: &Path,
        request: &Request,
        mcp_config: Option<&Path>,
        workdir: &Path,
    ) -> Command {
        let mut command = self.base_command(program);
        command.current_dir(workdir).args([
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--tools",
            "",
            "--setting-sources",
            "",
            "--disable-slash-commands",
            "--strict-mcp-config",
            "--permission-prompts",
            "none",
        ]);
        if let Some(config) = mcp_config {
            command
                .arg("--mcp-config")
                .arg(config)
                .arg("--allowedTools")
                .arg(format!("mcp__{MCP_NAME}"));
        }
        if let Some(model) = &request.model {
            command.arg("--model").arg(model);
        }
        if let Some(session) = &request.resume {
            command.arg("--resume").arg(session);
        }
        command
    }

    /// [`Provider::check`] without forgetting the program on failure.
    fn check_now(&self) -> Result<Ready, ProviderError> {
        let found = self.probe()?;
        let mut command = self.base_command(&found.path);
        command.args(["auth", "status", "--json"]);
        let out = capture(command, PROBE_LIMIT).map_err(|e| e.into_provider(&found.path))?;
        let status: AuthStatus = serde_json::from_slice(&out.stdout).map_err(|_| {
            ProviderError::Failed("Claude Code meldet keinen lesbaren Anmeldestatus".to_owned())
        })?;
        if status.logged_in != Some(true) {
            return Err(ProviderError::NotLoggedIn);
        }
        let ready = Ready {
            version: found.version.clone(),
            auth_method: status.auth_method.unwrap_or_default(),
            path: Some(found.path.clone()),
        };
        *lock(&self.found) = Some(found);
        Ok(ready)
    }

    fn block(&self, until: u64) {
        *lock(&self.blocked_until) = Some(until);
    }

    /// Enters the MCP server of the app at `url` with `token` in Claude
    /// Code for all projects, through Claude Code itself, so the app never
    /// touches its files ([`mcp_add_args`]). An entry of the same name is
    /// replaced. Runs in the temporary folder, so no project of the user
    /// is involved. The token goes to Claude Code over stdin and is never
    /// an argument, so the process list does not show it ([`capture_with`]).
    ///
    /// # Errors
    ///
    /// [`ProviderError::NotFound`] or [`ProviderError::TooOld`] if Claude
    /// Code cannot be used, [`ProviderError::Timeout`] if a call takes too
    /// long, [`ProviderError::Failed`] with its message if `mcp add-json`
    /// fails. No message ever holds `token` ([`redact`]).
    pub fn add_mcp_server(&self, url: &str, token: &str) -> Result<(), ProviderError> {
        let program = self.program()?;
        let [remove, add] = mcp_add_args();
        let entry = mcp_entry(url, token);
        let workdir = std::env::temp_dir();
        let run = |args: &[String], input: Option<&str>| {
            let mut command = self.base_command(&program);
            command.current_dir(&workdir).args(args);
            capture_with(command, input.map(str::as_bytes), MCP_SETUP_LIMIT).map_err(|e| {
                match e.into_provider(&program) {
                    ProviderError::Failed(message) => {
                        ProviderError::Failed(redact(&message, token))
                    }
                    other => other,
                }
            })
        };
        // Without an entry `remove` fails; that is fine.
        let removed = run(&remove, None)?.status.success();
        // The old entry is gone: say so, it has to be entered anew.
        let gone = |message: String| {
            ProviderError::Failed(if removed {
                format!(
                    "{message}\nDer bisherige Eintrag {MCP_NAME} in Claude Code wurde entfernt."
                )
            } else {
                message
            })
        };
        let out = match run(&add, Some(&entry)) {
            Ok(out) => out,
            Err(e) if removed => return Err(gone(e.to_string())),
            Err(e) => return Err(e),
        };
        if out.status.success() {
            return Ok(());
        }
        // Redacted before shortening, so no piece of the token is left at
        // the cut.
        let stderr = redact(&String::from_utf8_lossy(&out.stderr), token);
        let stdout = redact(&String::from_utf8_lossy(&out.stdout), token);
        let message = [stderr.trim(), stdout.trim()]
            .into_iter()
            .find(|text| !text.is_empty())
            .map_or_else(
                || format!("Claude Code endete mit {}", out.status),
                |text| tail(text, STDERR_LIMIT),
            );
        Err(gone(message))
    }
}

/// Arguments for Claude Code that enter the MCP server of the app for all
/// projects: first `mcp remove` of an entry of the same name, then
/// `mcp add-json`, which with `-` reads the entry ([`mcp_entry`]) from
/// stdin.
///
/// No argument holds the token: on the Mac `ps` shows the arguments of all
/// processes to every local account. `mcp add` takes a header only as an
/// argument, so it is not used. Reading from stdin needs [`MIN_VERSION`];
/// inside a session of Claude Code it is refused by Claude Code itself.
#[must_use]
pub fn mcp_add_args() -> [Vec<String>; 2] {
    let remove = ["mcp", "remove", "--scope", "user", MCP_NAME];
    let add = ["mcp", "add-json", "--scope", "user", MCP_NAME, "-"];
    [
        remove.into_iter().map(str::to_owned).collect(),
        add.into_iter().map(str::to_owned).collect(),
    ]
}

/// The entry for `mcp add-json`: the MCP server at `url` over HTTP with
/// `token` as bearer. Holds the token, so it only ever goes to stdin.
fn mcp_entry(url: &str, token: &str) -> String {
    serde_json::json!({
        "type": "http",
        "url": url,
        "headers": { "Authorization": format!("Bearer {token}") },
    })
    .to_string()
}

impl Provider for ClaudeCode {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    /// Looks for `claude`, checks its version and whether someone is signed in.
    /// A failed check forgets the program found before, so the next run
    /// looks for it again instead of starting one that no longer passes.
    fn check(&self) -> Result<Ready, ProviderError> {
        let result = self.check_now();
        if result.is_err() {
            *lock(&self.found) = None;
        }
        result
    }

    fn run(
        &self,
        request: &Request,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Event),
    ) -> Result<Outcome, ProviderError> {
        if let Some(until) = *lock(&self.blocked_until)
            && until > now()
        {
            return Err(ProviderError::Limit {
                resets_at: Some(until),
            });
        }
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let program = self.program()?;
        let io = |e: io::Error| ProviderError::Failed(e.to_string());

        // Empty, so Claude Code finds no `CLAUDE.md` and no files; the
        // configuration and the prompt lie outside of it.
        let workdir = tempfile::Builder::new()
            .prefix("amiscara-ai-")
            .tempdir()
            .map_err(io)?;
        let mcp_config = match &request.mcp {
            Some(server) => {
                let mut file = tempfile::Builder::new()
                    .prefix("amiscara-ai-mcp-")
                    .suffix(".json")
                    .tempfile()
                    .map_err(io)?;
                file.write_all(mcp_config(server).as_bytes()).map_err(io)?;
                Some(file.into_temp_path())
            }
            None => None,
        };
        // The prompt goes over stdin as a file, not a pipe: a pipe Claude
        // Code closes early would end the whole app with SIGPIPE.
        let mut prompt = tempfile::Builder::new()
            .prefix("amiscara-ai-prompt-")
            .tempfile()
            .map_err(io)?;
        prompt.write_all(request.prompt.as_bytes()).map_err(io)?;
        let prompt = prompt.into_temp_path();
        let stdin = File::open(&prompt).map_err(io)?;

        let mut command = self.command(&program, request, mcp_config.as_deref(), workdir.path());
        command
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| {
            *lock(&self.found) = None;
            RunError::Spawn(e).into_provider(&program)
        })?;

        let (line_tx, lines) = mpsc::channel();
        if let Some(stdout) = child.stdout.take() {
            thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut buffer = Vec::new();
                loop {
                    buffer.clear();
                    match reader.read_until(b'\n', &mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&buffer).into_owned();
                            if line_tx.send(line).is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
        let (err_tx, stderr) = mpsc::channel();
        if let Some(mut pipe) = child.stderr.take() {
            thread::spawn(move || {
                let mut buffer = Vec::new();
                let _ = pipe.read_to_end(&mut buffer);
                let _ = err_tx.send(buffer);
            });
        }

        let deadline = Instant::now() + request.timeout.unwrap_or(self.run_limit);
        let mut stream = Stream::default();
        let mut eof = false;
        // Exit status once Claude Code ended (`None` inside if unknown).
        let mut exited: Option<(Instant, Option<ExitStatus>)> = None;
        let mut result_at: Option<Instant> = None;
        loop {
            let exit_seen = exited.is_some();
            if eof && exit_seen {
                break;
            }
            // A child of Claude Code may hold stdout open after its end:
            // with a result or a while after the end, the run is over.
            if stream.has_result() {
                let since = *result_at.get_or_insert_with(Instant::now);
                if exit_seen || cancel.is_cancelled() || since.elapsed() >= GRACE {
                    if !exit_seen {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    break;
                }
            }
            if exited.is_some_and(|(at, _)| at.elapsed() >= GRACE) {
                break;
            }
            // With a result the answer counts, the time limit no longer.
            let error = if stream.has_result() {
                None
            } else if cancel.is_cancelled() {
                Some(ProviderError::Cancelled)
            } else if Instant::now() >= deadline {
                Some(ProviderError::Timeout)
            } else {
                None
            };
            if let Some(error) = error {
                if !exit_seen {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Err(error);
            }
            if eof {
                thread::sleep(Duration::from_millis(10));
            } else {
                match lines.recv_timeout(POLL) {
                    Ok(line) => {
                        stream.line(&line, sink);
                        if let Some(until) = stream.blocked_until() {
                            self.block(until);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => eof = true,
                }
            }
            if exited.is_none() {
                match child.try_wait() {
                    Ok(Some(status)) => exited = Some((Instant::now(), Some(status))),
                    Ok(None) => {}
                    Err(_) => exited = Some((Instant::now(), None)),
                }
            }
        }
        let status = exited.and_then(|(_, status)| status);

        let session_id = stream.session_id();
        match stream.finish() {
            Some(Ok(text)) => Ok(Outcome {
                provider: ID,
                text,
                session_id,
            }),
            Some(Err(error)) => Err(error),
            None => {
                // The reading thread ends with the pipe; a child of Claude
                // Code may still hold it open, so it is not waited for long.
                let stderr = stderr
                    .recv_timeout(Duration::from_secs(1))
                    .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
                    .unwrap_or_default();
                Err(ProviderError::Failed(if stderr.is_empty() {
                    match status.and_then(|s| s.code()) {
                        Some(code) => format!("Ende ohne Ergebnis mit Code {code}"),
                        None => "Ende ohne Ergebnis".to_owned(),
                    }
                } else {
                    tail(&stderr, STDERR_LIMIT)
                }))
            }
        }
    }
}

/// The two fields of `claude auth status --json` the editor reads; email
/// and organisation are skipped.
#[derive(Deserialize)]
struct AuthStatus {
    #[serde(rename = "loggedIn")]
    logged_in: Option<bool>,
    #[serde(rename = "authMethod")]
    auth_method: Option<String>,
}

/// Configuration for `--mcp-config` with `server` as `amiscara-writer`.
fn mcp_config(server: &McpServer) -> String {
    serde_json::json!({
        "mcpServers": {
            MCP_NAME: {
                "command": server.command.to_string_lossy(),
                "args": server.args,
                "env": server.env,
            }
        }
    })
    .to_string()
}

/// With `configured` only that path, else `PATH`, then `extra_dirs`.
fn find_in(
    configured: Option<&Path>,
    path_var: Option<&OsStr>,
    extra_dirs: &[PathBuf],
) -> Result<PathBuf, ProviderError> {
    if let Some(path) = configured {
        return if is_executable(path) {
            Ok(path.to_path_buf())
        } else {
            Err(ProviderError::NotFound(Some(path.to_path_buf())))
        };
    }
    path_var
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .filter(|dir| !dir.as_os_str().is_empty())
        .chain(extra_dirs.iter().cloned())
        .map(|dir| dir.join(PROGRAM))
        .find(|candidate| is_executable(candidate))
        .ok_or(ProviderError::NotFound(None))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Version and its number from `claude --version`, e.g. `2.1.322 (Claude Code)`.
fn parse_version(text: &str) -> Option<(String, (u32, u32, u32))> {
    let version = text.lines().next()?.split_whitespace().next()?;
    let mut parts = version.split('.').map(|part| {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    });
    let number = (parts.next()??, parts.next()??, parts.next()??);
    Some((version.to_owned(), number))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shortest piece of a secret that [`redact`] still replaces. Shorter
/// pieces would hit ordinary words of a message.
const REDACT_PIECE: usize = 8;
/// What [`redact`] leaves in place of a secret.
const REDACTED: &str = "[Token entfernt]";

/// `text` with every occurrence of `secret` replaced, for messages that
/// may repeat the input of the call. A shortened or masked secret is
/// caught too: every stretch of `text` that shares [`REDACT_PIECE`] or
/// more characters in a row with `secret` is replaced.
fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_owned();
    }
    let text = text.replace(secret, REDACTED);
    let bounds: Vec<usize> = secret
        .char_indices()
        .map(|(index, _)| index)
        .chain([secret.len()])
        .collect();
    // Byte ranges of `text` that hold a piece of the secret, in any order.
    let mut hits: Vec<(usize, usize)> = bounds
        .windows(REDACT_PIECE + 1)
        .flat_map(|window| {
            let piece = &secret[window[0]..window[REDACT_PIECE]];
            text.match_indices(piece)
                .map(|(start, found)| (start, start + found.len()))
                .collect::<Vec<_>>()
        })
        .collect();
    if hits.is_empty() {
        return text;
    }
    hits.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut hits = hits.into_iter().peekable();
    while let Some((start, mut end)) = hits.next() {
        // Pieces that overlap or touch are one stretch.
        while let Some(&(next, next_end)) = hits.peek() {
            if next > end {
                break;
            }
            end = end.max(next_end);
            hits.next();
        }
        out.push_str(&text[done..start]);
        out.push_str(REDACTED);
        done = end;
    }
    out.push_str(&text[done..]);
    out
}

/// The last `limit` characters of `text`.
fn tail(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let start = text
        .char_indices()
        .nth(count - limit)
        .map_or(0, |(index, _)| index);
    format!("…{}", &text[start..])
}

struct Finished {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

enum RunError {
    Spawn(io::Error),
    Timeout,
    Io(io::Error),
}

impl RunError {
    fn into_provider(self, path: &Path) -> ProviderError {
        match self {
            Self::Spawn(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) =>
            {
                ProviderError::NotFound(Some(path.to_path_buf()))
            }
            Self::Spawn(e) | Self::Io(e) => ProviderError::Failed(e.to_string()),
            Self::Timeout => ProviderError::Timeout,
        }
    }
}

/// Reads all of `pipe` on a thread of its own.
fn collect(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = pipe.read_to_end(&mut buffer);
            let _ = tx.send(buffer);
        });
    }
    rx
}

/// [`capture_with`] without input.
fn capture(command: Command, limit: Duration) -> Result<Finished, RunError> {
    capture_with(command, None, limit)
}

/// Runs `command` and collects stdout and stderr on threads of their own.
/// With `input` the program gets it over stdin, without it stdin is empty.
/// Ends the program after `limit`.
///
/// The input is a file without a name, not a pipe: a pipe the program
/// closes early would end the whole app with SIGPIPE. The file is gone
/// from the folder before the input is written, so no other program finds
/// it by name, and it ends with the call.
fn capture_with(
    mut command: Command,
    input: Option<&[u8]>,
    limit: Duration,
) -> Result<Finished, RunError> {
    let stdin = match input {
        Some(input) => {
            let mut file = tempfile::tempfile().map_err(RunError::Io)?;
            file.write_all(input).map_err(RunError::Io)?;
            file.rewind().map_err(RunError::Io)?;
            Stdio::from(file)
        }
        None => Stdio::null(),
    };
    command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(RunError::Spawn)?;
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Timeout);
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Io(e));
            }
        }
    };
    // A child of the program may hold stdout open: wait only until the limit.
    let rest = deadline.saturating_duration_since(Instant::now());
    let stdout = stdout
        .recv_timeout(rest.max(Duration::from_millis(100)))
        .map_err(|_| RunError::Timeout)?;
    // Error output only helps the message: do not wait for it long.
    let stderr = stderr
        .recv_timeout(Duration::from_millis(100))
        .unwrap_or_default();
    Ok(Finished {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::{mcp_add_args, mcp_entry, parse_version, redact, tail};

    #[test]
    fn mcp_server_for_all_projects_without_token_in_the_arguments() {
        let [remove, add] = mcp_add_args();
        assert_eq!(
            remove,
            ["mcp", "remove", "--scope", "user", "amiscara-writer"]
        );
        assert_eq!(
            add,
            ["mcp", "add-json", "--scope", "user", "amiscara-writer", "-"]
        );
    }

    #[test]
    fn mcp_entry_holds_address_and_token() {
        let entry: serde_json::Value =
            serde_json::from_str(&mcp_entry("http://127.0.0.1:47322/mcp", "amw_abc"))
                .expect("json");
        assert_eq!(
            entry,
            serde_json::json!({
                "type": "http",
                "url": "http://127.0.0.1:47322/mcp",
                "headers": { "Authorization": "Bearer amw_abc" }
            })
        );
    }

    #[test]
    fn redact_replaces_the_secret_and_its_pieces() {
        let token = "amw_0123456789abcdef";
        assert_eq!(redact("ohne", token), "ohne");
        assert_eq!(
            redact("a amw_0123456789abcdef b", token),
            "a [Token entfernt] b"
        );
        // Shortened at the end, at the start and in the middle.
        assert_eq!(redact("a amw_0123… b", token), "a [Token entfernt]… b");
        assert_eq!(redact("a …89abcdef b", token), "a …[Token entfernt] b");
        assert_eq!(redact("a 23456789ab b", token), "a [Token entfernt] b");
        // Masked in the middle: an end of seven characters stays, one of
        // eight does not.
        assert_eq!(
            redact("amw_0123****9abcdef!", token),
            "[Token entfernt]****9abcdef!"
        );
        assert_eq!(
            redact("amw_0123****89abcdef!", token),
            "[Token entfernt]****[Token entfernt]!"
        );
        // Twice, and right next to each other.
        assert_eq!(
            redact("amw_0123456 amw_0123456", token),
            "[Token entfernt] [Token entfernt]"
        );
        // Seven characters are too few to tell a piece from a word.
        assert_eq!(redact("a amw_012 b", token), "a amw_012 b");
        // A short secret only as a whole, an empty one never.
        assert_eq!(
            redact("amw_abc amw_ab", "amw_abc"),
            "[Token entfernt] amw_ab"
        );
        assert_eq!(redact("text", ""), "text");
        // Characters of more than one byte.
        assert_eq!(redact("x äöüßäöüß y", "äöüßäöüßé"), "x [Token entfernt] y");
    }

    #[test]
    fn version_from_first_word() {
        assert_eq!(
            parse_version("2.1.322 (Claude Code)\n"),
            Some(("2.1.322".to_owned(), (2, 1, 322)))
        );
        assert_eq!(
            parse_version("2.2.0-beta.1\n"),
            Some(("2.2.0-beta.1".to_owned(), (2, 2, 0)))
        );
        assert_eq!(parse_version("2.1\n"), None);
        assert_eq!(parse_version("Claude Code 2.1.322\n"), None);
        assert_eq!(parse_version(""), None);
        assert_eq!(tail("äöüß", 2), "…üß");
    }
}

/// With a shell script in place of `claude`; it records its call in its
/// folder and prints the lines of `stream.jsonl` there.
#[cfg(all(test, unix))]
mod fake_tests {
    use super::{ClaudeCode, ID, MIN_VERSION, NAME, find_in};
    use crate::{Cancel, Event, McpServer, Provider, ProviderError, Request};
    use std::collections::BTreeMap;
    use std::ffi::{OsStr, OsString};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const LOGGED_IN: &str = r#"{"loggedIn":true,"authMethod":"claude.ai","email":"a@b.c"}"#;
    const LOGGED_OUT: &str = r#"{"loggedIn":false,"authMethod":"none"}"#;

    const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"s-1","model":"claude-sonnet-5-5","apiKeySource":"none","tools":[]}"#;
    const ALLOWED: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"seven_day","resetsAt":1794643200,"isUsingOverage":false}}"#;

    fn delta(text: &str) -> String {
        format!(
            r#"{{"type":"stream_event","event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
        )
    }

    /// A fake `claude` in `dir`. `--version` prints `version`, `auth`
    /// prints `auth` and exits with `auth_exit`, a run records arguments,
    /// working folder, its content and stdin, prints `stream.jsonl` and
    /// then runs `body`.
    fn fake(dir: &Path, version: &str, auth: &str, auth_exit: i32, body: &str) -> PathBuf {
        fs::create_dir_all(dir).expect("dir");
        let log = dir.display();
        let script = format!(
            "#!/bin/sh\n\
             case \"$1\" in\n\
               --version) echo \"{version} (Claude Code)\"; exit 0;;\n\
               auth) printf '%s' '{auth}'; exit {auth_exit};;\n\
             esac\n\
             touch \"{log}/started\"\n\
             printf '%s\\n' \"$@\" > \"{log}/args.txt\"\n\
             pwd -P > \"{log}/cwd.txt\"\n\
             ls -A > \"{log}/ls.txt\"\n\
             cat > \"{log}/stdin.txt\"\n\
             prev=\"\"\n\
             for a in \"$@\"; do\n\
               if [ \"$prev\" = \"--mcp-config\" ]; then cp \"$a\" \"{log}/mcp.json\"; fi\n\
               prev=\"$a\"\n\
             done\n\
             [ -f \"{log}/stream.jsonl\" ] && cat \"{log}/stream.jsonl\"\n\
             {body}\n"
        );
        let path = dir.join("claude");
        fs::write(&path, script).expect("write script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        path
    }

    fn stream(dir: &Path, lines: &[&str]) {
        fs::write(dir.join("stream.jsonl"), format!("{}\n", lines.join("\n"))).expect("stream");
    }

    struct Setup {
        _root: tempfile::TempDir,
        bin: PathBuf,
        claude: ClaudeCode,
    }

    fn setup(version: &str, auth: &str, auth_exit: i32, body: &str) -> Setup {
        setup_with_limit(version, auth, auth_exit, body, Duration::from_secs(20))
    }

    fn setup_with_limit(
        version: &str,
        auth: &str,
        auth_exit: i32,
        body: &str,
        limit: Duration,
    ) -> Setup {
        let root = tempfile::tempdir().expect("tempdir");
        let bin = root.path().join("bin");
        let path = fake(&bin, version, auth, auth_exit, body);
        let claude = ClaudeCode::with_path_var(
            Some(path),
            vec![root.path().join("extra")],
            Some(OsString::from("/usr/bin:/bin")),
            limit,
        );
        Setup {
            _root: root,
            bin,
            claude,
        }
    }

    fn lines(path: &Path) -> Vec<String> {
        fs::read_to_string(path)
            .expect("read")
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn request(prompt: &str) -> Request {
        Request {
            prompt: prompt.into(),
            ..Request::default()
        }
    }

    fn run(
        claude: &ClaudeCode,
        request: &Request,
    ) -> (Result<crate::Outcome, ProviderError>, Vec<Event>) {
        let mut events = Vec::new();
        let result = claude.run(request, &Cancel::new(), &mut |e| events.push(e));
        (result, events)
    }

    #[test]
    fn search_order_path_then_extra_dirs_and_configured_alone() {
        let root = tempfile::tempdir().expect("tempdir");
        let first = root.path().join("a");
        let second = root.path().join("b");
        fake(&first, "2.1.327", LOGGED_IN, 0, "exit 0");
        fake(&second, "2.1.327", LOGGED_IN, 0, "exit 0");
        fs::create_dir_all(root.path().join("leer")).expect("dir");
        let path_var =
            std::env::join_paths([root.path().join("leer"), first.clone()]).expect("join");

        assert_eq!(
            find_in(None, Some(&path_var), std::slice::from_ref(&second)),
            Ok(first.join("claude"))
        );
        assert_eq!(
            find_in(
                None,
                Some(OsStr::new("")),
                &[root.path().join("leer"), second.clone()]
            ),
            Ok(second.join("claude"))
        );
        assert_eq!(
            find_in(None, None, &[root.path().join("leer")]),
            Err(ProviderError::NotFound(None))
        );
        let wrong = root.path().join("gibt-es-nicht/claude");
        assert_eq!(
            find_in(Some(&wrong), Some(&path_var), std::slice::from_ref(&second)),
            Err(ProviderError::NotFound(Some(wrong)))
        );
        fs::set_permissions(first.join("claude"), fs::Permissions::from_mode(0o644))
            .expect("chmod");
        assert_eq!(
            find_in(None, Some(&path_var), std::slice::from_ref(&second)),
            Ok(second.join("claude"))
        );

        let missing = ClaudeCode::with_path_var(None, vec![], None, Duration::from_secs(1));
        assert_eq!(missing.check(), Err(ProviderError::NotFound(None)));
        assert_eq!(
            missing.run(&request("x"), &Cancel::new(), &mut |_| {}),
            Err(ProviderError::NotFound(None))
        );
    }

    #[test]
    fn failed_check_forgets_the_program() {
        let s = setup("2.1.330", LOGGED_IN, 0, "exit 0");
        s.claude.check().expect("ready");
        assert!(super::lock(&s.claude.found).is_some());
        // Downgraded at the same path: the run must not start it unchecked.
        fake(&s.bin, "2.1.100", LOGGED_IN, 0, "exit 0");
        assert!(matches!(
            s.claude.check(),
            Err(ProviderError::TooOld { .. })
        ));
        assert!(super::lock(&s.claude.found).is_none());
        let (result, _) = run(&s.claude, &request("x"));
        assert!(
            matches!(result, Err(ProviderError::TooOld { .. })),
            "{result:?}"
        );
        assert!(!s.bin.join("started").exists());
    }

    #[test]
    fn version_and_login() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 0");
        let ready = s.claude.check().expect("ready");
        assert_eq!(ready.version, "2.1.327");
        assert_eq!(ready.auth_method, "claude.ai");
        assert_eq!(s.claude.id(), ID);
        assert_eq!(s.claude.name(), NAME);

        for newer in ["2.1.400", "2.2.0", "3.0.0"] {
            let s = setup(newer, LOGGED_IN, 0, "exit 0");
            assert_eq!(s.claude.check().expect("newer").version, newer);
        }

        let s = setup("2.1.326", LOGGED_IN, 0, "exit 0");
        let err = s.claude.check().expect_err("too old");
        assert_eq!(
            err,
            ProviderError::TooOld {
                version: "2.1.326".into()
            }
        );
        assert!(err.to_string().contains("zu alt"));
        assert!(MIN_VERSION > (2, 1, 326));

        let s = setup("kaputt", LOGGED_IN, 0, "exit 0");
        assert!(matches!(s.claude.check(), Err(ProviderError::Failed(_))));

        let s = setup("2.1.327", LOGGED_OUT, 1, "exit 0");
        assert_eq!(s.claude.check(), Err(ProviderError::NotLoggedIn));

        let s = setup("2.1.327", r#"{"authMethod":"none"}"#, 0, "exit 0");
        assert_eq!(s.claude.check(), Err(ProviderError::NotLoggedIn));

        let s = setup("2.1.327", "keine Ausgabe in JSON", 1, "exit 0");
        assert!(matches!(s.claude.check(), Err(ProviderError::Failed(_))));
    }

    #[test]
    fn arguments_without_mcp_and_empty_working_folder() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 0");
        stream(
            &s.bin,
            &[
                INIT,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"Fertig","session_id":"s-1"}"#,
            ],
        );
        let (result, _) = run(
            &s.claude,
            &request("Bitte kürzen:\n\nText mit 'Zeichen' und \"mehr\"."),
        );
        let outcome = result.expect("outcome");
        assert_eq!(outcome.provider, "claude-code");
        assert_eq!(outcome.text, "Fertig");
        assert_eq!(outcome.session_id.as_deref(), Some("s-1"));
        assert_eq!(
            lines(&s.bin.join("args.txt")),
            [
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--tools",
                "",
                "--setting-sources",
                "",
                "--disable-slash-commands",
                "--strict-mcp-config",
                "--permission-prompts",
                "none",
            ]
        );
        assert_eq!(
            fs::read_to_string(s.bin.join("stdin.txt")).expect("stdin"),
            "Bitte kürzen:\n\nText mit 'Zeichen' und \"mehr\"."
        );
        assert_eq!(fs::read_to_string(s.bin.join("ls.txt")).expect("ls"), "");
        let cwd = fs::read_to_string(s.bin.join("cwd.txt")).expect("cwd");
        assert!(
            !Path::new(cwd.trim()).exists(),
            "Arbeitsordner bleibt liegen: {cwd}"
        );
        assert!(!s.bin.join("mcp.json").exists());
    }

    #[test]
    fn arguments_with_mcp_model_and_resume() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 0");
        stream(
            &s.bin,
            &[r#"{"type":"result","is_error":false,"result":"ok"}"#],
        );
        let request = Request {
            prompt: "Lies das Dokument".into(),
            model: Some("opus".into()),
            resume: Some("s-0".into()),
            mcp: Some(McpServer {
                command: PathBuf::from(
                    "/Applications/Amiscara Writer.app/Contents/Helpers/amiscara-writer",
                ),
                args: vec!["--mcp".into()],
                env: BTreeMap::from([("AMISCARA_TOKEN".to_owned(), "t".to_owned())]),
            }),
            timeout: None,
        };
        let (result, _) = run(&s.claude, &request);
        assert_eq!(result.expect("outcome").text, "ok");
        let args = lines(&s.bin.join("args.txt"));
        assert_eq!(args[13], "--mcp-config");
        assert!(
            Path::new(&args[14]).is_absolute() && args[14].ends_with(".json"),
            "{args:?}"
        );
        assert_eq!(
            &args[15..],
            [
                "--allowedTools",
                "mcp__amiscara-writer",
                "--model",
                "opus",
                "--resume",
                "s-0"
            ]
        );
        let config: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(s.bin.join("mcp.json")).expect("mcp"))
                .expect("json");
        assert_eq!(
            config,
            serde_json::json!({
                "mcpServers": {
                    "amiscara-writer": {
                        "command": "/Applications/Amiscara Writer.app/Contents/Helpers/amiscara-writer",
                        "args": ["--mcp"],
                        "env": {"AMISCARA_TOKEN": "t"}
                    }
                }
            })
        );
        // Configuration outside the working folder and removed afterwards.
        let cwd = fs::read_to_string(s.bin.join("cwd.txt")).expect("cwd");
        assert!(!args[14].starts_with(cwd.trim()));
        assert!(!Path::new(&args[14]).exists());
    }

    #[test]
    fn environment_without_keys_and_with_the_folder_of_claude() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 0");
        let program = s.bin.join("claude");
        let command = s
            .claude
            .command(&program, &request("x"), None, Path::new("/tmp"));
        let envs: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
        for key in ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"] {
            assert!(
                envs.contains(&(OsStr::new(key), None)),
                "{key} nicht entfernt: {envs:?}"
            );
        }
        let path = envs
            .iter()
            .find(|(k, _)| *k == "PATH")
            .and_then(|(_, v)| *v)
            .expect("PATH");
        let dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
        assert_eq!(
            dirs,
            [
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
                s.bin.clone(),
                s.bin.parent().expect("root").join("extra"),
            ]
        );
    }

    #[test]
    fn events_while_running() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 0");
        let first = delta("Kurzer ");
        let second = delta("Text");
        stream(
            &s.bin,
            &[
                "Warnung ohne JSON",
                INIT,
                ALLOWED,
                &first,
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"mcp__amiscara-writer__read_document","input":{}}]}}"#,
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1794643200}}"#,
                &second,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"Kurzer Text","session_id":"s-1"}"#,
            ],
        );
        let (result, events) = run(&s.claude, &request("x"));
        assert_eq!(result.expect("outcome").text, "Kurzer Text");
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "s-1".into(),
                    model: "claude-sonnet-5-5".into(),
                    api_key: false
                },
                Event::Text("Kurzer ".into()),
                Event::Tool {
                    name: "mcp__amiscara-writer__read_document".into()
                },
                Event::LimitWarning {
                    resets_at: Some(1_794_643_200)
                },
                Event::Text("Text".into()),
            ]
        );
        // A warning does not block the next run.
        fs::remove_file(s.bin.join("started")).expect("marker");
        let (result, _) = run(&s.claude, &request("x"));
        assert!(result.is_ok());
        assert!(s.bin.join("started").exists());
    }

    #[test]
    fn reached_limit_blocks_the_next_run_without_starting() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 1");
        let resets_at = super::now() + 3600;
        let reached = format!(
            r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"rejected","rateLimitType":"five_hour","resetsAt":{resets_at}}}}}"#
        );
        stream(
            &s.bin,
            &[
                INIT,
                &reached,
                r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"Limit erreicht"}"#,
            ],
        );
        let (result, events) = run(&s.claude, &request("x"));
        assert_eq!(
            result,
            Err(ProviderError::Limit {
                resets_at: Some(resets_at)
            })
        );
        assert!(events.contains(&Event::LimitReached {
            resets_at: Some(resets_at)
        }));

        fs::remove_file(s.bin.join("started")).expect("marker");
        let (result, events) = run(&s.claude, &request("x"));
        assert_eq!(
            result,
            Err(ProviderError::Limit {
                resets_at: Some(resets_at)
            })
        );
        assert!(events.is_empty());
        assert!(
            !s.bin.join("started").exists(),
            "Claude Code wurde gestartet"
        );
    }

    #[test]
    fn limit_in_the_past_does_not_block_and_429_blocks_until_the_latest_reset() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exit 1");
        stream(
            &s.bin,
            &[
                INIT,
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1000}}"#,
                r#"{"type":"result","is_error":true,"api_error_status":429,"result":"Limit"}"#,
            ],
        );
        let (result, _) = run(&s.claude, &request("x"));
        assert_eq!(
            result,
            Err(ProviderError::Limit {
                resets_at: Some(1000)
            })
        );
        fs::remove_file(s.bin.join("started")).expect("marker");
        let _ = run(&s.claude, &request("x"));
        assert!(s.bin.join("started").exists());

        // 429 without any event: reported, nothing to block until.
        stream(
            &s.bin,
            &[r#"{"type":"result","is_error":true,"api_error_status":429,"result":"Limit"}"#],
        );
        let (result, _) = run(&s.claude, &request("x"));
        assert_eq!(result, Err(ProviderError::Limit { resets_at: None }));
        fs::remove_file(s.bin.join("started")).expect("marker");
        let _ = run(&s.claude, &request("x"));
        assert!(s.bin.join("started").exists());

        // 429 after an `allowed` event: blocked until its reset.
        let resets_at = super::now() + 3600;
        let allowed = format!(
            r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"allowed","resetsAt":{resets_at}}}}}"#
        );
        stream(
            &s.bin,
            &[
                &allowed,
                r#"{"type":"result","is_error":true,"api_error_status":429,"result":"Limit"}"#,
            ],
        );
        let _ = run(&s.claude, &request("x"));
        fs::remove_file(s.bin.join("started")).expect("marker");
        let (result, _) = run(&s.claude, &request("x"));
        assert_eq!(
            result,
            Err(ProviderError::Limit {
                resets_at: Some(resets_at)
            })
        );
        assert!(!s.bin.join("started").exists());
    }

    #[test]
    fn a_child_holding_stdout_does_not_delay_the_end() {
        // With a result: the answer comes without waiting for the child.
        let s = setup("2.1.327", LOGGED_IN, 0, "(sleep 30) &\nexit 0");
        stream(
            &s.bin,
            &[r#"{"type":"result","is_error":false,"result":"fertig"}"#],
        );
        let started = Instant::now();
        assert_eq!(
            run(&s.claude, &request("x")).0.expect("outcome").text,
            "fertig"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );

        // Without a result: failed a while after the end, no timeout.
        let s = setup("2.1.327", LOGGED_IN, 0, "(sleep 30) &\nexit 4");
        let started = Instant::now();
        assert_eq!(
            run(&s.claude, &request("x")).0,
            Err(ProviderError::Failed(
                "Ende ohne Ergebnis mit Code 4".into()
            ))
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );

        // The check of the version waits no longer than its limit either.
        let root = tempfile::tempdir().expect("tempdir");
        let path = root.path().join("claude");
        fs::write(
            &path,
            "#!/bin/sh\n(sleep 30) &\necho '2.1.327 (Claude Code)'\nexit 0\n",
        )
        .expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        let claude = ClaudeCode::with_path_var(
            Some(path),
            vec![],
            Some(OsString::from("/usr/bin:/bin")),
            Duration::from_secs(5),
        );
        let started = Instant::now();
        assert_eq!(claude.check(), Err(ProviderError::Timeout));
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn not_logged_in_and_failures() {
        let s = setup("2.1.327", LOGGED_OUT, 1, "exit 1");
        stream(
            &s.bin,
            &[
                INIT,
                r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":null,"result":"Not logged in · Please run /login"}"#,
            ],
        );
        assert_eq!(
            run(&s.claude, &request("x")).0,
            Err(ProviderError::NotLoggedIn)
        );

        let s = setup(
            "2.1.327",
            LOGGED_IN,
            0,
            "echo 'error: unknown option' >&2; exit 2",
        );
        stream(&s.bin, &[INIT]);
        assert_eq!(
            run(&s.claude, &request("x")).0,
            Err(ProviderError::Failed("error: unknown option".into()))
        );

        let s = setup("2.1.327", LOGGED_IN, 0, "exit 3");
        assert_eq!(
            run(&s.claude, &request("x")).0,
            Err(ProviderError::Failed(
                "Ende ohne Ergebnis mit Code 3".into()
            ))
        );
    }

    #[test]
    fn cancel_after_first_text_ends_quickly() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exec sleep 30");
        let first = delta("Erstes");
        stream(&s.bin, &[INIT, &first]);
        let cancel = Cancel::new();
        let started = Instant::now();
        let mut events = Vec::new();
        let result = s.claude.run(&request("x"), &cancel, &mut |e| {
            if matches!(e, Event::Text(_)) {
                cancel.cancel();
            }
            events.push(e);
        });
        assert_eq!(result, Err(ProviderError::Cancelled));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(events.last(), Some(&Event::Text("Erstes".into())));
    }

    #[test]
    fn timeout_ends_the_run() {
        let s = setup_with_limit(
            "2.1.327",
            LOGGED_IN,
            0,
            "exec sleep 30",
            Duration::from_millis(300),
        );
        let started = Instant::now();
        assert_eq!(run(&s.claude, &request("x")).0, Err(ProviderError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn timeout_of_the_request_wins() {
        let s = setup("2.1.327", LOGGED_IN, 0, "exec sleep 30");
        let request = Request {
            timeout: Some(Duration::from_millis(300)),
            ..request("x")
        };
        let started = Instant::now();
        assert_eq!(run(&s.claude, &request).0, Err(ProviderError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// Records every call in `calls.txt`; `remove` fails as without an
    /// entry, `add` runs `add`.
    fn mcp_body(add: &str) -> String {
        "printf '%s|' \"$@\" >> \"$(dirname \"$0\")/calls.txt\"; echo >> \"$(dirname \"$0\")/calls.txt\"\n\
         [ \"$2\" = remove ] && { echo 'No MCP server found' >&2; exit 1; }\n"
            .to_owned()
            + add
    }

    /// What the fake got over stdin in its last call.
    const STDIN: &str = "\"$(cat \"$(dirname \"$0\")/stdin.txt\")\"";

    #[test]
    fn mcp_server_is_entered_through_claude_code() {
        let s = setup("2.1.327", LOGGED_IN, 0, &mcp_body("exit 0"));
        s.claude
            .add_mcp_server("http://127.0.0.1:47322/mcp", "amw_abc")
            .expect("added");
        assert_eq!(
            lines(&s.bin.join("calls.txt")),
            [
                "mcp|remove|--scope|user|amiscara-writer|",
                "mcp|add-json|--scope|user|amiscara-writer|-|"
            ]
        );
        // The token is no argument of any call: it comes over stdin.
        let calls = fs::read_to_string(s.bin.join("calls.txt")).expect("calls");
        assert!(!calls.contains("amw_abc"), "{calls}");
        let entry: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(s.bin.join("stdin.txt")).expect("stdin"))
                .expect("json");
        assert_eq!(
            entry,
            serde_json::json!({
                "type": "http",
                "url": "http://127.0.0.1:47322/mcp",
                "headers": { "Authorization": "Bearer amw_abc" }
            })
        );
        let cwd = fs::read_to_string(s.bin.join("cwd.txt")).expect("cwd");
        let temp = fs::canonicalize(std::env::temp_dir()).expect("temp");
        assert_eq!(Path::new(cwd.trim()), temp);
    }

    #[test]
    fn a_failed_mcp_add_brings_its_message() {
        let s = setup(
            "2.1.327",
            LOGGED_IN,
            0,
            &mcp_body("echo 'Invalid header' >&2; exit 1"),
        );
        assert_eq!(
            s.claude.add_mcp_server("http://127.0.0.1:1/mcp", "amw_abc"),
            Err(ProviderError::Failed("Invalid header".to_owned()))
        );
    }

    #[test]
    fn a_failed_mcp_add_never_shows_the_token() {
        // Repeats its input on stderr and stdout, the header too.
        let s = setup(
            "2.1.327",
            LOGGED_IN,
            0,
            &mcp_body(&format!(
                "echo \"Invalid: \"{STDIN} >&2; echo {STDIN}; exit 1"
            )),
        );
        let Err(ProviderError::Failed(message)) = s
            .claude
            .add_mcp_server("http://127.0.0.1:1/mcp", "amw_geheim")
        else {
            panic!("expected Failed");
        };
        assert!(!message.contains("amw_geheim"), "{message}");
        assert!(
            message.contains(r#""Authorization":"Bearer [Token entfernt]""#),
            "{message}"
        );
    }

    #[test]
    fn a_failed_mcp_add_with_only_stdout_never_shows_the_token() {
        // Empty stderr: the message comes from stdout alone.
        let s = setup(
            "2.1.327",
            LOGGED_IN,
            0,
            &mcp_body(&format!("echo {STDIN}; exit 1")),
        );
        let Err(ProviderError::Failed(message)) = s
            .claude
            .add_mcp_server("http://127.0.0.1:1/mcp", "amw_geheim")
        else {
            panic!("expected Failed");
        };
        assert!(!message.contains("amw_geheim"), "{message}");
        assert!(
            message.contains(r#""Authorization":"Bearer [Token entfernt]""#),
            "{message}"
        );
    }

    #[test]
    fn a_long_failed_mcp_add_leaves_no_piece_of_the_token() {
        // The token sits right at the cut of the shortened message: cut
        // first, its end `bcdef` would be left.
        let token = "amw_0123456789abcdef";
        let s = setup(
            "2.1.327",
            LOGGED_IN,
            0,
            &mcp_body(&format!(
                "printf '{token}%s' \"$(printf 'x%.0s' $(seq 1 1995))\" >&2; exit 1"
            )),
        );
        let Err(ProviderError::Failed(message)) =
            s.claude.add_mcp_server("http://127.0.0.1:1/mcp", token)
        else {
            panic!("expected Failed");
        };
        assert!(!message.contains("cdef"), "{message}");
        assert!(!message.contains("amw_"), "{message}");
    }

    #[test]
    fn a_failed_mcp_add_leaves_no_shortened_token() {
        // Shows the start and the end of the token, as a masked output does.
        let token = "amw_0123456789abcdef0123456789abcdef";
        let s = setup(
            "2.1.327",
            LOGGED_IN,
            0,
            &mcp_body("echo 'Bearer amw_01234567… and …89abcdef' >&2; exit 1"),
        );
        assert_eq!(
            s.claude.add_mcp_server("http://127.0.0.1:1/mcp", token),
            Err(ProviderError::Failed(
                "Bearer [Token entfernt]… and …[Token entfernt]".to_owned()
            ))
        );
    }

    #[test]
    fn a_failed_mcp_add_that_reads_no_input_brings_its_message() {
        // Ends before it reads stdin: its message counts all the same.
        let root = tempfile::tempdir().expect("tempdir");
        let path = root.path().join("claude");
        fs::write(
            &path,
            "#!/bin/sh\n\
             [ \"$1\" = --version ] && { echo '2.1.327 (Claude Code)'; exit 0; }\n\
             exec <&-\n\
             echo 'Unknown command' >&2; exit 1\n",
        )
        .expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        let claude = ClaudeCode::with_path_var(
            Some(path),
            vec![],
            Some(OsString::from("/usr/bin:/bin")),
            Duration::from_secs(5),
        );
        let started = Instant::now();
        assert_eq!(
            claude.add_mcp_server("http://127.0.0.1:1/mcp", "amw_abc"),
            Err(ProviderError::Failed("Unknown command".to_owned()))
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_failed_mcp_add_after_remove_says_the_entry_is_gone() {
        let body = "[ \"$2\" = remove ] && exit 0\necho 'Invalid header' >&2; exit 1";
        let s = setup("2.1.327", LOGGED_IN, 0, body);
        assert_eq!(
            s.claude.add_mcp_server("http://127.0.0.1:1/mcp", "amw_abc"),
            Err(ProviderError::Failed(
                "Invalid header\nDer bisherige Eintrag amiscara-writer in Claude Code wurde entfernt."
                    .to_owned()
            ))
        );
    }
}

/// Against the real `claude`, only by hand, each test with its own call:
/// `cargo test -p writer-ai -- --ignored real_claude --nocapture` and the
/// call at [`real_tests::mcp_entry_over_stdin`].
#[cfg(test)]
mod real_tests {
    use super::ClaudeCode;
    use crate::{Cancel, Event, Provider, Request};
    use std::path::PathBuf;

    /// Only outside a session of Claude Code, which refuses to read an
    /// entry from stdin, and with `CLAUDE_CONFIG_DIR` set to an empty
    /// folder, so the entry does not land in the configuration of the user:
    /// `CLAUDE_CONFIG_DIR="$(mktemp -d)" cargo test -p writer-ai -- --ignored mcp_entry_over_stdin --nocapture`.
    #[test]
    #[ignore = "braucht Claude Code außerhalb einer Sitzung und CLAUDE_CONFIG_DIR auf einem leeren Ordner"]
    fn mcp_entry_over_stdin() {
        let config = PathBuf::from(
            std::env::var_os("CLAUDE_CONFIG_DIR").expect("CLAUDE_CONFIG_DIR ist nicht gesetzt"),
        );
        let file = config.join(".claude.json");
        assert!(
            !file.exists(),
            "{} gibt es schon: CLAUDE_CONFIG_DIR muss ein leerer Ordner sein",
            file.display()
        );
        let mut dirs: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/bin"));
        }
        let claude = ClaudeCode::new(None, dirs);
        let token = "amw_0123456789abcdef0123456789abcdef";
        claude
            .add_mcp_server("http://127.0.0.1:47322/mcp", token)
            .expect("eingetragen");
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).expect("Konfiguration"))
                .expect("json");
        let entry = &written["mcpServers"]["amiscara-writer"];
        println!("Eintrag: {}", super::redact(&entry.to_string(), token));
        assert_eq!(entry["type"], "http");
        assert_eq!(entry["url"], "http://127.0.0.1:47322/mcp");
        assert_eq!(entry["headers"]["Authorization"], format!("Bearer {token}"));
    }

    #[test]
    #[ignore = "braucht ein angemeldetes Claude Code"]
    fn real_claude() {
        let mut dirs: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/bin"));
        }
        let claude = ClaudeCode::new(None, dirs);
        let ready = claude.check().expect("Claude Code bereit");
        println!("Version {}, Anmeldung {}", ready.version, ready.auth_method);
        let mut api_key = None;
        let outcome = claude
            .run(
                &Request {
                    prompt: "Antworte nur mit dem Wort: Hallo".into(),
                    ..Request::default()
                },
                &Cancel::new(),
                &mut |event| {
                    if let Event::Started { api_key: key, .. } = event {
                        api_key = Some(key);
                    }
                },
            )
            .expect("Antwort");
        println!("Text: {}", outcome.text);
        println!("Sitzung: {}", outcome.session_id.unwrap_or_default());
        println!(
            "{}",
            match api_key {
                Some(false) => "ohne Schlüssel",
                Some(true) => "mit Schlüssel",
                None => "Schlüssel unbekannt",
            }
        );
        assert!(!outcome.text.trim().is_empty());
    }
}
