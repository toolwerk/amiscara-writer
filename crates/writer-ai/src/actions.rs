//! Actions as Markdown files: a file with front matter (name, shortcut,
//! scope, providers, local only) whose text below is the prompt. Six actions
//! come with the app, more live as `.md` files in the `actions` folder of the
//! configuration folder and in `.amiscara/actions/` of the folders of the
//! workspace. The format is described in `docs/aktionen.md`.
//!
//! [`folders`] names the folders to read for a document, [`load`] hands out
//! bundled actions and those of the folders as one list. A file with the same
//! name as an earlier action (file name, case ignored) replaces it, so the
//! deepest folder wins. A broken file does not stop the others: it is left
//! out and reported as an [`ActionProblem`].

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use saphyr::{LoadableYamlNode, Yaml};

/// Folder of the global actions inside the configuration folder.
pub const ACTIONS_DIR: &str = "actions";
/// Folder of the actions inside a folder of the workspace.
pub const FOLDER_ACTIONS_DIR: &str = ".amiscara/actions";
/// Largest action file read, in bytes.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// IDs of the providers an action may name in `providers`.
pub const PROVIDERS: [&str; 5] = ["claude-code", "anthropic", "openai", "ollama", "lm-studio"];

/// The text the answer of an action replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// The selection (the default).
    #[default]
    Selection,
    /// The section around the cursor.
    Section,
    /// The whole document.
    Document,
}

impl Scope {
    /// The word in the front matter.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::Section => "section",
            Self::Document => "document",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        match word {
            "selection" => Some(Self::Selection),
            "section" => Some(Self::Section),
            "document" => Some(Self::Document),
            _ => None,
        }
    }
}

/// Where an action comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Bundled with the app.
    Builtin,
    /// A file in an actions folder.
    File(PathBuf),
}

/// An action to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// File name with `.md`; an own file with the same ID replaces a bundled one.
    pub id: String,
    /// Shown to the user (`name`, else the file name without `.md`).
    pub name: String,
    /// Key combination in CodeMirror notation (`Mod-Shift-k`).
    pub shortcut: Option<String>,
    pub scope: Scope,
    /// Provider IDs in the order to try, empty for the default.
    pub providers: Vec<String>,
    /// Only local models may run it.
    pub local_only: bool,
    /// The text below the front matter.
    pub prompt: String,
    pub source: Source,
}

/// A file that could not be loaded, or a value in it that was ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionProblem {
    pub id: String,
    pub path: Option<PathBuf>,
    /// In German, for the user.
    pub message: String,
}

/// The list of actions and what went wrong while reading.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Actions {
    /// Sorted by name without regard to case, then by ID.
    pub actions: Vec<Action>,
    pub problems: Vec<ActionProblem>,
}

const BUILTIN: [(&str, &str); 6] = [
    ("kuerzen.md", include_str!("../actions/kuerzen.md")),
    (
        "umformulieren.md",
        include_str!("../actions/umformulieren.md"),
    ),
    ("uebersetzen.md", include_str!("../actions/uebersetzen.md")),
    (
        "tabelle-aus-text.md",
        include_str!("../actions/tabelle-aus-text.md"),
    ),
    (
        "stil-pruefen.md",
        include_str!("../actions/stil-pruefen.md"),
    ),
    (
        "front-matter-ausfuellen.md",
        include_str!("../actions/front-matter-ausfuellen.md"),
    ),
];

/// The folder of the global actions.
#[must_use]
pub fn global_folder(config_dir: &Path) -> PathBuf {
    config_dir.join(ACTIONS_DIR)
}

