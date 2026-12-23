#Requires -Version 7.0
# Internal validation only. Keep the ordinary ExamPlate release independent.
[CmdletBinding()]
param([switch]$UseExistingBuild,[string]$OutputDirectory)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$target='x86_64-pc-windows-msvc'
$name='ExamJudge-Offline-Windows-x64'
if (!$OutputDirectory) { $OutputDirectory=Join-Path $root 'release' }
$base=Join-Path $OutputDirectory 'ExamPlate-H-Windows-x64'
$flags=$env:RUSTFLAGS
$oldPins=$env:EXAMJUDGE_MANIFEST_PINS
$stage=$null
Push-Location -LiteralPath $root
try {
    if ($env:EXAMJUDGE_TOOLS -or $env:EXAMJUDGE_MANIFEST_PINS) {throw '请在未指定便携工具的开发终端打包'}
    if (!$UseExistingBuild) { & .\scripts\package.ps1 -OutputDirectory $OutputDirectory }
    if (!(Test-Path -LiteralPath 'judge/contract/node_modules/@nomicfoundation/edr-win32-x64-msvc/edr.win32-x64-msvc.node')) {
        npm.cmd ci --prefix judge/contract --ignore-scripts --no-audit --no-fund
        if ($LASTEXITCODE) {throw '本地链依赖安装失败'}
    }
    $bootstrap=Join-Path $base 'examplate.exe'
    if (!(Test-Path -LiteralPath $bootstrap)) {throw '请先构建普通发布包'}
    $env:RUSTFLAGS='-C target-feature=+crt-static'
    # Start empty. Never collect files from a previously used judge workspace.
    $stage=Join-Path $root ('target\offline-'+[guid]::NewGuid().ToString('N'))
    $dir=Join-Path $stage $name
    $tools=Join-Path $dir 'Toolchains'
    $notices=Join-Path $dir 'Notices'
    New-Item -ItemType Directory -Path $tools,$notices | Out-Null
    $pins=foreach ($kind in 'python','java','msvc','solc','chain') {
        & $bootstrap --prepare-tools $kind $tools | Out-Host
        if ($LASTEXITCODE) {throw "工具准备失败 $kind"}
        $sum=(Get-FileHash -LiteralPath "$tools\$kind\manifest.json").Hash.ToLowerInvariant()
        "$kind=$sum"
    }
    $env:EXAMJUDGE_MANIFEST_PINS=$pins -join ';'
    cargo build --locked --offline --release --target $target
    if ($LASTEXITCODE) {throw '离线程序构建失败'}
    Copy-Item -LiteralPath "target\$target\release\examplate.exe" -Destination "$dir\ExamJudge.exe"
    Copy-Item -LiteralPath "$dir\ExamJudge.exe" -Destination "$dir\ExamPlate.exe"
    & "$PSScriptRoot/prepare-browser.ps1" -Destination $dir
    Copy-Item -LiteralPath 'docs\教师操作手册.html','docs\五语言编程题判卷.md','docs\AI复核说明.md' -Destination $dir
    $env:EXAMJUDGE_MANIFEST_PINS=$null
    # Restore the ordinary target for developer regression tests and packaging.
    cargo build --locked --offline --release --target $target
    if ($LASTEXITCODE) {throw '恢复普通构建失败'}
    Copy-Item -LiteralPath "$base\ThirdPartyNotices.txt" -Destination $notices
    Copy-Item -LiteralPath 'docs\离线阅卷使用说明.txt' -Destination $dir
    Copy-Item -LiteralPath 'judge/contract/node_modules/@nomicfoundation/edr/LICENSE' -Destination "$notices\EDR.txt"
    Copy-Item -LiteralPath (Join-Path (Split-Path -Parent (Get-Command node.exe).Source) 'LICENSE') -Destination "$notices\Node.txt"
    $python=Split-Path -Parent (Get-Command python.exe).Source
    $jdk=Split-Path -Parent (Split-Path -Parent (Get-Command javac.exe).Source)
    Copy-Item -LiteralPath "$python\LICENSE.txt" -Destination "$notices\Python.txt"
    Copy-Item -LiteralPath "$jdk\legal" -Recurse -Destination "$notices\Java"
    Copy-Item -LiteralPath "$env:VSINSTALLDIR\Licenses\BuildTools" -Recurse -Destination "$notices\BuildTools"
    Copy-Item -LiteralPath "$env:WindowsSdkDir\Licenses\$env:WindowsSDKVersion" -Recurse -Destination "$notices\SDK"
    & "$tools\solc\solc.exe" --license > "$notices\Solidity.txt"
    if ($LASTEXITCODE) {throw 'solc 许可文本读取失败'}
    $checks=foreach ($file in Get-ChildItem -LiteralPath $dir -Recurse -File -Force) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw "不允许链接 $file"}
        $rel=[IO.Path]::GetRelativePath($dir,$file.FullName).Replace('\','/')
        "$((Get-FileHash -LiteralPath $file.FullName).Hash)  $rel"
    }
    Set-Content -LiteralPath "$dir\SHA256SUMS.txt" -Value $checks -Encoding utf8
    $zip=Join-Path $stage "$name.zip"
    [IO.Compression.ZipFile]::CreateFromDirectory($dir,$zip,[IO.Compression.CompressionLevel]::Optimal,$true,[Text.Encoding]::UTF8)
    $archive=[IO.Compression.ZipFile]::OpenRead($zip)
    try {
        if ($archive.Entries.Count -ne ($checks.Count+1)) {throw '压缩包条目数不匹配'}
        foreach ($line in $checks) {
            $sum,$rel=$line -split '  ',2
            $stream=$archive.GetEntry("$name/$rel").Open()
            try {if ((Get-FileHash -InputStream $stream).Hash -ne $sum) {throw "校验失败 $rel"}}
            finally {$stream.Dispose()}
        }
    } finally {$archive.Dispose()}
    $out=Join-Path $OutputDirectory "$name.zip"
    [IO.File]::Move($zip,$out,$true)
    Get-FileHash -LiteralPath $out
} finally {
    $env:EXAMJUDGE_MANIFEST_PINS=$oldPins
    $env:RUSTFLAGS=$flags
    Pop-Location
    if ($stage -and (Test-Path -LiteralPath $stage)) {
        $path=(Resolve-Path -LiteralPath $stage).Path
        if ((Split-Path -Parent $path) -eq "$root\target" -and (Split-Path -Leaf $path) -match '^offline-[a-f0-9]{32}$') {
            Remove-Item -LiteralPath $path -Recurse -Force
        }
    }
}
