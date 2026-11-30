//! Where the sign-in lives: one JSON entry in the keychain (Secret Store
//! on other systems), never in `settings.toml` or another file.

use std::fmt;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::lock;

/// Service of the keychain entry, the bundle ID of the app.
pub const SERVICE: &str = "net.staude.amiscara.writer";
/// Account of the keychain entry.
pub const ACCOUNT: &str = "chatgpt";

/// Registration and sign-in with ChatGPT.
///
/// `host_id` and `client_id` are the registration and outlive signing
/// out; the other fields belong to one sign-in.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// `ext_agent_host_id`, made once per computer: `urn:uuid:<v4>`.
    pub host_id: String,
    /// Client ID OpenAI issued at the first sign-in (`oaiapp_…`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_token: Option<String>,
    /// End of the access token in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}

impl Record {
    /// Whether someone is signed in: a refresh token is there.
    #[must_use]
    pub fn signed_in(&self) -> bool {
        self.refresh_token.is_some()
    }

    /// Forgets the sign-in, keeps the registration.
    pub fn clear_tokens(&mut self) {
        self.email = None;
        self.access_token = None;
        self.refresh_token = None;
        self.id_token = None;
        self.expires_at = None;
    }
}

/// Tokens never show up in logs or error texts.
impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hidden = |token: &Option<String>| token.as_ref().map(|_| "…");
        f.debug_struct("Record")
            .field("host_id", &self.host_id)
            .field("client_id", &self.client_id)
            .field("email", &self.email)
            .field("access_token", &hidden(&self.access_token))
            .field("refresh_token", &hidden(&self.refresh_token))
            .field("id_token", &hidden(&self.id_token))
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Keeps the [`Record`]; errors are German texts ready to show.
pub trait SecretStore: Send + Sync {
    /// The entry, `None` if there is none.
    ///
    /// # Errors
    ///
    /// The store cannot be read or the entry is unreadable.
    fn load(&self) -> Result<Option<Record>, String>;

    /// Writes the entry, replacing the one before.
    ///
    /// # Errors
    ///
    /// The store cannot be written.
    fn save(&self, record: &Record) -> Result<(), String>;

    /// Removes the entry; without one nothing happens.
    ///
    /// # Errors
    ///
    /// The store cannot be written.
    fn delete(&self) -> Result<(), String>;
}

/// The keychain of the system, entry [`SERVICE`] / [`ACCOUNT`].
#[derive(Debug, Clone, Copy, Default)]
pub struct KeychainStore;

impl KeychainStore {
    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| failed(&e))
    }
}

fn failed(error: &keyring::Error) -> String {
    format!("Der Schlüsselbund meldet: {error}")
}

impl SecretStore for KeychainStore {
    fn load(&self) -> Result<Option<Record>, String> {
        match Self::entry()?.get_password() {
            Ok(json) => serde_json::from_str(&json).map(Some).map_err(|_| {
                "Der Eintrag im Schlüsselbund ist unlesbar, Trennen löscht ihn.".to_owned()
            }),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(&e)),
        }
    }

    fn save(&self, record: &Record) -> Result<(), String> {
        let json = serde_json::to_string(record).map_err(|e| e.to_string())?;
        Self::entry()?.set_password(&json).map_err(|e| failed(&e))
    }

    fn delete(&self) -> Result<(), String> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(&e)),
        }
    }
}

/// Keeps the entry in memory, for tests.
#[derive(Debug, Default)]
pub struct MemoryStore(Mutex<Option<Record>>);

impl MemoryStore {
    #[must_use]
    pub fn new(record: Option<Record>) -> Self {
        Self(Mutex::new(record))
    }
}

impl SecretStore for MemoryStore {
    fn load(&self) -> Result<Option<Record>, String> {
        Ok(lock(&self.0).clone())
    }

    fn save(&self, record: &Record) -> Result<(), String> {
        *lock(&self.0) = Some(record.clone());
        Ok(())
    }

    fn delete(&self) -> Result<(), String> {
        *lock(&self.0) = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SERVICE;

    /// Compares the name only; no entry of the keychain is opened.
    #[test]
    fn the_keychain_service_is_writers_own() {
        assert_eq!(SERVICE, "net.staude.amiscara.writer");
    }
}
