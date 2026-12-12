import SwiftUI

/// "Zeitstrahl": the chapters and events of the series on tracks per figure
/// and thread, by story time or in the order of publication. A click on an
/// item opens the chapter that tells it. Where an item lies is decided in
/// `Timeline.swift`, what it lies on in the core.
struct TimelineSheet: View {
    let session: SeriesSession
    @State private var axis = TimelineAxis.storyTime
    @State private var state = LoadState.loading
    /// Whether the open chapter could not be saved before the last load.
    @State private var chapterUnsaved = false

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
        .task(id: session.outlineRevision) {
            let (saved, result) = await session.loadTimeline()
            // A newer load is under way; its result counts.
            guard !Task.isCancelled else { return }
            chapterUnsaved = !saved
            switch result {
            case .success(let timeline):
                state = .loaded(timeline, timeline.items.map(TimelineEntry.init))
            case .failure(let problem):
                state = .failed(problem.text)
            }
        }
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
        case .loaded(let timeline, let entries):
            if entries.isEmpty {
                Text("Noch keine Kapitel oder Ereignisse.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                TimelineChart(session: session, timeline: timeline, entries: entries, axis: axis)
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

    private static let nameWidth: CGFloat = 190
    private static let axisHeight: CGFloat = 26
    private static let rowHeight: CGFloat = 26
    private static let barHeight: CGFloat = 20
    private static let trackGap: CGFloat = 8
    /// Width of the story time before the window is wider.
    private static let storyWidth: CGFloat = 1200
    /// Width of a chapter in the order of publication before the window is wider.
    private static let slotWidth: CGFloat = 96

    var body: some View {
        let layout = TimelineLayout.make(
            entries: entries, axis: axis, trackCount: timeline.tracks.count, slots: Int(timeline.slots))
        let tops = trackTops(layout)
        let height = (tops.last ?? Self.axisHeight)
        VStack(alignment: .leading, spacing: 8) {
            GeometryReader { geometry in
                let width = chartWidth(available: geometry.size.width - Self.nameWidth)
                ScrollView(.vertical) {
                    HStack(alignment: .top, spacing: 0) {
                        names(layout, tops: tops)
                            .frame(width: Self.nameWidth, height: height, alignment: .topLeading)
                        ScrollView(.horizontal) {
                            chart(layout, tops: tops, width: width)
                                .frame(width: width, height: height, alignment: .topLeading)
                        }
                    }
                }
            }
            if layout.leftOut > 0 {
                Text(leftOutText(layout.leftOut))
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
    }

    /// Top edge of every track, and the bottom of the last one at the end.
    private func trackTops(_ layout: TimelineLayout) -> [CGFloat] {
        var tops: [CGFloat] = []
        var y = Self.axisHeight
        for rows in layout.rows {
            tops.append(y)
            y += CGFloat(rows) * Self.rowHeight + Self.trackGap
        }
        tops.append(y)
        return tops
    }

    private func chartWidth(available: CGFloat) -> CGFloat {
        let wanted: CGFloat = switch axis {
        case .storyTime: Self.storyWidth
        case .publication: CGFloat(timeline.slots) * Self.slotWidth
        }
        return max(wanted, available, 200)
    }

    private func names(_ layout: TimelineLayout, tops: [CGFloat]) -> some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(timeline.tracks.enumerated()), id: \.offset) { index, track in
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
            ForEach(Array(layout.rows.enumerated()), id: \.offset) { index, rows in
                RoundedRectangle(cornerRadius: 4)
                    .fill(.quaternary.opacity(0.5))
                    .frame(width: width, height: CGFloat(rows) * Self.rowHeight)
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
            ForEach(Array(layout.bars.enumerated()), id: \.offset) { _, bar in
                self.bar(bar, width: width)
                    .offset(
                        x: bar.start * width,
                        y: tops[bar.track] + CGFloat(bar.row) * Self.rowHeight + (Self.rowHeight - Self.barHeight) / 2)
            }
        }
    }

    private func bar(_ bar: TimelineBar, width: CGFloat) -> some View {
        let item = timeline.items[bar.entry]
        let entry = entries[bar.entry]
        let canJump = session.canJump(to: entry)
        let color: Color = item.kind == .event ? .orange : .accentColor
        return Button {
            session.jump(to: entry)
        } label: {
            Text(item.name)
                .font(.caption)
                .lineLimit(1)
                .truncationMode(.tail)
                .padding(.horizontal, 4)
                .frame(width: max(bar.width * width - 2, 6), height: Self.barHeight, alignment: .leading)
                .background(color.opacity(canJump ? 0.3 : 0.15), in: RoundedRectangle(cornerRadius: 4))
                .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(color.opacity(0.6)))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!canJump)
        .help(help(item))
        .accessibilityLabel(help(item))
    }

    /// Labels above the axis with their place, 0...1.
    private var marks: [(label: String, position: Double)] {
        switch axis {
        case .storyTime:
            guard let extent = TimelineLayout.extent(of: entries) else { return [] }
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

    private func help(_ item: TimelineItem) -> String {
        let kind = item.kind == .event ? String(localized: "Ereignis") : String(localized: "Kapitel")
        let told = item.toldIn.isEmpty ? "" : String(localized: "erzählt in \(item.toldIn)")
        let text = TimelineText.help(name: "\(item.name) (\(kind))", date: item.dateText, toldIn: told)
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
