//! The tools of the server, called directly: rights, log and suggestions.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use writer_core::{AiFolder, AiRule, McpFolder, McpRight, save_ai_folders, save_mcp_folders};
use writer_mcp::server::DIRECT_TIMEOUT;
use writer_mcp::server::{ListedDocument, SearchAnswer};
use writer_mcp::{
    AppFolders, FileChange, FileChangeKind, FileChanges, OpenDocuments, Tools, read_recent,
};
use writer_workspace::Workspace;

struct Setup {
    _dir: tempfile::TempDir,
    notes: PathBuf,
    tools: Tools,
}

impl Setup {
    /// A folder `notizen` with `a.md` and `privat/b.md`, rights as given
    /// (paths relative to the root of the temp dir).
    fn new(rights: &[(&str, McpRight)]) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        let notes = root.join("notizen");
        fs::create_dir_all(notes.join("privat")).expect("dirs");
        fs::write(notes.join("a.md"), "Ein Apfel am Tag.\n").expect("write");
        fs::write(notes.join("privat/b.md"), "Ein Apfel im Geheimen.\n").expect("write");
        let app = AppFolders {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
        };
        let folders: Vec<McpFolder> = rights
            .iter()
            .map(|(rel, right)| McpFolder {
                path: root.join(rel).to_string_lossy().into_owned(),
                right: *right,
            })
            .collect();
        save_mcp_folders(&app.config, &folders).expect("save rights");
        let tools = Tools {
            app,
            docs: OpenDocuments::new(),
            workspace: Arc::new(Mutex::new(None)),
            files: FileChanges::new(),
            answer_timeout: DIRECT_TIMEOUT,
        };
        Self {
            _dir: dir,
            notes,
            tools,
        }
    }

    fn a(&self) -> PathBuf {
        self.notes.join("a.md")
    }

    fn open_workspace(&self) {
        *self.tools.workspace.lock().expect("lock") =
            Some(Workspace::open(&self.notes).expect("workspace"));
    }

    fn log(&self) -> Vec<writer_mcp::LogEntry> {
        read_recent(&self.tools.app.data, 100).expect("log")
    }
}

