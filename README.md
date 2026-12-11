<div align="center">

<img src="readme/logo.png" alt="e logo" width="128">

# e

</div>

<div align="center">

English | [简体中文](readme/README.zh-CN.md) | [日本語](readme/README.ja-JP.md) | [Français](readme/README.fr-FR.md)

</div>

`e` is a terminal UI for Pi, Codex, Antigravity, and [DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness). It runs each agent through its native CLI.

> Early-stage software. Windows and PowerShell are the primary supported environment; prebuilt binaries are also available for Linux x64.

https://github.com/user-attachments/assets/45a75c55-7e3b-4af3-b1e2-1c6306b80358

## Quick Start

### Install

Install both `e` and its companion `e-server` from [crates.io](https://crates.io/crates/e-agent):

```bash
cargo install e-agent --locked
```

For prebuilt binaries, download the Windows x64 ZIP or Linux x64 tarball from [GitHub Releases](https://github.com/gloridifice/e-agent-tui/releases), verify it against `SHA256SUMS`, and extract both executables to the same directory on `PATH`.

Install the runtime you want to use and sign in through its native CLI:

- **Pi (default):** `npm install --global @earendil-works/pi-coding-agent`, then run `e` in your project directory.
- **Codex or Antigravity:** Put `codex` or `agy` on `PATH`, then run `e --agent codex` or `e --agent antigravity`.
- **DSH:** Install [Git](https://git-scm.com/) and run `npm install --global pnpm @deepseek-ai/dsh`. Run `e dsh setup` before `e --agent dsh`. The current bridge supports one prompt attempt per session; see the [DSH guide](doco/guides/dsh-integration.md).

Run `e --help` for launch options or use `/help` in the app for keyboard controls.

### Update

Close `e` and stop any running `e-server` before updating. Rerun `cargo install e-agent --locked` or replace both executables from the same release. If Cargo lists `e-server` as a separately installed package, uninstall that package first. DSH users should rerun `e dsh setup` and restart DSH after updating `e` or DSH.

## Features

- Streaming Markdown with syntax-highlighted code, tables, Mermaid diagrams, and diff previews.
- Resizable Preview pane and Reading mode for inspecting messages and tool output.
- Multiline editing, input history, command and path completion, and queued prompts.
- Agent, model, and reasoning-effort selection, plus reusable prompt macros with Pi.
- Saved conversations and side-by-side panes for forking or cloning history.
- Background delegation from Pi and Codex, with task history and results.
- Local shell commands that run noninteractively with your permissions and stay out of model context and agent history.
- Custom themes, configurable key bindings, and English or Simplified Chinese interface text.

## Config

Use `/settings` for common preferences or `/econfig` to locate the shared frontend configuration:

- Windows: `%APPDATA%\e`
- Linux: `$XDG_CONFIG_HOME/e` (default `~/.config/e`)
- macOS: `~/.config/e`

`config.toml` stores settings; set `language = "zh-CN"` for Simplified Chinese. English is the default and fallback. Each agent manages its own credentials and native session files.

Customize `key_mapping.toml` with the [key mapping guide](doco/guides/key-mapping.md) and [default bindings](crates/e-tui/assets/default_key_mapping.toml). Add theme TOML files under `themes/`, using the [bundled themes](crates/e-tui/assets/themes/) as examples. `/reload` refreshes local settings and themes.

## Build from Source

Requires Git and Rust/Cargo. The runtime prerequisites above still apply.

```bash
git clone https://github.com/gloridifice/e-agent-tui.git e
cd e
cargo build --release --locked -p e-agent --bins
```

Both binaries are in `target/release/` (`.exe` on Windows). For checkout installs, bridge changes, and profiling builds, see the [development guide](doco/guides/development.md).

## License

Licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

## Development

Issues are welcome. Pull requests are not being accepted yet while the project is a prototype.

- [Documentation index](doco/README.md)
- [Development guide](doco/guides/development.md)
- [Architecture](doco/architecture.md)
- [Testing and validation](doco/guides/testing.md)
- [Troubleshooting](doco/guides/troubleshooting.md)
