//! Wiki-links `[[Name]]` in chapters and entries: which entry they lead to.
//!
//! [`resolve`] finds the entry a link names, by path, file name, name or alias.
//! [`crate::SeriesFolder::links`] holds every wiki-link of a series with its source and
//! what it leads to, [`crate::SeriesFolder::backlinks`] the links that lead to an entry.
//! The rules are described for authors in `docs/format.md`, section "Verweise".

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use unicode_normalization::UnicodeNormalization;
use writer_markdown::relink::{TargetKind, targets};

use crate::entry::{Entry, EntryKind};

/// Folder of the almanac, which a path in a link may start with.
const ALMANAC: &str = "almanach";

/// A wiki-link in the text of a chapter or entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLink {
    /// Where the link is written.
    pub from: LinkSource,
    /// 1-based line in the whole file; a byte order mark counts like in every
    /// [`writer_markdown::Pos`].
    pub line: usize,
    /// The name as written, without `#…` and `|…` and without blanks at its edges.
    pub target: String,
    /// What the link leads to.
    pub resolved: Resolution,
}

/// The file a [`WikiLink`] is written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkSource {
    /// A chapter: `book` is the folder under `baende/`, `file` the file name in
    /// `manuskript/` with extension.
    Chapter { book: String, file: String },
    /// An entry of the almanac.
    Entry { kind: EntryKind, id: String },
}

/// What a wiki-link leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Exactly one entry.
    Entry { kind: EntryKind, id: String },
    /// Several entries, as kind and id in the order of the entries of the series; the link
    /// counts for none of them. Shared, because many links may name the same entries.
    Ambiguous(Arc<[(EntryKind, String)]>),
    /// No entry, for example a link to a chapter or a note.
    Missing,
}

/// The wiki-links of `text` in document order, each with its 1-based line and its name.
/// Embeds `![[…]]` and links with an empty name (`[[#Anker]]`) are left out.
pub(crate) fn links_in(text: &str) -> Vec<(usize, String)> {
    let bytes = text.as_bytes();
    let mut line = 1;
    let mut at = 0;
    let mut found = Vec::new();
    // `targets` is in the order of the text, so lines are counted in one pass.
    for target in targets(text) {
        if target.kind != TargetKind::WikiLink || target.raw.is_empty() {
            continue;
        }
        let start = target.link.bytes.start.min(bytes.len());
        while at < start {
            match bytes[at] {
                b'\n' => line += 1,
                b'\r' if bytes.get(at + 1) != Some(&b'\n') => line += 1,
                _ => {}
            }
            at += 1;
        }
        found.push((line, target.raw));
    }
    found
}

/// The entry `target` names, without regard to case.
///
/// A target with `/` is a path `<typ-ordner>/<kennung>`, optionally after `almanach/`;
/// without `/` it is matched against the ids, then the names, then the aliases, and the
/// first of these with a match decides. A `.md` at the end is left out.
#[must_use]
pub fn resolve(entries: &[Entry], target: &str) -> Resolution {
    Resolver::new(entries).resolve(target)
}

/// The entries by id, name and alias, so that many links are resolved without going
/// through all entries for each; [`Resolver::resolve`] follows the rules of [`resolve`].
/// Whoever resolves more than one name of a series builds it once, with
/// [`crate::SeriesFolder::resolver`]: [`resolve`] builds it anew for every name.
pub struct Resolver<'a> {
    entries: Vec<&'a Entry>,
    /// Folded id, name and alias, each with the positions of its entries in order.
    ids: HashMap<String, Vec<usize>>,
    names: HashMap<String, Vec<usize>>,
    aliases: HashMap<String, Vec<usize>>,
}