fn s(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn without_a_rule_every_tool_is_denied_and_logged() {
    let setup = Setup::new(&[]);
    let a = setup.a();
    setup.tools.docs.opened(&a, "Ein Apfel am Tag.\n");

    let err = setup
        .tools
        .read_document("claude-code", &s(&a))
        .expect_err("locked");
    assert!(err.contains("(no-rule)"), "{err}");
    let err = setup
        .tools
        .suggest_edit("claude-code", &s(&a), "Apfel", "Birne")
        .expect_err("locked");
    assert!(err.contains("(no-rule)"), "{err}");
    let listed: Vec<ListedDocument> =
        serde_json::from_str(&setup.tools.list_documents("claude-code").expect("list"))
            .expect("json");
    assert!(listed.is_empty());

    let log = setup.log();
    assert_eq!(log.len(), 3);
    assert!(log.iter().all(|e| !e.allowed && e.client == "claude-code"));
    assert!(log.iter().all(|e| e.reason.as_deref() == Some("no-rule")));
    assert_eq!(log[2].tool, "read_document");
    assert_eq!(log[1].tool, "suggest_edit");
    assert_eq!(log[1].needed, McpRight::Suggest);
    assert_eq!(log[0].tool, "list_documents");
    assert_eq!(setup.tools.docs.summary(&a).count, 0);
}

#[test]
fn reading_takes_the_text_of_the_editor_or_the_file() {
    let setup = Setup::new(&[("notizen", McpRight::Read)]);
    let a = setup.a();
    assert_eq!(
        setup.tools.read_document("claude", &s(&a)),
        Ok("Ein Apfel am Tag.\n".to_owned())
    );
    setup.tools.docs.opened(&a, "Ungesichert im Editor.\n");
    assert_eq!(
        setup.tools.read_document("claude", &s(&a)),
        Ok("Ungesichert im Editor.\n".to_owned())
    );
    let err = setup
        .tools
        .read_document("claude", &s(&setup.notes.join("fehlt.md")))
        .expect_err("missing");
    assert!(err.contains("nicht lesen"), "{err}");
    let err = setup
        .tools
        .read_document("claude", "relativ.md")
        .expect_err("relative");
    assert!(err.contains("(invalid-path)"), "{err}");

    let listed: Vec<ListedDocument> =
        serde_json::from_str(&setup.tools.list_documents("claude").expect("list")).expect("json");
    assert_eq!(
        listed,
        vec![ListedDocument {
            path: s(&a),
            name: "a.md".to_owned(),
            suggestions: 0
        }]
    );
}

#[test]
fn suggesting_needs_the_right_and_an_open_document() {
    let setup = Setup::new(&[
        ("notizen", McpRight::Read),
        ("notizen/privat", McpRight::Write),
    ]);
    let a = setup.a();
    setup.tools.docs.opened(&a, "Ein Apfel am Tag.\n");
    let err = setup
        .tools
        .suggest_edit("claude", &s(&a), "Apfel", "Birne")
        .expect_err("only read");
    assert!(err.contains("(too-low)"), "{err}");
    assert!(err.contains("„read“"), "{err}");

    // Closed file in a folder with the right to write: no suggestion, and
    // the file stays as it is.
    let b = setup.notes.join("privat/b.md");
    let err = setup
        .tools
        .suggest_edit("claude", &s(&b), "Apfel", "Birne")
        .expect_err("not open");
    assert!(err.contains("nicht im Editor offen"), "{err}");

    // Open: also with the right to write only a suggestion.
    setup.tools.docs.opened(&b, "Ein Apfel im Geheimen.\n");
    let answer = setup
        .tools
        .suggest_edit("claude", &s(&b), "Apfel", "Birne")
        .expect("suggest");
    assert!(answer.contains("Vorschlag"), "{answer}");
    let err = setup
        .tools
        .suggest_edit("claude", &s(&b), "Kirsche", "Birne")
        .expect_err("not found");
    assert!(err.contains("nicht vor"), "{err}");
    assert_eq!(setup.tools.docs.summary(&b).count, 1);
    assert_eq!(setup.tools.docs.summary(&b).agents, vec!["claude"]);
    assert_eq!(
        fs::read_to_string(&b).expect("read"),
        "Ein Apfel im Geheimen.\n"
    );
    assert_eq!(
        setup.tools.docs.text(&b).as_deref(),
        Some("Ein Apfel im Geheimen.\n")
    );
}

#[test]
fn search_leaves_out_locked_folders_and_logs_once() {
    let setup = Setup::new(&[
        ("notizen", McpRight::Read),
        ("notizen/privat", McpRight::None),
    ]);
    let err = setup
        .tools
        .search_workspace("claude", "Apfel", false, 50)
        .expect_err("no folder");
    assert!(err.contains("Kein Ordner"), "{err}");
    setup.open_workspace();

    let answer: SearchAnswer = serde_json::from_str(
        &setup
            .tools
            .search_workspace("claude", "apfel", false, 50)
            .expect("search"),
    )
    .expect("json");
    assert_eq!(answer.hits.len(), 1);
    assert_eq!(answer.hits[0].path, s(&setup.a()));
    assert_eq!(answer.hits[0].line, 1);
    assert!(!answer.truncated);

    let log = setup.log();
    assert_eq!(log.len(), 2);
    assert_eq!(log[1].tool, "search_workspace");
    assert_eq!(log[1].path, None);
    assert_eq!(log[1].reason.as_deref(), Some("no-workspace"));
    assert!(!log[1].allowed);
    assert_eq!(log[0].tool, "search_workspace");
    assert_eq!(log[0].path.as_deref(), Some(s(&setup.notes).as_str()));
    assert!(log[0].allowed);

    for limit in [0, 201] {
        assert!(
            setup
                .tools
                .search_workspace("claude", "Apfel", false, limit)
                .is_err()
        );
    }
    assert!(
        setup
            .tools
            .search_workspace("claude", "", false, 10)
            .is_err()
    );
}

#[test]
fn ai_rules_of_folders_hold_for_agents() {
    let setup = Setup::new(&[("notizen", McpRight::Read)]);
    let private = setup.notes.join("privat");
    save_ai_folders(
        &setup.tools.app.config,
        &[AiFolder {
            path: s(&private),
            rule: AiRule::None,
        }],
    )
    .expect("save ai rules");
    setup.open_workspace();

    let answer: SearchAnswer = serde_json::from_str(
        &setup
            .tools
            .search_workspace("claude", "Apfel", false, 50)
            .expect("search"),
    )
    .expect("json");
    assert_eq!(answer.hits.len(), 1, "{answer:?}");
    assert_eq!(answer.hits[0].path, s(&setup.a()));

    let err = setup
        .tools
        .read_document("claude", &s(&private.join("b.md")))
        .expect_err("locked by the AI rule");
    assert!(
        err.contains("Keine KI") && err.contains("(ai-rule)"),
        "{err}"
    );
    let log = setup.log();
    assert_eq!(log[0].reason.as_deref(), Some("ai-rule"));
    assert!(!log[0].allowed);

    // "Nur lokal" locks too, "Alle Anbieter" below it opens again.
    save_ai_folders(
        &setup.tools.app.config,
        &[
            AiFolder {
                path: s(&setup.notes),
                rule: AiRule::Local,
            },
            AiFolder {
                path: s(&private),
                rule: AiRule::All,
            },
        ],
    )
    .expect("save ai rules");
    let err = setup
        .tools
        .read_document("claude", &s(&setup.a()))
        .expect_err("local only");
    assert!(err.contains("Nur lokal"), "{err}");
    assert!(
        setup
            .tools
            .read_document("claude", &s(&private.join("b.md")))
            .is_ok()
    );
}

#[test]
fn search_finds_enough_readable_hits_behind_locked_ones() {
    let setup = Setup::new(&[
        ("notizen", McpRight::Read),
        ("notizen/privat", McpRight::None),
    ]);
    // Locked hits sort first ("aa" before "zz"): the search must go on.
    let locked = setup.notes.join("privat");
    for i in 0..5 {
        fs::write(locked.join(format!("aa{i}.md")), "Apfel\n").expect("write");
    }
    fs::write(setup.notes.join("zz.md"), "Apfel\nApfel\n").expect("write");
    setup.open_workspace();
    let answer: SearchAnswer = serde_json::from_str(
        &setup
            .tools
            .search_workspace("claude", "Apfel", true, 2)
            .expect("search"),
    )
    .expect("json");
    assert_eq!(answer.hits.len(), 2);
    assert!(answer.truncated, "a.md has one more");
    assert!(
        answer.hits.iter().all(|h| !h.path.contains("/privat/")),
        "{answer:?}"
    );
}

#[test]
fn list_documents_logs_also_without_documents_and_fails_without_log() {
    let setup = Setup::new(&[("notizen", McpRight::Read)]);
    assert_eq!(setup.tools.list_documents("claude"), Ok("[]".to_owned()));
    let log = setup.log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].tool, "list_documents");
    assert!(log[0].allowed);

    // A file where the log folder belongs: no log, no answer.
    fs::remove_dir_all(&setup.tools.app.data).expect("remove");
    fs::write(&setup.tools.app.data, "kein Ordner").expect("write");
    setup.tools.docs.opened(&setup.a(), "x\n");
    let err = setup.tools.list_documents("claude").expect_err("no log");
    assert!(err.contains("(log-failed)"), "{err}");
    let err = setup
        .tools
        .search_workspace("claude", "x", false, 10)
        .expect_err("no log");
    assert!(err.contains("(log-failed)"), "{err}");
}

