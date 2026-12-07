//! Rights of agents per folder (`docs/konzept.md`, section MCP-Server).
//!
//! A folder gets the right of the nearest folder above it (or itself) with
//! an entry in `[mcp.folders]`; without one it is locked. The folders of
//! the app are always locked, their parent folders for everything above
//! reading. The same holds for the folders of the sister app Amiscara Edit
//! next to them ([`SISTER_NAMES`]). Paths are compared after resolving
//! symbolic links and `..`.
//!
//! An entry grants only for exactly the same names as on disk. Locking
//! (folders of the app, entries with `none`) also holds for names that
//! differ only in Unicode form or, on the Mac and on Windows, in case:
//! such a folder created later may be the same one.
//!
//! The rules of the AI per folder (`[ai.folders]`) hold for agents too: a
//! folder with „Keine KI“ or „Nur lokal“ is locked even where an entry
//! grants access, since the app cannot tell whether an agent runs locally.

use std::fs;
use std::path::{Component, Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use writer_core::{AiFolder, AiRule, McpFolder, McpRight, SettingsError};

/// Names of the folders of the sister app Amiscara Edit, which lie next to
/// those of this app: `~/.config/amiscara-edit` and
/// `~/Library/Application Support` and `~/Library/Caches` with
/// `net.staude.amiscara.edit`. Its settings and log are as private as ours,
/// so each name is locked next to each folder of the app.
const SISTER_NAMES: [&str; 2] = ["amiscara-edit", "net.staude.amiscara.edit"];

/// The three folders of the app (configuration, data, cache), passed by
/// the shell. Agents never get access to them, nor to the folders of the
/// sister app next to them ([`SISTER_NAMES`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppFolders {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

/// Result of [`Rights::check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// The access is allowed by the entry for the folder `rule`.
    Allowed { granted: McpRight, rule: String },
    /// The access is denied.
    Denied(Denial),
}

impl Access {
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Why an access is denied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denial {
    /// The path lies in a folder of the app, or above one and the access
    /// needs more than reading.
    AppFolder,
    /// The path is relative or holds `..` below a missing folder.
    InvalidPath,
    /// No folder above the path has an entry.
    NoRule,
    /// The entry for the folder `rule` grants less than needed, or the
    /// access asked for no right at all.
    TooLow { granted: McpRight, rule: String },
    /// The access could not be written to the log (see
    /// [`crate::check_and_log`]).
    LogFailed,
    /// The rule of the AI for the folder (`[ai.folders]`) is „Keine KI“
    /// or „Nur lokal“.
    AiRule(AiRule),
}

impl Denial {
    /// Short code for the log.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::AppFolder => "app-folder",
            Self::InvalidPath => "invalid-path",
            Self::NoRule => "no-rule",
            Self::TooLow { .. } => "too-low",
            Self::LogFailed => "log-failed",
            Self::AiRule(_) => "ai-rule",
        }
    }
}

/// A path split into comparable components.
type Key = Vec<String>;

#[derive(Debug, Clone)]
struct Rule {
    key: Key,
    right: McpRight,
    /// Path as written in the settings.
    path: String,
}

/// The rights of agents, built from `[mcp.folders]`. Built once per
/// check or after a change of the settings; folders created or removed
/// later are not seen.
#[derive(Debug, Clone)]
pub struct Rights {
    rules: Vec<Rule>,
    app: Vec<Key>,
    /// Rules of the AI per folder: locking ones also for missing folders,
    /// „Alle Anbieter“ only for existing ones.
    ai: Vec<(Key, AiRule)>,
}

impl Rights {
    /// Reads `[mcp.folders]` and `[ai.folders]` from `settings.toml` in
    /// `config_dir`.
    ///
    /// # Errors
    ///
    /// As [`writer_core::load_mcp_folders`] and [`writer_core::load_ai`]; the
    /// caller then locks every folder.
    pub fn load(config_dir: &Path, app: &AppFolders) -> Result<Self, SettingsError> {
        let folders = writer_core::load_mcp_folders(config_dir)?;
        let ai = writer_core::load_ai(config_dir)?.folders;
        Ok(Self::new(folders, app).with_ai(ai))
    }

    /// Rights from `folders`. A granting entry whose folder does not exist
    /// (moved, renamed, on a missing volume) counts as no entry; an entry
    /// with `none` locks its path also while the folder is missing.
    #[must_use]
    pub fn new(folders: Vec<McpFolder>, app: &AppFolders) -> Self {
        let rules = folders
            .into_iter()
            .filter_map(|folder| {
                let path = Path::new(&folder.path);
                let key = if folder.right == McpRight::None {
                    lock_key(path)
                } else {
                    let canonical = fs::canonicalize(path).ok()?;
                    if !canonical.is_dir() {
                        return None;
                    }
                    exact(&canonical)
                };
                Some(Rule {
                    key,
                    right: folder.right,
                    path: folder.path,
                })
            })
            .collect();
        let own = [&app.config, &app.data, &app.cache];
        let sister = own
            .iter()
            .filter_map(|folder| folder.parent())
            .flat_map(|parent| SISTER_NAMES.into_iter().map(move |name| parent.join(name)));
        let app = own
            .iter()
            .map(|folder| folder.to_path_buf())
            .chain(sister)
            .flat_map(|folder| app_keys(&folder))
            .collect();
        Self {
            rules,
            app,
            ai: Vec::new(),
        }
    }