impl<'a> Resolver<'a> {
    /// Goes through all `entries` once; their order is the one of an ambiguous link.
    pub fn new(entries: impl IntoIterator<Item = &'a Entry>) -> Self {
        let mut resolver = Self {
            entries: entries.into_iter().collect(),
            ids: HashMap::new(),
            names: HashMap::new(),
            aliases: HashMap::new(),
        };
        for (at, entry) in resolver.entries.iter().enumerate() {
            resolver.ids.entry(fold(&entry.id)).or_default().push(at);
            resolver
                .names
                .entry(fold(&entry.name))
                .or_default()
                .push(at);
            for alias in &entry.aliases {
                resolver.aliases.entry(fold(alias)).or_default().push(at);
            }
        }
        resolver
    }

    /// The entry of `kind` with the file name `id`, without regard to case.
    pub(crate) fn entry(&self, kind: EntryKind, id: &str) -> Option<&'a Entry> {
        self.ids
            .get(&fold(id))?
            .iter()
            .map(|at| self.entries[*at])
            .find(|entry| entry.kind == kind)
    }

    /// What a link to `target` leads to; see [`resolve`].
    #[must_use]
    pub fn resolve(&self, target: &str) -> Resolution {
        let wanted = fold(target.trim());
        let wanted = strip_markdown(&wanted);
        let none = Vec::new();
        let found: Vec<usize> = if wanted.contains('/') {
            let path = wanted
                .strip_prefix(ALMANAC)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(wanted);
            let Some((folder, id)) = path.split_once('/') else {
                return Resolution::Missing;
            };
            let Some(kind) = EntryKind::from_folder(folder) else {
                return Resolution::Missing;
            };
            self.ids
                .get(id)
                .unwrap_or(&none)
                .iter()
                .copied()
                .filter(|at| self.entries[*at].kind == kind)
                .collect()
        } else {
            [&self.ids, &self.names, &self.aliases]
                .iter()
                .map(|stage| stage.get(wanted).unwrap_or(&none))
                .find(|found| !found.is_empty())
                .cloned()
                .unwrap_or_default()
        };
        let mut seen = HashSet::new();
        let mut keys: Vec<(EntryKind, String)> = Vec::new();
        for entry in found.into_iter().map(|at| self.entries[at]) {
            if seen.insert((entry.kind, entry.id.as_str())) {
                keys.push((entry.kind, entry.id.clone()));
            }
        }
        match keys.len() {
            0 => Resolution::Missing,
            1 => {
                let (kind, id) = keys.remove(0);
                Resolution::Entry { kind, id }
            }
            _ => Resolution::Ambiguous(keys.into()),
        }
    }
}

/// `text` in NFC and lower case, so that names compare without regard to case and to
/// how an umlaut is stored.
pub(crate) fn fold(text: &str) -> String {
    text.nfc().flat_map(char::to_lowercase).collect()
}

