//! Settings of the app in `settings.toml` inside the configuration folder
//! (`docs/konzept.md`, section Ablage). The shell passes the folder; the
//! core knows no platform paths.
//!
//! The tables `[appearance]` (read and written by the app), `[images]`
//! and `[front_matter]` (only read, edited by hand), `[format]` (rules
//! edited by hand, the switch for formatting on save written by the app),
//! `[lint]` (rules edited by hand, also per folder, the switch for the
//! hints written by the app), `[export]` (path of Pandoc by hand,
//! profiles written by the app), `[mcp] port` (port of the MCP server, by
//! hand), `[mcp.folders]` (rights of agents per folder, written by the
//! app) and `[ai]` (providers, preview, rules per folder and the models of
//! the APIs written by the app, the path of Claude Code by hand). Saving keeps comments and all other entries
//! of the file as they are.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Item, Table, value};
use writer_markdown::{Bullet, FormatRules, HeadingStyle, LintRule, LintRules};

/// File name of the settings inside the configuration folder.
pub const SETTINGS_FILE: &str = "settings.toml";

const APPEARANCE: &str = "appearance";
const EXPORT: &str = "export";
const PROFILES: &str = "profiles";
const FORMAT: &str = "format";
const IMAGES: &str = "images";
const FRONT_MATTER: &str = "front_matter";
const LINT: &str = "lint";
const MCP: &str = "mcp";
const AI: &str = "ai";
const AI_PROVIDERS: &str = "providers";
const AI_PREVIEW: &str = "preview";
const AI_CLAUDE_CODE: &str = "claude-code";
/// Providers with a model of their own in `[ai.<id>] model`.
const AI_MODEL_PROVIDERS: [&str; 4] = ["anthropic", "openai", "ollama", "lm-studio"];
const AI_MODEL: &str = "model";
/// Providers with an address of their own, `[ai.<id>] url`.
const AI_URL_PROVIDERS: [&str; 2] = ["ollama", "lm-studio"];
const AI_URL: &str = "url";
/// Subtable of rules per folder, in `[mcp]` and `[ai]`.
const FOLDERS: &str = "folders";
const MCP_PORT: &str = "port";

/// Error while reading or writing the settings or a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// A file could not be read (no permission, not UTF-8, unknown theme, ...).
    Read(String),
    /// A file could not be written.
    Write(String),
    /// `settings.toml` is not valid TOML.
    Invalid(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(message) => {
                write!(
                    f,
                    "Die Einstellungen konnten nicht gelesen werden: {message}"
                )
            }
            Self::Write(message) => {
                write!(
                    f,
                    "Die Einstellungen konnten nicht gesichert werden: {message}"
                )
            }
            Self::Invalid(message) => {
                write!(f, "settings.toml ist ungültig: {message}")
            }
        }
    }
}

impl std::error::Error for SettingsError {}

/// Chosen themes: one per area (editor, preview) and system appearance.
/// The values are theme IDs (see [`crate::themes`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub editor_light: String,
    pub editor_dark: String,
    pub preview_light: String,
    pub preview_dark: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            editor_light: crate::themes::LIGHT.to_owned(),
            editor_dark: crate::themes::DARK.to_owned(),
            preview_light: crate::themes::LIGHT.to_owned(),
            preview_dark: crate::themes::DARK.to_owned(),
        }
    }
}

impl Appearance {
    fn keys(&self) -> [(&'static str, &str); 4] {
        [
            ("editor_light", &self.editor_light),
            ("editor_dark", &self.editor_dark),
            ("preview_light", &self.preview_light),
            ("preview_dark", &self.preview_dark),
        ]
    }
}

/// Reads `settings.toml` as text; `None` if it does not exist.
fn read_settings(config_dir: &Path) -> Result<Option<String>, SettingsError> {
    match fs::read(config_dir.join(SETTINGS_FILE)) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| SettingsError::Invalid("nicht in UTF-8 kodiert".to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(SettingsError::Read(e.to_string())),
    }
}

fn parse(text: &str) -> Result<DocumentMut, SettingsError> {
    text.parse::<DocumentMut>()
        .map_err(|e| SettingsError::Invalid(e.message().to_owned()))
}

/// Reads the chosen themes from `settings.toml` in `config_dir`.
///
/// A missing file, a missing table `[appearance]` and missing or
/// non-string values give the default (`light` and `dark`).
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML,
/// [`SettingsError::Read`] if it cannot be read.
pub fn load_appearance(config_dir: &Path) -> Result<Appearance, SettingsError> {
    let mut appearance = Appearance::default();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(appearance);
    };
    let doc = parse(&text)?;
    let Some(table) = doc.get(APPEARANCE).and_then(Item::as_table_like) else {
        return Ok(appearance);
    };
    let get = |key: &str| table.get(key).and_then(Item::as_str).map(str::to_owned);
    if let Some(v) = get("editor_light") {
        appearance.editor_light = v;
    }
    if let Some(v) = get("editor_dark") {
        appearance.editor_dark = v;
    }
    if let Some(v) = get("preview_light") {
        appearance.preview_light = v;
    }
    if let Some(v) = get("preview_dark") {
        appearance.preview_dark = v;
    }
    Ok(appearance)
}

/// Writes the chosen themes to `settings.toml` in `config_dir`.
///
/// Creates the folder if needed and sets only the four keys of
/// `[appearance]`; comments and other entries stay. Writes a temporary
/// file next to it and renames it, so a crash leaves the old file.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the existing file is not valid TOML or
/// `appearance` in it is no table
/// (nothing is written then), [`SettingsError::Read`] or
/// [`SettingsError::Write`] if a file cannot be read or written.
pub fn save_appearance(config_dir: &Path, appearance: &Appearance) -> Result<(), SettingsError> {
    let keys = appearance
        .keys()
        .map(|(key, id)| (key, toml_edit::Value::from(id)));
    save_keys(config_dir, APPEARANCE, &keys)
}

/// Sets `keys` in the table `name` of `settings.toml` in `config_dir` and
/// leaves everything else of the file as it is (see [`save_appearance`]).
fn save_keys(
    config_dir: &Path,
    name: &str,
    keys: &[(&str, toml_edit::Value)],
) -> Result<(), SettingsError> {
    let mut doc = match read_settings(config_dir)? {
        Some(text) => parse(&text)?,
        None => DocumentMut::new(),
    };
    if doc.get(name).is_some_and(|item| !item.is_table_like()) {
        // Never drop entries the app does not understand.
        return Err(SettingsError::Invalid(format!("{name} ist keine Tabelle")));
    }
    if doc.get(name).is_none() {
        let mut table = Table::new();
        // A file with only comments keeps them above the new table.
        if doc.is_empty() {
            let comments = doc.trailing().as_str().unwrap_or_default().to_owned();
            if !comments.trim().is_empty() {
                table.decor_mut().set_prefix(comments);
                doc.set_trailing("");
            }
        }
        doc.insert(name, Item::Table(table));
    }
    let table = doc
        .get_mut(name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| SettingsError::Write(format!("Tabelle [{name}] fehlt")))?;
    for (key, new) in keys {
        match table.get_mut(key) {
            // Keep the decoration (comments, spacing) of an existing value.
            Some(Item::Value(existing)) => {
                let decor = existing.decor().clone();
                let mut new = new.clone();
                *new.decor_mut() = decor;
                *existing = new;
            }
            None => {
                table.insert(key, value(new.clone()));
            }
            // A table or array under the key: never drop it.
            Some(_) => {
                return Err(SettingsError::Invalid(format!(
                    "{name}.{key} ist kein einzelner Wert"
                )));
            }
        }
    }

    fs::create_dir_all(config_dir).map_err(|e| SettingsError::Write(e.to_string()))?;
    write_replacing(&config_dir.join(SETTINGS_FILE), &doc.to_string())
}

/// Settings of the formatter (table `[format]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FormatSettings {
    /// Format when saving; off by default.
    pub on_save: bool,
    pub rules: FormatRules,
}

/// Reads the settings of the formatter from `settings.toml` in `config_dir`.
///
/// Keys of `[format]`: `on_save`, `blank_lines`, `tables` (booleans),
/// `bullet` (`"-"`, `"*"`, `"+"` or `"keep"`), `headings` (`"atx"` or
/// `"keep"`). A missing file or table, and a missing, wrongly typed or
/// unknown value give the default of that key.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML,
/// [`SettingsError::Read`] if it cannot be read.
pub fn load_format(config_dir: &Path) -> Result<FormatSettings, SettingsError> {
    let mut settings = FormatSettings::default();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(settings);
    };
    let doc = parse(&text)?;
    let Some(table) = doc.get(FORMAT).and_then(Item::as_table_like) else {
        return Ok(settings);
    };
    let flag = |key: &str| table.get(key).and_then(Item::as_bool);
    let text = |key: &str| table.get(key).and_then(Item::as_str);
    if let Some(v) = flag("on_save") {
        settings.on_save = v;
    }
    if let Some(v) = flag("blank_lines") {
        settings.rules.blank_lines = v;
    }
    if let Some(v) = flag("tables") {
        settings.rules.tables = v;
    }
    match text("bullet") {
        Some("-") => settings.rules.bullet = Bullet::Dash,
        Some("*") => settings.rules.bullet = Bullet::Star,
        Some("+") => settings.rules.bullet = Bullet::Plus,
        Some("keep") => settings.rules.bullet = Bullet::Keep,
        _ => {}
    }
    match text("headings") {
        Some("atx") => settings.rules.headings = HeadingStyle::Atx,
        Some("keep") => settings.rules.headings = HeadingStyle::Keep,
        _ => {}
    }
    Ok(settings)
}

/// Switches formatting when saving on or off: sets only `format.on_save`
/// in `settings.toml`, like [`save_appearance`].
///
/// # Errors
///
/// As [`save_appearance`].
pub fn save_format_on_save(config_dir: &Path, on_save: bool) -> Result<(), SettingsError> {
    save_keys(
        config_dir,
        FORMAT,
        &[("on_save", toml_edit::Value::from(on_save))],
    )
}

/// Settings of the linter (table `[lint]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LintSettings {
    /// Show the hints; on by default.
    pub enabled: bool,
    /// Rules that apply to the document asked about.
    pub rules: LintRules,
}

impl Default for LintSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            rules: LintRules::default(),
        }
    }
}

/// Reads the settings of the linter for `document` from `settings.toml` in
/// `config_dir`.
///
/// `[lint]` holds `enabled` (show the hints), `default` (all rules on or
/// off) and one boolean per rule, keyed by ID or name with case ignored
/// (`MD009 = false`, `no-hard-tabs = false`). `[lint.folders."<path>"]`
/// holds `default` and rules for the documents in that folder and below.
/// Applied in this order: all rules on, global `default`, global rules, then
/// `default` and rules of the deepest folder holding `document`. Paths are
/// compared after resolving links; a document that does not exist yet
/// counts by its folder. A missing,
/// wrongly typed or unknown value is ignored.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML,
/// [`SettingsError::Read`] if it cannot be read.
pub fn load_lint(
    config_dir: &Path,
    document: Option<&Path>,
) -> Result<LintSettings, SettingsError> {
    let mut settings = LintSettings::default();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(settings);
    };
    let doc = parse(&text)?;
    let Some(table) = doc.get(LINT).and_then(Item::as_table_like) else {
        return Ok(settings);
    };
    if let Some(v) = table.get("enabled").and_then(Item::as_bool) {
        settings.enabled = v;
    }
    apply_lint_rules(table, &mut settings.rules);

    let folders = table.get("folders").and_then(Item::as_table_like);
    if let (Some(folders), Some(document)) = (folders, document) {
        let document = resolved(document);
        let deepest = folders
            .iter()
            .filter_map(|(key, item)| Some((resolved(Path::new(key)), item.as_table_like()?)))
            .filter(|(folder, _)| document.starts_with(folder))
            .max_by_key(|(folder, _)| folder.components().count());
        if let Some((_, folder)) = deepest {
            apply_lint_rules(folder, &mut settings.rules);
        }
    }
    Ok(settings)
}

/// Applies `default` and the rules of one table of `[lint]`.
fn apply_lint_rules(table: &dyn toml_edit::TableLike, rules: &mut LintRules) {
    if let Some(on) = table.get("default").and_then(Item::as_bool) {
        *rules = if on {
            LintRules::default()
        } else {
            LintRules::none()
        };
    }
    for (key, item) in table.iter() {
        if let (Some(rule), Some(on)) = (LintRule::from_key(key), item.as_bool()) {
            rules.set(rule, on);
        }
    }
}

/// `path` with links resolved. Parts that do not exist (yet) stay behind
/// the nearest existing folder above them, resolved; if none exists, the
/// path stays as written.
#[must_use]
pub fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut current = path;
    loop {
        if let Ok(real) = fs::canonicalize(current) {
            return missing.iter().rev().fold(real, |dir, part| dir.join(part));
        }
        match (current.parent(), current.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                current = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Shows or hides the hints of the linter: sets only `lint.enabled` in
/// `settings.toml`, like [`save_appearance`].
///
/// # Errors
///
/// As [`save_appearance`].
pub fn save_lint_enabled(config_dir: &Path, enabled: bool) -> Result<(), SettingsError> {
    save_keys(
        config_dir,
        LINT,
        &[("enabled", toml_edit::Value::from(enabled))],
    )
}

/// Where pasted and dropped images go and how they are named (table
/// `[images]`, see `docs/einstellungen.md`). Both values may hold the
/// placeholders of [`crate::images`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageSettings {
    /// Folder relative to the document's folder or absolute; empty means
    /// the document's folder.
    pub folder: String,
    /// File name without extension.
    pub name: String,
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            folder: "assets".to_owned(),
            name: "{document}-{date}-{time}".to_owned(),
        }
    }
}