#[test]
fn broken_settings_lock_everything_and_say_why() {
    let setup = Setup::new(&[("notizen", McpRight::Manage)]);
    fs::write(setup.tools.app.config.join("settings.toml"), "[mcp").expect("write");
    let a = setup.a();
    setup.tools.docs.opened(&a, "Ein Apfel am Tag.\n");
    setup.open_workspace();
    for err in [
        setup
            .tools
            .read_document("claude", &s(&a))
            .expect_err("locked"),
        setup
            .tools
            .suggest_edit("claude", &s(&a), "Apfel", "Birne")
            .expect_err("locked"),
        setup.tools.list_documents("claude").expect_err("locked"),
        setup
            .tools
            .search_workspace("claude", "Apfel", false, 10)
            .expect_err("locked"),
    ] {
        assert!(err.contains("(settings-invalid)"), "{err}");
    }
    let log = setup.log();
    assert_eq!(log.len(), 4);
    assert!(
        log.iter()
            .all(|e| !e.allowed && e.reason.as_deref() == Some("settings-invalid"))
    );
    assert_eq!(setup.tools.docs.summary(&a).count, 0);
}

#[test]
fn search_sees_the_text_in_the_editor() {
    let setup = Setup::new(&[("notizen", McpRight::Read)]);
    setup.open_workspace();
    setup
        .tools
        .docs
        .opened(&setup.a(), "Eine Birne im Editor.\n");
    let answer: SearchAnswer = serde_json::from_str(
        &setup
            .tools
            .search_workspace("claude", "Birne", false, 10)
            .expect("search"),
    )
    .expect("json");
    assert_eq!(answer.hits.len(), 1);
    assert_eq!(answer.hits[0].line_text, "Eine Birne im Editor.");
    let answer: SearchAnswer = serde_json::from_str(
        &setup
            .tools
            .search_workspace("claude", "Apfel am Tag", false, 10)
            .expect("search"),
    )
    .expect("json");
    assert!(answer.hits.is_empty(), "{answer:?}");
}

