//! Command palette: fuzzy ranking of command titles, the list of recently
//! used commands in `palette.json` of the data folder and labels for
//! shortcuts. The shells build the entries; the logic lives here so the
//! desktop app can share it.

use std::cmp::Ordering;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// File in the data folder that keeps the recently used commands.
pub const RECENT_FILE: &str = "palette.json";

/// Most commands kept in the list of recently used ones.
pub const RECENT_MAX: usize = 20;

/// A command shown in the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Stable ID, e.g. `app.save` or `editor.moveLineUp`.
    pub id: String,
    /// Title the query is matched against.
    pub title: String,
}

/// Indices into `entries` in the order of display.
///
/// An empty query (only white space) lists every entry: first those in
/// `recent` in its order (unknown IDs are skipped), then the rest by title
/// ignoring case. Otherwise only entries whose title matches the query
/// fuzzily (letters in order, gaps allowed, case ignored, accents ignored
/// for a query without accents): recently used hits first in the
/// order of `recent`, then the best score, the shorter title, the title.
#[must_use]
pub fn rank(entries: &[Entry], query: &str, recent: &[String]) -> Vec<usize> {
    let recent_pos = |entry: &Entry| recent.iter().position(|id| *id == entry.id);
    if query.trim().is_empty() {
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by(|&a, &b| {
            let (ea, eb) = (&entries[a], &entries[b]);
            by_recent(recent_pos(ea), recent_pos(eb)).then_with(|| by_title(ea, eb))
        });
        return order;
    }

    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::new(
        query,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut buf = Vec::new();
    let mut hits: Vec<(usize, u32)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let score = pattern.score(Utf32Str::new(&entry.title, &mut buf), &mut matcher)?;
            Some((index, score))
        })
        .collect();
    hits.sort_by(|&(a, sa), &(b, sb)| {
        let (ea, eb) = (&entries[a], &entries[b]);
        by_recent(recent_pos(ea), recent_pos(eb))
            .then_with(|| sb.cmp(&sa))
            .then_with(|| ea.title.chars().count().cmp(&eb.title.chars().count()))
            .then_with(|| by_title(ea, eb))
    });
    hits.into_iter().map(|(index, _)| index).collect()
}

/// Recently used before the rest, among them the newest first.
fn by_recent(a: Option<usize>, b: Option<usize>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn by_title(a: &Entry, b: &Entry) -> Ordering {
    a.title
        .to_lowercase()
        .cmp(&b.title.to_lowercase())
        .then_with(|| a.title.cmp(&b.title))
        .then_with(|| a.id.cmp(&b.id))
}

/// IDs of the recently used commands in `data_dir`, newest first. A
/// missing or broken file gives an empty list.
#[must_use]
pub fn load_recent(data_dir: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(data_dir.join(RECENT_FILE)) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let Some(list) = value.get("recent").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut recent: Vec<String> = Vec::new();
    for id in list.iter().filter_map(serde_json::Value::as_str) {
        if !recent.iter().any(|known| known == id) {
            recent.push(id.to_owned());
        }
        if recent.len() == RECENT_MAX {
            break;
        }
    }
    recent
}

/// Puts `id` in front of the recently used commands in `data_dir`, without
/// doubles and at most [`RECENT_MAX`]. Creates the folder if needed and
/// replaces the file atomically.
///
/// # Errors
///
/// The folder cannot be created or the file cannot be written.
pub fn remember(data_dir: &Path, id: &str) -> io::Result<()> {
    let mut recent = load_recent(data_dir);
    recent.retain(|known| known != id);
    recent.insert(0, id.to_owned());
    recent.truncate(RECENT_MAX);

    fs::create_dir_all(data_dir)?;
    let text = serde_json::to_string_pretty(&serde_json::json!({ "recent": recent }))
        .map_err(io::Error::other)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".palette.")
        .suffix(".amiscara-tmp")
        .tempfile_in(data_dir)?;
    temp.write_all(text.as_bytes())?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(data_dir.join(RECENT_FILE))
        .map_err(|e| e.error)?;
    Ok(())
}

