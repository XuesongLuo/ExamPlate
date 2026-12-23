#Requires -Version 7.0
[CmdletBinding()]
param([switch]$UseExistingBuild,[string]$OutputDirectory)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
$oldRustFlags=$env:RUSTFLAGS
$oldPath=$env:Path
$oldCargo=$env:CARGO_HOME
$oldRustup=$env:RUSTUP_HOME
try {
    if(Test-Path -LiteralPath "$root\.tools\cargo\bin\cargo.exe"){
        $env:RUSTUP_HOME="$root\.tools\rustup"
        $env:CARGO_HOME="$root\.tools\cargo"
        $env:Path="$env:CARGO_HOME\bin;$env:Path"
    }
    $target='x86_64-pc-windows-msvc'
    $env:RUSTFLAGS='-C target-feature=+crt-static'
    if(-not $UseExistingBuild){
        Push-Location web
        try {
            npm.cmd ci --no-audit --no-fund && npm.cmd run typecheck && npm.cmd test && npm.cmd run build
            if($LASTEXITCODE -ne 0){throw '前端构建失败'}
        } finally {Pop-Location}
        cargo fmt --check && cargo clippy --locked --target $target --all-targets -- -D warnings && cargo test --locked --target $target && cargo build --locked --release --target $target
        if($LASTEXITCODE -ne 0){throw 'Rust 构建或验证失败'}
    }
    $metadata=cargo metadata --offline --locked --format-version 1 --filter-platform $target | ConvertFrom-Json -AsHashtable
    if($LASTEXITCODE -ne 0){throw '读取依赖清单失败'}
    $name='ExamPlate-H-Windows-x64'
    if (!$OutputDirectory) { $OutputDirectory=Join-Path $root 'release' }
    $output=Join-Path $OutputDirectory $name
    New-Item -ItemType Directory -Force -Path $output | Out-Null
    $notice=[System.Text.StringBuilder]::new()
    $seen=[System.Collections.Generic.HashSet[string]]::new()
    function Add-ExamPlateNotice([string]$label,[string]$path){
        $content=Get-Content -Raw -LiteralPath $path
        if($seen.Add($content)){
            [void]$notice.AppendLine("`n-------- $label --------")
            [void]$notice.AppendLine($content)
        }
    }
    [void]$notice.AppendLine("ExamPlate Windows x64 — Third-party components and build dependencies")
    foreach($pkg in $metadata.packages){
        if($pkg.source){[void]$notice.AppendLine("$($pkg.name) $($pkg.version)  $($pkg.license)  $($pkg.repository)")}
    }
    Add-ExamPlateNotice 'Vue' 'web/node_modules/vue/LICENSE'
    Add-ExamPlateNotice 'ExamBrowser.zip' 'web/browser-notices.txt'
    Add-ExamPlateNotice 'Runno WASI 0.10.3' 'web/node_modules/@runno/wasi/LICENSE'
    Add-ExamPlateNotice 'Runno Sandbox 0.10.3' 'web/node_modules/@runno/sandbox/LICENSE'
    Add-ExamPlateNotice 'Browser Python and LLVM toolchains' 'web/runtime-notices.txt'
    Add-ExamPlateNotice 'LiveCodes Java WASM 0.1.0 / TeaVM' 'web/node_modules/@live-codes/java-wasm/LICENSE'
    Add-ExamPlateNotice 'Java WASM third-party notices' 'web/node_modules/@live-codes/java-wasm/THIRD-PARTY-NOTICES.md'
    Add-ExamPlateNotice 'Monaco Editor' 'web/node_modules/monaco-editor/LICENSE'
    Add-ExamPlateNotice 'Monaco Editor notices' 'web/node_modules/monaco-editor/ThirdPartyNotices.txt'
    foreach($pkg in $metadata.packages){
        if(-not $pkg.source){continue}
        $folder=Split-Path -Parent $pkg.manifest_path
        foreach($file in Get-ChildItem -File -LiteralPath $folder){
            if($file.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)'){
                Add-ExamPlateNotice "$($pkg.name) $($pkg.version) $($file.Name)" $file.FullName
            }
        }
    }
    Set-Content -LiteralPath "$output\ThirdPartyNotices.txt" -Value $notice.ToString() -Encoding utf8
    Copy-Item -LiteralPath "target\$target\release\examplate.exe" -Destination "$output\examplate.exe" -Force
    Copy-Item -LiteralPath 'docs\教师操作手册.html' -Destination $output -Force
    # Explicit file list keeps live data, backups, logs and old exports out of the archive.
    Copy-Item -LiteralPath 'docs\判题操作说明.md' -Destination $output -Force
    Copy-Item -LiteralPath 'docs\AI复核说明.md','scripts\start-ai.ps1' -Destination $output -Force
    Copy-Item -LiteralPath "$output\examplate.exe" -Destination "$output\ExamJudge.exe" -Force
    & "$PSScriptRoot/prepare-browser.ps1" -Destination $output
    $payload=@('examplate.exe','ExamJudge.exe','ExamBrowser.zip','教师操作手册.html','判题操作说明.md','AI复核说明.md','start-ai.ps1','ThirdPartyNotices.txt')
    $checks=foreach($item in $payload){
        $hash=(Get-FileHash -LiteralPath "$output\$item" -Algorithm SHA256).Hash
        "$hash  $item"
    }
    Set-Content -LiteralPath "$output\SHA256SUMS.txt" -Value $checks -Encoding utf8
    $files=($payload+'SHA256SUMS.txt') | ForEach-Object {Join-Path $output $_}
    $archive=Join-Path $OutputDirectory "$name.zip"
    Compress-Archive -LiteralPath $files -DestinationPath $archive -Force
    $zip=[IO.Compression.ZipFile]::OpenRead($archive)
    try{
        if($zip.Entries.Count -ne $files.Count){throw '压缩包条目数不匹配'}
        foreach($file in $files){
            $stream=$zip.GetEntry([IO.Path]::GetFileName($file)).Open()
            try{
                if((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $file).Hash){throw "校验失败 $file"}
            }finally{$stream.Dispose()}
        }
    }finally{$zip.Dispose()}
    Get-FileHash -LiteralPath $archive,"$output\examplate.exe"
} finally {
    $env:RUSTFLAGS=$oldRustFlags
    $env:Path=$oldPath
    $env:CARGO_HOME=$oldCargo
    $env:RUSTUP_HOME=$oldRustup
    Pop-Location
}
