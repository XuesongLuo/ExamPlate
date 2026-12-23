#Requires -Version 7.0
[CmdletBinding()]
param([switch]$Download, [string]$Destination)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$expected=(Get-Content -Raw -LiteralPath "$PSScriptRoot/browser.sha256").Trim()
$cache=Join-Path $root '.tools/ExamBrowser.zip'
if (!(Test-Path -LiteralPath $cache) -and $Download) {
    New-Item -ItemType Directory -Path "$root/.tools" -Force | Out-Null
    $url='https://github.com/ungoogled-software/ungoogled-chromium-windows/releases/download/159.0.8154.112-1.1/ungoogled-chromium_159.0.8154.112-1.1_windows_x86.zip'
    $tmp="$cache.partial"
    Invoke-WebRequest -Uri $url -OutFile $tmp
    if ((Get-FileHash -LiteralPath $tmp).Hash -ne $expected) {throw '免安装浏览器下载校验失败'}
    Move-Item -LiteralPath $tmp -Destination $cache
}
if (!(Test-Path -LiteralPath $cache) -or (Get-FileHash -LiteralPath $cache).Hash -ne $expected) {
    throw '缺少有效的 .tools/ExamBrowser.zip。请在开发机运行 scripts/prepare-browser.ps1 -Download 或从已验证的同版发行包复制。'
}
if ($Destination) {
    Copy-Item -LiteralPath $cache -Destination (Join-Path $Destination 'ExamBrowser.zip') -Force
}
