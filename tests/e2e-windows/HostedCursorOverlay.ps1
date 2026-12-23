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

Add-Type -Namespace AgentDesktopE2E -Name OverlayObserver -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern System.IntPtr SetThreadDpiAwarenessContext(System.IntPtr value);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool IsWindowVisible(System.IntPtr window);
[System.Runtime.InteropServices.DllImport("dwmapi.dll")]
public static extern int DwmFlush();
'@

function Get-RendererRect {
    param([int]$RendererId)
    $rects = @(foreach ($window in Get-NativeTopLevelWindows) {
        if ($window.ProcessId -eq $RendererId -and [AgentDesktopE2E.OverlayObserver]::IsWindowVisible($window.Handle)) {
            Get-NativeWindowRect -WindowHandle $window.Handle
        }
    })
    if ($rects.Count -ne 1) { throw "Expected one visible renderer window, found $($rects.Count)" }
    return $rects[0]
}

function Test-HostedCursor {
    param([ref]$SessionJob)
    $tip = Get-CursorOverlayRestingPoint
    $monitors = [System.Windows.Forms.Screen]::AllScreens.Length
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    if ($monitors -lt 1) { throw 'No monitor available for pixel verification' }
    Write-Host "Detected $monitors monitor(s). Primary work area $area. Resting tip ($($tip.X),$($tip.Y))."
    $purple = ConvertTo-CursorOverlayColorref -Hex '#650CEB'
    $dart = @{ X = $tip.X + 4; Y = $tip.Y + 4 }
    $rightLine = @{ X = $tip.X + 46; Y = $tip.Y + 34 }
    $leftLine = @{ X = $tip.X - 126; Y = $tip.Y + 34 }
    $baseline = Get-NativeScreenPixel @dart
    if ($baseline -eq $purple -or $baseline -eq [uint32]::MaxValue) { throw 'Ambiguous cursor baseline' }
    $rightBackground = Read-CaptionInk @rightLine
    $leftBackground = Read-CaptionInk @leftLine
    Write-Host ("Baseline COLORREF 0x{0:X6}, right black={1}, white={2}" -f $baseline, $rightBackground.Black, $rightBackground.White)
    $pointer = Get-NativeCursorPosition
    $foreground = Get-NativeForegroundWindowHandle
    $binary = (Get-TargetBinary).FilePath
    $startArgs = @('session', 'start', '--no-trace', '--cursor', '--intro', 'Spherical System')
    $result = Invoke-GuardedAgent -FilePath $binary -ArgumentList $startArgs -RetainedSessionJob $SessionJob -TimeoutSeconds 20
    if ($result.ExitCode -ne 0 -or $SessionJob.Value -eq [IntPtr]::Zero) {
        throw "Session start failed to transfer the renderer job (exit=$($result.ExitCode))"
    }
    $opened = ConvertFrom-AgentJson -Json $result.StdOut
    $sessionId = $opened['data']['session_id']
    if (-not $sessionId -or $opened['ok'] -ne $true) { throw 'Session start did not succeed' }
    $renderer = $null
    try {
        if ($opened['data']['rendered'] -ne $true) { throw 'Session cursor did not render' }
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $processes = @(Get-Process -Name 'agent-desktop' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $binary })
        if ($processes.Count -ne 1) { throw "Expected one staged renderer, found $($processes.Count)" }
        $renderer = $processes[0]
        $rect = Get-RendererRect -RendererId $renderer.Id
        $width = $rect.Right - $rect.Left
        $height = $rect.Bottom - $rect.Top
        Write-Host "Start took $($result.WallMs) ms. Visible renderer at ($($rect.Left),$($rect.Top)), ${width}x${height}."
        # The follower extends a 54 px ripple radius around the resting tip.
        # A caption expands it on one horizontal side and below the tip.
        $rightSide = [Math]::Abs($rect.Left + 54 - $tip.X) -le 1
        $tipX = if ($rightSide) { $rect.Left + 54 } else { $rect.Right - 54 }
        $tipY = $rect.Top + 54
        if ([Math]::Abs($tipX - $tip.X) -gt 1 -or [Math]::Abs($tipY - $tip.Y) -gt 1) {
            throw 'Renderer is not centred in the primary work area'
        }
        $sample = @{ X = $tipX + 4; Y = $tipY + 4 }
        # The label starts or ends 20 px from the tip. Keep its baseline
        # and all its samples on the same side of the verified midpoint.
        $line = if ($rightSide) { $rightLine } else { $leftLine }
        $background = if ($rightSide) { $rightBackground } else { $leftBackground }
        $clockLimit = 1200
        do {
            Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
            $flush = [AgentDesktopE2E.OverlayObserver]::DwmFlush()
            $fill = Get-NativeScreenPixel @sample
            $ink = Read-CaptionInk @line
            $visible = $ink.Black -ge 640 -and $ink.White -ge 20 -and
                ($ink.Black -ne $background.Black -or $ink.White -ne $background.White)
            if ($visible -and $fill -eq $purple) { break }
            Start-Sleep -Milliseconds 60
        } while ($clock.ElapsedMilliseconds -lt $clockLimit)
        Write-Host ("At {0} ms, DWM={1}, dart=0x{2:X6}, caption black={3}, white={4}" -f $clock.ElapsedMilliseconds, $flush, $fill, $ink.Black, $ink.White)
        if (-not $visible) { throw 'Missing black caption or white text' }
        if ($fill -ne $purple) { throw 'Missing purple cursor' }
        $checks = 0
        $held = [Diagnostics.Stopwatch]::StartNew()
        do {
            Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
            if ((Get-NativeScreenPixel @sample) -ne $purple) { throw 'Purple cursor disappeared' }
            $checks++
            Start-Sleep -Milliseconds 80
        } while ($held.ElapsedMilliseconds -lt 3200)
        $idle = Read-CaptionInk @line
        if ($idle.Black -ne $background.Black -or $idle.White -ne $background.White) {
            throw 'The temporary caption did not clear'
        }
        $rest = Get-RendererRect -RendererId $renderer.Id
        if ($rest.Right - $rest.Left -ne 108 -or $rest.Bottom - $rest.Top -ne 108) {
            throw 'Renderer did not contract to the idle cursor surface'
        }
        if ((Get-NativeScreenPixel @sample) -ne $purple) { throw 'No cursor after caption expiry' }
        $children = @(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId)
        if ($checks -lt 2 -or $children.Count -ne 1 -or $children[0].ProcessId -ne $renderer.Id) {
            throw 'Could not verify a single persistent session renderer'
        }
        Write-Host "Purple fill persisted for $($held.ElapsedMilliseconds) ms ($checks checks). Caption cleared."
    } finally {
        Invoke-AgentDesktop -Arguments @('session', 'end', $sessionId) -RequireOk | Out-Null
        if ($null -ne $renderer -and -not $renderer.WaitForExit(2500)) { throw 'The renderer did not exit' }
        [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
        Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
        $restored = Get-NativeScreenPixel @dart
        Write-Host ("After session end, COLORREF 0x{0:X6}" -f $restored)
        if ($restored -ne $baseline) { throw 'Session end did not restore the original pixel' }
        if (@(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId).Count -ne 0) {
            throw 'The session renderer survived teardown'
        }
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
        Enter-Stage -Lock DesktopLease -Body {
            # Match the renderer's physical coordinates on a scaled Windows desktop.
            $prior = [AgentDesktopE2E.OverlayObserver]::SetThreadDpiAwarenessContext([IntPtr](-4))
            if ($prior -eq [IntPtr]::Zero) { throw 'Failed to establish physical coordinates' }
            $sessionJob = [IntPtr]::Zero
            try {
                Test-HostedCursor -SessionJob ([ref]$sessionJob)
            } finally {
                try {
                    if ($sessionJob -ne [IntPtr]::Zero) {
                        try { Stop-NativeJobObject -JobHandle $sessionJob } finally { Close-NativeHandle -Handle $sessionJob }
                    }
                } finally {
                    [void][AgentDesktopE2E.OverlayObserver]::SetThreadDpiAwarenessContext($prior)
                }
            }
        }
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
