//! The scenes of a chapter file.
//!
//! A scene change is a thematic break (`---`, `***` or `___`) directly below the
//! document. A part without a paragraph of its own (for example the head of a chapter
//! with title, subtitle and motto) is no scene. The workshop of the chapter
//! (`workshop_start`, see [`crate::workshop`]) ends its scenes.
//!
//! A scene may say in a comment line at its start who tells it, where and when it plays:
//! `<!-- perspektive: Bernadette; ort: Hafen; datum: 1488-04-02 -->` ([`SceneInfo`]). Any
//! other comment there is a comment and nothing else.
//!
//! Reading scenes writes nothing; [`crate::reorder`] moves a scene with [`scene_bodies`].

use std::cell::OnceCell;
use std::ops::Range;

use writer_markdown::{Block, BlockKind, Pos, blocks};

use crate::book::StoryTime;
use crate::text::line_starts;

/// The keys of a [`SceneInfo`]; only in this spelling, so that a note such as
/// `<!-- Ort: noch prüfen -->` stays one.
const PERSPECTIVE: &str = "perspektive";
const PLACE: &str = "ort";
pub(crate) const SCENE_DATE: &str = "datum";
pub(crate) const SCENE_END: &str = "ende";

/// Characters of the opening text before it is shortened.
const OPENING_CHARS: usize = 60;

/// A scene of a chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    /// From 1, counting only scenes.
    pub number: u32,
    /// From the start of its first block to the end of its last, without the breaks.
    pub pos: Pos,
    /// The line `pos` starts in, 1-based in the whole file like [`crate::WikiLink::line`].
    pub first_line: usize,
    /// The line `pos` ends in.
    pub last_line: usize,
    /// The first paragraph of the scene.
    pub opening: Pos,
    /// The text of the first paragraph, after more than 60 characters shortened at the
    /// last blank before and ended with `…`.
    pub opening_text: String,
    /// What the comment line at the start of the scene says; `None` without one.
    pub info: Option<SceneInfo>,
}

/// What a scene says about itself in a comment line at its start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneInfo {
    /// The comment `<!-- … -->`.
    pub pos: Pos,
    /// Its line, 1-based in the whole file.
    pub line: usize,
    /// `perspektive`, as written.
    pub perspective: Option<String>,
    /// `ort`, as written.
    pub place: Option<String>,
    /// `datum` as its start and `ende` as its end, as written in the calendar of the
    /// series; a value without a digit is no date and left out.
    pub story_time: StoryTime,
}

/// Reads the scenes of a chapter file. Never fails; an empty text has no scenes.
#[must_use]
pub fn read_scenes(markdown: &str) -> Vec<Scene> {
    let mut scenes = Vec::new();
    let mut part = Part::default();
    let starts = OnceCell::new();
    // The 1-based line of a byte.
    let line = |byte: usize| {
        let starts: &Vec<usize> = starts.get_or_init(|| line_starts(markdown));
        starts.partition_point(|&start| start <= byte)
    };
    let all = blocks(markdown);
    let end = workshop_start(&all).unwrap_or(all.len());
    for block in &all[..end] {
        match &block.kind {
            BlockKind::ThematicBreak => {
                scenes.extend(std::mem::take(&mut part).scene(scenes.len(), line));
                continue;
            }
            BlockKind::Comment => {
                if part.comments.is_none() && part.opening.is_none() {
                    part.comments = scene_info(markdown, block.pos, line);
                }
            }
            kind => {
                let info = part.comments.take();
                if let BlockKind::Paragraph { text } = kind
                    && part.opening.is_none()
                {
                    part.opening = Some((block.pos, text.clone()));
                    part.before_opening.clone_from(&info);
                }
                if !part.begun {
                    part.begun = true;
                    part.at_start = info;
                }
            }
        }
        part.blocks = Some(match part.blocks {
            Some((first, _)) => (first, block.pos),
            None => (block.pos, block.pos),
        });
    }
    scenes.extend(part.scene(scenes.len(), line));
    scenes
}

/// What is read of a chapter since the last break.
#[derive(Default)]
struct Part {
    /// The first block and the last.
    blocks: Option<(Pos, Pos)>,
    /// The first paragraph.
    opening: Option<(Pos, String)>,
    /// The first information in the comments right before the next block.
    comments: Option<SceneInfo>,
    /// Whether a block that is no comment was read.
    begun: bool,
    /// The information in the comments before every other block.
    at_start: Option<SceneInfo>,
    /// The information in the comments right before the first paragraph.
    before_opening: Option<SceneInfo>,
}

