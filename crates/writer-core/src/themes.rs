//! Themes for the editor and the preview: two built in (`light`, `dark`),
//! own themes are CSS files in `themes/` inside the configuration folder.
//! The CSS of the built-in themes lives in the editor surface; the core
//! only lists IDs and reads own files.

use std::fs;
use std::path::Path;

use crate::settings::SettingsError;

/// ID of the built-in light theme.
pub const LIGHT: &str = "light";
/// ID of the built-in dark theme.
pub const DARK: &str = "dark";
/// Folder of own themes inside the configuration folder.
pub const THEMES_DIR: &str = "themes";

/// A theme to choose from. `id` is `light`, `dark` or the file name of an
/// own theme (with `.css`), `name` is shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeInfo {
    pub id: String,
    pub name: String,
}

/// `true` for `light` and `dark`.
#[must_use]
pub fn is_builtin(id: &str) -> bool {
    id == LIGHT || id == DARK
}

fn has_css_extension(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("css"))
}

/// A plain `.css` file name in `themes/`: not hidden, no `/`, `\`, `:`
/// or `..`. Listing and reading use the same rule.
fn is_own_theme_id(id: &str) -> bool {
    !is_builtin(id)
        && !id.starts_with('.')
        && !id.contains(['/', '\\', ':'])
        && !id.contains("..")
        && has_css_extension(id)
}

/// Themes to choose from: first „Hell“ and „Dunkel“, then the regular
/// `*.css` files in `themes/` (extension in any case, hidden files left
/// out), sorted by name without regard to case. A missing or unreadable
/// folder gives only the two built-in themes.
#[must_use]
pub fn list_themes(config_dir: &Path) -> Vec<ThemeInfo> {
    let mut own: Vec<ThemeInfo> = fs::read_dir(config_dir.join(THEMES_DIR))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                // Follows symlinks, so linked themes count as files.
                .filter(|entry| fs::metadata(entry.path()).is_ok_and(|m| m.is_file()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|file| is_own_theme_id(file))
                .filter_map(|file| {
                    let name = Path::new(&file).file_stem()?.to_str()?.to_owned();
                    Some(ThemeInfo { id: file, name })
                })
                .collect()
        })
        .unwrap_or_default();
    own.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut themes = vec![
        ThemeInfo {
            id: LIGHT.to_owned(),
            name: "Hell".to_owned(),
        },
        ThemeInfo {
            id: DARK.to_owned(),
            name: "Dunkel".to_owned(),
        },
    ];
    themes.extend(own);
    themes
}

/// Reads the CSS of the own theme `id` from `themes/`.
///
/// # Errors
///
/// [`SettingsError::Read`] for a built-in ID, an ID that is not a plain
/// `.css` file name (`/`, `\`, `:`, `..`), a missing or unreadable file and a
/// file that is not UTF-8.
pub fn read_theme(config_dir: &Path, id: &str) -> Result<String, SettingsError> {
    if !is_own_theme_id(id) {
        return Err(SettingsError::Read(format!(
            "„{id}“ ist kein eigenes Theme"
        )));
    }
    let bytes = fs::read(config_dir.join(THEMES_DIR).join(id))
        .map_err(|e| SettingsError::Read(format!("Theme „{id}“: {e}")))?;
    String::from_utf8(bytes)
        .map_err(|_| SettingsError::Read(format!("Theme „{id}“ ist nicht in UTF-8 kodiert")))
}

#[cfg(test)]
mod tests {
    use super::{THEMES_DIR, ThemeInfo, list_themes, read_theme};
    use crate::settings::SettingsError;
    use crate::settings::tests::TempDir;
    use std::fs;

    fn ids(themes: &[ThemeInfo]) -> Vec<&str> {
        themes.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn missing_folder_gives_builtin_themes() {
        let dir = TempDir::new("themes-missing");
        let themes = list_themes(&dir.0);
        assert_eq!(ids(&themes), ["light", "dark"]);
        assert_eq!(themes[0].name, "Hell");
        assert_eq!(themes[1].name, "Dunkel");
    }

    #[test]
    fn own_themes_follow_sorted_by_name() {
        let dir = TempDir::new("themes-sorted");
        let themes_dir = dir.0.join(THEMES_DIR);
        fs::create_dir_all(themes_dir.join("ordner.css")).expect("dir");
        for file in [
            "zebra.css",
            "Apfel.CSS",
            "birne.css",
            ".versteckt.css",
            "notiz.txt",
        ] {
            fs::write(themes_dir.join(file), "body {}").expect("write");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(themes_dir.join("birne.css"), themes_dir.join("link.css"))
            .expect("symlink");
        let themes = list_themes(&dir.0);
        let expected: &[&str] = if cfg!(unix) {
            &[
                "light",
                "dark",
                "Apfel.CSS",
                "birne.css",
                "link.css",
                "zebra.css",
            ]
        } else {
            &["light", "dark", "Apfel.CSS", "birne.css", "zebra.css"]
        };
        assert_eq!(ids(&themes), expected);
        assert_eq!(themes[2].name, "Apfel");
    }

    #[test]
    fn reads_own_theme() {
        let dir = TempDir::new("themes-read");
        let themes_dir = dir.0.join(THEMES_DIR);
        fs::create_dir_all(&themes_dir).expect("dir");
        fs::write(themes_dir.join("papier.css"), ".cm-editor { color: red; }").expect("write");
        assert_eq!(
            read_theme(&dir.0, "papier.css"),
            Ok(".cm-editor { color: red; }".to_owned())
        );
        fs::write(themes_dir.join("latin1.css"), b"/* Gr\xfc\xdfe */").expect("write");
        assert!(matches!(
            read_theme(&dir.0, "latin1.css"),
            Err(SettingsError::Read(_))
        ));
        assert!(matches!(
            read_theme(&dir.0, "fehlt.css"),
            Err(SettingsError::Read(_))
        ));
    }

    #[test]
    fn rejects_builtin_and_paths_outside_the_folder() {
        let dir = TempDir::new("themes-escape");
        fs::write(dir.0.join("geheim.css"), "x").expect("write");
        fs::create_dir_all(dir.0.join(THEMES_DIR)).expect("dir");
        for id in [
            "light",
            "dark",
            "",
            "../geheim.css",
            "..",
            "sub/x.css",
            "sub\\x.css",
            "/etc/x.css",
            "C:x.css",
            "papier.txt",
        ] {
            assert!(
                matches!(read_theme(&dir.0, id), Err(SettingsError::Read(_))),
                "{id}"
            );
        }
    }
}
