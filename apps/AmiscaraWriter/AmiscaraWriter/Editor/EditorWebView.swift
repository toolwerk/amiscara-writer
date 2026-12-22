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
    static let expectedProtocol = 9

    enum Status: Equatable {
        case loading
        case ready
        case failed(String)
    }

    private(set) var status: Status = .loading
    /// Called on each `ready` with a matching protocol, also after the page
    /// loaded again; the surface has then lost its settings and text.
    @ObservationIgnored var onReady: (() -> Void)?
    /// `changed` with the new version, for the text loaded last.
    @ObservationIgnored var onChanged: ((Int) -> Void)?
    /// `text` with version and whole text, for the text loaded last.
    @ObservationIgnored var onText: ((EditorText) -> Void)?
    /// `cursorNames`: the cursor came to a name with these entries (keys
    /// `<kind>:<id>`), certain or a suggestion, with the place of a
    /// suggestion or confirmed place, whether it is confirmed, and the date
    /// of its scene (text, `nil` without a readable one).
    @ObservationIgnored var onCursorNames: (([String], Bool, String?, Bool, String?) -> Void)?
    /// `cursorNew`: the cursor came to a new name, the almanac does not know it.
    @ObservationIgnored var onCursorNew: ((String, NewNameKind) -> Void)?
    /// `nameAtCursor`: the answer to `askName(request:)`, the name to add or `nil`.
    @ObservationIgnored var onNameAtCursor: ((Int, String?) -> Void)?
    /// `load` calls not yet finished: what arrives meanwhile belongs to the
    /// text before (`editor/README.md`, Ablauf 2) and is dropped.
    @ObservationIgnored private var pendingLoads = 0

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

    /// Switches the read-only state alone, other settings stay.
    func setReadOnly(_ readOnly: Bool) {
        send(["type": "settings", "schreibgeschuetzt": readOnly])
    }

    /// Switches focus and typewriter mode alone, other settings stay.
    func setWritingMode(_ mode: WritingMode) {
        send(["type": "settings", "schreibmodus": mode.surfaceSettings])
    }

    /// Shows `text` with an empty history, the cursor at `cursor` (UTF-16
    /// units); a cursor after the start rolls its line to the top.
    func load(text: String, cursor: UInt64 = 0) {
        guard status == .ready else { return }
        pendingLoads += 1
        send(["type": "load", "text": text, "cursor": cursor]) { [weak self] in
            guard let self else { return }
            self.pendingLoads = max(0, self.pendingLoads - 1)
        }
    }

    /// Asks for the whole text; it comes as `onText` before `done` runs
    /// (the surface answers before its `receive` returns).
    func requestText(done: @escaping @MainActor () -> Void) {
        send(["type": "getText"], done: done)
    }

    /// Replaces the text as one undoable step if the editor is still at
    /// `version`; the answer comes as `onText`.
    func replace(text: String, version: Int) {
        send(["type": "replace", "text": text, "version": version])
    }

    /// Puts the cursor at `cursor` and rolls its line to the top; the text stays.
    func select(cursor: UInt64) {
        send(["type": "select", "cursor": cursor])
    }

    /// Marks the lines with findings, hidden ones only remembered. Without
    /// `keepingPlaces` the list replaces the findings before, each at its
    /// line; with it the surface keeps the places it knows and only takes
    /// over which of them are hidden. The text stays.
    func setFindings(_ lines: [FindingLine], keepingPlaces: Bool) {
        send([
            "type": "findings",
            "funde": lines.map { ["zeile": $0.line, "text": $0.text, "verborgen": $0.hidden] as [String: Any] },
            "behalten": keepingPlaces,
        ])
    }

    /// Puts the cursor in `line` (1-based) and rolls it to the top; a line
    /// marked as a finding counts where its mark stands now.
    func selectLine(_ line: UInt64) {
        send(["type": "selectLine", "zeile": line])
    }

    /// Marks the names found in the text of `version`; the surface moves
    /// them over what was typed since and drops those of a version it no
    /// longer knows. The text stays.
    func setNames(version: Int, names: ScannedNames) {
        send([
            "type": "names",
            "version": version,
            "marken": names.marks.map {
                var mark: [String: Any] = ["von": $0.from, "bis": $0.to, "eintraege": $0.keys, "sicher": $0.certain]
                if let place = $0.place { mark["stelle"] = place }
                if $0.confirmed { mark["bestaetigt"] = true }
                if let date = $0.date { mark["datum"] = date }
                return mark
            },
            "karten": names.cards.map { card in
                var value: [String: Any] = [
                    "schluessel": card.key, "name": card.name, "art": card.kind,
                    "zeilen": card.fields.map { ["label": $0.label, "wert": $0.value] },
                ]
                if card.draft { value["entwurf"] = true }
                if let summary = card.summary { value["text"] = summary }
                let stands: [[String: Any]] = card.stands.compactMap { stand in
                    guard let index = names.dates.firstIndex(of: stand.date) else { return nil }
                    var entry: [String: Any] = [
                        "datum": index,
                        "werte": stand.states.map { state in
                            var row: [String: Any] = ["aussage": state.statement, "wert": state.value]
                            if !state.certain { row["unsicher"] = true }
                            return row
                        },
                    ]
                    if let age = stand.age { entry["alter"] = age }
                    return entry
                }
                if !stands.isEmpty { value["staende"] = stands }
                return value
            },
            "daten": names.dates,
            "neue": names.unknown.map {
                ["von": $0.from, "bis": $0.to, "name": $0.name, "art": $0.kind.rawValue] as [String: Any]
            },
        ])
    }

    /// Asks for the name at the cursor: the selection, or the new name the
    /// cursor stands in. The answer comes as `onNameAtCursor` with `request`.
    func askName(request: Int) {
        send(["type": "askName", "anfrage": request])
    }

    /// `done` runs once the surface handled the message (also if it failed).
    private func send(_ message: [String: Any], done: (@MainActor () -> Void)? = nil) {
        guard status == .ready, let view else {
            done?()
            return
        }
        // As JSON string: Booleans keep their type, the surface parses it.
        guard let data = try? JSONSerialization.data(withJSONObject: message),
            let json = String(data: data, encoding: .utf8)
        else {
            done?()
            return
        }
        view.callAsyncJavaScript(
            "window.amiscaraEditor.receive(m)", arguments: ["m": json], in: nil, in: .page
        ) { [log] result in
            if case .failure(let error) = result {
                log.error("Nachricht an die Editor-Fläche gescheitert: \(error.localizedDescription, privacy: .public)")
            }
            done?()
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
            pendingLoads = 0
            onReady?()
        case "error":
            let text = message["message"] as? String ?? ""
            log.error("Editor-Fläche meldet: \(text, privacy: .public)")
        case "changed":
            guard pendingLoads == 0, let version = (message["version"] as? NSNumber)?.intValue else { return }
            onChanged?(version)
        case "text":
            guard pendingLoads == 0, let version = (message["version"] as? NSNumber)?.intValue,
                let text = message["text"] as? String
            else { return }
            onText?(EditorText(version: version, text: text))
        case "cursorNames":
            guard pendingLoads == 0, let keys = message["eintraege"] as? [String],
                let certain = message["sicher"] as? Bool
            else { return }
            onCursorNames?(
                keys, certain, message["stelle"] as? String, message["bestaetigt"] as? Bool ?? false,
                message["datum"] as? String)
        case "cursorNew":
            guard pendingLoads == 0, let name = message["name"] as? String,
                let kind = (message["art"] as? String).flatMap(NewNameKind.init(rawValue:))
            else { return }
            onCursorNew?(name, kind)
        case "nameAtCursor":
            guard let request = (message["anfrage"] as? NSNumber)?.intValue else { return }
            onNameAtCursor?(request, message["name"] as? String)
        default:
            break
        }
    }

    fileprivate func failed(_ error: any Error) {
        // A stopped navigation away from the surface leaves the page as it is.
        guard status != .ready else { return }
        status = .failed(error.localizedDescription)
    }

    /// The surface did not load: loads its page again.
    func reloadSurface() {
        guard case .failed = status, let view else { return }
        status = .loading
        pendingLoads = 0
        view.load(URLRequest(url: EditorSchemeHandler.indexURL))
    }

    fileprivate func processTerminated() {
        status = .loading
        pendingLoads = 0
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

    /// Takes the space offered; the height of the page inside does not count.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: WKWebView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions(by: CGSize(width: 400, height: 300))
    }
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