impl Part {
    /// The part as the scene behind `before` others; `None` without a paragraph. `line` gives
    /// the line of a byte.
    fn scene(self, before: usize, line: impl Fn(usize) -> usize) -> Option<Scene> {
        let (first, last) = self.blocks?;
        let (opening, text) = self.opening?;
        let pos = span(first, last);
        Some(Scene {
            number: u32::try_from(before + 1).unwrap_or(u32::MAX),
            pos,
            first_line: line(pos.bytes.start),
            last_line: line(pos.bytes.end.saturating_sub(1)),
            opening,
            opening_text: shorten(&text),
            // What stands above the first paragraph of the first scene is the head of the
            // chapter, which stays when the scene moves.
            info: if before == 0 {
                self.before_opening
            } else {
                self.at_start
            },
        })
    }
}

/// Reads the comment block at `pos` as the information of a scene: one line of parts
/// `schlüssel: wert` with `;` between them, at least one of them with a key Writer knows.
/// `None` for every other comment. `line` gives the line of a byte.
fn scene_info(markdown: &str, pos: Pos, line: impl Fn(usize) -> usize) -> Option<SceneInfo> {
    let inner = markdown
        .get(pos.bytes.start..pos.bytes.end)?
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?;
    if inner.contains(['\n', '\r']) || inner.contains("-->") {
        return None;
    }
    let mut values: [Option<&str>; 4] = [None; 4];
    for part in inner.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (key, value) = part.split_once(':')?;
        let key = key.trim_end();
        if key.is_empty() || key.contains(char::is_whitespace) {
            return None;
        }
        // Keys of the author are passed over, as in the front matter of a chapter.
        let known = [PERSPECTIVE, PLACE, SCENE_DATE, SCENE_END];
        if let Some(i) = known.iter().position(|k| *k == key) {
            values[i].get_or_insert(value.trim());
        }
    }
    if values.iter().all(Option::is_none) {
        return None;
    }
    let [perspective, place, start, end] = values.map(|value| value.filter(|v| !v.is_empty()));
    // Every form of a date has a digit; "datum: noch offen" is a note.
    let date = |value: Option<&str>| {
        value
            .filter(|v| v.contains(|c: char| c.is_ascii_digit()))
            .map(str::to_owned)
    };
    Some(SceneInfo {
        pos,
        line: line(pos.bytes.start),
        perspective: perspective.map(str::to_owned),
        place: place.map(str::to_owned),
        story_time: StoryTime {
            start: date(start),
            end: date(end),
            malformed: false,
        },
    })
}

/// What moves when a scene moves, as byte ranges of `markdown`, one per scene of
/// [`read_scenes`] in the same order: the scene from its first block to its last. The first
/// scene starts at its first paragraph or the [`SceneInfo`] before it, so the head of the
/// chapter (title, subtitle, motto) stays where it is. The breaks and everything else
/// between the ranges belong to no scene. A range starts at the beginning of the line of
/// its first block if only blanks and tabs stand before it there, so that a scene takes the
/// indentation of its first block along when it moves.
#[must_use]
pub fn scene_bodies(markdown: &str) -> Vec<Range<usize>> {
    read_scenes(markdown)
        .iter()
        .enumerate()
        .map(|(i, scene)| {
            let start = if i == 0 {
                let info = scene.info.as_ref().map(|info| info.pos);
                info.unwrap_or(scene.opening).bytes.start
            } else {
                scene.pos.bytes.start
            };
            indented_line_start(markdown, start)..scene.pos.bytes.end
        })
        .collect()
}

