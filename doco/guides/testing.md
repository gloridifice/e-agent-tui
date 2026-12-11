# Testing and validation

> Status: Current
> Authority: Repository validation policy and compatibility gates.

Choose checks according to the risk and scope of the change. Run existing checks where relevant. Add or update tests to protect behavior or architecture that can realistically regress, not merely to increase coverage.

## Rust

Prefer the narrowest relevant test command, for example:

```powershell
cargo test --lib <module>
cargo test <test_name>
```

Do not run the full `cargo test --lib` or `cargo test` suite unless the user requests it or the change genuinely requires workspace-wide validation. Small changes may require no tests.

For small and medium Rust tasks, do not run workspace formatting or Clippy merely as an end-of-task ritual. For large or cross-cutting Rust changes, run:

```powershell
cargo fmt --all
cargo clippy --all-targets
```

Before committing Rust changes, `cargo fmt --all --check` must pass.

Tests must not depend on external configuration or theme files. Do not add tests for theme styling.

## Bridge

Bridge tests use `node:test` and live under `bridge/test/`:

```powershell
cd bridge
npm test
```

The package script uses `--experimental-test-isolation=none` to avoid `EPERM` when tests spawn sandboxed processes while remaining compatible with Node.js 22. File-layer tests must use a temporary home directory and must never touch the real `%DSH_HOME%`.

## Release assets and package archives

The bridge embedded in the published `e-server` crate is a generated mirror of the authoritative `bridge/` package. After any production bridge change, regenerate it from the repository root:

```powershell
node tools/sync-release-assets.mjs
```

Bridge tests run the corresponding `--check` mode. Before a release, also verify the actual package archives rather than relying only on workspace builds:

```powershell
node tools/verify-crate-packages.mjs
```

The verifier checks generated files, packages every workspace member, and checks the extracted bridge mirror. It builds the packaged libraries and installs the packaged `e-agent` into a temporary location, using only packaged sources for internal dependencies. Both installed executables must run with `--help`.

## Protocol changes

The machine-readable authority is `bridge/protocol-contract.json`. After changing the protocol, run `node tools/sync-protocol-contract.mjs` to regenerate the [wire reference](../specs/wire-protocol.md), fixtures, and package metadata, then verify from the repository root:

```powershell
node tools/sync-protocol-contract.mjs --check
```

Protocol changes require contract-driven coverage on both the Rust and Node.js sides.

## DSH compatibility gate

After a DSH upgrade or a compatibility-sensitive bridge change, first deploy the bridge to the profile under test by following [DSH integration](dsh-integration.md), run `dsh plugin --profile <p> install`, and restart DSH. Then run the gate against that deployed copy:

```powershell
$env:EAGENT_DSH_SMOKE_PROFILE = 'e'
cd bridge
npm run verify-dsh-upgrade
```

Set `EAGENT_DSH_SMOKE_PROFILE` to another deployed profile, such as `web`, when appropriate. The gate verifies public exports, helper compatibility, `/new`, cold resume, and `/model` routing; it must not be replaced by testing only the source checkout.

### Experimental DSH ACP probe

The ACP probe is independent of the production WebSocket bridge and its deployed-copy gate. Install the candidate CLI into a temporary prefix and pass its launcher to the probe. For example, in PowerShell:

```powershell
$prefix = Join-Path ([System.IO.Path]::GetTempPath()) ('e-dsh-acp-' + [guid]::NewGuid())
npm install --prefix $prefix --ignore-scripts @deepseek-ai/dsh@0.2.2-rc.5
python tools/probe-dsh-acp.py (Join-Path $prefix 'node_modules/@deepseek-ai/dsh/lib/bin.js')
```

The probe creates a temporary DSH home and uses a loopback model fixture. It exercises consecutive prompts, output before the correlated response, overlap rejection, ordinary cancellation, completion and cancellation with native child work, and process loss without a terminal response. It does not validate access to a live model or app-managed MCP calls and does not enable an ACP route in `e`.

