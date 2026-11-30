//! The Anthropic-API with an own key as provider (`docs/konzept.md`,
//! section Anbieter, and `docs/einstellungen.md`, section KI): requests
//! cost tokens on the account of the key.
//!
//! The key lies only in the keychain ([`KeyStore`]). A run sends one user
//! message to the Messages API, streamed, without tools and without a
//! system prompt: the API cannot reach the local MCP server of the app.

mod stream;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api_key::{self, KeyStore, Model};
use crate::chatgpt::CALL_LIMIT;
use crate::http::{self, Msg, agent};
use crate::{Cancel, Event, Outcome, Provider, ProviderError, Ready, Request};
use stream::Stream;

/// Key of the provider in settings and account in the keychain.
pub const ID: &str = "anthropic";
/// Name in the interface.
pub const NAME: &str = "Anthropic-API (eigener Schlüssel)";
/// Model without a choice in the settings.
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
/// Version of the API, header `anthropic-version`.
pub const VERSION: &str = "2026-10-21";
/// Most tokens an answer may have.
pub const MAX_TOKENS: u32 = 64000;
/// Shown without a key.
pub const NO_KEY: &str =
    "Kein Schlüssel für die Anthropic-API, Eintragen unter Einstellungen > KI.";

/// Name of the API in error texts.
const API: &str = "Anthropic-API";
/// How long a run may take unless the request sets [`Request::timeout`].
const RUN_LIMIT: Duration = Duration::from_secs(300);

/// Server of Anthropic; tests point it at a fake server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// e.g. `https://api.anthropic.com/v1`.
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            api: "https://api.anthropic.com/v1".to_owned(),
        }
    }
}

/// The provider Anthropic-API.
pub struct Anthropic {
    keys: Arc<dyn KeyStore>,
    endpoints: Endpoints,
    /// Model from the settings; `None` takes [`DEFAULT_MODEL`].
    model: Option<String>,
    run_limit: Duration,
}

impl std::fmt::Debug for Anthropic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Anthropic")
            .field("endpoints", &self.endpoints)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Anthropic {
    /// Building does not touch the keychain or the network.
    #[must_use]
    pub fn new(keys: Arc<dyn KeyStore>, endpoints: Endpoints, model: Option<String>) -> Self {
        Self {
            keys,
            endpoints,
            model,
            run_limit: RUN_LIMIT,
        }
    }

    fn headers(key: String) -> Vec<(&'static str, String)> {
        vec![
            ("x-api-key", key),
            ("anthropic-version", VERSION.to_owned()),
        ]
    }

    /// The models the key may use, as the API lists them, without those
    /// whose answers may not reach [`MAX_TOKENS`].
    ///
    /// # Errors
    ///
    /// [`ProviderError`] without a key, with a rejected key, a limit or
    /// an unreachable server.
    pub fn models(&self) -> Result<Vec<Model>, ProviderError> {
        let key = api_key::key(self.keys.as_ref(), ID, NO_KEY)?;
        let reply = http::get(
            &agent(Some(CALL_LIMIT)),
            &format!("{}/models?limit=1000", self.endpoints.api),
            &Self::headers(key),
        )
        .map_err(|e| http::unreachable(API, &e))?;
        if reply.status != 200 {
            return Err(api_key::http_error(API, &reply, &[], &mut |_| {}));
        }
        let list: Value = serde_json::from_str(&reply.body).unwrap_or_default();
        Ok(list["data"]
            .as_array()
            .into_iter()
            .flatten()
            // A model that cannot answer with MAX_TOKENS would fail every run.
            .filter(|m| {
                m["max_tokens"]
                    .as_u64()
                    .is_none_or(|max| max >= u64::from(MAX_TOKENS))
            })
            .filter_map(|m| {
                let id = m["id"].as_str()?.to_owned();
                let name = m["display_name"]
                    .as_str()
                    .filter(|n| !n.is_empty())
                    .map_or_else(|| id.clone(), str::to_owned);
                Some(Model { id, name })
            })
            .collect())
    }
}

impl Provider for Anthropic {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn model(&self) -> Option<String> {
        Some(
            self.model
                .clone()
                .unwrap_or_else(|| DEFAULT_MODEL.to_owned()),
        )
    }

