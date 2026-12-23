# Lets an older version of the app update itself to the packages of this
# build, once installed and once from the portable ZIP, and checks what became
# of it: the new version runs, the person's files are as they were, a version
# that does not start gives way to the one before, and a package that is not
# the release's is refused. Run from desktop/.
#
#   packaging/windows-update-test.ps1 <older> <release>
#
# <older> holds packages of version 0.0.1, built with the feature `rehearsal`,
# and in broken\ those of a version 0.0.2 that does not start.
# <release> is what tools/update-rehearsal.mjs made of the new packages; its
# `serve` has to run. It installs and removes Stellarr Desktop for the current
# user and touches its settings, so use a test machine, as CI does.
param([string]$Older, [string]$Release)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$version = (Select-String -Path crates/app/Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
# A build with nobody's keys to trust leaves the version before where it is.
$tidies = [bool](Select-String -Path crates/updater/keys.txt -Pattern '^[^#\s]' -Quiet)
$Older = (Resolve-Path $Older).Path
$Release = (Resolve-Path $Release).Path
$fault = Join-Path $Release 'fault.txt'
$local = Join-Path $env:LOCALAPPDATA 'stellarr'
$roaming = Join-Path $env:APPDATA 'stellarr'
$log = Join-Path $local 'logs\stellarr.log'
$installed = Join-Path $env:LOCALAPPDATA 'Programs\Stellarr Desktop'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\StellarrDesktop'

function Show-All {
    foreach ($file in $log, (Join-Path $local 'updates\state.json'), (Join-Path $Release 'requests.txt')) {
        Write-Host "== $file"
        Get-Content $file -Tail 60 -ErrorAction SilentlyContinue | Write-Host
    }
    Get-Process stellarr* | Format-Table Id, StartTime, Path | Out-String | Write-Host
}
function Check([bool]$ok, [string]$what) {
    if (-not $ok) {
        Show-All
        throw "Failed: $what"
    }
    Write-Host "ok: $what"
}
function Get-Said([string]$text) {
    if (Test-Path $log) { Select-String -Path $log -SimpleMatch $text }
}
function Wait-Log([string]$text) {
    $deadline = (Get-Date).AddSeconds(240)
    while (-not (Get-Said $text)) {
        if ((Get-Date) -gt $deadline) { Check $false "the app's log says: $text" }
        Start-Sleep -Milliseconds 250
    }
}
function Stop-App {
    Get-Process stellarr-desktop, stellarr-engine-helper, ffmpeg -ErrorAction SilentlyContinue | Stop-Process -Force
    while (Get-Process stellarr-desktop -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 100 }
}
# The app's folders, with files of which it knows nothing among its own.
function New-Person {
    Remove-Item -Recurse -Force $local, $roaming, $fault -ErrorAction SilentlyContinue
    $random = [Random]::new()
    $files = (Join-Path $roaming 'made-up-v1.json'), (Join-Path $roaming 'voice-participants\made-up.json'),
        (Join-Path $local 'session\made-up'), (Join-Path $local 'e2ee\made-up'), (Join-Path $local 'drafts\made-up')
    $kept = @{}
    foreach ($file in $files) {
        New-Item (Split-Path $file) -ItemType Directory -Force | Out-Null
        $bytes = [byte[]]::new(3000)
        $random.NextBytes($bytes)
        [IO.File]::WriteAllBytes($file, $bytes)
        $kept[$file] = (Get-FileHash $file).Hash
    }
    $kept
}
function Start-App([string]$folder) {
    $env:STELLARR_REHEARSAL_PRESS = '1'
    $env:WGPU_BACKEND = 'dx12'
    Start-Process (Join-Path $folder 'stellarr-desktop.exe')
    Remove-Item Env:STELLARR_REHEARSAL_PRESS, Env:WGPU_BACKEND
}
# Lets the next start look for a version, as one some hours later would.
function Skip-Hours {
    $state = Join-Path $local 'updates\state.json'
    $text = [IO.File]::ReadAllText($state) -replace '"looked": \d+', '"looked": null'
    [IO.File]::WriteAllText($state, $text)
}
function Test-Runs([string]$folder) {
    $exe = Join-Path $folder 'stellarr-desktop.exe'
    [bool](Get-Process stellarr-desktop -ErrorAction SilentlyContinue | Where-Object Path -eq $exe)
}
function Get-Files([string]$folder) {
    Get-ChildItem $folder -Recurse -File | Where-Object FullName -NotLike '*\.update\*' |
        ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }
}
# A version that ends as soon as it is opened: the one before comes back by
# itself and leaves that one alone from then on.
function Check-Returned([string]$folder) {
    $before = Get-Files $folder
    Set-Content $fault 'broken'
    Start-App $folder
    Wait-Log 'version 0.0.2 took over from 0.0.1'
    Wait-Log 'version 0.0.2 did not start, 0.0.1 is back'
    Check (Test-Runs $folder) 'the version before runs again'
    Stop-App
    Skip-Hours
    Start-App $folder
    Wait-Log 'version 0.0.2 is out, not for here: it did not start here'
    Check (Test-Runs $folder) 'the version before runs on'
    Stop-App
    Check (@(Get-Said 'version 0.0.2 took over').Count -eq 1) 'the version that does not start is not tried again'
    Check (-not (Compare-Object $before (Get-Files $folder))) 'the version before is whole'
    Remove-Item $fault
    Skip-Hours
}
# The new version is the app now, and what was the person's still is.
function Check-Arrived([string]$folder, [string]$new, [hashtable]$kept) {
    Wait-Log "version $version started"
    Get-Said 'version' | ForEach-Object Line | Write-Host
    $wrong = Get-ChildItem $new -Recurse -File | Where-Object {
        $here = Join-Path $folder ([IO.Path]::GetRelativePath($new, $_.FullName))
        -not (Test-Path $here) -or (Get-FileHash $here).Hash -ne (Get-FileHash $_.FullName).Hash
    }
    Check (-not $wrong) "every file is the new version's ($wrong)"
    Check (Test-Runs $folder) 'the new version runs'
    foreach ($file in $kept.Keys) { Check ((Get-FileHash $file).Hash -eq $kept[$file]) "$file is as it was" }
    if ($tidies) {
        $deadline = (Get-Date).AddSeconds(60)
        while ((Test-Path (Join-Path $folder '.update')) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
        Check (-not (Test-Path (Join-Path $folder '.update'))) 'the version before is gone'
    }
}

$work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
Write-Host '== The installed app'
$kept = New-Person
$setup = Start-Process (Join-Path $Older 'Stellarr-Setup-x64.exe') -ArgumentList '/S' -Wait -PassThru
Check ($setup.ExitCode -eq 0) 'the older version is installed'
Check-Returned $installed
Set-ItemProperty $uninstallKey DisplayVersion '0.0.1'
# What the new installer puts in place by itself, to compare with.
$whole = Join-Path $work 'installer'
$setup = Start-Process (Join-Path $Release 'files\Stellarr-Setup-x64.exe') -ArgumentList "/S /PREPARE /D=$whole" -Wait -PassThru
Check ($setup.ExitCode -eq 0) 'the new installer unpacks'
Start-App $installed
Check-Arrived $installed $whole $kept
Check ((Get-ItemProperty $uninstallKey).DisplayVersion -eq $version) 'Apps shows the new version'
Stop-App
$gone = Start-Process (Join-Path $installed 'Uninstall.exe') -ArgumentList '/S' -Wait -PassThru
Check ($gone.ExitCode -eq 0) 'the uninstaller starts'
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $installed) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
Check (-not (Test-Path $installed)) 'the new version uninstalls whole'

