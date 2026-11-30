//! Local models as providers (`docs/konzept.md`, section Anbieter, and
//! `docs/einstellungen.md`, section Ollama und LM Studio): Ollama and
//! LM Studio over their OpenAI-compatible HTTP interface, without a key
//! and without token costs.
//!
//! The address comes from the settings, by default the server on this
//! computer. A run needs a model chosen in the settings; it sends one user
//! message to `/v1/chat/completions` (streamed), without tools. Whether
//! the provider counts as local for „Nur lokal“ follows from its address
//! ([`is_loopback`]).

use std::net::IpAddr;
use std::time::{Duration, Instant};

use serde_json::Value;
use writer_core::AiSettings;

use crate::api_key::Model;
use crate::chatgpt::CALL_LIMIT;
use crate::http::{self, Msg, Reply, agent};
use crate::{Cancel, Event, Outcome, Provider, ProviderError, Ready, Request};

/// How long a run may take unless the request sets [`Request::timeout`].
const RUN_LIMIT: Duration = Duration::from_secs(300);

/// Which local server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ollama,
    LmStudio,
}

impl Kind {
    /// Both, in the order the settings show them.
    pub const ALL: [Self; 2] = [Self::Ollama, Self::LmStudio];

    /// Key of the provider in the settings.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::LmStudio => "lm-studio",
        }
    }

    /// Name in the interface.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
        }
    }

    /// Address of the server without one in the settings.
    #[must_use]
    pub const fn default_url(self) -> &'static str {
        match self {
            Self::Ollama => "http://localhost:11434",
            Self::LmStudio => "http://localhost:1234",
        }
    }

    /// The kind with the key `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Address of this kind in `ai`, as written there.
    #[must_use]
    pub fn url_in(self, ai: &AiSettings) -> Option<&str> {
        match self {
            Self::Ollama => ai.ollama_url.as_deref(),
            Self::LmStudio => ai.lm_studio_url.as_deref(),
        }
    }

    /// Model of this kind in `ai`.
    #[must_use]
    pub fn model_in(self, ai: &AiSettings) -> Option<String> {
        match self {
            Self::Ollama => ai.ollama_model.clone(),
            Self::LmStudio => ai.lm_studio_model.clone(),
        }
    }
}

/// The address the provider talks to: `url` trimmed, with `http://` in
/// front if it names no scheme and without `/` or `/v1` at the end; empty
/// or `None` gives [`Kind::default_url`].
#[must_use]
pub fn base_url(kind: Kind, url: Option<&str>) -> String {
    let url = url.map(str::trim).unwrap_or_default();
    if url.is_empty() {
        return kind.default_url().to_owned();
    }
    let mut url = if url.contains("://") {
        url.to_owned()
    } else {
        format!("http://{url}")
    };
    loop {
        let trimmed = url.trim_end_matches('/');
        let trimmed = trimmed.strip_suffix("/v1").unwrap_or(trimmed);
        if trimmed.len() == url.len() {
            return url;
        }
        url = trimmed.to_owned();
    }
}

/// Whether `url` points at this computer: the host is `localhost`, an
/// address of `127.0.0.0/8` or `::1`. An address that cannot be read does
/// not.
#[must_use]
pub fn is_loopback(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    }
}

/// The provider for a local server.
#[derive(Debug, Clone)]
pub struct Local {
    kind: Kind,
    url: String,
    /// Model from the settings; without one the provider does not run.
    model: Option<String>,
    run_limit: Duration,
}

impl Local {
    /// Building does not touch the network. `url` as in the settings,
    /// see [`base_url`].
    #[must_use]
    pub fn new(kind: Kind, url: Option<&str>, model: Option<String>) -> Self {
        Self {
            kind,
            url: base_url(kind, url),
            model,
            run_limit: RUN_LIMIT,
        }
    }

    /// The provider of `kind` as the settings `ai` describe it.
    #[must_use]
    pub fn from_settings(kind: Kind, ai: &AiSettings) -> Self {
        Self::new(kind, kind.url_in(ai), kind.model_in(ai))
    }

    /// The address it talks to.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Text without a chosen model.
    fn no_model(&self) -> String {
        format!(
            "Für {} ist kein Modell gewählt, Wählen unter Einstellungen > KI.",
            self.kind.name()
        )
    }

