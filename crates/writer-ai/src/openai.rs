//! The OpenAI-API with an own key as provider (`docs/konzept.md`, section
//! Anbieter, and `docs/einstellungen.md`, section KI): requests cost
//! tokens on the account of the key.
//!
//! The key lies only in the keychain ([`KeyStore`]). A run needs a model
//! chosen in the settings; it sends one user message to the Responses API
//! (`store: false`, streamed), without tools.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api_key::{self, KeyStore, Model};
use crate::chatgpt::stream::Stream;
use crate::chatgpt::{CALL_LIMIT, RESOURCE};
use crate::http::{self, Msg, agent};
use crate::{Cancel, Event, Outcome, Provider, ProviderError, Ready, Request};

/// Key of the provider in settings and account in the keychain.
pub const ID: &str = "openai";
/// Name in the interface.
pub const NAME: &str = "OpenAI-API (eigener Schlüssel)";
/// Shown without a key.
pub const NO_KEY: &str = "Kein Schlüssel für die OpenAI-API, Eintragen unter Einstellungen > KI.";
/// Shown without a chosen model.
pub const NO_MODEL: &str =
    "Für die OpenAI-API ist kein Modell gewählt, Wählen unter Einstellungen > KI.";

/// Name of the API in error texts.
const API: &str = "OpenAI-API";
/// Error codes that mean the limit or the credit of the account is used up.
const LIMIT_CODES: [&str; 2] = ["insufficient_quota", "rate_limit_exceeded"];
/// Parts of model IDs that are no models for text answers of the
/// Responses API without tools.
const NOT_TEXT: [&str; 9] = [
    "audio",
    "realtime",
    "tts",
    "transcribe",
    "image",
    "search",
    "embedding",
    "instruct",
    "deep-research",
];
/// How long a run may take unless the request sets [`Request::timeout`].
const RUN_LIMIT: Duration = Duration::from_secs(300);

/// Server of OpenAI; tests point it at a fake server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// e.g. `https://api.openai.com/v1`.
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            api: RESOURCE.to_owned(),
        }
    }
}

/// The provider OpenAI-API.
pub struct OpenAi {
    keys: Arc<dyn KeyStore>,
    endpoints: Endpoints,
    /// Model from the settings; without one the provider does not run.
    model: Option<String>,
    run_limit: Duration,
}

impl std::fmt::Debug for OpenAi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAi")
            .field("endpoints", &self.endpoints)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

/// Whether `id` names a model for text answers.
fn is_text_model(id: &str) -> bool {
    let family = id.starts_with("gpt-")
        || id.starts_with("chatgpt-")
        || id
            .strip_prefix('o')
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_digit());
    family && !NOT_TEXT.iter().any(|part| id.contains(part))
}

impl OpenAi {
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

    fn headers(key: &str) -> Vec<(&'static str, String)> {
        vec![("Authorization", format!("Bearer {key}"))]
    }

    /// The models for text the key may use, newest first.
    ///
    /// # Errors
    ///
    /// [`ProviderError`] without a key, with a rejected key, a limit or
    /// an unreachable server.
    pub fn models(&self) -> Result<Vec<Model>, ProviderError> {
        let key = api_key::key(self.keys.as_ref(), ID, NO_KEY)?;
        let reply = http::get(
            &agent(Some(CALL_LIMIT)),
            &format!("{}/models", self.endpoints.api),
            &Self::headers(&key),
        )
        .map_err(|e| http::unreachable(API, &e))?;
        if reply.status != 200 {
            return Err(api_key::http_error(API, &reply, &LIMIT_CODES, &mut |_| {}));
        }
        let list: Value = serde_json::from_str(&reply.body).unwrap_or_default();
        let mut models: Vec<(u64, String)> = list["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let id = m["id"].as_str().filter(|id| is_text_model(id))?;
                Some((m["created"].as_u64().unwrap_or(0), id.to_owned()))
            })
            .collect();
        models.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        Ok(models
            .into_iter()
            .map(|(_, id)| Model {
                name: id.clone(),
                id,
            })
            .collect())
    }
}

impl Provider for OpenAi {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn model(&self) -> Option<String> {
        self.model.clone()
    }

