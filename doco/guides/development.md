# Development

> Status: Current
> Authority: Repository development workflow. User-facing installation and update instructions remain in the root [README](../../README.md).

Windows and PowerShell are the primary development environment. Run commands from the repository root unless a command changes directory explicitly.

## Prerequisites

The DSH frontend requires Git, Rust/Cargo, Node.js/npm, pnpm, and DSH:

```powershell
npm install --global pnpm
npm install --global @deepseek-ai/dsh
```

The Pi frontend requires the official Pi runtime on `PATH`:

```powershell
npm install --global @earendil-works/pi-coding-agent
```

The Pi runtime must expose `queue_update`, `clear_queue`, and prompt admission acknowledgments (the 0.85.0 RPC contract). ASAP cancellation uses Pi's whole backend queue clear; see [prompt queues](../specs/interaction-and-sessions.md#prompt-queues) for the interaction semantics.

## Install with Cargo

`cargo install e-agent --locked` installs both `e` and `e-server` from crates.io. To install or upgrade both from a checkout, run `cargo dev` from the repository root. It is an alias for `cargo install --path crates/e-agent --locked`.

Before upgrading, close `e` and stop any running `e-server`. If `cargo install --list` shows `e-server` as a separately installed package, run `cargo uninstall e-server` first to avoid a binary name conflict.

See [DSH integration](dsh-integration.md) before changing or deploying the bridge.

## Build and run

The workspace default is `e-agent`. `cargo run` launches `e`; building the package produces both product binaries (`e` and `e-server`, with `.exe` on Windows).

```powershell
cargo run                 # Pi by default
cargo run -- --agent dsh
cargo build --release -p e-agent --bins
cargo build --release --features tracy
cargo build --release --no-default-features # omit GPU highlighting; keep grammar-based highlighting
```

