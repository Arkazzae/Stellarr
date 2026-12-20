# Stellarr Desktop packages

Launch the client and sign in to a Stellarr instance to read and send text messages. The client uses HTTP for history and posting, and WebSocket for live updates. Choose **Demo** to explore offline. The transcript cache stays in memory unless you set `STELLARR_CACHE_DIR`, which stores messages in plaintext. See the [client guide](../README.md) for settings and limitations.

Run the commands below from `desktop/` with stable Rust on an x86-64 host for the target OS. Output goes to `target/dist/`. These packages are unsigned.

## Linux

Install Bash, curl, file, shasum and squashfs-tools. The script downloads the [AppImage Type 2 runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108) and checks its SHA-256. To package offline, set `APPIMAGE_RUNTIME` to an absolute path to the same runtime.

```sh
cargo build --locked --release -p stellarr-desktop
bash packaging/appimage.sh
chmod +x target/dist/Stellarr-x86_64.AppImage
target/dist/Stellarr-x86_64.AppImage --smoke-test
```

Launch without `--smoke-test` to sign in. When FUSE is unavailable, pass `--appimage-extract-and-run` before any application arguments. The AppImage uses the host's glibc, X11 or Wayland libraries, keyboard support and graphics driver. Build on the oldest distribution you intend to support. CI runs the packaged smoke test under Xvfb with Mesa.

## Windows

Install NSIS 3 and run in PowerShell.

```powershell
cargo build --locked --release -p stellarr-desktop --features windows-gui
New-Item -ItemType Directory -Force target/dist
Copy-Item target/release/stellarr-desktop.exe,../LICENSE,../web/public/fonts/OFL.txt target/dist
Compress-Archive -Path target/dist/stellarr-desktop.exe,target/dist/LICENSE,target/dist/OFL.txt -DestinationPath target/dist/Stellarr-Portable-x64.zip -Force
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" packaging/windows.nsi
```

Extract `Stellarr-Portable-x64.zip` and run `stellarr-desktop.exe`, or use `Stellarr-Setup-x64.exe`. The installer creates a Start menu shortcut and a per-user installation in `%LOCALAPPDATA%\Programs\Stellarr Desktop`. Remove it through Windows Settings under Apps. CI extracts the installer with 7-Zip, checks that its executable matches the portable build and runs the extracted executable's smoke test with DirectX 12.

To check startup on a Windows desktop with a graphics driver, run the following command and check for exit code 0.

```powershell
(Start-Process target/dist/stellarr-desktop.exe -ArgumentList '--smoke-test' -Wait -PassThru).ExitCode
```
