//! `tubao-but-mcp`: what an MCP client runs. Passes lines between its stdio and the open app.

fn main() -> std::io::Result<()> {
    let socket = tubao_but_mcp::socket_path(&tubao_but_mcp::data_dir());
    tubao_but_mcp::relay(std::io::stdin().lock(), std::io::stdout().lock(), &socket)
}
