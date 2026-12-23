# Only the literal C# window class from probe A29. Never run the probe's
# PowerShell actions, including its foreground and input-control cases.
function Initialize-CalibrationWindow {
    $path = Join-Path $PSScriptRoot '..\..\probes\windows\29-cursor-overlay.ps1'
    $tokens = $null
    $parseErrors = $null
    $tree = [System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$parseErrors)
    $literal = $tree.Find({
        param($node)
        $node -is [System.Management.Automation.Language.StringConstantExpressionAst] -and
            $node.StringConstantType -eq 'SingleQuotedHereString' -and
            $node.Value.Contains('namespace AgentDesktopOverlayProbe {')
    }, $true)
    if ($parseErrors.Count -or $null -eq $literal) { throw 'Missing A29 overlay definition' }
    $source = $literal.Value.Replace("`r`n", "`n").Trim()
    $stream = [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes($source))
    try {
        $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
        if ($hash -ne '7932b0f75c0feba6b6037884c514db6a5c74ee6814c450d40f436aa7ee480414') {
            throw 'A29 definition changed. Verify the nonactivating window before updating this pin.'
        }
    } finally { $stream.Dispose() }
    Add-Type -TypeDefinition $source
}

# A marker is diagnostic only. It cannot satisfy any renderer assertion.
function Test-LayeredCapture {
    param($Binary, $Point, $Right, $Left, $Pointer, $Foreground, $Baseline, $Before)
    $probe = [AgentDesktopOverlayProbe.Overlay]
    $marker = [Convert]::ToUInt32('FF00FF00', 16)
    $x = $Left.X
    $y = $Point.Y
    $width = $Right.X + 80 - $x
    $height = $Right.Y + 16 - $y
    Assert-DesktopUnchanged -Pointer $Pointer -Foreground $Foreground
    $window = $probe::Create($true, $true, $x, $y, $width, $height)
    try {
        [void]$probe::ShowWindow($window, $probe::SW_SHOWNOACTIVATE)
        [void]$probe::PaintTicks($window, $x, $y, $width, $height, $marker)
        $probe::Pump()
        Start-Sleep -Milliseconds 400
        [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
        Assert-DesktopUnchanged -Pointer $Pointer -Foreground $Foreground
        $gdi = Get-NativeScreenPixel @Point
        $gdiRight = Read-CaptionInk @Right
        $gdiLeft = Read-CaptionInk @Left
        $screen = Read-DisplayFrame $Binary $Point $Right $Left
        Write-Host ("A29 GDI dart=0x{0:X6}, marker pixels right={1}, left={2}" -f $gdi, $gdiRight.Marker, $gdiLeft.Marker)
        if ($screen) {
            Write-Host ("A29 display dart=0x{0:X6}, marker pixels right={1}, left={2}" -f $screen.Fill, $screen.Ink.Marker, $screen.Other.Marker)
        }
        Assert-DesktopUnchanged -Pointer $Pointer -Foreground $Foreground
    } finally {
        if (-not $probe::DestroyWindow($window)) { throw 'Could not release calibration window' }
        $probe::Pump()
    }
    Start-Sleep -Milliseconds 300
    [void][AgentDesktopE2E.OverlayObserver]::DwmFlush()
    Assert-DesktopUnchanged -Pointer $Pointer -Foreground $Foreground
    $after = Get-NativeScreenPixel @Point
    $displayAfter = Read-DisplayFrame $Binary $Point
    Write-Host ("A29 GDI after release=0x{0:X6}" -f $after)
    if ($displayAfter) { Write-Host ("A29 display after release=0x{0:X6}" -f $displayAfter.Fill) }
    if ($after -ne $Baseline -or ($Before -and $displayAfter -and $displayAfter.Fill -ne $Before.Fill)) {
        throw 'Calibration did not restore the underlying desktop'
    }
    $gdiLive = $Baseline -ne 0x00FF00 -and $gdi -eq 0x00FF00 -and $gdiRight.Marker -eq 1280 -and $gdiLeft.Marker -eq 1280
    $displayLive = $Before -and $screen -and $displayAfter -and $Before.Fill -ne 0x00FF00 -and
        $screen.Fill -eq 0x00FF00 -and $screen.Ink.Marker -eq 1280 -and $screen.Other.Marker -eq 1280
    Write-Host "Fresh layered marker verification GDI=$gdiLive, display=$displayLive."
    return ($gdiLive -or $displayLive)
}
