//! The scenes of a chapter file.
//!
//! A scene change is a thematic break (`---`, `***` or `___`) directly below the
//! document. A part without a paragraph of its own (for example the head of a chapter
//! with title, subtitle and motto) is no scene. The workshop of the chapter
//! (`workshop_start`, see [`crate::workshop`]) ends its scenes.
//! Reading scenes writes nothing; [`crate::reorder`] moves a scene with [`scene_bodies`].

use std::ops::Range;

use writer_markdown::{Block, BlockKind, Pos, blocks};

/// Characters of the opening text before it is shortened.
const OPENING_CHARS: usize = 60;

/// A scene of a chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    /// From 1, counting only scenes.
    pub number: u32,
    /// From the start of its first block to the end of its last, without the breaks.
    pub pos: Pos,
    /// The first paragraph of the scene.
    pub opening: Pos,
    /// The text of the first paragraph, after more than 60 characters shortened at the
    /// last blank before and ended with `…`.
    pub opening_text: String,
}

/// Reads the scenes of a chapter file. Never fails; an empty text has no scenes.
#[must_use]
pub fn read_scenes(markdown: &str) -> Vec<Scene> {
    let mut scenes = Vec::new();
    // First block, last block and first paragraph of the running part.
    let mut part: Option<(Pos, Pos)> = None;
    let mut opening: Option<(Pos, String)> = None;
    let mut close = |part: &mut Option<(Pos, Pos)>, opening: &mut Option<(Pos, String)>| {
        if let (Some((first, last)), Some((at, text))) = (part.take(), opening.take()) {
            scenes.push(Scene {
                number: u32::try_from(scenes.len() + 1).unwrap_or(u32::MAX),
                pos: span(first, last),
                opening: at,
                opening_text: shorten(&text),
            });
        }
    };
    let all = blocks(markdown);
    let end = workshop_start(&all).unwrap_or(all.len());
    for block in &all[..end] {
        match &block.kind {
            BlockKind::ThematicBreak => {
                close(&mut part, &mut opening);
                continue;
            }
            BlockKind::Paragraph { text } if opening.is_none() => {
                opening = Some((block.pos, text.clone()));
            }
            _ => {}
        }
        part = Some(match part {
            Some((first, _)) => (first, block.pos),
            None => (block.pos, block.pos),
        });
    }
    close(&mut part, &mut opening);
    scenes
}

/// What moves when a scene moves, as byte ranges of `markdown`, one per scene of
/// [`read_scenes`] in the same order: the scene from its first block to its last. The first
/// scene starts at its first paragraph, so the head of the chapter (title, subtitle, motto)
/// stays where it is. The breaks and everything else between the ranges belong to no scene.
#[must_use]
pub fn scene_bodies(markdown: &str) -> Vec<Range<usize>> {
    read_scenes(markdown)
        .iter()
        .enumerate()
        .map(|(i, scene)| {
            let start = if i == 0 {
                scene.opening.bytes.start
            } else {
                scene.pos.bytes.start
            };
            start..scene.pos.bytes.end
        })
        .collect()
}

/// Index of the block that starts the workshop of a chapter: the first heading of level
/// 2 starting with "Werkstatt" or "Anmerkungen" that has a paragraph before it. The
/// scenes end there. Above the limit on marks `plain_workshop_start` (`workshop.rs`) follows
/// the same rule and must change along.
pub(crate) fn workshop_start(blocks: &[Block]) -> Option<usize> {
    let mut seen_paragraph = false;
    for (i, block) in blocks.iter().enumerate() {
        match &block.kind {
            BlockKind::Paragraph { .. } => seen_paragraph = true,
            BlockKind::Heading { level: 2, text } if seen_paragraph && ends_scenes(text) => {
                return Some(i);
            }
            _ => {}
        }
    }
    None
}

/// Index of the block that starts the workshop of a chapter without scenes: the first
/// heading of level 2 starting with "Werkstatt" or "Anmerkungen", also with no paragraph
/// before it. A scene put into such a chapter comes before it.
pub(crate) fn bare_workshop_start(blocks: &[Block]) -> Option<usize> {
    blocks.iter().position(
        |block| matches!(&block.kind, BlockKind::Heading { level: 2, text } if ends_scenes(text)),
    )
}

/// Whether a heading of level 2 with this text ends the scenes.
pub(crate) fn ends_scenes(heading: &str) -> bool {
    let text = heading.trim().to_lowercase();
    text.starts_with("werkstatt") || text.starts_with("anmerkungen")
}