`e --agent codex` and `e --agent antigravity` select the backend for a detached conversation. The first eligible send starts the installed Codex app-server or `agy acp` with native authentication and the [interactive full-access default](../specs/runtime-and-adapters.md#interactive-launch-permissions). Use these sessions only in an environment where the agent may run commands without confirmation. Use `--cwd <dir>` and, if discovery fails, `--executable <absolute path>`. The UI supports ordinary text input, a `/model` picker for agents, providers, and models, a separate `/effort` picker for the current model's supported levels, and scrollable review of supported native approvals. See the [agent switching contract](../specs/interaction-and-sessions.md#commands-and-model-selection) for allowed attached switches.

Use `e history list` to find application history IDs, `e history read <id>` to read captured records, `e history index <id>` to publish a bounded local index with readable records, and `e history pending <id>` to inspect unresolved delivery metadata. `e history guidance <id>` prints optional reference instructions for manual use with an agent that already has access to the index and its parts. Supply the same `--state-dir <absolute path>` prefix used when starting the application, if any. These commands do not read a native session, change permissions, or submit model work.

In the TUI, use `/resume` to search recent e conversations in the focused pane's workspace and its Git worktrees, and reopen one in that pane. From the shell, use `e resume` to list recent conversations and `e resume <e-id>` (also `--resume` or `-r`) to reopen one in its saved workspace. This restores only application data; a native session ID or file is not accepted. New and reopened panes do not start a backend until an eligible send. Use `e --help` for launch options and application maintenance commands.

## Pi workflows

### Authentication

Use `/login [provider]` for native API-key, OAuth, browser, device-code, and multi-step setup, and `/logout` to remove a stored credential. Authentication uses Pi's public SDK and native credential store, not frontend configuration.

Provider discovery uses Pi's SDK service catalog, including providers registered by Pi AI, `models.json`, and user extension factories. Providers registered only later inside the live conversation process, or by Pi built-in extension factories unavailable through the public SDK, are not listed. See [authentication pages](../specs/interaction-and-sessions.md#authentication-pages) for admission, cancellation, and secret handling.

### Fork, clone, and resume

Use `/fork` to branch before a selected earlier user message and restore its text to the composer, or `/clone` to duplicate the current branch with an empty composer. Both accept an optional message sent only after the replacement session is ready. These operations affect native conversation history, not workspace files or Git branches. Reopening a local e conversation does not fork or clone its native history; see [session lifecycle](../specs/interaction-and-sessions.md#session-lifecycle).

### Herdr status

Inside a Herdr pane, `e` in Pi mode reports idle, working, and waiting-for-input states under the existing `pie` status source without a Pi plugin. Herdr decides whether a completed result is idle or unseen/done. Reporting is best-effort and does not restore sessions after a Herdr server restart. Resume explicitly with the CLI options above; `e` prints a recovery command on exit for the saved session. See [Herdr status reporting](../specs/runtime-and-adapters.md#herdr-status-reporting).

## Dependencies

Cargo uses the official crates.io registry. Add dependencies to the owning package manifest:

- Native backends and session service: `crates/e-server/Cargo.toml`
- Application composition, effects, and executable targets: `crates/e-agent/Cargo.toml`
- Headless contracts and worker infrastructure: `crates/e-runtime/Cargo.toml`
- Frontend state or rendering: `crates/e-tui/Cargo.toml`

Commit the root workspace `Cargo.lock`. The legacy vendoring script (`tools/vendor-crates.mjs`) is retired; do not depend on it.

## Release

The Rust packages inherit one workspace version and are released together with [`cargo-release`](https://github.com/crate-ci/cargo-release). Install the release tool once:

```powershell
cargo install cargo-release --locked
```

Before publishing, start from a clean `master` checkout and run the package verifier described in [testing](testing.md). To publish the version already declared in the workspace:

```powershell
cargo release --workspace             # dry run
cargo release --workspace --execute   # publish, commit, tag, and push
```

For later releases, select the increment explicitly; all package versions, the internal version requirements, and `Cargo.lock` are updated together:

```powershell
cargo release patch --workspace
cargo release patch --workspace --execute
```

Cargo-release publishes `e-runtime` first, then `e-tui` and `e-server`, then `e-agent`, using one shared `v<version>` tag. The pre-release hook clears cached local-registry sources for each selected package's current version and cleans that package's build artifacts when such sources exist. This prevents repeated dry runs from reusing an older same-version archive; downloaded crates.io sources are left intact, and normal publish verification stays enabled.

Never use `--allow-dirty` or `--no-verify` for an executed release. Uncommitted changes also make the dry run fail, even if all package builds pass. A crates.io version cannot be overwritten; yank a bad version and publish a new synchronized patch instead.

### GitHub binary releases

Pushing a stable `vX.Y.Z` tag triggers [the release workflow](../../.github/workflows/release.yml). The tag must match every Rust workspace package version; prerelease tags are not accepted. The workflow checks generated bridge assets and protocol artifacts, runs bridge tests, then builds `e` and `e-server` for Windows x64 (MSVC) and Linux x64 (GNU, built on Ubuntu 22.04).

Each platform archive contains both executables, the `e` README, the project license files, and the license notices for the embedded KaTeX fonts and gpu-lexer model. After all builds succeed, the workflow uses git-cliff to generate release notes for the checked-out tag, uploads the archives and `SHA256SUMS` to a draft GitHub Release, and publishes it with those notes. It uses the repository's `GITHUB_TOKEN` with release-job-only write permission; no additional publishing secret is needed. If publication fails after draft creation, inspect the draft and either finish publishing it or delete it before rerunning the publish job.

The existing cargo-release flow pushes the shared tag and therefore triggers binary publication automatically. To publish binaries without publishing to crates.io, commit synchronized package versions and `Cargo.lock`, then push the corresponding tag manually:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

Use the actual workspace version and a new tag; do not move an existing release tag. The GitHub workflow does not publish crates to crates.io. Downloaded executables still require the appropriate native runtime and setup described above.

### Development changelog

Push and pull-request CI runs generate a complete changelog, including an `Unreleased` section when there are changes after the latest release tag. Download `CHANGELOG.md` from the run's `development-changelog` artifact; CI does not commit generated logs back to the repository.

Both workflows use the shared [`cliff.toml`](../../cliff.toml) and a pinned git-cliff version. Changes are grouped by Conventional Commit type, with scopes, commit links, and breaking-change markers. Non-conventional messages are retained under `Other`; ordinary merge commits and release-version commits are omitted. Generation uses local Git history and release tags reachable from the checked-out commit, without remote API enrichment or external command execution.

For local previews, install the git-cliff version pinned in the workflows and run from a checkout with complete history and tags:

```powershell
git cliff --config cliff.toml --offline --no-exec --use-branch-tags
git cliff --config cliff.toml --offline --no-exec --use-branch-tags --unreleased
```

To preview a release's notes, check out that release tag and run:

```powershell
git cliff --config cliff.toml --offline --no-exec --use-branch-tags --current --strip header
```

## Bridge development

Bridge source changes are not visible to a running DSH service until the deployed package is replaced and DSH is restarted. Before a packaged build, run `node tools/sync-release-assets.mjs` so the DSH module in `e-server` embeds the current generated mirror. Follow [DSH integration](dsh-integration.md) for packaged and development deployment flows, and [testing](testing.md) for bridge and compatibility checks.

## Integration diagnostics

```powershell
node tools/probe-online.mjs       # check whether the bridge is online
node tools/hello-test.mjs         # send hello and print startup frames
cargo run --example smoke_snapshot -- tools/cache/snapshot-sample.json
```

Startup probes, snapshot capture, frame workloads, syntax workloads, Tracy, and timing environment variables are maintained in the [performance measurement methodology](performance.md). Keep this guide focused on procedures; preserve only decision-relevant current measurement evidence in the owning Doco document, not in a separate history tree.
