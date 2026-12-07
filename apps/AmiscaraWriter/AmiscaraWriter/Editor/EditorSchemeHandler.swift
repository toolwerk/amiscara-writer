import Foundation
import WebKit

/// Serves the built editor surface from `Contents/Resources/Editor` at
/// `amiscara-editor://app/<path>`; an empty path is `index.html`. Files
/// outside that folder (also through symbolic links) and other addresses
/// fail as missing files.
final class EditorSchemeHandler: NSObject, WKURLSchemeHandler {
    static let scheme = "amiscara-editor"
    static let host = "app"
    static let indexURL = URL(string: "\(scheme)://\(host)/")!

    /// The folder of the surface in the app bundle.
    let root: URL

    init(root: URL) {
        self.root = root.standardizedFileURL.resolvingSymlinksInPath()
    }

    /// Only pages of the surface may load in the web view.
    static func allowsNavigation(_ url: URL) -> Bool {
        url.scheme == scheme && url.host == host
    }

    /// The file for `url`, `nil` if the address is not one of the surface
    /// or the path leaves the folder.
    func fileURL(for url: URL) -> URL? {
        guard Self.allowsNavigation(url) else { return nil }
        var path = url.path(percentEncoded: false)
        while path.hasPrefix("/") { path.removeFirst() }
        if path.isEmpty { path = "index.html" }
        // Resolved links too: a link in the folder must not point outside.
        let file = root.appending(path: path).standardizedFileURL.resolvingSymlinksInPath()
        guard file.path.hasPrefix(root.path + "/") else { return nil }
        return file
    }

    func webView(_ webView: WKWebView, start urlSchemeTask: any WKURLSchemeTask) {
        guard let url = urlSchemeTask.request.url,
            let file = fileURL(for: url),
            let data = try? Data(contentsOf: file)
        else {
            urlSchemeTask.didFailWithError(URLError(.fileDoesNotExist))
            return
        }
        let headers = [
            "Content-Type": Self.mimeType(of: file),
            "Content-Length": String(data.count),
        ]
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!
        urlSchemeTask.didReceive(response)
        urlSchemeTask.didReceive(data)
        urlSchemeTask.didFinish()
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: any WKURLSchemeTask) {}

    private static func mimeType(of file: URL) -> String {
        switch file.pathExtension.lowercased() {
        case "html": "text/html; charset=utf-8"
        case "js", "mjs": "text/javascript; charset=utf-8"
        case "css": "text/css; charset=utf-8"
        case "json": "application/json"
        case "svg": "image/svg+xml"
        case "png": "image/png"
        case "woff2": "font/woff2"
        case "woff": "font/woff"
        default: "application/octet-stream"
        }
    }
}