/// The folders to read actions from for `document` in `workspace`, in the
/// order [`load`] takes them: the global folder first, then
/// `.amiscara/actions` of every folder from the outside in.
///
/// With a workspace holding the document these are the folders from the
/// workspace down to the folder of the document; with a document outside
/// the workspace or without a workspace only the folder of the document;
/// without a document only the workspace; without both only the global
/// folder. Paths are resolved first (links, `..`, also of the document
/// itself), a part that does not exist yet is kept as given. Whether the folders exist does not matter.
#[must_use]
pub fn folders(
    config_dir: &Path,
    workspace: Option<&Path>,
    document: Option<&Path>,
) -> Vec<PathBuf> {
    let resolve = writer_core::resolved;
    let workspace = workspace.map(resolve);
    let document_dir = document
        .map(resolve)
        .and_then(|doc| doc.parent().map(Path::to_path_buf))
        .filter(|dir| !dir.as_os_str().is_empty());
    let mut chain: Vec<PathBuf> = Vec::new();
    match (workspace, document_dir) {
        (Some(root), Some(dir)) if dir.starts_with(&root) => {
            let mut current = dir.as_path();
            loop {
                chain.push(current.to_path_buf());
                if current == root {
                    break;
                }
                match current.parent() {
                    Some(parent) => current = parent,
                    None => break,
                }
            }
            chain.reverse();
        }
        (_, Some(dir)) => chain.push(dir),
        (Some(root), None) => chain.push(root),
        (None, None) => {}
    }
    std::iter::once(global_folder(config_dir))
        .chain(chain.into_iter().map(|dir| dir.join(FOLDER_ACTIONS_DIR)))
        .collect()
}

/// The actions that come with the app.
#[must_use]
pub fn builtin() -> Actions {
    let mut out = Actions::default();
    for (id, text) in BUILTIN {
        add(&mut out, id, text, &Source::Builtin);
    }
    sort(&mut out.actions);
    out
}

/// The bundled actions and those in `folders`, in this order: an action with
/// the same ID (case ignored) as an earlier one replaces it. A folder that is
/// missing or unreadable is empty.
#[must_use]
pub fn load(folders: &[PathBuf]) -> Actions {
    let mut out = builtin();
    let mut by_id: HashMap<String, Action> = out
        .actions
        .drain(..)
        .map(|a| (a.id.to_lowercase(), a))
        .collect();
    for folder in folders {
        let mut files: Vec<String> = fs::read_dir(folder)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    // Follows symlinks, so linked files count as files.
                    .filter(|e| fs::metadata(e.path()).is_ok_and(|m| m.is_file()))
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|name| is_action_file(name))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        for id in files {
            let path = folder.join(&id);
            let text = match read(&path) {
                Ok(text) => text,
                Err(message) => {
                    out.problems.push(ActionProblem {
                        id,
                        path: Some(path),
                        message,
                    });
                    continue;
                }
            };
            let mut loaded = Actions::default();
            add(&mut loaded, &id, &text, &Source::File(path));
            out.problems.append(&mut loaded.problems);
            for action in loaded.actions {
                by_id.insert(action.id.to_lowercase(), action);
            }
        }
    }
    out.actions = by_id.into_values().collect();
    sort(&mut out.actions);
    out
}