## Terminal compatibility gate

Binding defaults live in [`default_key_mapping.toml`](../../crates/e-tui/assets/default_key_mapping.toml), not in this checklist. Use the [key mapping guide](key-mapping.md) to configure and reload overrides. Automated routing success does not establish physical shortcut delivery by every terminal.

### Automated gate

Choose the relevant existing checks from this gate:

```powershell
cargo test -p e-tui --lib key_mapping
cargo test -p e-tui --lib model_marks
cargo test -p e-tui --lib quick_links
cargo test -p e-tui --lib runtime::input
cargo test -p e-tui --lib input
cargo test -p e-tui --lib runtime::controller
cargo test -p e-server --test architecture -- e_tui_has_no_native_wire
```

The gate checks platform-aware chords, removed defaults, disabled actions, protected pages and approvals, working queue order, atomic reload, Reading exit/Item return, and complete-source copy. Raw VT checks cover Windows BS/DEL/ETB handling, modified Enter, Kitty CSI-u, modifyOtherKeys, partial-Escape deadlines, bracketed paste, and Ctrl+V fallback delivery. These establish parser/router behavior, not physical terminal compatibility.

### Manual matrix

Before claiming compatibility for a terminal family, test Windows Terminal and ConHost, macOS terminal applications, and xterm/VTE/kitty-compatible Linux terminals independently. Record the terminal version, keyboard protocol, configured host shortcuts, and observed events using the application's [`input_probe`](../../crates/e-agent/examples/input_probe.rs) example.

1. Exercise help, Reading entry, model, effort, settings, the application resume picker, save-and-close, and Preview defaults. Verify that model and effort selection in a detached e conversation changes only the pending route and does not start a native session. On macOS verify whether Command combinations reach the application.
2. Verify plain/Shift/osmain Enter are distinguishable and perform their configured actions without sending on pasted line breaks.
3. Rebind a shortcut to F1, reload, and verify the old binding stops performing that action and all subsequent hints use F1.
4. Disable application paste; verify a delivered Ctrl+V key/fallback no longer reads the clipboard, while independent bracketed text paste remains text.
5. Enter Reading with a multiline/image draft. For ordinary conversation Blocks and Items, verify PageDown/PageUp repeats 15 ordinary cursor steps, including Item-to-Block transitions and document boundaries, rather than scrolling 15 viewport rows. Focus local terminal output separately and verify fast movement scrolls that output. Disable or remap fast actions and verify no global paging fallback. Copy complete source, return from Items with Backspace, and exit with Esc/q without changing the draft.
6. Open a text editor, question, or approval and verify page-opening shortcuts do not replace it; ordinary hjklq text and explicit approval responses retain their ownership.
7. Type `@` in a draft, navigate candidates, and complete nested directories and a file. Verify acceptance does not send, Esc dismisses without changing the draft, paths with spaces are quoted, and Enter sends only after completion closes.
8. In `/model`, use Shift+A to assign and remove a mark. Mark again, reopen, browse another provider, and press `a` to select and close. Verify default `h/j/k/l/q` are reserved, conflicting reloads suppress but retain saved marks, and the Bark suffix remains visible when names are truncated.
9. Reopen a saved conversation and scroll back into older transcript pages while split Preview remains visible. Check movement and remapped or disabled `full_screen` bindings. The old execution-trace ranking view is not available in the service frontend.
10. After an answer containing URLs and workspace paths settles, check Umber `~1`…`~z` tags. Press the link-copy binding then a tag, paste elsewhere, and verify the exact target without its suffix. Check Esc cancellation, preserved draft, input ownership, tag retirement on a new turn, and remapped or disabled `global.copy_link` without the old binding falling through.

Record physical runs against the tested revision. Automated success alone does not mark this matrix complete; older observations do not establish delivery for new defaults.
