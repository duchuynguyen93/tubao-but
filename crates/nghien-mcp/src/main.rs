//! `nghien-mcp`: what an MCP client runs. Passes lines between its stdio and the open app.

fn main() -> std::io::Result<()> {
    let socket = nghien_mcp::socket_path(&nghien_mcp::data_dir());
    nghien_mcp::relay(std::io::stdin().lock(), std::io::stdout().lock(), &socket)
}