/// Label of a shortcut in CodeMirror notation (`Mod-Shift-k`, `Alt--`):
/// on the Mac symbols in the order ⌃⌥⇧⌘ (`Mod` and `Meta` are ⌘, `Ctrl`
/// is ⌃), otherwise `Strg+Alt+Umschalt+K`. The key comes in capitals,
/// arrows as ↑↓←→, `Enter` as ↩, `Backspace` as ⌫, `Escape` as ⎋ and `Tab`
/// as ⇥ on the Mac. `None` for an invalid shortcut.
#[must_use]
pub fn key_label(key: &str, mac: bool) -> Option<String> {
    const MODIFIERS: [&str; 5] = ["Mod", "Ctrl", "Alt", "Shift", "Meta"];
    let mut rest = key;
    let mut seen: Vec<&str> = Vec::new();
    while rest.chars().count() > 1 {
        let Some((head, tail)) = rest.split_once('-') else {
            break;
        };
        if !MODIFIERS.contains(&head) || seen.contains(&head) {
            return None;
        }
        seen.push(head);
        rest = tail;
    }
    let single = rest.chars().count() == 1 && !rest.chars().any(char::is_whitespace);
    let named = rest.chars().count() > 1 && rest.chars().all(char::is_alphanumeric);
    if !(single || (named && !MODIFIERS.contains(&rest))) {
        return None;
    }

    let has = |name: &str| seen.contains(&name);
    let command = has("Meta") || (mac && has("Mod"));
    let control = has("Ctrl") || (!mac && has("Mod"));
    let alt = has("Alt");
    let shift = has("Shift");
    let name = key_name(rest, mac);
    if mac {
        let mut out = String::new();
        for (on, symbol) in [(control, "⌃"), (alt, "⌥"), (shift, "⇧"), (command, "⌘")] {
            if on {
                out.push_str(symbol);
            }
        }
        out.push_str(&name);
        Some(out)
    } else {
        let mut parts: Vec<&str> = Vec::new();
        for (on, word) in [
            (control, "Strg"),
            (alt, "Alt"),
            (shift, "Umschalt"),
            (has("Meta"), "Meta"),
        ] {
            if on {
                parts.push(word);
            }
        }
        parts.push(&name);
        Some(parts.join("+"))
    }
}

