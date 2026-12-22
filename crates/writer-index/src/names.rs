//! The forms in which the almanac names an entry, and the parts of the names of figures.

use std::collections::HashSet;

use writer_model::name_forms::{ARTICLES, names_of};
use writer_model::{Entry, EntryKind, MentionRules, STANDARD_TITLES, word_key, words_at};

/// Most words of a form; a longer name is a sentence and stands nowhere like this.
pub(crate) const MAX_FORM_WORDS: usize = 16;

/// Fewest letters of a part of a name: "Li" or "Jo" alone is too often something else.
const MIN_PART_LETTERS: usize = 3;

/// Words that belong to the word behind them and are no part of a name of their own.
pub(crate) const PARTICLES: &[&str] = &[
    "von", "zu", "van", "de", "del", "della", "di", "da", "du", "la", "le", "ten", "ter",
];

/// Words behind which a name goes on with a description: "Merle vom Hafen".
const DESCRIBING: &[&str] = &["vom", "zum", "zur", "im", "am"];

/// How a form stands for its entry, the weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Strength {
    /// One part of the name of a figure.
    Part,
    /// A name without its addition in brackets.
    Short,
    /// A name or alias.
    Name,
}

/// A way to write the name of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Form {
    pub(crate) text: String,
    /// An article before it was left out, so its first word is an adjective.
    pub(crate) behind_article: bool,
    pub(crate) strength: Strength,
}

/// The titles, exceptions and ignored words of a series, ready to look up.
#[derive(Debug, Default)]
pub(crate) struct WordLists {
    /// Without the full stop of an abbreviation.
    titles: HashSet<String>,
    /// The titles that are abbreviations, without their full stop.
    abbreviations: HashSet<String>,
    pub(crate) exceptions: HashSet<String>,
    /// Never a new name, but still a mention.
    pub(crate) ignored: HashSet<String>,
}

impl WordLists {
    pub(crate) fn new(rules: &MentionRules) -> Self {
        let all = || {
            let own = rules.titles.iter().map(String::as_str);
            STANDARD_TITLES.iter().copied().chain(own)
        };
        Self {
            titles: all()
                .map(|title| title.strip_suffix('.').unwrap_or(title).to_owned())
                .collect(),
            abbreviations: all()
                .filter_map(|title| title.strip_suffix('.'))
                .map(str::to_owned)
                .collect(),
            exceptions: rules.exceptions.iter().cloned().collect(),
            ignored: rules.ignored.iter().cloned().collect(),
        }
    }

    /// Whether `word` of the text, with its key and what stands behind it, is a title of
    /// the name that follows: "Frau Tann", "Dr. Tann", but not "mag Tann" or, over the end
    /// of a sentence, "seine Frau. Tann".
    pub(crate) fn leads(&self, word: &str, key: &str, behind: &str) -> bool {
        word.starts_with(char::is_uppercase)
            && match behind {
                " " => self.is_title(key) && !self.abbreviations.contains(key),
                ". " => self.abbreviations.contains(key),
                _ => false,
            }
    }

    /// Whether `key` is a title, also in another case ("Herrn", "Direktors").
    pub(crate) fn is_title(&self, key: &str) -> bool {
        self.titles.contains(key)
            || ["n", "s", "en", "es"]
                .iter()
                .filter_map(|ending| key.strip_suffix(ending))
                .any(|title| self.titles.contains(title))
    }
}

/// The forms of the names and aliases of `entry`, without doubles.
///
/// ` / ` separates names, a leading article is left out, and so is an addition in
/// brackets, but the form without it is weaker. A figure is also named without its leading
/// titles, and by the single parts of its name.
pub(crate) fn forms(entry: &Entry, lists: &WordLists) -> Vec<Form> {
    let mut forms = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |text: &str, behind_article, strength| {
        let form = Form {
            text: text.trim().to_owned(),
            behind_article,
            strength,
        };
        if !form.text.is_empty() && seen.insert(form.clone()) {
            forms.push(form);
        }
    };
    for name in names_of(entry) {
        for name in name.split(" / ") {
            let whole = name;
            let name = without_article(whole);
            let article = name.len() < whole.len();
            let plain = without_brackets(name);
            let short = plain.trim() != name.trim();
            add(name, article, Strength::Name);
            if short {
                add(&plain, article, Strength::Short);
            }
            if entry.kind != EntryKind::Figure {
                continue;
            }
            let bare = without_titles(&plain, lists);
            if bare.len() < plain.len() && words_at(bare).count() > 1 {
                let strength = if short {
                    Strength::Short
                } else {
                    Strength::Name
                };
                add(bare, false, strength);
            }
            for part in parts(bare, bare.len() < plain.len(), lists) {
                add(part, false, Strength::Part);
            }
        }
    }
    forms
}

/// `name` without an article at its start, if something follows.
fn without_article(name: &str) -> &str {
    let mut words = words_at(name);
    match (words.next(), words.next()) {
        (Some((_, first)), Some((second, _)))
            if ARTICLES.contains(&word_key(first).as_str())
                && name[..second].ends_with(char::is_whitespace) =>
        {
            &name[second..]
        }
        _ => name,
    }
}