/// Reads the image settings from `settings.toml` in `config_dir`.
///
/// A missing file, a missing table `[images]` and missing keys give the
/// default. Unknown keys are ignored. Unlike the appearance, a wrong value
/// is an error: an image must not land in an unexpected place.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML, `images` is
/// no table, `folder` or `name` is no string or `name` is empty;
/// [`SettingsError::Read`] if the file cannot be read.
pub fn load_images(config_dir: &Path) -> Result<ImageSettings, SettingsError> {
    let mut images = ImageSettings::default();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(images);
    };
    let doc = parse(&text)?;
    let Some(item) = doc.get(IMAGES) else {
        return Ok(images);
    };
    let table = item
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("images ist keine Tabelle".to_owned()))?;
    let get = |key: &str| -> Result<Option<String>, SettingsError> {
        match table.get(key) {
            None => Ok(None),
            Some(value) => value.as_str().map(|s| Some(s.to_owned())).ok_or_else(|| {
                SettingsError::Invalid(format!("images.{key} ist kein Text in Anführungszeichen"))
            }),
        }
    };
    if let Some(folder) = get("folder")? {
        images.folder = folder;
    }
    if let Some(name) = get("name")? {
        if name.trim().is_empty() {
            return Err(SettingsError::Invalid("images.name ist leer".to_owned()));
        }
        images.name = name;
    }
    Ok(images)
}

/// Target format of a Pandoc export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    /// Word, `"docx"`.
    #[default]
    Docx,
    /// E-book, `"epub"` (written as EPUB 3).
    Epub,
}

impl ExportFormat {
    /// Value in `settings.toml` and file extension.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Epub => "epub",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "docx" => Some(Self::Docx),
            "epub" => Some(Self::Epub),
            _ => None,
        }
    }
}

/// A saved export profile, table `[export.profiles."<name>"]`.
///
/// Paths are relative to the configuration folder or absolute; `~` is
/// not resolved. `args` go to Pandoc as they are and are only edited by
/// hand in the file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportProfile {
    pub name: String,
    pub format: ExportFormat,
    /// Table of contents (`toc`).
    pub toc: bool,
    pub number_sections: bool,
    /// Word template for DOCX.
    pub reference_doc: Option<String>,
    /// Stylesheet for EPUB.
    pub css: Option<String>,
    /// Cover image for EPUB.
    pub cover_image: Option<String>,
    /// Further options for Pandoc, e.g. `--lua-filter=x.lua`.
    pub args: Vec<String>,
}

/// Settings of the export (table `[export]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportSettings {
    /// Fixed path of Pandoc; without it the app searches.
    pub pandoc: Option<String>,
    /// Profiles sorted by name, case ignored.
    pub profiles: Vec<ExportProfile>,
    /// Entries left out, with the reason, to show to the user.
    pub problems: Vec<String>,
    /// Names of all profile tables, also of those left out, so the app
    /// asks before replacing one of them.
    pub names: Vec<String>,
}

/// Reads the settings of the export from `settings.toml` in `config_dir`.
///
/// A missing file or table gives no profiles. A profile with a wrongly
/// typed value, an unknown `format` or an empty name is left out, the
/// reason goes to `problems`. A missing `format` is `"docx"`, missing
/// switches are off. Unknown keys are ignored.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML or `export`
/// or `export.profiles` is no table, [`SettingsError::Read`] if it cannot
/// be read.
pub fn load_export(config_dir: &Path) -> Result<ExportSettings, SettingsError> {
    let mut settings = ExportSettings::default();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(settings);
    };
    let doc = parse(&text)?;
    let Some(item) = doc.get(EXPORT) else {
        return Ok(settings);
    };
    let table = item
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("export ist keine Tabelle".to_owned()))?;
    match table.get("pandoc") {
        None => {}
        Some(value) => match value.as_str() {
            Some(path) if !path.trim().is_empty() => settings.pandoc = Some(path.to_owned()),
            Some(_) => {}
            None => settings
                .problems
                .push("export.pandoc ist kein Text in Anführungszeichen".to_owned()),
        },
    }
    let Some(item) = table.get(PROFILES) else {
        return Ok(settings);
    };
    let profiles = item
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("export.profiles ist keine Tabelle".to_owned()))?;
    for (key, item) in profiles.iter() {
        let name = key.trim();
        if !name.is_empty() && !settings.names.iter().any(|n| n == name) {
            settings.names.push(name.to_owned());
        }
        match read_profile(key, item) {
            Ok(profile) if settings.profiles.iter().any(|p| p.name == profile.name) => {
                settings.problems.push(format!(
                    "Export-Profil „{}“ steht doppelt, nur das erste gilt",
                    profile.name
                ));
            }
            Ok(profile) => settings.profiles.push(profile),
            Err(problem) => settings.problems.push(problem),
        }
    }
    settings
        .profiles
        .sort_by_cached_key(|p| (p.name.to_lowercase(), p.name.clone()));
    Ok(settings)
}

/// One profile; `Err` with the reason if it is left out.
fn read_profile(key: &str, item: &Item) -> Result<ExportProfile, String> {
    let name = key.trim();
    if name.is_empty() {
        return Err("Ein Export-Profil ohne Namen wurde ausgelassen".to_owned());
    }
    let wrong = |what: &str| format!("Export-Profil „{name}“ ausgelassen: {what}");
    let table = item.as_table_like().ok_or_else(|| wrong("keine Tabelle"))?;
    let mut profile = ExportProfile {
        name: name.to_owned(),
        ..ExportProfile::default()
    };
    if let Some(value) = table.get("format") {
        let key = value
            .as_str()
            .ok_or_else(|| wrong("format ist kein Text"))?;
        profile.format = ExportFormat::from_key(key)
            .ok_or_else(|| wrong(&format!("unbekanntes Format „{key}“")))?;
    }
    let flag = |key: &str| -> Result<bool, String> {
        match table.get(key) {
            None => Ok(false),
            Some(value) => value
                .as_bool()
                .ok_or_else(|| wrong(&format!("{key} ist nicht true oder false"))),
        }
    };
    profile.toc = flag("toc")?;
    profile.number_sections = flag("number_sections")?;
    let path = |key: &str| -> Result<Option<String>, String> {
        match table.get(key) {
            None => Ok(None),
            Some(value) => value
                .as_str()
                .map(|s| (!s.trim().is_empty()).then(|| s.to_owned()))
                .ok_or_else(|| wrong(&format!("{key} ist kein Text"))),
        }
    };
    profile.reference_doc = path("reference_doc")?;
    profile.css = path("css")?;
    profile.cover_image = path("cover_image")?;
    if let Some(value) = table.get("args") {
        let array = value
            .as_array()
            .ok_or_else(|| wrong("args ist keine Liste"))?;
        profile.args = array
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| wrong("args enthält etwas anderes als Text"))?;
    }
    Ok(profile)
}

/// Reads `settings.toml` for changing `[export.profiles]`: the document
/// and the table of the profiles, created if needed. Never drops entries
/// the app does not understand.
fn export_profiles_mut(doc: &mut DocumentMut) -> Result<&mut Table, SettingsError> {
    if let Some(item) = doc.get_mut(EXPORT) {
        expand_inline(item);
    }
    if doc.get(EXPORT).is_some_and(|item| !item.is_table()) {
        return Err(SettingsError::Invalid(
            "export ist keine Tabelle".to_owned(),
        ));
    }
    if doc.get(EXPORT).is_none() {
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert(EXPORT, Item::Table(table));
    }
    let export = doc
        .get_mut(EXPORT)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| SettingsError::Write("Tabelle [export] fehlt".to_owned()))?;
    if let Some(item) = export.get_mut(PROFILES) {
        expand_inline(item);
    }
    if export.get(PROFILES).is_some_and(|item| !item.is_table()) {
        return Err(SettingsError::Invalid(
            "export.profiles ist keine Tabelle".to_owned(),
        ));
    }
    if export.get(PROFILES).is_none() {
        let mut table = Table::new();
        table.set_implicit(true);
        export.insert(PROFILES, Item::Table(table));
    }
    export
        .get_mut(PROFILES)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| SettingsError::Write("Tabelle [export.profiles] fehlt".to_owned()))
}

/// Turns an inline table (`export = { ... }`) into a normal table with
/// the same entries, so profiles can go below it.
fn expand_inline(item: &mut Item) {
    if let Item::Value(toml_edit::Value::InlineTable(inline)) = item {
        let table = std::mem::take(inline).into_table();
        *item = Item::Table(table);
    }
}

/// Writes `profile` to `settings.toml` in `config_dir` as table
/// `[export.profiles."<name>"]`, replacing a profile of the same name.
/// Empty paths and empty `args` are left out; comments and all other
/// entries of the file stay.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the name is empty, the file is not valid
/// TOML or `export` or `export.profiles` in it is no table (nothing is
/// written then), [`SettingsError::Read`] or [`SettingsError::Write`] if
/// a file cannot be read or written.
pub fn save_export_profile(
    config_dir: &Path,
    profile: &ExportProfile,
) -> Result<(), SettingsError> {
    let name = profile.name.trim();
    if name.is_empty() {
        return Err(SettingsError::Invalid(
            "Das Export-Profil hat keinen Namen".to_owned(),
        ));
    }
    let mut doc = match read_settings(config_dir)? {
        Some(text) => parse(&text)?,
        None => DocumentMut::new(),
    };
    let profiles = export_profiles_mut(&mut doc)?;
    let mut table = Table::new();
    table.insert("format", value(profile.format.key()));
    table.insert("toc", value(profile.toc));
    table.insert("number_sections", value(profile.number_sections));
    for (key, path) in [
        ("reference_doc", &profile.reference_doc),
        ("css", &profile.css),
        ("cover_image", &profile.cover_image),
    ] {
        if let Some(path) = path.as_deref().filter(|p| !p.trim().is_empty()) {
            table.insert(key, value(path));
        }
    }
    if !profile.args.is_empty() {
        let args: toml_edit::Array = profile.args.iter().map(String::as_str).collect();
        table.insert("args", value(args));
    }
    // Replace in place, so the profile keeps its spot and the comment above it.
    let existing: Vec<String> = profiles
        .iter()
        .map(|(key, _)| key.to_owned())
        .filter(|key| key.trim() == name)
        .collect();
    if let Some(first) = existing.first() {
        if let Some(old) = profiles.get(first).and_then(Item::as_table) {
            *table.decor_mut() = old.decor().clone();
            table.set_position(old.position());
        }
        for key in &existing {
            profiles.remove(key);
        }
    }
    profiles.insert(name, Item::Table(table));

    fs::create_dir_all(config_dir).map_err(|e| SettingsError::Write(e.to_string()))?;
    write_replacing(&config_dir.join(SETTINGS_FILE), &doc.to_string())
}

/// Removes the profile `name` from `settings.toml` in `config_dir`; a
/// missing profile or file is no error. The rest of the file stays.
///
/// # Errors
///
/// As [`save_export_profile`].
pub fn delete_export_profile(config_dir: &Path, name: &str) -> Result<(), SettingsError> {
    let name = name.trim();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(());
    };
    let mut doc = parse(&text)?;
    let has_profiles = doc
        .get(EXPORT)
        .is_some_and(|item| item.get(PROFILES).is_some());
    if !has_profiles && doc.get(EXPORT).is_none_or(Item::is_table) {
        return Ok(());
    }
    let profiles = export_profiles_mut(&mut doc)?;
    let existing: Vec<String> = profiles
        .iter()
        .map(|(key, _)| key.to_owned())
        .filter(|key| key.trim() == name)
        .collect();
    if existing.is_empty() {
        return Ok(());
    }
    for key in &existing {
        profiles.remove(key);
    }
    write_replacing(&config_dir.join(SETTINGS_FILE), &doc.to_string())
}

/// Type of a field in a front matter schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// Any scalar value.
    Text,
    Number,
    Bool,
    /// `YYYY-MM-DD`, optionally with an ISO time.
    Date,
    /// A sequence of scalars.
    List,
    /// One of [`SchemaField::values`].
    Choice,
}

impl FieldKind {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "text" => Self::Text,
            "number" => Self::Number,
            "bool" => Self::Bool,
            "date" => Self::Date,
            "list" => Self::List,
            "choice" => Self::Choice,
            _ => return None,
        })
    }
}

/// A field of a front matter schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaField {
    pub name: String,
    pub kind: FieldKind,
    pub required: bool,
    /// Allowed values of a [`FieldKind::Choice`], empty for other kinds.
    pub values: Vec<String>,
}

/// Fields of the front matter for the documents in `folder` and its
/// subfolders (one entry of `[[front_matter.schema]]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatterSchema {
    /// The folder as written in `settings.toml`.
    pub folder: String,
    /// Fields in the order of the schema.
    pub fields: Vec<SchemaField>,
}

/// Reads the front matter schema for `document` from `settings.toml` in
/// `config_dir`.
///
/// Every entry of `[[front_matter.schema]]` names an absolute `folder`;
/// it applies to the documents in that folder and all subfolders. If
/// several match, the deepest folder wins, on a tie the first entry.
/// Both paths are resolved (symlinks) where possible.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML or any entry
/// of the schema is broken (also one for another folder, so a mistake
/// shows up at once): `folder` missing, empty or relative, an unknown
/// `type`, a `choice` without `values`, a field name twice. The message of
/// a broken schema always starts with `front_matter`, so the shell can tell
/// it from a broken file.
/// [`SettingsError::Read`] if the file cannot be read.
pub fn load_front_matter_schema(
    config_dir: &Path,
    document: &Path,
) -> Result<Option<FrontMatterSchema>, SettingsError> {
    let Some(text) = read_settings(config_dir)? else {
        return Ok(None);
    };
    let doc = parse(&text)?;
    let Some(item) = doc.get(FRONT_MATTER) else {
        return Ok(None);
    };
    let table = item
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("front_matter ist keine Tabelle".to_owned()))?;
    let Some(item) = table.get("schema") else {
        return Ok(None);
    };
    let entries = tables_of(item).ok_or_else(|| {
        SettingsError::Invalid("front_matter.schema ist keine Liste von Tabellen".to_owned())
    })?;
    let mut schemas = Vec::with_capacity(entries.len());
    for (index, entry) in entries.into_iter().enumerate() {
        let schema = schema_entry(entry).map_err(|reason| {
            SettingsError::Invalid(format!("front_matter.schema Nr. {}: {reason}", index + 1))
        })?;
        schemas.push(schema);
    }

    let Some(parent) = document.parent() else {
        return Ok(None);
    };
    let folder = resolved(parent);
    let mut best: Option<(usize, FrontMatterSchema)> = None;
    for schema in schemas {
        let root = resolved(Path::new(&schema.folder));
        if !folder.starts_with(&root) {
            continue;
        }
        let depth = root.components().count();
        if best.as_ref().is_none_or(|(d, _)| depth > *d) {
            best = Some((depth, schema));
        }
    }
    Ok(best.map(|(_, schema)| schema))
}

