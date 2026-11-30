//! HTTP shared by the providers that talk to an API over the network
//! (ChatGPT, Anthropic-API, OpenAI-API, Ollama, LM Studio): a client that
//! hands every status back, a streamed POST read on a thread of its own and
//! the loop that waits for its lines while watching [`Cancel`] and the time
//! limit.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{Cancel, ProviderError};

/// How often a run looks at [`Cancel`] and the time limit.
const POLL: Duration = Duration::from_millis(100);

/// A whole answer that is not a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reply {
    pub status: u16,
    pub body: String,
    /// `retry-after` in seconds, if the server sent one.
    pub retry_after: Option<u64>,
}

/// News of the thread that reads a stream.
pub(crate) enum Msg {
    /// The answer is not 200.
    Status(Reply),
    /// One line of the stream, with its line break.
    Line(String),
    /// The server could not be reached.
    Broken(ureq::Error),
}

/// HTTP client that hands every status back instead of an error.
pub(crate) fn agent(limit: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(limit)
        .build()
        .new_agent()
}

/// The whole answer of a response.
pub(crate) fn reply(response: ureq::http::Response<ureq::Body>) -> Reply {
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    let body = response.into_body().read_to_string().unwrap_or_default();
    Reply {
        status,
        body,
        retry_after,
    }
}

/// A GET with `headers`, read whole.
///
/// # Errors
///
/// The server could not be reached.
pub(crate) fn get(
    agent: &ureq::Agent,
    url: &str,
    headers: &[(&str, String)],
) -> Result<Reply, ureq::Error> {
    let mut request = agent.get(url);
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    request.call().map(reply)
}

/// Posts `body` as JSON on a thread of its own and hands the lines of the
/// answer to the returned receiver, or its status if it is not 200. The
/// thread ends at the latest with the limit of `agent`.
pub(crate) fn post_stream(
    agent: ureq::Agent,
    url: String,
    headers: Vec<(&'static str, String)>,
    body: String,
) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut request = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream");
        for (name, value) in &headers {
            request = request.header(*name, value);
        }
        let response = match request.send(body) {
            Ok(response) => response,
            Err(e) => {
                let _ = tx.send(Msg::Broken(e));
                return;
            }
        };
        if response.status().as_u16() != 200 {
            let _ = tx.send(Msg::Status(reply(response)));
            return;
        }
        let mut reader = BufReader::new(response.into_body().into_reader());
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buffer).into_owned();
                    if tx.send(Msg::Line(line)).is_err() {
                        break;
                    }
                }
            }
        }
    });
    rx
}

/// The next news of `rx`; `None` once the stream ended.
///
/// # Errors
///
/// [`ProviderError::Cancelled`] or [`ProviderError::Timeout`] while waiting.
pub(crate) fn recv(
    rx: &Receiver<Msg>,
    cancel: &Cancel,
    deadline: Instant,
) -> Result<Option<Msg>, ProviderError> {
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(ProviderError::Timeout);
        }
        match rx.recv_timeout(POLL) {
            Ok(msg) => return Ok(Some(msg)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

/// A server of `name` could not be reached.
pub(crate) fn unreachable(name: &str, error: &ureq::Error) -> ProviderError {
    match error {
        ureq::Error::Timeout(_) => ProviderError::Timeout,
        other => ProviderError::Failed(format!("{name} ist nicht erreichbar: {other}")),
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
