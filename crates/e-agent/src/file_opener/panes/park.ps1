$ErrorActionPreference = 'Stop'
$dir = [IO.Path]::GetDirectoryName($env:EAGENT_FILE_OPENER_SPEC)
$ready = Join-Path $dir 'ready'
$go = Join-Path $dir 'handoff'
$retire = Join-Path $dir 'retire'
function Leave-Reserve {
    Remove-Item -LiteralPath $dir -Recurse -Force
    Remove-Item Env:EAGENT_FILE_OPENER_SPEC,Env:EAGENT_FILE_OPENER_SESSION,Env:EAGENT_FILE_OPENER_BINARY,Env:EAGENT_FILE_OPENER_OWNER_PID
}
try {
    $owner = Get-Process -Id $env:EAGENT_FILE_OPENER_OWNER_PID -ErrorAction SilentlyContinue
    [Console]::WriteLine('e editor reserve. Press a key to take over this shell.')
    [IO.File]::WriteAllText($ready, [string]$PID)
    while ($true) {
        if ([Console]::KeyAvailable) {
            $null = [Console]::ReadKey($true)
            Leave-Reserve
            return
        }
        if (([IO.File]::Exists($retire) -or $null -eq $owner -or $owner.HasExited) -and -not [IO.File]::Exists($go)) {
            $pane = & $env:HERDR_BIN_PATH pane get $env:HERDR_PANE_ID | ConvertFrom-Json
            $tab = & $env:HERDR_BIN_PATH tab get $env:HERDR_TAB_ID | ConvertFrom-Json
            if ($pane.result.pane.tab_id -ceq $env:HERDR_TAB_ID -and $tab.result.tab.label -ceq 'e editor reserve' -and $tab.result.tab.pane_count -eq 1 -and -not [Console]::KeyAvailable) {
                Leave-Reserve
                exit 0
            }
            Leave-Reserve
            return
        }
        if ([IO.File]::Exists($go)) {
            $env:HERDR_TAB_ID = [IO.File]::ReadAllText($go)
            if ([Console]::KeyAvailable) { continue }
            Remove-Item Env:EAGENT_FILE_OPENER_OWNER_PID
            & $env:EAGENT_FILE_OPENER_BINARY --internal-file-opener-pane
            exit $LASTEXITCODE
        }
        [Threading.Thread]::Sleep(30)
    }
} finally {
    if ($null -ne $owner) { $owner.Dispose() }
    if ([IO.Directory]::Exists($dir)) { Remove-Item -LiteralPath $dir -Recurse -Force }
}
