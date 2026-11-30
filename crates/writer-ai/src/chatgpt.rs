//! ChatGPT as provider over Sign in with ChatGPT (`docs/konzept.md`,
//! section Anbieter, and `docs/einstellungen.md`, section KI): requests
//! run on the plan of the user, without an API key and without token costs.
//!
//! The sign-in ([`oauth::SignIn`]) happens in the browser of the system;
//! registration and tokens lie only in the keychain ([`store`]). Before
//! every run an access token that ends within 60 s is refreshed. A run
//! sends one user message to the Responses API (`store: false`, streamed)
//! and gets no tools: the API of OpenAI cannot reach the local MCP server
//! of the app.

pub mod oauth;
pub mod store;
pub(crate) mod stream;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::Value;

use crate::http::{self, Msg, agent, lock, now};
use crate::{Cancel, Event, Outcome, Provider, ProviderError, Ready, Request};
pub use oauth::SignIn;
pub use store::{KeychainStore, MemoryStore, Record, SecretStore};
use stream::{LIMIT_CODES, Stream};

/// Key of the provider in settings.
pub const ID: &str = "chatgpt";
/// Name in the interface.
pub const NAME: &str = "ChatGPT (über Sign in with ChatGPT)";
/// Resource the tokens are for.
pub const RESOURCE: &str = "https://api.openai.com/v1";
/// Shown when nobody is signed in or the sign-in ended.
pub const NOT_SIGNED_IN: &str = "Nicht bei ChatGPT angemeldet, Anmelden unter Einstellungen > KI.";

/// Error codes of a refresh after which the refresh token is unusable.
const TERMINAL: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];
/// Refresh if the access token ends within this many seconds.
const REFRESH_MARGIN: u64 = 60;
/// Life of an access token if the answer names none.
const DEFAULT_EXPIRY: u64 = 3600;
/// How long a run may take unless the request sets [`Request::timeout`].
const RUN_LIMIT: Duration = Duration::from_secs(300);
/// Limit of short calls: tokens, models, revoking.
pub(crate) const CALL_LIMIT: Duration = Duration::from_secs(30);

/// Serializes refreshing, signing out and saving, so two runs never
/// spend the same rotating refresh token.
static GUARD: Mutex<()> = Mutex::new(());

/// Servers of OpenAI; tests point them at a fake server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// Sign-in, e.g. `https://auth.openai.com`.
    pub auth: String,
    /// Responses API, e.g. `https://api.openai.com/v1`.
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            auth: "https://auth.openai.com".to_owned(),
            api: RESOURCE.to_owned(),
        }
    }
}

/// The signed-in account, from [`account`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// E-mail from the ID token; it may be missing.
    pub email: Option<String>,
}

/// The provider ChatGPT.
pub struct ChatGpt {
    store: Arc<dyn SecretStore>,
    endpoints: Endpoints,
    /// Model chosen from the list, with the e-mail of the account it is for.
    model: Mutex<Option<(Option<String>, String)>>,
    run_limit: Duration,
}

impl std::fmt::Debug for ChatGpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatGpt")
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl ChatGpt {
    /// Building does not touch the store or the network.
    #[must_use]
    pub fn new(store: Arc<dyn SecretStore>, endpoints: Endpoints) -> Self {
        Self {
            store,
            endpoints,
            model: Mutex::new(None),
            run_limit: RUN_LIMIT,
        }
    }

    /// The model of the request, else the first one the account lists.
    fn model(
        &self,
        request: &Request,
        record: &Record,
        sink: &mut dyn FnMut(Event),
    ) -> Result<String, Call> {
        if let Some(model) = &request.model {
            return Ok(model.clone());
        }
        if let Some((email, model)) = lock(&self.model).as_ref()
            && *email == record.email
        {
            return Ok(model.clone());
        }
        let token = record.access_token.as_deref().unwrap_or_default();
        let response = agent(Some(CALL_LIMIT))
            .get(format!("{}/models", self.endpoints.api))
            .header("Authorization", format!("Bearer {token}"))
            .call()
            .map_err(|e| Call::Error(unreachable(&e)))?;
        let status = response.status().as_u16();
        let body = response.into_body().read_to_string().unwrap_or_default();
        if status == 401 {
            return Err(Call::Unauthorized(body));
        }
        if status != 200 {
            return Err(Call::Error(http_error(status, &body, sink)));
        }
        let list: Value = serde_json::from_str(&body).unwrap_or_default();
        let model = list["models"]
            .as_array()
            .or_else(|| list["data"].as_array())
            .into_iter()
            .flatten()
            .find(|m| m["visibility"].as_str() == Some("list"))
            .and_then(|m| m["slug"].as_str().or_else(|| m["id"].as_str()))
            .map(str::to_owned)
            .ok_or_else(|| {
                Call::Error(ProviderError::Failed(
                    "ChatGPT nennt kein Modell für dieses Konto.".to_owned(),
                ))
            })?;
        *lock(&self.model) = Some((record.email.clone(), model.clone()));
        Ok(model)
    }

    /// Sends the request and reads the stream until its end.
    fn send(
        &self,
        request: &Request,
        model: &str,
        token: &str,
        deadline: Instant,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Event),
    ) -> Result<Outcome, Call> {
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
            vec![("Authorization", format!("Bearer {token}"))],
            body,
        );
        let mut stream = Stream::new(false);
        while !stream.is_done() {
            match http::recv(&rx, cancel, deadline).map_err(Call::Error)? {
                Some(Msg::Line(line)) => stream.line(&line, sink),
                Some(Msg::Status(reply)) if reply.status == 401 => {
                    return Err(Call::Unauthorized(reply.body));
                }
                Some(Msg::Status(reply)) => {
                    return Err(Call::Error(http_error(reply.status, &reply.body, sink)));
                }
                Some(Msg::Broken(error)) => return Err(Call::Error(unreachable(&error))),
                None => break,
            }
        }
        match stream.finish(sink) {
            Some(Ok(text)) => Ok(Outcome {
                provider: ID,
                text,
                session_id: None,
            }),
            Some(Err(error)) => Err(Call::Error(error)),
            None => Err(Call::Error(ProviderError::Failed(
                "Die Antwort brach vor dem Ende ab.".to_owned(),
            ))),
        }
    }
}