    /// Asks for the list of models: that checks the key without token costs.
    fn check(&self) -> Result<Ready, ProviderError> {
        let key = api_key::key(self.keys.as_ref(), ID, NO_KEY)?;
        self.models()?;
        Ok(Ready {
            version: "Messages API".to_owned(),
            auth_method: format!("Schlüssel {}", api_key::hint(&key)),
            path: None,
        })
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
        let key = api_key::key(self.keys.as_ref(), ID, NO_KEY)?;
        let deadline = Instant::now() + request.timeout.unwrap_or(self.run_limit);
        let model = request
            .model
            .clone()
            .or_else(|| self.model.clone())
            .unwrap_or_else(|| DEFAULT_MODEL.to_owned());
        let body = serde_json::json!({
            "model": model,
            "max_tokens": MAX_TOKENS,
            "messages": [{ "role": "user", "content": request.prompt }],
            "stream": true,
        })
        .to_string();
        // The reading thread ends at the latest with the limit of its agent.
        let limit = deadline.saturating_duration_since(Instant::now()) + Duration::from_secs(5);
        let rx = http::post_stream(
            agent(Some(limit)),
            format!("{}/messages", self.endpoints.api),
            Self::headers(key),
            body,
        );
        let mut stream = Stream::default();
        while !stream.is_done() {
            match http::recv(&rx, cancel, deadline)? {
                Some(Msg::Line(line)) => stream.line(&line, sink),
                Some(Msg::Status(reply)) => {
                    return Err(api_key::http_error(API, &reply, &[], sink));
                }
                Some(Msg::Broken(error)) => return Err(http::unreachable(API, &error)),
                None => break,
            }
        }
        match stream.finish(sink) {
            Some(Ok(text)) => Ok(Outcome {
                provider: ID,
                text,
                session_id: None,
            }),
            Some(Err(error)) => Err(error),
            None => Err(ProviderError::Failed(
                "Die Antwort brach vor dem Ende ab.".to_owned(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::{Anthropic, DEFAULT_MODEL, Endpoints, ID, MAX_TOKENS, NO_KEY, VERSION};
    use crate::api_key::{KeyStore, MemoryKeys, Model};
    use crate::fake::{Fake, Reply};
    use crate::http::now;
    use crate::{Cancel, Event, Provider, ProviderError, Request};

    const KEY: &str = "sk-ant-test-a1B2";

    fn answer() -> Reply {
        Reply::sse(&[
            json!({"type": "message_start", "message": {"id": "msg_1", "model": "claude-opus-5-5"}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "O"}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "K"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}}),
            json!({"type": "message_stop"}),
        ])
    }

    fn models() -> Reply {
        Reply::json(
            200,
            &json!({"data": [
                {"id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "type": "model"},
                {"id": "claude-haiku-5-5", "type": "model"},
                {"id": "claude-alt", "type": "model", "max_tokens": 32000},
            ]}),
        )
    }

    fn standard() -> Fake {
        Fake::start(|seen| match seen.path.as_str() {
            "/models" => models(),
            "/messages" => answer(),
            _ => Reply::json(404, &json!({})),
        })
    }

    fn provider(fake: &Fake, keys: MemoryKeys, model: Option<&str>) -> Anthropic {
        Anthropic::new(
            Arc::new(keys) as Arc<dyn KeyStore>,
            Endpoints {
                api: fake.url.clone(),
            },
            model.map(str::to_owned),
        )
    }

    fn run(provider: &Anthropic, request: &Request) -> (Result<String, ProviderError>, Vec<Event>) {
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

    #[test]
    fn run_streams_the_answer_with_the_default_model() {
        let fake = standard();
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        assert_eq!(anthropic.model().as_deref(), Some(DEFAULT_MODEL));
        let (result, events) = run(&anthropic, &prompt());
        assert_eq!(result, Ok("OK".into()));
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "msg_1".into(),
                    model: "claude-opus-5-5".into(),
                    api_key: true
                },
                Event::Text("O".into()),
                Event::Text("K".into()),
            ]
        );
        let sent = &fake.to("/messages")[0];
        assert_eq!(sent.method, "POST");
        assert_eq!(sent.header("x-api-key"), Some(KEY));
        assert_eq!(sent.header("anthropic-version"), Some(VERSION));
        assert_eq!(sent.header("authorization"), None);
        let body = sent.json();
        assert_eq!(body["model"], DEFAULT_MODEL);
        assert_eq!(body["max_tokens"], MAX_TOKENS);
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][0]["content"], "Sag OK");
        for absent in ["system", "tools", "thinking", "temperature"] {
            assert!(body.get(absent).is_none(), "{absent}");
        }
        // A run asks for no list of models.
        assert!(fake.to("/models").is_empty());
    }

