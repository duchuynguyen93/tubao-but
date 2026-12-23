//! `tubao-but-mcp`: what an MCP client runs. Passes lines between its stdio and the open app.

fn main() -> std::io::Result<()> {
    let (input, output) = (std::io::stdin().lock(), std::io::stdout().lock());
    match tubao_but_mcp::data_dir() {
        Ok(dir) => tubao_but_mcp::relay(input, output, &tubao_but_mcp::socket_path(&dir)),
        Err(why) => tubao_but_mcp::refuse(input, output, &why),
    }
}