/// The key of a shortcut as shown to the user.
fn key_name(key: &str, mac: bool) -> String {
    let named = match (key, mac) {
        ("ArrowUp", _) => Some("↑"),
        ("ArrowDown", _) => Some("↓"),
        ("ArrowLeft", _) => Some("←"),
        ("ArrowRight", _) => Some("→"),
        ("Enter", true) => Some("↩"),
        ("Backspace", true) => Some("⌫"),
        ("Escape", true) => Some("⎋"),
        ("Tab", true) => Some("⇥"),
        ("Enter", false) => Some("Enter"),
        ("Backspace", false) => Some("Rücktaste"),
        ("Escape", false) => Some("Esc"),
        ("Tab", false) => Some("Tab"),
        _ => None,
    };
    match named {
        Some(name) => name.to_owned(),
        None if key.chars().count() == 1 => key.to_uppercase(),
        None => key.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn entries(titles: &[(&str, &str)]) -> Vec<Entry> {
        titles
            .iter()
            .map(|(id, title)| Entry {
                id: (*id).to_owned(),
                title: (*title).to_owned(),
            })
            .collect()
    }

    fn ids<'a>(list: &'a [Entry], order: &[usize]) -> Vec<&'a str> {
        order.iter().map(|&i| list[i].id.as_str()).collect()
    }

    fn sample() -> Vec<Entry> {
        entries(&[
            ("up", "Zeile nach oben verschieben"),
            ("down", "Zeile nach unten verschieben"),
            ("wrap", "Zeilen umbrechen"),
            ("save", "Sichern"),
            ("foot", "Fußnote einfügen"),
            ("open", "Öffnen …"),
        ])
    }

    fn recent(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn empty_list_gives_nothing() {
        assert!(rank(&[], "", &[]).is_empty());
        assert!(rank(&[], "abc", &recent(&["x"])).is_empty());
    }

    #[test]
    fn empty_query_sorts_by_title_ignoring_case() {
        let list = entries(&[("b", "beta"), ("a", "Alpha"), ("c", "Gamma")]);
        assert_eq!(ids(&list, &rank(&list, "", &[])), ["a", "b", "c"]);
        assert_eq!(ids(&list, &rank(&list, "  \t", &[])), ["a", "b", "c"]);
    }

    #[test]
    fn empty_query_puts_recent_first_in_their_order() {
        let list = sample();
        let order = rank(&list, "", &recent(&["save", "gone", "down"]));
        let shown = ids(&list, &order);
        assert_eq!(shown[..2], ["save", "down"]);
        assert_eq!(shown.len(), list.len(), "unknown IDs are skipped");
    }

    #[test]
    fn fuzzy_letters_with_gaps_match() {
        let list = sample();
        let shown = ids(&list, &rank(&list, "zno", &[]));
        assert_eq!(shown.first(), Some(&"up"), "{shown:?}");
        assert!(!shown.contains(&"save"));
    }

    #[test]
    fn case_and_umlauts_do_not_matter() {
        let list = sample();
        assert_eq!(ids(&list, &rank(&list, "SICH", &[])), ["save"]);
        assert_eq!(ids(&list, &rank(&list, "offnen", &[])), ["open"]);
        assert_eq!(ids(&list, &rank(&list, "funote", &[])), ["foot"]);
    }

    #[test]
    fn no_match_gives_nothing() {
        let list = sample();
        assert!(rank(&list, "xyzq", &[]).is_empty());
    }

    #[test]
    fn recent_hits_come_before_better_ones() {
        let list = sample();
        let order = rank(&list, "zeile", &recent(&["wrap", "save"]));
        let shown = ids(&list, &order);
        assert_eq!(shown.first(), Some(&"wrap"), "{shown:?}");
        assert!(!shown.contains(&"save"), "recent but no hit");
    }

    #[test]
    fn ties_go_to_the_shorter_title() {
        let list = entries(&[("long", "Abc def"), ("short", "Abc")]);
        assert_eq!(ids(&list, &rank(&list, "abc", &[])), ["short", "long"]);
    }

    #[test]
    fn missing_or_broken_file_gives_empty_list() {
        let dir = tempdir().expect("tempdir");
        assert!(load_recent(dir.path()).is_empty());
        fs::write(dir.path().join(RECENT_FILE), "{kaputt").expect("write");
        assert!(load_recent(dir.path()).is_empty());
        fs::write(dir.path().join(RECENT_FILE), r#"{"recent": 3}"#).expect("write");
        assert!(load_recent(dir.path()).is_empty());
    }

    #[test]
    fn remember_puts_id_in_front_without_doubles() {
        let dir = tempdir().expect("tempdir");
        let data = dir.path().join("neu");
        remember(&data, "a").expect("remember");
        remember(&data, "b").expect("remember");
        remember(&data, "a").expect("remember");
        assert_eq!(load_recent(&data), ["a", "b"]);
    }

    #[test]
    fn remember_keeps_at_most_twenty() {
        let dir = tempdir().expect("tempdir");
        for n in 0..=RECENT_MAX {
            remember(dir.path(), &format!("id{n}")).expect("remember");
        }
        let list = load_recent(dir.path());
        assert_eq!(list.len(), RECENT_MAX);
        assert_eq!(list.first().map(String::as_str), Some("id20"));
        assert!(!list.contains(&"id0".to_owned()));
    }

    #[test]
    fn remember_replaces_a_broken_file() {
        let dir = tempdir().expect("tempdir");
        fs::write(dir.path().join(RECENT_FILE), "kaputt").expect("write");
        remember(dir.path(), "x").expect("remember");
        assert_eq!(load_recent(dir.path()), ["x"]);
    }

    #[test]
    fn mac_labels_use_symbols_in_order() {
        assert_eq!(key_label("Mod-Shift-k", true).as_deref(), Some("⇧⌘K"));
        assert_eq!(key_label("Alt-ArrowUp", true).as_deref(), Some("⌥↑"));
        assert_eq!(
            key_label("Shift-Alt-ArrowDown", true).as_deref(),
            Some("⌥⇧↓")
        );
        assert_eq!(key_label("Mod-Ctrl-ArrowUp", true).as_deref(), Some("⌃⌘↑"));
        assert_eq!(key_label("Meta-Enter", true).as_deref(), Some("⌘↩"));
        assert_eq!(key_label("Mod-Backspace", true).as_deref(), Some("⌘⌫"));
        assert_eq!(key_label("Escape", true).as_deref(), Some("⎋"));
        assert_eq!(key_label("Tab", true).as_deref(), Some("⇥"));
        assert_eq!(key_label("Mod--", true).as_deref(), Some("⌘-"));
    }

    #[test]
    fn other_labels_use_words() {
        assert_eq!(
            key_label("Mod-Alt-Shift-k", false).as_deref(),
            Some("Strg+Alt+Umschalt+K")
        );
        assert_eq!(key_label("Alt-ArrowUp", false).as_deref(), Some("Alt+↑"));
        assert_eq!(
            key_label("Mod-Backspace", false).as_deref(),
            Some("Strg+Rücktaste")
        );
        assert_eq!(key_label("Mod--", false).as_deref(), Some("Strg+-"));
    }

    #[test]
    fn invalid_shortcuts_give_none() {
        for key in [
            "",
            "Mod",
            "Mod-",
            "Hyper-k",
            "Mod-Mod-k",
            "Mod-Shift",
            "Mod-Pfeil hoch",
        ] {
            assert_eq!(key_label(key, true), None, "{key}");
        }
    }
}
