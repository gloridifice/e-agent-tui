<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-04T08:58:57Z completed-at=2026-12-07T08:53:19Z archived-at=2026-12-07T08:53:20Z -->
# Rename the product executable to `e`

## Purpose
Use the project name as the shell command and executable filename.

## Scope and acceptance
- Cargo builds and installs the sole product binary as `e` (`e.exe` on Windows). Release archives stage that same binary; there is no `eagent` alias.
- CLI usage, recovery commands and current Doco guides use `e`. Verify the built binary with `--help` and `--version`.
- Keep the `e-agent` package name, CLI arguments, environment variables, native protocol identifiers and persisted data unchanged.
- README installation and launch instructions, existing test expectations, and smoke script paths use the new binary name.

## Result
Renamed the sole product binary to `e` without renaming the `e-agent` package or changing its persisted data. The release workflow, install instructions, recovery guidance and smoke drivers use the new name.

## Verification

Cargo metadata reports a single binary target, `e-agent` → `e`; the Windows executable's `--help` and `--version` both succeeded. No release was built or published in this review.
