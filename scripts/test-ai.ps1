#Requires -Version 7.0
# Run after npm ci at the repository root and a production build in web.
$ErrorActionPreference='Stop'
$oldBinary=$env:EXAMPLATE_BINARY
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $iso=Join-Path $PWD 'target/mock-only'
    New-Item -ItemType Directory -Path "$iso/web" -Force | Out-Null
    Copy-Item -LiteralPath src,migrations,tests,Cargo.toml,Cargo.lock,build.rs -Destination $iso -Recurse -Force
    Copy-Item -LiteralPath web/dist -Destination "$iso/web" -Recurse -Force

    Set-Location $iso
    foreach($p in 'src/main.rs','src/routes.rs','tests/fixture.mjs','tests/smoke.mjs','tests/operations.mjs'){
     $s=(Get-Content -Raw $p).Replace('8080','18080').Replace('8081','18081')
     Set-Content -LiteralPath $p -NoNewline -Value $s
    }
    $a='src/judge/ai.rs'
    $s=(Get-Content -Raw $a).Replace('https://api.deepseek.com/chat/completions','http://127.0.0.1:18082/chat/completions').Replace('.https_only(true)','.https_only(false)')
    Set-Content -LiteralPath $a -Value $s -NoNewline
    $s=(Get-Content -Raw tests/fixture.mjs).Replace('env:{SystemRoot:',"env:{DEEPSEEK_API_KEY:process.argv.includes('--mock-ai')?'mock-only':'',SystemRoot:")
    Set-Content -LiteralPath tests/fixture.mjs -Value $s -NoNewline

    if(!(Get-Content -Raw $a).Contains('http://127.0.0.1:18082/chat/completions')){throw 'Mock endpoint missing'}
    cargo build --locked --offline --target-dir "$iso/build"
    if($LASTEXITCODE -ne 0){throw 'Mock build failed'}
    $env:EXAMPLATE_BINARY="$iso/build/debug/examplate.exe"
    node tests/judge.mjs && node tests/judge.mjs --mock-ai --archive
    if($LASTEXITCODE -ne 0){throw 'Mock regression failed'}
} finally {
    $env:EXAMPLATE_BINARY=$oldBinary
    Pop-Location
}