fn sort(actions: &mut [Action]) {
    actions.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// A plain `*.md` file name (extension in any case), not hidden.
fn is_action_file(name: &str) -> bool {
    !name.starts_with('.')
        && Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

fn read(path: &Path) -> Result<String, String> {
    let metadata =
        fs::metadata(path).map_err(|e| format!("Die Datei lässt sich nicht lesen: {e}"))?;
    if metadata.len() > MAX_BYTES {
        return Err(format!(
            "Die Datei ist größer als {} MB.",
            MAX_BYTES / (1024 * 1024)
        ));
    }
    let bytes = fs::read(path).map_err(|e| format!("Die Datei lässt sich nicht lesen: {e}"))?;
    String::from_utf8(bytes).map_err(|_| "Die Datei ist nicht in UTF-8 kodiert.".to_owned())
}

/// Parses `text` and adds the action and the warnings to `out`.
fn add(out: &mut Actions, id: &str, text: &str, source: &Source) {
    let path = match source {
        Source::Builtin => None,
        Source::File(path) => Some(path.clone()),
    };
    let problem = |message: String| ActionProblem {
        id: id.to_owned(),
        path: path.clone(),
        message,
    };
    match parse(id, text, source.clone()) {
        Ok((action, warnings)) => {
            out.actions.push(action);
            out.problems.extend(warnings.into_iter().map(problem));
        }
        Err(message) => out.problems.push(problem(message)),
    }
}

/// Parses an action file. The warnings are values that were ignored; the
/// error is a reason to leave the file out. Both are in German.
///
/// # Errors
///
/// The front matter has no closing line or is not valid YAML or not a
/// mapping, or the prompt is empty.
pub fn parse(id: &str, text: &str, source: Source) -> Result<(Action, Vec<String>), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let (front, prompt) = split_front_matter(&text)?;
    let prompt = trim_blank_lines(&prompt);
    if prompt.is_empty() {
        return Err("Der Text unter dem Front Matter (der Prompt) ist leer.".to_owned());
    }

    let mut warnings = Vec::new();
    let mut name = None;
    let mut shortcut = None;
    let mut scope = Scope::default();
    let mut providers = Vec::new();
    let mut local_only = false;

    if let Some(front) = front {
        let docs = Yaml::load_from_str(&front)
            .map_err(|e| format!("Das Front Matter ist kein gültiges YAML: {e}"))?;
        match docs.first() {
            None => {}
            Some(doc) if doc.is_null() => {}
            Some(doc) => {
                let Some(map) = doc.as_mapping() else {
                    return Err(
                        "Das Front Matter muss eine Liste von Schlüsseln und Werten sein."
                            .to_owned(),
                    );
                };
                for (key, value) in map {
                    // A key without a value counts as not set.
                    if value.is_null()
                        && matches!(
                            key.as_str(),
                            Some("name" | "shortcut" | "scope" | "providers" | "local_only")
                        )
                    {
                        continue;
                    }
                    match key.as_str() {
                        Some("name") => match value.as_str().map(str::trim) {
                            Some(v) if !v.is_empty() => name = Some(v.to_owned()),
                            Some(_) => {}
                            None => warnings.push("„name“ muss Text sein, der Dateiname gilt.".to_owned()),
                        },
                        Some("shortcut") => match value.as_str().map(str::trim) {
                            Some(v) if is_valid_shortcut(v) => shortcut = Some(v.to_owned()),
                            Some("") => {}
                            _ => warnings.push(
                                "„shortcut“ ist keine gültige Tastenkombination (Schreibweise wie „Mod-Shift-k“), sie fällt weg."
                                    .to_owned(),
                            ),
                        },
                        Some("scope") => match value.as_str().map(str::trim).and_then(Scope::parse) {
                            Some(v) => scope = v,
                            None => warnings.push(
                                "„scope“ muss „selection“, „section“ oder „document“ sein, „selection“ gilt."
                                    .to_owned(),
                            ),
                        },
                        Some("providers") => providers = read_providers(value, &mut warnings),
                        Some("local_only") => match value.as_bool() {
                            Some(v) => local_only = v,
                            None => warnings.push("„local_only“ muss „true“ oder „false“ sein, „false“ gilt.".to_owned()),
                        },
                        Some(other) => warnings.push(format!("Unbekannter Schlüssel „{other}“ im Front Matter.")),
                        None => warnings.push("Ein Schlüssel im Front Matter ist kein Text und fällt weg.".to_owned()),
                    }
                }
            }
        }
    }

    let name = name.unwrap_or_else(|| {
        Path::new(id)
            .file_stem()
            .map_or_else(|| id.to_owned(), |s| s.to_string_lossy().into_owned())
    });
    let action = Action {
        id: id.to_owned(),
        name,
        shortcut,
        scope,
        providers,
        local_only,
        prompt,
        source,
    };
    Ok((action, warnings))
}

/// Without blank lines before and any white space after the text; the
/// indentation of the first text line stays.
fn trim_blank_lines(text: &str) -> String {
    let mut rest = text;
    while let Some((line, tail)) = rest.split_once('\n') {
        if !line.trim().is_empty() {
            break;
        }
        rest = tail;
    }
    rest.trim_end().to_owned()
}

/// Front matter (between a first line `---` and the next `---` or `...`)
/// and the rest. Without a first line `---` everything is the rest.
fn split_front_matter(text: &str) -> Result<(Option<String>, String), String> {
    let mut lines = text.split('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return Ok((None, text.to_owned()));
    }
    let mut front = Vec::new();
    for line in lines.by_ref() {
        if matches!(line.trim_end(), "---" | "...") {
            return Ok((Some(front.join("\n")), lines.collect::<Vec<_>>().join("\n")));
        }
        front.push(line);
    }
    Err("Das Front Matter hat keine schließende Zeile „---“.".to_owned())
}

fn read_providers(value: &Yaml, warnings: &mut Vec<String>) -> Vec<String> {
    let items: Vec<&Yaml> = match value.as_vec() {
        Some(list) => list.iter().collect(),
        None => vec![value],
    };
    let mut out: Vec<String> = Vec::new();
    for item in items {
        match item.as_str().map(str::trim) {
            Some(id) if PROVIDERS.contains(&id) => {
                if !out.iter().any(|o| o == id) {
                    out.push(id.to_owned());
                }
            }
            Some(id) => warnings.push(format!(
                "Unbekannter Anbieter „{id}“ in „providers“, er fällt weg (bekannt: {}).",
                PROVIDERS.join(", ")
            )),
            None => {
                warnings.push("Ein Eintrag in „providers“ ist kein Text und fällt weg.".to_owned())
            }
        }
    }
    out
}

/// CodeMirror notation: modifiers `Mod`, `Ctrl`, `Alt`, `Shift`, `Meta`
/// (each at most once), then the key, joined by `-` (`Mod-Shift-k`, `Alt--`).
fn is_valid_shortcut(shortcut: &str) -> bool {
    const MODIFIERS: [&str; 5] = ["Mod", "Ctrl", "Alt", "Shift", "Meta"];
    let mut rest = shortcut;
    let mut seen: Vec<&str> = Vec::new();
    while rest.chars().count() > 1 {
        let Some((head, tail)) = rest.split_once('-') else {
            break;
        };
        if !MODIFIERS.contains(&head) || seen.contains(&head) {
            return false;
        }
        seen.push(head);
        rest = tail;
    }
    let single = rest.chars().count() == 1 && !rest.chars().any(char::is_whitespace);
    let named = rest.chars().count() > 1 && rest.chars().all(char::is_alphanumeric);
    // A bare modifier ("Mod") is no key.
    single || (named && !MODIFIERS.contains(&rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn parse_ok(text: &str) -> (Action, Vec<String>) {
        parse("a.md", text, Source::Builtin).expect("parses")
    }

    #[test]
    fn full_front_matter() {
        let (a, w) = parse_ok(
            "---\nname: Kürzen\nshortcut: Mod-Shift-k\nscope: document\nproviders: [ollama, claude-code]\nlocal_only: true\n---\nKürze.\n",
        );
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(a.id, "a.md");
        assert_eq!(a.name, "Kürzen");
        assert_eq!(a.shortcut.as_deref(), Some("Mod-Shift-k"));
        assert_eq!(a.scope, Scope::Document);
        assert_eq!(a.providers, ["ollama", "claude-code"]);
        assert!(a.local_only);
        assert_eq!(a.prompt, "Kürze.");
    }

    #[test]
    fn defaults_without_front_matter() {
        let (a, w) = parse_ok("Mach etwas.\n\nMehr.");
        assert!(w.is_empty());
        assert_eq!(a.name, "a");
        assert_eq!(a.scope, Scope::Selection);
        assert_eq!(a.shortcut, None);
        assert!(a.providers.is_empty());
        assert!(!a.local_only);
        assert_eq!(a.prompt, "Mach etwas.\n\nMehr.");
    }

    #[test]
    fn empty_front_matter_is_allowed() {
        let (a, w) = parse_ok("---\n---\nText");
        assert!(w.is_empty());
        assert_eq!(a.prompt, "Text");
        let (a, _) = parse_ok("---\n# nur ein Kommentar\n...\nText");
        assert_eq!(a.prompt, "Text");
    }

    #[test]
    fn bom_and_line_endings() {
        let (a, w) = parse_ok("\u{feff}---\r\nname: X\r\n---\r\nEins\r\nZwei\r");
        assert!(w.is_empty());
        assert_eq!(a.name, "X");
        assert_eq!(a.prompt, "Eins\nZwei");
    }

    #[test]
    fn front_matter_only_at_the_first_line() {
        let (a, _) = parse_ok("Text\n---\nname: X\n---\nMehr");
        assert_eq!(a.name, "a");
        assert_eq!(a.prompt, "Text\n---\nname: X\n---\nMehr");
    }

    #[test]
    fn missing_end_is_an_error() {
        let e = parse("a.md", "---\nname: X\nText", Source::Builtin).expect_err("error");
        assert!(e.contains("schließende"), "{e}");
    }

    #[test]
    fn invalid_yaml_is_an_error() {
        let e = parse("a.md", "---\nname: [offen\n---\nText", Source::Builtin).expect_err("error");
        assert!(e.contains("YAML"), "{e}");
    }

    #[test]
    fn front_matter_must_be_a_mapping() {
        let e = parse("a.md", "---\n- a\n- b\n---\nText", Source::Builtin).expect_err("error");
        assert!(e.contains("Schlüsseln"), "{e}");
    }

    #[test]
    fn empty_prompt_is_an_error() {
        assert!(parse("a.md", "---\nname: X\n---\n  \n", Source::Builtin).is_err());
        assert!(parse("a.md", "", Source::Builtin).is_err());
    }

    #[test]
    fn unknown_key_warns() {
        let (a, w) = parse_ok("---\nfarbe: rot\n---\nText");
        assert_eq!(a.prompt, "Text");
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("farbe"));
    }

    #[test]
    fn empty_or_wrong_name_falls_back() {
        let (a, w) = parse_ok("---\nname: ''\n---\nText");
        assert_eq!(a.name, "a");
        assert!(w.is_empty());
        let (a, w) = parse_ok("---\nname: [x]\n---\nText");
        assert_eq!(a.name, "a");
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn shortcut_notation() {
        for good in [
            "Mod-k",
            "Mod-Shift-k",
            "Alt-Enter",
            "F5",
            "Mod--",
            "Ctrl-Alt-1",
            "k",
        ] {
            assert!(is_valid_shortcut(good), "{good}");
        }
        for bad in [
            "",
            "Mod",
            "Cmd-k",
            "Mod-",
            "Mod-Mod-k",
            "Mod-k-",
            "Mod k",
            "⌘K-x",
            "Mod-Shift",
        ] {
            assert!(!is_valid_shortcut(bad), "{bad}");
        }
        let (a, w) = parse_ok("---\nshortcut: Cmd-K\n---\nText");
        assert_eq!(a.shortcut, None);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn unknown_scope_falls_back() {
        let (a, w) = parse_ok("---\nscope: alles\n---\nText");
        assert_eq!(a.scope, Scope::Selection);
        assert_eq!(w.len(), 1);
        let (a, _) = parse_ok("---\nscope: section\n---\nText");
        assert_eq!(a.scope, Scope::Section);
    }

    #[test]
    fn providers_string_list_and_unknown() {
        let (a, w) = parse_ok("---\nproviders: ollama\n---\nText");
        assert_eq!(a.providers, ["ollama"]);
        assert!(w.is_empty());
        let (a, w) = parse_ok(
            "---\nproviders:\n  - openai\n  - gibt-es-nicht\n  - openai\n  - 3\n---\nText",
        );
        assert_eq!(a.providers, ["openai"]);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn keys_without_value_count_as_not_set() {
        let (a, w) = parse_ok("---\nname:\nshortcut:\nscope:\nproviders:\nlocal_only:\n---\nText");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(a.name, "a");
        assert!(a.providers.is_empty());
    }

    #[test]
    fn prompt_keeps_indentation_of_first_line() {
        let (a, _) = parse_ok("---\nname: X\n---\n\n    code\n\nText\n\n");
        assert_eq!(a.prompt, "    code\n\nText");
    }

    #[test]
    fn local_only_must_be_bool() {
        let (a, w) = parse_ok("---\nlocal_only: ja\n---\nText");
        assert!(!a.local_only);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn builtin_actions_load_without_problems() {
        let b = builtin();
        assert!(b.problems.is_empty(), "{:?}", b.problems);
        let names: Vec<&str> = b.actions.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Front Matter ausfüllen",
                "Kürzen",
                "Stil prüfen",
                "Tabelle aus Text",
                "Umformulieren",
                "Übersetzen"
            ]
        );
        for a in &b.actions {
            assert_eq!(a.source, Source::Builtin);
            assert!(!a.prompt.is_empty());
            assert!(!a.prompt.contains('—'), "{}", a.id);
        }
        let by = |id: &str| b.actions.iter().find(|a| a.id == id).expect("action");
        assert_eq!(by("front-matter-ausfuellen.md").scope, Scope::Document);
        assert_eq!(by("stil-pruefen.md").scope, Scope::Section);
        assert_eq!(by("kuerzen.md").scope, Scope::Selection);
    }

    #[test]
    fn load_without_folders_is_builtin() {
        assert_eq!(load(&[]), builtin());
        let dir = tempdir().expect("tempdir");
        assert_eq!(load(&[dir.path().join("fehlt")]), builtin());
        assert_eq!(load(&[dir.path().to_path_buf()]), builtin());
    }

    #[test]
    fn own_file_adds_and_replaces() {
        let dir = tempdir().expect("tempdir");
        let folder = global_folder(dir.path());
        fs::create_dir(&folder).expect("mkdir");
        fs::write(folder.join("Gedicht.md"), "---\nname: Gedicht\n---\nReime.").expect("write");
        fs::write(
            folder.join("KUERZEN.MD"),
            "---\nname: Kürzen kurz\nscope: document\n---\nKürze hart.",
        )
        .expect("write");
        let all = load(std::slice::from_ref(&folder));
        assert!(all.problems.is_empty(), "{:?}", all.problems);
        assert_eq!(all.actions.len(), 7);
        let kuerzen: Vec<&Action> = all
            .actions
            .iter()
            .filter(|a| a.id.eq_ignore_ascii_case("kuerzen.md"))
            .collect();
        assert_eq!(kuerzen.len(), 1);
        assert_eq!(kuerzen[0].name, "Kürzen kurz");
        assert_eq!(kuerzen[0].prompt, "Kürze hart.");
        assert_eq!(kuerzen[0].source, Source::File(folder.join("KUERZEN.MD")));
        let gedicht = all
            .actions
            .iter()
            .find(|a| a.name == "Gedicht")
            .expect("added");
        assert_eq!(gedicht.source, Source::File(folder.join("Gedicht.md")));
    }

    #[test]
    fn later_folder_wins() {
        let dir = tempdir().expect("tempdir");
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir(&a).expect("mkdir");
        fs::create_dir(&b).expect("mkdir");
        fs::write(a.join("x.md"), "Aus a").expect("write");
        fs::write(b.join("x.md"), "Aus b").expect("write");
        let all = load(&[a, b]);
        let x = all.actions.iter().find(|x| x.id == "x.md").expect("x");
        assert_eq!(x.prompt, "Aus b");
    }

    #[test]
    fn broken_file_is_reported_and_leaves_the_bundled_one() {
        let dir = tempdir().expect("tempdir");
        fs::write(
            dir.path().join("kuerzen.md"),
            "---\nname: [offen\n---\nText",
        )
        .expect("write");
        fs::write(dir.path().join("binaer.md"), [0xff, 0xfe, 0x00]).expect("write");
        fs::write(dir.path().join("leer.md"), "---\nname: Leer\n---\n").expect("write");
        let all = load(&[dir.path().to_path_buf()]);
        assert_eq!(all.actions.len(), 6);
        assert_eq!(all.problems.len(), 3);
        assert!(all.problems.iter().all(|p| p.path.is_some()));
        let kuerzen = all
            .actions
            .iter()
            .find(|a| a.id == "kuerzen.md")
            .expect("kept");
        assert_eq!(kuerzen.source, Source::Builtin);
    }

    #[test]
    fn warnings_become_problems_and_the_action_loads() {
        let dir = tempdir().expect("tempdir");
        fs::write(dir.path().join("a.md"), "---\nfarbe: rot\n---\nText").expect("write");
        let all = load(&[dir.path().to_path_buf()]);
        assert!(all.actions.iter().any(|a| a.id == "a.md"));
        assert_eq!(all.problems.len(), 1);
        assert_eq!(all.problems[0].id, "a.md");
    }

    #[test]
    fn ignores_hidden_other_extensions_and_folders() {
        let dir = tempdir().expect("tempdir");
        fs::write(dir.path().join(".versteckt.md"), "Text").expect("write");
        fs::write(dir.path().join("notiz.txt"), "Text").expect("write");
        fs::create_dir(dir.path().join("ordner.md")).expect("mkdir");
        assert_eq!(load(&[dir.path().to_path_buf()]), builtin());
    }

    #[test]
    fn too_large_file_is_reported() {
        let dir = tempdir().expect("tempdir");
        let big = "a".repeat(usize::try_from(MAX_BYTES).expect("fits") + 1);
        fs::write(dir.path().join("gross.md"), big).expect("write");
        let all = load(&[dir.path().to_path_buf()]);
        assert_eq!(all.actions.len(), 6);
        assert_eq!(all.problems.len(), 1);
        assert!(all.problems[0].message.contains("größer"));
    }

    fn real(path: &Path) -> PathBuf {
        fs::canonicalize(path).expect("canonicalize")
    }

    #[test]
    fn folders_from_workspace_down_to_the_document() {
        let dir = tempdir().expect("tempdir");
        let config = dir.path().join("config");
        let root = dir.path().join("arbeit");
        let deep = root.join("Projekt").join("Kapitel");
        fs::create_dir_all(&deep).expect("mkdir");
        let root = real(&root);
        let got = folders(&config, Some(&root), Some(&deep.join("text.md")));
        assert_eq!(
            got,
            [
                global_folder(&config),
                root.join(FOLDER_ACTIONS_DIR),
                root.join("Projekt").join(FOLDER_ACTIONS_DIR),
                root.join("Projekt/Kapitel").join(FOLDER_ACTIONS_DIR),
            ]
        );
        // A document straight in the workspace.
        assert_eq!(
            folders(&config, Some(&root), Some(&root.join("a.md"))),
            [global_folder(&config), root.join(FOLDER_ACTIONS_DIR)]
        );
        // Paths with `..` are resolved before comparing.
        let roundabout = deep.join("..").join("..");
        assert_eq!(
            folders(&config, Some(&roundabout), Some(&deep.join("t.md"))),
            got
        );
    }

    #[cfg(unix)]
    #[test]
    fn folders_follow_a_linked_document_and_missing_folders() {
        let dir = tempdir().expect("tempdir");
        let config = dir.path().join("config");
        fs::create_dir_all(dir.path().join("arbeit")).expect("mkdir");
        let root = real(&dir.path().join("arbeit"));
        fs::create_dir_all(root.join("notizen")).expect("mkdir");
        fs::create_dir_all(root.join("projekt")).expect("mkdir");
        fs::write(root.join("projekt/x.md"), "Text").expect("write");
        std::os::unix::fs::symlink(root.join("projekt/x.md"), root.join("notizen/x.md"))
            .expect("link");
        assert_eq!(
            folders(&config, Some(&root), Some(&root.join("notizen/x.md"))),
            [
                global_folder(&config),
                root.join(FOLDER_ACTIONS_DIR),
                root.join("projekt").join(FOLDER_ACTIONS_DIR),
            ]
        );
        // A new document in a folder not created yet, through an unresolved
        // path to the workspace (on the Mac /var is a link).
        let given = dir.path().join("arbeit");
        assert_eq!(
            folders(&config, Some(&given), Some(&given.join("neu/x.md"))),
            [
                global_folder(&config),
                root.join(FOLDER_ACTIONS_DIR),
                root.join("neu").join(FOLDER_ACTIONS_DIR),
            ]
        );
    }

    #[test]
    fn folders_outside_without_workspace_and_without_anything() {
        let dir = tempdir().expect("tempdir");
        let config = dir.path().join("config");
        let root = dir.path().join("arbeit");
        let other = dir.path().join("anderswo");
        fs::create_dir_all(&root).expect("mkdir");
        fs::create_dir_all(&other).expect("mkdir");
        let (root, other) = (real(&root), real(&other));
        let global = global_folder(&config);
        assert_eq!(
            folders(&config, Some(&root), Some(&other.join("a.md"))),
            [global.clone(), other.join(FOLDER_ACTIONS_DIR)]
        );
        assert_eq!(
            folders(&config, None, Some(&other.join("a.md"))),
            [global.clone(), other.join(FOLDER_ACTIONS_DIR)]
        );
        assert_eq!(
            folders(&config, Some(&root), None),
            [global.clone(), root.join(FOLDER_ACTIONS_DIR)]
        );
        assert_eq!(folders(&config, None, None), [global]);
    }

    #[test]
    fn deepest_folder_replaces_global_and_bundled_actions() {
        let dir = tempdir().expect("tempdir");
        let config = dir.path().join("config");
        let root = dir.path().join("arbeit");
        let sub = root.join("Projekt");
        let write = |folder: &Path, name: &str, text: &str| {
            fs::create_dir_all(folder).expect("mkdir");
            fs::write(folder.join(name), text).expect("write");
        };
        write(
            &global_folder(&config),
            "eigen.md",
            "---\nname: Global\n---\nAus global",
        );
        write(
            &root.join(FOLDER_ACTIONS_DIR),
            "Eigen.md",
            "---\nname: Wurzel\n---\nAus der Wurzel",
        );
        write(&root.join(FOLDER_ACTIONS_DIR), "nur-wurzel.md", "Nur hier");
        write(
            &sub.join(FOLDER_ACTIONS_DIR),
            "EIGEN.MD",
            "---\nname: Projekt\nshortcut: Mod-Shift-p\n---\nAus dem Projekt",
        );
        write(
            &sub.join(FOLDER_ACTIONS_DIR),
            "Kuerzen.md",
            "---\nname: Kürzen fürs Projekt\nshortcut: Mod-Alt-k\n---\nKürze anders.",
        );
        let root = real(&root);
        let sub = real(&sub);

        let all = load(&folders(&config, Some(&root), Some(&sub.join("t.md"))));
        assert!(all.problems.is_empty(), "{:?}", all.problems);
        assert_eq!(all.actions.len(), 8);
        let eigen: Vec<&Action> = all
            .actions
            .iter()
            .filter(|a| a.id.eq_ignore_ascii_case("eigen.md"))
            .collect();
        assert_eq!(eigen.len(), 1);
        assert_eq!(eigen[0].prompt, "Aus dem Projekt");
        assert_eq!(eigen[0].shortcut.as_deref(), Some("Mod-Shift-p"));
        assert_eq!(
            eigen[0].source,
            Source::File(sub.join(FOLDER_ACTIONS_DIR).join("EIGEN.MD"))
        );
        let kuerzen = all
            .actions
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case("kuerzen.md"))
            .expect("kuerzen");
        assert_eq!(kuerzen.name, "Kürzen fürs Projekt");
        assert_eq!(kuerzen.shortcut.as_deref(), Some("Mod-Alt-k"));
        assert!(all.actions.iter().any(|a| a.id == "nur-wurzel.md"));

        // A document in the root does not see the actions of the subfolder.
        let top = load(&folders(&config, Some(&root), Some(&root.join("t.md"))));
        let eigen = top
            .actions
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case("eigen.md"))
            .expect("eigen");
        assert_eq!(eigen.prompt, "Aus der Wurzel");
        let kuerzen = top
            .actions
            .iter()
            .find(|a| a.id == "kuerzen.md")
            .expect("bundled");
        assert_eq!(kuerzen.source, Source::Builtin);

        // Without a workspace only the global folder counts.
        let global = load(&folders(&config, None, None));
        let eigen = global
            .actions
            .iter()
            .find(|a| a.id == "eigen.md")
            .expect("global");
        assert_eq!(eigen.prompt, "Aus global");
    }

    #[test]
    fn sorted_by_name_without_case() {
        let dir = tempdir().expect("tempdir");
        fs::write(dir.path().join("b.md"), "---\nname: alpha\n---\nText").expect("write");
        let all = load(&[dir.path().to_path_buf()]);
        assert_eq!(all.actions[0].name, "alpha");
        assert_eq!(all.actions[1].name, "Front Matter ausfüllen");
    }
}
