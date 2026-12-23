#Requires -Version 7.0
[CmdletBinding()]
param([switch]$WithBrowser)
$ErrorActionPreference='Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    foreach ($tool in 'node','npm.cmd','cargo','rustc') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {throw "Missing tool: $tool"}
    }
    if ([int](node -p "process.versions.node.split('.')[0]") -lt 24) {throw 'Node.js 24 or newer required'}
    npm.cmd ci --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) {throw 'Test dependency install failed'}
    npm.cmd --prefix judge/contract ci --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) {throw 'Hardhat worker dependency install failed'}
    if ($WithBrowser) {
        & "$PSScriptRoot/prepare-browser.ps1" -Download
        npm.cmd run test:browser
        if ($LASTEXITCODE -ne 0) {throw 'Chromium install failed'}
    }
    Push-Location web
    try {
        npm.cmd ci --no-audit --no-fund && npm.cmd run typecheck && npm.cmd test && npm.cmd run build
        if ($LASTEXITCODE -ne 0) {throw 'Web build failed'}
    } finally {Pop-Location}
    cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked && cargo build --locked
    if ($LASTEXITCODE -ne 0) {throw 'Rust build failed'}
    Copy-Item -LiteralPath 'target/debug/examplate.exe' -Destination 'target/debug/ExamJudge.exe' -Force
    if ($WithBrowser) { & "$PSScriptRoot/prepare-browser.ps1" -Destination 'target/debug' }
    Write-Host 'Ready: target/debug/examplate.exe, target/debug/ExamJudge.exe'
} finally {Pop-Location}
