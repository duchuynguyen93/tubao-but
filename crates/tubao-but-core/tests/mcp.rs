//! End to end without a window: the relay, the socket, the MCP server and the editor.

use std::io::{BufRead as _, BufReader, Write as _};

use serde_json::{Value, json};
use tubao_but_core::EditorCore;
use tubao_but_core::bridge::Bridge;
use tubao_but_mcp::platform::{UnixListener, UnixStream};

/// An MCP client talking to the relay on two threads, as a real one talks to `tubao-but-mcp`.
struct Client {
    to: UnixStream,
    from: BufReader<UnixStream>,
    id: u64,
}

impl Client {
    fn start(data: &std::path::Path) -> Self {
        let (to, relay_in) = UnixStream::pair().unwrap();
        let (relay_out, from) = UnixStream::pair().unwrap();
        let socket = tubao_but_core::socket_path(data);
        std::thread::spawn(move || tubao_but_mcp::relay(BufReader::new(relay_in), relay_out, &socket));
        Self { to, from: BufReader::new(from), id: 0 }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        writeln!(self.to, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn tool(&mut self, name: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    }
}

/// A window that was killed leaves its socket file; the next one takes over.
#[test]
fn a_socket_left_behind_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let socket = tubao_but_core::socket_path(dir.path());
    drop(UnixListener::bind(&socket).unwrap());
    assert!(std::fs::symlink_metadata(&socket).is_ok() && UnixStream::connect(&socket).is_err());

    let (tx, _rx) = async_channel::unbounded();
    let _bridge = Bridge::start(dir.path(), tx).unwrap();
    assert!(UnixStream::connect(&socket).is_ok());
}

#[test]
fn an_agent_edits_the_open_document_until_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_path_buf();
    let (tx, rx) = async_channel::unbounded();
    let bridge = Bridge::start(&data, tx.clone()).unwrap();

    // Windows has no modes: the folder inherits who may use it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&tubao_but_core::socket_path(&data)), 0o600);
    }
    assert!(Bridge::start(&data, tx).is_err(), "a second window can't take the socket");

    let mut client = Client::start(&data);
    let generation = bridge.generation();
    // The document's thread: serves calls until the channel closes, stops the AI when asked.
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let (stopped_tx, stopped_rx) = std::sync::mpsc::channel::<()>();
    let agent_dir = tubao_but_mcp::agent_dir(&data);
    let owner = std::thread::spawn(move || {
        let mut core = EditorCore::new(&agent_dir);
        core.ime_replace_text(None, "Xin chào thế giới");
        let mut bridge = Some(bridge);
        loop {
            if stop_rx.try_recv().is_ok() {
                bridge = None;
                stopped_tx.send(()).unwrap();
            }
            match rx.try_recv() {
                Ok(request) => request.serve(&mut core, bridge.as_ref().map(|_| generation)),
                Err(async_channel::TryRecvError::Empty) => std::thread::sleep(std::time::Duration::from_millis(2)),
                Err(async_channel::TryRecvError::Closed) => break,
            }
        }
        core.session().doc.plain_text(wordcraft_doc::StoryRef::Body)
    });

    let init =
        client.request("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}));
    assert_eq!(init["result"]["serverInfo"]["name"], "tubao-but", "{init}");
    assert!(!init.to_string().contains("WordCraft"), "{init}");
    let tools = client.request("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"type_text") && !names.contains(&"open_document") && !names.contains(&"screenshot"), "{names:?}");
    assert!(!tools.to_string().contains("WordCraft"), "{tools}");

    assert_eq!(client.tool("select_text", json!({"text": "thế giới"}))["isError"], false);
    assert_eq!(client.tool("type_text", json!({"text": "Việt Nam"}))["isError"], false);
    assert!(client.tool("get_text", json!({})).to_string().contains("Xin chào Việt Nam"));
    let picture = client.tool("render_page", json!({"page": 1}));
    assert_eq!(picture["content"][0]["type"], "image", "{picture}");

    stop_tx.send(()).unwrap();
    stopped_rx.recv().unwrap();
    let refused = client.request("tools/call", json!({"name": "type_text", "arguments": {"text": "không"}}));
    assert_eq!(refused["error"]["code"], -32000, "{refused}");
    assert!(std::fs::symlink_metadata(tubao_but_core::socket_path(&data)).is_err(), "the socket file is gone");

    assert_eq!(owner.join().unwrap().trim_end(), "Xin chào Việt Nam");
}
