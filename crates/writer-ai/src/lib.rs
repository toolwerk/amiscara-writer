//! AI building blocks of the core.
//!
//! Actions are ready-made commands as Markdown files with front matter (see
//! `docs/aktionen.md`). The core hands bundled, global and folder actions
//! out as one list ([`actions::folders`], [`actions::load`]); showing them
//! belongs to the palette.
//!
//! Providers (`docs/konzept.md`, section Anbieter) run them: Claude Code,
//! ChatGPT, the APIs of Anthropic and OpenAI and local models of Ollama and
//! LM Studio ([`local`]). Every provider sits behind [`Provider`]: [`Provider::check`] says whether
//! it can run, [`Provider::run`] sends a [`Request`] and reports text,
//! progress and limits as [`Event`]s while the run lasts. Turning the answer
//! into suggestions is up to the caller (⌘K, actions). [`run_with_fallback`]
//! tries the providers in their order and moves on to the next one only as
//! long as no text has arrived.
//!
//! [`setup`] turns the settings `[ai]` into providers: which ones are
//! chosen and allowed for a document or an action, and what a request
//! would send.
//!
//! Everything blocks and uses threads, no async runtime: the caller runs a
//! request on a thread of its own and stops it with [`Cancel`].
//!
//! # Provenance
//!
//! Copied from Amiscara Edit
//! (<https://github.com/toolwerk/amiscara-edit>), `crates/edit-ai`,
//! commit `e793f83921bf6d2112e4925eb064bed02e57cc7e`. References to
//! `docs/...` and to issue numbers in this crate mean that repository.

pub mod actions;
pub mod anthropic;
pub mod api_key;
pub mod chain;
pub mod chatgpt;
pub mod claude_code;
#[cfg(test)]
mod fake;
mod http;
pub mod keys;
pub mod local;
pub mod openai;
pub mod prompt;
pub mod setup;

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use actions::{
    ACTIONS_DIR, Action, ActionProblem, Actions, FOLDER_ACTIONS_DIR, MAX_BYTES, PROVIDERS, Scope,
    Source, builtin, folders, global_folder, load,
};
pub use anthropic::Anthropic;
pub use chain::{ChainError, run_with_fallback};
pub use chatgpt::ChatGpt;
pub use claude_code::ClaudeCode;
pub use keys::{BoundKey, KeyBindings, KeyConflict, TakenKey, bind_keys, canonical};
pub use local::Local;
pub use openai::OpenAi;
pub use setup::{
    Available, Preview, allowed, available, build, describe, for_action, keep_unknown, runs_here,
};

/// What a provider is asked to do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// The prompt, with the context (selection, section, document) already in it.
    pub prompt: String,
    /// Model of the provider; `None` keeps its default.
    pub model: Option<String>,
    /// Session of an earlier run to continue, from [`Outcome::session_id`].
    pub resume: Option<String>,
    /// MCP server the provider may use; without one it has no tools at all.
    pub mcp: Option<McpServer>,
    /// How long the run may take, also while text is still coming;
    /// `None` keeps the limit of the provider (300 s for Claude Code).
    pub timeout: Option<Duration>,
}

/// An MCP server started by the provider over stdio.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpServer {
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// What happens during a run, in the order it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The provider runs. `api_key` is true if it is billed through an API
    /// key instead of a subscription.
    Started {
        session_id: String,
        model: String,
        api_key: bool,
    },
    /// A piece of the answer.
    Text(String),
    /// The provider calls a tool.
    Tool { name: String },
    /// The limit is close; `resets_at` in Unix seconds.
    LimitWarning { resets_at: Option<u64> },
    /// The limit is reached; `resets_at` in Unix seconds.
    LimitReached { resets_at: Option<u64> },
    /// [`run_with_fallback`] gives up on provider `from` and tries the next one.
    Fallback {
        from: &'static str,
        reason: ProviderError,
    },
}

/// A finished run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// [`Provider::id`] of the provider that answered.
    pub provider: &'static str,
    /// The whole answer.
    pub text: String,
    /// Session to continue with [`Request::resume`], if the provider has one.
    pub session_id: Option<String>,
}

/// A provider that can run, from [`Provider::check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub version: String,
    /// How the provider is signed in, e.g. `claude.ai` for a subscription.
    pub auth_method: String,
    /// Program of the provider, if it runs one.
    pub path: Option<PathBuf>,
}

/// Why a provider cannot run or did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// The program of the provider is missing; with the fixed path, if any.
    NotFound(Option<PathBuf>),
    /// The program is older than the provider supports.
    TooOld { version: String },
    /// Nobody is signed in to the provider.
    NotLoggedIn,
    /// The limit is reached; free again at `resets_at` (Unix seconds), if known.
    Limit { resets_at: Option<u64> },
    /// The run took too long and was ended.
    Timeout,
    /// The run was stopped through [`Cancel`].
    Cancelled,
    /// Anything else, with the message of the provider.
    Failed(String),
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(None) => f.write_str("Das Programm des Anbieters wurde nicht gefunden."),
            Self::NotFound(Some(path)) => {
                write!(
                    f,
                    "Das Programm wurde unter {} nicht gefunden.",
                    path.display()
                )
            }
            Self::TooOld { version } => write!(
                f,
                "Version {version} ist zu alt, bitte das Programm des Anbieters aktualisieren."
            ),
            Self::NotLoggedIn => {
                f.write_str("Nicht angemeldet, die Anmeldung geschieht im Programm des Anbieters.")
            }
            Self::Limit { .. } => f.write_str("Das Limit des Anbieters ist erreicht."),
            Self::Timeout => {
                f.write_str("Der Anbieter hat zu lange gebraucht, der Lauf wurde beendet.")
            }
            Self::Cancelled => f.write_str("Der Lauf wurde abgebrochen."),
            Self::Failed(message) => write!(f, "Der Anbieter meldet: {message}"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// Stops a run from another thread; clones share the same state.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// A provider of answers, e.g. [`ClaudeCode`], [`ChatGpt`], [`Anthropic`],
/// [`OpenAi`] or [`Local`].
pub trait Provider: Send + Sync {
    /// Stable key for settings, e.g. `claude-code`.
    fn id(&self) -> &'static str;

    /// Name in the interface.
    fn name(&self) -> &'static str;

    /// Model a run takes unless the request names one; `None` if the
    /// provider decides (or knows it only while running).
    fn model(&self) -> Option<String> {
        None
    }

    /// Whether the provider can run.
    ///
    /// # Errors
    ///
    /// [`ProviderError`] with the reason it cannot.
    fn check(&self) -> Result<Ready, ProviderError>;

    /// Runs `request` and hands every [`Event`] to `sink` as it comes.
    ///
    /// # Errors
    ///
    /// [`ProviderError`] if the run does not finish with an answer.
    fn run(
        &self,
        request: &Request,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Event),
    ) -> Result<Outcome, ProviderError>;
}