    #[test]
    fn chosen_model_and_the_model_of_the_request() {
        let fake = standard();
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), Some("claude-haiku-5-5"));
        assert_eq!(anthropic.model().as_deref(), Some("claude-haiku-5-5"));
        let _ = run(&anthropic, &prompt());
        let request = Request {
            model: Some("claude-sonnet-5-5".into()),
            ..prompt()
        };
        let _ = run(&anthropic, &request);
        let sent = fake.to("/messages");
        assert_eq!(sent[0].json()["model"], "claude-haiku-5-5");
        assert_eq!(sent[1].json()["model"], "claude-sonnet-5-5");
    }

    #[test]
    fn check_and_models_ask_for_the_list() {
        let fake = standard();
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        let ready = anthropic.check().expect("bereit");
        assert_eq!(ready.version, "Messages API");
        assert_eq!(ready.auth_method, "Schlüssel …a1B2");
        assert_eq!(ready.path, None);
        assert_eq!(
            anthropic.models(),
            Ok(vec![
                Model {
                    id: "claude-opus-5-5".into(),
                    name: "Claude Opus 5.5".into()
                },
                Model {
                    id: "claude-haiku-5-5".into(),
                    name: "claude-haiku-5-5".into()
                },
            ])
        );
        let seen = &fake.to("/models")[0];
        assert_eq!(seen.method, "GET");
        assert_eq!(seen.query, "limit=1000");
        assert_eq!(seen.header("x-api-key"), Some(KEY));
        assert_eq!(seen.header("anthropic-version"), Some(VERSION));
        assert!(fake.to("/messages").is_empty());
    }

    #[test]
    fn without_a_key_nothing_is_sent() {
        let fake = standard();
        let anthropic = provider(&fake, MemoryKeys::default(), None);
        let missing = Err(ProviderError::Failed(NO_KEY.into()));
        assert_eq!(anthropic.check().map(|_| ()), missing);
        assert_eq!(anthropic.models().map(|_| ()), missing);
        assert_eq!(run(&anthropic, &prompt()).0.map(|_| ()), missing);
        assert!(fake.seen().is_empty());
    }

    #[test]
    fn a_rejected_key_and_other_errors() {
        let fake = Fake::start(|_| {
            Reply::json(
                401,
                &json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
            )
        });
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        let rejected = ProviderError::Failed("Die Anthropic-API lehnt den Schlüssel ab.".into());
        assert_eq!(anthropic.check(), Err(rejected.clone()));
        assert_eq!(run(&anthropic, &prompt()).0, Err(rejected));

        let fake = Fake::start(|_| {
            Reply::json(
                400,
                &json!({"type": "error", "error": {"type": "invalid_request_error", "message": "Modell unbekannt"}}),
            )
        });
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        assert_eq!(
            run(&anthropic, &prompt()).0,
            Err(ProviderError::Failed("Modell unbekannt".into()))
        );
    }

    #[test]
    fn limits_from_status_and_stream() {
        let fake = Fake::start(|_| {
            Reply::json(
                429,
                &json!({"type": "error", "error": {"type": "rate_limit_error", "message": "Zu viel"}}),
            )
            .with("retry-after", "60")
        });
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        let (result, events) = run(&anthropic, &prompt());
        let Err(ProviderError::Limit {
            resets_at: Some(at),
        }) = result
        else {
            panic!("{result:?}");
        };
        assert!(at >= now() + 59 && at <= now() + 61);
        assert_eq!(
            events,
            [Event::LimitReached {
                resets_at: Some(at)
            }]
        );

        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "message_start", "message": {"id": "msg_1", "model": "m"}}),
                json!({"type": "error", "error": {"type": "rate_limit_error", "message": "Zu viel"}}),
            ])
        });
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        let (result, events) = run(&anthropic, &prompt());
        assert_eq!(result, Err(ProviderError::Limit { resets_at: None }));
        assert_eq!(
            events.last(),
            Some(&Event::LimitReached { resets_at: None })
        );
    }

    #[test]
    fn refusal_and_a_broken_stream_fail() {
        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "message_start", "message": {"id": "msg_1", "model": "m"}}),
                json!({"type": "message_delta", "delta": {"stop_reason": "refusal"}}),
                json!({"type": "message_stop"}),
            ])
        });
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        assert_eq!(
            run(&anthropic, &prompt()).0,
            Err(ProviderError::Failed(
                "Die Anthropic-API lehnt die Anfrage ab.".into()
            ))
        );

        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "x"}}),
            ])
        });
        let anthropic = provider(&fake, MemoryKeys::with(ID, KEY), None);
        assert_eq!(
            run(&anthropic, &prompt()).0,
            Err(ProviderError::Failed(
                "Die Antwort brach vor dem Ende ab.".into()
            ))
        );
    }

    #[test]
    fn cancel_and_time_limit_end_a_run_that_hangs() {
        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "message_start", "message": {"id": "msg_1", "model": "m"}}),
            ])
            .held()
        });
        let anthropic = Arc::new(provider(&fake, MemoryKeys::with(ID, KEY), None));
        let cancel = Cancel::new();
        let running = {
            let anthropic = Arc::clone(&anthropic);
            let cancel = cancel.clone();
            thread::spawn(move || anthropic.run(&prompt(), &cancel, &mut |_| {}))
        };
        thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        cancel.cancel();
        assert_eq!(
            running.join().expect("Lauf").map(|o| o.text),
            Err(ProviderError::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(1));

        let request = Request {
            timeout: Some(Duration::from_millis(300)),
            ..prompt()
        };
        assert_eq!(run(&anthropic, &request).0, Err(ProviderError::Timeout));
    }
}