    /// The server could not be reached; a run that took too long stays a
    /// timeout.
    fn unreachable(&self, error: &ureq::Error) -> ProviderError {
        match error {
            // No connection within its time: the computer is off or away.
            ureq::Error::Timeout(ureq::Timeout::Connect | ureq::Timeout::Resolve) => {
                self.not_answering()
            }
            ureq::Error::Timeout(_) => ProviderError::Timeout,
            _ => self.not_answering(),
        }
    }

    /// The server does not answer at its address.
    fn not_answering(&self) -> ProviderError {
        ProviderError::Failed(format!(
            "{} antwortet nicht unter {}.",
            self.kind.name(),
            self.url
        ))
    }

    /// The models installed on the server, in its order; models for
    /// embeddings are left out.
    ///
    /// # Errors
    ///
    /// [`ProviderError`] if the server does not answer (also within the
    /// time of a call, so a computer that is off is named with its
    /// address), answers with an error or with something that is no list
    /// of models.
    pub fn models(&self) -> Result<Vec<Model>, ProviderError> {
        let reply = http::get(
            &agent(Some(CALL_LIMIT)),
            &format!("{}/v1/models", self.url),
            &[],
        )
        .map_err(|_| self.not_answering())?;
        let other = || {
            ProviderError::Failed(format!(
                "Unter {} antwortet kein Server von {}.",
                self.url,
                self.kind.name()
            ))
        };
        // Both servers always know the path; another web server does not.
        if reply.status == 404 {
            return Err(other());
        }
        if reply.status != 200 {
            return Err(http_error(&reply));
        }
        let list: Value = serde_json::from_str(&reply.body).unwrap_or_default();
        let list = match &list["data"] {
            Value::Array(list) => list.as_slice(),
            // Ollama without installed models sends `null`.
            Value::Null if list.get("data").is_some() => &[],
            _ => return Err(other()),
        };
        Ok(list
            .iter()
            .filter_map(|m| m["id"].as_str())
            .filter(|id| !id.to_ascii_lowercase().contains("embed"))
            .map(|id| Model {
                id: id.to_owned(),
                name: id.to_owned(),
            })
            .collect())
    }

    /// The rest of [`Provider::check`] once [`Local::models`] answered:
    /// without a chosen model the provider cannot run, else it is ready
    /// with its version and address. Asks the list of models only through
    /// the caller, so a check of the settings needs one request for both.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Failed`] without a chosen model.
    pub fn ready(&self) -> Result<Ready, ProviderError> {
        if self.model.is_none() {
            return Err(ProviderError::Failed(self.no_model()));
        }
        Ok(Ready {
            version: self.version(),
            auth_method: self.url.clone(),
            path: None,
        })
    }

    /// The version text for [`Ready::version`].
    fn version(&self) -> String {
        match self.kind {
            Kind::LmStudio => self.kind.name().to_owned(),
            Kind::Ollama => {
                let version = http::get(
                    &agent(Some(CALL_LIMIT)),
                    &format!("{}/api/version", self.url),
                    &[],
                )
                .ok()
                .filter(|reply| reply.status == 200)
                .and_then(|reply| serde_json::from_str::<Value>(&reply.body).ok())
                .and_then(|v| v["version"].as_str().map(str::to_owned))
                .filter(|v| !v.is_empty());
                match version {
                    Some(version) => format!("Ollama {version}"),
                    None => "Ollama".to_owned(),
                }
            }
        }
    }
}

/// The error of an answer that is not 200: `error.message`, `error` as
/// text or the status.
fn http_error(reply: &Reply) -> ProviderError {
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    ProviderError::Failed(
        error_text(&body["error"]).unwrap_or_else(|| format!("HTTP {}", reply.status)),
    )
}

/// The message of an `error` field, if it has one.
fn error_text(error: &Value) -> Option<String> {
    error["message"]
        .as_str()
        .or_else(|| error.as_str())
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
}

