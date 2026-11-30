//! The server over HTTP: a real MCP client, the check of `Origin`, `Host`
//! and the token, a taken port.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use writer_core::{McpFolder, McpRight, save_mcp_folders};
use writer_mcp::{
    AppFolders, Config, FileChanges, OpenDocuments, Running, StartError, clients, read_recent,
    start,
};

struct Server {
    _dir: tempfile::TempDir,
    notes: PathBuf,
    app: AppFolders,
    docs: OpenDocuments,
    running: Running,
    /// Token of the client „Claude Code“.
    token: String,
    /// ID of the client „Claude Code“.
    id: String,
}

fn server() -> Server {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = fs::canonicalize(dir.path()).expect("canonical");
    let notes = root.join("notizen");
    fs::create_dir_all(&notes).expect("dir");
    fs::write(notes.join("a.md"), "Von der Platte.\n").expect("write");
    let app = AppFolders {
        config: root.join("config"),
        data: root.join("data"),
        cache: root.join("cache"),
    };
    save_mcp_folders(
        &app.config,
        &[McpFolder {
            path: notes.to_string_lossy().into_owned(),
            right: McpRight::Suggest,
        }],
    )
    .expect("rights");
    let issued = clients::issue(&app.data, "Claude Code").expect("token");
    let docs = OpenDocuments::new();
    let running = start(
        Config {
            port: 0,
            app: app.clone(),
        },
        docs.clone(),
        Arc::new(Mutex::new(None)),
        FileChanges::new(),
    )
    .expect("start");
    Server {
        _dir: dir,
        notes,
        app,
        docs,
        running,
        token: issued.token,
        id: issued.client.id,
    }
}

/// Sends `request` as it is and returns the status line.
fn raw(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    stream.write_all(request.as_bytes()).expect("send");
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    String::from_utf8_lossy(&answer)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn initialize(host: &str, extra: &str) -> String {
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"roh","version":"1"}}}"#;
    format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\n{extra}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn bearer(token: &str) -> String {
    format!("Authorization: Bearer {token}\r\n")
}

