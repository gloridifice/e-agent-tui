# Troubleshooting

> Status: Current
> Authority: Operational diagnosis entry points. Architecture and exact behavior remain governed by the linked current documents, source, and tests.

## Bridge changes do not appear

A running DSH service does not reload a replaced bridge automatically. Use either the packaged `cargo install` + `eagent dsh setup` flow or the development mount flow, then restart DSH. See [DSH integration](dsh-integration.md).

If the route is still unavailable, inspect the selected profile and reinstall its plugin:

```powershell
dsh --profile e --dump-config | Select-String tui-bridge
dsh plugin --profile e install
```

Use the same profile name throughout the mount, install, inspection, and smoke-test commands.

## DSH mode refuses to start

On the first send from a detached DSH conversation, `eagent` validates `%DSH_HOME%\profiles\e\.dshe-setup.json` and the installed profile structure before service acquisition. Missing, stale, malformed, or damaged setup leaves the draft in place and produces guidance to run:

```powershell
eagent dsh setup
```

Restart DSH after repair. See [setup readiness](dsh-integration.md#setup-readiness) for the ownership model.

## Managed DSH service or lock is stuck

```powershell
eagent dsh clean
```

This force-stops only the project-managed DSH process recorded by the launcher and removes stale `%DSH_HOME%\e.lock` state. It does not stop a DSH service started outside the application.

## Startup is unexpectedly slow

Enable per-stage startup timing:

```powershell
$env:DSH_TUI_TIMING='1'
eagent --agent dsh
```

Use `node tools/probe-startup.mjs` to isolate bridge attach and snapshot production. For snapshot capture, frame timing, Tracy, and interpretation guidance, follow the [performance measurement methodology](performance.md). Use comparable current workloads rather than treating measurements from an older revision as current targets.
