#Requires -Version 5.1
# Passive Windows CI check. No foreground staging, input, saved pixels or fixture app.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    -not [Environment]::UserInteractive) {
    throw 'This check needs an interactive GitHub-hosted runner.'
}

Import-Module (Join-Path $PSScriptRoot 'NativeDesktop.psm1')
Import-Module (Join-Path $PSScriptRoot 'Lib.psm1')
Import-Module (Join-Path $PSScriptRoot 'CursorOverlaySupport.psm1')

. (Join-Path $PSScriptRoot 'HostedCursorCalibration.ps1')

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
        $marker = 0
        $black = 0
        $white = 0
        for ($row = 0; $row -lt 16; $row++) {
            for ($column = 0; $column -lt 80; $column++) {
                $pixel = [AgentDesktopE2E.ScreenCapture]::GetPixel($memory, $column, $row)
                if ($pixel -eq [uint32]::MaxValue) { throw 'Caption pixel unavailable' }
                if ($pixel -eq 0x00FF00) { $marker++ }
                if ($pixel -eq 0) { $black++ }
                if (($pixel -band 0xC0C0C0) -eq 0xC0C0C0) { $white++ }
            }
        }
        return [pscustomobject]@{ Black = $black; White = $white; Marker = $marker }
    } finally {
        if ($old -ne [IntPtr]::Zero) { [void][AgentDesktopE2E.ScreenCapture]::SelectObject($memory, $old) }
        if ($bitmap -ne [IntPtr]::Zero) { [void][AgentDesktopE2E.ScreenCapture]::DeleteObject($bitmap) }
        if ($memory -ne [IntPtr]::Zero) { [void][AgentDesktopE2E.ScreenCapture]::DeleteDC($memory) }
        [void][AgentDesktopE2E.ScreenCapture]::ReleaseDC([IntPtr]::Zero, $screen)
    }
}

