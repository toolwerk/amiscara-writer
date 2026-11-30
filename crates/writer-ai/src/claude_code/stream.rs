//! Reads the lines of `--output-format stream-json` (Claude Code 2.1.322,
//! `docs/spikes/claude-code.md`). Lines that are no JSON and unknown types
//! are skipped, so additions in newer versions do no harm.

use serde_json::Value;

use crate::{Event, ProviderError};

/// State of one run while its lines come in.
#[derive(Debug, Default)]
pub(super) struct Stream {
    /// Text of all `text_delta`s so far.
    text: String,
    session_id: Option<String>,
    /// A `rate_limit_event` or a 429 said the limit is reached.
    limit_reached: bool,
    /// `resetsAt` of the last `rate_limit_event`, Unix seconds.
    resets_at: Option<u64>,
    /// `resetsAt` of the windows reported as reached, the latest of them;
    /// a later event about another window does not change it.
    rejected_resets_at: Option<u64>,
    /// The `result` line, once it came.
    result: Option<Result<String, ProviderError>>,
}

impl Stream {
    /// Reads one line and hands its events to `sink`.
    pub(super) fn line(&mut self, line: &str, sink: &mut dyn FnMut(Event)) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        match message["type"].as_str() {
            Some("system") if message["subtype"] == "init" => {
                let session_id = text(&message["session_id"]);
                self.session_id = Some(session_id.clone());
                sink(Event::Started {
                    session_id,
                    model: text(&message["model"]),
                    api_key: message["apiKeySource"]
                        .as_str()
                        .is_some_and(|source| source != "none"),
                });
            }
            Some("stream_event") => {
                let delta = &message["event"]["delta"];
                if delta["type"] == "text_delta" {
                    let piece = text(&delta["text"]);
                    if !piece.is_empty() {
                        self.text.push_str(&piece);
                        sink(Event::Text(piece));
                    }
                }
            }
            Some("assistant") => {
                let blocks = message["message"]["content"].as_array();
                for block in blocks.into_iter().flatten() {
                    if block["type"] == "tool_use" {
                        sink(Event::Tool {
                            name: text(&block["name"]),
                        });
                    }
                }
            }
            Some("rate_limit_event") => {
                let info = match &message["rate_limit_info"] {
                    Value::Object(_) => &message["rate_limit_info"],
                    _ => &message,
                };
                let resets_at = info["resetsAt"].as_u64();
                // Only the latest window counts, an older one may be longer.
                self.resets_at = resets_at;
                // Only `allowed` is free: any other status counts as reached.
                match info["status"].as_str() {
                    None | Some("allowed") => {}
                    Some("allowed_warning") => sink(Event::LimitWarning { resets_at }),
                    Some(_) => {
                        self.limit_reached = true;
                        self.rejected_resets_at = self.rejected_resets_at.max(resets_at);
                        sink(Event::LimitReached { resets_at });
                    }
                }
            }
            Some("result") => {
                if self.session_id.is_none() {
                    self.session_id = message["session_id"].as_str().map(str::to_owned);
                }
                let result = text(&message["result"]);
                if message["is_error"] == true && message["api_error_status"] == 429 {
                    self.limit_reached = true;
                }
                self.result = Some(if message["is_error"] == true {
                    Err(self.error(&message, result))
                } else if result.is_empty() {
                    Ok(self.text.clone())
                } else {
                    Ok(result)
                });
            }
            _ => {}
        }
    }

    fn error(&self, message: &Value, result: String) -> ProviderError {
        if message["api_error_status"] == 429 || self.limit_reached {
            ProviderError::Limit {
                resets_at: self.limit_resets_at(),
            }
        } else if result.starts_with("Not logged in") {
            ProviderError::NotLoggedIn
        } else if result.is_empty() {
            ProviderError::Failed(match message["subtype"].as_str() {
                Some(subtype) => format!("Fehler ohne Text ({subtype})"),
                None => "Fehler ohne Text".to_owned(),
            })
        } else {
            ProviderError::Failed(result)
        }
    }

    pub(super) fn has_result(&self) -> bool {
        self.result.is_some()
    }

    /// `resetsAt` of a reached limit (a `rate_limit_event` or a 429 with
    /// the `resetsAt` of the latest event), to block further runs until then.
    pub(super) fn blocked_until(&self) -> Option<u64> {
        if self.limit_reached {
            self.limit_resets_at()
        } else {
            None
        }
    }

    /// End of the reached window, else of the latest one (for a 429).
    fn limit_resets_at(&self) -> Option<u64> {
        self.rejected_resets_at.or(self.resets_at)
    }

    pub(super) fn session_id(&self) -> Option<String> {
        self.session_id.clone()
    }

    /// The result, `None` if the stream ended without one.
    pub(super) fn finish(self) -> Option<Result<String, ProviderError>> {
        self.result
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::Stream;
    use crate::{Event, ProviderError};

    fn read(lines: &[&str]) -> (Stream, Vec<Event>) {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for line in lines {
            stream.line(line, &mut |e| events.push(e));
        }
        (stream, events)
    }

    const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"s-1","model":"claude-sonnet-5-5","apiKeySource":"none","tools":[]}"#;

    #[test]
    fn text_tools_and_result() {
        let (stream, events) = read(&[
            "keine Zeile in JSON",
            INIT,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hal"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"x"},{"type":"tool_use","name":"mcp__amiscara-writer__read_document"}]}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1794643200}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"lo"}}}"#,
            r#"{"type":"etwas_neues"}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Hallo","session_id":"s-1"}"#,
        ]);
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "s-1".into(),
                    model: "claude-sonnet-5-5".into(),
                    api_key: false
                },
                Event::Text("Hal".into()),
                Event::Tool {
                    name: "mcp__amiscara-writer__read_document".into()
                },
                Event::Text("lo".into()),
            ]
        );
        assert_eq!(stream.blocked_until(), None);
        assert_eq!(stream.session_id().as_deref(), Some("s-1"));
        assert_eq!(stream.finish(), Some(Ok("Hallo".into())));
    }

    #[test]
    fn empty_result_takes_the_collected_text_and_api_key_is_seen() {
        let (stream, events) = read(&[
            r#"{"type":"system","subtype":"init","session_id":"s","model":"m","apiKeySource":"ANTHROPIC_API_KEY"}"#,
            r#"{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"Nur Strom"}}}"#,
            r#"{"type":"result","is_error":false,"result":""}"#,
        ]);
        assert!(matches!(events[0], Event::Started { api_key: true, .. }));
        assert_eq!(stream.finish(), Some(Ok("Nur Strom".into())));
    }

    #[test]
    fn errors_of_the_result() {
        let (stream, events) = read(&[
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":100}}"#,
            r#"{"type":"result","is_error":true,"api_error_status":429,"result":"Limit"}"#,
        ]);
        assert_eq!(
            events,
            [Event::LimitWarning {
                resets_at: Some(100)
            }]
        );
        assert_eq!(stream.blocked_until(), Some(100));
        assert_eq!(
            stream.finish(),
            Some(Err(ProviderError::Limit {
                resets_at: Some(100)
            }))
        );

        let (stream, events) = read(&[
            r#"{"type":"rate_limit_event","status":"rejected","resetsAt":200}"#,
            r#"{"type":"result","is_error":true,"api_error_status":null,"result":"irgendwas"}"#,
        ]);
        assert_eq!(
            events,
            [Event::LimitReached {
                resets_at: Some(200)
            }]
        );
        assert_eq!(stream.blocked_until(), Some(200));
        assert_eq!(
            stream.finish(),
            Some(Err(ProviderError::Limit {
                resets_at: Some(200)
            }))
        );

        // A later event about another window keeps the reached one.
        let (stream, _) = read(&[
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":300}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"seven_day","resetsAt":900}}"#,
            r#"{"type":"result","is_error":true,"api_error_status":429,"result":"Limit"}"#,
        ]);
        assert_eq!(stream.blocked_until(), Some(300));
        assert_eq!(
            stream.finish(),
            Some(Err(ProviderError::Limit {
                resets_at: Some(300)
            }))
        );

        let (stream, _) = read(&[
            r#"{"type":"result","is_error":true,"result":"Not logged in · Please run /login"}"#,
        ]);
        assert_eq!(stream.finish(), Some(Err(ProviderError::NotLoggedIn)));

        let (stream, _) = read(&[
            r#"{"type":"result","is_error":true,"api_error_status":401,"result":"Invalid API key · Fix external API key"}"#,
        ]);
        assert_eq!(
            stream.finish(),
            Some(Err(ProviderError::Failed(
                "Invalid API key · Fix external API key".into()
            )))
        );

        let (stream, _) =
            read(&[r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#]);
        assert_eq!(
            stream.finish(),
            Some(Err(ProviderError::Failed(
                "Fehler ohne Text (error_max_turns)".into()
            )))
        );

        let (stream, _) = read(&[INIT]);
        assert_eq!(stream.finish(), None);
    }
}
