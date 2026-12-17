import AppKit

/// Owns the series library, keeps the open series for the next start and
/// takes folders and `amiscara-writer://open?path=<folder>` URLs from the
/// system (`open`, other apps). The system hands them to the running app,
/// so there is only ever one. Folders from an address follow the rules of
/// `ExternalOpen`, folders from Finder open like the panel.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let library = SeriesLibrary()

    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls {
            if url.isFileURL {
                library.open(path: url.path)
            } else if let path = ExternalOpen.seriesPath(fromOpenURL: url) {
                library.openFromAddress(path: path)
            } else {
                let alert = NSAlert()
                alert.alertStyle = .warning
                alert.messageText = String(localized: "Adresse nicht verstanden")
                alert.informativeText = url.absoluteString
                alert.runModal()
            }
        }
        // A start by an address or a folder (Finder, Dock) shows no window
        // of its own.
        library.showStartWindowIfNoWindow()
        NSApp.activate()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let center = NotificationCenter.default
        center.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) {
            [library] _ in
            MainActor.assumeIsolated {
                _ = Task {
                    _ = await library.flushEntries()
                    _ = await library.flushAll()
                }
            }
        }
        center.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) {
            [library] _ in
            MainActor.assumeIsolated { _ = Task { await library.checkDiskAll() } }
        }
    }

    /// Saves the forms of the almanac and every open chapter first, the
    /// chapters after asking their surface for the text; if one cannot be
    /// saved, asks. Windows
    /// that close from here on stay in the list for the next start.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        // With a chapter open, always ask the surface for its text first (with
        // a time limit) instead of relying on the order of WebKit's messages.
        guard library.hasOpenChapter || library.hasUnsavedEntry else {
            library.isTerminating = true
            // A copy for recovery may still be on its way out, e.g. after
            // "Als Kopie ablegen und schließen": wait for it.
            Task {
                await library.finishRecoveryWork()
                NSApp.reply(toApplicationShouldTerminate: true)
            }
            return .terminateLater
        }
        Task {
            // The forms of the almanac first, then the chapters.
            let entriesSettled = await UnsavedEntries.settle(await library.flushEntries(), quitting: true)
            let quit = if entriesSettled {
                await UnsavedChapters.settle({ await self.library.flushAll() }, quitting: true)
            } else {
                false
            }
            if quit {
                library.isTerminating = true
                // A copy for recovery of text saved just now goes first.
                await library.finishRecoveryWork()
            }
            NSApp.reply(toApplicationShouldTerminate: quit)
        }
        return .terminateLater
    }
}
