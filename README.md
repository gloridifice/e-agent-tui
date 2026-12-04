<div align="center">

<img src="readme/logo.png" alt="e logo" width="128">

# e

</div>

<div align="center">

English | [简体中文](readme/README.zh-CN.md) | [日本語](readme/README.ja-JP.md) | [Français](readme/README.fr-FR.md)

</div>

`e` is a terminal UI for coding agents such as Pi and [DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness). It uses their native runtimes.

> Early-stage software. Windows and PowerShell are the primary supported environment; prebuilt binaries are also available for Linux x64.

https://github.com/user-attachments/assets/45a75c55-7e3b-4af3-b1e2-1c6306b80358

## Quick Start

### Install

Install the runtime you want to use:

- **Pi (default):** `npm install --global @earendil-works/pi-coding-agent`
- **DeepSeek Harness:** Install [Git](https://git-scm.com/), then run `npm install --global pnpm @deepseek-ai/dsh`.

Download the Windows x64 ZIP or Linux x64 tarball for `e` from [GitHub Releases](https://github.com/gloridifice/e/releases), verify it against `SHA256SUMS`, and extract `e.exe` or `e` into a directory on `PATH`. To install from a checkout with Rust and Cargo, run `cargo install --path crates/e-agent --locked` from the repository root.

Run `e` in your project directory to use Pi. For DSH, run `e dsh setup` first, then `e --agent dsh` in your project directory.

Run `e --help` for launch options or use `/help` in the app for keyboard controls. See [DSH setup and upgrades](doco/guides/dsh-integration.md) and [runtime requirements](doco/guides/development.md#prerequisites).

### Update

Replace the installed binary with the new release or rerun the Cargo install command from an updated checkout. After updating DSH or `e`, run `e dsh setup` again if you use DSH, then restart any running DSH service so it loads the new bridge.

## Features

- Streaming Markdown with syntax-highlighted code, tables, Mermaid diagrams, and diff previews.
- Resizable Preview pane and Reading mode for inspecting messages and tool output.
- Multiline editing, input history, command and path completion, and queued prompts.
- Model and reasoning-effort selection, reusable prompt macros, and a configurable compaction model.
- Pi-native authentication, MCP management, and session resume, fork, and clone workflows.
- Local shell commands kept out of model context and agent history; they are noninteractive and run with your permissions.
- Execution history with operation timings and token/cost timelines. Exported metadata may contain sensitive command arguments.
- Custom themes, configurable key bindings, and English or Simplified Chinese interface text.

## Config

Use `/settings` for common preferences or `/econfig` to locate the shared frontend configuration:

- Windows: `%APPDATA%\e`
- Linux: `$XDG_CONFIG_HOME/e` (default `~/.config/e`)
- macOS: `~/.config/e`

`config.toml` stores settings; set `language = "zh-CN"` for Simplified Chinese. English is the default and fallback. Agent credentials and session files remain managed by DSH or Pi.

Customize `key_mapping.toml` with the [key mapping guide](doco/guides/key-mapping.md) and [default bindings](crates/e-tui/assets/default_key_mapping.toml). Add theme TOML files under `themes/`, using the [bundled themes](crates/e-tui/assets/themes/) as examples. `/reload` refreshes configuration, themes, and backend resources.

## Build from Source

Requires Git and Rust/Cargo. The runtime prerequisites above still apply.

```bash
git clone https://github.com/gloridifice/e.git
cd e
cargo build --release --locked -p e-agent --bin e
```

The binary is `target/release/e` (`target/release/e.exe` on Windows). For checkout installs, bridge changes, and profiling builds, see the [development guide](doco/guides/development.md).

## License

Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

## Development

Issues are welcome. Pull requests are not being accepted yet while the project is a prototype.

- [Documentation index](doco/README.md)
- [Development guide](doco/guides/development.md)
- [Architecture](doco/architecture.md)
- [Testing and validation](doco/guides/testing.md)
- [Troubleshooting](doco/guides/troubleshooting.md)