impl Provider for ChatGpt {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    /// Reads only the keychain, no network: signed in is who has a
    /// refresh token.
    fn check(&self) -> Result<Ready, ProviderError> {
        match account(self.store.as_ref())? {
            Some(account) => Ok(Ready {
                version: "Responses API".to_owned(),
                auth_method: account.email.unwrap_or_else(|| "ChatGPT".to_owned()),
                path: None,
            }),
            None => Err(ProviderError::Failed(NOT_SIGNED_IN.to_owned())),
        }
    }

    /// `mcp` and `resume` are ignored: no tools, every run a new answer.
    /// A rejected token (401) is refreshed once and the call repeated.
    fn run(
        &self,
        request: &Request,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Event),
    ) -> Result<Outcome, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let deadline = Instant::now() + request.timeout.unwrap_or(self.run_limit);
        let mut record = refresh(self.store.as_ref(), &self.endpoints, false)?;
        let mut retried = false;
        loop {
            let token = record.access_token.clone().unwrap_or_default();
            let result = self
                .model(request, &record, sink)
                .and_then(|model| self.send(request, &model, &token, deadline, cancel, sink));
            match result {
                Ok(outcome) => return Ok(outcome),
                Err(Call::Error(error)) => return Err(error),
                Err(Call::Unauthorized(_)) if !retried => {
                    retried = true;
                    record = refresh(self.store.as_ref(), &self.endpoints, true)?;
                }
                Err(Call::Unauthorized(body)) => {
                    let message = error_message(&body)
                        .unwrap_or_else(|| "ChatGPT lehnt die Anmeldung ab (401).".to_owned());
                    return Err(ProviderError::Failed(message));
                }
            }
        }
    }
}

/// The signed-in account, without network.
///
/// # Errors
///
/// [`ProviderError::Failed`] if the keychain cannot be read.
pub fn account(store: &dyn SecretStore) -> Result<Option<Account>, ProviderError> {
    Ok(store
        .load()
        .map_err(ProviderError::Failed)?
        .filter(Record::signed_in)
        .map(|record| Account {
            email: record.email,
        }))
}

/// The record with an access token valid for at least 60 more seconds;
/// with `force` refreshed in any case.
///
/// A refresh token that is no longer accepted (`invalid_grant` and the
/// like) ends the sign-in: the tokens are deleted, host and client ID
/// stay. Network and server errors keep the tokens.
///
/// # Errors
///
/// [`ProviderError::Failed`] with [`NOT_SIGNED_IN`] or the reason.
pub fn refresh(
    store: &dyn SecretStore,
    endpoints: &Endpoints,
    force: bool,
) -> Result<Record, ProviderError> {
    let _guard = lock(&GUARD);
    let not_signed_in = || ProviderError::Failed(NOT_SIGNED_IN.to_owned());
    let mut record = store
        .load()
        .map_err(ProviderError::Failed)?
        .filter(Record::signed_in)
        .ok_or_else(not_signed_in)?;
    if !force
        && record.access_token.is_some()
        && record
            .expires_at
            .is_some_and(|at| at > now() + REFRESH_MARGIN)
    {
        return Ok(record);
    }
    let refresh_token = record.refresh_token.clone().unwrap_or_default();
    let Some(client_id) = record.client_id.clone() else {
        record.clear_tokens();
        store.save(&record).map_err(ProviderError::Failed)?;
        return Err(not_signed_in());
    };
    match token_request(
        endpoints,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_token),
            ("client_id", &client_id),
        ],
    ) {
        Ok(tokens) => {
            apply_tokens(&mut record, tokens, now());
            store.save(&record).map_err(ProviderError::Failed)?;
            Ok(record)
        }
        Err(TokenError::Terminal) => {
            record.clear_tokens();
            store.save(&record).map_err(ProviderError::Failed)?;
            Err(not_signed_in())
        }
        Err(TokenError::Other(message)) => Err(ProviderError::Failed(message)),
    }
}

