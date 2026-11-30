//! The events of a streamed answer of the Responses API (Server-Sent
//! Events), turned into [`Event`]s.

use serde_json::Value;

use crate::{Event, ProviderError};

/// Error codes that mean the limit of the plan is reached or cannot be
/// checked right now; both stop the run without a time of reset.
pub const LIMIT_CODES: [&str; 2] = [
    "subscription_sharing_usage_limit_exceeded",
    "subscription_sharing_usage_unavailable",
];

/// Reads a stream line by line.
#[derive(Debug)]
pub struct Stream {
    /// `data:` lines of the event being read.
    data: Vec<String>,
    text: String,
    end: Option<Result<(), ProviderError>>,
    /// Goes into [`Event::Started`]: billed through an API key.
    api_key: bool,
    /// Further error codes that mean a limit, besides [`LIMIT_CODES`].
    limits: &'static [&'static str],
}

impl Stream {
    /// `api_key`: the run is billed through an API key, not a plan.
    #[must_use]
    pub fn new(api_key: bool) -> Self {
        Self {
            data: Vec::new(),
            text: String::new(),
            end: None,
            api_key,
            limits: &[],
        }
    }

    /// The same stream, `codes` meaning a limit too.
    #[must_use]
    pub fn with_limits(mut self, codes: &'static [&'static str]) -> Self {
        self.limits = codes;
        self
    }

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
        // `event:`, `id:`, `retry:` and comments: the type is in the data.
    }

    /// Whether the stream reached its end, with an answer or an error.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.end.is_some()
    }

    /// The answer after `response.completed`, the error after a failure,
    /// `None` if the stream ended without either. An event still waiting
    /// for its blank line is read first.
    pub fn finish(mut self, sink: &mut dyn FnMut(Event)) -> Option<Result<String, ProviderError>> {
        if self.end.is_none() {
            self.line("", sink);
        }
        let text = self.text;
        self.end.map(|end| end.map(|()| text))
    }

    fn event(&mut self, data: &str, sink: &mut dyn FnMut(Event)) {
        if self.end.is_some() || data == "[DONE]" {
            return;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return;
        };
        let response = &event["response"];
        match event["type"].as_str().unwrap_or_default() {
            "response.created" => {
                sink(Event::Started {
                    session_id: response["id"].as_str().unwrap_or_default().to_owned(),
                    model: response["model"].as_str().unwrap_or_default().to_owned(),
                    api_key: self.api_key,
                });
            }
            "response.output_text.delta" => {
                if let Some(delta) = event["delta"].as_str()
                    && !delta.is_empty()
                {
                    self.text.push_str(delta);
                    sink(Event::Text(delta.to_owned()));
                }
            }
            "response.completed" => self.end = Some(Ok(())),
            "response.failed" => {
                self.end = Some(Err(error_of(&response["error"], self.limits, sink)));
            }
            "response.incomplete" => {
                let reason = response["incomplete_details"]["reason"]
                    .as_str()
                    .unwrap_or("ohne Grund");
                self.end = Some(Err(ProviderError::Failed(format!(
                    "Die Antwort ist unvollständig ({reason})."
                ))));
            }
            "error" => self.end = Some(Err(error_of(&event, self.limits, sink))),
            _ => {}
        }
    }
}

/// The error of an `error` object with `code` and `message`; a limit is
/// announced as [`Event::LimitReached`] first.
fn error_of(error: &Value, limits: &[&str], sink: &mut dyn FnMut(Event)) -> ProviderError {
    let code = error["code"].as_str().unwrap_or_default();
    if LIMIT_CODES.contains(&code) || limits.contains(&code) {
        sink(Event::LimitReached { resets_at: None });
        return ProviderError::Limit { resets_at: None };
    }
    let message = error["message"]
        .as_str()
        .filter(|m| !m.is_empty())
        .unwrap_or(code);
    ProviderError::Failed(if message.is_empty() {
        "Die Antwort ist fehlgeschlagen.".to_owned()
    } else {
        message.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::Stream;
    use crate::{Event, ProviderError};

    fn read(lines: &[&str]) -> (Vec<Event>, Option<Result<String, ProviderError>>) {
        let mut events = Vec::new();
        let mut stream = Stream::new(false);
        for line in lines {
            stream.line(line, &mut |e| events.push(e));
        }
        let end = stream.finish(&mut |e| events.push(e));
        (events, end)
    }

    #[test]
    fn text_arrives_in_pieces_and_completes() {
        let (events, end) = read(&[
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_1","model":"gpt-x"}}"#,
            "",
            r#"data: {"type":"response.output_text.delta","delta":"O"}"#,
            "",
            ": Kommentar",
            r#"data: {"type":"response.output_text.delta","delta":"K"}"#,
            "\r\n",
            r#"data: {"type":"response.completed","response":{"id":"resp_1"}}"#,
        ]);
        assert_eq!(
            events,
            [
                Event::Started {
                    session_id: "resp_1".into(),
                    model: "gpt-x".into(),
                    api_key: false
                },
                Event::Text("O".into()),
                Event::Text("K".into()),
            ]
        );
        assert_eq!(end, Some(Ok("OK".into())));
    }

    #[test]
    fn limit_code_ends_with_a_limit_without_reset() {
        let (events, end) = read(&[
            r#"data: {"type":"response.output_text.delta","delta":"Hal"}"#,
            "",
            r#"data: {"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"x"}}}"#,
            "",
        ]);
        assert_eq!(
            events.last(),
            Some(&Event::LimitReached { resets_at: None })
        );
        assert_eq!(end, Some(Err(ProviderError::Limit { resets_at: None })));
    }

    #[test]
    fn failed_incomplete_and_missing_end() {
        let (_, end) = read(&[
            r#"data: {"type":"response.failed","response":{"error":{"code":"server_error","message":"Kaputt"}}}"#,
            "",
        ]);
        assert_eq!(end, Some(Err(ProviderError::Failed("Kaputt".into()))));

        let (_, end) = read(&[
            r#"data: {"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#,
            "",
        ]);
        assert_eq!(
            end,
            Some(Err(ProviderError::Failed(
                "Die Antwort ist unvollständig (max_output_tokens).".into()
            )))
        );

        let (_, end) = read(&[
            r#"data: {"type":"response.output_text.delta","delta":"x"}"#,
            "",
        ]);
        assert_eq!(end, None);

        let (events, end) = read(&[
            r#"data: {"type":"error","code":"subscription_sharing_usage_unavailable","message":"später"}"#,
        ]);
        assert_eq!(events, [Event::LimitReached { resets_at: None }]);
        assert_eq!(end, Some(Err(ProviderError::Limit { resets_at: None })));
    }
}
