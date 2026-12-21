# Packages the Windows executable as the portable ZIP and the per-user
# installer, beside the licence files. Run from desktop/ with NSIS 3 after
# `cargo build --locked --profile ship -p stellarr-desktop --features windows-gui`.
# Every file is dated from SOURCE_DATE_EPOCH, by default the commit's time,
# and the installer stores no dates, so the same executable gives the same
# packages.
param(
    [string]$Exe = 'target/ship/stellarr-desktop.exe',
    [string]$Out = 'target/dist'
)
$ErrorActionPreference = 'Stop'

$licences = 'OPUS', 'TURN', 'ACCESSKIT', 'SONORA', 'SPEEXDSP', 'RNNOISE', 'GTCRN', 'PFFFT', 'OGG', 'SYMPHONIA' |
    ForEach-Object { "packaging/$_.txt" }
$files = @($Exe, '../LICENSE', '../web/public/fonts/OFL.txt') + $licences
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Copy-Item $files $Out
$packed = $files | ForEach-Object { Join-Path $Out (Split-Path $_ -Leaf) }

$epoch = $env:SOURCE_DATE_EPOCH
if (-not $epoch) { $epoch = git log -1 --format=%ct }
$time = [DateTimeOffset]::FromUnixTimeSeconds([long]$epoch).UtcDateTime
$packed | ForEach-Object { (Get-Item $_).LastWriteTimeUtc = $time }

Compress-Archive -Path $packed -DestinationPath (Join-Path $Out 'Stellarr-Portable-x64.zip') -Force
& (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe') /V2 /WX "/DDIST=$Out" packaging/windows.nsi
if ($LASTEXITCODE) { throw "makensis failed with $LASTEXITCODE" }
