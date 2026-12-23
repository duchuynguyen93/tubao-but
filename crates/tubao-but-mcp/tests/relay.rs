use std::io::Cursor;
use std::process::{Command, Stdio};

/// With no app listening, a request is answered at once with a readable error and a
/// notification with nothing.
#[test]
fn no_app_gives_a_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n"
    );
    let mut out = Vec::new();
    tubao_but_mcp::relay(Cursor::new(input), &mut out, &tubao_but_mcp::socket_path(dir.path())).unwrap();
    let out = String::from_utf8(out).unwrap();
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.contains("\"id\":1") && out.contains("-32000") && out.contains("Cho AI điều khiển"), "{out}");
}

/// The binary itself does the same and exits when its input closes.
#[test]
fn binary_does_not_hang_without_the_app() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tubao-but-mcp"))
        .env(tubao_but_mcp::HOME_ENV, dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/list\"}\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout).unwrap().contains("\"id\":7"));
}

/// Without the variables that say where the data folder is, the binary says so to the client
/// instead of failing or guessing.
#[test]
fn binary_reports_a_missing_data_folder() {
    use std::io::Write as _;
    let mut command = Command::new(env!("CARGO_BIN_EXE_tubao-but-mcp"));
    for name in [tubao_but_mcp::HOME_ENV, "HOME", "LOCALAPPDATA", "XDG_DATA_HOME"] {
        command.env_remove(name);
    }
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let out = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.contains("\"id\":3") && out.contains("-32000") && out.contains("thiếu biến môi trường"), "{out}");
}
