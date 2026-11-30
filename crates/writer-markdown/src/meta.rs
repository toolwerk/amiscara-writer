//! Values read from the front matter of a document.

use yaml_rust2::{Yaml, YamlLoader};

use crate::parse::parse;

/// The `title` of the front matter, trimmed; `None` without front matter,
/// without `title`, if it is not a string or empty.
#[must_use]
pub fn front_matter_title(text: &str) -> Option<String> {
    let front = parse(text).front_matter?;
    let docs = YamlLoader::load_from_str(&front.text).ok()?;
    let Some(Yaml::Hash(map)) = docs.into_iter().next() else {
        return None;
    };
    let title = map.get(&Yaml::String("title".to_owned()))?.as_str()?.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

#[cfg(test)]
mod tests {
    use super::front_matter_title;

    #[test]
    fn title_from_front_matter() {
        assert_eq!(
            front_matter_title("---\ntitle: \"  Bericht 2026 \"\n---\n# Text\n").as_deref(),
            Some("Bericht 2026")
        );
        assert_eq!(front_matter_title("# Ohne\n"), None);
        assert_eq!(front_matter_title("---\nauthor: X\n---\n"), None);
        assert_eq!(front_matter_title("---\ntitle: \"  \"\n---\n"), None);
        assert_eq!(front_matter_title("---\ntitle: 2026\n---\n"), None);
        assert_eq!(front_matter_title("---\n- a\n---\n"), None);
    }
}
