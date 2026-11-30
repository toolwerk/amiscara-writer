//! What the providers with an own API key share (`docs/einstellungen.md`,
//! section KI): the key in the keychain (Secret Store on other systems),
//! never in `settings.toml` or another file, a hint of it for the
//! interface, models to choose from and the errors of their APIs.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::Value;

use crate::chatgpt::store::SERVICE;
use crate::http::{Reply, lock, now};
use crate::{Event, ProviderError};

/// A model an API offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    /// Name in the interface, the ID if the API names none.
    pub name: String,
}

/// Keeps one key per provider; errors are German texts ready to show.
pub trait KeyStore: Send + Sync {
    /// The key of `account` (the ID of the provider), `None` if there is none.
    ///
    /// # Errors
    ///
    /// The store cannot be read.
    fn load(&self, account: &str) -> Result<Option<String>, String>;

    /// Writes the key, replacing the one before.
    ///
    /// # Errors
    ///
    /// The store cannot be written.
    fn save(&self, account: &str, key: &str) -> Result<(), String>;

    /// Removes the key; without one nothing happens.
    ///
    /// # Errors
    ///
    /// The store cannot be written.
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The keychain of the system: service [`SERVICE`], account the ID of the
/// provider (`anthropic`, `openai`).
#[derive(Debug, Clone, Copy, Default)]
pub struct KeychainKeys;

fn entry(account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, account).map_err(|e| failed(&e))
}

fn failed(error: &keyring::Error) -> String {
    format!("Der Schlüsselbund meldet: {error}")
}

impl KeyStore for KeychainKeys {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        match entry(account)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(&e)),
        }
    }

    fn save(&self, account: &str, key: &str) -> Result<(), String> {
        entry(account)?.set_password(key).map_err(|e| failed(&e))
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(&e)),
        }
    }
}

/// Keeps the keys in memory, for tests.
#[derive(Debug, Default)]
pub struct MemoryKeys(Mutex<BTreeMap<String, String>>);

impl MemoryKeys {
    /// A store holding `key` for `account`.
    #[must_use]
    pub fn with(account: &str, key: &str) -> Self {
        let keys = Self::default();
        lock(&keys.0).insert(account.to_owned(), key.to_owned());
        keys
    }
}

impl KeyStore for MemoryKeys {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        Ok(lock(&self.0).get(account).cloned())
    }

    fn save(&self, account: &str, key: &str) -> Result<(), String> {
        lock(&self.0).insert(account.to_owned(), key.to_owned());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        lock(&self.0).remove(account);
        Ok(())
    }
}

/// What the interface shows of a key: `…` and its last four characters.
#[must_use]
pub fn hint(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "…".to_owned();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("…{tail}")
}

/// Saves `key` for `account` without spaces around it.
///
/// # Errors
///
/// „Der Schlüssel ist leer.“ or the error of the store.
pub fn save(store: &dyn KeyStore, account: &str, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Der Schlüssel ist leer.".to_owned());
    }
    store.save(account, key)
}

/// The hint of the key of `account`, `None` without one.
///
/// # Errors
///
/// The store cannot be read.
pub fn key_hint(store: &dyn KeyStore, account: &str) -> Result<Option<String>, String> {
    Ok(store.load(account)?.map(|key| hint(&key)))
}

/// The key of `account` for a call, or `missing` as the error.
pub(crate) fn key(
    store: &dyn KeyStore,
    account: &str,
    missing: &str,
) -> Result<String, ProviderError> {
    store
        .load(account)
        .map_err(ProviderError::Failed)?
        .filter(|key| !key.is_empty())
        .ok_or_else(|| ProviderError::Failed(missing.to_owned()))
}