/// Revokes the sign-in at OpenAI and deletes the tokens in any case; the
/// registration stays, so signing in again makes no new client. True if
/// OpenAI confirmed (HTTP 200) or there was nothing to revoke.
///
/// # Errors
///
/// [`ProviderError::Failed`] if the keychain refuses.
pub fn sign_out(store: &dyn SecretStore, endpoints: &Endpoints) -> Result<bool, ProviderError> {
    let _guard = lock(&GUARD);
    let Some(mut record) = store.load().map_err(ProviderError::Failed)? else {
        return Ok(true);
    };
    let token = match (&record.refresh_token, &record.access_token) {
        (Some(token), _) => Some((token.clone(), "refresh_token")),
        (None, Some(token)) => Some((token.clone(), "access_token")),
        (None, None) => None,
    };
    let revoked = match token {
        None => true,
        Some((token, hint)) => revoke(endpoints, &token, hint, record.client_id.as_deref()),
    };
    record.clear_tokens();
    store.save(&record).map_err(ProviderError::Failed)?;
    Ok(revoked)
}

/// [`sign_out`], then the registration is deleted as well. An unreadable
/// entry is deleted too.
///
/// # Errors
///
/// [`ProviderError::Failed`] if the keychain refuses to delete.
pub fn disconnect(store: &dyn SecretStore, endpoints: &Endpoints) -> Result<bool, ProviderError> {
    let revoked = sign_out(store, endpoints).unwrap_or(false);
    let _guard = lock(&GUARD);
    store.delete().map_err(ProviderError::Failed)?;
    Ok(revoked)
}

/// Asks the discovery document for the revocation endpoint and revokes.
fn revoke(endpoints: &Endpoints, token: &str, hint: &str, client_id: Option<&str>) -> bool {
    let agent = agent(Some(CALL_LIMIT));
    let Ok(response) = agent
        .get(format!(
            "{}/.well-known/openid-configuration",
            endpoints.auth
        ))
        .call()
    else {
        return false;
    };
    if response.status().as_u16() != 200 {
        return false;
    }
    let discovery: Value = response
        .into_body()
        .read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str(&body).ok())
        .unwrap_or_default();
    let Some(endpoint) = discovery["revocation_endpoint"].as_str() else {
        return false;
    };
    let mut form = vec![("token", token), ("token_type_hint", hint)];
    if let Some(client_id) = client_id {
        form.push(("client_id", client_id));
    }
    agent
        .post(endpoint)
        .send_form(form)
        .is_ok_and(|response| response.status().as_u16() == 200)
}

/// Answer of the token endpoint.
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
}

enum TokenError {
    /// The grant is no longer accepted.
    Terminal,
    /// Network, server or another error, as text to show.
    Other(String),
}

/// POST to the token endpoint.
fn token_request(endpoints: &Endpoints, form: &[(&str, &str)]) -> Result<Tokens, TokenError> {
    let response = agent(Some(CALL_LIMIT))
        .post(format!("{}/api/accounts/oauth/token", endpoints.auth))
        .send_form(form.iter().copied())
        .map_err(|e| TokenError::Other(unreachable_text(&e)))?;
    let status = response.status().as_u16();
    let body = response.into_body().read_to_string().unwrap_or_default();
    if status == 200 {
        return serde_json::from_str(&body).map_err(|_| {
            TokenError::Other("ChatGPT hat eine unlesbare Anmeldung geschickt.".to_owned())
        });
    }
    let code = error_code(&body).unwrap_or_default();
    if TERMINAL.contains(&code.as_str()) {
        return Err(TokenError::Terminal);
    }
    if code == "invalid_client" {
        return Err(TokenError::Other(
            "OpenAI kennt die Registrierung nicht mehr. Trennen und erneut anmelden.".to_owned(),
        ));
    }
    let detail = error_message(&body).unwrap_or_else(|| format!("HTTP {status}"));
    Err(TokenError::Other(format!(
        "Die Anmeldung bei ChatGPT ist fehlgeschlagen: {detail}"
    )))
}

/// Puts new tokens into `record`; all token fields are replaced together,
/// a refresh token the answer leaves out stays.
fn apply_tokens(record: &mut Record, tokens: Tokens, now: u64) {
    record.access_token = Some(tokens.access_token);
    if tokens.refresh_token.is_some() {
        record.refresh_token = tokens.refresh_token;
    }
    if let Some(id_token) = tokens.id_token {
        if let Some(email) = claims(&id_token).and_then(|c| c["email"].as_str().map(str::to_owned))
        {
            record.email = Some(email);
        }
        record.id_token = Some(id_token);
    }
    record.expires_at = Some(now + tokens.expires_in.unwrap_or(DEFAULT_EXPIRY));
}

