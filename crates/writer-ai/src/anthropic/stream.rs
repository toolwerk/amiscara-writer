//! The events of a streamed answer of the Messages API (Server-Sent
//! Events), turned into [`Event`]s.

use serde_json::Value;

use crate::{Event, ProviderError};

/// Shown when the API declines to answer (`stop_reason` `refusal`).
pub const REFUSED: &str = "Die Anthropic-API lehnt die Anfrage ab.";

/// Reads a stream line by line.
#[derive(Debug, Default)]
pub struct Stream {
    /// `data:` lines of the event being read.
    data: Vec<String>,
    text: String,
    stop_reason: Option<String>,
    end: Option<Result<(), ProviderError>>,
}

impl Stream {
    /// One line of the stream, with or without its line break.
    pub fn line(&mut self, line: &str, sink: &mut dyn FnMut(Event)) {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            let data = self.data.join("\n");
            self.data.clear();
            if !data.is_empty() {
                self.event(&data, sink);
            }
        } else if let Some(data) = line.strip_prefix("data:") {
            self.data
                .push(data.strip_prefix(' ').unwrap_or(data).to_owned());
        }
        // `event:` and comments: the type is in the data.
    }

    /// Whether the stream reached its end, with an answer or an error.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.end.is_some()
    }

    /// The answer after `message_stop`, the error after a refusal or an
    /// `error` event, `None` if the stream ended without either. An event
    /// still waiting for its blank line is read first.
    pub fn finish(mut self, sink: &mut dyn FnMut(Event)) -> Option<Result<String, ProviderError>> {
        if self.end.is_none() {
            self.line("", sink);
        }
        let text = self.text;
        self.end.map(|end| end.map(|()| text))
    }

    fn event(&mut self, data: &str, sink: &mut dyn FnMut(Event)) {
        if self.end.is_some() {
            return;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return;
        };
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => {
                let message = &event["message"];
                sink(Event::Started {
                    session_id: message["id"].as_str().unwrap_or_default().to_owned(),
                    model: message["model"].as_str().unwrap_or_default().to_owned(),
                    api_key: true,
                });
            }
            // Only text: thinking blocks (empty on Opus 5.5) stay out.
            "content_block_delta" => {
                let delta = &event["delta"];
                if delta["type"].as_str() == Some("text_delta")
                    && let Some(text) = delta["text"].as_str()
                    && !text.is_empty()
                {
                    self.text.push_str(text);
                    sink(Event::Text(text.to_owned()));
                }
            }
            "message_delta" => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(reason.to_owned());
                }
            }
            // `max_tokens` keeps the text so far as the answer.
            "message_stop" => {
                self.end = Some(if self.stop_reason.as_deref() == Some("refusal") {
                    Err(ProviderError::Failed(REFUSED.to_owned()))
                } else {
                    Ok(())
                });
            }
            "error" => self.end = Some(Err(error_of(&event["error"], sink))),
            _ => {}
        }
    }
}

/// The error of an `error` object with `type` and `message`; a limit is
/// announced as [`Event::LimitReached`] first.
fn error_of(error: &Value, sink: &mut dyn FnMut(Event)) -> ProviderError {
    let kind = error["type"].as_str().unwrap_or_default();
    if kind == "rate_limit_error" {
        sink(Event::LimitReached { resets_at: None });
        return ProviderError::Limit { resets_at: None };
    }
    let message = error["message"]
        .as_str()
        .filter(|m| !m.is_empty())
        .unwrap_or(kind);
    ProviderError::Failed(if message.is_empty() {
        "Die Antwort ist fehlgeschlagen.".to_owned()
    } else {
        message.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::{REFUSED, Stream};
    use crate::{Event, ProviderError};

    fn read(lines: &[&str]) -> (Vec<Event>, Option<Result<String, ProviderError>>) {
        let mut events = Vec::new();
        let mut stream = Stream::default();
        for line in lines {
            stream.line(line, &mut |e| events.push(e));
        }
        let end = stream.finish(&mut |e| events.push(e));
        (events, end)
    }

    #[test]
    fn text_arrives_in_pieces_thinking_and_ping_stay_out() {
        let (events, end) = read(&[
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_1","model":"claude-opus-5-5"}}"#,
            "",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            "",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}"#,
            "",
            r#"data: {"type":"ping"}"#,
            "",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"O"}}"#,
            "\r\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"K"}}"#,
            "",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
            "",
            r#"data: {"type":"message_stop"}"#,
        ]);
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
        assert_eq!(end, Some(Ok("OK".into())));
    }

    #[test]
    fn refusal_fails_max_tokens_keeps_the_text() {
        let (_, end) = read(&[
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}"#,
            "",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"refusal"}}"#,
            "",
            r#"data: {"type":"message_stop"}"#,
            "",
        ]);
        assert_eq!(end, Some(Err(ProviderError::Failed(REFUSED.into()))));

        let (_, end) = read(&[
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"lang"}}"#,
            "",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
            "",
            r#"data: {"type":"message_stop"}"#,
            "",
        ]);
        assert_eq!(end, Some(Ok("lang".into())));
    }

    #[test]
    fn errors_limits_and_missing_end() {
        let (events, end) = read(&[
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"Hal"}}"#,
            "",
            r#"data: {"type":"error","error":{"type":"rate_limit_error","message":"Zu viel"}}"#,
            "",
        ]);
        assert_eq!(
            events.last(),
            Some(&Event::LimitReached { resets_at: None })
        );
        assert_eq!(end, Some(Err(ProviderError::Limit { resets_at: None })));

        let (_, end) = read(&[
            r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Überlastet"}}"#,
        ]);
        assert_eq!(end, Some(Err(ProviderError::Failed("Überlastet".into()))));

        let (_, end) = read(&[
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}"#,
            "",
        ]);
        assert_eq!(end, None);
    }
}
