//! Fallback over several providers in their order.

use std::fmt;

use crate::{Cancel, Event, Outcome, Provider, ProviderError, Request};

/// Why [`run_with_fallback`] has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainError {
    /// No provider was given.
    NoProvider,
    /// `provider` failed after text had arrived, or the run was cancelled;
    /// no other provider was tried after that.
    Stopped {
        provider: &'static str,
        error: ProviderError,
    },
    /// Every provider failed before any text, in their order.
    AllFailed(Vec<(&'static str, ProviderError)>),
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProvider => f.write_str("Es ist kein Anbieter eingerichtet."),
            Self::Stopped { error, .. } => write!(f, "{error}"),
            Self::AllFailed(errors) => match errors.last() {
                Some((_, error)) => write!(f, "Kein Anbieter hat geantwortet. {error}"),
                None => f.write_str("Kein Anbieter hat geantwortet."),
            },
        }
    }
}

impl std::error::Error for ChainError {}

/// Runs `request` with the first provider of `providers` that answers.
///
/// A provider that fails before any [`Event::Text`] or [`Event::Tool`]
/// gives way to the next one, announced by [`Event::Fallback`]; the next
/// one starts a new session with its own default model (`resume` and
/// `model` are dropped), because both belong to the first provider. Once
/// text or a tool call has come a failure ends the chain, so no two half
/// answers land in the document and no tool runs twice. A cancelled run ends it as well.
///
/// # Errors
///
/// [`ChainError::NoProvider`] for an empty list, [`ChainError::Stopped`]
/// after text or on cancel, [`ChainError::AllFailed`] if none answered.
pub fn run_with_fallback(
    providers: &[&dyn Provider],
    request: &Request,
    cancel: &Cancel,
    sink: &mut dyn FnMut(Event),
) -> Result<Outcome, ChainError> {
    if providers.is_empty() {
        return Err(ChainError::NoProvider);
    }
    // Session and model belong to the first provider.
    let fresh = Request {
        resume: None,
        model: None,
        ..request.clone()
    };
    let mut errors = Vec::new();
    for (index, provider) in providers.iter().enumerate() {
        let request = if index == 0 { request } else { &fresh };
        // After text or a tool call the next provider would repeat it.
        let mut got_text = false;
        let result = provider.run(request, cancel, &mut |event| {
            if matches!(event, Event::Text(_) | Event::Tool { .. }) {
                got_text = true;
            }
            sink(event);
        });
        let error = match result {
            Ok(outcome) => return Ok(outcome),
            Err(error) => error,
        };
        if got_text || error == ProviderError::Cancelled || cancel.is_cancelled() {
            return Err(ChainError::Stopped {
                provider: provider.id(),
                error,
            });
        }
        if index + 1 < providers.len() {
            sink(Event::Fallback {
                from: provider.id(),
                reason: error.clone(),
            });
        }
        errors.push((provider.id(), error));
    }
    Err(ChainError::AllFailed(errors))
}

#[cfg(test)]
mod tests {
    use super::{ChainError, run_with_fallback};
    use crate::{Cancel, Event, Outcome, Provider, ProviderError, Ready, Request};
    use std::sync::Mutex;

    /// Sends `texts` (or a tool call for `tool:`), then ends with
    /// `result`; records `resume` and `model` it got.
    struct Fake {
        id: &'static str,
        texts: Vec<&'static str>,
        result: Result<(), ProviderError>,
        requests: Mutex<Vec<(Option<String>, Option<String>)>>,
    }

