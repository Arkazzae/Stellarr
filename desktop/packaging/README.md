# Stellarr Desktop packages

## Install a release

Install the app once by hand; from 0.2.0 on it [brings its new versions itself](https://github.com/Arkazzae/Stellarr/blob/dev/desktop/docs/guide.md#new-versions).

Releases are on the [Releases page](https://github.com/Arkazzae/Stellarr/releases) under `desktop-vX.Y.Z` tags, the first being `desktop-v0.1.0`. Each has a Linux AppImage, a deb for Debian and Ubuntu, an rpm for Fedora and openSUSE, a package for Arch Linux from `desktop-v0.2.0` on, a Windows per-user installer, a Windows portable ZIP, a disk image for macOS from `desktop-v0.1.1` on, the sources of the FFmpeg they carry and of the AppImage's libfuse, and `SHA256SUMS`. The disk image is for Macs with Apple silicon; the other packages are x86-64 builds. The [client guide](https://github.com/Arkazzae/Stellarr/blob/dev/desktop/docs/guide.md) covers sign-in, controls and optional plaintext storage.

The AppImage, the Arch package, the Windows packages and the disk image are **unsigned**. Download `SHA256SUMS` from the same release and compare the file name and SHA-256 digest before running the package. A mismatch means you should stop and check the download. The checksum alone cannot verify who published it. GitHub keeps a record of where each package was built: with the [GitHub CLI](https://cli.github.com/), `gh attestation verify Stellarr-x86_64.AppImage --repo Arkazzae/Stellarr` checks that the file came from this repository's release workflow.

A release made with the Stellarr packages key also carries `stellarr-packages.asc`, the public key, and `SHA256SUMS.asc`, a signature of `SHA256SUMS`, and its rpm is signed. Import the key, check that its fingerprint matches the key committed as `desktop/packaging/linux/stellarr-packages.asc` in this repository, and check the signature before the digests:

```sh
gpg --show-keys stellarr-packages.asc
gpg --import stellarr-packages.asc
gpg --verify SHA256SUMS.asc SHA256SUMS
```

### Servers the client accepts

The client connects to an `https://` server whose certificate comes from a public certificate authority, such as Let's Encrypt, or from an authority the system's certificate store trusts. Any other certificate, such as a self-signed one, stops on **Połączenie nie jest prywatne** with the certificate's SHA-256 fingerprint. Compare it with the one from the server's administrator. **Zaufaj temu certyfikatowi** then trusts it for that address alone, port included. The trusted fingerprints are kept in `%APPDATA%\stellarr\certificates-v1.json` on Windows, `~/Library/Application Support/stellarr/certificates-v1.json` on macOS and `~/.config/stellarr/certificates-v1.json` on Linux, or under `$XDG_CONFIG_HOME` when it is set.

If a trusted address later presents another certificate that no authority vouches for, the client refuses it and shows **Certyfikat serwera się zmienił** with both fingerprints. Its main action is **Zmień adres serwera**. **Zaufaj nowemu certyfikatowi** replaces the trust for that address only; use it after you compare the new fingerprint with the administrator. A quick-start server makes its self-signed certificate again with a new key about once a year and when its address changes, so expect this card then. Both steps go to the log. Pages, the hub and TURN over TLS share the check.

Plain `http://` works only for `localhost` and loopback addresses such as `127.0.0.1`, and only with a server that answers plain HTTP itself, such as a development API. A Stellarr server without a public certificate redirects its HTTP port to HTTPS with a self-signed certificate, so the client shows its fingerprint to trust, as above. A domain name with a public certificate avoids the card and the yearly change.

### Linux

On Linux you need glibc 2.35 or later, X11 or Wayland, graphics and keyboard support, and the ALSA shared library (`libasound.so.2`). Sound goes through PulseAudio or PipeWire's PulseAudio service where `libpulse.so.0` is installed, as on nearly every desktop, and straight to ALSA otherwise. The native file picker uses the XDG desktop portal. Install `xdg-desktop-portal` and the backend for your desktop environment if file selection fails. Drag and drop is also available.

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

### Debian, Ubuntu, Fedora and openSUSE

The deb and the rpm install Stellarr Desktop for every user of the computer, with a menu entry and the `stellarr-desktop` command. CI installs, starts and removes them on Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, Fedora 44 and 45, and openSUSE Tumbleweed and Leap 16.0. Check the file against `SHA256SUMS` as above, then install it with the package manager, which brings the libraries it needs:

```sh
sudo apt install ./stellarr-desktop_0.2.0_amd64.deb        # Debian, Ubuntu
sudo rpm --import stellarr-packages.asc                     # Fedora, openSUSE, once
sudo dnf install ./stellarr-desktop-0.2.0-1.x86_64.rpm      # Fedora
sudo zypper install ./stellarr-desktop-0.2.0-1.x86_64.rpm   # openSUSE
```

A release without `stellarr-packages.asc` has an unsigned rpm. Once its digest matches, install it with `sudo dnf install --nogpgcheck ./…` or `sudo zypper install --allow-unsigned-rpm ./…`.

The app installs its new versions through [`stellarr-install-update`](../crates/updater/src/stellarr-install-update.rs), which the system starts as root once you gave it an administrator's password, and which takes nothing but a newer package with the project's signature. That needs `pkexec` and, in a bare window manager, a polkit agent to ask for the password. A newer package also installs by hand the same way over the old one. On a system that keeps `/usr` from being written to, the app only tells you of a new version and offers its page. It does the same when the package manager refuses a version that the app brought, as it does with the rpm when that version needs a package you do not have. The app's program hands the file to `rpm` alone, because telling `dnf` or `zypper` to do without a packager's signature would mean every package they fetch along with it. `dnf` and `zypper` bring what is missing. `sudo apt purge stellarr-desktop`, `sudo dnf remove stellarr-desktop` or `sudo zypper remove stellarr-desktop` removes it; your settings and keys in your home folder stay.

The app lives in `/usr/lib/stellarr`, with the browser engine for activities and FFmpeg for video beside it. Activities run the engine in its own sandbox, which needs user namespaces. Ubuntu 24.04 and later restrict those with AppArmor, so the package installs a profile, `/etc/apparmor.d/stellarr-engine-helper`, that lets only the engine's helper create them. Older AppArmor, as on Ubuntu 22.04 and Debian 12, cannot read that profile and does not restrict user namespaces, so the package leaves it out there; an upgrade to a newer AppArmor installs it then. The package carries no setuid sandbox helper: where an administrator has turned user namespaces off, activities do not start and YouTube videos open in the browser.

### Arch Linux, Manjaro, EndeavourOS and CachyOS

The Arch package installs the same files in the same places as the deb and the rpm. CI installs, starts, updates and removes it on Arch Linux. Check the file against `SHA256SUMS` as above, bring the system up to date and install it. pacman fetches the libraries it needs and names the optional packages with what each is for:

```sh
sudo pacman -Syu
sudo pacman -U ./stellarr-desktop-0.2.0-1-x86_64.pkg.tar.zst
```

It is in no repository, so `pacman -Syu` brings no new version of the app. The app does that itself, as with the deb and the rpm, and needs the package `polkit` for it, which nearly every desktop has. Four things are different with pacman:

- **A new version that needs a package you do not have** is left to you, and the app opens its page. pacman would fetch that package as it was at your last update, and Arch does not support a system that is updated in part. The two commands above do it right.
- **While pacman is at work** the app waits for up to two minutes and then says that the system is installing something else. If it says so although nothing is, an earlier run was cut off and left `/var/lib/pacman/db.lck`. pacman itself then stops with the same complaint and tells you what to do.
- **Where signatures are required**, with `LocalFileSigLevel = Required` in `/etc/pacman.conf`, pacman refuses this package, whether you install it or the app does: a packager's signature is not part of it. The app then opens its page. Arch's own setting is `Optional`.
- **On SteamOS** use the AppImage. The system keeps `/usr` from being written to, and each of its updates would take the package away again.

Arch's ordinary kernels let the activity engine make its sandbox. `linux-hardened` does not: it allows user namespaces to root alone. The package has no setuid helper to get around that, so activities then say that they could not start, and YouTube videos open in the browser; everything else works. Either allow the namespaces, which gives up a part of what that kernel is there for, or use the AppImage, which runs activities without the sandbox:

```sh
echo kernel.unprivileged_userns_clone=1 | sudo tee /etc/sysctl.d/50-userns.conf
sudo sysctl --system
```

AppArmor is optional on Arch, and the package needs nothing from it. It brings the profile of the engine's helper to `/etc/apparmor.d` all the same, for a system whose administrator restricts user namespaces with AppArmor as Ubuntu does. If you change that file, an update leaves it as you made it and puts its own beside it with the ending `.pacnew`.

`sudo pacman -Rs stellarr-desktop` removes the app and the libraries nothing else needs; your settings and keys in your home folder stay.

### Windows

Windows needs 64-bit Windows 10 version 1903 or later. The app imports the Windows passkey API from `webauthn.dll`, which first shipped in 1903, and Windows loads it before the app starts, so on older versions the app does not start at all. Windows also needs a compatible graphics driver. It does not need the Visual C++ Redistributable: the app carries the C runtime inside its executable, and neither FFmpeg nor any file of the activity engine imports the Visual C++ runtime.

In PowerShell, in the download folder, compare the output with the matching line in `SHA256SUMS`. Substitute `Stellarr-Portable-x64.zip` if you chose the portable archive.

```powershell
Get-FileHash .\Stellarr-Setup-x64.exe -Algorithm SHA256
Get-Content .\SHA256SUMS
```

The packages are not signed, so Microsoft Defender SmartScreen can stop the installer, or `stellarr-desktop.exe` from the portable archive, with **Windows protected your PC**. Run the file only after its digest matches. Then choose **More info**, check that **App** names the file you downloaded and **Publisher** reads **Unknown publisher**, and choose **Run anyway**.

The installer needs no administrator rights. It installs for the current user into `%LOCALAPPDATA%\Programs\Stellarr Desktop` and adds Stellarr Desktop to Start. To install a newer version by hand over it, close the app first; the installer waits for it and asks you to close it if it keeps running. Remove the app through Windows Settings under Apps. The uninstaller keeps your settings in `%APPDATA%\stellarr` and the data in `%LOCALAPPDATA%\stellarr`, including the encryption keys kept on this computer, unless you tick **My settings and encryption keys**. A silent uninstall with `/S` removes them only when you add `/REMOVEDATA`. Removing them also removes the trusted certificates, the language choice and the log.

For the portable archive, extract all files and run `stellarr-desktop.exe`. Its new versions take the place of these files alone; what else is in the folder stays.

A new version takes the old one's place file by file, `stellarr-desktop.exe` last. If the computer goes off meanwhile, the old version undoes it at the next start. Only between the two renames of that last file is there no `stellarr-desktop.exe`: if Stellarr is gone after a power cut, run the installer again, or extract the ZIP into the same folder. Your settings and keys are elsewhere and stay.

Activities run the browser engine in Chromium's sandbox. `stellarr-engine-helper.exe` is CEF's start-up program: it sets the sandbox up and then loads `stellarr-engine-helper.dll` from its own folder, so keep it, that DLL and `chrome_elf.dll` beside `stellarr-desktop.exe`, with the `engine` folder. The processes that run page code have **Untrusted** integrity and a restricted token, and the GPU process has **Low**; the engine's main process and its network process run outside the sandbox, as in Chromium's defaults. To see it, add the **Integrity Level** column in Sysinternals Process Explorer (**View** > **Select Columns**) and expand `stellarr-desktop.exe`: the `stellarr-engine-helper.exe` processes with `--type=renderer` on their command line draw the pages. Task Manager names the engine's processes **CEF Bootstrap Application**. The helper stops at start-up when its full path is 260 characters or longer, so extract the portable archive to a short path.

### macOS

The disk image needs a Mac with Apple silicon and macOS 13 or later. In Terminal, in the download folder, compare the output with the line of `Stellarr-arm64.dmg` in `SHA256SUMS`.

```sh
shasum -a 256 Stellarr-arm64.dmg
grep dmg SHA256SUMS
```

Open the disk image and drag **Stellarr** onto **Applications**. Start it from there, not from the disk image.

The app has no Apple developer's signature, so the first time macOS says that it could not verify it and does not open it. Go on only when the digest matches:

1. Choose **Done** in that window, not **Move to Trash**.
2. Open **System Settings** > **Privacy & Security** and scroll down to **Security**.
3. Beside the line that says Stellarr was blocked, choose **Open Anyway**. The button is there for about an hour after you tried to open the app.
4. Confirm with your password or Touch ID, and choose **Open Anyway** once more.

After that Stellarr opens like any other app, also after it brought itself a new version. To put one there by hand, quit Stellarr, drag the new version onto **Applications**, choose **Replace** and open it through **Privacy & Security** again.

macOS cannot tell that a new version comes from the same people as the last one, so it treats it as another app:

- It asks for your login password once, because Stellarr wants to read its key in your keychain. Choose **Always Allow**. If you refuse, you have to sign in again, and to enter your recovery code for encrypted conversations.
- It asks again for the microphone, the camera and the screen. If the screen stays black or a camera is refused although Stellarr is switched on in **Privacy & Security**, take Stellarr off that list with **−** and share again.

On your own network, macOS 15 and later also asks whether Stellarr may find devices there. Allow it if your server or people you call are on the same network. The answer can be changed in **Privacy & Security** > **Local Network**.

To remove the app, quit it and drag it from **Applications** to the Bin. Your settings and sealed keys stay in `~/Library/Application Support/stellarr` and the log in `~/Library/Logs/stellarr`; delete those folders to remove them too. The key they are sealed with is the item **Stellarr Desktop** in Keychain Access.

## Video support

Every package carries FFmpeg 9.1 for video: `ffmpeg` beside `stellarr-desktop` (in `/usr/lib/stellarr` for the deb, the rpm and the Arch package, in `usr/bin` inside the AppImage, in `Contents/MacOS` inside `Stellarr.app`) and `ffmpeg.exe` beside `stellarr-desktop.exe` in the installer and the portable ZIP. [`ffmpeg.sh`](ffmpeg.sh) builds it from pinned, checksummed sources: LGPL 2.1 or later, linked statically, needing only glibc on Linux and what Windows and macOS bring themselves, without network protocols. It holds what the client uses: libvpx VP8 and VP9 for calls, the capture inputs below, and decoders for videos in messages, which can be WebM, Matroska, MP4, MOV or Ogg with VP8, VP9, AV1, H.264 or Theora pictures and Opus, Vorbis, MP3, FLAC, AAC or PCM sound. It also reads the sound files the client does not decode whole itself, such as HE-AAC and AAC with more than two channels, in M4A or raw. It reads AVIF pictures for a wallpaper. AV1 comes from dav1d, linked in; it makes the executable 2 MB larger, on a Mac 0.8 MB, and a package for Linux or Windows 0.9 MB. It decodes H.264 and AAC but cannot encode them, and has no HEVC. [FFMPEG.txt](FFMPEG.txt) holds its licences, sources and configure lines, and each release carries the sources themselves in `stellarr-desktop-X.Y.Z-ffmpeg-libfuse-sources.tar`.

| Platform | Capture |
| --- | --- |
| Linux | V4L2 cameras, the selected one or else the first listed that takes pictures. Screen capture on X11, and through the XDG ScreenCast portal on Wayland or X11, which also needs GStreamer with its PipeWire plug-in. |
| Windows | DirectShow cameras, the selected one or else the first listed that takes pictures, and GDI for the desktop or one window. |
| macOS | The system's own capture, without FFmpeg: AVFoundation for cameras, ScreenCaptureKit for a display or one window, with the system's sound. |

The client runs the first FFmpeg it finds: the one beside it, then the file `STELLARR_FFMPEG` names, then `/usr/bin/ffmpeg` or `/usr/local/bin/ffmpeg` on Linux, `/usr/local/bin/ffmpeg` or `/opt/homebrew/bin/ffmpeg` on macOS and `%ProgramFiles%\ffmpeg\bin\ffmpeg.exe` on Windows. It does not search PATH. A video in a message that one FFmpeg cannot decode, such as HEVC, is tried with the next, so an FFmpeg of your own adds formats. Calls are tested only with the shipped build. To pick a camera, set `STELLARR_CAMERA` to the Linux device path or the Windows DirectShow name. Check device permissions and capture drivers if video is unavailable.

The [media guide](../docs/media.md) covers the optional Linux GStreamer and PipeWire packages, Windows capture drivers, system audio, and privacy.

## The activity engine

HTML activities and YouTube videos in messages run in a browser engine that every package carries: the [Chromium Embedded Framework](https://github.com/chromiumembedded/cef) (CEF) 158.0.7, which holds Chromium 158.0.8127.108. It comes from the project's own [builds](https://cef-builds.spotifycdn.com/index.html); only the debug information of the Linux libraries is left out. [`engine/cef.json`](engine/cef.json) pins the version, the archives and their digests. The sources are CEF's [commit `8900448`](https://github.com/chromiumembedded/cef/commit/8900448) and Chromium's [tag `158.0.8127.108`](https://chromium.googlesource.com/chromium/src/+/refs/tags/158.0.8127.108).

CEF is under a [BSD licence](https://github.com/chromiumembedded/cef/blob/master/LICENSE.txt), which travels with the packages as `CEF-LICENSE.txt`. `CHROMIUM-CREDITS.html` beside it lists the licences of Chromium and of everything in it. They are in `usr/share/doc/stellarr/` inside the AppImage, with the other licence texts in the deb, the rpm and the Arch package, in `Contents/Resources/licences` inside `Stellarr.app`, and beside the application on Windows.

## Build packages

Run the commands below from `desktop/` on the target OS, on an x86-64 host for Linux and Windows and on Apple silicon for macOS. Output goes to `target/dist/`. rustup uses the Rust release that [`rust-toolchain.toml`](../rust-toolchain.toml) names, as CI does, and installs it on first use. With `SOURCE_DATE_EPOCH` unset, the scripts date every packaged file from the current commit, so the same executables give the same packages. Packages use the `ship` profile: one link-time optimised unit for all crates, without symbols. It builds several minutes slower than `--release`, which tests and everyday builds keep. These packages are unsigned.

The builds link Opus, SpeexDSP, RNNoise, GTCRN and PFFFT statically, along with Rust crates whose licences ask to travel with the program. Every package carries [OPUS.txt](OPUS.txt), [SPEEXDSP.txt](SPEEXDSP.txt), [RNNOISE.txt](RNNOISE.txt), [GTCRN.txt](GTCRN.txt), [PFFFT.txt](PFFFT.txt), [SONORA.txt](SONORA.txt), [OGG.txt](OGG.txt), [SYMPHONIA.txt](SYMPHONIA.txt), [CSSPARSER.txt](CSSPARSER.txt), [TURN.txt](TURN.txt), [ACCESSKIT.txt](ACCESSKIT.txt), [TRANSLATE.txt](TRANSLATE.txt), [FFMPEG.txt](FFMPEG.txt), the Outfit license (`OFL.txt`) and the project license. The AppImage adds [PULSE.txt](PULSE.txt) for the PulseAudio binding of its `stellarr-monitor` helper and [APPIMAGE.txt](APPIMAGE.txt) for the AppImage runtime it begins with, which has libfuse, under the LGPL, linked in. The AppImage places them under `usr/share/doc/stellarr/`. The Windows installer and portable ZIP place them beside the application. The macOS app has them in `Contents/Resources/licences`, with [MACOS.txt](macos/MACOS.txt) for the crates that tie it to the system.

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
cargo build --locked --profile ship -p stellarr-desktop -p stellarr-monitor -p stellarr-updater
bash packaging/appimage.sh
chmod +x target/dist/Stellarr-x86_64.AppImage
target/dist/Stellarr-x86_64.AppImage --smoke-test
```

Video needs the FFmpeg the packages carry. Build it into `target/ship/`, beside the app, before `appimage.sh` and `linux/packages.sh`; without it both warn and leave video out, and a release fails. Beyond the packages above it needs python3 and xz, and it downloads its sources and checks each against the SHA-256 in the script. When a project's own server does not answer, it takes the same file from a distribution's copy. Build on a glibc 2.35 system such as Ubuntu 22.04, as CI does, so FFmpeg asks for no newer glibc than the app.

```sh
bash packaging/ffmpeg.sh build linux target/ship
bash packaging/ffmpeg.sh check target/ship/ffmpeg
```

`check` runs the executable: its licence, its configuration against FFMPEG.txt, the parts the client needs and none it must not have, and VP8, VP9 and clip round trips. `bash packaging/ffmpeg.sh sources FILE.tar` packs the sources the build downloaded with the script and FFMPEG.txt, as a release carries them. It adds the sources of the AppImage runtime and its libfuse, the only ones it downloads itself. CI does it whenever it builds FFmpeg rather than takes it from the cache.

The script includes the Linux `stellarr-monitor` helper when present next to the executable. CI verifies the packaged helper and its [binding license](PULSE.txt). Only the helper links to system PulseAudio. The main executable loads `libpulse.so.0` when it first needs sound, and runs without it.

Launch without `--smoke-test` to sign in. When FUSE is unavailable, pass `--appimage-extract-and-run` before any application arguments. The AppImage uses the host's glibc, X11 or Wayland libraries, keyboard support and graphics driver. Build on the oldest distribution you intend to support. CI runs the packaged smoke test under Xvfb with Mesa.

The deb, the rpm and the Arch package come from the same files with [`linux/packages.sh`](linux/packages.sh), which drives `dpkg-deb`, `rpmbuild` (on Ubuntu, `sudo apt-get install rpm`) and `makepkg`. The last runs in a fixed image of Arch's, so it needs Docker; without it there is a warning and no Arch package. It takes `stellarr-desktop`, `stellarr-monitor` and `stellarr-install-update` from `target/ship/` and, beside them, `stellarr-engine-helper`, the engine pack in `engine/`, `ffmpeg` and the generated licence texts in `licences/`, and installs them all to `/usr/lib/stellarr`. A missing helper, engine or FFmpeg is a warning too, or an error with `STELLARR_PACKAGES_COMPLETE=1`, as for a release. It refuses a `chrome-sandbox`, any setuid file and any file with debug information.

```sh
bash packaging/linux/packages.sh
```

The script reads what each file links with `readelf` and turns it into the dependencies of the deb and of the Arch package through [`linux/needed.txt`](linux/needed.txt), and into the rpm's library requirements directly; a library missing from that table fails the build. [`linux/relations.txt`](linux/relations.txt) adds what the app opens at run time and what it uses when present. The rpm claims none of the libraries it carries. The AppArmor profile and the scripts that install it only where it parses are in [`linux/apparmor/`](linux/apparmor/); every AppArmor on Arch can read it, so there it is an ordinary file of the package, and [`linux/arch.install`](linux/arch.install) loads it. In CI, [`linux/install-test.sh`](linux/install-test.sh) installs the packages on each system above, checks the files, the profile and every linked library, runs the smoke test as an ordinary user and removes them again. Arch has no versions, so the test takes the packages of the day its image was made from Arch's archive ([`tools/pacman-install.sh`](../tools/pacman-install.sh)). What Arch changed since shows when somebody raises the image in `desktop-packages.yml`: do it with the other images, and with the one `packages.sh` names.

The app knows its package by the file `packaged` beside its executable, `Contents/Resources/packaged` in the bundle on macOS, which each script writes. A build without one says that there is a new version and leaves it to you.

### Windows

Install the Visual Studio C++ build tools, Windows SDK, CMake and NSIS 3. Use the x64 MSVC Rust toolchain. The Windows build compiles the bundled Opus sources. With CMake 4 or later set the policy minimum shown below before building.

FFmpeg for Windows is cross-built on Linux with MinGW-w64 (on Ubuntu 24.04: `gcc-mingw-w64-x86-64-win32 g++-mingw-w64-x86-64-win32 binutils-mingw-w64-x86-64 mingw-w64-x86-64-dev`). `bash packaging/ffmpeg.sh build windows` writes `target/ffmpeg/windows/ffmpeg.exe`; copy it beside `target/ship/stellarr-desktop.exe` before `packaging/windows.ps1`, which packs it with FFMPEG.txt into both packages and warns without it. `bash packaging/ffmpeg.sh check target/ship/ffmpeg.exe` from Git Bash proves it on Windows.

Run in PowerShell.

```powershell
$env:CMAKE_POLICY_VERSION_MINIMUM = "3.5"
cargo build --locked --profile ship -p stellarr-desktop --features windows-gui
cargo build --locked --profile ship -p stellarr-engine-helper
node packaging/engine-pack.mjs windows64 target/ship
packaging/windows.ps1
```

The two middle lines add the activity engine and need Node.js; without them the packages have no engine. [`engine-pack.mjs`](engine-pack.mjs) checks CEF's archive against [`engine/cef.json`](engine/cef.json), unpacks its runtime into `target/ship/engine`, and replaces the built `stellarr-engine-helper.exe` with CEF's `bootstrap.exe` under that name. The built `stellarr_engine_helper.dll` becomes `stellarr-engine-helper.dll` beside it, with CEF's `chrome_elf.dll`. Run it after each build of the helper.

CEF's start-up program loads the helper's DLL and `chrome_elf.dll` only when all three files are unsigned, or all carry valid signatures with the same certificate. A signed release must therefore sign `stellarr-engine-helper.exe`, `stellarr-engine-helper.dll` and `chrome_elf.dll` with one certificate, which means signing CEF's own `chrome_elf.dll` too. `desktop-release.yml` signs no Windows file yet.

Extract `Stellarr-Portable-x64.zip` and run `stellarr-desktop.exe`, or use `Stellarr-Setup-x64.exe`. The installer creates a Start menu shortcut and a per-user installation in `%LOCALAPPDATA%\Programs\Stellarr Desktop`. Remove it through Windows Settings under Apps. CI builds the packages in [`desktop-packages.yml`](../../.github/workflows/desktop-packages.yml). CI builds FFmpeg once per run in [`desktop-ffmpeg.yml`](../../.github/workflows/desktop-ffmpeg.yml), cached by the hash of `ffmpeg.sh`; the tests and every package job for Windows and Linux take it from there, and a release builds it afresh. Before packaging, the job lists the executable's imports with `dumpbin /dependents` and fails if it imports `vcruntime` or `msvcp`. [`.cargo/config.toml`](../.cargo/config.toml) links the C runtime statically; a `RUSTFLAGS` variable replaces that setting, so leave it unset for release builds. After packaging, CI runs `packaging/windows-test.ps1`. The script checks the executable's icon, version and manifest and the ZIP, installs silently, runs the installed app's smoke test with DirectX 12, tries to install while the app runs, unpacks beside it with `/PREPARE` as the app does for its next version, uninstalls with and without `/REMOVEDATA` and runs the smoke test once more on the backend the app picks itself. It installs for the current user, so run it only on a test machine.

With the engine, `windows-test.ps1` also checks that the helper is CEF's bootstrap and that the three helper files in the ZIP and the installation are the ones built. The job then checks that the helper's DLL imports no Visual C++ runtime and starts the engine of the installed app and of the portable ZIP as the app does, in its sandbox. It checks the start and the first picture, that every process that draws a page runs at **Low** or **Untrusted** integrity with a restricted token, and that no engine process outlives a killed app. With the installed app it also runs activities against a disposable instance of the API the workflow builds: the page's bridge to the app, sound, keys with their place and text composition, downloads, and what no page may reach. To run the sandbox tests against a folder of your own:

```powershell
$env:STELLARR_ENGINE_HELPER = "$env:LOCALAPPDATA\Programs\Stellarr Desktop\stellarr-engine-helper.exe"
$env:STELLARR_ENGINE_DIR = "$env:LOCALAPPDATA\Programs\Stellarr Desktop\engine"
cargo test --locked -p stellarr-engine-helper --test boot --test killed_app --test sandbox -- --ignored --nocapture --test-threads=1
```

Add `--test probe --test instance --test input` with `STELLARR_API_BIN` set to the path of a built `stellarr-api.exe` to run the activities too.

To check startup on a Windows desktop with a graphics driver, run the following command and check for exit code 0.

```powershell
(Start-Process target/dist/stellarr-desktop.exe -ArgumentList '--smoke-test' -Wait -PassThru).ExitCode
```

### macOS

Install Xcode's command line tools (`xcode-select --install`), CMake, Node.js and, for the FFmpeg build, pkg-config (Homebrew's `pkgconf`).

```sh
export OPUS_NO_PKG=1
export CMAKE_POLICY_VERSION_MINIMUM=3.5
cargo build --locked --profile ship -p stellarr-desktop
cargo build --locked --profile ship -p stellarr-engine-helper
node packaging/engine-pack.mjs macosarm64 target/ship
bash packaging/ffmpeg.sh build macos target/ship
bash packaging/macos/package.sh
```

[`macos/package.sh`](macos/package.sh) puts `Stellarr.app` together, signs it and writes `target/dist/Stellarr-arm64.dmg`. It takes `ffmpeg` and `Stellarr Engine.app` from `target/ship/` when they are there and warns when they are not; with `STELLARR_PACKAGES_COMPLETE=1`, as for a release, a missing one is an error. The lowest macOS it runs on stands once, in [`.cargo/config.toml`](../.cargo/config.toml). The texts macOS shows when it asks for a permission are in [`macos/Info.plist`](macos/Info.plist) and, in each language, in `macos/*.lproj`. The same files give the same app, but not the same disk image byte for byte: macOS writes the time and a new identifier into each.

The signature is ad hoc: Apple silicon runs nothing without one, and this one names nobody. macOS therefore knows the app by the digest of this very build, so every update is a new app to the keychain and to the permissions. A certificate from Apple would end that, and the way through **Open Anyway** with it.

The activity engine is an application of its own inside the app, `Contents/Frameworks/Stellarr Engine.app`, with no place in the Dock. [`engine-pack.mjs`](engine-pack.mjs) checks CEF's archive against [`engine/cef.json`](engine/cef.json), puts the framework and the built helper into it and signs it from the inside out; `package.sh` copies it as it is and signs only the app around it. CEF starts every process of the engine from that one helper. Each enters Chromium's sandbox before it loads the engine, asks the kernel whether it is in one and ends if it is not, so the engine never runs without its sandbox.

`bash packaging/macos/check.sh` looks the disk image over as a download: with the mark a browser leaves on it, it checks the signature, the version, what each file links to, the texts and licences, and starts the activity engine and the app's smoke test from the mounted image. When the app's start fails, `target/failed-start/` holds what the app wrote, where it hung or macOS's crash report. CI does this in [`desktop-macos-package.yml`](../../.github/workflows/desktop-macos-package.yml) on macOS 26, where it builds FFmpeg and the app, and on macOS 15; there a failed start leaves its files, with a picture of the screen, in the artifact `Failed-start-macos-26` or `Failed-start-macos-15`.

## Rehearse an update

Every run of the package jobs lets an older version update itself to the very packages it built: installed on Windows and from the portable ZIP, as an AppImage, as the deb, the rpm or the Arch package on each system above, and on macOS. The older one is version 0.0.1 of the same code, built with the cargo feature `rehearsal`. It asks a server on its own machine, [`tools/update-rehearsal.mjs`](../tools/update-rehearsal.mjs), trusts a key made in that run and presses its own buttons; all three are written into it when it is compiled. The packages people get are searched for the mark that such a build has. [`linux/update-test.sh`](linux/update-test.sh), [`windows-update-test.ps1`](windows-update-test.ps1) and [`macos/update-test.sh`](macos/update-test.sh) check that the new version runs, that the person's files are as they were, that a version which ends as soon as it is opened gives way to the one before and is not tried again, and that a wrong signature, a changed byte, a download that breaks off, an older version, a full disk, no network and a folder of somebody else's end as they should.

## Release a version

A release goes out under a new `desktop-vX.Y.Z` tag. The first is `desktop-v0.1.0`. Files of a published release are never uploaded again: a fix goes out as a new version under a new tag.

1. Raise `version` in every `desktop/crates/*/Cargo.toml` to `X.Y.Z` and update `Cargo.lock` to match. The Windows executable, the installer and the macOS app take their version from the `stellarr-desktop` crate.
2. Write the release notes in `desktop/releases/X.Y.Z.md`. They become the text of the release, so give links as full URLs at the tag.
3. Push the commit, let CI pass, then tag that commit and push the tag:

   ```sh
   git tag desktop-vX.Y.Z <commit>
   git push origin desktop-vX.Y.Z
   ```

The tag starts [`desktop-release.yml`](../../.github/workflows/desktop-release.yml). It checks that every crate and the notes match the tag, builds and tests the packages from scratch as CI does, signs the rpm when the signing key is set, writes and signs `SHA256SUMS`, records where each package was built, and opens a **draft** release with the six packages, the FFmpeg and libfuse sources, `SHA256SUMS` and, when signed, `SHA256SUMS.asc` and `stellarr-packages.asc`. With [the updates' key](#the-updates-key) there is `stellarr-desktop-update.json` too, by which the apps find the version. **Publishing the draft is what tells them**: within some six hours every running app looks and downloads it. Deleting a release takes the word back for those who do not have it yet. Nothing is public until you read the draft and publish it on the Releases page. The draft is not marked as the latest release, so the server release keeps that label unless you choose otherwise when publishing.

The disk image for macOS is built from the same tag beside them and joins the draft when it is ready, with `SHA256SUMS` and `stellarr-desktop-update.json` written and signed anew. No other package waits for it, because GitHub does not always have a Mac free. [`desktop-macos-again.yml`](../../.github/workflows/desktop-macos-again.yml) asks for one again, six times in all. If the draft still lacks `Stellarr-arm64.dmg` after that, open the tag's run on the Actions tab and choose **Re-run failed jobs**, as often as it takes. That builds the same commit and works until you publish the draft; a published release keeps its files. Before you publish, check that the disk image is in the draft. An app on a Mac is told of no version that came without one.

If the tag already has a release, a draft included, the workflow stops without touching it. To redo a draft that was never published, delete the draft, which leaves the tag, and re-run the tag's workflow run from the Actions tab. A published release stays as it is: raise the versions and tag again.

To check the files of a downloaded release by hand, put the seven packages, the FFmpeg and libfuse sources and `SHA256SUMS` in one directory and run the following command.

```sh
sha256sum --check SHA256SUMS
```

To go through a release without making one, push the commit to `desktop/release-rehearsal`. The same workflow builds every package for the version the crates have and leaves what the draft would hold as artifacts of the run: `rehearsed-release` and, with the disk image, `rehearsed-release-with-macos`. It opens no draft and records nothing.

### The updates' key

An app takes a new version only when a key it was built with signed what the release says of it. The owner of the repository makes that key once, on their own computer, with Node.js and the [GitHub CLI](https://cli.github.com/) signed in as an administrator:

```sh
node desktop/tools/update-key.mjs
```

It says what it will do and asks. Then it makes two keys. The secret half of the first goes straight into the secret `STELLARR_UPDATE_KEY` of the environment `desktop-release`, which it makes and which only runs of `desktop-v*` tags may use. The secret half of the second, the spare, goes to a file in your home folder: put it into a password manager and delete the file. The public halves go to [`crates/updater/keys.txt`](../crates/updater/keys.txt); commit that. Neither secret is shown. Until `keys.txt` has a key, the app does not look for new versions at all.

If the first key is lost or leaks, sign with the spare. This makes a new pair, and signs the next release with the old spare as well, so that the apps out there believe it and get the new keys with it:

```sh
node desktop/tools/update-key.mjs --replace <file with the spare key>
```

Release a version soon after. An app that skips it, because it was not started in all that time, still knows the spare, which signs every release until the next change of keys. Without both keys nobody can be told of a new version any more, and everybody installs the next one by hand.

The signature does not protect from whoever can push a `desktop-v*` tag to the repository: the workflow signs what the tag holds.

### The signing key

The rpm and `SHA256SUMS` are signed with one OpenPGP key, another one than that of the updates, RSA 4096, which the owner makes and keeps. Without it, releases go out unsigned with a warning; with it, a signing failure fails the release. Make it once, on your own computer with GnuPG:

```sh
gpg --quick-generate-key 'Stellarr packages <packages@stellarr.online>' rsa4096 sign 2y
fingerprint=$(gpg --list-secret-keys --with-colons packages@stellarr.online | awk -F: '/^fpr/ { print $10; exit }')
gpg --armor --export "$fingerprint" > desktop/packaging/linux/stellarr-packages.asc
gpg --armor --export-secret-keys "$fingerprint" | gh secret set STELLARR_PACKAGE_SIGNING_KEY --repo Arkazzae/Stellarr
gh secret set STELLARR_PACKAGE_SIGNING_PASSPHRASE --repo Arkazzae/Stellarr
```

GnuPG asks for a passphrase when it makes the key and again when it exports it; the last command asks for the same passphrase to store. Commit `stellarr-packages.asc`: the release workflow then refuses a secret key that is not this one. Publish the fingerprint on stellarr.online too, so users can compare it with a second source.

GnuPG also writes a revocation certificate, `~/.gnupg/openpgp-revocs.d/<fingerprint>.rev`. Keep it, and a copy of the secret key (`gpg --armor --export-secret-keys "$fingerprint"`), offline and apart from each other, for example on a USB stick in a drawer and in a password manager. With the certificate you can withdraw the key if it leaks; without the secret key you cannot sign again.

The key expires after two years. Before then, extend it and update the copies:

```sh
gpg --quick-set-expire "$fingerprint" 2y
gpg --armor --export "$fingerprint" > desktop/packaging/linux/stellarr-packages.asc
gpg --armor --export-secret-keys "$fingerprint" | gh secret set STELLARR_PACKAGE_SIGNING_KEY --repo Arkazzae/Stellarr
```