    /// The same rights, also bound by the rules of the AI per folder:
    /// „Keine KI“ and „Nur lokal“ lock a folder for agents.
    ///
    /// Locking rules compare like locking entries of `[mcp.folders]`
    /// (Unicode form and, on the Mac and on Windows, case ignored) and
    /// hold also while their folder is missing, so a document still open
    /// at such a path stays locked as for the AI itself. „Alle Anbieter“
    /// opens again only for the exact names of an existing folder, which
    /// is stricter than the AI in the editor.
    #[must_use]
    pub fn with_ai(self, folders: Vec<AiFolder>) -> Self {
        let ai = folders
            .into_iter()
            .filter_map(|folder| {
                if folder.rule != AiRule::All {
                    return Some((lock_key(Path::new(&folder.path)), folder.rule));
                }
                let canonical = fs::canonicalize(&folder.path).ok()?;
                canonical.is_dir().then(|| (exact(&canonical), folder.rule))
            })
            .collect();
        Self { ai, ..self }
    }

    /// The rule of the AI for a normalized path: that of the deepest
    /// folder holding it, the stricter one for two entries of the same
    /// folder; [`AiRule::All`] without one.
    fn ai_rule(&self, exact_key: &Key, folded_key: &Key) -> AiRule {
        self.ai
            .iter()
            .filter(|(key, rule)| {
                if *rule == AiRule::All {
                    exact_key.starts_with(key)
                } else {
                    folded_key.starts_with(key)
                }
            })
            .max_by_key(|(key, rule)| (key.len(), strictness(*rule)))
            .map_or(AiRule::All, |(_, rule)| *rule)
    }

    /// Whether an agent may access `path` with the right `needed`.
    ///
    /// Order: the path must be absolute and resolvable, must not lie in a
    /// folder of the app (nor above one, unless only reading), and the
    /// nearest folder with an entry must grant at least `needed`, and the
    /// rule of the AI for the path must be „Alle Anbieter“. `needed`
    /// [`McpRight::None`] is never allowed.
    #[must_use]
    pub fn check(&self, path: &Path, needed: McpRight) -> Access {
        let Some(path) = normalize(path) else {
            return Access::Denied(Denial::InvalidPath);
        };
        let (exact_key, folded_key) = (exact(&path), folded(&path));
        // Renaming or deleting a parent would move the app's folders away
        // or let an agent put its own settings in their place.
        if self.app.iter().any(|app| {
            folded_key.starts_with(app) || (needed > McpRight::Read && app.starts_with(&folded_key))
        }) {
            return Access::Denied(Denial::AppFolder);
        }
        // The longest matching entry; two entries for the same folder (one
        // through a symbolic link) give the lower right.
        let Some(rule) = self
            .rules
            .iter()
            .filter(|rule| {
                if rule.right == McpRight::None {
                    folded_key.starts_with(&rule.key)
                } else {
                    exact_key.starts_with(&rule.key)
                }
            })
            .min_by(|a, b| b.key.len().cmp(&a.key.len()).then(a.right.cmp(&b.right)))
        else {
            return Access::Denied(Denial::NoRule);
        };
        if rule.right == McpRight::None || needed == McpRight::None || rule.right < needed {
            return Access::Denied(Denial::TooLow {
                granted: rule.right,
                rule: rule.path.clone(),
            });
        }
        let ai = self.ai_rule(&exact_key, &folded_key);
        if ai != AiRule::All {
            return Access::Denied(Denial::AiRule(ai));
        }
        Access::Allowed {
            granted: rule.right,
            rule: rule.path.clone(),
        }
    }

