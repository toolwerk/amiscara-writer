//! Shortcuts of actions: which action gets the key combination it names in
//! `shortcut` (see `docs/aktionen.md`, section Tastenkürzel).
//!
//! Keys of the menus and of the editor always win, so an action file cannot
//! silence for example ⌘S. Among actions with the same key the one from the
//! deeper folder wins, at equal depth the one earlier in the sorted list.
//! Every action that loses is reported as a [`KeyConflict`].
//!
//! Keys are compared by their label ([`writer_core::palette::key_label`]), so
//! `Mod-k` and `Meta-k` are the same key on the Mac. A capital letter is
//! the letter with Shift, as CodeMirror fires `Mod-K` on ⇧⌘K and never fires
//! `Mod-Shift-K`; both become `Mod-Shift-k` first ([`canonical`]).

use std::collections::HashMap;
use std::path::PathBuf;

use crate::actions::{Action, Source};

/// A key combination that is already in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenKey {
    /// In CodeMirror notation (`Mod-s`).
    pub key: String,
    /// Who uses it, for the user (title of the menu item or command).
    pub by: String,
}

/// An action with the key it runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundKey {
    pub id: String,
    /// As written in the action file, a capital letter as Shift with the
    /// small letter ([`canonical`]), so the editor fires it.
    pub key: String,
    /// As shown to the user (`⇧⌘K`).
    pub label: String,
}

/// An action whose key is used by something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyConflict {
    pub id: String,
    pub name: String,
    pub label: String,
    /// Who has the key: a title from [`TakenKey`] or `Aktion: <name>`.
    pub by: String,
}

/// Which actions run on which key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyBindings {
    /// In the order of the actions.
    pub bound: Vec<BoundKey>,
    /// In the order of the actions.
    pub conflicts: Vec<KeyConflict>,
}

/// Gives the actions their keys. `actions` is the sorted list of
/// [`crate::load`], `folders` the folders it was read from (outside in, as
/// from [`crate::folders`]), `taken` the keys of menus and editor. An action
/// without or with an invalid `shortcut` gets nothing, an invalid key in
/// `taken` is skipped.
#[must_use]
pub fn bind_keys(
    actions: &[Action],
    folders: &[PathBuf],
    taken: &[TakenKey],
    mac: bool,
) -> KeyBindings {
    let label = |key: &str| writer_core::palette::key_label(&canonical(key), mac);
    let mut used: HashMap<String, String> = HashMap::new();
    for t in taken {
        if let Some(l) = label(&t.key) {
            used.entry(l).or_insert_with(|| t.by.clone());
        }
    }

    // Candidates with their label, rank and position in the list.
    let rank = |action: &Action| match &action.source {
        Source::Builtin => 0,
        Source::File(path) => path
            .parent()
            .and_then(|dir| folders.iter().position(|f| f == dir))
            .map_or(0, |i| i + 1),
    };
    let mut candidates: Vec<(usize, usize, &Action, String, String)> = actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| {
            let key = action.shortcut.as_deref()?;
            let l = label(key)?;
            Some((index, rank(action), action, canonical(key), l))
        })
        .collect();
    // Higher rank first, then the earlier one in the list.
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let mut bound: Vec<(usize, BoundKey)> = Vec::new();
    let mut conflicts: Vec<(usize, KeyConflict)> = Vec::new();
    for (index, _, action, key, l) in candidates {
        if let Some(by) = used.get(&l) {
            conflicts.push((
                index,
                KeyConflict {
                    id: action.id.clone(),
                    name: action.name.clone(),
                    label: l,
                    by: by.clone(),
                },
            ));
            continue;
        }
        used.insert(l.clone(), format!("Aktion: {}", action.name));
        bound.push((
            index,
            BoundKey {
                id: action.id.clone(),
                key,
                label: l,
            },
        ));
    }
    bound.sort_by_key(|(index, _)| *index);
    conflicts.sort_by_key(|(index, _)| *index);
    KeyBindings {
        bound: bound.into_iter().map(|(_, b)| b).collect(),
        conflicts: conflicts.into_iter().map(|(_, c)| c).collect(),
    }
}