impl Provider for Local {
    fn id(&self) -> &'static str {
        self.kind.id()
    }

    fn name(&self) -> &'static str {
        self.kind.name()
    }

    fn model(&self) -> Option<String> {
        self.model.clone()
    }

    /// Asks for the list of models: that shows whether the server runs
    /// without loading a model. Without a chosen model the provider cannot
    /// run. [`Ready::auth_method`] holds the address.
    fn check(&self) -> Result<Ready, ProviderError> {
        self.models()?;
        self.ready()
    }

    /// `mcp` and `resume` are ignored: no tools, every run a new answer.
    fn run(
        &self,
        request: &Request,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Event),
    ) -> Result<Outcome, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let Some(model) = request.model.clone().or_else(|| self.model.clone()) else {
            return Err(ProviderError::Failed(self.no_model()));
        };
        let deadline = Instant::now() + request.timeout.unwrap_or(self.run_limit);
        let body = serde_json::json!({
            "model": model,
            "messages": [{ "role": "user", "content": request.prompt }],
            "stream": true,
        })
        .to_string();
        // The reading thread ends at the latest with the limit of its agent.
        let limit = deadline.saturating_duration_since(Instant::now()) + Duration::from_secs(5);
        let rx = http::post_stream(
            agent(Some(limit)),
            format!("{}/v1/chat/completions", self.url),
            Vec::new(),
            body,
        );
        let mut stream = Chunks::new(model);
        while !stream.done {
            match http::recv(&rx, cancel, deadline)? {
                Some(Msg::Line(line)) => stream.line(&line, sink)?,
                Some(Msg::Status(reply)) => return Err(http_error(&reply)),
                Some(Msg::Broken(error)) => return Err(self.unreachable(&error)),
                None => break,
            }
        }
        if !stream.done {
            return Err(ProviderError::Failed(
                "Die Antwort brach vor dem Ende ab.".to_owned(),
            ));
        }
        Ok(Outcome {
            provider: self.kind.id(),
            text: stream.text,
            session_id: None,
        })
    }
}

/// Reads the streamed answer of `/v1/chat/completions`: `data:` lines with
/// one chunk each, ending with `[DONE]` or a `finish_reason`.
struct Chunks {
    /// Model asked for, shown if a chunk names none.
    model: String,
    started: bool,
    done: bool,
    text: String,
}

impl Chunks {
    fn new(model: String) -> Self {
        Self {
            model,
            started: false,
            done: false,
            text: String::new(),
        }
    }

