//! Sign-in in the browser of the system: OpenID Connect with PKCE against
//! `auth.openai.com`, answer on a loopback address of this computer.
//!
//! The first sign-in registers the app itself (`client_id` is
//! `dynamic_agent_client`, with `agent_name_hint`); the callback brings
//! the issued client ID, which every later sign-in and refresh uses.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use super::store::{Record, SecretStore};
use super::{
    Endpoints, GUARD, RESOURCE, TokenError, apply_tokens, claims, lock, now, token_request,
};
use crate::{Cancel, ProviderError};

/// Port asked for first; if it is taken any free port is used.
pub const PORT: u16 = 1455;
/// Path of the redirect; only the port may change between sign-ins.
pub const CALLBACK: &str = "/auth/callback";
/// Identity and use of the plan of the user.
pub const SCOPE: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Scope without which no request runs on the plan.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// Client ID of the first sign-in, never saved.
pub const DYNAMIC_CLIENT: &str = "dynamic_agent_client";
/// Name OpenAI shows for the registration, the same on every computer.
pub const AGENT_NAME: &str = "Amiscara Writer";
/// How long the browser has for the sign-in.
const WAIT_LIMIT: Duration = Duration::from_secs(300);
/// How often waiting looks at [`Cancel`] and the time limit.
const POLL: Duration = Duration::from_millis(50);
/// Longest request head read from the browser.
const HEAD_LIMIT: usize = 16 * 1024;

/// Page in the browser after the sign-in.
pub const SUCCESS: &str = "Angemeldet, du kannst dieses Fenster schließen.";

/// A sign-in under way: the listener runs from [`SignIn::start`] on, the
/// browser opens [`SignIn::url`], [`SignIn::wait`] waits for its answer.
pub struct SignIn {
    store: Arc<dyn SecretStore>,
    endpoints: Endpoints,
    listener: TcpListener,
    host_id: String,
    /// Client ID of an earlier sign-in, if any.
    client_id: Option<String>,
    redirect_uri: String,
    url: String,
    state: String,
    nonce: String,
    verifier: String,
    limit: Duration,
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignIn")
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl SignIn {
    /// Makes the host ID if there is none yet, starts the listener on
    /// `127.0.0.1:1455` (taken: any free port) and builds the address for
    /// the browser.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Failed`] if the keychain or the network refuses.
    pub fn start(store: Arc<dyn SecretStore>, endpoints: Endpoints) -> Result<Self, ProviderError> {
        Self::start_on(store, endpoints, PORT, WAIT_LIMIT)
    }

    pub(crate) fn start_on(
        store: Arc<dyn SecretStore>,
        endpoints: Endpoints,
        port: u16,
        limit: Duration,
    ) -> Result<Self, ProviderError> {
        let record = {
            let _guard = lock(&GUARD);
            let mut record = store
                .load()
                .map_err(ProviderError::Failed)?
                .unwrap_or_default();
            if record.host_id.is_empty() {
                record.host_id = format!("urn:uuid:{}", uuid::Uuid::new_v4());
                store.save(&record).map_err(ProviderError::Failed)?;
            }
            record
        };
        let io = |e: std::io::Error| {
            ProviderError::Failed(format!("Die Anmeldung kann nicht empfangen werden: {e}"))
        };
        let listener = TcpListener::bind(("127.0.0.1", port))
            .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
            .map_err(io)?;
        listener.set_nonblocking(true).map_err(io)?;
        let port = listener.local_addr().map_err(io)?.port();
        let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK}");
        let state = random()?;
        let nonce = random()?;
        let verifier = random()?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let client_id = record.client_id.clone();

        let mut params: Vec<(&str, &str)> = vec![
            ("response_type", "code"),
            ("client_id", client_id.as_deref().unwrap_or(DYNAMIC_CLIENT)),
        ];
        if client_id.is_none() {
            params.push(("agent_name_hint", AGENT_NAME));
        }
        params.extend([
            ("redirect_uri", redirect_uri.as_str()),
            ("scope", SCOPE),
            ("resource", RESOURCE),
            ("ext_agent_host_id", record.host_id.as_str()),
            ("state", state.as_str()),
            ("nonce", nonce.as_str()),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge.as_str()),
        ]);
        let url = url::Url::parse_with_params(
            &format!("{}/api/accounts/authorize", endpoints.auth),
            &params,
        )
        .map_err(|e| ProviderError::Failed(e.to_string()))?
        .to_string();

