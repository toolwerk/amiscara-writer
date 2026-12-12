import Foundation
import Observation

/// The settings of one open series as the settings window shows them:
/// typography rules and calendar file from its `reihe.yml`. Reads them
/// through the core and writes them through it; after a change the window
/// of the series loads its folder again.
@MainActor
@Observable
final class SeriesSettingsModel {
    /// The series folder shown, `nil` without open series.
    private(set) var path: String?
    private(set) var typography = SeriesTypography(quotes: .off, dash: .off)
    /// `kalender` of the series, `nil` for the Gregorian calendar.
    private(set) var calendar: String?
    /// Whether the values of `path` are read.
    private(set) var isLoaded = false
    private(set) var isWriting = false
    /// Why the series was not read or the last change failed.
    private(set) var problem: String?

    @ObservationIgnored private let library: SeriesLibrary

    init(library: SeriesLibrary) {
        self.library = library
    }

    /// Shows the series at `path` and reads its values.
    func show(path: String?) async {
        if self.path != path {
            self.path = path
            isLoaded = false
            problem = nil
        }
        await load()
    }

    /// Reads the values again, e.g. after the file changed outside.
    func load() async {
        guard let path, !isWriting else { return }
        let result = await Task.detached { Result(catching: { try loadSeries(path: path) }) }.value
        // Another series was chosen meanwhile.
        guard self.path == path else { return }
        switch result {
        case .success(let outline):
            typography = outline.typography
            calendar = outline.calendar
            isLoaded = true
        case .failure(let error):
            isLoaded = false
            problem = seriesErrorText(error)
        }
    }

    func setQuotes(_ quotes: QuoteStyle) async {
        let wanted = SeriesTypography(quotes: quotes, dash: typography.dash)
        await write { try setSeriesTypography(seriesPath: $0, typography: wanted) }
    }

    func setDash(_ dash: DashStyle) async {
        let wanted = SeriesTypography(quotes: typography.quotes, dash: dash)
        await write { try setSeriesTypography(seriesPath: $0, typography: wanted) }
    }

    /// Makes the file at `chosen` the calendar of the series, if it lies in
    /// its folder.
    func setCalendar(chosenFile chosen: String) async {
        guard let path else { return }
        switch SettingsRules.calendarPath(chosen: chosen, seriesPath: path) {
        case .success(let relative):
            await write { try setSeriesCalendar(seriesPath: $0, path: relative) }
        case .failure(let refusal):
            problem = refusal.text
        }
    }

    /// Removes the calendar file, so Writer computes with the Gregorian calendar.
    func removeCalendar() async {
        await write { try setSeriesCalendar(seriesPath: $0, path: nil) }
    }

    /// One change at a time; afterwards the values are read from the file
    /// again and the window of the series follows.
    private func write(_ change: @escaping @Sendable (String) throws -> Void) async {
        guard let path, isLoaded, !isWriting else { return }
        isWriting = true
        problem = nil
        let result = await Task.detached { Result { try change(path) } }.value
        isWriting = false
        if case .failure(let error) = result {
            problem = settingFailureText(error)
        }
        await load()
        if case .success = result {
            await library.reloadSeries(path: path)
        }
    }
}

/// The German text of the core for a `SettingFailure`.
func settingFailureText(_ error: Error) -> String {
    switch error {
    case SettingFailure.Read(let message),
         SettingFailure.Refused(let message),
         SettingFailure.ChangedOnDisk(let message),
         SettingFailure.Write(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
    }
}
