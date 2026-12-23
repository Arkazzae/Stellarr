#!/usr/bin/env bash
# Package the release binary with the upstream Type 2 runtime.
set -euo pipefail
cd "$(dirname "$0")/.."
binary=${1:-target/ship/stellarr-desktop}
out=${2:-target/dist}
file -L "$binary" | grep -q 'ELF 64-bit.*x86-64' || {
    echo 'Expected a Linux x86-64 executable' >&2
    exit 1
}
# mksquashfs dates the image and every file in it from SOURCE_DATE_EPOCH, so
# the same files give the same AppImage. By default that is the commit's time.
if [[ -z ${SOURCE_DATE_EPOCH:-} ]] && commit=$(git log -1 --format=%ct 2>/dev/null); then
    export SOURCE_DATE_EPOCH=$commit
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [[ -n ${APPIMAGE_RUNTIME:-} ]]; then
    cp "$APPIMAGE_RUNTIME" "$tmp/runtime"
else
    # Another release needs its libraries' versions and licences in
    # APPIMAGE.txt, and its sources in ffmpeg.sh.
    curl -fsSL --retry 3 https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 -o "$tmp/runtime"
fi
(cd "$tmp" && echo '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime' | shasum -a 256 -c -)

app="$tmp/AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/doc/stellarr" "$out"
install -m 755 "$binary" "$app/usr/bin/stellarr-desktop"
monitor="$(dirname "$binary")/stellarr-monitor"
if [[ -f $monitor ]]; then
    install -m 755 "$monitor" "$app/usr/bin/stellarr-monitor"
fi
# The activity engine, when the build has it: the helper and CEF's runtime
# (packaging/engine-pack.mjs) beside the app, the licences with the others.
ship=$(dirname "$binary")
if [[ -f $ship/stellarr-engine-helper && -d $ship/engine ]]; then
    install -m 755 "$ship/stellarr-engine-helper" "$app/usr/bin/stellarr-engine-helper"
    cp -R "$ship/engine" "$app/usr/bin/engine"
    cp "$ship/licences/CEF-LICENSE.txt" "$ship/licences/CHROMIUM-CREDITS.html" "$app/usr/share/doc/stellarr/"
fi
# What the app came in, for its updates; and Chromium's sandbox where the
# system lets the helper make its namespaces, without it where the system
# refuses them.
printf 'format=appimage\nsandbox=try\n' > "$app/usr/bin/packaged"
cp packaging/APPIMAGE.txt packaging/PULSE.txt packaging/SONORA.txt packaging/SPEEXDSP.txt packaging/RNNOISE.txt packaging/GTCRN.txt packaging/PFFFT.txt packaging/OGG.txt packaging/SYMPHONIA.txt packaging/CSSPARSER.txt packaging/OPUS.txt packaging/TURN.txt packaging/ACCESSKIT.txt packaging/TRANSLATE.txt ../web/public/fonts/OFL.txt ../LICENSE "$app/usr/share/doc/stellarr/"
# Video runs FFmpeg from beside the app; packaging/ffmpeg.sh builds it.
ffmpeg="$(dirname "$binary")/ffmpeg"
if [[ -f $ffmpeg ]]; then
    install -m 755 "$ffmpeg" "$app/usr/bin/ffmpeg"
else
    echo "warning: no $ffmpeg, so this AppImage has no video" >&2
fi
cp packaging/FFMPEG.txt "$app/usr/share/doc/stellarr/"
# The app ID names the entry and its icon, and StartupWMClass ties windows of
# that class to the entry.
cp packaging/linux/online.stellarr.Stellarr.desktop "$app/"
cp ../web/public/pwa/icon-512.png "$app/online.stellarr.Stellarr.png"
ln -s online.stellarr.Stellarr.png "$app/.DirIcon"
ln -s usr/bin/stellarr-desktop "$app/AppRun"

mksquashfs "$app" "$tmp/root.squashfs" -noappend -all-root -no-xattrs -comp gzip
image="$out/Stellarr-x86_64.AppImage"
cat "$tmp/runtime" "$tmp/root.squashfs" > "$image"
chmod 755 "$image"
