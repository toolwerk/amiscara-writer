//! Checking an agent file together with the files it imports.
//!
//! The text of the open file comes from the editor; imported files are read
//! from disk, only Markdown, at most [`MAX_IMPORT_BYTES`] each and at most
//! [`MAX_DEPTH`] imports deep. Every file counts once.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use writer_markdown::Pos;
use writer_markdown::agents::{
    AgentKind, Hint, Section, Severity, analyze, estimate_tokens, kind_of,
};

/// Imported files larger than this are not read.
pub const MAX_IMPORT_BYTES: u64 = 1024 * 1024;
/// Imports of imports are followed this deep; the imports of the open file are
/// depth 1.
pub const MAX_DEPTH: usize = 5;

/// An `@` import of the open file, resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentImport {
    /// From the `@` to the end of the path.
    pub pos: Pos,
    /// Where the import points; the path as written if it cannot be resolved.
    pub path: PathBuf,
    /// The path is a regular file.
    pub exists: bool,
}

/// What [`check_agent_file`] finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReport {
    pub kind: AgentKind,
    /// Estimated tokens of the open file.
    pub tokens: usize,
    /// Plus every imported Markdown file that could be read, each once.
    pub tokens_with_imports: usize,
    pub sections: Vec<Section>,
    pub imports: Vec<AgentImport>,
    /// Ordered by position.
    pub hints: Vec<Hint>,
}

/// Checks `text`, the content of the agent file at `path`. `None` if `path`
/// is no agent file ([`kind_of`]). Never fails: whatever cannot be read is a
/// hint.
#[must_use]
pub fn check_agent_file(path: &Path, text: &str) -> Option<AgentReport> {
    let kind = kind_of(path.file_name()?.to_str()?)?;
    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let folder = dir.file_name().and_then(|f| f.to_str());
    let analysis = analyze(text, kind, folder);
    let home = std::env::var_os("HOME").map(PathBuf::from);

    let mut reader = Reader {
        home: home.as_deref(),
        seen: HashSet::new(),
        tokens: 0,
        rules: HashMap::new(),
    };
    reader.seen.insert(canonical(path));

    let mut imports = Vec::new();
    let mut hints = analysis.hints;
    for import in &analysis.imports {
        let resolved = resolve(&import.target, dir, reader.home);
        let state = resolved.as_deref().map_or(Load::Missing, load);
        let exists = !matches!(state, Load::Missing);
        let note = match &state {
            Load::Missing => Some((Severity::Warning, "Datei nicht gefunden")),
            Load::NotMarkdown => Some((Severity::Info, "Nur Markdown-Dateien werden mitgezählt")),
            Load::Unreadable => Some((Severity::Info, "Wird nicht mitgezählt")),
            Load::Text(_) => None,
        };
        if let Some((severity, message)) = note {
            hints.push(Hint {
                pos: import.pos,
                message: message.to_owned(),
                severity,
            });
        }
        if let (Some(resolved), Load::Text(content)) = (&resolved, state) {
            reader.read(resolved, &content, 1);
        }
        imports.push(AgentImport {
            pos: import.pos,
            path: resolved.unwrap_or_else(|| PathBuf::from(&import.target)),
            exists,
        });
    }

    // Repeated rules inside the open file already have a hint from `analyze`.
    let base = canonical(dir);
    let mut own = HashSet::new();
    for rule in &analysis.rules {
        if !own.insert(rule.key.as_str()) {
            continue;
        }
        if let Some((file, line)) = reader.rules.get(&rule.key) {
            hints.push(Hint {
                pos: rule.pos,
                message: format!(
                    "Gleiche Regel wie in {}, Zeile {line}",
                    display(file, &base, reader.home)
                ),
                severity: Severity::Warning,
            });
        }
    }
    hints.sort_by_key(|h| h.pos.bytes.start);

    Some(AgentReport {
        kind,
        tokens: analysis.tokens,
        tokens_with_imports: analysis.tokens + reader.tokens,
        sections: analysis.sections,
        imports,
        hints,
    })
}

/// What reading an import gives.
enum Load {
    /// No such path, or no regular file.
    Missing,
    /// A file, but no Markdown.
    NotMarkdown,
    /// Too large, no UTF-8 or not readable.
    Unreadable,
    Text(String),
}