/// Claims of a JWT, only decoded: the token came straight from the token
/// endpoint over TLS.
fn claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Code of an error body: OAuth (`error` as text) or API (`error.code`).
fn error_code(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    value["error"]
        .as_str()
        .or_else(|| value["error"]["code"].as_str())
        .map(str::to_owned)
}

/// Readable text of an error body.
fn error_message(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    [
        &value["error_description"],
        &value["error"]["message"],
        &value["detail"],
        &value["error"],
    ]
    .into_iter()
    .find_map(|v| v.as_str().filter(|s| !s.is_empty()))
    .map(str::to_owned)
}

/// Error of a call to the API that is not 200 or 401.
fn http_error(status: u16, body: &str, sink: &mut dyn FnMut(Event)) -> ProviderError {
    let code = error_code(body).unwrap_or_default();
    if status == 429 || LIMIT_CODES.contains(&code.as_str()) {
        sink(Event::LimitReached { resets_at: None });
        return ProviderError::Limit { resets_at: None };
    }
    ProviderError::Failed(error_message(body).unwrap_or_else(|| format!("HTTP {status}")))
}

/// What a call to the API ended with.
enum Call {
    /// HTTP 401, with the body.
    Unauthorized(String),
    Error(ProviderError),
}

fn unreachable_text(error: &ureq::Error) -> String {
    format!("ChatGPT ist nicht erreichbar: {error}")
}

