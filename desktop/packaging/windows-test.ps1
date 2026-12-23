# Checks the Windows packages in target/dist as a user meets them: the
# executable's resources, the portable ZIP, a silent install, the installed
# app's smoke test, the installer while the app runs, both kinds of uninstall,
# and last the smoke test on the backend the app picks itself. Run from desktop/ after
# packaging/windows.ps1. It installs and removes Stellarr Desktop for the
# current user and touches its settings, so use a test machine, as CI does.
param([string]$Dist = 'target/dist')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$version = (Select-String -Path crates/app/Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
$Dist = (Resolve-Path $Dist).Path
$exe = Join-Path $Dist 'stellarr-desktop.exe'
$setup = Join-Path $Dist 'Stellarr-Setup-x64.exe'
$files = 'stellarr-desktop.exe', 'packaged', 'LICENSE', 'OFL.txt', 'OPUS.txt', 'TURN.txt', 'ACCESSKIT.txt',
    'SONORA.txt', 'SPEEXDSP.txt', 'RNNOISE.txt', 'GTCRN.txt', 'PFFFT.txt', 'OGG.txt', 'SYMPHONIA.txt', 'CSSPARSER.txt',
    'TRANSLATE.txt'
# The activity engine is in both packages when the build has it.
$helper = Join-Path $Dist 'stellarr-engine-helper.exe'
$engine = Test-Path $helper
$engineFiles = 'libcef.dll', 'chrome_elf.dll', 'icudtl.dat', 'resources.pak', 'v8_context_snapshot.bin', 'locales\pl.pak'
# The helper is CEF's bootstrap: it loads the helper's library of its own
# name and chrome_elf.dll from its own folder.
$helperFiles = 'stellarr-engine-helper.exe', 'stellarr-engine-helper.dll', 'chrome_elf.dll'
if ($engine) { $files += $helperFiles + 'CEF-LICENSE.txt', 'CHROMIUM-CREDITS.html', 'engine' }
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Stellarr Desktop'
$installed = Join-Path $dir 'stellarr-desktop.exe'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\StellarrDesktop'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$appIdKey = 'HKCU:\Software\Classes\AppUserModelId\Stellarr.Desktop'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Stellarr Desktop.lnk'
$settings = Join-Path $env:APPDATA 'stellarr'
$keys = Join-Path $env:LOCALAPPDATA 'stellarr'
# FFmpeg's licence always, and FFmpeg itself when the build has it.
$files += 'FFMPEG.txt'
if (Test-Path (Join-Path $Dist 'ffmpeg.exe')) { $files += 'ffmpeg.exe' }

function Check([bool]$ok, [string]$what) {
    if (-not $ok) { throw "Failed: $what" }
    Write-Host "ok: $what"
}

function Wait-Until([scriptblock]$condition, [string]$what) {
    $deadline = (Get-Date).AddSeconds(60)
    while (-not (& $condition)) {
        if ((Get-Date) -gt $deadline) { throw "Timed out waiting for $what" }
        Start-Sleep -Milliseconds 250
    }
}

# A missing exit code counts as a failure, not as 0.
function Invoke-Exe([string]$file, [string[]]$arguments) {
    $process = Start-Process $file -ArgumentList $arguments -Wait -PassThru
    if ($null -eq $process.ExitCode) { throw "$file left no exit code" }
    $process.ExitCode
}

function Get-Value([string]$key, [string]$name) {
    $item = Get-ItemProperty $key -ErrorAction SilentlyContinue
    if ($item -and $item.PSObject.Properties[$name]) { $item.$name } else { $null }
}

# The executable has no console, so its output goes to files.
function Invoke-Smoke([string]$file, [string]$backend) {
    if ($backend) { $env:WGPU_BACKEND = $backend } else { Remove-Item Env:WGPU_BACKEND -ErrorAction SilentlyContinue }
    $out = New-TemporaryFile
    $err = New-TemporaryFile
    $process = Start-Process $file -ArgumentList '--smoke-test' -PassThru `
        -RedirectStandardOutput $out -RedirectStandardError $err
    $null = $process.Handle
    if (-not $process.WaitForExit(120000)) {
        $process.Kill()
        throw 'The smoke test did not finish in two minutes'
    }
    $process.WaitForExit()
    Get-Content $out, $err | Write-Host
    $label = if ($backend) { $backend } else { 'the default backend' }
    Check ($null -ne $process.ExitCode -and $process.ExitCode -eq 0) "smoke test on $label exits with 0 (got $($process.ExitCode))"
    Check ([bool](Select-String -Path $out -Pattern '^smoke-test OK' -Quiet)) "smoke test on $label presents its frames"
    Remove-Item Env:WGPU_BACKEND -ErrorAction SilentlyContinue
}

function Install {
    Check ((Invoke-Exe $setup '/S') -eq 0) 'the silent install succeeds'
}

function Uninstall([string[]]$arguments, [scriptblock]$alsoGone) {
    # The uninstaller copies itself to the temporary folder and returns at
    # once, so wait for what it removes last.
    Check ((Invoke-Exe (Join-Path $dir 'Uninstall.exe') $arguments) -eq 0) 'the uninstaller starts'
    Wait-Until { -not (Test-Path $dir) -and -not (Test-Path $appIdKey) -and (& $alsoGone) } 'the uninstaller'
    Check (-not (Test-Path $uninstallKey)) 'the Apps entry is gone'
    Check (-not (Test-Path $shortcut)) 'the Start shortcut is gone'
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Resources {
    const uint AsData = 0x22; // LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE
    delegate bool Name(IntPtr module, IntPtr type, IntPtr name, IntPtr state);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr LoadLibraryExW(string path, IntPtr file, uint flags);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr module);
    [DllImport("kernel32")] static extern bool EnumResourceNamesW(IntPtr module, IntPtr type, Name found, IntPtr state);
    [DllImport("kernel32")] static extern IntPtr FindResourceW(IntPtr module, IntPtr name, IntPtr type);
    [DllImport("kernel32")] static extern uint SizeofResource(IntPtr module, IntPtr info);
    [DllImport("kernel32")] static extern IntPtr LoadResource(IntPtr module, IntPtr info);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr data);
    static IntPtr Open(string path) {
        IntPtr module = LoadLibraryExW(path, IntPtr.Zero, AsData);
        if (module == IntPtr.Zero) throw new System.ComponentModel.Win32Exception();
        return module;
    }
    public static int Count(string path, int type) {
        IntPtr module = Open(path);
        int count = 0;
        EnumResourceNamesW(module, (IntPtr)type, (m, t, n, s) => { count++; return true; }, IntPtr.Zero);
        FreeLibrary(module);
        return count;
    }
    public static byte[] Read(string path, int type, int id) {
        IntPtr module = Open(path);
        try {
            IntPtr info = FindResourceW(module, (IntPtr)id, (IntPtr)type);
            if (info == IntPtr.Zero) return null;
            byte[] data = new byte[SizeofResource(module, info)];
            Marshal.Copy(LockResource(LoadResource(module, info)), data, 0, data.Length);
            return data;
        } finally {
            FreeLibrary(module);
        }
    }
}
'@

Write-Host "== The executable's resources, version $version"
$info = (Get-Item $exe).VersionInfo
Check ($info.ProductName -eq 'Stellarr Desktop') "product name ($($info.ProductName))"
Check ($info.ProductVersion -eq $version -and $info.FileVersion -eq $version) "version strings ($($info.ProductVersion), $($info.FileVersion))"
Check ("$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart)" -eq $version) 'fixed file version'
Check ([Resources]::Count($exe, 14) -eq 1) 'one icon group'
Check ([Resources]::Count($exe, 3) -eq 8) 'eight icon images'
Check ([Resources]::Count($exe, 24) -eq 1) 'one manifest'
$manifest = [Text.Encoding]::UTF8.GetString([Resources]::Read($exe, 24, 1))
Check ($manifest.Contains('>PerMonitorV2<')) 'per-monitor v2 DPI awareness'
Check ($manifest.Contains('<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true<')) 'long path awareness'
Check ($manifest.Contains('{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}')) 'Windows 10 and 11 as supported systems'
Check ((Get-Item $setup).VersionInfo.ProductVersion -eq $version) 'the installer carries the version'

Write-Host '== The portable ZIP'
$unpacked = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
Expand-Archive (Join-Path $Dist 'Stellarr-Portable-x64.zip') $unpacked
$listed = (Get-ChildItem $unpacked -Name | Sort-Object) -join ','
Check ($listed -eq (($files | Sort-Object) -join ',')) "it holds the executable and the licences ($listed)"
Check ((Get-FileHash (Join-Path $unpacked 'stellarr-desktop.exe')).Hash -eq (Get-FileHash $exe).Hash) 'its executable is the build'
Check ((Get-Content (Join-Path $unpacked 'packaged')) -eq 'format=portable') 'it says that it is the portable one'
if ($engine) {
    $bootstrap = (Get-Item $helper).VersionInfo
    Check ($bootstrap.OriginalFilename -eq 'bootstrap.exe' -and $bootstrap.ProductName -eq 'CEF Bootstrap Application') "the engine helper is CEF's windowed bootstrap ($($bootstrap.OriginalFilename), $($bootstrap.ProductVersion))"
    foreach ($file in $helperFiles) {
        Check ((Get-FileHash (Join-Path $unpacked $file)).Hash -eq (Get-FileHash (Join-Path $Dist $file)).Hash) "its $file is the build"
    }
    foreach ($file in $engineFiles) { Check (Test-Path (Join-Path $unpacked "engine\$file")) "it holds engine\$file" }
    Check (-not (Test-Path (Join-Path $unpacked 'engine\bootstrap.exe'))) 'it leaves out CEF''s bootstrap executable'
}
Remove-Item -Recurse $unpacked

Write-Host '== Install'
Check (-not (Test-Path $dir)) 'no earlier install'
Install
foreach ($file in $files + 'Uninstall.exe') { Check (Test-Path (Join-Path $dir $file)) "installed $file" }
Check ((Get-FileHash $installed).Hash -eq (Get-FileHash $exe).Hash) 'the installed executable is the build'
Check ((Get-Content (Join-Path $dir 'packaged')) -eq 'format=installer') 'it says that it was installed'
if ($engine) {
    foreach ($file in $helperFiles) {
        Check ((Get-FileHash (Join-Path $dir $file)).Hash -eq (Get-FileHash (Join-Path $Dist $file)).Hash) "the installed $file is the build"
    }
    foreach ($file in $engineFiles) { Check (Test-Path (Join-Path $dir "engine\$file")) "installed engine\$file" }
}
Check ((Get-Value $uninstallKey 'DisplayVersion') -eq $version) 'Apps shows the version'
Check ((Get-Value $uninstallKey 'Publisher') -eq 'Stellarr') 'Apps shows the publisher'
Check ((Get-Value $uninstallKey 'EstimatedSize') -gt 10000) "Apps shows the size ($(Get-Value $uninstallKey 'EstimatedSize') KB)"
Check ((Get-Value $uninstallKey 'InstallLocation') -eq $dir) 'Apps knows the folder'
Check (Test-Path $shortcut) 'Start has a shortcut'
if ($files -contains 'ffmpeg.exe') {
    $ffmpeg = Join-Path $dir 'ffmpeg.exe'
    $ffmpegVersion = & $ffmpeg -hide_banner -version
    $ffmpegCode = $LASTEXITCODE
    $ffmpegVersion = $ffmpegVersion | Select-Object -First 1
    Check ($ffmpegCode -eq 0 -and "$ffmpegVersion" -like 'ffmpeg version *') "the installed FFmpeg runs ($ffmpegVersion)"
}

Write-Host '== The installed app'
# DirectX 12 can use the WARP software adapter on a machine without a GPU.
Invoke-Smoke $installed 'dx12'

Write-Host '== The installer while the app runs'
$env:WGPU_BACKEND = 'dx12'
$running = Start-Process $installed -PassThru
Remove-Item Env:WGPU_BACKEND
Start-Sleep -Seconds 5
$code = Invoke-Exe $setup '/S'
Check (-not $running.HasExited) 'the app kept running during it'
Check ($code -ne 0) "a silent install gives up on a running app (exit code $code)"
# As the app itself has its next version made ready. NSIS takes the rest of
# the line for the folder, without quotes.
$next = Join-Path $dir '.update\next'
$entry = Get-ItemProperty $uninstallKey | Out-String
Check ((Invoke-Exe $setup "/S /PREPARE /D=$next") -eq 0) 'it unpacks the next version beside a running app'
Check (-not $running.HasExited) 'the app kept running during that too'
$listed = (Get-ChildItem $next -Name | Sort-Object) -join ','
Check ($listed -eq (($files + 'Uninstall.exe' | Sort-Object) -join ',')) "the next version is whole ($listed)"
Check ((Get-FileHash (Join-Path $next 'stellarr-desktop.exe')).Hash -eq (Get-FileHash $exe).Hash) 'its executable is the build'
Check ((Get-ItemProperty $uninstallKey | Out-String) -eq $entry) 'Apps still shows the installed one'
Stop-Process -Id $running.Id
$running.WaitForExit()
Install
Check (-not (Test-Path (Join-Path $dir '.update'))) 'an install by hand drops what stood ready'
New-Item (Join-Path $dir '.update\previous') -ItemType Directory | Out-Null

Write-Host '== Uninstall, keeping the settings and keys'
New-Item -Force $settings, (Join-Path $keys 'e2ee') -ItemType Directory | Out-Null
Set-Content (Join-Path $settings 'voice-v1.json') '{}'
Set-Content (Join-Path $keys 'e2ee\sealed') 'key'
New-ItemProperty $runKey -Name StellarrDesktop -Value "`"$installed`"" -Force | Out-Null
New-Item $appIdKey -Force | Out-Null
New-ItemProperty $appIdKey -Name DisplayName -Value 'Stellarr Desktop' -Force | Out-Null
Uninstall @('/S') { $true }
Check ($null -eq (Get-Value $runKey 'StellarrDesktop')) 'starting with Windows is off'
Check (-not (Test-Path $appIdKey)) 'the notification identity is gone'
Check (Test-Path (Join-Path $settings 'voice-v1.json')) 'the settings stay'
Check (Test-Path (Join-Path $keys 'e2ee\sealed')) 'the keys stay'

Write-Host '== Uninstall with /REMOVEDATA, beside a portable copy'
Install
$portable = '"C:\Portable\stellarr-desktop.exe"'
New-ItemProperty $runKey -Name StellarrDesktop -Value $portable -Force | Out-Null
New-Item -Force (Join-Path $settings 'voice-participants') -ItemType Directory | Out-Null
Set-Content (Join-Path $settings 'voice-participants\x.json') '{}'
Uninstall @('/S', '/REMOVEDATA') { -not (Test-Path $settings) -and -not (Test-Path $keys) }
Check ((Get-Value $runKey 'StellarrDesktop') -eq $portable) "the portable copy's start with Windows stays"
Remove-ItemProperty $runKey -Name StellarrDesktop
Check (-not (Test-Path $settings)) 'the settings are gone'
Check (-not (Test-Path $keys)) 'the keys are gone'

Write-Host '== The backend the app picks itself'
Invoke-Smoke $exe ''