fn load(path: &Path) -> Load {
    let Ok(meta) = fs::metadata(path) else {
        return Load::Missing;
    };
    if !meta.is_file() {
        return Load::Missing;
    }
    let markdown = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md"));
    if !markdown {
        return Load::NotMarkdown;
    }
    if meta.len() > MAX_IMPORT_BYTES {
        return Load::Unreadable;
    }
    fs::read_to_string(path).map_or(Load::Unreadable, Load::Text)
}

/// `~/` from the home folder, absolute paths as written, everything else
/// relative to `dir`. `None` for `~/` without a home folder.
fn resolve(target: &str, dir: &Path, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(rest) = target.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    let path = Path::new(target);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    })
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Path for a hint: relative to the folder of the open file, else below the
/// home folder with `~`, else absolute.
fn display(file: &Path, base: &Path, home: Option<&Path>) -> String {
    if let Ok(rel) = file.strip_prefix(base) {
        return rel.display().to_string();
    }
    if let Some(home) = home
        && let Ok(rel) = file.strip_prefix(canonical(home))
    {
        return format!("~/{}", rel.display());
    }
    file.display().to_string()
}

/// Reads imported files depth first, in the order of their imports.
struct Reader<'a> {
    home: Option<&'a Path>,
    /// Canonical paths of the files read so far, the open file included.
    seen: HashSet<PathBuf>,
    /// Estimated tokens of the imported files.
    tokens: usize,
    /// First place of every rule: file (canonical) and line.
    rules: HashMap<String, (PathBuf, usize)>,
}