fn unreachable(error: &ureq::Error) -> ProviderError {
    http::unreachable("ChatGPT", error)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::oauth::{CALLBACK, DYNAMIC_CLIENT, SCOPE, SUCCESS, SignIn};
    use super::{
        ChatGpt, Endpoints, MemoryStore, NOT_SIGNED_IN, Record, SecretStore, account, disconnect,
        lock, now, sign_out,
    };
    use crate::fake::{Fake, Reply, Seen, jwt};
    use crate::{Cancel, Event, Provider, ProviderError, Request};

    /// The nonce the fake puts into the ID token.
    type Nonce = Arc<Mutex<String>>;
    /// Result of a sign-in, the parameters of its address and the page the
    /// browser got.
    type Attempt = (
        Result<Option<String>, ProviderError>,
        HashMap<String, String>,
        (u16, String),
    );

    fn endpoints(fake: &Fake) -> Endpoints {
        Endpoints {
            auth: fake.url.clone(),
            api: fake.url.clone(),
        }
    }

    fn tokens(nonce: &str) -> Value {
        json!({
            "access_token": jwt(&json!({"client_id": "oaiapp_1"})),
            "refresh_token": "r1",
            "id_token": jwt(&json!({"nonce": nonce, "email": "a@b.de"})),
            "token_type": "Bearer",
            "expires_in": 3600,
            "scope": SCOPE,
        })
    }

    fn answer() -> Reply {
        Reply::sse(&[
            json!({"type": "response.created", "response": {"id": "resp_1", "model": "gpt-test"}}),
            json!({"type": "response.output_text.delta", "delta": "O"}),
            json!({"type": "response.output_text.delta", "delta": "K"}),
            json!({"type": "response.completed", "response": {"id": "resp_1"}}),
        ])
    }

    /// Answers like OpenAI: sign-in, refresh, models, responses, revoking.
    fn standard(seen: &Seen, nonce: &Nonce) -> Reply {
        match seen.path.as_str() {
            "/api/accounts/oauth/token" => match seen.form("grant_type").as_deref() {
                Some("authorization_code") => Reply::json(200, &tokens(&lock(nonce))),
                _ => Reply::json(
                    200,
                    &json!({"access_token": "a2", "refresh_token": "r2", "expires_in": 3600}),
                ),
            },
            "/models" => Reply::json(
                200,
                &json!({"models": [
                    {"slug": "versteckt", "visibility": "hide"},
                    {"slug": "gpt-test", "display_name": "GPT Test", "visibility": "list"},
                ]}),
            ),
            "/responses" => answer(),
            "/.well-known/openid-configuration" => Reply::json(
                200,
                &json!({"revocation_endpoint": format!("http://{}/revoke", seen.header("host").unwrap_or_default())}),
            ),
            "/revoke" => Reply::json(200, &json!({})),
            _ => Reply::json(404, &json!({})),
        }
    }

    fn server() -> (Fake, Nonce) {
        let nonce: Nonce = Arc::default();
        let kept = Arc::clone(&nonce);
        (Fake::start(move |seen| standard(seen, &kept)), nonce)
    }

    fn params(url: &str) -> HashMap<String, String> {
        url::Url::parse(url)
            .expect("Adresse")
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    fn get(url: &str) -> (u16, String) {
        let response = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .new_agent()
            .get(url)
            .call()
            .expect("Browser");
        let status = response.status().as_u16();
        (
            status,
            response.into_body().read_to_string().unwrap_or_default(),
        )
    }

    /// Starts a sign-in, lets the browser call `callback` with the given
    /// parameters (`state` and `code` filled in unless given) and waits.
    fn sign_in(
        store: &Arc<MemoryStore>,
        fake: &Fake,
        nonce: &Nonce,
        callback: &[(&str, &str)],
    ) -> Attempt {
        let sign_in = SignIn::start_on(
            Arc::clone(store) as Arc<dyn SecretStore>,
            endpoints(fake),
            0,
            Duration::from_secs(10),
        )
        .expect("Start");
        let query = params(sign_in.url());
        *lock(nonce) = query["nonce"].clone();
        let waiting = thread::spawn(move || sign_in.wait(&Cancel::new()));
        let mut pairs: Vec<(&str, &str)> = callback.to_vec();
        if !pairs.iter().any(|(k, _)| *k == "state") {
            pairs.push(("state", &query["state"]));
        }
        if !pairs.iter().any(|(k, _)| *k == "code" || *k == "error") {
            pairs.push(("code", "c1"));
        }
        let url = url::Url::parse_with_params(&query["redirect_uri"], &pairs).expect("Rückruf");
        let page = get(url.as_str());
        (waiting.join().expect("Warten"), query, page)
    }

    fn signed_in(expires_at: u64) -> Record {
        Record {
            host_id: "urn:uuid:h".into(),
            client_id: Some("oaiapp_1".into()),
            email: Some("a@b.de".into()),
            access_token: Some("a1".into()),
            refresh_token: Some("r1".into()),
            id_token: None,
            expires_at: Some(expires_at),
        }
    }

    fn run(provider: &ChatGpt) -> (Result<String, ProviderError>, Vec<Event>) {
        let mut events = Vec::new();
        let result = provider
            .run(
                &Request {
                    prompt: "Sag OK".into(),
                    ..Request::default()
                },
                &Cancel::new(),
                &mut |e| events.push(e),
            )
            .map(|o| o.text);
        (result, events)
    }

    fn provider(store: &Arc<MemoryStore>, fake: &Fake) -> ChatGpt {
        ChatGpt::new(Arc::clone(store) as Arc<dyn SecretStore>, endpoints(fake))
    }

    #[test]
    fn first_sign_in_registers_the_app() {
        let (fake, nonce) = server();
        let store = Arc::new(MemoryStore::default());
        let (result, query, page) = sign_in(
            &store,
            &fake,
            &nonce,
            &[("client_id", "oaiapp_1"), ("scope", SCOPE)],
        );
        assert_eq!(result, Ok(Some("a@b.de".into())));
        assert_eq!(page.0, 200);
        assert!(page.1.contains(SUCCESS));
        assert!(page.1.contains("<title>Amiscara Writer</title>"));

        assert_eq!(query["client_id"], DYNAMIC_CLIENT);
        assert_eq!(query["agent_name_hint"], "Amiscara Writer");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["scope"], SCOPE);
        assert_eq!(query["resource"], "https://api.openai.com/v1");
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(query["redirect_uri"].starts_with("http://127.0.0.1:"));
        assert!(query["redirect_uri"].ends_with(CALLBACK));
        assert!(query["ext_agent_host_id"].starts_with("urn:uuid:"));
        assert_ne!(query["state"], query["nonce"]);
        assert_eq!(
            URL_SAFE_NO_PAD.decode(&query["state"]).map(|b| b.len()),
            Ok(32)
        );

        let exchange = &fake.to("/api/accounts/oauth/token")[0];
        assert_eq!(
            exchange.form("grant_type").as_deref(),
            Some("authorization_code")
        );
        assert_eq!(exchange.form("client_id").as_deref(), Some("oaiapp_1"));
        assert_eq!(exchange.form("code").as_deref(), Some("c1"));
        assert_eq!(
            exchange.form("redirect_uri"),
            Some(query["redirect_uri"].clone())
        );
        assert_eq!(
            exchange.form("resource").as_deref(),
            Some("https://api.openai.com/v1")
        );
        let verifier = exchange.form("code_verifier").expect("Verifier");
        assert_eq!(
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
            query["code_challenge"]
        );

        let record = store.load().expect("Laden").expect("Eintrag");
        assert_eq!(record.host_id, query["ext_agent_host_id"]);
        assert_eq!(record.client_id.as_deref(), Some("oaiapp_1"));
        assert_eq!(record.email.as_deref(), Some("a@b.de"));
        assert_eq!(record.refresh_token.as_deref(), Some("r1"));
        assert!(record.expires_at.is_some_and(|at| at > now() + 3000));
        // Tokens never show up in Debug.
        assert!(!format!("{record:?}").contains("r1"));
    }

    #[test]
    fn second_sign_in_uses_the_saved_client_without_hint() {
        let (fake, nonce) = server();
        let mut record = signed_in(0);
        record.clear_tokens();
        let store = Arc::new(MemoryStore::new(Some(record)));
        let (result, query, _) = sign_in(&store, &fake, &nonce, &[]);
        assert_eq!(result, Ok(Some("a@b.de".into())));
        assert_eq!(query["client_id"], "oaiapp_1");
        assert!(!query.contains_key("agent_name_hint"));
        assert_eq!(query["ext_agent_host_id"], "urn:uuid:h");
        assert_eq!(
            fake.to("/api/accounts/oauth/token")[0]
                .form("client_id")
                .as_deref(),
            Some("oaiapp_1")
        );

        // Another registration than the saved one is refused.
        let (result, _, page) = sign_in(&store, &fake, &nonce, &[("client_id", "oaiapp_2")]);
        assert!(matches!(result, Err(ProviderError::Failed(_))));
        assert_eq!(page.0, 400);
    }

    #[test]
    fn refused_or_foreign_answers_fail_without_exchange() {
        let (fake, nonce) = server();
        let store = Arc::new(MemoryStore::default());
        for callback in [
            vec![("state", "fremd"), ("client_id", "oaiapp_1")],
            vec![
                ("error", "access_denied"),
                ("error_description", "<abgelehnt>"),
            ],
            // First sign-in without an issued client ID.
            vec![],
        ] {
            let (result, _, page) = sign_in(&store, &fake, &nonce, &callback);
            assert!(
                matches!(result, Err(ProviderError::Failed(_))),
                "{callback:?}"
            );
            assert_eq!(page.0, 400);
            assert!(!page.1.contains("<abgelehnt>"), "escaped");
        }
        assert!(fake.to("/api/accounts/oauth/token").is_empty());
        assert_eq!(account(store.as_ref()), Ok(None));
    }

    #[test]
    fn foreign_nonce_and_missing_plan_scope_fail() {
        let nonce: Nonce = Arc::default();
        let fake = Fake::start(|seen| {
            if seen.path == "/api/accounts/oauth/token" {
                Reply::json(200, &tokens("fremd"))
            } else {
                Reply::json(404, &json!({}))
            }
        });
        let store = Arc::new(MemoryStore::default());
        let (result, _, _) = sign_in(&store, &fake, &nonce, &[("client_id", "oaiapp_1")]);
        assert!(matches!(result, Err(ProviderError::Failed(m)) if m.contains("ID-Token")));

        let fake = Fake::start(|seen| {
            let mut answer = tokens("x");
            answer["scope"] = json!("openid email");
            if seen.path == "/api/accounts/oauth/token" {
                Reply::json(200, &answer)
            } else {
                Reply::json(404, &json!({}))
            }
        });
        let (result, _, _) = sign_in(&store, &fake, &nonce, &[("client_id", "oaiapp_1")]);
        assert!(matches!(result, Err(ProviderError::Failed(m)) if m.contains("Plans")));
        assert_eq!(account(store.as_ref()), Ok(None));
    }

    #[test]
    fn other_paths_get_404_and_waiting_ends_on_cancel_or_time() {
        let (fake, _) = server();
        let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let sign_in = SignIn::start_on(
            Arc::clone(&store),
            endpoints(&fake),
            0,
            Duration::from_secs(10),
        )
        .expect("Start");
        let redirect = params(sign_in.url())["redirect_uri"].clone();
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let waiting = thread::spawn(move || sign_in.wait(&stop));
        let favicon = redirect.replace(CALLBACK, "/favicon.ico");
        assert_eq!(get(&favicon).0, 404);
        // A connection without a request does not hold up cancelling.
        let port = url::Url::parse(&redirect)
            .expect("Adresse")
            .port()
            .expect("Port");
        let _idle = std::net::TcpStream::connect(("127.0.0.1", port)).expect("Verbindung");
        thread::sleep(Duration::from_millis(200));
        let started = std::time::Instant::now();
        cancel.cancel();
        assert_eq!(
            waiting.join().expect("Warten"),
            Err(ProviderError::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(1));

        let sign_in = SignIn::start_on(store, endpoints(&fake), 0, Duration::from_millis(200))
            .expect("Start");
        assert_eq!(sign_in.wait(&Cancel::new()), Err(ProviderError::Timeout));
    }

    #[test]
    fn run_refreshes_a_token_about_to_end_and_streams_the_answer() {
        let (fake, _) = server();
        let store = Arc::new(MemoryStore::new(Some(signed_in(now() + 30))));
        let chatgpt = provider(&store, &fake);
        let (result, events) = run(&chatgpt);
        assert_eq!(result, Ok("OK".into()));
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "resp_1".into(),
                    model: "gpt-test".into(),
                    api_key: false
                },
                Event::Text("O".into()),
                Event::Text("K".into()),
            ]
        );
        let refresh = &fake.to("/api/accounts/oauth/token")[0];
        assert_eq!(refresh.form("grant_type").as_deref(), Some("refresh_token"));
        assert_eq!(refresh.form("refresh_token").as_deref(), Some("r1"));
        assert_eq!(refresh.form("client_id").as_deref(), Some("oaiapp_1"));
        let record = store.load().expect("Laden").expect("Eintrag");
        assert_eq!(record.access_token.as_deref(), Some("a2"));
        assert_eq!(record.refresh_token.as_deref(), Some("r2"));
        assert_eq!(record.email.as_deref(), Some("a@b.de"));

        let sent = &fake.to("/responses")[0];
        assert_eq!(sent.method, "POST");
        assert_eq!(sent.header("authorization"), Some("Bearer a2"));
        let body = sent.json();
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body["input"][0]["role"], "user");
        assert_eq!(body["input"][0]["content"], "Sag OK");
        assert!(body.get("tools").is_none());

        // The token is fresh and the model known: no refresh, no list.
        let (result, _) = run(&chatgpt);
        assert_eq!(result, Ok("OK".into()));
        assert_eq!(fake.to("/api/accounts/oauth/token").len(), 1);
        assert_eq!(fake.to("/models").len(), 1);
    }

    #[test]
    fn a_dead_refresh_token_ends_the_sign_in_a_broken_server_does_not() {
        let fake = Fake::start(|seen| {
            if seen.form("refresh_token").as_deref() == Some("tot") {
                Reply::json(400, &json!({"error": "invalid_grant"}))
            } else {
                Reply::json(500, &json!({"detail": "kaputt"}))
            }
        });
        let mut record = signed_in(0);
        record.refresh_token = Some("tot".into());
        let store = Arc::new(MemoryStore::new(Some(record)));
        let (result, _) = run(&provider(&store, &fake));
        assert_eq!(result, Err(ProviderError::Failed(NOT_SIGNED_IN.into())));
        let left = store.load().expect("Laden").expect("Eintrag");
        assert_eq!(left.refresh_token, None);
        assert_eq!(left.access_token, None);
        assert_eq!(left.client_id.as_deref(), Some("oaiapp_1"));
        assert_eq!(left.host_id, "urn:uuid:h");

        let store = Arc::new(MemoryStore::new(Some(signed_in(0))));
        let (result, _) = run(&provider(&store, &fake));
        assert!(matches!(result, Err(ProviderError::Failed(m)) if m.contains("kaputt")));
        assert_eq!(store.load().expect("Laden"), Some(signed_in(0)));
    }

    #[test]
    fn limits_from_status_and_stream() {
        let fake = Fake::start(|seen| match seen.path.as_str() {
            "/models" => Reply::json(
                200,
                &json!({"models": [{"slug": "m", "visibility": "list"}]}),
            ),
            _ => Reply::json(
                429,
                &json!({"error": {"code": "subscription_sharing_usage_limit_exceeded", "message": "Limit"}}),
            ),
        });
        let store = Arc::new(MemoryStore::new(Some(signed_in(now() + 3600))));
        let (result, events) = run(&provider(&store, &fake));
        assert_eq!(result, Err(ProviderError::Limit { resets_at: None }));
        assert_eq!(events, [Event::LimitReached { resets_at: None }]);

        let fake = Fake::start(|seen| match seen.path.as_str() {
            "/models" => Reply::json(
                200,
                &json!({"models": [{"slug": "m", "visibility": "list"}]}),
            ),
            _ => Reply::sse(&[
                json!({"type": "response.output_text.delta", "delta": "Hal"}),
                json!({"type": "response.failed", "response": {"error": {"code": "subscription_sharing_usage_limit_exceeded"}}}),
            ]),
        });
        let chatgpt = provider(&store, &fake);
        let (result, events) = run(&chatgpt);
        assert_eq!(result, Err(ProviderError::Limit { resets_at: None }));
        assert_eq!(
            events,
            [
                Event::Text("Hal".into()),
                Event::LimitReached { resets_at: None }
            ]
        );
        // No block: the next run asks again.
        let _ = run(&chatgpt);
        assert_eq!(fake.to("/responses").len(), 2);
    }

    #[test]
    fn a_limit_on_the_model_list_is_announced() {
        let fake = Fake::start(|_| {
            Reply::json(
                429,
                &json!({"error": {"code": "subscription_sharing_usage_limit_exceeded"}}),
            )
        });
        let store = Arc::new(MemoryStore::new(Some(signed_in(now() + 3600))));
        let (result, events) = run(&provider(&store, &fake));
        assert_eq!(result, Err(ProviderError::Limit { resets_at: None }));
        assert_eq!(events, [Event::LimitReached { resets_at: None }]);
    }

    #[test]
    fn the_issued_client_stays_when_the_exchange_fails() {
        let nonce: Nonce = Arc::default();
        let fake = Fake::start(|_| Reply::json(503, &json!({"detail": "später"})));
        let store = Arc::new(MemoryStore::default());
        let (result, _, _) = sign_in(&store, &fake, &nonce, &[("client_id", "oaiapp_1")]);
        assert!(matches!(result, Err(ProviderError::Failed(m)) if m.contains("später")));
        let record = store.load().expect("Laden").expect("Eintrag");
        assert_eq!(record.client_id.as_deref(), Some("oaiapp_1"));
        assert!(!record.signed_in());
    }

    #[test]
    fn a_rejected_token_is_refreshed_once() {
        let fake = Fake::start(|seen| match seen.path.as_str() {
            "/api/accounts/oauth/token" => Reply::json(
                200,
                &json!({"access_token": "a2", "refresh_token": "r2", "expires_in": 3600}),
            ),
            "/models" => Reply::json(
                200,
                &json!({"models": [{"slug": "m", "visibility": "list"}]}),
            ),
            _ if seen.header("authorization") == Some("Bearer a2") => answer(),
            _ => Reply::json(
                401,
                &json!({"error": {"code": "subscription_sharing_invalid_user"}}),
            ),
        });
        let store = Arc::new(MemoryStore::new(Some(signed_in(now() + 3600))));
        let (result, _) = run(&provider(&store, &fake));
        assert_eq!(result, Ok("OK".into()));
        assert_eq!(fake.to("/responses").len(), 2);
        assert_eq!(fake.to("/api/accounts/oauth/token").len(), 1);

        // Still rejected after the refresh: an error, no loop.
        let fake = Fake::start(|seen| match seen.path.as_str() {
            "/api/accounts/oauth/token" => Reply::json(
                200,
                &json!({"access_token": "a3", "refresh_token": "r3", "expires_in": 3600}),
            ),
            "/models" => Reply::json(
                200,
                &json!({"models": [{"slug": "m", "visibility": "list"}]}),
            ),
            _ => Reply::json(401, &json!({"error": {"code": "x", "message": "Nein"}})),
        });
        let (result, _) = run(&provider(&store, &fake));
        assert_eq!(result, Err(ProviderError::Failed("Nein".into())));
        assert_eq!(fake.to("/responses").len(), 2);
    }

    #[test]
    fn check_needs_no_network_and_a_sign_in() {
        let endpoints = Endpoints {
            auth: "http://127.0.0.1:9".into(),
            api: "http://127.0.0.1:9".into(),
        };
        let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::new(Some(signed_in(0))));
        let ready = ChatGpt::new(Arc::clone(&store), endpoints.clone())
            .check()
            .expect("bereit");
        assert_eq!(ready.version, "Responses API");
        assert_eq!(ready.auth_method, "a@b.de");
        assert_eq!(ready.path, None);

        let empty: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let chatgpt = ChatGpt::new(empty, endpoints);
        assert_eq!(
            chatgpt.check(),
            Err(ProviderError::Failed(NOT_SIGNED_IN.into()))
        );
        let mut events = Vec::new();
        assert_eq!(
            chatgpt.run(&Request::default(), &Cancel::new(), &mut |e| events.push(e)),
            Err(ProviderError::Failed(NOT_SIGNED_IN.into()))
        );
    }

    #[test]
    fn sign_out_revokes_and_keeps_the_registration_disconnect_deletes() {
        let (fake, _) = server();
        let store = Arc::new(MemoryStore::new(Some(signed_in(0))));
        assert_eq!(sign_out(store.as_ref(), &endpoints(&fake)), Ok(true));
        let revoke = &fake.to("/revoke")[0];
        assert_eq!(revoke.form("token").as_deref(), Some("r1"));
        assert_eq!(
            revoke.form("token_type_hint").as_deref(),
            Some("refresh_token")
        );
        assert_eq!(revoke.form("client_id").as_deref(), Some("oaiapp_1"));
        let left = store.load().expect("Laden").expect("Eintrag");
        assert!(!left.signed_in());
        assert_eq!(left.client_id.as_deref(), Some("oaiapp_1"));
        assert_eq!(account(store.as_ref()), Ok(None));
        // Nothing left to revoke.
        assert_eq!(sign_out(store.as_ref(), &endpoints(&fake)), Ok(true));
        assert_eq!(fake.to("/revoke").len(), 1);

        let broken = Fake::start(|seen| match seen.path.as_str() {
            "/.well-known/openid-configuration" => Reply::json(
                200,
                &json!({"revocation_endpoint": format!("http://{}/revoke", seen.header("host").unwrap_or_default())}),
            ),
            _ => Reply::json(500, &json!({})),
        });
        let store = Arc::new(MemoryStore::new(Some(signed_in(0))));
        assert_eq!(sign_out(store.as_ref(), &endpoints(&broken)), Ok(false));
        assert!(!store.load().expect("Laden").expect("Eintrag").signed_in());

        let store = Arc::new(MemoryStore::new(Some(signed_in(0))));
        assert_eq!(disconnect(store.as_ref(), &endpoints(&fake)), Ok(true));
        assert_eq!(store.load(), Ok(None));
    }
}
