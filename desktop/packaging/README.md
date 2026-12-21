# Stellarr Desktop packages

## Install a release

Choose the Linux AppImage, Windows per-user NSIS installer or Windows portable ZIP from the `desktop-v0.3.0` release. All three are x86-64 builds. See the [release notes](../releases/0.3.0.md) for the available features and [client guide](../README.md) for controls, sign-in and optional plaintext storage.

The downloads are **unsigned**. Download `SHA256SUMS` from the same release and compare the file name and SHA-256 digest before running the package. A mismatch means you should stop and check the download. The checksum alone cannot verify who published it.

On Linux you need glibc 2.35 or later, X11 or Wayland, graphics and keyboard support, and the ALSA shared library (`libasound.so.2`). The native file picker uses the XDG desktop portal. Install `xdg-desktop-portal` and the backend for your desktop environment if file selection fails. Drag and drop is also available.

In the download directory, run the following command.

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

After you see `Stellarr-x86_64.AppImage: OK`, make the file executable and launch it.

```sh
chmod +x Stellarr-x86_64.AppImage
./Stellarr-x86_64.AppImage
```

If FUSE is unavailable, run `./Stellarr-x86_64.AppImage --appimage-extract-and-run`.

Windows needs a compatible graphics driver and the x64 Microsoft Visual C++ runtime, including `VCRUNTIME140.dll`. The packages do not ship this DLL. If it is missing, install or repair the x64 Visual C++ Redistributable from Microsoft.

On Windows, compare the PowerShell output with the matching line in `SHA256SUMS`. Substitute `Stellarr-Portable-x64.zip` if you chose the portable archive.

```powershell
Get-FileHash .\Stellarr-Setup-x64.exe -Algorithm SHA256
Get-Content .\SHA256SUMS
```

Run the installer and open Stellarr Desktop from Start, or extract the portable archive and run `stellarr-desktop.exe`. Choose **Demo** to try the client offline.

## Optional video support

Video capture and playback use an external FFmpeg executable with libvpx. It runs locally and can receive camera, screen or decoded call data. Install a trusted build separately. Neither package downloads it. Text, audio and DM encryption do not need FFmpeg.

| Platform | Default paths | Capture support |
| --- | --- | --- |
| Linux | `/usr/bin/ffmpeg`, then `/usr/local/bin/ffmpeg` | V4L2 camera, default `/dev/video0`. The development build supports X11 and the XDG ScreenCast portal on Wayland or X11. |
| Windows | `%ProgramFiles%\ffmpeg\bin\ffmpeg.exe` | Video for Windows index 0, DirectShow for named cameras and GDI for desktop capture. Window selection in the development build requires gdigrab with HWND input. |

Set `STELLARR_FFMPEG` to an absolute executable path before launch to override discovery. The client does not search PATH. To specify a camera, set `STELLARR_CAMERA` to the Linux device path or Windows DirectShow name. Check device permissions and installed capture drivers if video is unavailable.

The [development media guide](../docs/media.md) covers the optional Linux GStreamer and PipeWire packages, Windows capture drivers, system audio, and privacy. These additions require a build from the development branch. The published 0.3.0 packages only support whole-desktop sharing on X11 and Windows.

## Build packages

Run the commands below from `desktop/` on an x86-64 host for the target OS. Output goes to `target/dist/`. Packages use the `ship` profile: one link-time optimised unit for all crates, without symbols. It builds several minutes slower than `--release`, which tests and everyday builds keep. These packages are unsigned. The builds link Opus, SpeexDSP, RNNoise, GTCRN and PFFFT statically. Keep [OPUS.txt](OPUS.txt), [SPEEXDSP.txt](SPEEXDSP.txt), [RNNOISE.txt](RNNOISE.txt), [GTCRN.txt](GTCRN.txt), [PFFFT.txt](PFFFT.txt), [TURN.txt](TURN.txt), [ACCESSKIT.txt](ACCESSKIT.txt), the Outfit license and the project license with the executable. The AppImage places them under `usr/share/doc/stellarr/`. The Windows installer and portable ZIP place them beside the application.

### Linux

The release targets glibc 2.35 or later. CI builds the AppImage on Ubuntu 22.04 and checks the executable with `readelf --version-info` before packaging. The build fails if any required glibc symbol version exceeds 2.35.

Install the C/C++ build tools, CMake, pkg-config, ALSA development files, Bash, curl, file, shasum and squashfs-tools. On Ubuntu 22.04 the additional packages are available with the following command.

