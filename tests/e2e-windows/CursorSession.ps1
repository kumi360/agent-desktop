#Requires -Version 5.1
# Called inside Enter-Stage -Lock DesktopLease with the staged release binary.
# Both paths assert the same native window lifecycle. Only the operator suite
# has a composited display on which the additional GDI assertions are valid.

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
[System.Runtime.InteropServices.DllImport("dwmapi.dll")]
public static extern int DwmGetWindowAttribute(System.IntPtr window, int attr, out int value, int size);
'@

function Get-RendererRect {
    param([int]$RendererId)
    $rects = @(foreach ($window in Get-NativeTopLevelWindows) {
        if ($window.ProcessId -eq $RendererId -and [AgentDesktopE2E.OverlayObserver]::IsWindowVisible($window.Handle)) {
            $bounds = Get-NativeWindowRect -WindowHandle $window.Handle
            $bounds | Add-Member -NotePropertyName Handle -NotePropertyValue $window.Handle -PassThru
        }
    })
    if ($rects.Count -ne 1) { throw "Expected one visible renderer window, found $($rects.Count)" }
    return $rects[0]
}

function Assert-CursorWindow {
    param([IntPtr]$Handle)
    $cloaked = -1
    if (-not [AgentDesktopE2E.OverlayObserver]::IsWindowVisible($Handle) -or
        [AgentDesktopE2E.OverlayObserver]::DwmGetWindowAttribute($Handle, 14, [ref]$cloaked, 4) -ne 0 -or $cloaked -ne 0) {
        throw 'Session renderer window disappeared or was cloaked'
    }
}

