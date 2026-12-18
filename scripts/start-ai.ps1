# Run from the extracted teacher package. The key only lives in this session.
$ErrorActionPreference='Stop'
$old=[Environment]::GetEnvironmentVariable('DEEPSEEK_API_KEY','Process')
$secret=Read-Host 'DeepSeek API Key' -AsSecureString
try {
    if ($secret.Length -eq 0) {throw 'API key is empty'}
    $env:DEEPSEEK_API_KEY=[System.Net.NetworkCredential]::new('', $secret).Password
    & (Join-Path $PSScriptRoot 'examplate.exe') @args
} finally {
    [Environment]::SetEnvironmentVariable('DEEPSEEK_API_KEY',$old,'Process')
    $secret.Dispose()
}
