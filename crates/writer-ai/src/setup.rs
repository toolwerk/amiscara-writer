//! From the settings `[ai]` to providers (`docs/einstellungen.md`,
//! section KI): which providers the app knows, which of the chosen ones a
//! document allows, the providers themselves and what a request would send.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use writer_core::{AiRule, AiSettings, ai_rule_for};

use crate::api_key::KeychainKeys;
use crate::local::{Kind, base_url, is_loopback};
use crate::{Anthropic, ChatGpt, Local, OpenAi, Provider, Request, anthropic, chatgpt, openai};
#[cfg(feature = "claude-code")]
use crate::{ClaudeCode, claude_code};

/// IDs of providers that can run on this computer; only they may work in
/// a folder with the rule „Nur lokal“, as long as their address points at
/// this computer ([`runs_here`]).
pub const LOCAL: [&str; 2] = [Kind::Ollama.id(), Kind::LmStudio.id()];

/// A provider built into the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Available {
    pub id: &'static str,
    pub name: &'static str,
    /// Can run on this computer (a local server); whether it does depends
    /// on its address, see [`runs_here`].
    pub local: bool,
}

/// The providers built into the app, in the order the settings show them.
/// Claude Code only with the build option `claude-code`.
#[must_use]
pub fn available() -> Vec<Available> {
    [
        #[cfg(feature = "claude-code")]
        (claude_code::ID, claude_code::NAME),
        (chatgpt::ID, chatgpt::NAME),
        (anthropic::ID, anthropic::NAME),
        (openai::ID, openai::NAME),
        (Kind::Ollama.id(), Kind::Ollama.name()),
        (Kind::LmStudio.id(), Kind::LmStudio.name()),
    ]
    .into_iter()
    .map(|(id, name)| Available {
        id,
        name,
        local: LOCAL.contains(&id),
    })
    .collect()
}

/// Whether the provider `id` runs on this computer: a local server whose
/// address in `ai` (or its default) points at this computer.
#[must_use]
pub fn runs_here(id: &str, ai: &AiSettings) -> bool {
    Kind::from_id(id).is_some_and(|kind| is_loopback(&base_url(kind, kind.url_in(ai))))
}

/// IDs of the chosen providers that may work on `document`, in the order
/// they are tried.
///
/// Only providers built into the app count. The rule of the deepest folder
/// of `[ai.folders]` holding `document` applies: „Keine KI“ leaves none,
/// „Nur lokal“ only those that run on this computer ([`runs_here`]);
/// without a document there is no rule. `local_only` (an action that must
/// stay local) keeps only those too.
#[must_use]
pub fn allowed(ai: &AiSettings, document: Option<&Path>, local_only: bool) -> Vec<String> {
    let rule = document.map_or(AiRule::All, |doc| ai_rule_for(&ai.folders, doc));
    let known = available();
    ai.providers
        .iter()
        .filter_map(|id| known.iter().find(|p| p.id == id))
        .filter(|p| match rule {
            AiRule::None => false,
            AiRule::Local => runs_here(p.id, ai),
            AiRule::All => !local_only || runs_here(p.id, ai),
        })
        .map(|p| p.id.to_owned())
        .collect()
}