/// `name` without what stands in round brackets.
fn without_brackets(name: &str) -> String {
    let mut depth = 0_usize;
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// `name` without the titles at its start; as it is if it has nothing but titles.
fn without_titles<'n>(name: &'n str, lists: &WordLists) -> &'n str {
    words_at(name)
        .find(|(_, word)| !lists.is_title(&word_key(word)))
        .map_or(name, |(at, _)| &name[at..])
}

/// The parts of `name`, the name of a figure without its leading titles, that stand for it
/// alone: words in upper case, with what a hyphen joins to them, up to a description
/// ("Fafnir der Unversicherte"). A title counts only at the end, as a surname ("Anna
/// König"). `titled` says that titles were left out; then a single word is a part as well.
fn parts<'n>(name: &'n str, titled: bool, lists: &WordLists) -> Vec<&'n str> {
    let chunks = chunks(name);
    let only_titles = chunks.iter().all(|chunk| lists.is_title(&word_key(chunk)));
    if only_titles || (chunks.len() < 2 && !titled) {
        return Vec::new();
    }
    let last = chunks.len().saturating_sub(1);
    let mut parts = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        let key = word_key(chunk);
        if ARTICLES.contains(&key.as_str()) || DESCRIBING.contains(&key.as_str()) {
            break;
        }
        let title = lists.is_title(&key) && (i < last || i == 0);
        let number = chunk.chars().all(|c| "IVXLCDM".contains(c));
        if chunk.starts_with(char::is_uppercase)
            && chunk.chars().filter(|c| c.is_alphabetic()).count() >= MIN_PART_LETTERS
            && !title
            && !number
            && !PARTICLES.contains(&key.as_str())
        {
            parts.push(*chunk);
        }
    }
    parts
}

/// The words of `name`, those joined by a hyphen as one.
fn chunks(name: &str) -> Vec<&str> {
    let mut chunks: Vec<(usize, usize)> = Vec::new();
    for (at, word) in words_at(name) {
        match chunks.last_mut() {
            Some((_, end)) if &name[*end..at] == "-" => *end = at + word.len(),
            _ => chunks.push((at, at + word.len())),
        }
    }
    chunks.into_iter().map(|(a, b)| &name[a..b]).collect()
}

#[cfg(test)]
mod tests {
    use writer_model::{Entry, EntryKind, MentionRules, read_entry};

    use super::{Strength, WordLists, forms};

    fn of(kind: EntryKind, name: &str) -> Vec<(String, Strength)> {
        let text = format!("---\nname: \"{name}\"\n---\n");
        let entry: Entry = read_entry(kind, "x", &text).value.expect("entry");
        let rules = MentionRules {
            titles: vec!["archivrat".to_owned()],
            ..MentionRules::default()
        };
        forms(&entry, &WordLists::new(&rules))
            .into_iter()
            .map(|form| (form.text, form.strength))
            .collect()
    }

    fn list(forms: &[(&str, Strength)]) -> Vec<(String, Strength)> {
        forms.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
    }

    #[test]
    fn a_figure_is_named_without_titles_and_by_its_parts() {
        use Strength::{Name, Part};
        assert_eq!(
            of(EntryKind::Figure, "Archivrat Dr. Jost von Tann-Rode"),
            list(&[
                ("Archivrat Dr. Jost von Tann-Rode", Name),
                ("Jost von Tann-Rode", Name),
                ("Jost", Part),
                ("Tann-Rode", Part),
            ])
        );
        assert_eq!(
            of(EntryKind::Figure, "Herr Tann"),
            list(&[("Herr Tann", Name), ("Tann", Part)])
        );
        assert_eq!(
            of(EntryKind::Figure, "Greta die Kühne"),
            list(&[("Greta die Kühne", Name), ("Greta", Part)])
        );
        assert_eq!(
            of(EntryKind::Figure, "Anna König"),
            list(&[("Anna König", Name), ("Anna", Part), ("König", Part)])
        );
        assert_eq!(
            of(EntryKind::Figure, "Karl XIII"),
            list(&[("Karl XIII", Name), ("Karl", Part)])
        );
    }

    #[test]
    fn titles_alone_name_a_figure_only_as_written() {
        use Strength::Name;
        assert_eq!(
            of(EntryKind::Figure, "Der Direktor"),
            list(&[("Direktor", Name)])
        );
        assert_eq!(
            of(EntryKind::Figure, "Herr Direktor"),
            list(&[("Herr Direktor", Name)])
        );
    }

    #[test]
    fn brackets_and_slashes() {
        use Strength::{Name, Short};
        assert_eq!(
            of(EntryKind::Place, "Tannfurt (Altstadt) / Die Furt"),
            list(&[
                ("Tannfurt (Altstadt)", Name),
                ("Tannfurt", Short),
                ("Furt", Name),
            ])
        );
        // Only figures have parts.
        assert_eq!(
            of(EntryKind::Group, "Zunft Tann"),
            list(&[("Zunft Tann", Name)])
        );
    }
}
