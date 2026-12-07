import Observation
import OSLog
import SwiftUI
import WebKit

/// The editor surface in a web view and the bridge to it, see
/// `editor/README.md`. Sends messages as arguments, never as source text,
/// and takes messages only from the main frame of the surface.
@MainActor
@Observable
final class EditorController {
    /// Protocol version of the surface this app speaks.
    static let expectedProtocol = 4

    enum Status: Equatable {
        case loading
        case ready
        case failed(String)
    }

    private(set) var status: Status = .loading
    /// Called on each `ready` with a matching protocol, also after the page
    /// loaded again; the surface has then lost its settings and text.
    @ObservationIgnored var onReady: (() -> Void)?

    @ObservationIgnored private var view: WKWebView?
    @ObservationIgnored private var coordinator: EditorCoordinator?
    @ObservationIgnored private let log = Logger(subsystem: "net.staude.amiscara.writer", category: "editor")

    /// The web view, created on first use.
    var webView: WKWebView {
        if let view { return view }
        let coordinator = EditorCoordinator(controller: self)
        let configuration = WKWebViewConfiguration()
        let root = Bundle.main.resourceURL!.appending(path: "Editor", directoryHint: .isDirectory)
        configuration.setURLSchemeHandler(EditorSchemeHandler(root: root), forURLScheme: EditorSchemeHandler.scheme)
        let content = configuration.userContentController
        content.addUserScript(
            WKUserScript(source: Self.hostScript, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        content.add(coordinator, contentWorld: .page, name: Self.handlerName)
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = coordinator
        self.view = view
        self.coordinator = coordinator
        view.load(URLRequest(url: EditorSchemeHandler.indexURL))
        return view
    }

    /// Sends the typography of the series and the read-only switch.
    func sendSettings(typography: SeriesTypography, readOnly: Bool) {
        send([
            "type": "settings",
            "typografie": [
                "anfuehrungszeichen": typography.quotes.surfaceValue,
                "gedankenstrich": typography.dash.surfaceValue,
            ],
            "schreibgeschuetzt": readOnly,
        ])
    }

    /// Shows `text` with an empty history, the cursor at `cursor` (UTF-16
    /// units); a cursor after the start rolls its line to the top.
    func load(text: String, cursor: UInt64 = 0) {
        send(["type": "load", "text": text, "cursor": cursor])
    }

    /// Puts the cursor at `cursor` and rolls its line to the top; the text stays.
    func select(cursor: UInt64) {
        send(["type": "select", "cursor": cursor])
    }

    private func send(_ message: [String: Any]) {
        guard status == .ready, let view else { return }
        // As JSON string: Booleans keep their type, the surface parses it.
        guard let data = try? JSONSerialization.data(withJSONObject: message),
            let json = String(data: data, encoding: .utf8)
        else { return }
        view.callAsyncJavaScript(
            "window.amiscaraEditor.receive(m)", arguments: ["m": json], in: nil, in: .page
        ) { [log] result in
            if case .failure(let error) = result {
                log.error("Nachricht an die Editor-Fläche gescheitert: \(error.localizedDescription, privacy: .public)")
            }
        }
    }

    fileprivate func received(_ body: Any) {
        guard let message = body as? [String: Any], let type = message["type"] as? String else { return }
        switch type {
        case "ready":
            let version = (message["protocol"] as? NSNumber)?.intValue ?? 0
            guard version == Self.expectedProtocol else {
                status = .failed(
                    String(localized: "Erwartet wird Protokoll \(Self.expectedProtocol), die Fläche hat \(version)."))
                return
            }
            status = .ready
            onReady?()
        case "error":
            let text = message["message"] as? String ?? ""
            log.error("Editor-Fläche meldet: \(text, privacy: .public)")
        default:
            // `changed` and `text` matter only once the app writes (#22).
            break
        }
    }

    fileprivate func failed(_ error: any Error) {
        // A stopped navigation away from the surface leaves the page as it is.
        guard status != .ready else { return }
        status = .failed(error.localizedDescription)
    }

    fileprivate func processTerminated() {
        status = .loading
        view?.reload()
    }

    private static let handlerName = "amiscaraHost"

    /// Gives the surface `window.amiscaraHost.postMessage`.
    private static let hostScript = """
        Object.defineProperty(window, "amiscaraHost", {
          value: Object.freeze({
            postMessage: (message) => window.webkit.messageHandlers.\(handlerName).postMessage(message),
          }),
        });
        """
}

/// Delegate of the web view; holds the controller weakly, the web view
/// keeps its message handler.
private final class EditorCoordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    weak var controller: EditorController?

    init(controller: EditorController) {
        self.controller = controller
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        let origin = message.frameInfo.securityOrigin
        guard message.frameInfo.isMainFrame,
            origin.protocol == EditorSchemeHandler.scheme,
            origin.host == EditorSchemeHandler.host
        else { return }
        controller?.received(message.body)
    }

    func webView(
        _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
    ) {
        let allowed = navigationAction.request.url.map(EditorSchemeHandler.allowsNavigation) ?? false
        decisionHandler(allowed ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
        controller?.failed(error)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        controller?.failed(error)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        controller?.processTerminated()
    }
}

/// Shows the web view of an `EditorController`; it stays the same view as
/// long as the controller lives.
struct EditorWebView: NSViewRepresentable {
    let controller: EditorController

    func makeNSView(context: Context) -> WKWebView {
        controller.webView
    }

    func updateNSView(_ nsView: WKWebView, context: Context) {}
}

extension QuoteStyle {
    /// Value of `anfuehrungszeichen` in the protocol of the surface.
    var surfaceValue: String {
        switch self {
        case .off: "aus"
        case .german: "deutsch"
        case .french: "franzoesisch"
        case .swiss: "schweizerisch"
        }
    }
}

extension DashStyle {
    /// Value of `gedankenstrich` in the protocol of the surface.
    var surfaceValue: String {
        switch self {
        case .off: "aus"
        case .enDash: "halbgeviert"
        case .emDash: "geviert"
        }
    }
}
