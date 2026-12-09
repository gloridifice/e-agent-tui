#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    e_server::cli::main()
}
