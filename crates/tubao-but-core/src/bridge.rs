//! The door for agents: a unix socket in the app's data folder, one MCP server per connection,
//! every call sent to the thread that owns the document. It exists only while the switch is on.

use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wordcraft_mcp::{Backend, Brand, Server};

use crate::APP_NAME;

/// How long a call may wait for the window.
const CALL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_LINE: usize = 1 << 20;
pub const STOPPED: &str = "Người dùng đã dừng AI.";

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// One call waiting for the thread that owns the document.
pub struct AgentRequest {
    /// Which opening of the bridge it came through.
    pub generation: u64,
    pub method: String,
    pub params: Value,
    deadline: Instant,
    reply: SyncSender<Result<Value, String>>,
}

impl AgentRequest {
    /// Run it on `core`, unless the bridge it came through is closed (`open` is the current
    /// bridge's generation) or the agent has stopped waiting.
    pub fn serve(self, core: &mut crate::EditorCore, open: Option<u64>) {
        let result = if open != Some(self.generation) {
            Err(STOPPED.to_string())
        } else if Instant::now() >= self.deadline {
            Err("hết giờ chờ".to_string())
        } else {
            core.agent_call(&self.method, self.params)
        };
        // The other end may have given up.
        self.reply.try_send(result).ok();
    }
}

struct Proxy {
    generation: u64,
    calls: async_channel::Sender<AgentRequest>,
    stopped: Arc<AtomicBool>,
    agent_dir: PathBuf,
}

impl Backend for Proxy {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err(STOPPED.into());
        }
        let (reply, answer) = sync_channel(1);
        let deadline = Instant::now() + CALL_TIMEOUT;
        let request = AgentRequest { generation: self.generation, method: method.to_string(), params, deadline, reply };
        self.calls.try_send(request).map_err(|_| format!("{APP_NAME} đã đóng"))?;
        answer.recv_timeout(CALL_TIMEOUT).map_err(|_| format!("{APP_NAME} không trả lời"))?
    }

    fn has_ui(&self) -> bool {
        false
    }

    fn describe(&self) -> String {
        format!("tài liệu đang mở trong cửa sổ {APP_NAME}")
    }

    fn agent_folders(&mut self) -> Result<Value, String> {
        Ok(json!({"read_folder": self.agent_dir, "write_folder": self.agent_dir}))
    }
}

fn brand() -> Brand {
    Brand {
        name: "tubao-but",
        title: APP_NAME,
        version: env!("CARGO_PKG_VERSION"),
        hidden_tools: &["screenshot", "click", "key", "ui_inspect", "new_document", "open_document", "parity"],
        instructions: format!(
            "{APP_NAME} là trình soạn văn bản; bạn đang sửa tài liệu người dùng đang mở, họ thấy thay đổi ngay. \
Mọi thao tác là một lệnh: tìm bằng list_commands, chạy bằng execute hoặc batch. Thường dùng: get_text, inspect_document, \
select_text {{text}} rồi type_text {{text}} để thay đoạn đó, execute format.bold, render_page để xem kết quả. \
Bạn có con trỏ và vùng chọn riêng, nằm yên giữa các lệnh: select_text và type_text không đụng vùng chọn của người dùng. \
Khi người dùng nói \"đoạn tao đang chọn\" (hoặc \"chỗ con trỏ của tao\"), chạy execute but.takeUserSelection trước: \
nó đưa con trỏ của bạn tới đó và trả về {{text, collapsed}}. Người dùng đang gõ dở một từ mà lệnh của bạn đụng tới đoạn đó \
thì lệnh bị từ chối, thử lại sau. Tệp chỉ được đọc và ghi trong thư mục của agent_folders; save_document cần path \
(tương đối là tính từ thư mục đó) và tạo bản sao."
        ),
    }
}

pub struct Bridge {
    socket: PathBuf,
    generation: u64,
    stopped: Arc<AtomicBool>,
    streams: Arc<Mutex<Vec<UnixStream>>>,
    accept: Option<std::thread::JoinHandle<()>>,
}

impl Bridge {
    /// Start listening in `data_dir`; calls arrive on `calls`.
    pub fn start(data_dir: &Path, calls: async_channel::Sender<AgentRequest>) -> Result<Self, String> {
        let io = |e: std::io::Error| format!("{}: {e}", data_dir.display());
        std::fs::create_dir_all(data_dir).map_err(io)?;
        std::fs::set_permissions(data_dir, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
        let socket = tubao_but_mcp::socket_path(data_dir);
        if UnixStream::connect(&socket).is_ok() {
            return Err(format!("Một cửa sổ {APP_NAME} khác đang cho AI điều khiển."));
        }
        if socket.exists() {
            std::fs::remove_file(&socket).map_err(io)?;
        }
        let listener = UnixListener::bind(&socket).map_err(io)?;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).map_err(io)?;

        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        let stopped = Arc::new(AtomicBool::new(false));
        let streams: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
        let agent_dir = tubao_but_mcp::agent_dir(data_dir);
        let accept = {
            let (stopped, streams) = (stopped.clone(), streams.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { break };
                    let Ok(keep) = stream.try_clone() else { continue };
                    if let Ok(mut all) = streams.lock() {
                        all.push(keep);
                    }
                    let proxy = Proxy { generation, calls: calls.clone(), stopped: stopped.clone(), agent_dir: agent_dir.clone() };
                    std::thread::spawn(move || serve(stream, proxy));
                }
            })
        };
        Ok(Self { socket, generation, stopped, streams, accept: Some(accept) })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
}

fn serve(stream: UnixStream, proxy: Proxy) {
    let stopped = proxy.stopped.clone();
    let Ok(mut out) = stream.try_clone() else { return };
    let mut input = BufReader::new(stream);
    let mut server = Server::branded(Box::new(proxy), brand());
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match input.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // An over-long or non-UTF-8 line ends the connection.
        if buf.len() > MAX_LINE || stopped.load(Ordering::SeqCst) {
            break;
        }
        let Ok(line) = std::str::from_utf8(&buf) else { break };
        if let Some(reply) = server.handle_line(line.trim_end_matches(['\n', '\r']))
            && writeln!(out, "{reply}").is_err()
        {
            break;
        }
    }
    out.shutdown(std::net::Shutdown::Both).ok();
}

/// "Stop AI" and the switch turned off are the same: no new connections, the open ones closed.
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Wake the accept loop. If the socket file was removed under us it can't be woken: leave
        // that thread be rather than hang the window.
        if UnixStream::connect(&self.socket).is_ok()
            && let Some(t) = self.accept.take()
        {
            t.join().ok();
        }
        if let Ok(mut all) = self.streams.lock() {
            for s in all.drain(..) {
                s.shutdown(std::net::Shutdown::Both).ok();
            }
        }
        std::fs::remove_file(&self.socket).ok();
    }
}
