#[cfg(windows)]
#[path = "dsh_acp/windows.rs"]
mod windows;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    return windows::main();
    #[cfg(not(windows))]
    std::process::ExitCode::SUCCESS
}