Write-Host '== The portable app'
$kept = New-Person
# Where people unpack things, with things of their own beside.
$portable = Join-Path $work 'Pobrane rzeczy ąę'
Expand-Archive (Join-Path $Older 'Stellarr-Portable-x64.zip') $portable
Set-Content (Join-Path $portable 'holiday.txt') 'the person''s'
$whole = Join-Path $work 'portable'
Expand-Archive (Join-Path $Release 'files\Stellarr-Portable-x64.zip') $whole
Check-Returned $portable
Start-App $portable
Check-Arrived $portable $whole $kept
Check ((Get-Content (Join-Path $portable 'holiday.txt')) -eq 'the person''s') 'the person''s own file is there'
Stop-App

Write-Host '== A changed byte'
$kept = New-Person
$portable = Join-Path $work 'changed'
Expand-Archive (Join-Path $Older 'Stellarr-Portable-x64.zip') $portable
$before = (Get-FileHash (Join-Path $portable 'stellarr-desktop.exe')).Hash
Set-Content $fault 'byte'
Start-App $portable
Wait-Log "version ${version}: not what the release says it is"
Check (Test-Runs $portable) 'the older version runs on'
Check ((Get-FileHash (Join-Path $portable 'stellarr-desktop.exe')).Hash -eq $before) 'the older version is as it was'
Check (-not (Test-Path (Join-Path $portable '.update'))) 'nothing lies beside it'
Stop-App
Remove-Item $fault

Check (-not (Select-String -Path (Join-Path $Release 'requests.txt') -Pattern '^REFUSED' -Quiet)) 'no request said more than a plain name'
Remove-Item -Recurse -Force $work
