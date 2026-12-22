import SwiftUI

/// "Zeitstrahl": the chapters, scenes and events of the series on tracks per figure
/// and thread, by story time or in the order of publication. A click on an
/// item opens the chapter that tells it, at the scene if it is one. Where an item lies is decided in
/// `Timeline.swift`, what it lies on in the core.
struct TimelineSheet: View {
    let session: SeriesSession
    @State private var axis = TimelineAxis.storyTime
    @State private var state = LoadState.loading
    /// Whether the open chapter could not be saved before the last load.
    @State private var chapterUnsaved = false
    /// The placement of each view, computed once per load when first shown.
    /// Until the placement of a newer load is ready, the older one stays on
    /// the sheet with the timeline it belongs to.
    @State private var placements = TimelinePlacements<Placed>()

    private enum LoadState {
        case loading
        case failed(String)
        case loaded(SeriesTimeline, [TimelineEntry])
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Zeitstrahl")
                    .font(.headline)
                Spacer()
                Picker("Ansicht", selection: $axis) {
                    Text("Erzählte Zeit").tag(TimelineAxis.storyTime)
                    Text("Erscheinungsreihenfolge").tag(TimelineAxis.publication)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                Spacer()
                Button("Schließen") { session.showsTimeline = false }
                    .keyboardShortcut(.cancelAction)
            }
            if let loadError = session.loadError {
                // The series no longer loads; what the sheet showed is out of date.
                problem(loadError)
            } else {
                content
            }
            if chapterUnsaved {
                Text("Das offene Kapitel ist nicht gesichert. Der Zeitstrahl zeigt es, wie es in der Datei steht.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(20)
        .frame(minWidth: 760, idealWidth: 1000, minHeight: 440, idealHeight: 560)
        // Loads again whenever the outline was loaded again.
        // On the first opening the index of the mentions is empty: the timeline
        // comes at once without them, and a second load waits for the index.
        // While another program builds the index, it comes with the last state
        // and loads again until the index is free.
        .task(id: session.outlineRevision) {
            guard await load(waiting: false) == .pending else { return }
            while await load(waiting: true) == .pending {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else { return }
            }
        }
        // Places the entries of the shown view once per load, away from the
        // main thread: a series with very many entries must not freeze the window.
        .task(id: PlacementRequest(load: placements.load, axis: axis)) {
            let request = PlacementRequest(load: placements.load, axis: axis)
            guard case .loaded(let timeline, let entries) = state, placements.needsPlacement(axis) else { return }
            let axis = axis
            let trackCount = timeline.tracks.count
            let slots = Int(timeline.slots)
            let placement = await Task.detached(priority: .userInitiated) {
                TimelineChart.placement(entries: entries, axis: axis, trackCount: trackCount, slots: slots)
            }.value
            // A newer load is under way; its placement counts.
            guard !Task.isCancelled else { return }
            placements.store(Placed(timeline: timeline, entries: entries, placement: placement), axis: axis, load: request.load)
        }
    }

    private enum LoadOutcome {
        case done
        /// The mentions are not up to date yet: the index was empty, or
        /// another program builds it.
        case pending
    }

    /// Loads the timeline and shows it; a load that a newer one replaced
    /// changes nothing and counts as done.
    @discardableResult
    private func load(waiting: Bool) async -> LoadOutcome {
        let (saved, result) = await session.loadTimeline(waiting: waiting)
        // A newer load is under way; its result counts.
        guard !Task.isCancelled else { return .done }
        chapterUnsaved = !saved
        switch result {
        case .success(let timeline):
            state = .loaded(timeline, timeline.items.map(TimelineEntry.init))
            placements.loaded()
            return timeline.mentionsPending ? .pending : .done
        case .failure(let problem):
            state = .failed(problem.text)
            return .done
        }
    }

    private struct PlacementRequest: Equatable {
        let load: Int
        let axis: TimelineAxis
    }

    /// A placement with the timeline it was computed for.
    private struct Placed {
        let timeline: SeriesTimeline
        let entries: [TimelineEntry]
        let placement: TimelinePlacement
    }
}

extension TimelineSheet {
    @ViewBuilder private var content: some View {
        switch state {
        case .loading:
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let text):
            problem(text)
        case .loaded(_, let entries):
            if entries.isEmpty {
                Text("Noch keine Kapitel oder Ereignisse.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let placed = placements[axis] {
                TimelineChart(
                    session: session, timeline: placed.timeline, entries: placed.entries, axis: axis,
                    placement: placed.placement)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private func problem(_ text: String) -> some View {
        VStack(spacing: 8) {
            Text("Zeitstrahl nicht geladen")
                .font(.title3)
            Text(text)
                .multilineTextAlignment(.center)
                .textSelection(.enabled)
            // Loading the series again loads the timeline again.
            Button("Erneut laden") {
                state = .loading
                Task { await session.reload() }
            }
            .disabled(session.isLoading)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The tracks with their bars and the axis above them.
private struct TimelineChart: View {
    let session: SeriesSession
    let timeline: SeriesTimeline
    let entries: [TimelineEntry]
    let axis: TimelineAxis
    let placement: TimelinePlacement

    /// The part of the chart in the window, in points of the chart; only what
    /// lies in it, with a margin, is built.
    @State private var visibleY: ClosedRange<Double> = 0...3000
    @State private var visibleX: ClosedRange<Double> = 0...4000

    private static let nameWidth: CGFloat = 190
    private nonisolated static let axisHeight: CGFloat = 26
    private nonisolated static let rowHeight: CGFloat = 26
    private static let barHeight: CGFloat = 20
    private nonisolated static let trackGap: CGFloat = 8
    /// Width of the story time before the window is wider.
    private static let storyWidth: CGFloat = 1200
    /// Width of a chapter in the order of publication before the window is wider.
    private static let slotWidth: CGFloat = 96

    /// Where the entries of `axis` lie; runs off the main thread.
    nonisolated static func placement(entries: [TimelineEntry], axis: TimelineAxis, trackCount: Int, slots: Int)
        -> TimelinePlacement {
        TimelinePlacement(
            entries: entries, axis: axis, trackCount: trackCount, slots: slots,
            top: Double(axisHeight), rowHeight: Double(rowHeight), trackGap: Double(trackGap))
    }

    var body: some View {
        let layout = placement.layout
        let tops = placement.tops.map { CGFloat($0) }
        let height = tops.last ?? Self.axisHeight
        VStack(alignment: .leading, spacing: 8) {
            GeometryReader { geometry in
                let width = chartWidth(available: geometry.size.width - Self.nameWidth)
                ScrollView(.vertical) {
                    HStack(alignment: .top, spacing: 0) {
                        names(tops: tops)
                            .frame(width: Self.nameWidth, height: height, alignment: .topLeading)
                        ScrollView(.horizontal) {
                            chart(layout, tops: tops, width: width)
                                .frame(width: width, height: height, alignment: .topLeading)
                        }
                        .onScrollGeometryChange(for: ClosedRange<Double>.self) { scroll in
                            TimelinePlacement.band(offset: scroll.contentOffset.x, size: scroll.containerSize.width)
                        } action: { _, band in
                            visibleX = band
                        }
                    }
                }
                .onScrollGeometryChange(for: ClosedRange<Double>.self) { scroll in
                    TimelinePlacement.band(offset: scroll.contentOffset.y, size: scroll.containerSize.height)
                } action: { _, band in
                    visibleY = band
                }
            }
            if layout.leftOut > 0 {
                Text(leftOutText(layout.leftOut))
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            if timeline.mentionsPending {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.small)
                    Text("Erwähnungen werden ergänzt …")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            if !timeline.mentionProblem.isEmpty {
                Text("Erwähnungen fehlen: \(timeline.mentionProblem)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
    }

    /// The tracks in the visible part.
    private var visibleTracks: Range<Int> {
        placement.tracks(fromY: visibleY.lowerBound, toY: visibleY.upperBound)
    }

    private func chartWidth(available: CGFloat) -> CGFloat {
        let wanted: CGFloat = switch axis {
        case .storyTime: Self.storyWidth
        case .publication: CGFloat(timeline.slots) * Self.slotWidth
        }
        return max(wanted, available, 200)
    }

    private func names(tops: [CGFloat]) -> some View {
        ZStack(alignment: .topLeading) {
            ForEach(visibleTracks.filter { $0 < timeline.tracks.count }, id: \.self) { index in
                let track = timeline.tracks[index]
                Text(trackName(track))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .help(trackName(track))
                    .frame(width: Self.nameWidth - 12, height: Self.rowHeight, alignment: .leading)
                    .offset(y: tops[index])
            }
        }
    }

    private func chart(_ layout: TimelineLayout, tops: [CGFloat], width: CGFloat) -> some View {
        ZStack(alignment: .topLeading) {
            // Ground of every track.
            ForEach(Array(visibleTracks), id: \.self) { index in
                RoundedRectangle(cornerRadius: 4)
                    .fill(.quaternary.opacity(0.5))
                    .frame(width: width, height: CGFloat(layout.rows[index]) * Self.rowHeight)
                    .offset(y: tops[index])
            }
            ForEach(Array(marks.enumerated()), id: \.offset) { _, mark in
                Text(mark.label)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .fixedSize()
                    .offset(x: mark.position * width + 2, y: 4)
                Rectangle()
                    .fill(.separator)
                    .frame(width: 1, height: (tops.last ?? 0) - Self.axisHeight + 6)
                    .offset(x: mark.position * width, y: Self.axisHeight - 6)
            }
            ForEach(visibleBars(width: width), id: \.self) { index in
                let bar = layout.bars[index]
                self.bar(bar, width: width)
                    .offset(
                        x: bar.start * width,
                        y: tops[bar.track] + CGFloat(bar.row) * Self.rowHeight + (Self.rowHeight - Self.barHeight) / 2)
            }
        }
    }

    /// Indexes into the bars of the layout that lie in the visible part.
    private func visibleBars(width: CGFloat) -> [Int] {
        guard width > 0 else { return [] }
        return placement.bars(
            fromY: visibleY.lowerBound, toY: visibleY.upperBound,
            from: visibleX.lowerBound / Double(width), to: visibleX.upperBound / Double(width))
    }

    private func bar(_ bar: TimelineBar, width: CGFloat) -> some View {
        let item = timeline.items[bar.entry]
        let entry = entries[bar.entry]
        let canJump = session.canJump(to: entry)
        let color: Color = item.kind == .event ? .orange : .accentColor
        // Only mentioned: dashed and paler, so it stands apart from what the author wrote down.
        let fill = (canJump ? 0.3 : 0.15) * (bar.mentionedOnly ? 0.5 : 1)
        let stroke = bar.mentionedOnly ? StrokeStyle(lineWidth: 1, dash: [3, 2]) : StrokeStyle(lineWidth: 1)
        let text = help(item, mentionedOnly: bar.mentionedOnly)
        return Button {
            session.jump(to: entry)
        } label: {
            Text(item.name)
                .font(.caption)
                .lineLimit(1)
                .truncationMode(.tail)
                .padding(.horizontal, 4)
                .frame(width: max(bar.width * width - 2, 6), height: Self.barHeight, alignment: .leading)
                .background(color.opacity(fill), in: RoundedRectangle(cornerRadius: 4))
                .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(color.opacity(0.6), style: stroke))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!canJump)
        .help(text)
        .accessibilityLabel(text)
    }

    /// Labels above the axis with their place, 0...1.
    private var marks: [(label: String, position: Double)] {
        switch axis {
        case .storyTime:
            guard let extent = placement.extent else { return [] }
            return timeline.ticks.map { ($0.label, TimelineLayout.position(ofDay: $0.day, in: extent)) }
        case .publication:
            return timeline.books.filter { $0.slots > 0 }.map {
                ($0.label, TimelineLayout.position(ofSlot: Int($0.firstSlot), slots: Int(timeline.slots)))
            }
        }
    }

    private func trackName(_ track: TimelineTrack) -> String {
        switch track.kind {
        case .figure, .rest: track.name
        case .thread: String(localized: "Strang: \(track.name)")
        }
    }

    private func help(_ item: TimelineItem, mentionedOnly: Bool) -> String {
        let kind = switch item.kind {
        case .chapter: String(localized: "Kapitel")
        case .scene: String(localized: "Szene")
        case .event: String(localized: "Ereignis")
        }
        let told = item.toldIn.isEmpty ? "" : String(localized: "erzählt in \(item.toldIn)")
        let text = TimelineText.help(name: "\(item.name) (\(kind))", date: item.dateText, toldIn: told,
                                     mentionedOnly: mentionedOnly)
        // Only an item whose sources name no chapter says so; one that cannot be opened right now does not.
        guard TimelineLayout.target(of: TimelineEntry(item)) == nil else { return text }
        return text + "\n" + String(localized: "Keine Quelle nennt ein Kapitel, kein Sprung möglich.")
    }

    private func leftOutText(_ count: Int) -> String {
        switch axis {
        case .storyTime: String(localized: "Nicht auf dieser Achse: \(count) ohne lesbares Datum.")
        case .publication: String(localized: "Nicht auf dieser Achse: \(count) ohne Platz in einem Band.")
        }
    }
}
