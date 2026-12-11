//! `trigon-mcp`: Trigon's design tools for agents, an MCP server on stdio (`trigon-cli mcp`).

fn main() -> std::process::ExitCode {
    let mut args = vec!["mcp".to_owned()];
    args.extend(std::env::args().skip(1));
    trigon::cli::main(&args)
}