```sh
sudo apt-get install build-essential cmake pkg-config libasound2-dev libpulse-dev curl file libdigest-sha-perl squashfs-tools
```

Ordinary Linux builds using pkg-config can depend on the host's `libopus.so.0`. For the AppImage, bypass pkg-config and clear the cached Opus build so CMake compiles the bundled static library. Leave `OPUS_LIB_DIR` and `LIBOPUS_LIB_DIR` unset. CI checks the executable with `readelf -d` and rejects a dynamic Opus dependency.

The script downloads the [AppImage Type 2 runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108) and checks its SHA-256. To package offline, set `APPIMAGE_RUNTIME` to an absolute path to the same runtime.

```sh
export OPUS_NO_PKG=1
export CMAKE_POLICY_VERSION_MINIMUM=3.5
cargo clean -p audiopus_sys --locked
cargo clean -p audiopus_sys --locked --profile ship
cargo build --locked --profile ship -p stellarr-desktop -p stellarr-monitor
bash packaging/appimage.sh
chmod +x target/dist/Stellarr-x86_64.AppImage
target/dist/Stellarr-x86_64.AppImage --smoke-test
```

The script includes the Linux `stellarr-monitor` helper when present next to the executable. CI verifies the packaged helper and its [binding license](PULSE.txt). Only the helper links to system PulseAudio. The main executable can run without it.

Launch without `--smoke-test` to sign in. When FUSE is unavailable, pass `--appimage-extract-and-run` before any application arguments. The AppImage uses the host's glibc, X11 or Wayland libraries, keyboard support and graphics driver. Build on the oldest distribution you intend to support. CI runs the packaged smoke test under Xvfb with Mesa.

### Windows

Install the Visual Studio C++ build tools, Windows SDK, CMake and NSIS 3. Use the x64 MSVC Rust toolchain. The Windows build compiles the bundled Opus sources. With CMake 4 or later set the policy minimum shown below before building. Run in PowerShell.

```powershell
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --locked --profile ship -p stellarr-desktop --features windows-gui
New-Item -ItemType Directory -Force target/dist
Copy-Item target/ship/stellarr-desktop.exe,../LICENSE,../web/public/fonts/OFL.txt,packaging/OPUS.txt,packaging/TURN.txt,packaging/ACCESSKIT.txt,packaging/SONORA.txt,packaging/SPEEXDSP.txt,packaging/RNNOISE.txt,packaging/GTCRN.txt,packaging/PFFFT.txt,packaging/OGG.txt,packaging/SYMPHONIA.txt target/dist
Compress-Archive -Path target/dist/stellarr-desktop.exe,target/dist/LICENSE,target/dist/OFL.txt,target/dist/OPUS.txt,target/dist/TURN.txt,target/dist/ACCESSKIT.txt,target/dist/SONORA.txt,target/dist/SPEEXDSP.txt,target/dist/RNNOISE.txt,target/dist/GTCRN.txt,target/dist/PFFFT.txt,target/dist/OGG.txt,target/dist/SYMPHONIA.txt -DestinationPath target/dist/Stellarr-Portable-x64.zip -Force
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" packaging/windows.nsi
```

Extract `Stellarr-Portable-x64.zip` and run `stellarr-desktop.exe`, or use `Stellarr-Setup-x64.exe`. The installer creates a Start menu shortcut and a per-user installation in `%LOCALAPPDATA%\Programs\Stellarr Desktop`. Remove it through Windows Settings under Apps. CI extracts the installer with 7-Zip, checks that its executable matches the portable build and runs the extracted executable's smoke test with DirectX 12.

To check startup on a Windows desktop with a graphics driver, run the following command and check for exit code 0.

```powershell
(Start-Process target/dist/stellarr-desktop.exe -ArgumentList '--smoke-test' -Wait -PassThru).ExitCode
```


## Release checksums

Copy the three finished packages into one directory. From that directory, generate the checksum file against the exact bytes being released.

```sh
sha256sum Stellarr-x86_64.AppImage Stellarr-Setup-x64.exe Stellarr-Portable-x64.zip > SHA256SUMS
sha256sum --check SHA256SUMS
```

Publish the three packages and `SHA256SUMS` together under `desktop-v0.3.0`. Use the [0.3.0 release notes](../releases/0.3.0.md) for user-facing instructions and known limits.