    /// Like [`Rights::check`] for a folder with everything below it, for
    /// moving it as a whole: also denied if an entry for a folder below
    /// `path` grants less than `needed` ([`Denial::TooLow`]) or a rule of
    /// the AI below it locks ([`Denial::AiRule`]). Moving such a folder
    /// would take locked files along.
    #[must_use]
    pub fn check_tree(&self, path: &Path, needed: McpRight) -> Access {
        let access = self.check(path, needed);
        if !access.is_allowed() {
            return access;
        }
        let Some(path) = normalize(path) else {
            return Access::Denied(Denial::InvalidPath);
        };
        let (exact_key, folded_key) = (exact(&path), folded(&path));
        let below = |key: &Key, own: &Key| key.len() > own.len() && key.starts_with(own);
        let lower = self.rules.iter().find(|rule| {
            let own = if rule.right == McpRight::None {
                &folded_key
            } else {
                &exact_key
            };
            below(&rule.key, own) && (rule.right == McpRight::None || rule.right < needed)
        });
        if let Some(rule) = lower {
            return Access::Denied(Denial::TooLow {
                granted: rule.right,
                rule: rule.path.clone(),
            });
        }
        if let Some((_, rule)) = self
            .ai
            .iter()
            .find(|(key, rule)| *rule != AiRule::All && below(key, &folded_key))
        {
            return Access::Denied(Denial::AiRule(*rule));
        }
        access
    }
}

/// Order of the rules of the AI, the narrowest last.
fn strictness(rule: AiRule) -> u8 {
    match rule {
        AiRule::All => 0,
        AiRule::Local => 1,
        AiRule::None => 2,
    }
}

/// Resolves `path` without needing it to exist: the longest existing
/// ancestor through `fs::canonicalize` (symbolic links, `..`), the rest
/// must be plain names. `None` for a relative path, for `..` or `.` below
/// a missing folder and for a dangling symbolic link.
#[must_use]
pub fn normalize(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let (base, rest) = path
        .ancestors()
        .find_map(|ancestor| Some((fs::canonicalize(ancestor).ok()?, ancestor)))?;
    let rest = path.strip_prefix(rest).ok()?;
    let mut components = rest.components().peekable();
    if let Some(first) = components.peek() {
        // Exists but cannot be resolved: a dangling symbolic link could
        // create its target anywhere.
        if fs::symlink_metadata(base.join(first.as_os_str())).is_ok() {
            return None;
        }
    }
    let mut out = base;
    for component in components {
        match component {
            Component::Normal(name) => out.push(name),
            _ => return None,
        }
    }
    mac_alias(out)
}

/// On the Mac, the same file has more than one path: `/.vol/<dev>/<ino>`,
/// `/.nofollow`, `/.resolve` and the firmlinked `/System/Volumes/Data`
/// are refused.
fn mac_alias(path: PathBuf) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Some(path);
    }
    let key = folded(&path);
    let refused = ["/.vol", "/.nofollow", "/.resolve", MAC_DATA_VOLUME]
        .into_iter()
        .any(|prefix| key.starts_with(&folded(Path::new(prefix))));
    (!refused).then_some(path)
}

/// Firmlinked data volume of the Mac, the same files as under `/`.
const MAC_DATA_VOLUME: &str = "/System/Volumes/Data";

/// `path` with the data volume of the Mac mapped to `/`, the form
/// [`Rights::check`] compares with. Unchanged elsewhere.
fn unalias(path: &Path) -> PathBuf {
    if !cfg!(target_os = "macos") {
        return path.to_path_buf();
    }
    let data = folded(Path::new(MAC_DATA_VOLUME));
    let key = folded(path);
    if key.len() > data.len() && key.starts_with(&data) {
        let mut out = PathBuf::from("/");
        out.extend(path.components().skip(data.len()));
        out
    } else {
        path.to_path_buf()
    }
}

/// Key that locks `path`: in the form `check` uses, resolved as far as it
/// exists, folded.
fn lock_key(path: &Path) -> Key {
    let path = unalias(path);
    let resolved = normalize(&path).unwrap_or(path);
    folded(&unalias(&resolved))
}

/// Keys that lock a folder of the app: the path as given and resolved,
/// every hop of a link chain at it (also into nothing), and the same for
/// links directly inside it (such as a `settings.toml` from a dotfiles
/// folder).
fn app_keys(folder: &Path) -> Vec<Key> {
    let mut paths = vec![folder.to_path_buf()];
    paths.extend(normalize(folder));
    paths.extend(link_chain(folder));
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.filter_map(Result::ok) {
            paths.extend(link_chain(&entry.path()));
        }
    }
    paths
        .iter()
        .flat_map(|path| [folded(&unalias(path)), lock_key(path)])
        .collect()
}

/// Every hop of a chain of symbolic links starting at `path`, each
/// resolved as far as it exists; empty if `path` is no link.
fn link_chain(path: &Path) -> Vec<PathBuf> {
    let mut hops = Vec::new();
    let mut current = path.to_path_buf();
    // Like the system, give up after a number of hops (a loop).
    for _ in 0..32 {
        let Ok(target) = fs::read_link(&current) else {
            break;
        };
        let target = match current.parent() {
            Some(parent) if target.is_relative() => parent.join(target),
            _ => target,
        };
        hops.extend(normalize(&target));
        hops.extend(fs::canonicalize(&target).ok());
        hops.push(target.clone());
        current = target;
    }
    hops
}

