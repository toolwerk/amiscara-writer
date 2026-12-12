import Foundation

/// Rules of the timeline: where a chapter or an event lies in each of the two
/// views and where a click leads. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app; the core says
/// which tracks, days and slots an item has (`writer_model::timeline`).

/// The two views of the timeline.
enum TimelineAxis: String, CaseIterable, Sendable {
    /// By the date in the calendar of the series.
    case storyTime
    /// By book and chapter, in the order of the outline.
    case publication
}

/// A chapter or an event as the layout needs it.
struct TimelineEntry: Equatable, Sendable {
    /// Indexes of the tracks it lies on.
    var tracks: [Int]
    /// First and last day of its period in the calendar; `nil` without a date.
    var days: ClosedRange<Int64>?
    /// Place in the order of publication, from 0; `nil` without one.
    var slot: Int?
    /// The chapter that tells it; `nil` if only a book or nothing is known.
    var chapter: ChapterRef?
}

/// One item on one track.
struct TimelineBar: Equatable, Sendable {
    /// Index of the entry.
    let entry: Int
    let track: Int
    /// Row within the track, from 0; bars of one row do not overlap.
    let row: Int
    /// Left edge as a share of the axis, 0...1.
    let start: Double
    /// Width as a share of the axis; `start + width` is at most 1.
    let width: Double
}

/// The bars of one view.
struct TimelineLayout: Equatable, Sendable {
    /// By track, within a track from left to right.
    let bars: [TimelineBar]
    /// Rows of every track, at least one each.
    let rows: [Int]
    /// Entries that have no place on this axis: without a date in the story
    /// time, without a slot in the order of publication.
    let leftOut: Int

    /// The narrowest bar of the story time, as a share of the axis: a single
    /// day among many years stays wide enough to hit.
    static let minWidth = 0.04

    /// The days all entries with a date reach over; `nil` if none has one.
    static func extent(of entries: [TimelineEntry]) -> ClosedRange<Int64>? {
        let days = entries.compactMap(\.days)
        guard let first = days.map(\.lowerBound).min(), let last = days.map(\.upperBound).max() else { return nil }
        return first...last
    }

    /// Where `day` lies on an axis over `extent`, 0...1; a day outside lies
    /// at its edge.
    static func position(ofDay day: Int64, in extent: ClosedRange<Int64>) -> Double {
        // Double: the days of a calendar may reach over a million years.
        let total = Double(extent.upperBound) - Double(extent.lowerBound) + 1
        let offset = Double(day) - Double(extent.lowerBound)
        return min(max(offset / total, 0), 1)
    }

    /// Where the slot `slot` of `slots` begins, 0...1.
    static func position(ofSlot slot: Int, slots: Int) -> Double {
        guard slots > 0 else { return 0 }
        return min(max(Double(slot) / Double(slots), 0), 1)
    }

    static func make(entries: [TimelineEntry], axis: TimelineAxis, trackCount: Int, slots: Int) -> TimelineLayout {
        let extent = extent(of: entries)
        var leftOut = 0
        // Start and width of every entry on this axis.
        var spans: [(entry: Int, start: Double, width: Double)] = []
        for (index, entry) in entries.enumerated() {
            switch axis {
            case .storyTime:
                guard let days = entry.days, let extent else {
                    leftOut += 1
                    continue
                }
                let total = Double(extent.upperBound) - Double(extent.lowerBound) + 1
                let length = Double(days.upperBound) - Double(days.lowerBound) + 1
                let width = min(max(length / total, minWidth), 1)
                // A bar widened at the right edge moves back into the axis.
                let start = min(position(ofDay: days.lowerBound, in: extent), 1 - width)
                spans.append((index, start, width))
            case .publication:
                guard let slot = entry.slot, slot >= 0, slot < slots else {
                    leftOut += 1
                    continue
                }
                spans.append((index, position(ofSlot: slot, slots: slots), 1 / Double(slots)))
            }
        }
        spans.sort { ($0.start, $0.entry) < ($1.start, $1.entry) }

        var bars: [TimelineBar] = []
        var rows = Array(repeating: 1, count: max(trackCount, 0))
        // Right edge of the last bar in every row of every track.
        var ends = Array(repeating: [Double](), count: max(trackCount, 0))
        // Rounding must not push a bar that begins where another ends down a row.
        let slack = 1e-9
        for span in spans {
            for track in entries[span.entry].tracks where track >= 0 && track < trackCount {
                let row = ends[track].firstIndex { $0 <= span.start + slack } ?? ends[track].count
                if row == ends[track].count {
                    ends[track].append(span.start + span.width)
                } else {
                    ends[track][row] = span.start + span.width
                }
                rows[track] = max(rows[track], row + 1)
                bars.append(TimelineBar(entry: span.entry, track: track, row: row, start: span.start, width: span.width))
            }
        }
        bars.sort { ($0.track, $0.start, $0.entry) < ($1.track, $1.start, $1.entry) }
        return TimelineLayout(bars: bars, rows: rows, leftOut: leftOut)
    }

    /// What a click on `entry` chooses in the outline: its chapter, no scene.
    /// `nil` if the entry names no chapter.
    static func target(of entry: TimelineEntry) -> OutlineSelection? {
        entry.chapter.map { OutlineSelection(chapter: $0, scene: nil) }
    }
}

/// Texts of the timeline that need no app.
enum TimelineText {
    /// What the pointer over an item shows: name, date and where it is told,
    /// one per line; empty parts are left out.
    static func help(name: String, date: String, toldIn: String) -> String {
        [name, date, toldIn].filter { !$0.isEmpty }.joined(separator: "\n")
    }
}