    /// Handles one line of the stream.
    fn line(&mut self, line: &str, sink: &mut dyn FnMut(Event)) -> Result<(), ProviderError> {
        let Some(data) = line.trim().strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            return Ok(());
        };
        if !chunk["error"].is_null() {
            let message = error_text(&chunk["error"])
                .unwrap_or_else(|| "Der Server meldet einen Fehler.".to_owned());
            return Err(ProviderError::Failed(message));
        }
        if !self.started {
            self.started = true;
            sink(Event::Started {
                session_id: chunk["id"].as_str().unwrap_or_default().to_owned(),
                model: chunk["model"]
                    .as_str()
                    .filter(|m| !m.is_empty())
                    .unwrap_or(&self.model)
                    .to_owned(),
                api_key: false,
            });
        }
        let choice = &chunk["choices"][0];
        if let Some(text) = choice["delta"]["content"]
            .as_str()
            .filter(|t| !t.is_empty())
        {
            self.text.push_str(text);
            sink(Event::Text(text.to_owned()));
        }
        if choice["finish_reason"]
            .as_str()
            .is_some_and(|r| !r.is_empty())
        {
            self.done = true;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::{Kind, Local, base_url, is_loopback};
    use crate::api_key::Model;
    use crate::fake::{Fake, Reply};
    use crate::{Cancel, Event, Provider, ProviderError, Request};

    /// A stream of chunks as the servers send it, `data:` lines only.
    fn chunks(chunks: &[Value], done: bool) -> Reply {
        let mut body: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
        if done {
            body.push_str("data: [DONE]\n\n");
        }
        Reply::stream(body)
    }

    fn chunk(content: &str, finish: Option<&str>) -> Value {
        json!({
            "id": "chatcmpl-7",
            "object": "chat.completion.chunk",
            "model": "qwen3:8b",
            "choices": [{
                "index": 0,
                "delta": {"role": "assistant", "content": content},
                "finish_reason": finish,
            }],
        })
    }

    fn answer() -> Reply {
        chunks(
            &[
                json!({"id": "chatcmpl-7", "model": "qwen3:8b", "choices": [{"index": 0, "delta": {"role": "assistant", "reasoning": "Hm"}, "finish_reason": null}]}),
                chunk("O", None),
                chunk("", None),
                chunk("K", None),
                chunk("", Some("stop")),
            ],
            true,
        )
    }

    fn standard() -> Fake {
        Fake::start(|seen| match seen.path.as_str() {
            "/v1/models" => Reply::json(
                200,
                &json!({"object": "list", "data": [
                    {"id": "qwen3:8b", "object": "model"},
                    {"id": "nomic-embed-text:latest", "object": "model"},
                    {"id": "gemma3:4b", "object": "model"},
                    {"id": "text-Embedding-nomic-v1.5", "object": "model"},
                ]}),
            ),
            "/api/version" => Reply::json(200, &json!({"version": "0.13.0"})),
            "/v1/chat/completions" => answer(),
            _ => Reply::json(404, &json!({"error": "404 page not found"})),
        })
    }

    fn ollama(fake: &Fake, model: Option<&str>) -> Local {
        Local::new(Kind::Ollama, Some(&fake.url), model.map(str::to_owned))
    }

    fn run(provider: &Local, request: &Request) -> (Result<String, ProviderError>, Vec<Event>) {
        let mut events = Vec::new();
        let result = provider
            .run(request, &Cancel::new(), &mut |e| events.push(e))
            .map(|o| o.text);
        (result, events)
    }

    fn prompt() -> Request {
        Request {
            prompt: "Sag OK".into(),
            ..Request::default()
        }
    }

    /// An address where nothing listens.
    fn nobody() -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("Port");
        let url = format!("http://{}", listener.local_addr().expect("Adresse"));
        drop(listener);
        url
    }

    #[test]
    fn kinds_have_ids_names_and_default_addresses() {
        assert_eq!(Kind::Ollama.id(), "ollama");
        assert_eq!(Kind::LmStudio.id(), "lm-studio");
        assert_eq!(Kind::Ollama.name(), "Ollama");
        assert_eq!(Kind::LmStudio.name(), "LM Studio");
        assert_eq!(Kind::from_id("lm-studio"), Some(Kind::LmStudio));
        assert_eq!(Kind::from_id("openai"), None);
        assert_eq!(base_url(Kind::Ollama, None), "http://localhost:11434");
        assert_eq!(
            base_url(Kind::LmStudio, Some("  ")),
            "http://localhost:1234"
        );
    }

    #[test]
    fn base_url_trims_slashes_and_v1() {
        for (written, used) in [
            ("http://mac.local:11434", "http://mac.local:11434"),
            (" http://mac.local:11434/ ", "http://mac.local:11434"),
            ("http://mac.local:11434/v1", "http://mac.local:11434"),
            ("http://mac.local:11434/v1/", "http://mac.local:11434"),
            ("http://mac.local:11434//v1//", "http://mac.local:11434"),
            ("192.168.1.5:1234", "http://192.168.1.5:1234"),
            (
                "https://ki.example.org/ollama",
                "https://ki.example.org/ollama",
            ),
        ] {
            assert_eq!(base_url(Kind::Ollama, Some(written)), used, "{written}");
        }
    }

    #[test]
    fn loopback_only_for_this_computer() {
        for url in [
            "http://localhost:11434",
            "http://LOCALHOST:1234",
            "http://127.0.0.1:11434",
            "http://127.1.2.3",
            "http://[::1]:11434",
        ] {
            assert!(is_loopback(url), "{url}");
        }
        for url in [
            "http://192.168.1.5:11434",
            "http://mac.local:11434",
            "http://localhost.example.org",
            "http://[::2]:1",
            "kein url",
            "",
        ] {
            assert!(!is_loopback(url), "{url}");
        }
    }

