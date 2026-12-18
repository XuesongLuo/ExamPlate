#Requires -Version 7.0
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
New-Item -ItemType Directory -Force -Path (Join-Path $root 'release') | Out-Null
$archive=Join-Path $root 'release/ExamPlate-F-Judge.zip'
$files=@('worker.py','runner.py','test_worker.py','check_host.py','Dockerfile','.dockerignore',
 'contract/package.json','contract/package-lock.json','contract/hardhat.config.cjs',
 'contract/check.cjs','contract/reference.json','contract/test.cjs')
$stream=[IO.File]::Create($archive)
$zip=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create)
try {
    foreach($name in $files){
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $root "judge/$name"),$name) | Out-Null
    }
    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $root 'docs/判题操作说明.md'),'判题操作说明.md') | Out-Null
}finally{$zip.Dispose()}
$zip=[IO.Compression.ZipFile]::OpenRead($archive)
try {
    if($zip.Entries.Count -ne $files.Count+1){throw '文件数不一致'}
    foreach($entry in $zip.Entries){
        $source=if($entry.FullName -eq '判题操作说明.md'){'docs/判题操作说明.md'}else{"judge/"+$entry.FullName}
        $stream=$entry.Open()
        try{
            if((Get-FileHash -LiteralPath (Join-Path $root $source)).Hash -ne (Get-FileHash -InputStream $stream).Hash){throw $entry.FullName}
        }finally{$stream.Dispose()}
    }
}finally{$zip.Dispose()}
Get-FileHash -LiteralPath $archive
