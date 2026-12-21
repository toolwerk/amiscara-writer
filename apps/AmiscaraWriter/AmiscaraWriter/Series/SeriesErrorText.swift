import Foundation

/// The German text of the core for a `SeriesError`; never the
/// `localizedDescription`, which shows the Swift case.
func seriesErrorText(_ error: Error) -> String {
    switch error {
    case SeriesError.NotAFolder(let message),
         SeriesError.NoSeriesFile(let message),
         SeriesError.Read(let message),
         SeriesError.ScopeGone(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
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