/// IDs of the providers an action may run with on `document`, in the order
/// they are tried.
///
/// The providers of [`allowed`]; an action naming `providers` keeps only
/// those of them that are allowed, in its own order and each once. An
/// action narrows the providers, it never adds one.
#[must_use]
pub fn for_action(
    ai: &AiSettings,
    document: Option<&Path>,
    providers: &[String],
    local_only: bool,
) -> Vec<String> {
    let allowed = allowed(ai, document, local_only);
    if providers.is_empty() {
        return allowed;
    }
    let mut out: Vec<String> = Vec::new();
    for id in providers {
        if allowed.contains(id) && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// The providers for `ids`, in their order; unknown IDs are left out.
/// Building starts no program and reads no keychain; ChatGPT keeps its
/// sign-in, the APIs their keys in the keychain of the system, the APIs
/// and the local servers get their model from the settings, the local
/// servers their address too.
#[must_use]
#[cfg_attr(not(feature = "claude-code"), allow(unused_variables))]
pub fn build(ids: &[String], ai: &AiSettings, extra_dirs: &[PathBuf]) -> Vec<Box<dyn Provider>> {
    ids.iter()
        .filter_map(|id| -> Option<Box<dyn Provider>> {
            match id.as_str() {
                #[cfg(feature = "claude-code")]
                claude_code::ID => Some(Box::new(ClaudeCode::new(
                    ai.claude_code_path.as_ref().map(PathBuf::from),
                    extra_dirs.to_vec(),
                ))),
                chatgpt::ID => Some(Box::new(ChatGpt::new(
                    Arc::new(chatgpt::KeychainStore),
                    chatgpt::Endpoints::default(),
                ))),
                anthropic::ID => Some(Box::new(Anthropic::new(
                    Arc::new(KeychainKeys),
                    anthropic::Endpoints::default(),
                    ai.anthropic_model.clone(),
                ))),
                openai::ID => Some(Box::new(OpenAi::new(
                    Arc::new(KeychainKeys),
                    openai::Endpoints::default(),
                    ai.openai_model.clone(),
                ))),
                other => Kind::from_id(other)
                    .map(|kind| -> Box<dyn Provider> { Box::new(Local::from_settings(kind, ai)) }),
            }
        })
        .collect()
}

/// `chosen` (the providers of the app, in their new order) followed by the
/// IDs of `before` the app does not know, so a provider of a newer version
/// is kept when this one saves.
#[must_use]
pub fn keep_unknown(chosen: &[String], before: &[String]) -> Vec<String> {
    let known = available();
    let mut ids: Vec<String> = Vec::new();
    for id in chosen {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    for id in before {
        if !known.iter().any(|p| p.id == id) && !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids
}

/// What a request sends, shown before sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Names of the providers in the order they are tried.
    pub providers: Vec<String>,
    /// Model asked for; `None` keeps the default of the provider.
    pub model: Option<String>,
    /// Whether the provider gets tools (the MCP server of the app).
    pub tools: bool,
    /// The whole text sent.
    pub prompt: String,
    /// Length of the prompt in Unicode characters.
    pub chars: usize,
}

/// What `request` would send to `providers`; the model is that of the
/// request, else the one the first provider takes.
#[must_use]
pub fn describe(request: &Request, providers: &[&dyn Provider]) -> Preview {
    Preview {
        providers: providers.iter().map(|p| p.name().to_owned()).collect(),
        model: request
            .model
            .clone()
            .or_else(|| providers.first().and_then(|p| p.model())),
        tools: request.mcp.is_some(),
        prompt: request.prompt.clone(),
        chars: request.prompt.chars().count(),
    }
}

#[cfg(test)]
mod tests {
    use super::{LOCAL, allowed, available, build, describe, for_action, keep_unknown, runs_here};
    #[cfg(feature = "claude-code")]
    use crate::claude_code;
    use crate::{
        Cancel, Event, McpServer, Outcome, Provider, ProviderError, Ready, Request, anthropic,
        chatgpt, openai,
    };
    use std::path::{Path, PathBuf};
    use writer_core::{AiFolder, AiRule, AiSettings};

    struct Fake(&'static str);

    impl Provider for Fake {
        fn id(&self) -> &'static str {
            self.0
        }

        fn name(&self) -> &'static str {
            self.0
        }

        fn check(&self) -> Result<Ready, ProviderError> {
            Err(ProviderError::NotFound(None))
        }

        fn run(
            &self,
            _request: &Request,
            _cancel: &Cancel,
            _sink: &mut dyn FnMut(Event),
        ) -> Result<Outcome, ProviderError> {
            Err(ProviderError::Cancelled)
        }
    }

    fn settings(providers: &[&str], folders: &[(&str, AiRule)]) -> AiSettings {
        AiSettings {
            providers: providers.iter().map(|&p| p.to_owned()).collect(),
            folders: folders
                .iter()
                .map(|&(path, rule)| AiFolder {
                    path: path.to_owned(),
                    rule,
                })
                .collect(),
            ..AiSettings::default()
        }
    }

    #[test]
    fn chatgpt_the_apis_and_the_local_servers_are_always_built_in() {
        let providers = available();
        let ids: Vec<&str> = providers.iter().map(|p| p.id).collect();
        assert!(
            ids.ends_with(&[
                chatgpt::ID,
                anthropic::ID,
                openai::ID,
                "ollama",
                "lm-studio"
            ]),
            "{ids:?}"
        );
        let names: Vec<&str> = providers.iter().map(|p| p.name).collect();
        assert!(
            names.ends_with(&[
                chatgpt::NAME,
                "Anthropic-API (eigener Schlüssel)",
                "OpenAI-API (eigener Schlüssel)",
                "Ollama",
                "LM Studio"
            ]),
            "{names:?}"
        );
        // Only the local servers are local.
        for p in &providers {
            assert_eq!(p.local, LOCAL.contains(&p.id), "{}", p.id);
        }
        assert_eq!(LOCAL, ["ollama", "lm-studio"]);
        let ai = AiSettings::default();
        let built = build(&["chatgpt".to_owned()], &ai, &[]);
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].id(), chatgpt::ID);
    }

    #[cfg(feature = "claude-code")]
    #[test]
    fn claude_code_is_built_in_first_with_the_option() {
        let providers = available();
        assert_eq!(providers.len(), 6);
        assert_eq!(providers[0].id, claude_code::ID);
        assert_eq!(providers[0].name, claude_code::NAME);
        assert_eq!(providers[1].id, chatgpt::ID);
        assert!(!LOCAL.contains(&claude_code::ID));
        let built = build(&["claude-code".to_owned()], &AiSettings::default(), &[]);
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].id(), claude_code::ID);
    }

    #[cfg(not(feature = "claude-code"))]
    #[test]
    fn claude_code_is_not_offered_without_the_option() {
        let providers = available();
        assert_eq!(providers.len(), 5);
        assert!(providers.iter().all(|p| p.id != "claude-code"));
        let ai = settings(&["claude-code", "chatgpt"], &[]);
        assert_eq!(allowed(&ai, None, false), ["chatgpt"]);
        assert!(build(&["claude-code".to_owned()], &ai, &[]).is_empty());
        // The ID stays in the settings behind the known ones.
        assert_eq!(
            keep_unknown(&["chatgpt".to_owned()], &["claude-code".to_owned()]),
            ["chatgpt", "claude-code"]
        );
    }

    #[test]
    fn the_apis_get_their_model_from_the_settings() {
        let all = ["anthropic".to_owned(), "openai".to_owned()];
        let built = build(&all, &AiSettings::default(), &[]);
        assert_eq!(built[0].id(), anthropic::ID);
        assert_eq!(built[0].model().as_deref(), Some(anthropic::DEFAULT_MODEL));
        assert_eq!(built[1].id(), openai::ID);
        assert_eq!(built[1].model(), None);
        let ai = AiSettings {
            anthropic_model: Some("claude-haiku-5-5".into()),
            openai_model: Some("gpt-neu".into()),
            ..AiSettings::default()
        };
        let built = build(&all, &ai, &[]);
        assert_eq!(built[0].model().as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(built[1].model().as_deref(), Some("gpt-neu"));

        // The preview names the model of the first provider.
        let request = Request::default();
        let first: Vec<&dyn Provider> = built.iter().map(AsRef::as_ref).collect();
        assert_eq!(
            describe(&request, &first).model.as_deref(),
            Some("claude-haiku-5-5")
        );
        assert_eq!(
            describe(&request, &first[1..]).model.as_deref(),
            Some("gpt-neu")
        );
    }

    #[test]
    fn nothing_chosen_means_no_provider() {
        assert!(allowed(&AiSettings::default(), None, false).is_empty());
        assert!(build(&[], &AiSettings::default(), &[]).is_empty());
    }

    #[test]
    fn only_known_providers_in_their_order() {
        let ai = settings(&["ollama-neu", "chatgpt"], &[]);
        assert_eq!(allowed(&ai, None, false), ["chatgpt"]);
        assert_eq!(allowed(&ai, Some(Path::new("/a/b.md")), false), ["chatgpt"]);
        assert!(allowed(&ai, None, true).is_empty());
        let built = build(
            &allowed(&ai, None, false),
            &ai,
            &[PathBuf::from("/opt/bin")],
        );
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].id(), chatgpt::ID);
        assert!(build(&["ollama-neu".to_owned()], &ai, &[]).is_empty());
    }

    #[test]
    fn the_local_servers_get_model_and_address_from_the_settings() {
        let all = ["ollama".to_owned(), "lm-studio".to_owned()];
        let built = build(&all, &AiSettings::default(), &[]);
        assert_eq!(built.len(), 2);
        assert_eq!(built[0].id(), "ollama");
        assert_eq!(built[0].name(), "Ollama");
        assert_eq!(built[0].model(), None);
        assert_eq!(built[1].id(), "lm-studio");
        let ai = AiSettings {
            ollama_model: Some("qwen3:8b".into()),
            lm_studio_model: Some("gemma".into()),
            ..AiSettings::default()
        };
        let built = build(&all, &ai, &[]);
        assert_eq!(built[0].model().as_deref(), Some("qwen3:8b"));
        assert_eq!(built[1].model().as_deref(), Some("gemma"));
    }

    #[test]
    fn only_a_local_server_on_this_computer_runs_here() {
        let mut ai = AiSettings::default();
        assert!(runs_here("ollama", &ai));
        assert!(runs_here("lm-studio", &ai));
        assert!(!runs_here("chatgpt", &ai));
        assert!(!runs_here("unbekannt", &ai));
        ai.ollama_url = Some("http://127.0.0.1:11434/v1".into());
        assert!(runs_here("ollama", &ai));
        ai.ollama_url = Some("http://192.168.1.5:11434".into());
        assert!(!runs_here("ollama", &ai));
        assert!(runs_here("lm-studio", &ai));
        ai.lm_studio_url = Some("mac-mini.local:1234".into());
        assert!(!runs_here("lm-studio", &ai));
    }

    #[test]
    fn local_only_keeps_local_servers_only_at_a_local_address() {
        let mut ai = settings(
            &["chatgpt", "ollama", "lm-studio"],
            &[("/a", AiRule::Local)],
        );
        let doc = Some(Path::new("/a/x.md"));
        assert_eq!(allowed(&ai, doc, false), ["ollama", "lm-studio"]);
        assert_eq!(allowed(&ai, None, true), ["ollama", "lm-studio"]);
        assert_eq!(
            allowed(&ai, None, false),
            ["chatgpt", "ollama", "lm-studio"]
        );
        // A server on another computer is no longer local.
        ai.ollama_url = Some("http://192.168.1.5:11434".into());
        assert_eq!(allowed(&ai, doc, false), ["lm-studio"]);
        assert_eq!(allowed(&ai, None, true), ["lm-studio"]);
        assert_eq!(
            for_action(&ai, None, &ids(&["ollama", "lm-studio"]), true),
            ["lm-studio"]
        );
        // Outside the folder and without local_only it still runs.
        assert_eq!(
            allowed(&ai, Some(Path::new("/b/x.md")), false),
            ["chatgpt", "ollama", "lm-studio"]
        );
        ai.lm_studio_url = Some("http://mac-mini.local:1234".into());
        assert!(allowed(&ai, doc, false).is_empty());
    }

    #[test]
    fn folder_rules_narrow_the_providers() {
        let ai = settings(
            &["chatgpt"],
            &[
                ("/a", AiRule::Local),
                ("/a/Privat", AiRule::None),
                ("/a/Offen", AiRule::All),
            ],
        );
        assert!(allowed(&ai, Some(Path::new("/a/x.md")), false).is_empty());
        assert!(allowed(&ai, Some(Path::new("/a/Privat/x.md")), false).is_empty());
        assert_eq!(
            allowed(&ai, Some(Path::new("/a/Offen/x.md")), false),
            ["chatgpt"]
        );
        assert_eq!(allowed(&ai, Some(Path::new("/b/x.md")), false), ["chatgpt"]);
        // Without a document no folder rule holds.
        assert_eq!(allowed(&ai, None, false), ["chatgpt"]);
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|&id| id.to_owned()).collect()
    }

    #[test]
    fn action_without_providers_takes_the_allowed_ones() {
        let ai = settings(&["chatgpt"], &[]);
        assert_eq!(for_action(&ai, None, &[], false), ["chatgpt"]);
        assert!(for_action(&AiSettings::default(), None, &[], false).is_empty());
    }

    #[test]
    fn action_keeps_its_order_and_only_allowed_ones() {
        let mut ai = settings(&["chatgpt"], &[]);
        assert_eq!(
            for_action(&ai, None, &ids(&["ollama", "chatgpt", "chatgpt"]), false),
            ["chatgpt"]
        );
        // A provider the settings do not choose is never added.
        assert!(for_action(&ai, None, &ids(&["openai"]), false).is_empty());
        // Unknown IDs in the settings stay out too.
        ai.providers.push("ollama-neu".to_owned());
        assert!(for_action(&ai, None, &ids(&["ollama-neu"]), false).is_empty());
    }

    #[test]
    fn action_follows_folder_rules_and_local_only() {
        let ai = settings(&["chatgpt"], &[("/a/Privat", AiRule::None)]);
        let mine = ids(&["chatgpt"]);
        assert!(for_action(&ai, Some(Path::new("/a/Privat/x.md")), &mine, false).is_empty());
        assert_eq!(
            for_action(&ai, Some(Path::new("/a/x.md")), &mine, false),
            ["chatgpt"]
        );
        assert!(for_action(&ai, Some(Path::new("/a/x.md")), &mine, true).is_empty());
        assert!(for_action(&ai, None, &[], true).is_empty());
    }

    #[test]
    fn saving_keeps_unknown_ids_behind_the_known_ones() {
        let before = [
            "ollama-neu".to_owned(),
            "ollama".to_owned(),
            "chatgpt".to_owned(),
        ];
        assert_eq!(
            keep_unknown(&["chatgpt".to_owned()], &before),
            ["chatgpt", "ollama-neu"]
        );
        assert_eq!(keep_unknown(&[], &before), ["ollama-neu"]);
        assert_eq!(
            keep_unknown(&["chatgpt".to_owned(), "chatgpt".to_owned()], &[]),
            ["chatgpt"]
        );
    }

    #[test]
    fn preview_names_providers_model_tools_and_text() {
        let first = Fake("Erster");
        let second = Fake("Zweiter");
        let request = Request {
            prompt: "Kürze: Größe 😀".into(),
            ..Request::default()
        };
        let preview = describe(&request, &[&first, &second]);
        assert_eq!(preview.providers, ["Erster", "Zweiter"]);
        assert_eq!(preview.model, None);
        assert!(!preview.tools);
        assert_eq!(preview.prompt, "Kürze: Größe 😀");
        assert_eq!(preview.chars, 14);

        let request = Request {
            model: Some("opus".into()),
            mcp: Some(McpServer::default()),
            ..request
        };
        let preview = describe(&request, &[&first]);
        assert_eq!(preview.model.as_deref(), Some("opus"));
        assert!(preview.tools);
    }
}
