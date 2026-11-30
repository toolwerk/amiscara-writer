//! Files with instructions for agents (`CLAUDE.md`, `AGENTS.md`, `SKILL.md`):
//! estimated tokens per file and section, `@` imports, repeated rules and the
//! front matter of skills.
//!
//! Everything here works on one text. Reading imported files is up to the core.

use comrak::nodes::{AstNode, NodeValue, Sourcepos};
use comrak::{Arena, parse_document};
use yaml_rust2::{Yaml, YamlLoader};

use crate::parse::{options, parse, plain_text};
use crate::position::{LineIndex, Pos};

/// Kind of agent file, known from the exact file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    /// `CLAUDE.md`
    Claude,
    /// `CLAUDE.local.md`
    ClaudeLocal,
    /// `AGENTS.md`
    Agents,
    /// `SKILL.md`, checked for `name` and `description` in the front matter.
    Skill,
}

/// The kind of an agent file from its name (without folder), `None` for any
/// other file. Names are compared exactly.
#[must_use]
pub fn kind_of(file_name: &str) -> Option<AgentKind> {
    match file_name {
        "CLAUDE.md" => Some(AgentKind::Claude),
        "CLAUDE.local.md" => Some(AgentKind::ClaudeLocal),
        "AGENTS.md" => Some(AgentKind::Agents),
        "SKILL.md" => Some(AgentKind::Skill),
        _ => None,
    }
}

/// Rough number of tokens: about four bytes of UTF-8 per token. Shown with
/// "ca." because every model counts a little differently.
#[must_use]
pub fn estimate_tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}

/// Estimated tokens of the section below a heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The heading.
    pub heading: Pos,
    pub tokens: usize,
}

/// An `@` import as written, for example `@docs/stil.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// Path after the `@`.
    pub target: String,
    /// From the `@` to the end of the path.
    pub pos: Pos,
}

/// A rule: a paragraph long enough to be compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Text in lower case with single spaces, without `.:;!` at the end.
    pub key: String,
    pub pos: Pos,
    /// Line of the paragraph, from 1.
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Info,
}

/// A hint at a place in the text, in German.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub pos: Pos,
    pub message: String,
    pub severity: Severity,
}

/// What [`analyze`] finds in one text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Analysis {
    pub tokens: usize,
    /// One per heading, in document order.
    pub sections: Vec<Section>,
    pub imports: Vec<Import>,
    /// All rules in document order, repeated ones included.
    pub rules: Vec<Rule>,
    /// Repeated rules and, for skills, invalid front matter.
    pub hints: Vec<Hint>,
}

/// Rules shorter than this (in characters) are not compared.
const MIN_RULE: usize = 12;
const MAX_NAME: usize = 64;
const MAX_DESCRIPTION: usize = 1024;

/// Reads an agent file. `folder` is the name of the folder the file lies in;
/// for a skill the `name` must match it. Never fails.
#[must_use]
pub fn analyze(text: &str, kind: AgentKind, folder: Option<&str>) -> Analysis {
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let index = LineIndex::new(body, has_bom);
    let model = parse(text);
    let base = index.byte_base();

    let sections = model
        .headings
        .iter()
        .map(|h| Section {
            heading: h.pos,
            tokens: estimate_tokens(
                text.get(h.section.bytes.start..h.section.bytes.end)
                    .unwrap_or(""),
            ),
        })
        .collect();

    let arena = Arena::new();
    let root = parse_document(&arena, body, &options());
    let mut skipped: Vec<(usize, usize)> = Vec::new();
    let mut rules = Vec::new();
    for node in root.descendants() {
        let ast = node.data();
        match &ast.value {
            NodeValue::Code(_)
            | NodeValue::CodeBlock(_)
            | NodeValue::HtmlBlock(_)
            | NodeValue::HtmlInline(_)
            | NodeValue::FrontMatter(_) => {
                let pos = node_pos(&index, ast.sourcepos);
                skipped.push((pos.bytes.start - base, pos.bytes.end - base));
            }
            NodeValue::Paragraph => {
                if let Some(rule) = rule(&index, node) {
                    rules.push(rule);
                }
            }
            _ => {}
        }
    }

    let mut hints = Vec::new();
    for (i, rule) in rules.iter().enumerate() {
        if let Some(first) = rules[..i].iter().find(|r| r.key == rule.key) {
            hints.push(Hint {
                pos: rule.pos,
                message: format!("Gleiche Regel wie in Zeile {}", first.line),
                severity: Severity::Warning,
            });
        }
    }
    if kind == AgentKind::Skill {
        check_skill(&index, &model, folder, &mut hints);
    }
    hints.sort_by_key(|h| h.pos.bytes.start);

    Analysis {
        tokens: estimate_tokens(text),
        sections,
        imports: imports(&index, &skipped),
        rules,
        hints,
    }
}