/// The tables of an array of tables (`[[x]]`) or an array of inline
/// tables (`x = [{...}]`); `None` for anything else.
fn tables_of(item: &Item) -> Option<Vec<&dyn toml_edit::TableLike>> {
    if let Some(array) = item.as_array_of_tables() {
        return Some(
            array
                .iter()
                .map(|t| t as &dyn toml_edit::TableLike)
                .collect(),
        );
    }
    let array = item.as_array()?;
    array
        .iter()
        .map(|v| v.as_inline_table().map(|t| t as &dyn toml_edit::TableLike))
        .collect()
}

fn schema_entry(entry: &dyn toml_edit::TableLike) -> Result<FrontMatterSchema, String> {
    let folder = match entry.get("folder") {
        None => return Err("folder fehlt".to_owned()),
        Some(item) => item
            .as_str()
            .ok_or_else(|| "folder ist kein Text in Anführungszeichen".to_owned())?,
    };
    if folder.trim().is_empty() {
        return Err("folder ist leer".to_owned());
    }
    if !Path::new(folder).is_absolute() {
        return Err(format!("folder „{folder}“ ist kein absoluter Pfad"));
    }
    let fields = match entry.get("fields") {
        None => Vec::new(),
        Some(item) => {
            tables_of(item).ok_or_else(|| "fields ist keine Liste von Tabellen".to_owned())?
        }
    };
    let mut out: Vec<SchemaField> = Vec::with_capacity(fields.len());
    for (index, field) in fields.into_iter().enumerate() {
        let field =
            schema_field(field).map_err(|reason| format!("Feld Nr. {}: {reason}", index + 1))?;
        if out.iter().any(|f| f.name == field.name) {
            return Err(format!("Feld „{}“ steht doppelt", field.name));
        }
        out.push(field);
    }
    Ok(FrontMatterSchema {
        folder: folder.to_owned(),
        fields: out,
    })
}

fn schema_field(field: &dyn toml_edit::TableLike) -> Result<SchemaField, String> {
    let name = field
        .get("name")
        .and_then(Item::as_str)
        .ok_or_else(|| "name fehlt oder ist kein Text".to_owned())?;
    if name.trim().is_empty() {
        return Err("name ist leer".to_owned());
    }
    let kind_name = field
        .get("type")
        .and_then(Item::as_str)
        .ok_or_else(|| format!("type von „{name}“ fehlt oder ist kein Text"))?;
    let kind = FieldKind::parse(kind_name).ok_or_else(|| {
        format!(
            "unbekannter type „{kind_name}“ bei „{name}“ (erlaubt: text, number, bool, date, list, choice)"
        )
    })?;
    let required = match field.get("required") {
        None => false,
        Some(item) => item
            .as_bool()
            .ok_or_else(|| format!("required von „{name}“ ist nicht true oder false"))?,
    };
    let values = match field.get("values") {
        None => Vec::new(),
        Some(item) => item
            .as_array()
            .and_then(|a| {
                a.iter()
                    .map(|v| v.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| format!("values von „{name}“ ist keine Liste von Texten"))?,
    };
    if kind == FieldKind::Choice && values.is_empty() {
        return Err(format!("„{name}“ hat type choice, aber keine values"));
    }
    Ok(SchemaField {
        name: name.to_owned(),
        kind,
        required,
        values: if kind == FieldKind::Choice {
            values
        } else {
            Vec::new()
        },
    })
}

/// Right of agents in a folder (`docs/konzept.md`, section MCP-Server).
///
/// Each right includes the lower ones; the order of the variants is the
/// order of the rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum McpRight {
    /// No access, also to lock a subfolder of a shared folder.
    None,
    /// Read files.
    Read,
    /// Make suggestions the user accepts in the app.
    Suggest,
    /// Change files directly.
    Write,
    /// Also create, rename and delete files.
    Manage,
}

impl McpRight {
    /// All rights from the lowest to the highest.
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Read,
        Self::Suggest,
        Self::Write,
        Self::Manage,
    ];

    /// Value in `settings.toml` and in the log.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read => "read",
            Self::Suggest => "suggest",
            Self::Write => "write",
            Self::Manage => "manage",
        }
    }

    /// The right for a value of [`Self::as_str`]; `None` for an unknown one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|right| right.as_str() == text)
    }
}

/// A folder shared with agents: absolute path and right (an entry of
/// `[mcp.folders]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpFolder {
    pub path: String,
    pub right: McpRight,
}

/// Reads the folders shared with agents from `[mcp.folders]` of
/// `settings.toml` in `config_dir`, in the order of the file.
///
/// The keys are absolute paths, the values one of `"none"`, `"read"`,
/// `"suggest"`, `"write"` and `"manage"`. A missing file and a missing
/// table give no folders, so agents may access nothing.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML, `mcp` or
/// `mcp.folders` is no table, a path is not absolute or a value unknown;
/// [`SettingsError::Read`] if the file cannot be read. The caller then
/// locks every folder.
pub fn load_mcp_folders(config_dir: &Path) -> Result<Vec<McpFolder>, SettingsError> {
    let Some(text) = read_settings(config_dir)? else {
        return Ok(Vec::new());
    };
    let doc = parse(&text)?;
    let Some(mcp) = doc.get(MCP) else {
        return Ok(Vec::new());
    };
    let mcp = mcp
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("mcp ist keine Tabelle".to_owned()))?;
    let Some(folders) = mcp.get(FOLDERS) else {
        return Ok(Vec::new());
    };
    let folders = folders
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("mcp.folders ist keine Tabelle".to_owned()))?;
    folders
        .iter()
        .map(|(path, item)| {
            if !Path::new(path).is_absolute() {
                return Err(SettingsError::Invalid(format!(
                    "mcp.folders: {path} ist kein absoluter Pfad"
                )));
            }
            let right = item.as_str().and_then(McpRight::parse).ok_or_else(|| {
                SettingsError::Invalid(format!(
                    "mcp.folders: Recht für {path} ist keiner von \"none\", \"read\", \"suggest\", \"write\", \"manage\""
                ))
            })?;
            Ok(McpFolder {
                path: path.to_owned(),
                right,
            })
        })
        .collect()
}

/// Port of the MCP server if `[mcp] port` is missing.
pub const DEFAULT_MCP_PORT: u16 = 47322;

/// Reads the port of the MCP server from `[mcp] port` of `settings.toml`
/// in `config_dir`. A missing file, table or key gives
/// [`DEFAULT_MCP_PORT`].
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML, `mcp` is no
/// table or `port` is no whole number from 1 to 65535;
/// [`SettingsError::Read`] if the file cannot be read.
pub fn load_mcp_port(config_dir: &Path) -> Result<u16, SettingsError> {
    let Some(text) = read_settings(config_dir)? else {
        return Ok(DEFAULT_MCP_PORT);
    };
    let doc = parse(&text)?;
    let Some(mcp) = doc.get(MCP) else {
        return Ok(DEFAULT_MCP_PORT);
    };
    let mcp = mcp
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("mcp ist keine Tabelle".to_owned()))?;
    let Some(port) = mcp.get(MCP_PORT) else {
        return Ok(DEFAULT_MCP_PORT);
    };
    port.as_integer()
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)
        .ok_or_else(|| SettingsError::Invalid("mcp.port ist keine Zahl von 1 bis 65535".to_owned()))
}

/// Writes the folders shared with agents to `[mcp.folders]` of
/// `settings.toml` in `config_dir`.
///
/// Replaces the whole table: entries missing in `folders` are removed.
/// Comments of entries that stay and the rest of the file are kept, like
/// [`save_appearance`].
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the existing file is not valid TOML,
/// `mcp` or `mcp.folders` in it is no table or a path in `folders` is not
/// absolute (nothing is written then), [`SettingsError::Read`] or
/// [`SettingsError::Write`] if a file cannot be read or written.
pub fn save_mcp_folders(config_dir: &Path, folders: &[McpFolder]) -> Result<(), SettingsError> {
    let entries: Vec<(&str, &str)> = folders
        .iter()
        .map(|f| (f.path.as_str(), f.right.as_str()))
        .collect();
    save_folder_table(config_dir, MCP, &entries)
}

/// Replaces the table `[<parent>.folders]` of `settings.toml` in
/// `config_dir` with `entries` (absolute path, value), as described at
/// [`save_mcp_folders`].
fn save_folder_table(
    config_dir: &Path,
    parent: &str,
    entries: &[(&str, &str)],
) -> Result<(), SettingsError> {
    if let Some((path, _)) = entries.iter().find(|(p, _)| !Path::new(p).is_absolute()) {
        return Err(SettingsError::Invalid(format!(
            "{parent}.{FOLDERS}: {path} ist kein absoluter Pfad"
        )));
    }
    let mut doc = match read_settings(config_dir)? {
        Some(text) => parse(&text)?,
        None => DocumentMut::new(),
    };
    if doc.get(parent).is_some_and(|item| !item.is_table_like()) {
        return Err(SettingsError::Invalid(format!(
            "{parent} ist keine Tabelle"
        )));
    }
    // A file with only comments keeps them above the new table.
    let mut comments = None;
    if doc.is_empty() {
        let trailing = doc.trailing().as_str().unwrap_or_default().to_owned();
        if !trailing.trim().is_empty() {
            comments = Some(trailing);
            doc.set_trailing("");
        }
    }
    if doc.get(parent).is_none() {
        // Only `[<parent>.folders]` appears in the file, no empty `[<parent>]`.
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert(parent, Item::Table(table));
    }
    let outer = doc
        .get_mut(parent)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| SettingsError::Write(format!("Tabelle [{parent}] fehlt")))?;
    if outer.get(FOLDERS).is_some_and(|item| !item.is_table_like()) {
        return Err(SettingsError::Invalid(format!(
            "{parent}.{FOLDERS} ist keine Tabelle"
        )));
    }
    if outer.get(FOLDERS).is_none() {
        let mut table = Table::new();
        if let Some(comments) = comments {
            table.decor_mut().set_prefix(comments);
        }
        outer.insert(FOLDERS, Item::Table(table));
    }
    let table = outer
        .get_mut(FOLDERS)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| SettingsError::Write(format!("Tabelle [{parent}.{FOLDERS}] fehlt")))?;

    let stale: Vec<String> = table
        .iter()
        .map(|(key, _)| key.to_owned())
        .filter(|key| !entries.iter().any(|(path, _)| path == key))
        .collect();
    for key in stale {
        table.remove(&key);
    }
    for (path, new) in entries {
        let new = toml_edit::Value::from(*new);
        match table.get_mut(path) {
            Some(Item::Value(existing)) => {
                let decor = existing.decor().clone();
                let mut new = new;
                *new.decor_mut() = decor;
                *existing = new;
            }
            // Missing, or a table or array where a value belongs: replace.
            _ => {
                table.insert(path, value(new));
            }
        }
    }

    fs::create_dir_all(config_dir).map_err(|e| SettingsError::Write(e.to_string()))?;
    write_replacing(&config_dir.join(SETTINGS_FILE), &doc.to_string())
}

/// What the AI may do in a folder (an entry of `[ai.folders]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiRule {
    /// Every chosen provider.
    All,
    /// Only providers running on this computer.
    Local,
    /// No AI at all.
    None,
}

impl AiRule {
    /// All rules, from the widest to the narrowest.
    pub const ALL: [Self; 3] = [Self::All, Self::Local, Self::None];

    /// Value in `settings.toml`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Local => "local",
            Self::None => "none",
        }
    }

    /// The rule for a value of [`Self::as_str`]; `None` for an unknown one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.as_str() == text)
    }
}

/// A folder with its own rule for the AI: absolute path and rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiFolder {
    pub path: String,
    pub rule: AiRule,
}

/// Settings of the AI (table `[ai]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiSettings {
    /// Chosen providers in the order they are tried; empty means no AI.
    /// IDs the app does not know stay in the list.
    pub providers: Vec<String>,
    /// Show what is sent before sending; on by default.
    pub preview: bool,
    /// Fixed path of Claude Code from `[ai.claude-code] path`, a relative
    /// one already joined to the configuration folder.
    pub claude_code_path: Option<String>,
    /// Model of the Anthropic-API from `[ai.anthropic] model`; `None`
    /// keeps the default of the provider.
    pub anthropic_model: Option<String>,
    /// Model of the OpenAI-API from `[ai.openai] model`; without one the
    /// provider does not run.
    pub openai_model: Option<String>,
    /// Model of Ollama from `[ai.ollama] model`; without one the provider
    /// does not run.
    pub ollama_model: Option<String>,
    /// Model of LM Studio from `[ai.lm-studio] model`; without one the
    /// provider does not run.
    pub lm_studio_model: Option<String>,
    /// Address of Ollama from `[ai.ollama] url`; `None` keeps the default
    /// of the provider.
    pub ollama_url: Option<String>,
    /// Address of LM Studio from `[ai.lm-studio] url`; `None` keeps the
    /// default of the provider.
    pub lm_studio_url: Option<String>,
    /// Rules per folder, in the order of the file.
    pub folders: Vec<AiFolder>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            providers: Vec::new(),
            preview: true,
            claude_code_path: None,
            anthropic_model: None,
            openai_model: None,
            ollama_model: None,
            lm_studio_model: None,
            ollama_url: None,
            lm_studio_url: None,
            folders: Vec::new(),
        }
    }
}

