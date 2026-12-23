#Requires -Version 5.1
# Hosted stations can observe window lifetimes but cannot read layered pixels.
# The operator's CursorOverlay scenario always requires the composited pixels.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    -not [Environment]::UserInteractive) {
    throw 'This check needs an interactive GitHub-hosted runner.'
}

Import-Module (Join-Path $PSScriptRoot 'NativeDesktop.psm1')
Import-Module (Join-Path $PSScriptRoot 'Lib.psm1')
Import-Module (Join-Path $PSScriptRoot 'CursorOverlaySupport.psm1')

. (Join-Path $PSScriptRoot 'CursorSession.ps1')

$suite = Enter-IsolatedEnvironment -Label 'hosted-cursor'
try {
    $env:AGENT_DESKTOP_POLICY_LOCK = 'headless'
    $source = (Get-TargetBinary).FilePath
    $staged = Copy-ImmutableArtifact -Source $source -Destination (Join-Path $suite.SuiteRoot 'bin\agent-desktop.exe')
    Set-TargetBinary -FilePath $staged.Path
    Enter-DesktopLease | Out-Null
    try {
        Enter-Stage -Lock DesktopLease -Body {
            Test-CursorSession -Observation Window
        }
        if (-not (Test-ImmutableArtifactHash -Path $staged.Path -ExpectedSha256 $staged.Sha256)) {
            throw 'Release binary changed during the test'
        }
        Write-Host "Session window closed, renderer exited, pointer and foreground unchanged. SHA256 $($staged.Sha256)"
    } finally {
        Exit-DesktopLease
    }
} finally {
    Exit-IsolatedEnvironment
}
