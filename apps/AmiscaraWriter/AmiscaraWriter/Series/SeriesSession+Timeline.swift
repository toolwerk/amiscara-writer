import Foundation

/// Why the timeline did not load; the text for the author.
struct TimelineProblem: Error, Equatable {
    let text: String
}

/// The timeline of the series of the window. The rules are in
/// `Timeline.swift` and in the core; loading runs in the background.
extension SeriesSession {
    /// The timeline as the files hold it now. The open chapter is saved
    /// first, so that its front matter and links count as typed; if that
    /// fails, `saved` is false and the timeline shows the files as they are.
    ///
    /// Without `waiting` an index of the mentions that is not current, as on
    /// the first opening of the series or after a change of the almanac or of
    /// a decision, is not rebuilt: the timeline comes at once with what the
    /// index holds and says so in `mentionsPending`; a load with `waiting`
    /// brings the rest.
    func loadTimeline(waiting: Bool = true) async
        -> (saved: Bool, result: Result<SeriesTimeline, TimelineProblem>) {
        let saved = await flush()
        // Events changed in the form of the almanac count too.
        await almanac.flush()
        let path = path
        let result = await Task.detached {
            Result {
                waiting ? try AmiscaraWriter.loadTimeline(path: path) : try loadTimelineAtOnce(path: path)
            }
        }.value
        return (saved, result.mapError { TimelineProblem(text: seriesErrorText($0)) })
    }

    /// Whether a click on `entry` can open its chapter now: it names one the
    /// outline still has, and no reordering runs.
    func canJump(to entry: TimelineEntry) -> Bool {
        canJump(toChapter: entry.chapter)
    }

    /// Chooses the chapter of `entry`, with its scene if it is one, in the outline and closes the timeline.
    /// Does nothing if the chapter is gone or a reordering runs.
    func jump(to entry: TimelineEntry) {
        guard let target = TimelineLayout.target(of: entry), target.scene != nil else {
            if jump(to: TimelineLayout.target(of: entry)) { showsTimeline = false }
            return
        }
        guard canJump(to: entry) else { return }
        showsTimeline = false
        let before = selection
        Task {
            // The sheet read the files anew. The outline, which says where a
            // scene begins, may be older than the last change of the text.
            await reloadAfterChange()
            // Another chapter chosen meanwhile counts.
            guard selection == nil || selection?.chapter == before?.chapter else { return }
            _ = jump(to: target)
        }
    }

    /// Whether a click can open `chapter` now: the outline still has it, and
    /// no reordering runs.
    func canJump(toChapter chapter: ChapterRef?) -> Bool {
        guard let chapter else { return false }
        return !isReordering && self.chapter(chapter) != nil
    }

    /// Chooses `target` in the outline from a sheet and shows the writing
    /// screen; the caller closes its sheet. Returns false and does nothing if
    /// there is no target, its chapter is gone or a reordering runs.
    func jump(to target: OutlineSelection?) -> Bool {
        guard var target, canJump(toChapter: target.chapter) else { return false }
        // A scene that is gone meanwhile leads to its chapter.
        let numbers = chapter(target.chapter)?.scenes.map(\.number) ?? []
        target.scene = OutlineSelection.keptScene(target.scene, among: numbers)
        outlineExpansion.reveal(target)
        if selection?.chapter != target.chapter {
            selection = target
        } else if target.scene != nil {
            // Also if it is chosen already: the cursor may be elsewhere.
            if selection == target { jumpAgain() } else { selection = target }
        }
        // From the almanac the chapter is shown in the writing screen.
        if screen != .writing { Task { await show(.writing) } }
        return true
    }
}

extension TimelineEntry {
    init(_ item: TimelineItem) {
        var days: ClosedRange<Int64>?
        if let first = item.firstDay, let last = item.lastDay, first <= last {
            days = first...last
        }
        var chapter: ChapterRef?
        if let book = item.bookFolder, let file = item.chapterFile {
            chapter = ChapterRef(bookFolder: book, file: file)
        }
        self.init(tracks: item.tracks.map(Int.init), days: days, slot: item.slot.map(Int.init), chapter: chapter,
                  scene: item.scene, slotPart: Int(item.slotPart), slotParts: Int(item.slotParts),
                  mentionedOnly: Set(item.mentionedOnly.map(Int.init)))
    }
}