/// Configuration of a transport that sends `token`.
fn with_token(server: &Server, token: &str) -> StreamableHttpClientTransportConfig {
    StreamableHttpClientTransportConfig::with_uri(server.running.url()).auth_header(token)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_lists_the_tools_and_reads_a_document() {
    let server = server();
    let a = server.notes.join("a.md");
    server.docs.opened(&a, "Aus dem Editor.\n");

    // The name the client gives itself does not count, the token names it.
    let client = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("test-client", "1.0"),
    )
    .serve(StreamableHttpClientTransport::from_config(with_token(
        &server,
        &server.token,
    )))
    .await
    .expect("connect");

    // The name the server gives itself.
    let info = client.peer_info().expect("server info");
    assert_eq!(
        info.server_info.as_ref().map(|s| s.name.as_str()),
        Some("amiscara-writer")
    );

    let mut names: Vec<String> = client
        .list_all_tools()
        .await
        .expect("tools")
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "create_file",
            "list_documents",
            "read_document",
            "rename_file",
            "search_workspace",
            "suggest_edit"
        ]
    );

    let mut args = serde_json::Map::new();
    args.insert("path".to_owned(), a.to_string_lossy().into_owned().into());
    let result = client
        .call_tool(CallToolRequestParams::new("read_document").with_arguments(args.clone()))
        .await
        .expect("call");
    assert_ne!(result.is_error, Some(true));
    let text = result.content[0].as_text().expect("text").text.clone();
    assert_eq!(text, "Aus dem Editor.\n");

    args.insert("old".to_owned(), "Editor".into());
    args.insert("new".to_owned(), "Kern".into());
    let result = client
        .call_tool(CallToolRequestParams::new("suggest_edit").with_arguments(args))
        .await
        .expect("call");
    assert_ne!(result.is_error, Some(true));
    assert_eq!(server.docs.summary(&a).agents, vec!["Claude Code"]);
    assert_eq!(fs::read_to_string(&a).expect("read"), "Von der Platte.\n");

    // A denied access is a tool error the agent sees.
    let mut args = serde_json::Map::new();
    args.insert(
        "path".to_owned(),
        server
            .app
            .config
            .join("settings.toml")
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    let result = client
        .call_tool(CallToolRequestParams::new("read_document").with_arguments(args))
        .await
        .expect("call");
    assert_eq!(result.is_error, Some(true));
    let text = result.content[0].as_text().expect("text").text.clone();
    assert!(text.contains("(app-folder)"), "{text}");

    let log = read_recent(&server.app.data, 10).expect("log");
    assert_eq!(log.len(), 3);
    assert!(log.iter().all(|e| e.client == "Claude Code"));
    let _ = client.cancel().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_valid_token_nothing_gets_in() {
    let server = server();
    let port = server.running.port();
    let host = format!("127.0.0.1:{port}");

    let none = raw(port, &initialize(&host, ""));
    assert!(none.contains(" 401"), "{none}");
    let wrong = raw(port, &initialize(&host, &bearer("amw_falsch")));
    assert!(wrong.contains(" 401"), "{wrong}");
    let basic = raw(port, &initialize(&host, "Authorization: Basic eDp5\r\n"));
    assert!(basic.contains(" 401"), "{basic}");
    let twice = raw(
        port,
        &initialize(
            &host,
            &format!("{}{}", bearer(&server.token), bearer(&server.token)),
        ),
    );
    assert!(twice.contains(" 401"), "{twice}");
    let ok = raw(port, &initialize(&host, &bearer(&server.token)));
    assert!(ok.contains(" 200"), "{ok}");
    let probe = raw(
        port,
        &format!(
            "GET /.well-known/oauth-protected-resource HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(probe.contains(" 404"), "{probe}");

    // A client without a token cannot connect.
    let refused = ClientConfig::default()
        .serve(StreamableHttpClientTransport::from_uri(
            server.running.url(),
        ))
        .await;
    assert!(refused.is_err());

    // A revoked token is refused from the next request on.
    let client = ClientConfig::default()
        .serve(StreamableHttpClientTransport::from_config(with_token(
            &server,
            &server.token,
        )))
        .await
        .expect("connect");
    assert!(clients::revoke(&server.app.data, &server.id).expect("revoke"));
    assert!(client.list_all_tools().await.is_err());
    let revoked = raw(port, &initialize(&host, &bearer(&server.token)));
    assert!(revoked.contains(" 401"), "{revoked}");

    let log = read_recent(&server.app.data, 50).expect("log");
    assert!(log.len() >= 5, "{log:?}");
    assert!(log.iter().all(|e| !e.allowed
        && e.client == "unbekannt"
        && e.tool == "connect"
        && e.path.is_none()
        && e.reason.as_deref() == Some("no-token")));
    let _ = client.cancel().await;
}

#[test]
fn an_unreadable_list_of_clients_refuses_all() {
    let server = server();
    let port = server.running.port();
    fs::write(server.app.data.join(clients::CLIENTS_FILE), "kaputt").expect("write");
    let answer = raw(
        port,
        &initialize(&format!("127.0.0.1:{port}"), &bearer(&server.token)),
    );
    assert!(answer.contains(" 401"), "{answer}");
    let log = read_recent(&server.app.data, 10).expect("log");
    assert_eq!(log[0].reason.as_deref(), Some("clients-invalid"));
}

#[test]
fn browsers_and_foreign_hosts_are_refused() {
    let server = server();
    let port = server.running.port();
    let auth = bearer(&server.token);
    let ok = raw(port, &initialize(&format!("127.0.0.1:{port}"), &auth));
    assert!(ok.contains(" 200"), "{ok}");
    let ok = raw(port, &initialize(&format!("localhost:{port}"), &auth));
    assert!(ok.contains(" 200"), "{ok}");

    let origin = raw(
        port,
        &initialize(
            &format!("127.0.0.1:{port}"),
            &format!("Origin: http://localhost:3000\r\n{auth}"),
        ),
    );
    assert!(origin.contains(" 403"), "{origin}");
    let rebinding = raw(port, &initialize("evil.example", &auth));
    assert!(rebinding.contains(" 403"), "{rebinding}");
    let other_port = raw(port, &initialize("127.0.0.1:1", &auth));
    assert!(other_port.contains(" 403"), "{other_port}");
}

#[test]
fn a_taken_port_is_an_error() {
    let server = server();
    let port = server.running.port();
    let err = start(
        Config {
            port,
            app: server.app.clone(),
        },
        OpenDocuments::new(),
        Arc::new(Mutex::new(None)),
        FileChanges::new(),
    )
    .expect_err("taken");
    assert!(
        matches!(err, StartError::Bind { port: p, .. } if p == port),
        "{err:?}"
    );
    assert!(err.to_string().contains(&format!("Port {port}")), "{err}");
}