function Test-CursorSession {
    param([Parameter(Mandatory = $true)][ValidateSet('Window', 'Pixels')][string]$Observation)
    # Match the renderer's physical coordinates even on a scaled display.
    $prior = [AgentDesktopE2E.OverlayObserver]::SetThreadDpiAwarenessContext([IntPtr](-4))
    if ($prior -eq [IntPtr]::Zero) { throw 'Failed to establish physical coordinates' }
    $sessionJob = [IntPtr]::Zero
    try {
        Test-CursorSessionLifecycle -SessionJob ([ref]$sessionJob) -Pixels ($Observation -eq 'Pixels')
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

function Test-CursorSessionLifecycle {
    param([ref]$SessionJob, [bool]$Pixels)
    $tip = Get-CursorOverlayRestingPoint
    $monitors = [System.Windows.Forms.Screen]::AllScreens.Length
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    if ($monitors -lt 1) { throw 'No monitor available' }
    Write-Host "Detected $monitors monitor(s). Primary work area $area. Resting tip ($($tip.X),$($tip.Y))."
    $pointer = Get-NativeCursorPosition
    $foreground = Get-NativeForegroundWindowHandle
    if ($Pixels) {
        $purple = ConvertTo-CursorOverlayColorref -Hex '#650CEB'
        $dart = @{ X = $tip.X + 4; Y = $tip.Y + 4 }
        $rightLine = @{ X = $tip.X + 46; Y = $tip.Y + 34 }
        $leftLine = @{ X = $tip.X - 126; Y = $tip.Y + 34 }
        $baseline = Get-NativeScreenPixel @dart
        if ($baseline -eq $purple -or $baseline -eq [uint32]::MaxValue) { throw 'Ambiguous cursor baseline' }
        $rightBackground = Read-CaptionInk @rightLine
        $leftBackground = Read-CaptionInk @leftLine
    }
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
        if ($result.WallMs -lt 1500) { throw 'Session start returned before the 1500 ms intro hold' }
        Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $processes = @(Get-Process -Name 'agent-desktop' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $binary })
        if ($processes.Count -ne 1) { throw "Expected one staged renderer, found $($processes.Count)" }
        $renderer = $processes[0]
        $rect = Get-RendererRect -RendererId $renderer.Id
        Assert-CursorWindow $rect.Handle
        $width = $rect.Right - $rect.Left
        $height = $rect.Bottom - $rect.Top
        Write-Host "Start took $($result.WallMs) ms. Initial window at ($($rect.Left),$($rect.Top)), ${width}x${height}."
        # The 108 px ripple plus render.rs surface_extent's guard pixel
        # make a 109 px idle surface. An intro expands it horizontally.
        if ($width -le 109 -or $height -lt 109) { throw 'No expanded intro window' }
        $rightSide = [Math]::Abs($rect.Left + 54 - $tip.X) -le 1
        $tipX = if ($rightSide) { $rect.Left + 54 } else { $rect.Right - 55 }
        $tipY = $rect.Top + 54
        if ([Math]::Abs($tipX - $tip.X) -gt 1 -or [Math]::Abs($tipY - $tip.Y) -gt 1) {
            throw 'Renderer is not centred in the primary work area'
        }
        if ($Pixels) {
            $sample = @{ X = $tipX + 4; Y = $tipY + 4 }
            $line = if ($rightSide) { $rightLine } else { $leftLine }
            $background = if ($rightSide) { $rightBackground } else { $leftBackground }
            do {
                Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
                [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
                $fill = Get-NativeScreenPixel @sample
                $ink = Read-CaptionInk @line
                $visible = $ink.Black -ge 640 -and $ink.White -ge 20 -and
                    ($ink.Black -ne $background.Black -or $ink.White -ne $background.White)
                if ($visible -and $fill -eq $purple) { break }
                Start-Sleep -Milliseconds 60
            } while ($clock.ElapsedMilliseconds -lt 1200)
            if (-not $visible) { throw 'Missing black caption or white text' }
            if ($fill -ne $purple) { throw 'Missing purple cursor' }
            Write-Host "Purple dart present. Caption black=$($ink.Black), white=$($ink.White)."
        }
        $checks = 0
        $held = [Diagnostics.Stopwatch]::StartNew()
        do {
            Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
            Assert-CursorWindow $rect.Handle
            if ($Pixels -and (Get-NativeScreenPixel @sample) -ne $purple) { throw 'Purple cursor disappeared' }
            $checks++
            Start-Sleep -Milliseconds 80
        } while ($held.ElapsedMilliseconds -lt 3200)
        $rest = Get-RendererRect -RendererId $renderer.Id
        $idleWidth = $rest.Right - $rest.Left
        $idleHeight = $rest.Bottom - $rest.Top
        Write-Host "Idle window at ($($rest.Left),$($rest.Top)), ${idleWidth}x${idleHeight} after $($held.ElapsedMilliseconds) ms ($checks checks)."
        if ($rest.Handle -ne $rect.Handle -or $idleWidth -ne 109 -or $idleHeight -ne 109 -or
            $rest.Left + 54 -ne $tipX -or $rest.Top + 54 -ne $tipY) {
            throw 'The same renderer window must contract around the resting tip'
        }
        if ($Pixels) {
            $idle = Read-CaptionInk @line
            if ($idle.Black -ne $background.Black -or $idle.White -ne $background.White) {
                throw 'The temporary caption did not clear'
            }
            if ((Get-NativeScreenPixel @sample) -ne $purple) { throw 'No cursor after caption expiry' }
        }
        $children = @(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId)
        if ($checks -lt 2 -or $children.Count -ne 1 -or $children[0].ProcessId -ne $renderer.Id) {
            throw 'Could not verify a single persistent session renderer'
        }
    } finally {
        Invoke-AgentDesktop -Arguments @('session', 'end', $sessionId) -RequireOk | Out-Null
        if ($null -ne $renderer -and -not $renderer.WaitForExit(2500)) { throw 'The renderer did not exit' }
        Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
        if ($Pixels) {
            [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
            if ((Get-NativeScreenPixel @dart) -ne $baseline) { throw 'Session end did not restore the original pixel' }
        }
        if (@(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId).Count -ne 0) {
            throw 'The session renderer survived teardown'
        }
    }
}