#[cfg(unix)]
#[test]
fn search_takes_the_editor_text_also_behind_a_link() {
    let setup = Setup::new(&[("notizen", McpRight::Read)]);
    let link = setup.notes.join("link.md");
    std::os::unix::fs::symlink(setup.notes.join("privat/b.md"), &link).expect("link");
    setup.open_workspace();
    // Opened through the link: the key is the target.
    setup
        .tools
        .docs
        .opened(&link, "Eine Pflaume ungesichert.\n");
    let answer: SearchAnswer = serde_json::from_str(
        &setup
            .tools
            .search_workspace("claude", "Pflaume", false, 10)
            .expect("search"),
    )
    .expect("json");
    assert!(!answer.hits.is_empty(), "{answer:?}");
    for hit in &answer.hits {
        assert_eq!(
            setup
                .tools
                .read_document("claude", &hit.path)
                .expect("read"),
            "Eine Pflaume ungesichert.\n"
        );
    }
}

/// Plays the app for one direct change: takes it, carries it out in the
/// workspace and answers the waiting client.
fn answer_as_app(setup: &Setup) -> thread::JoinHandle<Option<FileChange>> {
    let files = setup.tools.files.clone();
    let workspace = setup
        .tools
        .workspace
        .lock()
        .expect("lock")
        .clone()
        .expect("workspace");
    thread::spawn(move || {
        for _ in 0..500 {
            if let Some(change) = files.list().into_iter().next() {
                let taken = files.take(change.id)?;
                let root = workspace.root().to_path_buf();
                let rel = |p: &Path| p.strip_prefix(&root).expect("inside").to_path_buf();
                let result = match &taken.kind {
                    FileChangeKind::Create { path, text } => workspace
                        .create_file(&rel(path), text)
                        .map(|_| "Angelegt.".to_owned()),
                    FileChangeKind::Rename { from, to, .. } => workspace
                        .preview_move(&rel(from), &rel(to), None)
                        .and_then(|preview| workspace.rename_relinked(&preview, None))
                        .map(|_| "Umbenannt.".to_owned()),
                };
                files.finish(taken.id, result.map_err(|e| e.to_string()));
                return Some(taken);
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    })
}

#[test]
fn creating_and_renaming_with_suggest_are_suggestions() {
    let setup = Setup::new(&[("notizen", McpRight::Write)]);
    fs::write(setup.notes.join("c.md"), "Siehe [A](a.md).\n").expect("write");
    let plan = setup.notes.join("Notizen/Plan.md");
    let err = setup
        .tools
        .create_file("claude", &s(&plan), "# Plan\n")
        .expect_err("no folder");
    assert!(err.contains("Kein Ordner"), "{err}");
    setup.open_workspace();

    let answer = setup
        .tools
        .create_file("claude", &s(&plan), "# Plan\n")
        .expect("create");
    assert!(answer.starts_with("Vorschlag 1:"), "{answer}");
    assert!(answer.contains("Notizen/Plan.md anlegen"), "{answer}");
    assert!(!plan.exists());
    assert!(!setup.notes.join("Notizen").exists());

    let a = setup.a();
    let einleitung = setup.notes.join("Einleitung.md");
    let answer = setup
        .tools
        .rename_file("codex", &s(&a), &s(&einleitung))
        .expect("rename");
    assert!(answer.starts_with("Vorschlag 2:"), "{answer}");
    assert!(answer.contains("1 Link wird angepasst"), "{answer}");
    assert!(a.exists() && !einleitung.exists());
    assert_eq!(
        fs::read_to_string(setup.notes.join("c.md")).expect("read"),
        "Siehe [A](a.md).\n"
    );

    let list = setup.tools.files.list();
    assert_eq!(list.len(), 2);
    assert_eq!(
        list[0].kind,
        FileChangeKind::Create {
            path: plan.clone(),
            text: "# Plan\n".to_owned()
        }
    );
    assert!(!list[0].direct);
    assert_eq!(list[1].client, "codex");
    assert_eq!(
        list[1].kind,
        FileChangeKind::Rename {
            from: a.clone(),
            to: einleitung,
            links: 1,
            files: 1
        }
    );
    assert!(!list[1].direct);

    // Rejecting drops the suggestion, the disk stays as it is.
    assert!(setup.tools.files.reject(list[0].id));
    assert!(!plan.exists());

    let log = setup.log();
    assert_eq!(log.len(), 4);
    assert_eq!(log[0].tool, "rename_file");
    assert_eq!(
        log[0].path.as_deref(),
        Some(s(&setup.notes.join("Einleitung.md")).as_str())
    );
    assert_eq!(log[1].tool, "rename_file");
    assert_eq!(log[1].path.as_deref(), Some(s(&a).as_str()));
    assert_eq!(log[2].tool, "create_file");
    assert!(
        log[..3]
            .iter()
            .all(|e| e.allowed && e.needed == McpRight::Suggest)
    );
    assert_eq!(log[3].reason.as_deref(), Some("no-workspace"));
}

#[test]
fn reading_only_is_too_low_for_files() {
    let setup = Setup::new(&[("notizen", McpRight::Read)]);
    setup.open_workspace();
    let err = setup
        .tools
        .create_file("claude", &s(&setup.notes.join("neu.md")), "x")
        .expect_err("read only");
    assert!(err.contains("(too-low)"), "{err}");
    let err = setup
        .tools
        .rename_file("claude", &s(&setup.a()), &s(&setup.notes.join("b.md")))
        .expect_err("read only");
    assert!(err.contains("(too-low)"), "{err}");
    assert!(setup.tools.files.list().is_empty());
    let log = setup.log();
    assert_eq!(log.len(), 2);
    assert!(
        log.iter()
            .all(|e| !e.allowed && e.reason.as_deref() == Some("too-low"))
    );
}

#[test]
fn managing_files_happens_at_once_through_the_app() {
    let setup = Setup::new(&[("notizen", McpRight::Manage)]);
    fs::write(setup.notes.join("c.md"), "Siehe [A](a.md).\n").expect("write");
    setup.open_workspace();
    let plan = setup.notes.join("Plan.md");

    let app = answer_as_app(&setup);
    let answer = setup
        .tools
        .create_file("claude", &s(&plan), "# Plan\n")
        .expect("create");
    assert_eq!(answer, "Angelegt.");
    assert!(app.join().expect("app").expect("change").direct);
    assert_eq!(fs::read_to_string(&plan).expect("read"), "# Plan\n");

    let app = answer_as_app(&setup);
    let einleitung = setup.notes.join("Einleitung.md");
    let answer = setup
        .tools
        .rename_file("claude", &s(&setup.a()), &s(&einleitung))
        .expect("rename");
    assert_eq!(answer, "Umbenannt.");
    assert!(app.join().expect("app").expect("change").direct);
    assert!(einleitung.exists() && !setup.a().exists());
    assert_eq!(
        fs::read_to_string(setup.notes.join("c.md")).expect("read"),
        "Siehe [A](Einleitung.md).\n"
    );

    // Only upper and lower case: a rename of its own, not the same path.
    let app = answer_as_app(&setup);
    let lower = setup.notes.join("einleitung.md");
    let answer = setup
        .tools
        .rename_file("claude", &s(&einleitung), &s(&lower))
        .expect("case");
    assert_eq!(answer, "Umbenannt.");
    assert!(app.join().expect("app").is_some());
    let names: Vec<String> = fs::read_dir(&setup.notes)
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"einleitung.md".to_owned()), "{names:?}");
    let einleitung = lower;

    // A target folder that does not exist is refused before the app.
    let err = setup
        .tools
        .rename_file(
            "claude",
            &s(&einleitung),
            &s(&setup.notes.join("fehlt/x.md")),
        )
        .expect_err("no folder");
    assert!(err.contains("nicht erlaubt"), "{err}");
    assert!(setup.tools.files.list().is_empty());

    // Taken paths are refused before the app.
    let err = setup
        .tools
        .create_file("claude", &s(&plan), "x")
        .expect_err("taken");
    assert!(err.contains("gibt es schon"), "{err}");
    assert!(setup.tools.files.list().is_empty());
}