    impl Fake {
        fn new(
            id: &'static str,
            texts: &[&'static str],
            result: Result<(), ProviderError>,
        ) -> Self {
            Self {
                id,
                texts: texts.to_vec(),
                result,
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<(Option<String>, Option<String>)> {
            self.requests.lock().expect("lock").clone()
        }
    }

    impl Provider for Fake {
        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &'static str {
            self.id
        }

        fn check(&self) -> Result<Ready, ProviderError> {
            Ok(Ready {
                version: "1".into(),
                auth_method: "test".into(),
                path: None,
            })
        }

        fn run(
            &self,
            request: &Request,
            _cancel: &Cancel,
            sink: &mut dyn FnMut(Event),
        ) -> Result<Outcome, ProviderError> {
            self.requests
                .lock()
                .expect("lock")
                .push((request.resume.clone(), request.model.clone()));
            for text in &self.texts {
                sink(match text.strip_prefix("tool:") {
                    Some(name) => Event::Tool {
                        name: name.to_owned(),
                    },
                    None => Event::Text((*text).to_owned()),
                });
            }
            self.result.clone().map(|()| Outcome {
                provider: self.id,
                text: self.texts.concat(),
                session_id: None,
            })
        }
    }

    fn request() -> Request {
        Request {
            prompt: "Kürzen".into(),
            resume: Some("sitzung-1".into()),
            ..Request::default()
        }
    }

    fn limit() -> ProviderError {
        ProviderError::Limit {
            resets_at: Some(1_794_643_200),
        }
    }

    #[test]
    fn limit_before_text_falls_back_without_resume() {
        let first = Fake::new("claude-code", &[], Err(limit()));
        let second = Fake::new("ollama", &["Hallo", " Welt"], Ok(()));
        let request = Request {
            model: Some("opus".into()),
            ..request()
        };
        let mut events = Vec::new();
        let outcome = run_with_fallback(&[&first, &second], &request, &Cancel::new(), &mut |e| {
            events.push(e);
        })
        .expect("answer");
        assert_eq!(outcome.provider, "ollama");
        assert_eq!(outcome.text, "Hallo Welt");
        assert_eq!(
            events,
            [
                Event::Fallback {
                    from: "claude-code",
                    reason: limit()
                },
                Event::Text("Hallo".into()),
                Event::Text(" Welt".into()),
            ]
        );
        assert_eq!(
            first.requests(),
            [(Some("sitzung-1".to_owned()), Some("opus".to_owned()))]
        );
        assert_eq!(second.requests(), [(None, None)]);
    }

    #[test]
    fn failure_after_text_does_not_fall_back() {
        let first = Fake::new("claude-code", &["Halb"], Err(limit()));
        let second = Fake::new("ollama", &["Ganz"], Ok(()));
        let mut events = Vec::new();
        let err = run_with_fallback(&[&first, &second], &request(), &Cancel::new(), &mut |e| {
            events.push(e);
        })
        .expect_err("must fail");
        assert_eq!(
            err,
            ChainError::Stopped {
                provider: "claude-code",
                error: limit()
            }
        );
        assert_eq!(events, [Event::Text("Halb".into())]);
        assert!(second.requests().is_empty());
    }

    #[test]
    fn failure_after_a_tool_call_does_not_fall_back() {
        let first = Fake::new(
            "claude-code",
            &["tool:mcp__amiscara-writer__propose_edit"],
            Err(limit()),
        );
        let second = Fake::new("ollama", &["Ganz"], Ok(()));
        let err = run_with_fallback(&[&first, &second], &request(), &Cancel::new(), &mut |_| {})
            .expect_err("must fail");
        assert!(matches!(err, ChainError::Stopped { .. }), "{err:?}");
        assert!(second.requests().is_empty());
    }

    #[test]
    fn cancel_ends_the_chain() {
        let first = Fake::new("claude-code", &[], Err(ProviderError::Cancelled));
        let second = Fake::new("ollama", &["Ganz"], Ok(()));
        let err = run_with_fallback(&[&first, &second], &request(), &Cancel::new(), &mut |_| {})
            .expect_err("must fail");
        assert_eq!(
            err,
            ChainError::Stopped {
                provider: "claude-code",
                error: ProviderError::Cancelled
            }
        );
        assert!(second.requests().is_empty());
    }

    #[test]
    fn all_failed_and_empty_list() {
        let first = Fake::new("claude-code", &[], Err(ProviderError::NotLoggedIn));
        let second = Fake::new("ollama", &[], Err(ProviderError::NotFound(None)));
        let mut events = Vec::new();
        let err = run_with_fallback(&[&first, &second], &request(), &Cancel::new(), &mut |e| {
            events.push(e);
        })
        .expect_err("must fail");
        assert_eq!(
            err,
            ChainError::AllFailed(vec![
                ("claude-code", ProviderError::NotLoggedIn),
                ("ollama", ProviderError::NotFound(None)),
            ])
        );
        // A fallback only where a next provider follows.
        assert_eq!(events.len(), 1);
        assert!(err.to_string().contains("nicht gefunden"), "{err}");

        assert_eq!(
            run_with_fallback(&[], &request(), &Cancel::new(), &mut |_| {}),
            Err(ChainError::NoProvider)
        );
    }
}
