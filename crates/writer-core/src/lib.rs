//! Core of Amiscara Writer. The app shells (SwiftUI on the Mac, Tauri on
//! Windows and Linux) build on this crate; `writer-ffi` exposes it to Swift.
//!
//! # Provenance
//!
//! Copied from Amiscara Edit
//! (<https://github.com/toolwerk/amiscara-edit>), `crates/edit-core`,
//! commit `e793f83921bf6d2112e4925eb064bed02e57cc7e`. References to
//! `docs/...` and to issue numbers in this crate mean that repository.

pub mod agents;
pub mod dir;
pub mod document;
pub mod files;
pub mod images;
pub mod launch;
pub mod links;
pub mod open;
pub mod palette;
pub mod rename;
pub mod settings;
pub mod snippets;
pub mod themes;

pub use agents::{AgentImport, AgentReport, check_agent_file};
pub use dir::{DirEntryKind, EntryInfo, FolderAnchor, OpenDir, ReplaceError};
pub use document::{DiskChange, Document, DocumentError, LineEnding, TextFormat, Watch};
pub use files::{Cleanup, FileIndex, FileIndexError, Moved};
pub use images::{ImageError, StoredImage, document_image, is_image, store_image, store_image_now};
pub use launch::{LaunchError, LaunchRequest, append_text, parse_url};
pub use links::{FolderCheck, check_document, check_folder};
pub use open::{
    OpenRefusal, SECOND_NAME_MESSAGE, WriteRefusal, create_folder_below, open_below, replace_below,
};
pub use rename::rename_exclusive;
pub use settings::{
    AiFolder, AiRule, AiSettings, Appearance, DEFAULT_MCP_PORT, ExportFormat, ExportProfile,
    ExportSettings, FieldKind, FormatSettings, FrontMatterSchema, ImageSettings, LintSettings,
    McpFolder, McpRight, SchemaField, SettingsError, ai_rule_for, delete_export_profile, load_ai,
    load_appearance, load_export, load_format, load_front_matter_schema, load_images, load_lint,
    load_mcp_folders, load_mcp_port, move_folder_rules, resolved, save_ai_folders, save_ai_model,
    save_ai_preview, save_ai_providers, save_ai_url, save_appearance, save_export_profile,
    save_format_on_save, save_lint_enabled, save_mcp_folders,
};
pub use snippets::{
    Expanded, SnippetError, SnippetInfo, create_document, create_from_template,
    create_from_template_now, expand_snippet, expand_snippet_now,
};
pub use themes::{ThemeInfo, list_themes, read_theme};
pub use writer_markdown::agents::{AgentKind, Hint, Section, Severity};
pub use writer_markdown::links::{LinkFinding, LinkProblem};
pub use writer_markdown::{
    Bullet, FormatOutcome, FormatRule, FormatRules, HeadingStyle, LintHint, LintRule, LintRules,
    format, lint,
};

/// Version of the core, taken from the workspace version.
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_is_semver() {
        let parts: Vec<&str> = version().split('.').collect();
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| p.parse::<u32>().is_ok()));
    }
}