fn node_pos(index: &LineIndex<'_>, sp: Sourcepos) -> Pos {
    index.pos_of(
        (sp.start.line, sp.start.column),
        (sp.end.line, sp.end.column),
    )
}

/// The rule of a paragraph, `None` if it is too short.
fn rule<'a>(index: &LineIndex<'_>, node: &'a AstNode<'a>) -> Option<Rule> {
    let text = plain_text(node).to_lowercase();
    let key = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['.', ':', ';', '!'])
        .to_owned();
    if key.chars().count() < MIN_RULE {
        return None;
    }
    let sp = node.data().sourcepos;
    Some(Rule {
        key,
        pos: node_pos(index, sp),
        line: sp.start.line,
    })
}

/// `@path` at the start of a line or after a blank, outside of code, HTML and
/// front matter. The path runs to the next blank; `.,;:)` at its end belong to
/// the sentence. Only paths with `/` or `.` or starting with `~/` count, so a
/// mention like `@name` is no import.
fn imports(index: &LineIndex<'_>, skipped: &[(usize, usize)]) -> Vec<Import> {
    let body = index.body();
    let mut found = Vec::new();
    let mut previous: Option<char> = None;
    for (at, c) in body.char_indices() {
        let starts = c == '@' && previous.is_none_or(char::is_whitespace);
        previous = Some(c);
        if !starts || skipped.iter().any(|&(s, e)| s <= at && at < e) {
            continue;
        }
        let rest = &body[at + 1..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let target = rest[..end].trim_end_matches(['.', ',', ';', ':', ')']);
        if target.is_empty() || !(target.contains(['/', '.']) || target.starts_with("~/")) {
            continue;
        }
        found.push(Import {
            target: target.to_owned(),
            pos: index.pos(at, at + 1 + target.len()),
        });
    }
    found
}

/// `name` and `description` in the front matter of a skill.
fn check_skill(
    index: &LineIndex<'_>,
    model: &crate::model::Model,
    folder: Option<&str>,
    hints: &mut Vec<Hint>,
) {
    let mut warn = |pos: Pos, message: String| {
        hints.push(Hint {
            pos,
            message,
            severity: Severity::Warning,
        });
    };
    let Some(front) = &model.front_matter else {
        let body = index.body();
        let first = body.find(['\n', '\r']).unwrap_or(body.len());
        warn(
            index.pos(0, first),
            "Front Matter mit name und description fehlt".to_owned(),
        );
        return;
    };
    let pos = front.pos;
    let parsed = YamlLoader::load_from_str(&front.text);
    let Some(Yaml::Hash(map)) = parsed.ok().and_then(|docs| docs.into_iter().next()) else {
        warn(pos, "Front Matter ist kein YAML-Mapping".to_owned());
        return;
    };
    let field = |key: &str| map.get(&Yaml::String(key.to_owned()));

    match field("name").map(Yaml::as_str) {
        None => warn(pos, "name fehlt im Front Matter".to_owned()),
        Some(None) => warn(pos, "name muss Text sein".to_owned()),
        Some(Some(name)) => {
            if name.chars().count() > MAX_NAME {
                warn(pos, format!("name ist länger als {MAX_NAME} Zeichen"));
            }
            if !valid_name(name) {
                warn(
                    pos,
                    "name erlaubt nur Kleinbuchstaben, Ziffern und einzelne Bindestriche"
                        .to_owned(),
                );
            }
            if let Some(folder) = folder
                && name != folder
            {
                warn(pos, format!("name passt nicht zum Ordner „{folder}“"));
            }
        }
    }
    match field("description").map(Yaml::as_str) {
        None => warn(pos, "description fehlt im Front Matter".to_owned()),
        Some(None) => warn(pos, "description muss Text sein".to_owned()),
        Some(Some(d)) if d.trim().is_empty() => warn(pos, "description ist leer".to_owned()),
        Some(Some(d)) if d.chars().count() > MAX_DESCRIPTION => {
            warn(
                pos,
                format!("description ist länger als {MAX_DESCRIPTION} Zeichen"),
            );
        }
        Some(Some(_)) => {}
    }
}

/// `^[a-z0-9]+(-[a-z0-9]+)*$`
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::{AgentKind, Severity, analyze, estimate_tokens, kind_of};

    fn messages(text: &str, kind: AgentKind, folder: Option<&str>) -> Vec<String> {
        analyze(text, kind, folder)
            .hints
            .into_iter()
            .map(|h| h.message)
            .collect()
    }

    #[test]
    fn knows_agent_files_by_exact_name() {
        assert_eq!(kind_of("CLAUDE.md"), Some(AgentKind::Claude));
        assert_eq!(kind_of("CLAUDE.local.md"), Some(AgentKind::ClaudeLocal));
        assert_eq!(kind_of("AGENTS.md"), Some(AgentKind::Agents));
        assert_eq!(kind_of("SKILL.md"), Some(AgentKind::Skill));
        assert_eq!(kind_of("README.md"), None);
        assert_eq!(kind_of("claude.md"), None);
        assert_eq!(kind_of("CLAUDE.md.bak"), None);
    }

    #[test]
    fn estimates_four_bytes_per_token() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        // Bytes, not characters: ä has two.
        assert_eq!(estimate_tokens("ää"), 1);
        assert_eq!(estimate_tokens("äää"), 2);
    }

    #[test]
    fn counts_tokens_per_section() {
        let text = "# A\n\nabcdefgh\n\n## B\n\nxy\n\n# C\n";
        let a = analyze(text, AgentKind::Claude, None);
        assert_eq!(a.tokens, estimate_tokens(text));
        assert_eq!(a.sections.len(), 3);
        // A runs up to C, B is part of it.
        assert_eq!(
            a.sections[0].tokens,
            estimate_tokens("# A\n\nabcdefgh\n\n## B\n\nxy\n\n")
        );
        assert_eq!(a.sections[1].tokens, estimate_tokens("## B\n\nxy\n\n"));
        assert_eq!(a.sections[2].tokens, estimate_tokens("# C\n"));
        assert_eq!(a.sections[1].heading.editor.start, 15);
    }

    #[test]
    fn finds_imports_outside_of_code() {
        let text = "Siehe @AGENTS.md und @docs/stil.md.\n@~/.claude/RTK.md\nMail an a@b.de, @name, `x @code.md`\n\n```\n@block.md\n```\n<!-- @html.md -->\n(@klammer.md)\n";
        let a = analyze(text, AgentKind::Claude, None);
        let targets: Vec<&str> = a.imports.iter().map(|i| i.target.as_str()).collect();
        assert_eq!(targets, ["AGENTS.md", "docs/stil.md", "~/.claude/RTK.md"]);
        let first = &a.imports[0];
        assert_eq!(
            &text[first.pos.bytes.start..first.pos.bytes.end],
            "@AGENTS.md"
        );
        assert_eq!(first.pos.editor.start, 6);
    }

    #[test]
    fn imports_skip_front_matter_and_count_utf16() {
        let text = "---\nx: @meta.md\n---\nÄ😀 @a/b.md)\n";
        let a = analyze(text, AgentKind::Claude, None);
        assert_eq!(a.imports.len(), 1);
        assert_eq!(a.imports[0].target, "a/b.md");
        // ---\n x: @meta.md\n ---\n = 20, Ä = 1, 😀 = 2, blank = 1.
        assert_eq!(a.imports[0].pos.editor.start, 24);
        assert_eq!(a.imports[0].pos.editor.end, 31);
    }

    #[test]
    fn repeated_rules_point_at_the_first() {
        let text = "# Regeln\n\n- Commits auf Englisch schreiben.\n- kurz\n- kurz\n\nCommits  auf englisch\nschreiben!\n";
        let a = analyze(text, AgentKind::Claude, None);
        assert_eq!(a.hints.len(), 1);
        assert_eq!(a.hints[0].message, "Gleiche Regel wie in Zeile 3");
        assert_eq!(a.hints[0].severity, Severity::Warning);
        assert_eq!(
            &text[a.hints[0].pos.bytes.start..a.hints[0].pos.bytes.start + 7],
            "Commits"
        );
        // Short paragraphs are no rules; headings neither.
        assert!(a.rules.iter().all(|r| r.key != "kurz"));
        assert_eq!(a.rules.len(), 2);
        assert_eq!(a.rules[0].key, "commits auf englisch schreiben");
        assert_eq!(a.rules[1].line, 7);
    }

    #[test]
    fn rules_in_code_do_not_count() {
        let text = "```\nCommits auf Englisch schreiben\nCommits auf Englisch schreiben\n```\n";
        assert!(analyze(text, AgentKind::Claude, None).hints.is_empty());
    }

    #[test]
    fn valid_skill_has_no_hints() {
        let text = "---\nname: pdf-tools\ndescription: Liest PDF-Dateien.\n---\n# PDF\n";
        assert!(messages(text, AgentKind::Skill, Some("pdf-tools")).is_empty());
        // Front matter of other files is not checked.
        assert!(messages("# Ohne\n", AgentKind::Claude, None).is_empty());
    }

    #[test]
    fn skill_without_front_matter() {
        let a = analyze("# PDF\nText\n", AgentKind::Skill, None);
        assert_eq!(a.hints.len(), 1);
        assert_eq!(
            a.hints[0].message,
            "Front Matter mit name und description fehlt"
        );
        assert_eq!(a.hints[0].pos.editor.start, 0);
        assert_eq!(a.hints[0].pos.editor.end, 5);
        assert_eq!(
            messages("---\n- a\n- b\n---\n", AgentKind::Skill, None),
            ["Front Matter ist kein YAML-Mapping"]
        );
        assert_eq!(
            messages("---\nname: [\n---\n", AgentKind::Skill, None),
            ["Front Matter ist kein YAML-Mapping"]
        );
    }

    #[test]
    fn skill_fields_are_checked() {
        assert_eq!(
            messages("---\ntitle: x\n---\n", AgentKind::Skill, None),
            [
                "name fehlt im Front Matter",
                "description fehlt im Front Matter"
            ]
        );
        assert_eq!(
            messages(
                "---\nname: PDF_Tools\ndescription: \"  \"\n---\n",
                AgentKind::Skill,
                None
            ),
            [
                "name erlaubt nur Kleinbuchstaben, Ziffern und einzelne Bindestriche",
                "description ist leer"
            ]
        );
        assert_eq!(
            messages(
                "---\nname: a--b\ndescription: x\n---\n",
                AgentKind::Skill,
                None
            ),
            ["name erlaubt nur Kleinbuchstaben, Ziffern und einzelne Bindestriche"]
        );
        let long = format!(
            "---\nname: {}\ndescription: {}\n---\n",
            "a".repeat(65),
            "d".repeat(1025)
        );
        assert_eq!(
            messages(&long, AgentKind::Skill, None),
            [
                "name ist länger als 64 Zeichen",
                "description ist länger als 1024 Zeichen"
            ]
        );
        assert_eq!(
            messages(
                "---\nname: pdf\ndescription: x\n---\n",
                AgentKind::Skill,
                Some("pdf-tools")
            ),
            ["name passt nicht zum Ordner „pdf-tools“"]
        );
        let a = analyze(
            "---\nname: 1\ndescription: x\n---\n",
            AgentKind::Skill,
            None,
        );
        assert_eq!(a.hints[0].message, "name muss Text sein");
        assert_eq!(a.hints[0].pos.editor.start, 0);
        assert_eq!(a.hints[0].pos.editor.end, 30);
    }
}