function Assert-DesktopUnchanged {
    param($Pointer, [IntPtr]$Foreground)
    if ([AgentDesktopE2E.OverlayObserver]::DesktopStatus() -ne 'active') {
        throw 'Lost access to the active input desktop. Live composition remains unverified.'
    }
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
[System.Runtime.InteropServices.DllImport("kernel32.dll")]
public static extern uint SetThreadExecutionState(uint flags);
[System.Runtime.InteropServices.DllImport("user32.dll", SetLastError=true)]
private static extern System.IntPtr OpenInputDesktop(int flags, bool inherit, int access);
[System.Runtime.InteropServices.DllImport("user32.dll")]
private static extern bool CloseDesktop(System.IntPtr desktop);
[System.Runtime.InteropServices.DllImport("kernel32.dll")]
private static extern int GetCurrentThreadId();
[System.Runtime.InteropServices.DllImport("user32.dll")]
private static extern System.IntPtr GetThreadDesktop(int thread);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
private static extern bool GetUserObjectInformation(System.IntPtr obj, int index, System.Text.StringBuilder value, int size, out int needed);
[System.Runtime.InteropServices.DllImport("dwmapi.dll")]
public static extern int DwmGetWindowAttribute(System.IntPtr window, int attr, out int value, int size);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern System.IntPtr GetWindow(System.IntPtr window, int command);

// Read-only DESKTOP_READOBJECTS and UOI_NAME. Never switch desktops or log names.
public static string DesktopStatus() {
    System.IntPtr active = OpenInputDesktop(0, false, 1);
    if (active == System.IntPtr.Zero)
        return "unavailable (Win32 " + System.Runtime.InteropServices.Marshal.GetLastWin32Error() + ")";
    try {
        System.IntPtr current = GetThreadDesktop(GetCurrentThreadId());
        var a = new System.Text.StringBuilder(256);
        var b = new System.Text.StringBuilder(256);
        int size;
        if (!GetUserObjectInformation(active, 2, a, 512, out size) ||
            !GetUserObjectInformation(current, 2, b, 512, out size)) return "unknown";
        return a.ToString() == b.ToString() ? "active" : "different";
    } finally { CloseDesktop(active); }
}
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

function Write-CompositionStatus {
    param($Rect, $Sample, $Line)
    $cloaked = -1
    $hr = [AgentDesktopE2E.OverlayObserver]::DwmGetWindowAttribute($Rect.Handle, 14, [ref]$cloaked, 4)
    $above = $Rect.Handle
    $overlap = 0
    for ($i = 0; $i -lt 512; $i++) {
        $above = [AgentDesktopE2E.OverlayObserver]::GetWindow($above, 3) # GW_HWNDPREV
        if ($above -eq [IntPtr]::Zero) { break }
        if (-not [AgentDesktopE2E.OverlayObserver]::IsWindowVisible($above)) { continue }
        try { $r = Get-NativeWindowRect -WindowHandle $above } catch { continue }
        if (($r.Left -le $Sample.X -and $r.Right -gt $Sample.X -and $r.Top -le $Sample.Y -and $r.Bottom -gt $Sample.Y) -or
            ($r.Left -lt $Line.X + 80 -and $r.Right -gt $Line.X -and $r.Top -lt $Line.Y + 16 -and $r.Bottom -gt $Line.Y)) {
            $overlap++
        }
    }
    Write-Host "DWM cloak HRESULT=$hr, flags=$cloaked. Higher visible window rectangles intersecting samples=$overlap."
}

function Read-DisplayInk {
    param($Bitmap, $Line)
    $marker = 0
    $black = 0
    $white = 0
    for ($row = 0; $row -lt 16; $row++) {
        for ($column = 0; $column -lt 80; $column++) {
            $rgb = $Bitmap.GetPixel(($Line.X + $column), ($Line.Y + $row)).ToArgb() -band 0xFFFFFF
            if ($rgb -eq 0x00FF00) { $marker++ }
            if ($rgb -eq 0) { $black++ }
            if (($rgb -band 0xC0C0C0) -eq 0xC0C0C0) { $white++ }
        }
    }
    return [pscustomobject]@{ Black = $black; White = $white; Marker = $marker }
}

# The CLI prefers WGC and may fall back to GDI. Never log the response or write an image.
function Read-DisplayFrame {
    param($Binary, $Point, $Line, $OtherLine)
    $stream = $null
    $image = $null
    try {
        $capture = Invoke-GuardedAgent -FilePath $Binary -ArgumentList @('screenshot', '--screen', '0') -TimeoutSeconds 5 -MaxCaptureBytes 8388608
    } catch {
        throw 'Guarded monitor capture invocation failed'
    }
    try {
        if ($capture.ExitCode -ne 0 -or $capture.TimedOut -or $capture.OutputLimited) {
            Write-Host "Monitor capture exit=$($capture.ExitCode), timed out=$($capture.TimedOut), output limited=$($capture.OutputLimited)."
            return $null
        }
        $reply = ConvertFrom-AgentJson -Json $capture.StdOut
        if ($reply['ok'] -ne $true) { throw 'Invalid capture' }
        $stream = [IO.MemoryStream]::new([Convert]::FromBase64String($reply['data']['data']))
        $image = [System.Drawing.Bitmap]::new($stream)
        $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
        if ($image.Width -ne $bounds.Width -or $image.Height -ne $bounds.Height) { throw 'Display size mismatch' }
        $color = $image.GetPixel($Point.X, $Point.Y)
        $frame = @{ Fill = [uint32]$color.R + 256 * [int]$color.G + 65536 * [int]$color.B }
        if ($Line) { $frame.Ink = Read-DisplayInk $image $Line }
        if ($OtherLine) { $frame.Other = Read-DisplayInk $image $OtherLine }
        return $frame
    } catch {
        Write-Host 'In-memory display frame unavailable.'
        return $null
    } finally {
        if ($image) { $image.Dispose() }
        if ($stream) { $stream.Dispose() }
    }
}

function Test-Label {
    param($Ink, $Background)
    return $Ink.Black -ge 640 -and $Ink.White -ge 20 -and
        ($Ink.Black -ne $Background.Black -or $Ink.White -ne $Background.White)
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
    $desktop = [AgentDesktopE2E.OverlayObserver]::DesktopStatus()
    Write-Host "Input desktop status=$desktop."
    if ($desktop -ne 'active') { throw 'Active input desktop inaccessible. Live composition remains unverified.' }
    $pointer = Get-NativeCursorPosition
    $foreground = Get-NativeForegroundWindowHandle
    Initialize-CalibrationWindow
    # ES_DISPLAY_REQUIRED once. No persistent power request or power policy change.
    $awake = [AgentDesktopE2E.OverlayObserver]::SetThreadExecutionState(2)
    Write-Host ("Display idle timer reset result=0x{0:X8}" -f $awake)
    Start-Sleep -Milliseconds 400
    [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
    Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
    $baseline = Get-NativeScreenPixel @dart
    if ($baseline -eq $purple -or $baseline -eq [uint32]::MaxValue) { throw 'Ambiguous cursor baseline' }
    $rightBackground = Read-CaptionInk @rightLine
    $leftBackground = Read-CaptionInk @leftLine
    Write-Host ("Baseline COLORREF 0x{0:X6}, right black={1}, white={2}" -f $baseline, $rightBackground.Black, $rightBackground.White)
    $binary = (Get-TargetBinary).FilePath
    $before = Read-DisplayFrame $binary $dart $rightLine $leftLine
    $displayOk = $null -ne $before -and $before.Fill -ne $purple
    if ($displayOk) { Write-Host ("Display baseline dart=0x{0:X6}" -f $before.Fill) }
    Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
    $fresh = Test-LayeredCapture $binary $dart $rightLine $leftLine $pointer $foreground $baseline $before
    Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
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
        Write-CompositionStatus $rect $sample $line
        $clockLimit = 1200
        $displayAttempts = 0
        do {
            Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
            $flush = [AgentDesktopE2E.OverlayObserver]::DwmFlush()
            $fill = Get-NativeScreenPixel @sample
            $ink = Read-CaptionInk @line
            $gdiOk = $fill -eq $purple -and (Test-Label $ink $background)
            if ($before -and $before.Fill -ne $purple -and $displayAttempts -lt 2) {
                $displayAttempts++
                $priorInk = if ($rightSide) { $before.Ink } else { $before.Other }
                $live = Read-DisplayFrame $binary $sample $line
                if ($live) {
                    Write-Host ("Display at {0} ms, dart=0x{1:X6}, caption black={2}, white={3}" -f $clock.ElapsedMilliseconds, $live.Fill, $live.Ink.Black, $live.Ink.White)
                }
                $displayOk = $null -ne $live -and $live.Fill -eq $purple -and (Test-Label $live.Ink $priorInk)
            }
            if ($gdiOk -or $displayOk) { break }
            Start-Sleep -Milliseconds 60
        } while ($clock.ElapsedMilliseconds -lt $clockLimit)
        Write-Host ("At {0} ms, DWM={1}, dart=0x{2:X6}, caption black={3}, white={4}" -f $clock.ElapsedMilliseconds, $flush, $fill, $ink.Black, $ink.White)
        $displayChecks = 0
        $nextFrame = 0
        $checks = 0
        $held = [Diagnostics.Stopwatch]::StartNew()
        do {
            Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
            if ((Get-NativeScreenPixel @sample) -ne $purple) { $gdiOk = $false }
            if ($displayOk -and $held.ElapsedMilliseconds -ge $nextFrame) {
                $frame = Read-DisplayFrame $binary $sample
                $displayOk = $null -ne $frame -and $frame.Fill -eq $purple
                $displayChecks++
                $nextFrame = $held.ElapsedMilliseconds + 300
            }
            $checks++
            Start-Sleep -Milliseconds 80
        } while ($held.ElapsedMilliseconds -lt 3200)
        $idle = Read-CaptionInk @line
        if ($idle.Black -ne $background.Black -or $idle.White -ne $background.White) {
            $gdiOk = $false
        }
        $rest = Get-RendererRect -RendererId $renderer.Id
        # render.rs surface_extent reserves one pixel beyond the 108 px ripple.
        $idleWidth = $rest.Right - $rest.Left
        $idleHeight = $rest.Bottom - $rest.Top
        Write-Host "Idle renderer at ($($rest.Left),$($rest.Top)), ${idleWidth}x${idleHeight}."
        $idleFill = Get-NativeScreenPixel @sample
        Write-Host ("GDI idle dart=0x{0:X6}, caption black={1}, white={2}" -f $idleFill, $idle.Black, $idle.White)
        if ($idleFill -ne $purple) { $gdiOk = $false }
        if ($before) {
            $endFrame = Read-DisplayFrame $binary $sample $line
            if ($endFrame) {
                Write-Host ("Display idle dart=0x{0:X6}, caption black={1}, white={2}" -f $endFrame.Fill, $endFrame.Ink.Black, $endFrame.Ink.White)
            }
            $displayOk = $displayOk -and $displayChecks -ge 2 -and $null -ne $endFrame -and $endFrame.Fill -eq $purple -and
                $endFrame.Ink.Black -eq $priorInk.Black -and $endFrame.Ink.White -eq $priorInk.White
        }
        $children = @(Get-CursorOverlayChildProcessesForSession -SessionId $sessionId)
        if ($checks -lt 2 -or $children.Count -ne 1 -or $children[0].ProcessId -ne $renderer.Id) {
            throw 'Could not verify a single persistent session renderer'
        }
        Write-Host "Idle tracked for $($held.ElapsedMilliseconds) ms ($checks GDI and $displayChecks display checks). Pixel results GDI=$gdiOk, display=$displayOk."
        if ($idleWidth -ne 109 -or $idleHeight -ne 109) {
            throw 'Renderer did not contract to the idle cursor surface'
        }
        if (-not $fresh -and -not ($gdiOk -or $displayOk)) {
            throw 'Neither capture saw the calibration marker or proved the product overlay. Live composition remains unverified.'
        }
        if (-not ($gdiOk -or $displayOk)) { throw 'Neither source proved purple fill, black caption, white text and persistence through caption expiry.' }
    } finally {
        Invoke-AgentDesktop -Arguments @('session', 'end', $sessionId) -RequireOk | Out-Null
        if ($null -ne $renderer -and -not $renderer.WaitForExit(2500)) { throw 'The renderer did not exit' }
        [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
        Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
        $restored = Get-NativeScreenPixel @dart
        Write-Host ("After session end, COLORREF 0x{0:X6}" -f $restored)
        if ($restored -ne $baseline) { throw 'Session end did not restore the original pixel' }
        if ($before) {
            $finalFrame = Read-DisplayFrame $binary $dart
            if ($finalFrame) { Write-Host ("Display after session end, dart=0x{0:X6}" -f $finalFrame.Fill) }
            if ($displayOk -and ($null -eq $finalFrame -or $finalFrame.Fill -ne $before.Fill)) {
                throw 'Display did not return to baseline'
            }
        }
        Assert-DesktopUnchanged -Pointer $pointer -Foreground $foreground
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
