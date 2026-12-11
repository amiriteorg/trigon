//! `trigon-cli`: Trigon's command line (`trigon::cli`).

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    trigon::cli::main(&args)
}
