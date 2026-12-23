#Requires -Version 5.1
# Passive x64 CI check. No foreground staging, input, saved pixels or fixture app.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    -not [Environment]::UserInteractive) {
    throw 'This check needs an interactive GitHub-hosted runner.'
}

Import-Module (Join-Path $PSScriptRoot 'NativeDesktop.psm1')
Import-Module (Join-Path $PSScriptRoot 'Lib.psm1')
Import-Module (Join-Path $PSScriptRoot 'CursorOverlaySupport.psm1')

function Read-CaptionInk {
    param([int]$X, [int]$Y)
    # NativeDesktop loads ScreenCapture on the first Get-NativeScreenPixel.
    # Read the middle of the first line in one CAPTUREBLT, so text and
    # background come from the same frame even while the caption is fading.
    $screen = [AgentDesktopE2E.ScreenCapture]::GetDC([IntPtr]::Zero)
    if ($screen -eq [IntPtr]::Zero) { throw 'Screen DC unavailable' }
    $memory = [IntPtr]::Zero
    $bitmap = [IntPtr]::Zero
    $old = [IntPtr]::Zero
    try {
        $memory = [AgentDesktopE2E.ScreenCapture]::CreateCompatibleDC($screen)
        $bitmap = [AgentDesktopE2E.ScreenCapture]::CreateCompatibleBitmap($screen, 80, 16)
        $old = [AgentDesktopE2E.ScreenCapture]::SelectObject($memory, $bitmap)
        if ($old -eq [IntPtr]::Zero -or
            -not [AgentDesktopE2E.ScreenCapture]::BitBlt($memory, 0, 0, 80, 16, $screen, $X, $Y, 0x40CC0020)) {
            throw 'Could not read the composited caption'
        }
        $black = 0
        $white = 0
        for ($row = 0; $row -lt 16; $row++) {
            for ($column = 0; $column -lt 80; $column++) {
                $pixel = [AgentDesktopE2E.ScreenCapture]::GetPixel($memory, $column, $row)
                if ($pixel -eq [uint32]::MaxValue) { throw 'Caption pixel unavailable' }
                if ($pixel -eq 0) { $black++ }
                if (($pixel -band 0xC0C0C0) -eq 0xC0C0C0) { $white++ }
            }
        }
        return [pscustomobject]@{ Black = $black; White = $white }
    } finally {
        if ($old -ne [IntPtr]::Zero) { [void][AgentDesktopE2E.ScreenCapture]::SelectObject($memory, $old) }
        if ($bitmap -ne [IntPtr]::Zero) { [void][AgentDesktopE2E.ScreenCapture]::DeleteObject($bitmap) }
        if ($memory -ne [IntPtr]::Zero) { [void][AgentDesktopE2E.ScreenCapture]::DeleteDC($memory) }
        [void][AgentDesktopE2E.ScreenCapture]::ReleaseDC([IntPtr]::Zero, $screen)
    }
}

function Assert-DesktopUnchanged {
    param($Pointer, [IntPtr]$Foreground)
    $current = Get-NativeCursorPosition
    if ($current.X -ne $Pointer.X -or $current.Y -ne $Pointer.Y -or
        (Get-NativeForegroundWindowHandle) -ne $Foreground) {
        throw 'System pointer or foreground window changed during the overlay check'
    }
}

function Test-HostedCursor {
    $tip = Get-CursorOverlayRestingPoint
    $monitors = [System.Windows.Forms.Screen]::AllScreens.Length
    if ($monitors -lt 1) { throw 'No monitor available for pixel verification' }
    Write-Host "Detected $monitors monitor(s). Sampling the primary work area."
    # render_label_tests.rs pins the Codex fill four pixels into the dart.
    $purple = ConvertTo-CursorOverlayColorref -Hex '#650CEB'
    $dart = @{ X = $tip.X + 4; Y = $tip.Y + 4 }
    # place_label starts the card 20 px right and 30 px below the tip.
    $line = @{ X = $tip.X + 46; Y = $tip.Y + 34 }
    $baseline = Get-NativeScreenPixel @dart
    if ($baseline -eq $purple -or $baseline -eq [uint32]::MaxValue) { throw 'Ambiguous cursor baseline' }
    $background = Read-CaptionInk @line
    $pointer = Get-NativeCursorPosition
    $foreground = Get-NativeForegroundWindowHandle
    $opened = Invoke-AgentDesktop -Arguments @('session', 'start', '--no-trace', '--cursor', '--intro', 'Spherical System') -RequireOk
    $sessionId = $opened['data']['session_id']
    if (-not $sessionId) { throw 'Missing session id' }
    try {
        if ($opened['data']['rendered'] -ne $true) { throw 'Session cursor did not render' }
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $ink = Read-CaptionInk @line
        if ($ink.Black -lt 640 -or $ink.White -lt 20 -or
            ($ink.Black -eq $background.Black -and $ink.White -eq $background.White)) {
            throw "Missing black caption or white text (black=$($ink.Black) white=$($ink.White))"
        }
        $checks = 0
        do {
            Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
            if ((Get-NativeScreenPixel @dart) -ne $purple) { throw 'Purple cursor disappeared' }
            $checks++
            Start-Sleep -Milliseconds 80
        } while ($clock.ElapsedMilliseconds -lt 3200)
        $idle = Read-CaptionInk @line
        if ($idle.Black -ne $background.Black -or $idle.White -ne $background.White) {
            throw 'The temporary caption did not clear'
        }
        if ((Get-NativeScreenPixel @dart) -ne $purple) { throw 'No cursor after caption expiry' }
        $children = @(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId)
        if ($checks -lt 2 -or $children.Count -ne 1) { throw 'Could not verify a single persistent session renderer' }
        $renderer = Get-Process -Id $children[0].ProcessId -ErrorAction Stop
        Write-Host "Purple fill persisted for $($clock.ElapsedMilliseconds) ms ($checks checks). Caption cleared (black=$($ink.Black) white=$($ink.White))."
    } finally {
        Invoke-AgentDesktop -Arguments @('session', 'end', $sessionId) -RequireOk | Out-Null
    }
    Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
    if ((Get-NativeScreenPixel @dart) -ne $baseline) { throw 'Session end did not restore the original pixel' }
    if (-not $renderer.WaitForExit(2500) -or @(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId).Count -ne 0) {
        throw 'The session renderer survived teardown'
    }
}

$suite = Enter-IsolatedEnvironment -Label 'hosted-cursor'
try {
    $env:AGENT_DESKTOP_POLICY_LOCK = 'headless'
    $source = (Get-TargetBinary).FilePath
    $staged = Copy-ImmutableArtifact -Source $source -Destination (Join-Path $suite.SuiteRoot 'bin\agent-desktop.exe')
    Set-TargetBinary -FilePath $staged.Path
    Enter-DesktopLease | Out-Null
    try {
        Enter-Stage -Lock DesktopLease -Body { Test-HostedCursor }
        if (-not (Test-ImmutableArtifactHash -Path $staged.Path -ExpectedSha256 $staged.Sha256)) {
            throw 'Release binary changed during the test'
        }
        Write-Host "Desktop restored and renderer exited. SHA256 $($staged.Sha256)"
    } finally {
        Exit-DesktopLease
    }
} finally {
    Exit-IsolatedEnvironment
}