impl Reader<'_> {
    fn read(&mut self, path: &Path, text: &str, depth: usize) {
        let path = canonical(path);
        if !self.seen.insert(path.clone()) {
            return;
        }
        self.tokens += estimate_tokens(text);
        // The kind only matters for the front matter of skills, which is
        // checked for the open file alone.
        let dir = path.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
        let analysis = analyze(text, AgentKind::Claude, None);
        for rule in analysis.rules {
            self.rules
                .entry(rule.key)
                .or_insert((path.clone(), rule.line));
        }
        if depth >= MAX_DEPTH {
            return;
        }
        for import in analysis.imports {
            let Some(next) = resolve(&import.target, &dir, self.home) else {
                continue;
            };
            if let Load::Text(content) = load(&next) {
                self.read(&next, &content, depth + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentKind, Severity, check_agent_file, display, resolve};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn write(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("dir");
        }
        fs::write(path, text).expect("write");
    }

    fn messages(report: &super::AgentReport) -> Vec<&str> {
        report.hints.iter().map(|h| h.message.as_str()).collect()
    }

    #[test]
    fn other_files_have_no_report() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(check_agent_file(&dir.path().join("README.md"), "@AGENTS.md\n").is_none());
        assert!(check_agent_file(Path::new(""), "").is_none());
    }

    #[test]
    fn follows_a_chain_of_imports() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "AGENTS.md", "Regeln stehen in @docs/stil.md\n");
        write(
            dir.path(),
            "docs/stil.md",
            "Texte ohne Gedankenstriche schreiben\n",
        );
        let text = "# Projekt\n\nSiehe @AGENTS.md\n";
        let report = check_agent_file(&dir.path().join("CLAUDE.md"), text).expect("report");
        assert_eq!(report.kind, AgentKind::Claude);
        assert_eq!(report.tokens, 7);
        // 31 bytes = 8 tokens, 37 bytes = 10 tokens.
        assert_eq!(report.tokens_with_imports, 7 + 8 + 10);
        assert_eq!(report.sections.len(), 1);
        assert_eq!(report.imports.len(), 1);
        assert!(report.imports[0].exists);
        assert_eq!(report.imports[0].path, dir.path().join("AGENTS.md"));
        assert!(report.hints.is_empty());
    }

    #[test]
    fn a_cycle_counts_every_file_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "a.md", "@b.md\n");
        write(dir.path(), "b.md", "@a.md @CLAUDE.md\n");
        let text = "@a.md @a.md\n";
        write(dir.path(), "CLAUDE.md", text);
        let report = check_agent_file(&dir.path().join("CLAUDE.md"), text).expect("report");
        // a.md 2 tokens, b.md 5 tokens; CLAUDE.md is the open file.
        assert_eq!(report.tokens_with_imports, report.tokens + 2 + 5);
        assert_eq!(report.imports.len(), 2);
        assert!(report.hints.is_empty());
    }

    #[test]
    fn stops_after_five_levels() {
        let dir = tempfile::tempdir().expect("tempdir");
        for i in 1..=6 {
            write(dir.path(), &format!("{i}.md"), &format!("@{}.md\n", i + 1));
        }
        let report = check_agent_file(&dir.path().join("CLAUDE.md"), "@1.md\n").expect("report");
        // 1.md to 5.md, 2 tokens each; 6.md is level 6.
        assert_eq!(report.tokens_with_imports, report.tokens + 5 * 2);
    }

    #[test]
    fn hints_for_missing_and_other_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "daten.json", "{}");
        fs::create_dir(dir.path().join("ordner.md")).expect("dir");
        write(dir.path(), "gross.md", &"x".repeat(1024 * 1024 + 1));
        fs::write(dir.path().join("binaer.md"), [0xff, 0xfe, 0x00]).expect("write");
        let text = "@gibtsnicht.md @daten.json @ordner.md @gross.md @binaer.md\n";
        let report = check_agent_file(&dir.path().join("CLAUDE.md"), text).expect("report");
        assert_eq!(
            messages(&report),
            [
                "Datei nicht gefunden",
                "Nur Markdown-Dateien werden mitgezählt",
                "Datei nicht gefunden",
                "Wird nicht mitgezählt",
                "Wird nicht mitgezählt"
            ]
        );
        let severities: Vec<Severity> = report.hints.iter().map(|h| h.severity).collect();
        assert_eq!(
            severities,
            [
                Severity::Warning,
                Severity::Info,
                Severity::Warning,
                Severity::Info,
                Severity::Info
            ]
        );
        let exists: Vec<bool> = report.imports.iter().map(|i| i.exists).collect();
        assert_eq!(exists, [false, true, false, true, true]);
        assert_eq!(report.tokens_with_imports, report.tokens);
    }

    #[test]
    fn repeated_rule_in_an_imported_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "docs/regeln.md",
            "# Regeln\n\nCommit-Messages auf Englisch\n",
        );
        let text =
            "@docs/regeln.md\n\n- Commit-Messages auf Englisch.\n- Commit-Messages auf Englisch\n";
        let report = check_agent_file(&dir.path().join("AGENTS.md"), text).expect("report");
        assert_eq!(
            messages(&report),
            [
                "Gleiche Regel wie in docs/regeln.md, Zeile 3",
                "Gleiche Regel wie in Zeile 3"
            ]
        );
    }

    #[test]
    fn skill_front_matter_is_checked_with_its_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pdf-tools").join("SKILL.md");
        let ok = "---\nname: pdf-tools\ndescription: Liest PDF-Dateien.\n---\n";
        assert!(
            check_agent_file(&path, ok)
                .expect("report")
                .hints
                .is_empty()
        );
        let other = "---\nname: pdf\ndescription: Liest PDF-Dateien.\n---\n";
        let report = check_agent_file(&path, other).expect("report");
        assert_eq!(
            messages(&report),
            ["name passt nicht zum Ordner „pdf-tools“"]
        );
    }

    #[test]
    fn resolves_home_absolute_and_relative_paths() {
        let home = Path::new("/home/nutzer");
        let dir = Path::new("/projekt");
        assert_eq!(
            resolve("~/.claude/RTK.md", dir, Some(home)),
            Some(PathBuf::from("/home/nutzer/.claude/RTK.md"))
        );
        assert_eq!(resolve("~/RTK.md", dir, None), None);
        assert_eq!(
            resolve("/etc/a.md", dir, Some(home)),
            Some(PathBuf::from("/etc/a.md"))
        );
        assert_eq!(
            resolve("docs/a.md", dir, Some(home)),
            Some(PathBuf::from("/projekt/docs/a.md"))
        );
        // Paths that do not exist stay as they are when shown.
        assert_eq!(
            display(Path::new("/projekt/docs/a.md"), dir, Some(home)),
            "docs/a.md"
        );
        assert_eq!(
            display(Path::new("/home/nutzer/b.md"), dir, Some(home)),
            "~/b.md"
        );
        assert_eq!(
            display(Path::new("/etc/c.md"), dir, Some(home)),
            "/etc/c.md"
        );
    }
}