/// `text` without an extension `.md` (already lower case).
fn strip_markdown(text: &str) -> &str {
    text.strip_suffix(".md").unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::{Resolution, links_in, resolve};
    use crate::entry::{Entry, EntryKind, read_entry};

    fn entry(kind: EntryKind, id: &str, name: &str, aliases: &[&str]) -> Entry {
        let aliases = aliases.join(", ");
        let text = format!("---\nname: {name}\naliase: [{aliases}]\n---\n");
        read_entry(kind, id, &text).value.expect("entry")
    }

    fn entries() -> Vec<Entry> {
        vec![
            entry(
                EntryKind::Figure,
                "bernadette",
                "Bernadette von Aktenberg",
                &["Bernadette"],
            ),
            entry(EntryKind::Figure, "konrad", "Konrad von Aktenberg", &[]),
            entry(
                EntryKind::Place,
                "aktenberg",
                "Aktenberg",
                &["Bernadettes Heimat"],
            ),
            entry(EntryKind::Term, "konrad", "Konrad von Aktenberg", &[]),
            entry(EntryKind::Term, "ämter", "Ämter", &["Bernadette"]),
        ]
    }

    fn to(kind: EntryKind, id: &str) -> Resolution {
        Resolution::Entry {
            kind,
            id: id.to_owned(),
        }
    }

    #[test]
    fn resolves_by_id_name_and_alias_without_case() {
        let entries = entries();
        for target in [
            "bernadette",
            "Bernadette von Aktenberg",
            "BERNADETTE VON AKTENBERG",
            "bernadette.md",
            "Bernadette.MD",
        ] {
            assert_eq!(
                resolve(&entries, target),
                to(EntryKind::Figure, "bernadette"),
                "{target}"
            );
        }
        assert_eq!(
            resolve(&entries, "bernadettes heimat"),
            to(EntryKind::Place, "aktenberg")
        );
        assert_eq!(resolve(&entries, "Niemand"), Resolution::Missing);
    }

    #[test]
    fn the_first_stage_with_a_match_decides() {
        let entries = entries();
        // `Bernadette` is the id of the figure and an alias of the term; the id wins.
        assert_eq!(
            resolve(&entries, "Bernadette"),
            to(EntryKind::Figure, "bernadette")
        );
        // `Aktenberg` is the name of the place and part of other names only.
        assert_eq!(
            resolve(&entries, "Aktenberg"),
            to(EntryKind::Place, "aktenberg")
        );
    }

    #[test]
    fn compares_in_nfc() {
        let entries = entries();
        // `a` with a combining diaeresis.
        assert_eq!(
            resolve(&entries, "A\u{308}mter"),
            to(EntryKind::Term, "ämter")
        );
    }

    #[test]
    fn resolves_a_path_with_and_without_almanac() {
        let entries = entries();
        for target in [
            "figuren/konrad",
            "Figuren/Konrad.md",
            "almanach/figuren/konrad",
        ] {
            assert_eq!(
                resolve(&entries, target),
                to(EntryKind::Figure, "konrad"),
                "{target}"
            );
        }
        assert_eq!(
            resolve(&entries, "lexikon/konrad"),
            to(EntryKind::Term, "konrad")
        );
    }

    #[test]
    fn a_path_does_not_fall_back_to_names() {
        let entries = entries();
        for target in [
            "personen/konrad",
            "orte/konrad",
            "almanach/konrad",
            "baende/figuren/konrad",
            "figuren/bernadette/x",
            "figuren/Bernadette von Aktenberg",
        ] {
            assert_eq!(resolve(&entries, target), Resolution::Missing, "{target}");
        }
    }

    #[test]
    fn several_matches_are_ambiguous_in_the_order_of_the_entries() {
        let entries = entries();
        let both = Resolution::Ambiguous(
            vec![
                (EntryKind::Figure, "konrad".to_owned()),
                (EntryKind::Term, "konrad".to_owned()),
            ]
            .into(),
        );
        assert_eq!(resolve(&entries, "konrad"), both);
        assert_eq!(resolve(&entries, "Konrad von Aktenberg"), both);
    }

    #[test]
    fn an_entry_matching_twice_in_a_stage_counts_once() {
        let entries = vec![entry(EntryKind::Figure, "a", "A", &["B", "b"])];
        assert_eq!(resolve(&entries, "b"), to(EntryKind::Figure, "a"));
    }

    #[test]
    fn finds_wiki_links_with_their_lines() {
        let text = "---\nname: X\nwohnort: \"[[Feld]]\"\n---\nErst [[A]] und [[B|Bee]].\n\n\
                    Dann [[C#Anker|c]], ![[Bild.png]], [[#Nur Anker]] und [Text](d.md).\n";
        assert_eq!(
            links_in(text),
            [
                (5, "A".to_owned()),
                (5, "B".to_owned()),
                (7, "C".to_owned())
            ]
        );
    }

    #[test]
    fn finds_an_escaped_pipe_in_a_table() {
        let text = "| Wer | Wo |\n|---|---|\n| [[A\\|a]] | [[ B ]] |\n";
        assert_eq!(links_in(text), [(3, "A".to_owned()), (3, "B".to_owned())]);
    }

    #[test]
    fn counts_lines_after_a_byte_order_mark_and_every_kind_of_break() {
        let text = "\u{feff}Eins\r\nZwei\rDrei\n[[A]]\n";
        assert_eq!(links_in(text), [(4, "A".to_owned())]);
    }
}