/// Components of a normalized path as they are, for granting.
fn exact(path: &Path) -> Key {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect()
}

/// Components in NFC, on the Mac and on Windows also lowercase (their
/// usual file systems ignore case), for locking.
fn folded(path: &Path) -> Key {
    path.components()
        .map(|component| {
            let text: String = component.as_os_str().to_string_lossy().nfc().collect();
            if cfg!(any(target_os = "macos", windows)) {
                text.to_lowercase()
            } else {
                text
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Access, AppFolders, Denial, Rights, normalize};
    use std::fs;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;
    use writer_core::{AiFolder, AiRule, McpFolder, McpRight};

    struct Setup {
        _dir: TempDir,
        root: PathBuf,
        app: AppFolders,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().expect("temp dir");
        // Canonical, so the expected paths match (on the Mac /var is a link).
        let root = fs::canonicalize(dir.path()).expect("canonical");
        for sub in ["notizen/privat", "notizen/offen", "config", "data", "cache"] {
            fs::create_dir_all(root.join(sub)).expect("dir");
        }
        let app = AppFolders {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
        };
        Setup {
            _dir: dir,
            root,
            app,
        }
    }

    fn folder(path: &Path, right: McpRight) -> McpFolder {
        McpFolder {
            path: path.to_string_lossy().into_owned(),
            right,
        }
    }

    fn allowed(access: &Access) -> Option<McpRight> {
        match access {
            Access::Allowed { granted, .. } => Some(*granted),
            Access::Denied(_) => None,
        }
    }

    #[test]
    fn check_tree_sees_lower_rights_below_the_folder() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let manage = folder(&notizen, McpRight::Manage);
        let rights = Rights::new(vec![manage.clone()], &s.app);
        assert_eq!(
            allowed(&rights.check_tree(&notizen, McpRight::Manage)),
            Some(McpRight::Manage)
        );

        // A subfolder with less or none denies the whole folder.
        for lower in [McpRight::None, McpRight::Read, McpRight::Write] {
            let rights = Rights::new(
                vec![manage.clone(), folder(&notizen.join("privat"), lower)],
                &s.app,
            );
            assert!(rights.check(&notizen, McpRight::Manage).is_allowed());
            assert_eq!(
                rights.check_tree(&notizen, McpRight::Manage),
                Access::Denied(Denial::TooLow {
                    granted: lower,
                    rule: notizen.join("privat").to_string_lossy().into_owned()
                }),
                "{lower:?}"
            );
            // The subfolder itself is no folder below itself, a sibling
            // is free.
            assert!(
                rights
                    .check_tree(&notizen.join("offen"), McpRight::Manage)
                    .is_allowed()
            );
        }

        // As much or more below is fine.
        let rights = Rights::new(
            vec![
                folder(&notizen, McpRight::Suggest),
                folder(&notizen.join("privat"), McpRight::Manage),
            ],
            &s.app,
        );
        assert!(rights.check_tree(&notizen, McpRight::Suggest).is_allowed());

        // A locking rule of the AI below the folder denies it too.
        let rights = Rights::new(vec![manage], &s.app).with_ai(vec![AiFolder {
            path: notizen.join("privat").to_string_lossy().into_owned(),
            rule: AiRule::None,
        }]);
        assert_eq!(
            rights.check_tree(&notizen, McpRight::Suggest),
            Access::Denied(Denial::AiRule(AiRule::None))
        );
    }

    #[test]
    fn subfolders_inherit_the_nearest_entry() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(
            vec![
                folder(&notizen, McpRight::Suggest),
                folder(&notizen.join("privat"), McpRight::None),
            ],
            &s.app,
        );
        let file = notizen.join("offen/a.md");
        assert_eq!(
            rights.check(&file, McpRight::Read),
            Access::Allowed {
                granted: McpRight::Suggest,
                rule: notizen.to_string_lossy().into_owned()
            }
        );
        assert!(rights.check(&file, McpRight::Suggest).is_allowed());
        assert!(matches!(
            rights.check(&file, McpRight::Write),
            Access::Denied(Denial::TooLow {
                granted: McpRight::Suggest,
                ..
            })
        ));
        // A subfolder with "none" locks it, even below the shared folder.
        assert!(matches!(
            rights.check(&notizen.join("privat/b.md"), McpRight::Read),
            Access::Denied(Denial::TooLow {
                granted: McpRight::None,
                ..
            })
        ));
        // The folder itself counts as inside.
        assert!(rights.check(&notizen, McpRight::Read).is_allowed());
    }

    #[test]
    fn a_locked_folder_can_share_a_subfolder_again() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(
            vec![
                folder(&notizen.join("offen"), McpRight::Manage),
                folder(&notizen, McpRight::None),
            ],
            &s.app,
        );
        assert_eq!(
            allowed(&rights.check(&notizen.join("offen/x.md"), McpRight::Manage)),
            Some(McpRight::Manage)
        );
        assert!(
            !rights
                .check(&notizen.join("y.md"), McpRight::Read)
                .is_allowed()
        );
    }

    #[test]
    fn without_entry_everything_is_locked() {
        let s = setup();
        let rights = Rights::new(
            vec![folder(&s.root.join("notizen"), McpRight::Read)],
            &s.app,
        );
        assert_eq!(
            rights.check(&s.root.join("anderes/a.md"), McpRight::Read),
            Access::Denied(Denial::NoRule)
        );
        // A sibling with the same prefix in its name is no subfolder.
        fs::create_dir_all(s.root.join("notizen-alt")).expect("dir");
        assert_eq!(
            rights.check(&s.root.join("notizen-alt/a.md"), McpRight::Read),
            Access::Denied(Denial::NoRule)
        );
        assert_eq!(
            Rights::new(Vec::new(), &s.app).check(&s.root.join("notizen"), McpRight::Read),
            Access::Denied(Denial::NoRule)
        );
    }

    #[test]
    fn needing_no_right_is_never_allowed() {
        let s = setup();
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &s.app);
        assert!(matches!(
            rights.check(&s.root.join("notizen"), McpRight::None),
            Access::Denied(Denial::TooLow { .. })
        ));
    }

    #[test]
    fn app_folders_are_always_locked() {
        let s = setup();
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &s.app);
        for path in [
            s.app.config.join("settings.toml"),
            s.app.data.join("mcp-log/2026-11-10.jsonl"),
            s.app.cache.clone(),
            // `..` out of a shared folder into the app.
            s.root.join("notizen/../config/settings.toml"),
        ] {
            assert_eq!(
                rights.check(&path, McpRight::Read),
                Access::Denied(Denial::AppFolder),
                "{}",
                path.display()
            );
        }
        // Even when the configuration folder has an entry of its own.
        let rights = Rights::new(vec![folder(&s.app.config, McpRight::Manage)], &s.app);
        assert_eq!(
            rights.check(&s.app.config.join("x"), McpRight::Read),
            Access::Denied(Denial::AppFolder)
        );
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_resolved() {
        let s = setup();
        let notizen = s.root.join("notizen");
        std::os::unix::fs::symlink(&s.app.config, notizen.join("einstellungen")).expect("link");
        std::os::unix::fs::symlink(notizen.join("privat"), s.root.join("abkuerzung"))
            .expect("link");
        let rights = Rights::new(
            vec![
                folder(&notizen, McpRight::Write),
                folder(&notizen.join("privat"), McpRight::None),
                folder(&s.root.join("abkuerzung"), McpRight::Write),
            ],
            &s.app,
        );
        assert_eq!(
            rights.check(&notizen.join("einstellungen/settings.toml"), McpRight::Read),
            Access::Denied(Denial::AppFolder)
        );
        // "abkuerzung" and "privat" are the same folder: the lower right wins.
        assert!(matches!(
            rights.check(&s.root.join("abkuerzung/a.md"), McpRight::Read),
            Access::Denied(Denial::TooLow {
                granted: McpRight::None,
                ..
            })
        ));
        // A dangling link may not be followed into a missing file.
        std::os::unix::fs::symlink(s.app.config.join("neu.toml"), notizen.join("falle"))
            .expect("link");
        assert_eq!(
            rights.check(&notizen.join("falle"), McpRight::Write),
            Access::Denied(Denial::InvalidPath)
        );
    }

    #[test]
    fn new_files_and_folders_take_the_right_of_their_parent() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(vec![folder(&notizen, McpRight::Manage)], &s.app);
        assert!(
            rights
                .check(&notizen.join("neu/tiefer/datei.md"), McpRight::Manage)
                .is_allowed()
        );
        // `..` below a missing folder cannot be resolved.
        assert_eq!(
            rights.check(&notizen.join("neu/../../x.md"), McpRight::Read),
            Access::Denied(Denial::InvalidPath)
        );
    }

    #[test]
    fn relative_paths_are_invalid() {
        let s = setup();
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &s.app);
        assert_eq!(
            rights.check(Path::new("notizen/a.md"), McpRight::Read),
            Access::Denied(Denial::InvalidPath)
        );
        assert_eq!(normalize(Path::new("a")), None);
    }

    #[test]
    fn missing_entry_folder_counts_as_no_entry() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(
            vec![
                folder(&notizen, McpRight::Read),
                folder(&notizen.join("weg"), McpRight::Manage),
            ],
            &s.app,
        );
        // Not the missing "weg" with Manage, but "notizen" with Read.
        assert_eq!(
            allowed(&rights.check(&notizen.join("weg/a.md"), McpRight::Read)),
            Some(McpRight::Read)
        );
        assert!(
            !rights
                .check(&notizen.join("weg/a.md"), McpRight::Write)
                .is_allowed()
        );
    }

    #[test]
    fn unicode_forms_grant_only_where_the_file_system_agrees() {
        let s = setup();
        // Folder on disk in NFD ("Bücher" with combining diaeresis).
        let nfd = s.root.join("Bu\u{0308}cher");
        fs::create_dir_all(&nfd).expect("dir");
        let rights = Rights::new(vec![folder(&nfd, McpRight::Read)], &s.app);
        // The agent sends NFC. On the Mac that is the same folder on disk;
        // elsewhere it would be a new sibling, which the entry does not cover.
        let nfc = s.root.join("B\u{00FC}cher/a.md");
        let access = rights.check(&nfc, McpRight::Read);
        if cfg!(target_os = "macos") {
            assert!(access.is_allowed(), "{access:?}");
        } else {
            assert_eq!(access, Access::Denied(Denial::NoRule));
        }
    }

    #[test]
    fn folders_of_the_sister_app_are_locked_too() {
        let s = setup();
        // Created like Amiscara Edit does, next to the folders of this app.
        for name in ["amiscara-edit", "net.staude.amiscara.edit"] {
            fs::create_dir_all(s.root.join(name)).expect("dir");
            fs::write(s.root.join(name).join("settings.toml"), "").expect("file");
        }
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &s.app);
        for name in ["amiscara-edit", "net.staude.amiscara.edit"] {
            for (path, needed) in [
                (s.root.join(name).join("settings.toml"), McpRight::Read),
                (
                    s.root.join(name).join("mcp-log/2026-11-10.jsonl"),
                    McpRight::Read,
                ),
                // Renaming it as a workspace.
                (s.root.join(name), McpRight::Manage),
            ] {
                assert_eq!(
                    rights.check(&path, needed),
                    Access::Denied(Denial::AppFolder),
                    "{}",
                    path.display()
                );
            }
        }
        // Also while missing, and in another case on the Mac and Windows.
        let rights = Rights::new(
            vec![folder(&s.root, McpRight::Manage)],
            &AppFolders {
                config: s.root.join("leer/config"),
                ..s.app.clone()
            },
        );
        assert_eq!(
            rights.check(
                &s.root.join("leer/amiscara-edit/settings.toml"),
                McpRight::Read
            ),
            Access::Denied(Denial::AppFolder)
        );
        if cfg!(any(target_os = "macos", windows)) {
            assert_eq!(
                rights.check(&s.root.join("Amiscara-Edit/settings.toml"), McpRight::Read),
                Access::Denied(Denial::AppFolder)
            );
        }
        // Other folders next to it stay open.
        assert!(
            rights
                .check(&s.root.join("notizen/offen"), McpRight::Manage)
                .is_allowed()
        );
    }

    #[test]
    fn parents_of_app_folders_may_only_be_read() {
        let s = setup();
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &s.app);
        // Renaming the parent would move the configuration away.
        assert_eq!(
            rights.check(&s.root, McpRight::Manage),
            Access::Denied(Denial::AppFolder)
        );
        assert_eq!(
            rights.check(&s.root, McpRight::Suggest),
            Access::Denied(Denial::AppFolder)
        );
        assert!(rights.check(&s.root, McpRight::Read).is_allowed());
        assert!(
            rights
                .check(&s.root.join("notizen"), McpRight::Manage)
                .is_allowed()
        );
        // A missing app folder below a missing parent is protected as well.
        let app = AppFolders {
            config: s.root.join("neu/config"),
            ..s.app.clone()
        };
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &app);
        assert_eq!(
            rights.check(&s.root.join("neu"), McpRight::Manage),
            Access::Denied(Denial::AppFolder)
        );
    }

    #[cfg(unix)]
    #[test]
    fn linked_app_folders_lock_both_sides() {
        let s = setup();
        let dotfiles = s.root.join("dotfiles");
        fs::create_dir_all(dotfiles.join("config")).expect("dir");
        fs::write(dotfiles.join("settings.toml"), "").expect("write");
        let home = s.root.join("home");
        fs::create_dir_all(home.join(".config")).expect("dir");
        let config = home.join(".config/amiscara-writer");
        std::os::unix::fs::symlink(dotfiles.join("config"), &config).expect("link");
        std::os::unix::fs::symlink(
            dotfiles.join("settings.toml"),
            dotfiles.join("config/settings.toml"),
        )
        .expect("link");
        let app = AppFolders {
            config,
            ..s.app.clone()
        };
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &app);
        // The parent of the path the app uses may not be renamed.
        assert_eq!(
            rights.check(&home.join(".config"), McpRight::Manage),
            Access::Denied(Denial::AppFolder)
        );
        // The target of a linked settings file may not be written.
        assert_eq!(
            rights.check(&dotfiles.join("settings.toml"), McpRight::Write),
            Access::Denied(Denial::AppFolder)
        );
        // A dangling link as data folder locks its future target.
        let data = home.join("data");
        std::os::unix::fs::symlink(s.root.join("sync/data"), &data).expect("link");
        let app = AppFolders {
            data,
            ..s.app.clone()
        };
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &app);
        assert_eq!(
            rights.check(&s.root.join("sync/data/mcp-log/x.jsonl"), McpRight::Write),
            Access::Denied(Denial::AppFolder)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_alias_paths_are_refused() {
        let s = setup();
        let rights = Rights::new(vec![folder(Path::new("/"), McpRight::Read)], &s.app);
        for path in [
            PathBuf::from("/.vol/1/2/settings.toml"),
            Path::new("/System/Volumes/Data")
                .join(s.app.config.strip_prefix("/").expect("absolute"))
                .join("settings.toml"),
        ] {
            assert_eq!(
                rights.check(&path, McpRight::Read),
                Access::Denied(Denial::InvalidPath),
                "{}",
                path.display()
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn locks_given_on_the_data_volume_hold_for_slash_paths() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let on_data = |path: &Path| {
            Path::new("/System/Volumes/Data").join(path.strip_prefix("/").expect("absolute"))
        };
        let rights = Rights::new(
            vec![
                folder(&notizen, McpRight::Manage),
                folder(&on_data(&notizen.join("geheim")), McpRight::None),
            ],
            &s.app,
        );
        assert!(
            !rights
                .check(&notizen.join("geheim/x.md"), McpRight::Read)
                .is_allowed()
        );
        // A link of the app pointing into the data volume locks its target.
        let home = s.root.join("home");
        fs::create_dir_all(&home).expect("dir");
        std::os::unix::fs::symlink(on_data(&s.root.join("sync/cache")), home.join("cache"))
            .expect("link");
        let app = AppFolders {
            cache: home.join("cache"),
            ..s.app.clone()
        };
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &app);
        assert_eq!(
            rights.check(&s.root.join("sync/cache/x"), McpRight::Write),
            Access::Denied(Denial::AppFolder)
        );
        assert_eq!(
            rights.check(Path::new("/.VOL/1/2"), McpRight::Read),
            Access::Denied(Denial::InvalidPath)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_chain_locks_every_hop() {
        let s = setup();
        let home = s.root.join("home");
        fs::create_dir_all(&home).expect("dir");
        std::os::unix::fs::symlink(s.root.join("zwischen"), home.join("data")).expect("link");
        std::os::unix::fs::symlink(s.root.join("sync/data"), s.root.join("zwischen"))
            .expect("link");
        let app = AppFolders {
            data: home.join("data"),
            ..s.app.clone()
        };
        let rights = Rights::new(vec![folder(&s.root, McpRight::Manage)], &app);
        assert_eq!(
            rights.check(&s.root.join("sync/data/x"), McpRight::Write),
            Access::Denied(Denial::AppFolder)
        );
    }

    #[test]
    fn a_locking_entry_holds_while_its_folder_is_missing() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(
            vec![
                folder(&notizen, McpRight::Manage),
                folder(&notizen.join("geheim"), McpRight::None),
            ],
            &s.app,
        );
        assert!(matches!(
            rights.check(&notizen.join("geheim/x.md"), McpRight::Manage),
            Access::Denied(Denial::TooLow {
                granted: McpRight::None,
                ..
            })
        ));
        if cfg!(any(target_os = "macos", windows)) {
            assert!(
                !rights
                    .check(&notizen.join("GEHEIM/x.md"), McpRight::Manage)
                    .is_allowed()
            );
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn case_does_not_matter_on_mac_and_windows() {
        let s = setup();
        let rights = Rights::new(
            vec![folder(&s.root.join("notizen"), McpRight::Read)],
            &s.app,
        );
        assert!(
            rights
                .check(&s.root.join("NOTIZEN/A.md"), McpRight::Read)
                .is_allowed()
        );
        assert_eq!(
            rights.check(&s.root.join("CONFIG/settings.toml"), McpRight::Read),
            Access::Denied(Denial::AppFolder)
        );
    }

    #[test]
    fn load_reads_the_settings() {
        let s = setup();
        let notizen = s.root.join("notizen");
        writer_core::save_mcp_folders(&s.app.config, &[folder(&notizen, McpRight::Write)])
            .expect("save");
        let rights = Rights::load(&s.app.config, &s.app).expect("load");
        assert!(
            rights
                .check(&notizen.join("a.md"), McpRight::Write)
                .is_allowed()
        );
        fs::write(
            s.app.config.join("settings.toml"),
            "[mcp.folders]\n\"/a\" = 1\n",
        )
        .expect("write");
        assert!(Rights::load(&s.app.config, &s.app).is_err());
    }

    fn ai(path: &Path, rule: AiRule) -> AiFolder {
        AiFolder {
            path: path.to_string_lossy().into_owned(),
            rule,
        }
    }

    #[test]
    fn ai_rules_lock_folders_for_agents() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(vec![folder(&notizen, McpRight::Suggest)], &s.app).with_ai(vec![
            ai(&notizen.join("privat"), AiRule::None),
            ai(&notizen.join("offen"), AiRule::Local),
        ]);
        assert!(
            rights
                .check(&notizen.join("a.md"), McpRight::Read)
                .is_allowed()
        );
        assert_eq!(
            rights.check(&notizen.join("privat/b.md"), McpRight::Read),
            Access::Denied(Denial::AiRule(AiRule::None))
        );
        assert_eq!(
            rights.check(&notizen.join("offen/c.md"), McpRight::Suggest),
            Access::Denied(Denial::AiRule(AiRule::Local))
        );
        assert_eq!(Denial::AiRule(AiRule::None).code(), "ai-rule");
        // The rights of agents come first: no entry stays "no-rule".
        assert_eq!(
            rights.check(&s.root.join("anderswo.md"), McpRight::Read),
            Access::Denied(Denial::NoRule)
        );
    }

    #[test]
    fn ai_rules_lock_other_spellings_and_missing_folders() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let umlaut = notizen.join("M\u{fc}ller");
        fs::create_dir_all(&umlaut).expect("dir");
        let rights = Rights::new(vec![folder(&notizen, McpRight::Read)], &s.app).with_ai(vec![
            ai(&umlaut, AiRule::None),
            ai(&notizen.join("fehlt"), AiRule::None),
        ]);
        // The same folder written in NFD.
        let nfd = notizen.join("Mu\u{308}ller/a.md");
        assert_eq!(
            rights.check(&nfd, McpRight::Read),
            Access::Denied(Denial::AiRule(AiRule::None))
        );
        if cfg!(any(target_os = "macos", windows)) {
            assert_eq!(
                rights.check(&notizen.join("M\u{dc}LLER/a.md"), McpRight::Read),
                Access::Denied(Denial::AiRule(AiRule::None))
            );
        }
        // A locking rule holds while its folder is missing, as for the AI.
        assert_eq!(
            rights.check(&notizen.join("fehlt/a.md"), McpRight::Read),
            Access::Denied(Denial::AiRule(AiRule::None))
        );
        assert!(
            rights
                .check(&notizen.join("a.md"), McpRight::Read)
                .is_allowed()
        );
    }

    #[test]
    fn all_providers_below_a_locked_folder_allows_again() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let rights = Rights::new(vec![folder(&notizen, McpRight::Read)], &s.app).with_ai(vec![
            ai(&notizen, AiRule::None),
            ai(&notizen.join("offen"), AiRule::All),
        ]);
        assert!(matches!(
            rights.check(&notizen.join("privat/a.md"), McpRight::Read),
            Access::Denied(Denial::AiRule(AiRule::None))
        ));
        assert!(
            rights
                .check(&notizen.join("offen/a.md"), McpRight::Read)
                .is_allowed()
        );
    }

    #[test]
    fn without_ai_rules_nothing_changes() {
        let s = setup();
        let notizen = s.root.join("notizen");
        let plain = Rights::new(vec![folder(&notizen, McpRight::Write)], &s.app);
        let with = plain.clone().with_ai(Vec::new());
        for path in [notizen.join("a.md"), notizen.join("privat/b.md")] {
            for needed in [McpRight::Read, McpRight::Write, McpRight::Manage] {
                assert_eq!(plain.check(&path, needed), with.check(&path, needed));
            }
        }
    }

    #[test]
    fn load_reads_the_ai_rules() {
        let s = setup();
        let notizen = s.root.join("notizen");
        writer_core::save_mcp_folders(&s.app.config, &[folder(&notizen, McpRight::Read)])
            .expect("save");
        writer_core::save_ai_folders(&s.app.config, &[ai(&notizen.join("privat"), AiRule::None)])
            .expect("save");
        let rights = Rights::load(&s.app.config, &s.app).expect("load");
        assert!(
            rights
                .check(&notizen.join("a.md"), McpRight::Read)
                .is_allowed()
        );
        assert_eq!(
            rights.check(&notizen.join("privat/a.md"), McpRight::Read),
            Access::Denied(Denial::AiRule(AiRule::None))
        );
        // An invalid [ai] locks everything, as an invalid [mcp] does.
        fs::write(
            s.app.config.join("settings.toml"),
            format!(
                "[mcp.folders]\n\"{}\" = \"read\"\n[ai.folders]\n\"relativ\" = \"none\"\n",
                notizen.display()
            ),
        )
        .expect("write");
        assert!(Rights::load(&s.app.config, &s.app).is_err());
    }
}
