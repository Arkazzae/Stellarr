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

$licences = 'OPUS', 'TURN', 'ACCESSKIT', 'SONORA', 'SPEEXDSP', 'RNNOISE', 'GTCRN', 'PFFFT', 'OGG', 'SYMPHONIA', 'CSSPARSER', 'TRANSLATE', 'FFMPEG' |
    ForEach-Object { "packaging/$_.txt" }
$files = @($Exe, '../LICENSE', '../web/public/fonts/OFL.txt') + $licences
# The activity engine, when the build has it: the helper (CEF's bootstrap,
# the helper's library and chrome_elf.dll) and its licences beside the app,
# and CEF's runtime in engine\, all from packaging/engine-pack.mjs, which
# both packages take from the build folder.
$ship = Split-Path $Exe
$engine = Join-Path $ship 'engine'
$withEngine = (Test-Path (Join-Path $ship 'stellarr-engine-helper.exe')) -and (Test-Path $engine)
if ($withEngine) {
    $files += 'stellarr-engine-helper.exe', 'stellarr-engine-helper.dll', 'chrome_elf.dll',
        'licences/CEF-LICENSE.txt', 'licences/CHROMIUM-CREDITS.html' |
        ForEach-Object { Join-Path $ship $_ }
    $engine = (Resolve-Path $engine).Path
}
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
# Video runs FFmpeg from beside the app; packaging/ffmpeg.sh builds it.
$ffmpeg = Join-Path (Split-Path $Exe) 'ffmpeg.exe'
if (Test-Path $ffmpeg) { $files += $ffmpeg } else { Write-Warning "No $ffmpeg, so the packages have no video" }
Copy-Item $files $Out
$packed = $files | ForEach-Object { Join-Path $Out (Split-Path $_ -Leaf) }
# Tells the app what it came in, for its updates. The installer writes its own.
[IO.File]::WriteAllText((Join-Path $Out 'packaged'), "format=portable`n")
$packed += Join-Path $Out 'packaged'

$epoch = $env:SOURCE_DATE_EPOCH
if (-not $epoch) { $epoch = git log -1 --format=%ct }
$time = [DateTimeOffset]::FromUnixTimeSeconds([long]$epoch).UtcDateTime
$packed | ForEach-Object { (Get-Item $_).LastWriteTimeUtc = $time }
$nsis = @("/DDIST=$Out")
if ($withEngine) {
    Get-ChildItem $engine -Recurse -File | ForEach-Object { $_.LastWriteTimeUtc = $time }
    $packed += $engine
    $nsis += "/DENGINE=$engine"
}

Compress-Archive -Path $packed -DestinationPath (Join-Path $Out 'Stellarr-Portable-x64.zip') -Force
& (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe') /V2 /WX @nsis packaging/windows.nsi
if ($LASTEXITCODE) { throw "makensis failed with $LASTEXITCODE" }
