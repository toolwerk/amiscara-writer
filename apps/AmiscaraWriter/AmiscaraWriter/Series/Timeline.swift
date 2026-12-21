import Foundation

/// Rules of the timeline: where a chapter, a scene or an event lies in each of the two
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

/// A chapter, a scene or an event as the layout needs it.
struct TimelineEntry: Equatable, Sendable {
    /// Indexes of the tracks it lies on.
    var tracks: [Int]
    /// First and last day of its period in the calendar; `nil` without a date.
    var days: ClosedRange<Int64>?
    /// Place in the order of publication, from 0; `nil` without one.
    var slot: Int?
    /// The chapter that tells it; `nil` if only a book or nothing is known.
    var chapter: ChapterRef?
    /// The scene of `chapter`; `nil` for everything but a scene.
    var scene: UInt32?
    /// The part of the slot it takes, from 0, and how many parts the slot
    /// has: the scenes of a chapter share its slot.
    var slotPart = 0
    var slotParts = 1
    /// The tracks of `tracks` it lies on only because it mentions their
    /// entry, without anything written down for it.
    var mentionedOnly: Set<Int> = []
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
    /// The entry lies on this track only because it mentions its entry.
    var mentionedOnly = false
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

    /// Where part `part` of `parts` of the slot `slot` begins, 0...1, and how
    /// wide it is. A part that does not exist is the whole slot.
    static func span(slot: Int, part: Int, parts: Int, slots: Int) -> (start: Double, width: Double) {
        let whole = 1 / Double(max(slots, 1))
        let start = position(ofSlot: slot, slots: slots)
        guard parts > 1, part >= 0, part < parts else { return (start, whole) }
        return (start + whole * Double(part) / Double(parts), whole / Double(parts))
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
                let span = span(slot: slot, part: entry.slotPart, parts: entry.slotParts, slots: slots)
                spans.append((index, span.start, span.width))
            }
        }
        spans.sort { ($0.start, $0.entry) < ($1.start, $1.entry) }

        var bars: [TimelineBar] = []
        var rows = Array(repeating: 1, count: max(trackCount, 0))
        // Rows of every track whose last bar still reaches on, by right edge,
        // and rows that are free again, by number. The spans come from left to
        // right, so a row once free stays free; the first row whose last bar
        // ends before a span begins is the smallest free one.
        var busy = Array(repeating: MinHeap<RowEnd>(), count: max(trackCount, 0))
        var free = Array(repeating: MinHeap<Int>(), count: max(trackCount, 0))
        var used = Array(repeating: 0, count: max(trackCount, 0))
        // Rounding must not push a bar that begins where another ends down a row.
        let slack = 1e-9
        for span in spans {
            for track in entries[span.entry].tracks where track >= 0 && track < trackCount {
                while let next = busy[track].first, next.end <= span.start + slack {
                    busy[track].removeFirst()
                    free[track].insert(next.row)
                }
                let row: Int
                if let freeRow = free[track].removeFirst() {
                    row = freeRow
                } else {
                    row = used[track]
                    used[track] += 1
                }
                busy[track].insert(RowEnd(end: span.start + span.width, row: row))
                rows[track] = max(rows[track], row + 1)
                bars.append(TimelineBar(entry: span.entry, track: track, row: row, start: span.start, width: span.width,
                                        mentionedOnly: entries[span.entry].mentionedOnly.contains(track)))
            }
        }
        bars.sort { ($0.track, $0.start, $0.entry) < ($1.track, $1.start, $1.entry) }
        return TimelineLayout(bars: bars, rows: rows, leftOut: leftOut)
    }

    /// What a click on `entry` chooses in the outline: its chapter, with the
    /// scene if the entry is one. `nil` if the entry names no chapter.
    static func target(of entry: TimelineEntry) -> OutlineSelection? {
        entry.chapter.map { OutlineSelection(chapter: $0, scene: entry.scene) }
    }
}

/// The right edge of the last bar in a row.
private struct RowEnd: Comparable {
    let end: Double
    let row: Int

    static func < (lhs: RowEnd, rhs: RowEnd) -> Bool { (lhs.end, lhs.row) < (rhs.end, rhs.row) }
}

/// A binary heap that hands out its smallest element first.
private struct MinHeap<Element: Comparable> {
    private var items: [Element] = []

    var first: Element? { items.first }

    mutating func insert(_ item: Element) {
        items.append(item)
        var child = items.count - 1
        while child > 0 {
            let parent = (child - 1) / 2
            guard items[child] < items[parent] else { break }
            items.swapAt(child, parent)
            child = parent
        }
    }

    @discardableResult
    mutating func removeFirst() -> Element? {
        guard let top = items.first else { return nil }
        let last = items.removeLast()
        guard !items.isEmpty else { return top }
        items[0] = last
        var parent = 0
        while true {
            let left = 2 * parent + 1
            let right = left + 1
            var smallest = parent
            if left < items.count && items[left] < items[smallest] { smallest = left }
            if right < items.count && items[right] < items[smallest] { smallest = right }
            guard smallest != parent else { break }
            items.swapAt(parent, smallest)
            parent = smallest
        }
        return top
    }
}

/// A layout ready to draw, computed once per load and view and away from the
/// main thread: where every track begins and which bars lie in a part of the
/// sheet, so the sheet builds only the bars one can see.
struct TimelinePlacement: Sendable {
    let layout: TimelineLayout
    /// The days the story time reaches over; `nil` if no entry has a date.
    let extent: ClosedRange<Int64>?
    /// Top edge of every track, and the bottom of the last one at the end.
    let tops: [Double]
    let rowHeight: Double
    /// For every track and row the indexes into `layout.bars`, left to right.
    private let rowBars: [[[Int]]]