/// Reads the settings of the AI from `[ai]` of `settings.toml` in
/// `config_dir`.
///
/// `providers` is a list of provider IDs, `preview` a boolean,
/// `[ai.claude-code] path` the fixed path of Claude Code,
/// `[ai.anthropic] model`, `[ai.openai] model`, `[ai.ollama] model` and
/// `[ai.lm-studio] model` the models, `[ai.ollama] url` and
/// `[ai.lm-studio] url` the addresses of the local servers and
/// `[ai.folders]` maps absolute paths to `"all"`, `"local"` or `"none"`.
/// A missing file or table gives no providers and the preview on. A
/// wrongly typed `preview`, `path`, `model` or `url` is ignored, an empty
/// `model` or `url` too.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if the file is not valid TOML, `ai` or
/// `ai.folders` is no table, `providers` no list of texts or holds an ID
/// twice, a path is not absolute or a rule unknown;
/// [`SettingsError::Read`] if the file cannot be read. The caller then
/// keeps the AI off.
pub fn load_ai(config_dir: &Path) -> Result<AiSettings, SettingsError> {
    let mut settings = AiSettings::default();
    let Some(text) = read_settings(config_dir)? else {
        return Ok(settings);
    };
    let doc = parse(&text)?;
    let Some(ai) = doc.get(AI) else {
        return Ok(settings);
    };
    let ai = ai
        .as_table_like()
        .ok_or_else(|| SettingsError::Invalid("ai ist keine Tabelle".to_owned()))?;
    if let Some(item) = ai.get(AI_PROVIDERS) {
        let invalid =
            || SettingsError::Invalid("ai.providers ist keine Liste von Texten".to_owned());
        let list = item.as_array().ok_or_else(invalid)?;
        for entry in list {
            let id = entry.as_str().ok_or_else(invalid)?;
            if settings.providers.iter().any(|p| p == id) {
                return Err(SettingsError::Invalid(format!(
                    "ai.providers: {id} steht doppelt in der Liste"
                )));
            }
            settings.providers.push(id.to_owned());
        }
    }
    if let Some(preview) = ai.get(AI_PREVIEW).and_then(Item::as_bool) {
        settings.preview = preview;
    }
    settings.claude_code_path = ai
        .get(AI_CLAUDE_CODE)
        .and_then(Item::as_table_like)
        .and_then(|table| table.get("path"))
        .and_then(Item::as_str)
        .map(|path| {
            let path = Path::new(path);
            if path.is_absolute() {
                path.to_string_lossy().into_owned()
            } else {
                config_dir.join(path).to_string_lossy().into_owned()
            }
        });
    let text = |id: &str, key: &str| {
        ai.get(id)
            .and_then(Item::as_table_like)
            .and_then(|table| table.get(key))
            .and_then(Item::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    settings.anthropic_model = text(AI_MODEL_PROVIDERS[0], AI_MODEL);
    settings.openai_model = text(AI_MODEL_PROVIDERS[1], AI_MODEL);
    settings.ollama_model = text(AI_MODEL_PROVIDERS[2], AI_MODEL);
    settings.lm_studio_model = text(AI_MODEL_PROVIDERS[3], AI_MODEL);
    settings.ollama_url = text(AI_URL_PROVIDERS[0], AI_URL);
    settings.lm_studio_url = text(AI_URL_PROVIDERS[1], AI_URL);
    if let Some(folders) = ai.get(FOLDERS) {
        let folders = folders
            .as_table_like()
            .ok_or_else(|| SettingsError::Invalid("ai.folders ist keine Tabelle".to_owned()))?;
        for (path, item) in folders.iter() {
            if !Path::new(path).is_absolute() {
                return Err(SettingsError::Invalid(format!(
                    "ai.folders: {path} ist kein absoluter Pfad"
                )));
            }
            let rule = item.as_str().and_then(AiRule::parse).ok_or_else(|| {
                SettingsError::Invalid(format!(
                    "ai.folders: Regel für {path} ist keine von \"all\", \"local\", \"none\""
                ))
            })?;
            settings.folders.push(AiFolder {
                path: path.to_owned(),
                rule,
            });
        }
    }
    Ok(settings)
}

/// Sets the chosen providers, `ai.providers` in `settings.toml`, like
/// [`save_appearance`].
///
/// # Errors
///
/// As [`save_appearance`], and [`SettingsError::Invalid`] if an ID is in
/// `providers` twice (nothing is written then).
pub fn save_ai_providers(config_dir: &Path, providers: &[String]) -> Result<(), SettingsError> {
    for (index, id) in providers.iter().enumerate() {
        if providers[..index].contains(id) {
            return Err(SettingsError::Invalid(format!(
                "ai.providers: {id} steht doppelt in der Liste"
            )));
        }
    }
    let list: toml_edit::Array = providers.iter().map(String::as_str).collect();
    save_keys(
        config_dir,
        AI,
        &[(AI_PROVIDERS, toml_edit::Value::Array(list))],
    )
}

/// Shows or skips what is sent before sending: sets only `ai.preview`,
/// like [`save_appearance`].
///
/// # Errors
///
/// As [`save_appearance`].
pub fn save_ai_preview(config_dir: &Path, preview: bool) -> Result<(), SettingsError> {
    save_keys(
        config_dir,
        AI,
        &[(AI_PREVIEW, toml_edit::Value::from(preview))],
    )
}

/// Sets the model of the provider `id` (`anthropic`, `openai`, `ollama`
/// or `lm-studio`), `[ai.<id>] model` in `settings.toml`; `None` or an
/// empty text removes it. Everything else of the file stays as it is,
/// comments too.
///
/// # Errors
///
/// [`SettingsError::Invalid`] for another `id` or if `ai` or `ai.<id>` is
/// no table or `model` no single value (nothing written then),
/// [`SettingsError::Read`] or [`SettingsError::Write`].
pub fn save_ai_model(
    config_dir: &Path,
    id: &str,
    model: Option<&str>,
) -> Result<(), SettingsError> {
    if !AI_MODEL_PROVIDERS.contains(&id) {
        return Err(SettingsError::Invalid(format!(
            "Der Anbieter {id} hat kein eigenes Modell"
        )));
    }
    save_ai_text(config_dir, id, AI_MODEL, model)
}

/// Sets the address of the provider `id` (`ollama` or `lm-studio`),
/// `[ai.<id>] url` in `settings.toml`, like [`save_ai_model`]; `None` or
/// an empty text removes it, so the provider uses its default.
///
/// # Errors
///
/// As [`save_ai_model`], for `url`.
pub fn save_ai_url(config_dir: &Path, id: &str, url: Option<&str>) -> Result<(), SettingsError> {
    if !AI_URL_PROVIDERS.contains(&id) {
        return Err(SettingsError::Invalid(format!(
            "Der Anbieter {id} hat keine eigene Adresse"
        )));
    }
    save_ai_text(config_dir, id, AI_URL, url)
}

/// Sets `[ai.<id>] <key>` in `settings.toml` to `text`; `None` or an empty
/// text removes it, and a table left empty goes too.
fn save_ai_text(
    config_dir: &Path,
    id: &str,
    key: &str,
    text: Option<&str>,
) -> Result<(), SettingsError> {
    let model = text.map(str::trim).filter(|m| !m.is_empty());
    let mut doc = match read_settings(config_dir)? {
        Some(text) => parse(&text)?,
        None => DocumentMut::new(),
    };
    if doc.get(AI).is_some_and(|item| !item.is_table_like()) {
        return Err(SettingsError::Invalid(format!("{AI} ist keine Tabelle")));
    }
    let present = doc
        .get(AI)
        .and_then(|ai| ai.get(id))
        .is_some_and(|item| item.get(key).is_some());
    if model.is_none() && !present {
        return Ok(());
    }
    // A file with only comments keeps them above the new table.
    let mut comments = None;
    if doc.is_empty() {
        let trailing = doc.trailing().as_str().unwrap_or_default().to_owned();
        if !trailing.trim().is_empty() {
            comments = Some(trailing);
            doc.set_trailing("");
        }
    }
    if doc.get(AI).is_none() {
        // Only `[ai.<id>]` appears in the file, no empty `[ai]`.
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert(AI, Item::Table(table));
    }
    let ai = doc
        .get_mut(AI)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| SettingsError::Write(format!("Tabelle [{AI}] fehlt")))?;
    if ai.get(id).is_some_and(|item| !item.is_table_like()) {
        return Err(SettingsError::Invalid(format!(
            "{AI}.{id} ist keine Tabelle"
        )));
    }
    if ai.get(id).is_none() {
        let mut table = Table::new();
        if let Some(comments) = comments {
            table.decor_mut().set_prefix(comments);
        }
        ai.insert(id, Item::Table(table));
    }
    let table = ai
        .get_mut(id)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| SettingsError::Write(format!("Tabelle [{AI}.{id}] fehlt")))?;
    match (table.get_mut(key), model) {
        (Some(Item::Value(existing)), Some(model)) => {
            // Keep the decoration (comments, spacing) of the value.
            let decor = existing.decor().clone();
            let mut new = toml_edit::Value::from(model);
            *new.decor_mut() = decor;
            *existing = new;
        }
        (None, Some(model)) => {
            table.insert(key, value(model));
        }
        (Some(Item::Value(_)), None) => {
            table.remove(key);
        }
        (Some(_), _) => {
            return Err(SettingsError::Invalid(format!(
                "{AI}.{id}.{key} ist kein einzelner Wert"
            )));
        }
        (None, None) => {}
    }
    if table.is_empty() {
        ai.remove(id);
    }
    fs::create_dir_all(config_dir).map_err(|e| SettingsError::Write(e.to_string()))?;
    write_replacing(&config_dir.join(SETTINGS_FILE), &doc.to_string())
}

/// Replaces `[ai.folders]` of `settings.toml` in `config_dir` with
/// `folders`, like [`save_mcp_folders`].
///
/// # Errors
///
/// As [`save_mcp_folders`], for `ai` and `ai.folders`.
pub fn save_ai_folders(config_dir: &Path, folders: &[AiFolder]) -> Result<(), SettingsError> {
    let entries: Vec<(&str, &str)> = folders
        .iter()
        .map(|f| (f.path.as_str(), f.rule.as_str()))
        .collect();
    save_folder_table(config_dir, AI, &entries)
}

/// `path` after the folder `old` became `new`: `new` for `old` itself,
/// the rest kept for paths below it (whole components). `None` if `path`
/// is not affected.
fn moved_path(path: &str, old: &Path, new: &Path) -> Option<String> {
    let rest = Path::new(path).strip_prefix(old).ok()?;
    let moved = if rest.as_os_str().is_empty() {
        new.to_path_buf()
    } else {
        new.join(rest)
    };
    Some(moved.to_string_lossy().into_owned())
}

/// The entries of a folder table with the paths moved from `old` to `new`.
/// `None` if nothing moves. A moved entry wins over an old one of the same
/// target path (a folder that no longer exists).
fn move_entries<T: Clone>(
    entries: &[T],
    path_of: impl Fn(&T) -> &str,
    with_path: impl Fn(&T, String) -> T,
    old: &Path,
    new: &Path,
) -> Option<Vec<T>> {
    let moved: Vec<(usize, String)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| moved_path(path_of(e), old, new).map(|p| (i, p)))
        .collect();
    if moved.is_empty() {
        return None;
    }
    let mut result: Vec<T> = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        match moved.iter().find(|(m, _)| *m == i) {
            Some((_, target)) => result.push(with_path(entry, target.clone())),
            None if moved.iter().any(|(_, t)| t == path_of(entry)) => {}
            None => result.push(entry.clone()),
        }
    }
    Some(result)
}

/// Follows a renamed or moved folder in `[mcp.folders]` and
/// `[ai.folders]` of `settings.toml` in `config_dir`: the entry of the
/// folder `old` and the entries of its subfolders get the path below
/// `new`, with their right or rule. Does nothing (and writes nothing) if
/// no entry is affected.
///
/// Both tables are tried even if the first fails; the first error is
/// returned.
///
/// # Errors
///
/// [`SettingsError::Invalid`] if `old` or `new` is not absolute or a
/// table is invalid, [`SettingsError::Read`] or [`SettingsError::Write`]
/// if the file cannot be read or written.
pub fn move_folder_rules(config_dir: &Path, old: &Path, new: &Path) -> Result<(), SettingsError> {
    if !old.is_absolute() || !new.is_absolute() {
        return Err(SettingsError::Invalid(
            "Pfad des umbenannten Ordners ist nicht absolut".to_owned(),
        ));
    }
    let mcp = load_mcp_folders(config_dir).and_then(|folders| {
        let moved = move_entries(
            &folders,
            |f| f.path.as_str(),
            |f, path| McpFolder {
                path,
                right: f.right,
            },
            old,
            new,
        );
        moved.map_or(Ok(()), |moved| save_mcp_folders(config_dir, &moved))
    });
    let ai = load_ai(config_dir).and_then(|settings| {
        let moved = move_entries(
            &settings.folders,
            |f| f.path.as_str(),
            |f, path| AiFolder { path, rule: f.rule },
            old,
            new,
        );
        moved.map_or(Ok(()), |moved| save_ai_folders(config_dir, &moved))
    });
    mcp.and(ai)
}