/// `key` with a capital letter written as Shift and the small letter:
/// `Mod-P` and `Mod-Shift-P` give `Mod-Shift-p`. Only for the letters A to Z
/// together with `Mod`, `Ctrl`, `Meta` or `Alt`: only then does CodeMirror
/// fall back to the small letter. Anything else stays.
#[must_use]
pub fn canonical(key: &str) -> String {
    let (mods, last) = match key.strip_suffix("--") {
        Some(head) => (head, "-"),
        None => match key.rsplit_once('-') {
            Some((head, last)) if !last.is_empty() => (head, last),
            _ => ("", key),
        },
    };
    let mut chars = last.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return key.to_owned();
    };
    let held = |name: &str| !mods.is_empty() && mods.split('-').any(|m| m == name);
    if !c.is_ascii_uppercase() || !["Mod", "Ctrl", "Meta", "Alt"].into_iter().any(held) {
        return key.to_owned();
    }
    let lower = c.to_ascii_lowercase();
    let has_shift = held("Shift");
    let mut out = String::new();
    if !mods.is_empty() {
        out.push_str(mods);
        out.push('-');
    }
    if !has_shift {
        out.push_str("Shift-");
    }
    out.push(lower);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Scope;

    fn action(id: &str, name: &str, shortcut: Option<&str>, source: Source) -> Action {
        Action {
            id: id.to_owned(),
            name: name.to_owned(),
            shortcut: shortcut.map(str::to_owned),
            scope: Scope::Selection,
            providers: Vec::new(),
            local_only: false,
            prompt: "Tu etwas.".to_owned(),
            source,
        }
    }

    fn taken(key: &str, by: &str) -> TakenKey {
        TakenKey {
            key: key.to_owned(),
            by: by.to_owned(),
        }
    }

    #[test]
    fn binds_free_keys() {
        let actions = [
            action("a.md", "A", Some("Mod-Shift-y"), Source::Builtin),
            action("b.md", "B", None, Source::Builtin),
        ];
        let keys = bind_keys(&actions, &[], &[], true);
        assert_eq!(
            keys.bound,
            [BoundKey {
                id: "a.md".into(),
                key: "Mod-Shift-y".into(),
                label: "⇧⌘Y".into(),
            }]
        );
        assert!(keys.conflicts.is_empty());
    }

    #[test]
    fn menu_and_editor_win() {
        let actions = [
            action("a.md", "Sichern", Some("Mod-s"), Source::Builtin),
            action("b.md", "Fett", Some("Mod-b"), Source::Builtin),
        ];
        let keys = bind_keys(
            &actions,
            &[],
            &[taken("Meta-s", "Sichern"), taken("Mod-b", "Fett")],
            true,
        );
        assert!(keys.bound.is_empty());
        assert_eq!(
            keys.conflicts,
            [
                KeyConflict {
                    id: "a.md".into(),
                    name: "Sichern".into(),
                    label: "⌘S".into(),
                    by: "Sichern".into(),
                },
                KeyConflict {
                    id: "b.md".into(),
                    name: "Fett".into(),
                    label: "⌘B".into(),
                    by: "Fett".into(),
                },
            ]
        );
    }

    #[test]
    fn deeper_folder_wins() {
        let global = PathBuf::from("/config/actions");
        let project = PathBuf::from("/arbeit/projekt/.amiscara/actions");
        let folders = [global.clone(), project.clone()];
        // The global one comes first in the list, the project one still wins.
        let actions = [
            action(
                "a.md",
                "Alpha",
                Some("Mod-Shift-y"),
                Source::File(global.join("a.md")),
            ),
            action(
                "b.md",
                "Beta",
                Some("Mod-Shift-y"),
                Source::File(project.join("b.md")),
            ),
            action("c.md", "Gamma", Some("Mod-Shift-y"), Source::Builtin),
        ];
        let keys = bind_keys(&actions, &folders, &[], true);
        assert_eq!(keys.bound.len(), 1);
        assert_eq!(keys.bound[0].id, "b.md");
        let lost: Vec<(&str, &str)> = keys
            .conflicts
            .iter()
            .map(|c| (c.id.as_str(), c.by.as_str()))
            .collect();
        assert_eq!(lost, [("a.md", "Aktion: Beta"), ("c.md", "Aktion: Beta")]);
    }

    #[test]
    fn tie_goes_by_name() {
        let actions = [
            action("x.md", "Anfang", Some("Mod-Alt-j"), Source::Builtin),
            action("y.md", "Ende", Some("Mod-Alt-j"), Source::Builtin),
        ];
        let keys = bind_keys(&actions, &[], &[], true);
        assert_eq!(keys.bound.len(), 1);
        assert_eq!(keys.bound[0].id, "x.md");
        assert_eq!(keys.conflicts.len(), 1);
        assert_eq!(keys.conflicts[0].id, "y.md");
        assert_eq!(keys.conflicts[0].by, "Aktion: Anfang");
    }

    #[test]
    fn mod_and_meta_are_the_same_on_the_mac() {
        let actions = [
            action("a.md", "A", Some("Mod-k"), Source::Builtin),
            action("b.md", "B", Some("Meta-k"), Source::Builtin),
        ];
        let mac = bind_keys(&actions, &[], &[], true);
        assert_eq!(mac.bound.len(), 1);
        assert_eq!(mac.conflicts.len(), 1);
        // Elsewhere Mod is Ctrl, so both keys stay apart.
        let other = bind_keys(&actions, &[], &[], false);
        assert_eq!(other.bound.len(), 2);
        assert!(other.conflicts.is_empty());
    }

    #[test]
    fn capital_letter_is_shift() {
        assert_eq!(canonical("Mod-P"), "Mod-Shift-p");
        assert_eq!(canonical("Mod-Shift-Y"), "Mod-Shift-y");
        assert_eq!(canonical("Mod-k"), "Mod-k");
        assert_eq!(canonical("Mod--"), "Mod--");
        assert_eq!(canonical("Alt-ArrowUp"), "Alt-ArrowUp");
        assert_eq!(canonical("Q"), "Q");
        assert_eq!(canonical("Shift-Q"), "Shift-Q");
        assert_eq!(canonical("Alt-Q"), "Alt-Shift-q");
        assert_eq!(canonical("Mod-Ö"), "Mod-Ö");
        let actions = [
            action("a.md", "A", Some("Mod-P"), Source::Builtin),
            action("b.md", "B", Some("Mod-Shift-Y"), Source::Builtin),
        ];
        let keys = bind_keys(
            &actions,
            &[],
            &[taken("Shift-Meta-p", "Befehlspalette …")],
            true,
        );
        assert_eq!(keys.conflicts.len(), 1);
        assert_eq!(keys.conflicts[0].id, "a.md");
        assert_eq!(keys.conflicts[0].label, "⇧⌘P");
        assert_eq!(
            keys.bound,
            [BoundKey {
                id: "b.md".into(),
                key: "Mod-Shift-y".into(),
                label: "⇧⌘Y".into(),
            }]
        );
    }

    #[test]
    fn skips_invalid_keys() {
        let actions = [action("a.md", "A", Some("Mod-k"), Source::Builtin)];
        let keys = bind_keys(&actions, &[], &[taken("Hyper-k", "Kaputt")], true);
        assert_eq!(keys.bound.len(), 1);
        assert!(keys.conflicts.is_empty());
    }
}