    #[test]
    fn models_leave_out_embeddings_in_the_order_of_the_server() {
        let fake = standard();
        let models = ollama(&fake, None).models().expect("Modelle");
        assert_eq!(
            models,
            [
                Model {
                    id: "qwen3:8b".into(),
                    name: "qwen3:8b".into()
                },
                Model {
                    id: "gemma3:4b".into(),
                    name: "gemma3:4b".into()
                },
            ]
        );
        let seen = &fake.to("/v1/models")[0];
        assert_eq!(seen.method, "GET");
        assert_eq!(seen.header("authorization"), None);
    }

    #[test]
    fn check_names_version_and_address() {
        let fake = standard();
        let ready = ollama(&fake, Some("qwen3:8b")).check().expect("bereit");
        assert_eq!(ready.version, "Ollama 0.13.0");
        assert_eq!(ready.auth_method, fake.url);
        assert_eq!(ready.path, None);

        let studio = Local::new(Kind::LmStudio, Some(&fake.url), Some("gemma3:4b".into()));
        assert_eq!(studio.check().expect("bereit").version, "LM Studio");

        // Without the version the check still passes.
        let fake = Fake::start(|seen| match seen.path.as_str() {
            "/v1/models" => Reply::json(200, &json!({"data": []})),
            _ => Reply::json(404, &json!({})),
        });
        let ready = ollama(&fake, Some("qwen3:8b")).check().expect("bereit");
        assert_eq!(ready.version, "Ollama");
    }

    #[test]
    fn without_a_model_nothing_runs_the_check_says_so() {
        let fake = standard();
        let local = ollama(&fake, None);
        assert_eq!(local.model(), None);
        let missing = ProviderError::Failed(
            "Für Ollama ist kein Modell gewählt, Wählen unter Einstellungen > KI.".into(),
        );
        assert_eq!(run(&local, &prompt()).0, Err(missing.clone()));
        assert!(fake.to("/v1/chat/completions").is_empty());
        // The check still asks whether the server runs.
        assert_eq!(local.check(), Err(missing.clone()));
        assert_eq!(fake.to("/v1/models").len(), 1);
        // The rest of the check asks nothing more.
        assert_eq!(local.ready(), Err(missing));
        assert_eq!(fake.to("/v1/models").len(), 1);
    }