    /// `top` is where the first track begins, `trackGap` the space below a track.
    init(entries: [TimelineEntry], axis: TimelineAxis, trackCount: Int, slots: Int,
         top: Double, rowHeight: Double, trackGap: Double) {
        let layout = TimelineLayout.make(entries: entries, axis: axis, trackCount: trackCount, slots: slots)
        self.layout = layout
        extent = TimelineLayout.extent(of: entries)
        self.rowHeight = rowHeight
        var tops: [Double] = []
        var y = top
        for rows in layout.rows {
            tops.append(y)
            y += Double(rows) * rowHeight + trackGap
        }
        tops.append(y)
        self.tops = tops
        var rowBars = layout.rows.map { Array(repeating: [Int](), count: $0) }
        // The bars are sorted by track and start, so every row stays left to right.
        for (index, bar) in layout.bars.enumerated() {
            rowBars[bar.track][bar.row].append(index)
        }
        self.rowBars = rowBars
    }

    /// The part of a scroll view in the window, in points of its content, with
    /// a margin of the window's size on both sides, so rolling shows no gaps.
    static func band(offset: Double, size: Double) -> ClosedRange<Double> {
        let margin = max(size, 100)
        return (offset - margin)...(offset + max(size, 0) + margin)
    }

    /// The tracks that reach into the band from `top` to `bottom`.
    func tracks(fromY top: Double, toY bottom: Double) -> Range<Int> {
        let count = tops.count - 1
        guard count > 0, bottom >= top else { return 0..<0 }
        // First track whose bottom edge lies below `top`.
        let first = partition(count) { tops[$0 + 1] > top }
        // First track that begins below `bottom`.
        let end = partition(count) { tops[$0] > bottom }
        return first..<max(first, end)
    }

    /// Indexes into `layout.bars` of the bars that reach into the band from
    /// `top` to `bottom` and into the part `from...to` of the axis (shares
    /// 0...1), by track, row and start.
    func bars(fromY top: Double, toY bottom: Double, from: Double, to: Double) -> [Int] {
        var found: [Int] = []
        for track in tracks(fromY: top, toY: bottom) {
            let rows = rowBars[track]
            guard !rows.isEmpty else { continue }
            let firstRow = max(Int(((top - tops[track]) / rowHeight).rounded(.down)), 0)
            let lastRow = min(Int(((bottom - tops[track]) / rowHeight).rounded(.down)), rows.count - 1)
            guard firstRow <= lastRow else { continue }
            for row in firstRow...lastRow {
                found.append(contentsOf: bars(in: rows[row], from: from, to: to))
            }
        }
        return found
    }

    /// The bars of one row that reach into `from...to`. Bars of a row do not
    /// overlap, so their right edges grow from left to right.
    private func bars(in row: [Int], from: Double, to: Double) -> ArraySlice<Int> {
        let bars = layout.bars
        let first = partition(row.count) { bars[row[$0]].start + bars[row[$0]].width >= from }
        var end = first
        while end < row.count && bars[row[end]].start <= to {
            end += 1
        }
        return row[first..<end]
    }

    /// The first index in `0..<count` for which `isAfter` holds; `isAfter`
    /// must be false up to some index and true from there on.
    private func partition(_ count: Int, _ isAfter: (Int) -> Bool) -> Int {
        var low = 0
        var high = count
        while low < high {
            let middle = (low + high) / 2
            if isAfter(middle) { high = middle } else { low = middle + 1 }
        }
        return low
    }
}

/// The placements of the two views, each with the load it was computed for.
/// A view is placed once per load, when it is first shown. The placement of an
/// older load stays until the newer one is ready, so a reload keeps the sheet
/// and its scroll position; a placement that finishes after a newer load came
/// is dropped, so the sheet never draws an old placement over new entries.
struct TimelinePlacements<Value> {
    /// Counts the loads.
    private(set) var load = 0
    private var stored: [TimelineAxis: (load: Int, value: Value)] = [:]

    /// A new load of the timeline arrived.
    mutating func loaded() {
        load += 1
    }

    /// Whether `axis` has no placement of the newest load yet.
    func needsPlacement(_ axis: TimelineAxis) -> Bool {
        stored[axis]?.load != load
    }

    /// The newest placement of `axis` there is, perhaps of an older load.
    subscript(axis: TimelineAxis) -> Value? {
        stored[axis]?.value
    }

    /// Keeps `value` as the placement of `axis`, computed for `load`; a
    /// placement of an older load is dropped. Says whether it was kept.
    @discardableResult
    mutating func store(_ value: Value, axis: TimelineAxis, load: Int) -> Bool {
        guard load == self.load else { return false }
        stored[axis] = (load, value)
        return true
    }
}

/// Texts of the timeline that need no app.
enum TimelineText {
    /// What the pointer over an item shows: name, date, where it is told and,
    /// on a track it lies on only because it mentions the entry, that it is
    /// only mentioned; one per line, empty parts are left out.
    static func help(name: String, date: String, toldIn: String, mentionedOnly: Bool = false) -> String {
        let note = mentionedOnly ? String(localized: "Nur erwähnt, ohne Angabe im Kapitel") : ""
        return [name, date, toldIn, note].filter { !$0.isEmpty }.joined(separator: "\n")
    }
}