/// The rule of the AI for `document`: that of the deepest folder in
/// `folders` holding it, else [`AiRule::All`]. Paths are compared by whole
/// components after resolving links, as for `[lint.folders]`; a document
/// that does not exist yet counts by its folder, a folder that does not
/// exist (any more) holds nothing.
#[must_use]
pub fn ai_rule_for(folders: &[AiFolder], document: &Path) -> AiRule {
    let document = resolved(document);
    folders
        .iter()
        .map(|folder| (resolved(Path::new(&folder.path)), folder.rule))
        .filter(|(folder, _)| document.starts_with(folder))
        .max_by_key(|(folder, _)| folder.components().count())
        .map_or(AiRule::All, |(_, rule)| rule)
}

/// Writes `text` to `path` through a temporary file in the same folder
/// and a rename. A symlink at `path` stays: the file it points to is
/// replaced. The permissions of an existing file carry over.
fn write_replacing(path: &Path, text: &str) -> Result<(), SettingsError> {
    let target = match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::read_link(path) {
            // A symlink to a file that does not exist yet: create that file.
            Ok(link) => path.parent().unwrap_or(Path::new(".")).join(link),
            Err(_) => path.to_path_buf(),
        },
        Err(e) => return Err(SettingsError::Write(e.to_string())),
    };
    let dir = target.parent().unwrap_or(Path::new("."));
    let temp = dir.join(format!(".{SETTINGS_FILE}.{}.tmp", std::process::id()));
    let permissions = fs::metadata(&target).ok().map(|m| m.permissions());
    let result = fs::write(&temp, text)
        .and_then(|()| match permissions {
            Some(p) => fs::set_permissions(&temp, p),
            None => Ok(()),
        })
        .and_then(|()| fs::rename(&temp, &target));
    if let Err(e) = result {
        let _ = fs::remove_file(&temp);
        return Err(SettingsError::Write(e.to_string()));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use super::{
        AiFolder, AiRule, AiSettings, Appearance, DEFAULT_MCP_PORT, ExportFormat, ExportProfile,
        ExportSettings, FieldKind, FormatSettings, ImageSettings, LintSettings, McpFolder,
        McpRight, SETTINGS_FILE, SettingsError, ai_rule_for, delete_export_profile, load_ai,
        load_appearance, load_export, load_format, load_front_matter_schema, load_images,
        load_lint, load_mcp_folders, load_mcp_port, move_folder_rules, save_ai_folders,
        save_ai_model, save_ai_preview, save_ai_providers, save_ai_url, save_appearance,
        save_export_profile, save_format_on_save, save_lint_enabled, save_mcp_folders,
    };
    use std::fs;
    use std::path::PathBuf;
    use writer_markdown::{Bullet, FormatRules, HeadingStyle, LintRule, LintRules};

    /// Fresh directory under the system temp dir, removed on drop.
    pub(crate) struct TempDir(pub(crate) PathBuf);

    impl TempDir {
        pub(crate) fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "amiscara-writer-settings-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn custom() -> Appearance {
        Appearance {
            editor_light: "papier.css".into(),
            editor_dark: "dark".into(),
            preview_light: "light".into(),
            preview_dark: "nacht.css".into(),
        }
    }

    #[test]
    fn missing_file_gives_default() {
        let dir = TempDir::new("missing");
        assert_eq!(load_appearance(&dir.0), Ok(Appearance::default()));
        assert_eq!(Appearance::default().editor_light, "light");
        assert_eq!(Appearance::default().preview_dark, "dark");
    }

    #[test]
    fn missing_or_wrong_values_give_default() {
        let dir = TempDir::new("partial");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[appearance]\neditor_light = \"papier.css\"\neditor_dark = 3\n",
        )
        .expect("write");
        let loaded = load_appearance(&dir.0).expect("load");
        assert_eq!(loaded.editor_light, "papier.css");
        assert_eq!(loaded.editor_dark, "dark");
        assert_eq!(loaded.preview_light, "light");
    }

    #[test]
    fn save_and_load_round_trip_in_new_folder() {
        let dir = TempDir::new("round-trip");
        let config = dir.0.join("amiscara-writer");
        save_appearance(&config, &custom()).expect("save");
        assert_eq!(load_appearance(&config), Ok(custom()));
        let text = fs::read_to_string(config.join(SETTINGS_FILE)).expect("read");
        assert!(text.contains("[appearance]"), "{text}");
        assert!(text.contains("editor_light = \"papier.css\""), "{text}");
    }

    #[test]
    fn save_keeps_comments_and_other_entries() {
        let dir = TempDir::new("comments");
        let before = "# Meine Einstellungen\n[ai]\nprovider = \"ollama\" # lokal\n\n[appearance]\n# Editor hell\neditor_light = \"light\" # Standard\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_appearance(&dir.0, &custom()).expect("save");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.starts_with("# Meine Einstellungen\n[ai]\nprovider = \"ollama\" # lokal\n"),
            "{after}"
        );
        assert!(
            after.contains("# Editor hell\neditor_light = \"papier.css\" # Standard\n"),
            "{after}"
        );
        assert!(after.contains("preview_dark = \"nacht.css\""), "{after}");
        assert_eq!(load_appearance(&dir.0), Ok(custom()));
    }

    #[test]
    fn comments_of_a_file_without_entries_stay_on_top() {
        let dir = TempDir::new("only-comments");
        fs::write(dir.0.join(SETTINGS_FILE), "# Kopf\n# zweite Zeile\n").expect("write");
        save_appearance(&dir.0, &custom()).expect("save");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.starts_with("# Kopf\n# zweite Zeile\n[appearance]\n"),
            "{after}"
        );
        assert_eq!(load_appearance(&dir.0), Ok(custom()));
    }

    #[test]
    fn invalid_toml_is_reported_and_left_untouched() {
        let dir = TempDir::new("invalid");
        let broken = "[appearance\neditor_light = \n";
        fs::write(dir.0.join(SETTINGS_FILE), broken).expect("write");
        assert!(matches!(
            load_appearance(&dir.0),
            Err(SettingsError::Invalid(_))
        ));
        let err = save_appearance(&dir.0, &custom()).expect_err("must fail");
        assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
        assert_eq!(
            fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
            broken
        );
        let leftovers: Vec<_> = fs::read_dir(&dir.0).expect("dir").collect();
        assert_eq!(leftovers.len(), 1);
    }

    #[test]
    fn appearance_that_is_no_table_is_left_untouched() {
        let dir = TempDir::new("no-table");
        for before in ["appearance = \"dunkel\"\n", "[[appearance]]\nx = 1\n"] {
            fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
            assert_eq!(load_appearance(&dir.0), Ok(Appearance::default()));
            let err = save_appearance(&dir.0, &custom()).expect_err("must fail");
            assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
            assert_eq!(
                fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
                before
            );
        }
    }

    #[test]
    fn key_that_is_a_table_is_left_untouched() {
        let dir = TempDir::new("key-table");
        let before = "[appearance.editor_light]\nx = 1\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        let err = save_appearance(&dir.0, &custom()).expect_err("must fail");
        assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
        assert_eq!(
            fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
            before
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_creates_the_target_of_a_dangling_symlink() {
        let dir = TempDir::new("dangling");
        std::os::unix::fs::symlink("echt.toml", dir.0.join(SETTINGS_FILE)).expect("symlink");
        save_appearance(&dir.0, &custom()).expect("save");
        assert!(
            fs::symlink_metadata(dir.0.join(SETTINGS_FILE))
                .expect("meta")
                .file_type()
                .is_symlink()
        );
        assert_eq!(load_appearance(&dir.0), Ok(custom()));
        assert!(dir.0.join("echt.toml").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_symlink_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("symlink");
        let real = dir.0.join("dotfiles.toml");
        fs::write(&real, "# aus den Dotfiles\n").expect("write");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).expect("chmod");
        std::os::unix::fs::symlink(&real, dir.0.join(SETTINGS_FILE)).expect("symlink");
        save_appearance(&dir.0, &custom()).expect("save");
        let link = fs::symlink_metadata(dir.0.join(SETTINGS_FILE)).expect("meta");
        assert!(link.file_type().is_symlink());
        let text = fs::read_to_string(&real).expect("read");
        assert!(text.starts_with("# aus den Dotfiles\n"), "{text}");
        assert!(text.contains("editor_light = \"papier.css\""), "{text}");
        let mode = fs::metadata(&real).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn format_defaults_without_file_and_table() {
        let dir = TempDir::new("format-missing");
        assert_eq!(load_format(&dir.0), Ok(FormatSettings::default()));
        assert!(!FormatSettings::default().on_save);
        assert_eq!(FormatSettings::default().rules, FormatRules::default());
        fs::write(dir.0.join(SETTINGS_FILE), "[appearance]\n").expect("write");
        assert_eq!(load_format(&dir.0), Ok(FormatSettings::default()));
    }

    #[test]
    fn format_rules_are_read_and_wrong_values_give_default() {
        let dir = TempDir::new("format-read");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[format]\non_save = true\nbullet = \"*\"\nheadings = \"keep\"\nblank_lines = false\ntables = \"ja\"\n",
        )
        .expect("write");
        let loaded = load_format(&dir.0).expect("load");
        assert!(loaded.on_save);
        assert_eq!(loaded.rules.bullet, Bullet::Star);
        assert_eq!(loaded.rules.headings, HeadingStyle::Keep);
        assert!(!loaded.rules.blank_lines);
        assert!(loaded.rules.tables);

        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[format]\nbullet = \"#\"\nheadings = 1\non_save = \"ja\"\n",
        )
        .expect("write");
        assert_eq!(load_format(&dir.0), Ok(FormatSettings::default()));

        fs::write(dir.0.join(SETTINGS_FILE), "[format\n").expect("write");
        assert!(matches!(
            load_format(&dir.0),
            Err(SettingsError::Invalid(_))
        ));
    }

    #[test]
    fn format_on_save_keeps_comments_and_rules() {
        let dir = TempDir::new("format-save");
        let before = "# Kopf\n[format]\n# Listen\nbullet = \"+\" # gern\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_format_on_save(&dir.0, true).expect("save");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.starts_with("# Kopf\n[format]\n# Listen\nbullet = \"+\" # gern\n"),
            "{after}"
        );
        let loaded = load_format(&dir.0).expect("load");
        assert!(loaded.on_save);
        assert_eq!(loaded.rules.bullet, Bullet::Plus);
        save_format_on_save(&dir.0, false).expect("save");
        assert!(!load_format(&dir.0).expect("load").on_save);
        // The themes stay untouched.
        assert_eq!(load_appearance(&dir.0), Ok(Appearance::default()));
    }

    #[test]
    fn format_on_save_in_new_folder_and_broken_file() {
        let dir = TempDir::new("format-new");
        let config = dir.0.join("amiscara-writer");
        save_format_on_save(&config, true).expect("save");
        assert!(load_format(&config).expect("load").on_save);
        let broken = "format = 1\n";
        fs::write(config.join(SETTINGS_FILE), broken).expect("write");
        assert!(matches!(
            save_format_on_save(&config, false),
            Err(SettingsError::Invalid(_))
        ));
        assert_eq!(
            fs::read_to_string(config.join(SETTINGS_FILE)).expect("read"),
            broken
        );
    }

    #[test]
    fn lint_defaults_without_file_and_table() {
        let dir = TempDir::new("lint-missing");
        assert_eq!(load_lint(&dir.0, None), Ok(LintSettings::default()));
        assert!(LintSettings::default().enabled);
        assert_eq!(LintSettings::default().rules, LintRules::default());
        fs::write(dir.0.join(SETTINGS_FILE), "[format]\non_save = true\n").expect("write");
        assert_eq!(load_lint(&dir.0, None), Ok(LintSettings::default()));
    }

    #[test]
    fn lint_rules_by_id_or_name_and_wrong_values_ignored() {
        let dir = TempDir::new("lint-read");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[lint]\nenabled = false\nmd009 = false\nNo-Hard-Tabs = false\nMD001 = \"nein\"\nMD013 = false\nunbekannt = 1\n",
        )
        .expect("write");
        let loaded = load_lint(&dir.0, None).expect("load");
        assert!(!loaded.enabled);
        assert!(!loaded.rules.is_on(LintRule::NoTrailingSpaces));
        assert!(!loaded.rules.is_on(LintRule::NoHardTabs));
        assert!(loaded.rules.is_on(LintRule::HeadingIncrement));
        assert_eq!(loaded.rules.active().count(), 23);

        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[lint]\ndefault = false\nMD047 = true\nenabled = 3\n",
        )
        .expect("write");
        let loaded = load_lint(&dir.0, None).expect("load");
        assert!(loaded.enabled);
        assert_eq!(
            loaded.rules.active().collect::<Vec<_>>(),
            [LintRule::SingleTrailingNewline]
        );

        fs::write(dir.0.join(SETTINGS_FILE), "[lint\n").expect("write");
        assert!(matches!(
            load_lint(&dir.0, None),
            Err(SettingsError::Invalid(_))
        ));
    }

    #[test]
    fn lint_deepest_folder_wins() {
        let dir = TempDir::new("lint-folders");
        let notes = dir.0.join("notizen");
        let deep = notes.join("tief");
        fs::create_dir_all(&deep).expect("dirs");
        let config = dir.0.join("config");
        fs::create_dir_all(&config).expect("config");
        let text = format!(
            "[lint]\nMD010 = false\n\n[lint.folders.\"{}\"]\nMD009 = false\nMD010 = true\n\n[lint.folders.\"{}\"]\ndefault = false\nMD001 = true\n\n[lint.folders.\"/gibt/es/nicht\"]\nMD001 = false\n",
            notes.display(),
            deep.display()
        );
        fs::write(config.join(SETTINGS_FILE), text).expect("write");

        let outside = load_lint(&config, Some(&dir.0.join("a.md"))).expect("load");
        assert!(outside.rules.is_on(LintRule::NoTrailingSpaces));
        assert!(!outside.rules.is_on(LintRule::NoHardTabs));

        let inside = load_lint(&config, Some(&notes.join("a.md"))).expect("load");
        assert!(!inside.rules.is_on(LintRule::NoTrailingSpaces));
        assert!(inside.rules.is_on(LintRule::NoHardTabs));

        let deeper = load_lint(&config, Some(&deep.join("b.md"))).expect("load");
        assert_eq!(
            deeper.rules.active().collect::<Vec<_>>(),
            [LintRule::HeadingIncrement]
        );

        // Without a document only the global rules count.
        let global = load_lint(&config, None).expect("load");
        assert!(global.rules.is_on(LintRule::NoTrailingSpaces));
        assert!(!global.rules.is_on(LintRule::NoHardTabs));
    }

    #[cfg(unix)]
    #[test]
    fn lint_folder_through_symlink() {
        let dir = TempDir::new("lint-link");
        let real = dir.0.join("echt");
        fs::create_dir_all(&real).expect("dir");
        let link = dir.0.join("verweis");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");
        let config = dir.0.join("config");
        fs::create_dir_all(&config).expect("config");
        fs::write(
            config.join(SETTINGS_FILE),
            format!("[lint.folders.\"{}\"]\nMD009 = false\n", link.display()),
        )
        .expect("write");
        let doc = real.join("a.md");
        fs::write(&doc, "x\n").expect("write");
        let loaded = load_lint(&config, Some(&doc)).expect("load");
        assert!(!loaded.rules.is_on(LintRule::NoTrailingSpaces));
    }

    #[test]
    fn lint_enabled_keeps_comments_and_rules() {
        let dir = TempDir::new("lint-save");
        let before = "# Kopf\n[lint]\n# Leerzeichen\nMD009 = false # stört\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_lint_enabled(&dir.0, false).expect("save");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(after.starts_with(before), "{after}");
        let loaded = load_lint(&dir.0, None).expect("load");
        assert!(!loaded.enabled);
        assert!(!loaded.rules.is_on(LintRule::NoTrailingSpaces));
        save_lint_enabled(&dir.0, true).expect("save");
        assert!(load_lint(&dir.0, None).expect("load").enabled);

        let broken = "lint = 1\n";
        fs::write(dir.0.join(SETTINGS_FILE), broken).expect("write");
        assert!(matches!(
            save_lint_enabled(&dir.0, false),
            Err(SettingsError::Invalid(_))
        ));
        assert_eq!(
            fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
            broken
        );
    }

    #[test]
    fn errors_have_german_messages() {
        assert!(
            SettingsError::Read("x".into())
                .to_string()
                .contains("gelesen")
        );
        assert!(
            SettingsError::Write("x".into())
                .to_string()
                .contains("gesichert")
        );
        assert!(
            SettingsError::Invalid("x".into())
                .to_string()
                .contains("ungültig")
        );
    }

    #[test]
    fn images_default_without_file_or_table() {
        let dir = TempDir::new("images-missing");
        assert_eq!(load_images(&dir.0), Ok(ImageSettings::default()));
        assert_eq!(ImageSettings::default().folder, "assets");
        assert_eq!(ImageSettings::default().name, "{document}-{date}-{time}");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[appearance]\neditor_light = \"x\"\n",
        )
        .expect("write");
        assert_eq!(load_images(&dir.0), Ok(ImageSettings::default()));
    }

    #[test]
    fn images_read_values_and_ignore_unknown_keys() {
        let dir = TempDir::new("images-valid");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[images]\nfolder = \"bilder/{document}\"\nname = \"{original}\"\nwebp = true\n",
        )
        .expect("write");
        let images = load_images(&dir.0).expect("load");
        assert_eq!(images.folder, "bilder/{document}");
        assert_eq!(images.name, "{original}");

        fs::write(dir.0.join(SETTINGS_FILE), "[images]\nfolder = \"\"\n").expect("write");
        let images = load_images(&dir.0).expect("load");
        assert_eq!(images.folder, "");
        assert_eq!(images.name, ImageSettings::default().name);
    }

    #[test]
    fn images_with_wrong_values_are_invalid() {
        let dir = TempDir::new("images-invalid");
        for text in [
            "[images",
            "images = 3\n",
            "[images]\nfolder = 3\n",
            "[images]\nname = \"\"\n",
            "[images]\nname = \"  \"\n",
        ] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            assert!(
                matches!(load_images(&dir.0), Err(SettingsError::Invalid(_))),
                "{text}"
            );
        }
    }

    fn report() -> ExportProfile {
        ExportProfile {
            name: "Bericht".into(),
            format: ExportFormat::Docx,
            toc: true,
            number_sections: false,
            reference_doc: Some("vorlagen/bericht.docx".into()),
            css: None,
            cover_image: Some(String::new()),
            args: vec!["--lua-filter=x.lua".into()],
        }
    }

    #[test]
    fn export_defaults_without_file_or_table() {
        let dir = TempDir::new("export-missing");
        assert_eq!(load_export(&dir.0), Ok(ExportSettings::default()));
        fs::write(dir.0.join(SETTINGS_FILE), "[export]\npandoc = \"\"\n").expect("write");
        assert_eq!(load_export(&dir.0), Ok(ExportSettings::default()));
    }

    #[test]
    fn export_profiles_are_read_sorted_and_broken_ones_left_out() {
        let dir = TempDir::new("export-read");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[export]\npandoc = \"/opt/pandoc\"\n\n\
             [export.profiles.zeitung]\nformat = \"epub\"\ncss = \"a.css\"\ncover_image = \"c.png\"\nneu = 1\n\n\
             [export.profiles.\"Bericht\"]\ntoc = true\nnumber_sections = true\nreference_doc = \"r.docx\"\nargs = [\"-V\", \"x\"]\n\n\
             [export.profiles.\"  \"]\nformat = \"docx\"\n\n\
             [export.profiles.pdf]\nformat = \"pdf\"\n\n\
             [export.profiles.schalter]\ntoc = \"ja\"\n\n\
             [export.profiles.liste]\nargs = [1]\n",
        )
        .expect("write");
        let loaded = load_export(&dir.0).expect("load");
        assert_eq!(loaded.pandoc.as_deref(), Some("/opt/pandoc"));
        let names: Vec<&str> = loaded.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Bericht", "zeitung"]);
        let bericht = &loaded.profiles[0];
        assert_eq!(bericht.format, ExportFormat::Docx);
        assert!(bericht.toc && bericht.number_sections);
        assert_eq!(bericht.reference_doc.as_deref(), Some("r.docx"));
        assert_eq!(bericht.args, ["-V", "x"]);
        let zeitung = &loaded.profiles[1];
        assert_eq!(zeitung.format, ExportFormat::Epub);
        assert!(!zeitung.toc && !zeitung.number_sections);
        assert_eq!(zeitung.css.as_deref(), Some("a.css"));
        assert_eq!(zeitung.cover_image.as_deref(), Some("c.png"));
        assert_eq!(loaded.problems.len(), 4, "{:?}", loaded.problems);
        assert!(loaded.problems.iter().any(|p| p.contains("pdf")));
        assert_eq!(
            loaded.names,
            ["zeitung", "Bericht", "pdf", "schalter", "liste"]
        );
    }

    #[test]
    fn export_that_is_no_table_is_invalid() {
        let dir = TempDir::new("export-invalid");
        for text in ["[export", "export = 3\n", "[export]\nprofiles = 1\n"] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            assert!(
                matches!(load_export(&dir.0), Err(SettingsError::Invalid(_))),
                "{text}"
            );
            assert!(
                matches!(
                    save_export_profile(&dir.0, &report()),
                    Err(SettingsError::Invalid(_))
                ),
                "{text}"
            );
            assert_eq!(
                fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
                text
            );
        }
        fs::write(dir.0.join(SETTINGS_FILE), "[export]\npandoc = 1\n").expect("write");
        assert_eq!(load_export(&dir.0).expect("load").problems.len(), 1);
    }

    #[test]
    fn export_profile_save_replace_and_delete_keep_the_rest() {
        let dir = TempDir::new("export-save");
        let config = dir.0.join("amiscara-writer");
        save_export_profile(&config, &report()).expect("save new");
        let loaded = load_export(&config).expect("load");
        let mut expected = report();
        expected.cover_image = None;
        assert_eq!(loaded.profiles, [expected.clone()]);
        let text = fs::read_to_string(config.join(SETTINGS_FILE)).expect("read");
        assert!(!text.contains("cover_image"), "{text}");
        assert!(!text.contains("css"), "{text}");

        let before = "# Kopf\n[format]\nbullet = \"+\" # gern\n\n# Mein Bericht\n[export.profiles.Bericht]\nformat = \"epub\"\n\n[export.profiles.Buch]\nformat = \"epub\"\n";
        fs::write(config.join(SETTINGS_FILE), before).expect("write");
        let mut renamed = report();
        renamed.name = "  Bericht ".into();
        renamed.args.clear();
        save_export_profile(&config, &renamed).expect("replace");
        let after = fs::read_to_string(config.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.starts_with("# Kopf\n[format]\nbullet = \"+\" # gern\n\n# Mein Bericht\n[export.profiles.Bericht]\nformat = \"docx\"\n"),
            "{after}"
        );
        assert!(!after.contains("args"), "{after}");
        let loaded = load_export(&config).expect("load");
        assert_eq!(loaded.profiles.len(), 2);
        assert_eq!(loaded.profiles[0].name, "Bericht");
        assert_eq!(loaded.profiles[0].format, ExportFormat::Docx);
        assert_eq!(
            load_format(&config).expect("format").rules.bullet,
            Bullet::Plus
        );

        delete_export_profile(&config, "Bericht").expect("delete");
        let loaded = load_export(&config).expect("load");
        let names: Vec<&str> = loaded.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Buch"]);
        let after = fs::read_to_string(config.join(SETTINGS_FILE)).expect("read");
        assert!(after.starts_with("# Kopf\n[format]\n"), "{after}");
        delete_export_profile(&config, "Gibt es nicht").expect("missing is ok");
        assert_eq!(
            fs::read_to_string(config.join(SETTINGS_FILE)).expect("read"),
            after
        );
        delete_export_profile(&dir.0.join("leer"), "Bericht").expect("no file is ok");
        assert!(!dir.0.join("leer").exists());
    }

    #[test]
    fn export_inline_tables_and_duplicate_names() {
        let dir = TempDir::new("export-inline");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "export = { pandoc = \"/opt/x/pandoc\", profiles = { Alt = { toc = true } } }\n",
        )
        .expect("write");
        assert_eq!(load_export(&dir.0).expect("load").profiles.len(), 1);
        save_export_profile(&dir.0, &report()).expect("save into inline table");
        let loaded = load_export(&dir.0).expect("load");
        assert_eq!(loaded.pandoc.as_deref(), Some("/opt/x/pandoc"));
        let names: Vec<&str> = loaded.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Alt", "Bericht"]);
        delete_export_profile(&dir.0, "Alt").expect("delete");
        assert_eq!(load_export(&dir.0).expect("load").profiles.len(), 1);

        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[export.profiles.Bericht]\ntoc = true\n[export.profiles.\" Bericht\"]\nformat = \"epub\"\n",
        )
        .expect("write");
        let loaded = load_export(&dir.0).expect("load");
        assert_eq!(loaded.profiles.len(), 1);
        assert!(loaded.profiles[0].toc);
        assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
    }

    #[test]
    fn export_profile_needs_a_name() {
        let dir = TempDir::new("export-name");
        let mut nameless = report();
        nameless.name = "  ".into();
        assert!(matches!(
            save_export_profile(&dir.0, &nameless),
            Err(SettingsError::Invalid(_))
        ));
        assert!(!dir.0.join(SETTINGS_FILE).exists());
    }

    #[test]
    fn export_profile_with_spaces_in_the_name_round_trips() {
        let dir = TempDir::new("export-spaces");
        let mut book = report();
        book.name = "Mein Buch".into();
        book.format = ExportFormat::Epub;
        book.reference_doc = None;
        book.css = Some("/abs/buch.css".into());
        save_export_profile(&dir.0, &book).expect("save");
        let text = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(text.contains("[export.profiles.\"Mein Buch\"]"), "{text}");
        assert!(!text.contains("[export]\n"), "{text}");
        let mut expected = book;
        expected.cover_image = None;
        assert_eq!(load_export(&dir.0).expect("load").profiles, [expected]);
    }
    fn schema_settings(dir: &TempDir, text: &str) {
        fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
    }

    fn folder(dir: &TempDir, path: &str) -> PathBuf {
        let p = dir.0.join(path);
        fs::create_dir_all(&p).expect("mkdir");
        p
    }

    #[test]
    fn schema_none_without_file_table_or_match() {
        let dir = TempDir::new("schema-none");
        let doc = folder(&dir, "Blog").join("a.md");
        assert_eq!(load_front_matter_schema(&dir.0, &doc), Ok(None));
        schema_settings(
            &dir,
            "[appearance]
",
        );
        assert_eq!(load_front_matter_schema(&dir.0, &doc), Ok(None));
        schema_settings(
            &dir,
            "[front_matter]
",
        );
        assert_eq!(load_front_matter_schema(&dir.0, &doc), Ok(None));
        let other = folder(&dir, "Notizen");
        schema_settings(
            &dir,
            &format!(
                "[[front_matter.schema]]\nfolder = {:?}\n",
                other.display().to_string()
            ),
        );
        assert_eq!(load_front_matter_schema(&dir.0, &doc), Ok(None));
    }

    #[test]
    fn schema_is_inherited_and_the_deepest_folder_wins() {
        let dir = TempDir::new("schema-deep");
        let blog = folder(&dir, "Blog");
        let year = folder(&dir, "Blog/2026");
        let text = format!(
            "[[front_matter.schema]]\nfolder = {:?}\nfields = [\n  {{ name = \"title\", type = \"text\", required = true }},\n  {{ name = \"status\", type = \"choice\", values = [\"draft\", \"published\"] }},\n]\n\n[[front_matter.schema]]\nfolder = {:?}\n[[front_matter.schema.fields]]\nname = \"date\"\ntype = \"date\"\n",
            blog.display().to_string(),
            year.display().to_string()
        );
        schema_settings(&dir, &text);

        let top = load_front_matter_schema(&dir.0, &blog.join("a.md"))
            .expect("load")
            .expect("schema");
        assert_eq!(top.folder, blog.display().to_string());
        assert_eq!(top.fields.len(), 2);
        assert_eq!(top.fields[0].name, "title");
        assert!(top.fields[0].required);
        assert_eq!(top.fields[1].kind, FieldKind::Choice);
        assert_eq!(top.fields[1].values, ["draft", "published"]);
        assert!(!top.fields[1].required);

        let sub = folder(&dir, "Blog/Entwürfe");
        let inherited = load_front_matter_schema(&dir.0, &sub.join("b.md"))
            .expect("load")
            .expect("schema");
        assert_eq!(inherited.folder, blog.display().to_string());

        let deep = load_front_matter_schema(&dir.0, &folder(&dir, "Blog/2026/11").join("c.md"))
            .expect("load")
            .expect("schema");
        assert_eq!(deep.folder, year.display().to_string());
        assert_eq!(deep.fields[0].kind, FieldKind::Date);
    }

    #[test]
    fn schema_on_a_tie_takes_the_first_entry() {
        let dir = TempDir::new("schema-tie");
        let blog = folder(&dir, "Blog");
        let name = blog.display().to_string();
        schema_settings(
            &dir,
            &format!(
                "[[front_matter.schema]]\nfolder = {name:?}\nfields = [{{ name = \"a\", type = \"text\" }}]\n[[front_matter.schema]]\nfolder = {:?}\nfields = [{{ name = \"b\", type = \"text\" }}]\n",
                format!("{name}/")
            ),
        );
        let schema = load_front_matter_schema(&dir.0, &blog.join("a.md"))
            .expect("load")
            .expect("schema");
        assert_eq!(schema.fields[0].name, "a");
    }

    #[test]
    fn schema_folder_matches_whole_components_only() {
        let dir = TempDir::new("schema-prefix");
        let blog = folder(&dir, "Blog");
        let blogger = folder(&dir, "Blogger");
        schema_settings(
            &dir,
            &format!(
                "[[front_matter.schema]]\nfolder = {:?}\n",
                blog.display().to_string()
            ),
        );
        assert_eq!(
            load_front_matter_schema(&dir.0, &blogger.join("a.md")),
            Ok(None)
        );
    }

    #[cfg(unix)]
    #[test]
    fn schema_follows_symlinks() {
        let dir = TempDir::new("schema-symlink");
        let real = folder(&dir, "echt/Blog");
        std::os::unix::fs::symlink(&real, dir.0.join("Verknüpfung")).expect("symlink");
        schema_settings(
            &dir,
            &format!(
                "[[front_matter.schema]]\nfolder = {:?}\n",
                dir.0.join("Verknüpfung").display().to_string()
            ),
        );
        let schema = load_front_matter_schema(&dir.0, &real.join("a.md")).expect("load");
        assert!(schema.is_some());
        // And the other way round: the document through the link.
        schema_settings(
            &dir,
            &format!(
                "[[front_matter.schema]]\nfolder = {:?}\n",
                real.display().to_string()
            ),
        );
        let schema =
            load_front_matter_schema(&dir.0, &dir.0.join("Verknüpfung/a.md")).expect("load");
        assert!(schema.is_some());
    }

    #[test]
    fn schema_with_a_broken_entry_is_invalid() {
        let dir = TempDir::new("schema-invalid");
        let doc = folder(&dir, "Blog").join("a.md");
        let cases = [
            ("[front_matter", ""),
            ("front_matter = 1\n", "keine Tabelle"),
            ("[front_matter]\nschema = 1\n", "keine Liste"),
            (
                "[[front_matter.schema]]\nfields = []\n",
                "Nr. 1: folder fehlt",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"\"\n",
                "folder ist leer",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"Blog\"\n",
                "kein absoluter Pfad",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"/x\"\n[[front_matter.schema]]\nfolder = \"/y\"\nfields = [{ name = \"a\", type = \"farbe\" }]\n",
                "Nr. 2: Feld Nr. 1: unbekannter type",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"/x\"\nfields = [{ name = \"s\", type = \"choice\" }]\n",
                "keine values",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"/x\"\nfields = [{ name = \"a\", type = \"text\" }, { name = \"a\", type = \"date\" }]\n",
                "doppelt",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"/x\"\nfields = [{ type = \"text\" }]\n",
                "name fehlt",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"/x\"\nfields = [{ name = \"a\", type = \"text\", required = \"ja\" }]\n",
                "required",
            ),
            (
                "[[front_matter.schema]]\nfolder = \"/x\"\nfields = [{ name = \"a\", type = \"choice\", values = [1] }]\n",
                "values",
            ),
        ];
        for (text, reason) in cases {
            schema_settings(&dir, text);
            match load_front_matter_schema(&dir.0, &doc) {
                Err(SettingsError::Invalid(message)) => {
                    assert!(message.contains(reason), "{text}: {message}");
                    // Only a broken schema names it, not a file that is no TOML.
                    assert_eq!(
                        message.starts_with("front_matter"),
                        !reason.is_empty(),
                        "{message}"
                    );
                }
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    fn mcp_folder(path: &str, right: McpRight) -> McpFolder {
        McpFolder {
            path: path.to_owned(),
            right,
        }
    }

    #[test]
    fn mcp_rights_are_ordered_and_named() {
        assert!(McpRight::None < McpRight::Read);
        assert!(McpRight::Read < McpRight::Suggest);
        assert!(McpRight::Suggest < McpRight::Write);
        assert!(McpRight::Write < McpRight::Manage);
        for right in McpRight::ALL {
            assert_eq!(McpRight::parse(right.as_str()), Some(right));
        }
        assert_eq!(McpRight::parse("alles"), None);
    }

    #[test]
    fn mcp_folders_empty_without_file_or_table() {
        let dir = TempDir::new("mcp-missing");
        assert_eq!(load_mcp_folders(&dir.0), Ok(Vec::new()));
        fs::write(dir.0.join(SETTINGS_FILE), "[mcp]\n").expect("write");
        assert_eq!(load_mcp_folders(&dir.0), Ok(Vec::new()));
    }

    #[test]
    fn mcp_folders_round_trip_in_new_folder() {
        let dir = TempDir::new("mcp-round-trip");
        let config = dir.0.join("amiscara-writer");
        let folders = vec![
            mcp_folder("/Users/a/Notizen", McpRight::Suggest),
            mcp_folder("/Users/a/Notizen/Privat", McpRight::None),
            mcp_folder("/Users/a/Bücher", McpRight::Manage),
        ];
        save_mcp_folders(&config, &folders).expect("save");
        assert_eq!(load_mcp_folders(&config), Ok(folders));
        let text = fs::read_to_string(config.join(SETTINGS_FILE)).expect("read");
        assert!(text.starts_with("[mcp.folders]\n"), "{text}");
        assert!(!text.contains("[mcp]\n"), "{text}");
        assert!(
            text.contains("\"/Users/a/Notizen\" = \"suggest\""),
            "{text}"
        );

        save_mcp_folders(&config, &[]).expect("save");
        assert_eq!(load_mcp_folders(&config), Ok(Vec::new()));
    }

    #[test]
    fn mcp_folders_save_keeps_comments_and_other_entries() {
        let dir = TempDir::new("mcp-comments");
        let before = "# Kopf\n[appearance]\neditor_light = \"papier.css\"\n\n[mcp]\ntoken = \"x\"\n\n[mcp.folders]\n# Notizen\n\"/a\" = \"read\" # erst lesen\n\"/b\" = \"write\"\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_mcp_folders(
            &dir.0,
            &[
                mcp_folder("/a", McpRight::Suggest),
                mcp_folder("/c", McpRight::Read),
            ],
        )
        .expect("save");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.starts_with("# Kopf\n[appearance]\neditor_light = \"papier.css\"\n"),
            "{after}"
        );
        assert!(after.contains("token = \"x\""), "{after}");
        assert!(
            after.contains("# Notizen\n\"/a\" = \"suggest\" # erst lesen\n"),
            "{after}"
        );
        assert!(!after.contains("\"/b\""), "{after}");
        assert_eq!(
            load_mcp_folders(&dir.0),
            Ok(vec![
                mcp_folder("/a", McpRight::Suggest),
                mcp_folder("/c", McpRight::Read)
            ])
        );
        assert_eq!(
            load_appearance(&dir.0).expect("load").editor_light,
            "papier.css"
        );
    }

    #[test]
    fn mcp_folders_in_a_file_with_only_comments() {
        let dir = TempDir::new("mcp-only-comments");
        fs::write(dir.0.join(SETTINGS_FILE), "# Kopf\n").expect("write");
        save_mcp_folders(&dir.0, &[mcp_folder("/a", McpRight::Read)]).expect("save");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(after.starts_with("# Kopf\n[mcp.folders]\n"), "{after}");
    }

    #[test]
    fn mcp_folders_with_wrong_values_are_invalid() {
        let dir = TempDir::new("mcp-invalid");
        for text in [
            "[mcp",
            "mcp = 1\n",
            "[mcp]\nfolders = 1\n",
            "[mcp.folders]\n\"relativ/pfad\" = \"read\"\n",
            "[mcp.folders]\n\"/a\" = \"alles\"\n",
            "[mcp.folders]\n\"/a\" = 1\n",
        ] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            assert!(
                matches!(load_mcp_folders(&dir.0), Err(SettingsError::Invalid(_))),
                "{text}"
            );
        }
        for text in ["mcp = 1\n", "[mcp]\nfolders = 1\n"] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            let err = save_mcp_folders(&dir.0, &[mcp_folder("/a", McpRight::Read)])
                .expect_err("must fail");
            assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
            assert_eq!(
                fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
                text
            );
        }
        let err = save_mcp_folders(&dir.0, &[mcp_folder("relativ", McpRight::Read)])
            .expect_err("relative");
        assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
    }

    fn ai_folder(path: &str, rule: AiRule) -> AiFolder {
        AiFolder {
            path: path.to_owned(),
            rule,
        }
    }

    #[test]
    fn ai_rules_are_named() {
        for rule in AiRule::ALL {
            assert_eq!(AiRule::parse(rule.as_str()), Some(rule));
        }
        assert_eq!(AiRule::parse("alles"), None);
    }

    #[test]
    fn ai_defaults_without_file_or_table() {
        let dir = TempDir::new("ai-missing");
        let defaults = AiSettings {
            providers: Vec::new(),
            preview: true,
            claude_code_path: None,
            anthropic_model: None,
            openai_model: None,
            ollama_model: None,
            lm_studio_model: None,
            ollama_url: None,
            lm_studio_url: None,
            folders: Vec::new(),
        };
        assert_eq!(load_ai(&dir.0), Ok(defaults.clone()));
        // Keys of other versions are ignored, a wrong `preview` or
        // `model` and an empty `model` too.
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[ai]\nprovider = \"ollama\"\npreview = \"ja\"\n\n[ai.anthropic]\nmodel = 5\n\n[ai.openai]\nmodel = \" \"\n",
        )
        .expect("write");
        assert_eq!(load_ai(&dir.0), Ok(defaults));
    }

    #[test]
    fn ai_reads_providers_path_and_folders() {
        let dir = TempDir::new("ai-read");
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[ai]\nproviders = [\"claude-code\", \"ollama\"]\npreview = false\n\n[ai.claude-code]\npath = \"bin/claude\"\n\n[ai.folders]\n\"/a/Privat\" = \"none\"\n\"/a/Kunden\" = \"local\"\n",
        )
        .expect("write");
        let ai = load_ai(&dir.0).expect("load");
        assert_eq!(ai.providers, ["claude-code", "ollama"]);
        assert!(!ai.preview);
        assert_eq!(
            ai.claude_code_path,
            Some(dir.0.join("bin/claude").to_string_lossy().into_owned())
        );
        assert_eq!(
            ai.folders,
            [
                ai_folder("/a/Privat", AiRule::None),
                ai_folder("/a/Kunden", AiRule::Local)
            ]
        );
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[ai.claude-code]\npath = \"/opt/claude\"\n",
        )
        .expect("write");
        assert_eq!(
            load_ai(&dir.0).expect("load").claude_code_path.as_deref(),
            Some("/opt/claude")
        );
    }

    #[test]
    fn mcp_port_defaults_and_reads() {
        let dir = TempDir::new("mcp-port");
        // Writer's own port, so another app on this computer keeps its own.
        assert_eq!(DEFAULT_MCP_PORT, 47322);
        assert_eq!(load_mcp_port(&dir.0), Ok(DEFAULT_MCP_PORT));
        fs::write(dir.0.join(SETTINGS_FILE), "[appearance]\n").expect("write");
        assert_eq!(load_mcp_port(&dir.0), Ok(DEFAULT_MCP_PORT));
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[mcp.folders]\n\"/a\" = \"read\"\n",
        )
        .expect("write");
        assert_eq!(load_mcp_port(&dir.0), Ok(DEFAULT_MCP_PORT));
        fs::write(
            dir.0.join(SETTINGS_FILE),
            "[mcp]\nport = 5000\n\n[mcp.folders]\n\"/a\" = \"read\"\n",
        )
        .expect("write");
        assert_eq!(load_mcp_port(&dir.0), Ok(5000));
        // The folders do not see the port as a folder.
        assert_eq!(
            load_mcp_folders(&dir.0),
            Ok(vec![mcp_folder("/a", McpRight::Read)])
        );
    }

    #[test]
    fn ai_with_wrong_values_is_invalid() {
        let dir = TempDir::new("ai-invalid");
        for text in [
            "[ai",
            "ai = 1\n",
            "[ai]\nproviders = \"claude-code\"\n",
            "[ai]\nproviders = [1]\n",
            "[ai]\nproviders = [\"claude-code\", \"claude-code\"]\n",
            "[ai]\nfolders = 1\n",
            "[ai.folders]\n\"relativ\" = \"none\"\n",
            "[ai.folders]\n\"/a\" = \"alles\"\n",
            "[ai.folders]\n\"/a\" = 1\n",
        ] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            assert!(
                matches!(load_ai(&dir.0), Err(SettingsError::Invalid(_))),
                "{text}"
            );
        }
        for text in ["ai = 1\n", "[ai]\nfolders = 1\n"] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            let err =
                save_ai_folders(&dir.0, &[ai_folder("/a", AiRule::None)]).expect_err("must fail");
            assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
            assert_eq!(
                fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
                text
            );
        }
        let twice = ["a".to_owned(), "a".to_owned()];
        assert!(matches!(
            save_ai_providers(&dir.0, &twice),
            Err(SettingsError::Invalid(_))
        ));
        assert!(matches!(
            save_ai_folders(&dir.0, &[ai_folder("relativ", AiRule::None)]),
            Err(SettingsError::Invalid(_))
        ));
    }

    #[test]
    fn ai_round_trip_keeps_comments_and_other_entries() {
        let dir = TempDir::new("ai-round-trip");
        let config = dir.0.join("amiscara-writer");
        save_ai_folders(&config, &[ai_folder("/a/Privat", AiRule::None)]).expect("folders");
        save_ai_providers(&config, &["claude-code".to_owned()]).expect("providers");
        save_ai_preview(&config, false).expect("preview");
        let ai = load_ai(&config).expect("load");
        assert_eq!(ai.providers, ["claude-code"]);
        assert!(!ai.preview);
        assert_eq!(ai.folders, [ai_folder("/a/Privat", AiRule::None)]);

        let before = "# Kopf\n[appearance]\neditor_light = \"papier.css\"\n\n[ai]\n# Reihenfolge\nproviders = [\"ollama\"] # erst lokal\n\n[ai.claude-code]\npath = \"/opt/claude\"\n\n[ai.folders]\n# Privat\n\"/a\" = \"none\" # nie\n\"/b\" = \"local\"\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_ai_providers(&dir.0, &["claude-code".to_owned(), "ollama".to_owned()])
            .expect("providers");
        save_ai_preview(&dir.0, false).expect("preview");
        save_ai_folders(
            &dir.0,
            &[
                ai_folder("/a", AiRule::Local),
                ai_folder("/c", AiRule::None),
            ],
        )
        .expect("folders");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.starts_with("# Kopf\n[appearance]\neditor_light = \"papier.css\"\n"),
            "{after}"
        );
        assert!(
            after.contains(
                "# Reihenfolge\nproviders = [\"claude-code\", \"ollama\"] # erst lokal\n"
            ),
            "{after}"
        );
        assert!(
            after.contains("# Privat\n\"/a\" = \"local\" # nie\n"),
            "{after}"
        );
        assert!(!after.contains("\"/b\""), "{after}");
        let ai = load_ai(&dir.0).expect("load");
        assert_eq!(ai.providers, ["claude-code", "ollama"]);
        assert!(!ai.preview);
        assert_eq!(ai.claude_code_path.as_deref(), Some("/opt/claude"));
        assert_eq!(
            ai.folders,
            [
                ai_folder("/a", AiRule::Local),
                ai_folder("/c", AiRule::None)
            ]
        );
        assert_eq!(
            load_appearance(&dir.0).expect("load").editor_light,
            "papier.css"
        );
    }

    #[test]
    fn ai_models_round_trip_keeps_comments() {
        let dir = TempDir::new("ai-model");
        let config = dir.0.join("neu");
        // Removing from a missing file writes nothing.
        save_ai_model(&config, "openai", None).expect("nichts");
        assert!(!config.join(SETTINGS_FILE).exists());
        save_ai_model(&config, "anthropic", Some(" claude-haiku-5-5 ")).expect("sichern");
        assert_eq!(
            fs::read_to_string(config.join(SETTINGS_FILE)).expect("read"),
            "[ai.anthropic]\nmodel = \"claude-haiku-5-5\"\n"
        );
        let ai = load_ai(&config).expect("load");
        assert_eq!(ai.anthropic_model.as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(ai.openai_model, None);
        assert!(ai.providers.is_empty());

        let before = "# Kopf\n[ai]\nproviders = [\"anthropic\", \"openai\"]\n\n[ai.openai]\n# gewählt\nmodel = \"gpt-alt\" # neu\nfremd = 1\n\n[ai.anthropic]\nmodel = \"claude-opus-5-5\"\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_ai_model(&dir.0, "openai", Some("gpt-neu")).expect("openai");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.contains("# gewählt\nmodel = \"gpt-neu\" # neu\nfremd = 1\n"),
            "{after}"
        );
        save_ai_model(&dir.0, "anthropic", Some("")).expect("anthropic");
        save_ai_model(&dir.0, "openai", None).expect("openai weg");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        // The comment above a removed model goes with it, the rest stays.
        assert_eq!(
            after,
            "# Kopf\n[ai]\nproviders = [\"anthropic\", \"openai\"]\n\n[ai.openai]\nfremd = 1\n"
        );
        let ai = load_ai(&dir.0).expect("load");
        assert_eq!(ai.providers, ["anthropic", "openai"]);
        assert_eq!(ai.anthropic_model, None);
        assert_eq!(ai.openai_model, None);
    }

    #[test]
    fn ai_local_models_and_urls_round_trip_keeps_comments() {
        let dir = TempDir::new("ai-url");
        let before = "# Kopf\n[ai]\nproviders = [\"ollama\"]\n\n[ai.ollama]\n# Server\nurl = \"http://alt:11434\" # Heimnetz\n";
        fs::write(dir.0.join(SETTINGS_FILE), before).expect("write");
        save_ai_model(&dir.0, "ollama", Some(" qwen3:8b ")).expect("ollama");
        save_ai_url(&dir.0, "ollama", Some("http://neu:11434")).expect("url");
        save_ai_model(&dir.0, "lm-studio", Some("gemma")).expect("lm studio");
        save_ai_url(&dir.0, "lm-studio", Some("http://localhost:1235")).expect("url");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(
            after.contains("# Server\nurl = \"http://neu:11434\" # Heimnetz\n"),
            "{after}"
        );
        let ai = load_ai(&dir.0).expect("load");
        assert_eq!(ai.ollama_model.as_deref(), Some("qwen3:8b"));
        assert_eq!(ai.ollama_url.as_deref(), Some("http://neu:11434"));
        assert_eq!(ai.lm_studio_model.as_deref(), Some("gemma"));
        assert_eq!(ai.lm_studio_url.as_deref(), Some("http://localhost:1235"));

        // An empty address removes it, the table goes when it is empty.
        save_ai_url(&dir.0, "lm-studio", Some(" ")).expect("weg");
        save_ai_model(&dir.0, "lm-studio", None).expect("weg");
        let after = fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read");
        assert!(!after.contains("lm-studio"), "{after}");
        let ai = load_ai(&dir.0).expect("load");
        assert_eq!(ai.lm_studio_url, None);
        assert_eq!(ai.lm_studio_model, None);

        // Only the local servers have an address.
        for id in ["anthropic", "openai", "chatgpt"] {
            match save_ai_url(&dir.0, id, Some("http://x")) {
                Err(SettingsError::Invalid(message)) => {
                    assert_eq!(
                        message,
                        format!("Der Anbieter {id} hat keine eigene Adresse")
                    );
                }
                other => panic!("{id}: {other:?}"),
            }
        }
        fs::write(dir.0.join(SETTINGS_FILE), "[ai.ollama.url]\nx = 1\n").expect("write");
        assert!(matches!(
            save_ai_url(&dir.0, "ollama", Some("http://x")),
            Err(SettingsError::Invalid(_))
        ));
    }

    #[test]
    fn ai_model_of_other_providers_or_wrong_tables_is_invalid() {
        let dir = TempDir::new("ai-model-invalid");
        assert!(matches!(
            save_ai_model(&dir.0, "chatgpt", Some("gpt-x")),
            Err(SettingsError::Invalid(_))
        ));
        for text in [
            "ai = 1\n",
            "[ai]\nanthropic = 1\n",
            "[ai.anthropic.model]\nx = 1\n",
        ] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            assert!(
                matches!(
                    save_ai_model(&dir.0, "anthropic", Some("m")),
                    Err(SettingsError::Invalid(_))
                ),
                "{text}"
            );
            assert_eq!(
                fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
                text
            );
        }
    }

    #[test]
    fn ai_deepest_folder_wins() {
        let dir = TempDir::new("ai-rule");
        let root = dir.0.join("Notizen");
        fs::create_dir_all(root.join("Privat/Offen")).expect("dirs");
        fs::create_dir_all(dir.0.join("Notizen-Archiv")).expect("dirs");
        let path = |p: &str| root.join(p).to_string_lossy().into_owned();
        let folders = [
            ai_folder(&path(""), AiRule::Local),
            ai_folder(&path("Privat"), AiRule::None),
            ai_folder(&path("Privat/Offen"), AiRule::All),
        ];
        assert_eq!(ai_rule_for(&folders, &root.join("a.md")), AiRule::Local);
        assert_eq!(
            ai_rule_for(&folders, &root.join("Privat/b.md")),
            AiRule::None
        );
        assert_eq!(
            ai_rule_for(&folders, &root.join("Privat/Offen/c.md")),
            AiRule::All
        );
        // A document not saved yet counts by its folder.
        assert_eq!(
            ai_rule_for(&folders, &root.join("Privat/neu.md")),
            AiRule::None
        );
        // Whole components only, and without a rule everything is allowed.
        assert_eq!(
            ai_rule_for(&folders, &dir.0.join("Notizen-Archiv/d.md")),
            AiRule::All
        );
        assert_eq!(ai_rule_for(&[], &root.join("a.md")), AiRule::All);
        // A folder moved away holds nothing any more.
        let moved = [ai_folder(&path("Weg"), AiRule::None)];
        assert_eq!(ai_rule_for(&moved, &root.join("a.md")), AiRule::All);
    }

    #[cfg(unix)]
    #[test]
    fn ai_folder_through_symlink() {
        let dir = TempDir::new("ai-symlink");
        let real = dir.0.join("echt");
        fs::create_dir_all(&real).expect("dir");
        let link = dir.0.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");
        let folders = [ai_folder(&link.to_string_lossy(), AiRule::None)];
        assert_eq!(ai_rule_for(&folders, &real.join("a.md")), AiRule::None);
        // A new file in a folder not created yet, reached over the link.
        assert_eq!(
            ai_rule_for(&folders, &link.join("neu/tiefer/a.md")),
            AiRule::None
        );
        let folders = [ai_folder(&real.to_string_lossy(), AiRule::None)];
        assert_eq!(ai_rule_for(&folders, &link.join("neu/a.md")), AiRule::None);
    }

    #[test]
    fn mcp_port_with_wrong_values_is_invalid() {
        let dir = TempDir::new("mcp-port-invalid");
        for text in [
            "[mcp",
            "mcp = 1\n",
            "[mcp]\nport = 0\n",
            "[mcp]\nport = 65536\n",
            "[mcp]\nport = -1\n",
            "[mcp]\nport = \"47321\"\n",
            "[mcp]\nport = 1.5\n",
        ] {
            fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
            assert!(
                matches!(load_mcp_port(&dir.0), Err(SettingsError::Invalid(_))),
                "{text}"
            );
        }
    }

    #[test]
    fn moving_a_folder_moves_its_rules_and_those_of_subfolders() {
        let dir = TempDir::new("move-rules");
        save_mcp_folders(
            &dir.0,
            &[
                mcp_folder("/w/Notizen", McpRight::Suggest),
                mcp_folder("/w/Notizen/Privat", McpRight::None),
                mcp_folder("/w/Notizen2", McpRight::Write),
                mcp_folder("/w/Neu", McpRight::Read),
                mcp_folder("/w/Anders", McpRight::Manage),
            ],
        )
        .expect("mcp");
        save_ai_folders(
            &dir.0,
            &[
                ai_folder("/w/Notizen/Privat", AiRule::None),
                ai_folder("/w/Notizen2", AiRule::Local),
                ai_folder("/w/Anders", AiRule::All),
            ],
        )
        .expect("ai");
        move_folder_rules(&dir.0, Path::new("/w/Notizen"), Path::new("/w/Neu")).expect("move");
        // The order in the file is not part of the rules.
        let mut mcp = load_mcp_folders(&dir.0).expect("load");
        mcp.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(
            mcp,
            [
                mcp_folder("/w/Anders", McpRight::Manage),
                mcp_folder("/w/Neu", McpRight::Suggest),
                mcp_folder("/w/Neu/Privat", McpRight::None),
                mcp_folder("/w/Notizen2", McpRight::Write),
            ]
        );
        let mut ai = load_ai(&dir.0).expect("load").folders;
        ai.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(
            ai,
            [
                ai_folder("/w/Anders", AiRule::All),
                ai_folder("/w/Neu/Privat", AiRule::None),
                ai_folder("/w/Notizen2", AiRule::Local),
            ]
        );
    }

    #[test]
    fn moving_a_folder_without_rules_writes_nothing() {
        let dir = TempDir::new("move-rules-none");
        move_folder_rules(&dir.0, Path::new("/w/a"), Path::new("/w/b")).expect("move");
        assert!(!dir.0.join(SETTINGS_FILE).exists());
        let text = "# Kopf\n[mcp.folders]\n\"/x\" = \"read\"\n";
        fs::write(dir.0.join(SETTINGS_FILE), text).expect("write");
        move_folder_rules(&dir.0, Path::new("/w/a"), Path::new("/w/b")).expect("move");
        assert_eq!(
            fs::read_to_string(dir.0.join(SETTINGS_FILE)).expect("read"),
            text
        );
        let err =
            move_folder_rules(&dir.0, Path::new("a"), Path::new("/w/b")).expect_err("relative");
        assert!(matches!(err, SettingsError::Invalid(_)), "{err:?}");
    }
}
