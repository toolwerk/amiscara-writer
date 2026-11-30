//! The prompt of the prompt line (⌘K) and of actions: the task of the human
//! or the action, then the text it applies to (`docs/konzept.md`, section
//! „Drei Wege der KI ins Dokument“). The answer replaces that text as a
//! suggestion.

/// What the provider is told about the form of its answer.
pub const ANSWER_RULE: &str = "Antworte nur mit dem Ersatz für den Text zwischen <text> und </text>, ohne Erklärung und ohne Codeblock darum.";

/// The prompt for `task` over `text`: the task, a blank line, [`ANSWER_RULE`],
/// a blank line, then `text` between `<text>` and `</text>`.
#[must_use]
pub fn compose(task: &str, text: &str) -> String {
    format!(
        "{}\n\n{ANSWER_RULE}\n\n<text>\n{text}\n</text>",
        task.trim()
    )
}

#[cfg(test)]
mod tests {
    use super::{ANSWER_RULE, compose};

    #[test]
    fn task_rule_and_text_in_this_order() {
        assert_eq!(
            compose("  kürzer, auf Englisch\n", "Ein langer Satz.\n"),
            format!("kürzer, auf Englisch\n\n{ANSWER_RULE}\n\n<text>\nEin langer Satz.\n\n</text>")
        );
    }
}
