import AppKit
import SwiftUI

/// Calls `onClose` when the window around the view closes. Unlike
/// `onDisappear` it does not fire for a window tab that only moves to the
/// back.
///
/// With `mayClose` the window asks first: if `needsAsking` is true, the
/// close waits for `mayClose`, and the window closes only if it answers
/// `true`. The window keeps its delegate from SwiftUI; a proxy in front of
/// it answers `windowShouldClose` and passes on everything else.
struct WindowCloseObserver: NSViewRepresentable {
    let onClose: @MainActor () -> Void
    var needsAsking: @MainActor () -> Bool = { false }
    var mayClose: @MainActor () async -> Bool = { true }

    func makeNSView(context: Context) -> ObserverView {
        ObserverView(observer: self)
    }

    func updateNSView(_ view: ObserverView, context: Context) {
        view.observer = self
        view.installGuard()
    }

    final class ObserverView: NSView {
        var observer: WindowCloseObserver
        private var closeObserver: NSObjectProtocol?
        private let guardProxy = CloseGuard()

        init(observer: WindowCloseObserver) {
            self.observer = observer
            super.init(frame: .zero)
            guardProxy.view = self
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) {
            fatalError("init(coder:) is not supported")
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let closeObserver {
                NotificationCenter.default.removeObserver(closeObserver)
                self.closeObserver = nil
            }
            guard let window else { return }
            closeObserver = NotificationCenter.default.addObserver(
                forName: NSWindow.willCloseNotification, object: window, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.observer.onClose() }
            }
            installGuard()
        }

        /// Puts the proxy in front of the delegate SwiftUI set, again if it
        /// set a new one.
        func installGuard() {
            guard let window, window.delegate !== guardProxy else { return }
            guardProxy.original = window.delegate
            window.delegate = guardProxy
        }
    }

    /// Answers `windowShouldClose` and forwards every other delegate call to
    /// the original delegate.
    final class CloseGuard: NSObject, NSWindowDelegate {
        weak var original: NSWindowDelegate?
        weak var view: ObserverView?
        private var allowed = false
        private var asking = false

        func windowShouldClose(_ sender: NSWindow) -> Bool {
            let originalAnswer = { self.original?.windowShouldClose?(sender) ?? true }
            guard !allowed, let observer = view?.observer, observer.needsAsking() else {
                return originalAnswer()
            }
            guard !asking else { return false }
            asking = true
            Task { @MainActor in
                let may = await observer.mayClose()
                self.asking = false
                guard may else { return }
                self.allowed = true
                sender.performClose(nil)
                self.allowed = false
            }
            return false
        }

        override func responds(to selector: Selector!) -> Bool {
            super.responds(to: selector) || (original?.responds(to: selector) ?? false)
        }

        override func forwardingTarget(for selector: Selector!) -> Any? {
            if let original, original.responds(to: selector) { return original }
            return super.forwardingTarget(for: selector)
        }
    }
}