#[test]
fn a_direct_change_without_answer_runs_out_of_time() {
    let mut setup = Setup::new(&[("notizen", McpRight::Manage)]);
    setup.tools.answer_timeout = Duration::from_millis(50);
    setup.open_workspace();
    let err = setup
        .tools
        .create_file("claude", &s(&setup.notes.join("Plan.md")), "x")
        .expect_err("no app");
    assert!(err.contains("nicht rechtzeitig"), "{err}");
    assert!(err.contains("wartet dort noch"), "{err}");
    // The change stays for the app.
    let list = setup.tools.files.list();
    assert_eq!(list.len(), 1);
    assert!(list[0].direct);
}

#[test]
fn a_folder_with_a_locked_folder_below_is_not_renamed() {
    let setup = Setup::new(&[
        ("notizen", McpRight::Manage),
        ("notizen/projekt/geheim", McpRight::None),
    ]);
    fs::create_dir_all(setup.notes.join("projekt/geheim")).expect("dirs");
    fs::write(setup.notes.join("projekt/geheim/x.md"), "x").expect("write");
    setup.open_workspace();
    let err = setup
        .tools
        .rename_file(
            "claude",
            &s(&setup.notes.join("projekt")),
            &s(&setup.notes.join("archiv")),
        )
        .expect_err("locked below");
    assert!(err.contains("(too-low)"), "{err}");
    assert!(err.contains("geheim"), "{err}");
    assert!(setup.tools.files.list().is_empty());
    assert!(setup.notes.join("projekt").exists());
}

