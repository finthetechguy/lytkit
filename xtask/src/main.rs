//! Developer tasks, run with `cargo xtask <task>`.

use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        None | Some("help") => {
            println!("usage: cargo xtask <task>");
            ExitCode::SUCCESS
        }
        Some(task) => {
            eprintln!("unknown task `{task}`");
            ExitCode::FAILURE
        }
    }
}