/// The start of the line of `at` in `markdown` if only blanks and tabs stand between them,
/// else `at`.
pub(crate) fn indented_line_start(markdown: &str, at: usize) -> usize {
    let before = &markdown[..at];
    let line = before.rfind(['\n', '\r']).map_or(0, |i| i + 1);
    if before[line..].bytes().all(|b| b == b' ' || b == b'\t') {
        line
    } else {
        at
    }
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
    use super::{SceneInfo, read_scenes, scene_bodies};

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

    /// The information of every scene of `text`.
    fn infos(text: &str) -> Vec<Option<SceneInfo>> {
        read_scenes(text).into_iter().map(|s| s.info).collect()
    }

    #[test]
    fn a_comment_line_at_the_start_tells_about_the_scene() {
        let text = "\u{feff}---\ntitel: A\n---\n\n# Titel\n\n<!--perspektive:Merle Fanholt-->\n\
                    Eins.\n\n---\n\n\
                    <!-- perspektive: Bernadette; ort: Hafen: Kai 3 ; datum: 1488-04-02; ende: 3. April 1488; -->\n\
                    ### Später\n\nZwei.\n\n---\n\nDrei.\n";
        let infos = infos(text);
        assert_eq!(infos.len(), 3);
        let first = infos[0].as_ref().expect("info");
        assert_eq!(first.perspective.as_deref(), Some("Merle Fanholt"));
        assert_eq!((first.line, &first.place), (7, &None));
        assert_eq!(first.story_time, crate::StoryTime::default());
        assert!(text[first.pos.bytes.start..].starts_with("<!--perspektive"));
        let second = infos[1].as_ref().expect("info");
        assert_eq!(second.perspective.as_deref(), Some("Bernadette"));
        assert_eq!(second.place.as_deref(), Some("Hafen: Kai 3"));
        assert_eq!(second.story_time.start.as_deref(), Some("1488-04-02"));
        assert_eq!(second.story_time.end.as_deref(), Some("3. April 1488"));
        assert_eq!(second.line, 12);
        assert_eq!(infos[2], None);
    }

    #[test]
    fn other_comments_stay_comments() {
        for comment in [
            "<!-- Name prüfen -->",
            "<!-- Ort: noch prüfen -->",
            "<!-- Perspektive: passt das? -->",
            "<!-- TODO: kürzen; ort -->",
            "<!-- ort: Hafen; das muss noch geprüft werden -->",
            "<!-- ort: Hafen; noch prüfen: Kran -->",
            "<!-- stimmung: düster -->",
            "<!-- : Hafen; ort: Kai -->",
            "<!-- ort: Hafen --> Text dahinter",
            "<!-- ort: Hafen --> <!-- datum: 1488 -->",
            "<!--\nort: Hafen\n-->",
            "<!-- ort: Hafen\n-->",
            "<!-- -->",
            "<!---->",
            "<!-->",
            "    <!-- ort: Hafen -->",
        ] {
            let text = format!("Eins.\n\n---\n\n{comment}\n\nZwei.\n");
            assert_eq!(infos(&text), [None, None], "{comment}");
        }
    }

    #[test]
    fn unknown_keys_empty_values_and_doubles_change_nothing() {
        let info = |comment: &str| {
            let text = format!("<!-- {comment} -->\nText.\n");
            infos(&text).remove(0).expect("info")
        };
        let read =
            info("stimmung: düster; ort: ; perspektive: A; perspektive: B; datum: noch offen");
        assert_eq!(read.perspective.as_deref(), Some("A"));
        assert_eq!(read.place, None);
        assert_eq!(read.story_time, crate::StoryTime::default());
        assert_eq!(info("ende: 1488").story_time.end.as_deref(), Some("1488"));
    }

    #[test]
    fn the_line_stands_at_the_start_of_the_scene_other_comments_may_be_beside_it() {
        let place = |text: &str| -> Vec<Option<String>> {
            infos(text)
                .into_iter()
                .map(|info| info.and_then(|i| i.place))
                .collect()
        };
        let hafen = Some("Hafen".to_owned());
        // The head of the chapter is not the first scene.
        assert_eq!(place("<!-- ort: Hafen -->\n\n# Titel\n\nEins.\n"), [None]);
        assert_eq!(
            place("# Titel\n\n<!-- ort: Hafen -->\n\n---\n\nEins.\n"),
            [None]
        );
        assert_eq!(
            place("# Titel\n\n<!-- Notiz -->\n<!-- ort: Hafen -->\n<!-- ort: Kai -->\n\nEins.\n"),
            std::slice::from_ref(&hafen)
        );
        let text = "Eins.\n\n<!-- ort: Kai -->\n\nMehr.\n\n---\n\n<!-- Notiz -->\n\n\
                    <!-- ort: Hafen -->\nZwei.\n\n---\n\n### Drei\n\n<!-- ort: Kai -->\nDrei.\n";
        assert_eq!(place(text), [None, hafen, None]);
    }

    #[test]
    fn the_first_scene_takes_its_line_along() {
        let text = "# Titel\n\n<!-- Notiz -->\n<!-- ort: Hafen -->\nEins.\n\n---\n\nZwei.\n";
        let bodies: Vec<&str> = scene_bodies(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(bodies, ["<!-- ort: Hafen -->\nEins.", "Zwei."]);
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