        Ok(Self {
            store,
            endpoints,
            listener,
            host_id: record.host_id,
            client_id,
            redirect_uri,
            url,
            state,
            nonce,
            verifier,
            limit,
        })
    }

    /// Address to open in the browser of the system.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits for the browser, exchanges the code and saves the tokens.
    /// Returns the e-mail of the account, if the ID token names one.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Cancelled`] (looked at every 50 ms),
    /// [`ProviderError::Timeout`] after 300 s, [`ProviderError::Failed`] if
    /// the sign-in was refused, belongs to another attempt or the exchange
    /// fails.
    pub fn wait(&self, cancel: &Cancel) -> Result<Option<String>, ProviderError> {
        let deadline = Instant::now() + self.limit;
        // Each connection is read on a thread of its own, so a connection
        // without a request (a browser connecting ahead) holds up neither
        // cancelling nor the real callback.
        let (tx, requests) = mpsc::channel::<(TcpStream, Option<String>)>();
        loop {
            if cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(ProviderError::Timeout);
            }
            let mut idle = true;
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    idle = false;
                    let tx = tx.clone();
                    thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let target = read_target(&mut stream);
                        let _ = tx.send((stream, target));
                    });
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => {
                    return Err(ProviderError::Failed(format!(
                        "Die Anmeldung kann nicht empfangen werden: {e}"
                    )));
                }
            }
            if let Ok((stream, target)) = requests.try_recv() {
                idle = false;
                if let Some(result) = self.answer(stream, target) {
                    return result;
                }
            }
            if idle {
                thread::sleep(POLL);
            }
        }
    }

    /// One request of the browser; `None` for anything but the callback.
    fn answer(
        &self,
        mut stream: TcpStream,
        target: Option<String>,
    ) -> Option<Result<Option<String>, ProviderError>> {
        let Some(target) = target else {
            respond(&mut stream, 400, "Ungültige Anfrage.");
            return None;
        };
        let Ok(url) = url::Url::parse(&format!("http://127.0.0.1{target}")) else {
            respond(&mut stream, 400, "Ungültige Anfrage.");
            return None;
        };
        if url.path() != CALLBACK {
            respond(&mut stream, 404, "Nicht gefunden.");
            return None;
        }
        let param = |name: &str| {
            url.query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        let result = self.callback(&param);
        match &result {
            Ok(_) => respond(&mut stream, 200, SUCCESS),
            Err(error) => respond(
                &mut stream,
                400,
                &format!("Anmeldung fehlgeschlagen: {}", message(error)),
            ),
        }
        Some(result)
    }

    fn callback(
        &self,
        param: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Option<String>, ProviderError> {
        if param("state").as_deref() != Some(self.state.as_str()) {
            return Err(ProviderError::Failed(
                "Die Antwort gehört nicht zu dieser Anmeldung.".to_owned(),
            ));
        }
        if let Some(error) = param("error") {
            let detail = param("error_description").unwrap_or(error);
            return Err(ProviderError::Failed(format!(
                "ChatGPT hat die Anmeldung abgelehnt ({detail})."
            )));
        }
        let code = param("code")
            .filter(|c| !c.is_empty())
            .ok_or_else(|| ProviderError::Failed("Die Antwort enthält keinen Code.".to_owned()))?;
        let issued = param("client_id").filter(|c| !c.is_empty() && c != DYNAMIC_CLIENT);
        let client_id = match (&self.client_id, issued) {
            (Some(saved), Some(issued)) if *saved != issued => {
                return Err(ProviderError::Failed(
                    "ChatGPT nennt eine andere Registrierung als bisher. Trennen und erneut anmelden."
                        .to_owned(),
                ));
            }
            (Some(saved), _) => saved.clone(),
            (None, Some(issued)) => {
                // The registration counts from now on, even if the
                // exchange fails, so the next sign-in makes no new client.
                self.save_client(&issued)?;
                issued
            }
            (None, None) => {
                return Err(ProviderError::Failed(
                    "Die Registrierung bei OpenAI ist unvollständig, bitte erneut anmelden."
                        .to_owned(),
                ));
            }
        };
        self.exchange(&code, &client_id)
    }

    /// Saves the client ID OpenAI just issued.
    fn save_client(&self, client_id: &str) -> Result<(), ProviderError> {
        let _guard = lock(&GUARD);
        let mut record = self
            .store
            .load()
            .map_err(ProviderError::Failed)?
            .unwrap_or_else(|| Record {
                host_id: self.host_id.clone(),
                ..Record::default()
            });
        record.client_id = Some(client_id.to_owned());
        self.store.save(&record).map_err(ProviderError::Failed)
    }

    /// Code against tokens; checks scope and nonce and saves.
    fn exchange(&self, code: &str, client_id: &str) -> Result<Option<String>, ProviderError> {
        let tokens = token_request(
            &self.endpoints,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", client_id),
                ("code", code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect_uri),
                ("resource", RESOURCE),
            ],
        )
        .map_err(|e| match e {
            TokenError::Terminal => ProviderError::Failed(
                "Der Code der Anmeldung ist ungültig, bitte erneut anmelden.".to_owned(),
            ),
            TokenError::Other(message) => ProviderError::Failed(message),
        })?;
        if tokens.refresh_token.is_none() {
            return Err(ProviderError::Failed(
                "ChatGPT hat keine dauerhafte Anmeldung ausgestellt.".to_owned(),
            ));
        }
        if let Some(scope) = &tokens.scope
            && !scope.split_whitespace().any(|s| s == PLAN_SCOPE)
        {
            return Err(ProviderError::Failed(
                "Die Nutzung des ChatGPT-Plans wurde nicht freigegeben.".to_owned(),
            ));
        }
        let id_claims = tokens.id_token.as_deref().and_then(claims).ok_or_else(|| {
            ProviderError::Failed("ChatGPT hat kein lesbares ID-Token geschickt.".to_owned())
        })?;
        if id_claims["nonce"].as_str() != Some(self.nonce.as_str()) {
            return Err(ProviderError::Failed(
                "Das ID-Token gehört nicht zu dieser Anmeldung.".to_owned(),
            ));
        }

        let _guard = lock(&GUARD);
        let mut record = self
            .store
            .load()
            .map_err(ProviderError::Failed)?
            .unwrap_or_else(|| Record {
                host_id: self.host_id.clone(),
                ..Record::default()
            });
        record.clear_tokens();
        record.client_id = Some(client_id.to_owned());
        apply_tokens(&mut record, tokens, now());
        self.store.save(&record).map_err(ProviderError::Failed)?;
        Ok(record.email)
    }
}

/// 32 random bytes, base64url without padding.
fn random() -> Result<String, ProviderError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| ProviderError::Failed(format!("Kein Zufall verfügbar: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Path and query of a `GET` request.
fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut buffer = [0_u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 || head.len() > HEAD_LIMIT {
            break;
        }
        head.extend_from_slice(&buffer[..read]);
    }
    let head = String::from_utf8_lossy(&head);
    let mut parts = head.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then_some(())?;
    let target = parts.next()?;
    target.starts_with('/').then(|| target.to_owned())
}

fn respond(stream: &mut TcpStream, status: u16, text: &str) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let body = format!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Amiscara Writer</title></head><body><p>{}</p></body></html>",
        escape(text)
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Text of an error without the prefix of [`ProviderError`]'s display.
pub fn message(error: &ProviderError) -> String {
    match error {
        ProviderError::Failed(message) => message.clone(),
        other => other.to_string(),
    }
}