/// Error of a call to the API of `name` (e.g. „Anthropic-API“) that is not
/// 200: 401 rejects the key, 429 or one of `limit_codes` is the limit,
/// announced as [`Event::LimitReached`] first.
pub(crate) fn http_error(
    name: &str,
    reply: &Reply,
    limit_codes: &[&str],
    sink: &mut dyn FnMut(Event),
) -> ProviderError {
    let error: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    let error = &error["error"];
    if reply.status == 401 {
        return ProviderError::Failed(format!("Die {name} lehnt den Schlüssel ab."));
    }
    let code = error["code"]
        .as_str()
        .or_else(|| error["type"].as_str())
        .unwrap_or_default();
    if reply.status == 429 || limit_codes.contains(&code) {
        let resets_at = reply.retry_after.map(|secs| now() + secs);
        sink(Event::LimitReached { resets_at });
        return ProviderError::Limit { resets_at };
    }
    ProviderError::Failed(
        error["message"]
            .as_str()
            .filter(|m| !m.is_empty())
            .map_or_else(|| format!("HTTP {}", reply.status), str::to_owned),
    )
}

#[cfg(test)]
mod tests {
    use super::{KeyStore, MemoryKeys, hint, http_error, key_hint, save};
    use crate::http::{Reply, now};
    use crate::{Event, ProviderError};

    #[test]
    fn hint_shows_only_the_end() {
        assert_eq!(hint("sk-ant-api03-abcdefa1B2"), "…a1B2");
        assert_eq!(hint("kurz"), "…");
        assert_eq!(hint("ääääääääÜÖ12"), "…ÜÖ12");
    }

    #[test]
    fn saving_trims_and_refuses_empty_keys() {
        let keys = MemoryKeys::default();
        assert_eq!(
            save(&keys, "anthropic", "  \n"),
            Err("Der Schlüssel ist leer.".to_owned())
        );
        assert_eq!(keys.load("anthropic"), Ok(None));
        save(&keys, "anthropic", " sk-geheim-1234\n").expect("sichern");
        assert_eq!(keys.load("anthropic"), Ok(Some("sk-geheim-1234".into())));
        assert_eq!(key_hint(&keys, "anthropic"), Ok(Some("…1234".into())));
        assert_eq!(key_hint(&keys, "openai"), Ok(None));
        keys.delete("anthropic").expect("löschen");
        keys.delete("anthropic").expect("nochmal löschen");
        assert_eq!(key_hint(&keys, "anthropic"), Ok(None));
    }

    fn reply(status: u16, body: &str, retry_after: Option<u64>) -> Reply {
        Reply {
            status,
            body: body.to_owned(),
            retry_after,
        }
    }

    #[test]
    fn errors_of_the_api() {
        let mut events = Vec::new();
        let mut sink = |e| events.push(e);
        assert_eq!(
            http_error("Anthropic-API", &reply(401, "{}", None), &[], &mut sink),
            ProviderError::Failed("Die Anthropic-API lehnt den Schlüssel ab.".into())
        );
        let limit = http_error(
            "OpenAI-API",
            &reply(429, "{}", Some(30)),
            &["insufficient_quota"],
            &mut sink,
        );
        let ProviderError::Limit {
            resets_at: Some(at),
        } = limit
        else {
            panic!("{limit:?}");
        };
        assert!(at >= now() + 29 && at <= now() + 31);
        assert_eq!(
            http_error(
                "OpenAI-API",
                &reply(
                    400,
                    r#"{"error":{"code":"insufficient_quota","message":"x"}}"#,
                    None
                ),
                &["insufficient_quota"],
                &mut sink,
            ),
            ProviderError::Limit { resets_at: None }
        );
        assert_eq!(
            http_error(
                "Anthropic-API",
                &reply(
                    400,
                    r#"{"type":"error","error":{"type":"invalid_request_error","message":"Falsch"}}"#,
                    None
                ),
                &[],
                &mut sink,
            ),
            ProviderError::Failed("Falsch".into())
        );
        assert_eq!(
            http_error("Anthropic-API", &reply(500, "kaputt", None), &[], &mut sink),
            ProviderError::Failed("HTTP 500".into())
        );
        assert_eq!(
            events,
            [
                Event::LimitReached {
                    resets_at: Some(at)
                },
                Event::LimitReached { resets_at: None }
            ]
        );
    }
}
