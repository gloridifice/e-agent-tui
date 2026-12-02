//! Application-owned durable storage and artifacts. Native session authority remains in the adapters.

pub mod artifacts;
pub mod history;
pub mod storage;

#[path = "dsh/config.rs"]
pub mod dsh_config;
#[cfg(windows)]
#[path = "dsh/win_input.rs"]
pub mod windows_input;