pub(crate) fn span(first: Pos, last: Pos) -> Pos {
    let mut pos = first;
    pos.bytes.end = last.bytes.end;
    pos.editor.end = last.editor.end;
    pos
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= OPENING_CHARS {
        return text.to_owned();
    }
    let cut = text
        .char_indices()
        .nth(OPENING_CHARS)
        .map_or(text.len(), |(i, _)| i);
    let head = &text[..cut];
    let head = match head.rfind(char::is_whitespace) {
        Some(blank) if blank > 0 => &head[..blank],
        _ => head,
    };
    format!("{}…", head.trim_end())
}

#[cfg(test)]
mod tests {
    use super::{read_scenes, scene_bodies};

    fn openings(text: &str) -> Vec<String> {
        read_scenes(text)
            .into_iter()
            .map(|s| s.opening_text)
            .collect()
    }

    #[test]
    fn the_form_of_the_test_data_has_two_scenes() {
        let text = "---\ntitel: A\n---\n\n# Titel\n\nEins.[^1]\n\n---\n\nZwei.\n\n\
                    [^1]: Fußnote.\n\n## Werkstatt\n\n- Notiz\n";
        let scenes = read_scenes(text);
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[0].number, 1);
        assert_eq!(scenes[1].number, 2);
        assert_eq!(scenes[0].opening_text, "Eins.");
        assert_eq!(&text[scenes[0].pos.bytes.start..][..7], "# Titel");
        let second = &text[scenes[1].pos.bytes.start..scenes[1].pos.bytes.end];
        assert!(second.starts_with("Zwei."));
        assert!(second.ends_with("[^1]: Fußnote."), "{second:?}");
        assert_eq!(
            &text[scenes[1].opening.bytes.start..scenes[1].opening.bytes.end],
            "Zwei."
        );
    }

    #[test]
    fn the_bodies_leave_the_head_the_breaks_and_the_workshop() {
        let text = "---\ntitel: A\n---\n\n# Titel\n\n> Motto\n\nEins.\n\n- Liste\n\n---\n\n\
                    ### Später\n\nZwei.\n\n## Werkstatt\n\n- Notiz\n";
        let bodies: Vec<&str> = scene_bodies(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(bodies, ["Eins.\n\n- Liste", "### Später\n\nZwei."]);
        assert!(scene_bodies("# Titel\n").is_empty());
    }

    #[test]
    fn the_head_of_a_chapter_and_the_notes_are_no_scenes() {
        let text = "# Kapitel\n\n## *Untertitel*\n\n> Motto\n\n---\n\nErste.\n\n---\n\n\
                    Zweite.\n\n---\n\n## Werkstatt-Anmerkungen (intern)\n\nNotiz.\n";
        assert_eq!(openings(text), ["Erste.", "Zweite."]);
    }

    #[test]
    fn notes_before_the_first_scene_end_nothing() {
        let text = "# Kapitel\n\n## *Anmerkungen zu Beginn*\n\nErste.\n\n---\n\nZweite.\n";
        assert_eq!(openings(text), ["Erste.", "Zweite."]);
    }

    #[test]
    fn a_heading_inside_a_scene_ends_it_and_keeps_what_came_before() {
        let text = "Erste.\n\n- Liste\n\n## Werkstatt\n\nNotiz.\n";
        let scenes = read_scenes(text);
        assert_eq!(scenes.len(), 1);
        assert_eq!(
            &text[scenes[0].pos.bytes.start..scenes[0].pos.bytes.end],
            "Erste.\n\n- Liste"
        );
    }

    #[test]
    fn without_a_break_there_is_one_scene_with_only_a_head_none() {
        assert_eq!(openings("# Titel\n\nText.\n"), ["Text."]);
        assert!(read_scenes("# Titel\n\n## *Untertitel*\n").is_empty());
        assert!(read_scenes("").is_empty());
    }

    #[test]
    fn double_and_last_breaks_make_no_empty_scene() {
        let text = "Eins.\n\n---\n\n***\n\nZwei.\n\n---\n";
        let scenes = read_scenes(text);
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[1].number, 2);
    }

    #[test]
    fn long_openings_are_shortened_at_a_blank() {
        let long = "Die erste Szene besteht nur aus Prüftext und verlinkt Bernadette \
                    von Aktenberg ausführlich.";
        let scenes = openings(&format!("{long}\n"));
        assert_eq!(
            scenes,
            ["Die erste Szene besteht nur aus Prüftext und verlinkt…"]
        );
        assert_eq!(openings("Kurz.\n"), ["Kurz."]);
    }
}
