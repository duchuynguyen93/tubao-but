//! Where the app keeps its socket, and the relay between an MCP client's stdio and that socket.
//! Deliberately tiny: the MCP server itself runs inside the app, on the open document.

pub mod platform;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::platform::UnixStream;

/// Working name of the app; change it here.
pub const APP_NAME: &str = "Bút";

/// Folder name under the system's data folder (plain ASCII: it ends up in a socket path).
pub const DATA_DIR_NAME: &str = "TuBao/But";

/// Environment variable that moves the app's data folder (tests).
pub const HOME_ENV: &str = "TUBAO_BUT_HOME";

/// Longest the relay waits for the app to answer; the app itself gives up sooner.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// The app's data folder, or why there is none.
pub fn data_dir() -> Result<PathBuf, String> {
    platform::data_dir_for(platform::OS, &|name| std::env::var_os(name))
}

/// The agent socket inside `data_dir`.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agent.sock")
}

/// The only folder an agent's commands may read and write.
pub fn agent_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agent-files")
}

/// The message for a client when nothing is listening.
pub fn unavailable_message() -> String {
    format!("{APP_NAME} chưa mở, hoặc công tắc \"Cho AI điều khiển\" đang tắt. Mở {APP_NAME}, bật công tắc rồi thử lại.")
}

/// The ids of the requests in one line, which each need a reply. A line that isn't JSON gets one
/// reply with a null id (the server's parse error).
fn request_ids(line: &str) -> Vec<Value> {
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return vec![Value::Null];
    };
    let one = |m: &Value| m.get("method").and(m.get("id")).cloned();
    match &msg {
        Value::Array(batch) => batch.iter().filter_map(one).collect(),
        m => one(m).into_iter().collect(),
    }
}

fn method_of(line: &str) -> Option<String> {
    serde_json::from_str::<Value>(line).ok()?.get("method")?.as_str().map(str::to_string)
}

struct Link {
    write: UnixStream,
    read: BufReader<UnixStream>,
}

impl Link {
    fn open(socket: &Path) -> std::io::Result<Self> {
        let write = UnixStream::connect(socket)?;
        write.set_read_timeout(Some(REPLY_TIMEOUT))?;
        write.set_write_timeout(Some(REPLY_TIMEOUT))?;
        let read = BufReader::new(write.try_clone()?);
        Ok(Self { write, read })
    }

    fn send(&mut self, line: &str) -> std::io::Result<()> {
        self.write.write_all(line.as_bytes())?;
        self.write.write_all(b"\n")
    }

    fn receive(&mut self) -> std::io::Result<String> {
        let mut reply = String::new();
        if self.read.read_line(&mut reply)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(reply.trim_end_matches('\n').to_string())
    }
}

/// Connect, and repeat the client's `initialize` handshake if it already happened on an earlier
/// connection (the app was restarted, or the switch was turned off and on).
fn connect(socket: &Path, handshake: &[String]) -> std::io::Result<Link> {
    let mut link = Link::open(socket)?;
    for line in handshake {
        link.send(line)?;
        if !request_ids(line).is_empty() {
            link.receive()?;
        }
    }
    Ok(link)
}

fn refuse_requests(output: &mut impl Write, ids: Vec<Value>, why: &str) -> std::io::Result<()> {
    for id in ids {
        let error = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": why}});
        writeln!(output, "{error}")?;
    }
    Ok(())
}

/// Answer every request with `why` until `input` ends: there is no socket to relay to.
pub fn refuse(input: impl BufRead, mut output: impl Write, why: &str) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if !line.trim().is_empty() {
            refuse_requests(&mut output, request_ids(&line), why)?;
            output.flush()?;
        }
    }
    Ok(())
}

/// Relay newline-delimited JSON-RPC between `input`/`output` and the app's socket until `input`
/// ends. Every request gets exactly one line back, from the app or from here; a request is never
/// sent twice (it may have run).
pub fn relay(input: impl BufRead, mut output: impl Write, socket: &Path) -> std::io::Result<()> {
    let mut link: Option<Link> = None;
    let mut handshake: Vec<String> = Vec::new();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let ids = request_ids(&line);
        let method = method_of(&line);
        let is_handshake = matches!(method.as_deref(), Some("initialize" | "notifications/initialized"));
        if link.is_none() {
            link = connect(socket, if is_handshake { &[] } else { &handshake }).ok();
        }
        let reply = match link.as_mut() {
            Some(l) => l.send(&line).and_then(|()| if ids.is_empty() { Ok(None) } else { l.receive().map(Some) }),
            None => Err(std::io::ErrorKind::NotConnected.into()),
        };
        match reply {
            Ok(reply) => {
                if is_handshake {
                    handshake.push(line);
                }
                if let Some(reply) = reply {
                    writeln!(output, "{reply}")?;
                }
            }
            Err(_) => {
                link = None;
                refuse_requests(&mut output, ids, &unavailable_message())?;
            }
        }
        output.flush()?;
    }
    Ok(())
}