#[test]
fn links_in_files_only_readable_make_it_a_suggestion() {
    let setup = Setup::new(&[
        ("notizen", McpRight::Manage),
        ("notizen/lesen", McpRight::Read),
    ]);
    fs::create_dir_all(setup.notes.join("lesen")).expect("dir");
    fs::write(setup.notes.join("lesen/c.md"), "Siehe [A](../a.md).\n").expect("write");
    setup.open_workspace();
    let answer = setup
        .tools
        .rename_file("claude", &s(&setup.a()), &s(&setup.notes.join("neu.md")))
        .expect("rename");
    assert!(answer.starts_with("Vorschlag"), "{answer}");
    let list = setup.tools.files.list();
    assert_eq!(list.len(), 1);
    assert!(!list[0].direct);
    assert!(setup.a().exists());
}

#[test]
fn paths_outside_the_folder_and_the_same_path_are_refused() {
    let setup = Setup::new(&[("", McpRight::Manage)]);
    setup.open_workspace();
    let outside = setup.notes.parent().expect("parent").join("draussen.md");
    let err = setup
        .tools
        .create_file("claude", &s(&outside), "x")
        .expect_err("outside");
    assert!(err.contains("nicht im geöffneten Ordner"), "{err}");
    let err = setup
        .tools
        .rename_file("claude", &s(&setup.a()), &s(&outside))
        .expect_err("outside");
    assert!(err.contains("nicht im geöffneten Ordner"), "{err}");
    let err = setup
        .tools
        .rename_file("claude", &s(&setup.a()), &s(&setup.a()))
        .expect_err("same");
    assert!(err.contains("gleich"), "{err}");
    let err = setup
        .tools
        .rename_file("claude", &s(&setup.a()), &s(&setup.notes))
        .expect_err("root");
    assert!(err.contains("Ordner selbst"), "{err}");
    let err = setup
        .tools
        .create_file("claude", &s(&setup.notes.join("neu.txt")), "x")
        .expect_err("no markdown");
    assert!(err.contains("Markdown"), "{err}");
    assert!(setup.tools.files.list().is_empty());
}