    #[test]
    fn run_streams_the_answer_with_the_chosen_model() {
        let fake = standard();
        let local = ollama(&fake, Some("qwen3:8b"));
        assert_eq!(local.id(), "ollama");
        assert_eq!(local.name(), "Ollama");
        assert_eq!(local.model().as_deref(), Some("qwen3:8b"));
        let mut events = Vec::new();
        let outcome = local
            .run(&prompt(), &Cancel::new(), &mut |e| events.push(e))
            .expect("Antwort");
        assert_eq!(outcome.text, "OK");
        assert_eq!(outcome.provider, "ollama");
        assert_eq!(outcome.session_id, None);
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "chatcmpl-7".into(),
                    model: "qwen3:8b".into(),
                    api_key: false
                },
                Event::Text("O".into()),
                Event::Text("K".into()),
            ]
        );
        let sent = &fake.to("/v1/chat/completions")[0];
        assert_eq!(sent.method, "POST");
        assert_eq!(sent.header("authorization"), None);
        let body = sent.json();
        assert_eq!(body["model"], "qwen3:8b");
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][0]["content"], "Sag OK");
        assert!(body.get("tools").is_none());
        assert!(fake.to("/v1/models").is_empty());

        let request = Request {
            model: Some("gemma3:4b".into()),
            ..prompt()
        };
        let _ = run(&local, &request);
        assert_eq!(
            fake.to("/v1/chat/completions")[1].json()["model"],
            "gemma3:4b"
        );
    }

    #[test]
    fn done_alone_or_finish_reason_alone_end_the_answer() {
        let fake = Fake::start(|_| chunks(&[chunk("Ja", None)], true));
        let local = Local::new(Kind::LmStudio, Some(&fake.url), Some("m".into()));
        assert_eq!(run(&local, &prompt()).0, Ok("Ja".into()));

        let fake = Fake::start(|_| chunks(&[chunk("Ja", Some("length"))], false));
        let local = Local::new(Kind::LmStudio, Some(&fake.url), Some("m".into()));
        assert_eq!(run(&local, &prompt()).0, Ok("Ja".into()));
    }

    #[test]
    fn a_stream_without_end_or_with_an_error_fails() {
        let fake = Fake::start(|_| chunks(&[chunk("Hal", None)], false));
        let local = ollama(&fake, Some("qwen3:8b"));
        assert_eq!(
            run(&local, &prompt()).0,
            Err(ProviderError::Failed(
                "Die Antwort brach vor dem Ende ab.".into()
            ))
        );

        let fake = Fake::start(|_| {
            chunks(
                &[
                    chunk("Hal", None),
                    json!({"error": {"message": "Speicher voll", "type": "api_error"}}),
                ],
                false,
            )
        });
        let local = ollama(&fake, Some("qwen3:8b"));
        let (result, events) = run(&local, &prompt());
        assert_eq!(result, Err(ProviderError::Failed("Speicher voll".into())));
        assert_eq!(events.last(), Some(&Event::Text("Hal".into())));
    }

    #[test]
    fn errors_of_the_server() {
        let fake = Fake::start(|_| {
            Reply::json(
                404,
                &json!({"error": {"message": "model \"x\" not found, try pulling it first", "type": "api_error"}}),
            )
        });
        let local = ollama(&fake, Some("x"));
        let not_found = ProviderError::Failed("model \"x\" not found, try pulling it first".into());
        assert_eq!(run(&local, &prompt()).0, Err(not_found));
        // Without the list of models it is no server of Ollama.
        assert_eq!(
            local.check(),
            Err(ProviderError::Failed(format!(
                "Unter {} antwortet kein Server von Ollama.",
                fake.url
            )))
        );

        let fake = Fake::start(|_| Reply::json(400, &json!({"error": "Kein Modell geladen"})));
        let local = Local::new(Kind::LmStudio, Some(&fake.url), Some("m".into()));
        assert_eq!(
            run(&local, &prompt()).0,
            Err(ProviderError::Failed("Kein Modell geladen".into()))
        );

        let fake = Fake::start(|_| Reply::json(500, &json!({})));
        let local = Local::new(Kind::LmStudio, Some(&fake.url), Some("m".into()));
        assert_eq!(
            local.models(),
            Err(ProviderError::Failed("HTTP 500".into()))
        );

        // Another web server that answers every path is no local server.
        let fake = Fake::start(|_| Reply::stream("<html>Router</html>".into()));
        let local = ollama(&fake, Some("qwen3:8b"));
        let wrong = ProviderError::Failed(format!(
            "Unter {} antwortet kein Server von Ollama.",
            fake.url
        ));
        assert_eq!(local.models(), Err(wrong.clone()));
        assert_eq!(local.check(), Err(wrong));

        // Ollama without installed models lists none.
        let fake = Fake::start(|_| Reply::json(200, &json!({"object": "list", "data": null})));
        assert_eq!(ollama(&fake, None).models(), Ok(Vec::new()));
    }

    #[test]
    fn a_server_that_is_off_is_named_with_its_address() {
        let url = nobody();
        let local = Local::new(Kind::Ollama, Some(&url), Some("qwen3:8b".into()));
        let off = ProviderError::Failed(format!("Ollama antwortet nicht unter {url}."));
        assert_eq!(local.check(), Err(off.clone()));
        assert_eq!(local.models(), Err(off.clone()));
        assert_eq!(run(&local, &prompt()).0, Err(off));

        let local = Local::new(Kind::LmStudio, Some(&format!("{url}/v1/")), None);
        assert_eq!(local.url(), url);
        assert_eq!(
            local.check(),
            Err(ProviderError::Failed(format!(
                "LM Studio antwortet nicht unter {url}."
            )))
        );
    }

    #[test]
    fn cancel_ends_a_run_that_hangs() {
        let fake = Fake::start(|_| chunks(&[chunk("Hal", None)], false).held());
        let local = Arc::new(ollama(&fake, Some("qwen3:8b")));
        let cancel = Cancel::new();
        let running = {
            let local = Arc::clone(&local);
            let cancel = cancel.clone();
            thread::spawn(move || local.run(&prompt(), &cancel, &mut |_| {}))
        };
        thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        cancel.cancel();
        assert_eq!(
            running.join().expect("Lauf").map(|o| o.text),
            Err(ProviderError::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
