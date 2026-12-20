# Stellarr Desktop packages

## Install a release

Choose the Linux AppImage, Windows per-user NSIS installer or Windows portable ZIP from the `desktop-v0.1.0` release. All three are x86-64 builds. See the [release notes](../releases/0.1.0.md) for the available features and [client guide](../README.md) for controls, sign-in and optional plaintext storage.

The downloads are **unsigned**. Download `SHA256SUMS` from the same release and compare the file name and SHA-256 digest before running the package. A mismatch means you should stop and check the download. The checksum alone cannot verify who published it.

On Linux, in the download directory, run the following commands.

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

After you see `Stellarr-x86_64.AppImage: OK`, make the file executable and launch it.

```sh
chmod +x Stellarr-x86_64.AppImage
./Stellarr-x86_64.AppImage
```

If FUSE is unavailable, run `./Stellarr-x86_64.AppImage --appimage-extract-and-run`.

On Windows, compare the PowerShell output with the matching line in `SHA256SUMS`. Substitute `Stellarr-Portable-x64.zip` if you chose the portable archive.

```powershell
Get-FileHash .\Stellarr-Setup-x64.exe -Algorithm SHA256
Get-Content .\SHA256SUMS
```

Run the installer and open Stellarr Desktop from Start, or extract the portable archive and run `stellarr-desktop.exe`. Choose **Demo** to try the client offline.

## Build packages

Run the commands below from `desktop/` with stable Rust on an x86-64 host for the target OS. Output goes to `target/dist/`. These packages are unsigned.

### Linux

The release targets glibc 2.35 or later. CI builds the AppImage on Ubuntu 22.04 and checks the executable with `readelf --version-info` before packaging. The build fails if any required glibc symbol version exceeds 2.35.

Install Bash, curl, file, shasum and squashfs-tools. The script downloads the [AppImage Type 2 runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108) and checks its SHA-256. To package offline, set `APPIMAGE_RUNTIME` to an absolute path to the same runtime.

```sh
cargo build --locked --release -p stellarr-desktop
bash packaging/appimage.sh
chmod +x target/dist/Stellarr-x86_64.AppImage
target/dist/Stellarr-x86_64.AppImage --smoke-test
```

Launch without `--smoke-test` to sign in. When FUSE is unavailable, pass `--appimage-extract-and-run` before any application arguments. The AppImage uses the host's glibc, X11 or Wayland libraries, keyboard support and graphics driver. Build on the oldest distribution you intend to support. CI runs the packaged smoke test under Xvfb with Mesa.

### Windows

Install NSIS 3 and run in PowerShell.

```powershell
cargo build --locked --release -p stellarr-desktop --features windows-gui
New-Item -ItemType Directory -Force target/dist
Copy-Item target/release/stellarr-desktop.exe,../LICENSE,../web/public/fonts/OFL.txt,packaging/OPUS.txt target/dist
Compress-Archive -Path target/dist/stellarr-desktop.exe,target/dist/LICENSE,target/dist/OFL.txt,target/dist/OPUS.txt -DestinationPath target/dist/Stellarr-Portable-x64.zip -Force
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" packaging/windows.nsi
```

Extract `Stellarr-Portable-x64.zip` and run `stellarr-desktop.exe`, or use `Stellarr-Setup-x64.exe`. The installer creates a Start menu shortcut and a per-user installation in `%LOCALAPPDATA%\Programs\Stellarr Desktop`. Remove it through Windows Settings under Apps. CI extracts the installer with 7-Zip, checks that its executable matches the portable build and runs the extracted executable's smoke test with DirectX 12.

To check startup on a Windows desktop with a graphics driver, run the following command and check for exit code 0.

```powershell
(Start-Process target/dist/stellarr-desktop.exe -ArgumentList '--smoke-test' -Wait -PassThru).ExitCode
```