    /// Asks for the list of models: that checks the key without token
    /// costs. Without a chosen model the provider cannot run.
    fn check(&self) -> Result<Ready, ProviderError> {
        let key = api_key::key(self.keys.as_ref(), ID, NO_KEY)?;
        self.models()?;
        if self.model.is_none() {
            return Err(ProviderError::Failed(NO_MODEL.to_owned()));
        }
        Ok(Ready {
            version: "Responses API".to_owned(),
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
        let Some(model) = request.model.clone().or_else(|| self.model.clone()) else {
            return Err(ProviderError::Failed(NO_MODEL.to_owned()));
        };
        let key = api_key::key(self.keys.as_ref(), ID, NO_KEY)?;
        let deadline = Instant::now() + request.timeout.unwrap_or(self.run_limit);
        let body = serde_json::json!({
            "model": model,
            "input": [{ "role": "user", "content": request.prompt }],
            "store": false,
            "stream": true,
        })
        .to_string();
        // The reading thread ends at the latest with the limit of its agent.
        let limit = deadline.saturating_duration_since(Instant::now()) + Duration::from_secs(5);
        let rx = http::post_stream(
            agent(Some(limit)),
            format!("{}/responses", self.endpoints.api),
            Self::headers(&key),
            body,
        );
        let mut stream = Stream::new(true).with_limits(&LIMIT_CODES);
        while !stream.is_done() {
            match http::recv(&rx, cancel, deadline)? {
                Some(Msg::Line(line)) => stream.line(&line, sink),
                Some(Msg::Status(reply)) => {
                    return Err(api_key::http_error(API, &reply, &LIMIT_CODES, sink));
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

    use super::{Endpoints, ID, NO_KEY, NO_MODEL, OpenAi, is_text_model};
    use crate::api_key::{KeyStore, MemoryKeys, Model};
    use crate::fake::{Fake, Reply};
    use crate::http::now;
    use crate::{Cancel, Event, Provider, ProviderError, Request};

    const KEY: &str = "sk-proj-test-c3D4";

    fn answer() -> Reply {
        Reply::sse(&[
            json!({"type": "response.created", "response": {"id": "resp_1", "model": "gpt-test"}}),
            json!({"type": "response.output_text.delta", "delta": "O"}),
            json!({"type": "response.output_text.delta", "delta": "K"}),
            json!({"type": "response.completed", "response": {"id": "resp_1"}}),
        ])
    }

    fn standard() -> Fake {
        Fake::start(|seen| match seen.path.as_str() {
            "/models" => Reply::json(
                200,
                &json!({"data": [
                    {"id": "gpt-alt", "created": 100},
                    {"id": "text-embedding-3-large", "created": 300},
                    {"id": "gpt-neu", "created": 200},
                    {"id": "gpt-neu-realtime", "created": 250},
                    {"id": "o9", "created": 150},
                    {"id": "omni-moderation", "created": 400},
                    {"id": "gpt-image-2", "created": 260},
                    {"id": "dall-e-3", "created": 50},
                    {"id": "chatgpt-latest", "created": 120},
                ]}),
            ),
            "/responses" => answer(),
            _ => Reply::json(404, &json!({})),
        })
    }

    fn provider(fake: &Fake, keys: MemoryKeys, model: Option<&str>) -> OpenAi {
        OpenAi::new(
            Arc::new(keys) as Arc<dyn KeyStore>,
            Endpoints {
                api: fake.url.clone(),
            },
            model.map(str::to_owned),
        )
    }

    fn run(provider: &OpenAi, request: &Request) -> (Result<String, ProviderError>, Vec<Event>) {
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
    fn only_models_for_text() {
        for id in ["gpt-5.5", "gpt-4o-mini", "chatgpt-latest", "o3", "o9-pro"] {
            assert!(is_text_model(id), "{id}");
        }
        for id in [
            "omni-moderation-latest",
            "gpt-4o-audio-preview",
            "gpt-realtime",
            "gpt-4o-mini-tts",
            "gpt-4o-transcribe",
            "gpt-image-1",
            "gpt-4o-search-preview",
            "text-embedding-3-small",
            "gpt-3.5-turbo-instruct",
            "o3-deep-research",
            "dall-e-3",
            "whisper-1",
        ] {
            assert!(!is_text_model(id), "{id}");
        }
    }

    #[test]
    fn run_streams_the_answer_with_the_chosen_model() {
        let fake = standard();
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        assert_eq!(openai.model().as_deref(), Some("gpt-neu"));
        let (result, events) = run(&openai, &prompt());
        assert_eq!(result, Ok("OK".into()));
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "resp_1".into(),
                    model: "gpt-test".into(),
                    api_key: true
                },
                Event::Text("O".into()),
                Event::Text("K".into()),
            ]
        );
        let sent = &fake.to("/responses")[0];
        assert_eq!(sent.method, "POST");
        assert_eq!(
            sent.header("authorization"),
            Some("Bearer sk-proj-test-c3D4")
        );
        let body = sent.json();
        assert_eq!(body["model"], "gpt-neu");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body["input"][0]["role"], "user");
        assert_eq!(body["input"][0]["content"], "Sag OK");
        assert!(body.get("tools").is_none());
        assert!(fake.to("/models").is_empty());

        let request = Request {
            model: Some("o9".into()),
            ..prompt()
        };
        let _ = run(&openai, &request);
        assert_eq!(fake.to("/responses")[1].json()["model"], "o9");
    }

    #[test]
    fn without_a_model_nothing_runs_the_check_says_so() {
        let fake = standard();
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), None);
        assert_eq!(openai.model(), None);
        let missing = ProviderError::Failed(NO_MODEL.into());
        assert_eq!(run(&openai, &prompt()).0, Err(missing.clone()));
        assert!(fake.to("/responses").is_empty());
        // The check still tests the key first.
        assert_eq!(openai.check(), Err(missing));
        assert_eq!(fake.to("/models").len(), 1);
    }

    #[test]
    fn check_and_models_list_text_models_newest_first() {
        let fake = standard();
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        let ready = openai.check().expect("bereit");
        assert_eq!(ready.version, "Responses API");
        assert_eq!(ready.auth_method, "Schlüssel …c3D4");
        let ids: Vec<String> = openai
            .models()
            .expect("Modelle")
            .into_iter()
            .map(|Model { id, .. }| id)
            .collect();
        assert_eq!(ids, ["gpt-neu", "o9", "chatgpt-latest", "gpt-alt"]);
        let seen = &fake.to("/models")[0];
        assert_eq!(seen.method, "GET");
        assert_eq!(
            seen.header("authorization"),
            Some("Bearer sk-proj-test-c3D4")
        );
    }

    #[test]
    fn without_a_key_nothing_is_sent() {
        let fake = standard();
        let openai = provider(&fake, MemoryKeys::default(), Some("gpt-neu"));
        let missing = Err(ProviderError::Failed(NO_KEY.into()));
        assert_eq!(openai.check().map(|_| ()), missing);
        assert_eq!(openai.models().map(|_| ()), missing);
        assert_eq!(run(&openai, &prompt()).0.map(|_| ()), missing);
        assert!(fake.seen().is_empty());
    }

    #[test]
    fn rejected_key_limits_and_errors() {
        let fake = Fake::start(|_| {
            Reply::json(
                401,
                &json!({"error": {"code": "invalid_api_key", "message": "Incorrect API key"}}),
            )
        });
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        let rejected = ProviderError::Failed("Die OpenAI-API lehnt den Schlüssel ab.".into());
        assert_eq!(openai.check(), Err(rejected.clone()));
        assert_eq!(run(&openai, &prompt()).0, Err(rejected));

        let fake = Fake::start(|_| {
            Reply::json(
                429,
                &json!({"error": {"code": "rate_limit_exceeded", "message": "Zu viel"}}),
            )
            .with("retry-after", "20")
        });
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        let (result, events) = run(&openai, &prompt());
        let Err(ProviderError::Limit {
            resets_at: Some(at),
        }) = result
        else {
            panic!("{result:?}");
        };
        assert!(at >= now() + 19 && at <= now() + 21);
        assert_eq!(
            events,
            [Event::LimitReached {
                resets_at: Some(at)
            }]
        );

        let fake = Fake::start(|_| {
            Reply::json(
                429,
                &json!({"error": {"code": "insufficient_quota", "message": "Kein Guthaben"}}),
            )
        });
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        assert_eq!(
            run(&openai, &prompt()).0,
            Err(ProviderError::Limit { resets_at: None })
        );

        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "response.output_text.delta", "delta": "Hal"}),
                json!({"type": "response.failed", "response": {"error": {"code": "rate_limit_exceeded", "message": "Zu viel"}}}),
            ])
        });
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        let (result, events) = run(&openai, &prompt());
        assert_eq!(result, Err(ProviderError::Limit { resets_at: None }));
        assert_eq!(
            events.last(),
            Some(&Event::LimitReached { resets_at: None })
        );

        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "response.output_text.delta", "delta": "Hal"}),
                json!({"type": "response.failed", "response": {"error": {"code": "server_error", "message": "Kaputt"}}}),
            ])
        });
        let openai = provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu"));
        assert_eq!(
            run(&openai, &prompt()).0,
            Err(ProviderError::Failed("Kaputt".into()))
        );
    }

    #[test]
    fn cancel_ends_a_run_that_hangs() {
        let fake = Fake::start(|_| {
            Reply::sse(&[
                json!({"type": "response.created", "response": {"id": "r", "model": "m"}}),
            ])
            .held()
        });
        let openai = Arc::new(provider(&fake, MemoryKeys::with(ID, KEY), Some("gpt-neu")));
        let cancel = Cancel::new();
        let running = {
            let openai = Arc::clone(&openai);
            let cancel = cancel.clone();
            thread::spawn(move || openai.run(&prompt(), &cancel, &mut |_| {}))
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
