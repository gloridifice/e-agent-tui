# Run a debug build of e in Pi mode in Windows Terminal and inject Ctrl+V.
# Uses a fresh application state directory; run in a disposable Windows profile
# because this changes the clipboard and frontend configuration is user-scoped.
param(
    [string]$Eagent = (Join-Path $PSScriptRoot '..\target\debug\e.exe'),
    [int]$HoldMs = 300
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativeKeys4 {
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
'@

function Assert-Foreground([IntPtr]$hwnd) {
    $deadline = (Get-Date).AddSeconds(8)
    while ((Get-Date) -lt $deadline) {
        if ([NativeKeys4]::GetForegroundWindow() -eq $hwnd) { return }
        [NativeKeys4]::keybd_event(0xA4, 0, 0, [UIntPtr]::Zero)
        [NativeKeys4]::keybd_event(0xA4, 0, 2, [UIntPtr]::Zero)
        [void][NativeKeys4]::SetForegroundWindow($hwnd)
        Start-Sleep -Milliseconds 200
    }
    throw "could not focus the application window"
}

$Eagent = (Resolve-Path -LiteralPath $Eagent).Path
$stateDir = Join-Path $env:TEMP "eagent-paste-$([guid]::NewGuid())"
$pngsBefore = @(Get-ChildItem "$env:TEMP\pi-clipboard-*.png" -ErrorAction SilentlyContinue | ForEach-Object FullName)
function Get-NewClipboardPngs {
    Get-ChildItem "$env:TEMP\pi-clipboard-*.png" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -notin $pngsBefore }
}

# image-only clipboard
$bitmap = New-Object System.Drawing.Bitmap 4,3
$bitmap.SetPixel(0,0,[System.Drawing.Color]::Red)
$bitmap.SetPixel(1,1,[System.Drawing.Color]::Lime)
$bitmap.SetPixel(2,2,[System.Drawing.Color]::Blue)
[System.Windows.Forms.Clipboard]::SetImage($bitmap)
"clipboard image set"

# The app can change the window title, so use a unique title and suppress OSC title changes.
$title = "EAGENT-PASTE-$([guid]::NewGuid())"
Start-Process wt.exe -ArgumentList '-w', '_new', '--title', $title, '--suppressApplicationTitle', ('"{0}"' -f $Eagent), '--state-dir', ('"{0}"' -f $stateDir), '--agent', 'pi'

$target = $null
try {
    $deadline = (Get-Date).AddSeconds(20)
    $hwnd = [IntPtr]::Zero
    while ((Get-Date) -lt $deadline) {
        $candidate = Get-Process WindowsTerminal -ErrorAction SilentlyContinue |
            Where-Object { $_.MainWindowTitle -eq $title } |
            Select-Object -First 1
        if ($candidate -and $candidate.MainWindowHandle -ne 0) {
            $target = $candidate
            $hwnd = $candidate.MainWindowHandle
            break
        }
        Start-Sleep -Milliseconds 250
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw "application window never appeared" }
    "application window: pid=$($target.Id) title='$($target.MainWindowTitle)'"
    # The composer stays detached; this probe never submits a draft.
    Start-Sleep -Seconds 2
    Assert-Foreground $hwnd

    # re-assert the image clipboard immediately before injecting; a human
    # copying text mid-test would otherwise invalidate the result silently
    $check = [System.Windows.Forms.Clipboard]::GetImage()
    if (-not $check) {
        throw "clipboard is no longer an image; aborting injection"
    }
    "clipboard verified image right before injection: $($check.Width)x$($check.Height)"

    # physical Ctrl+V, held
    [NativeKeys4]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
    [NativeKeys4]::keybd_event(0x56, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds $HoldMs
    [NativeKeys4]::keybd_event(0x56, 0, 2, [UIntPtr]::Zero)
    [NativeKeys4]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
    "injected physical Ctrl+V (held ${HoldMs}ms)"
    Start-Sleep -Milliseconds 1500
    $after = [System.Windows.Forms.Clipboard]::GetImage()
    if ($after) { "clipboard still image after injection: $($after.Width)x$($after.Height)" }
    else { "WARNING: clipboard changed during injection (no image)" }

    "--- screenshot after image paste ---"
    $shot1 = cutty --pid $target.Id -r "min(0.5x, 540s)"
    $shot1

    # clear the composer with a physical Ctrl+C (delivered as 0x03 by WT)
    [NativeKeys4]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
    [NativeKeys4]::keybd_event(0x43, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [NativeKeys4]::keybd_event(0x43, 0, 2, [UIntPtr]::Zero)
    [NativeKeys4]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 600

    # text clipboard: must paste exactly once via the normal bracketed path
    Set-Clipboard -Value "double check text"
    Assert-Foreground $hwnd
    [NativeKeys4]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
    [NativeKeys4]::keybd_event(0x56, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds $HoldMs
    [NativeKeys4]::keybd_event(0x56, 0, 2, [UIntPtr]::Zero)
    [NativeKeys4]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
    "injected physical Ctrl+V with TEXT clipboard"
    Start-Sleep -Milliseconds 1200

    $pasted = @(Get-NewClipboardPngs)
    "new clipboard PNGs after both pastes: $($pasted.Count) (expected one)"

    "--- screenshot after text paste ---"
    cutty --pid $target.Id -r "min(0.5x, 540s)"

    if ($pasted.Count -ne 1) { throw "expected one new clipboard PNG" }
    $pasted | ForEach-Object { "  $($_.Name) ($($_.Length) bytes)" }

    $target.Refresh()
    "window title after paste: '$($target.MainWindowTitle)'"
} finally {
    if ($target -and -not $target.HasExited) { [void]$target.CloseMainWindow() }
    "Probe state directory: $stateDir"
}
