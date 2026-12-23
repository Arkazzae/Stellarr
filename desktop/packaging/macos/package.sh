#!/usr/bin/env bash
# Builds Stellarr.app and Stellarr-arm64.dmg, the disk image it comes in, on a
# Mac with Apple silicon.
#
#   bash packaging/macos/package.sh [stage] [out]
#
# stage, by default target/ship, holds stellarr-desktop and, when the build
# has them, ffmpeg and "Stellarr Engine.app" with its licence texts in
# licences/. With STELLARR_PACKAGES_COMPLETE=1, as for a release, one that is
# missing is an error; otherwise a warning. The app keeps ffmpeg beside its
# executable in Contents/MacOS and the engine in Contents/Frameworks, where it
# looks for them.
#
# Everything is signed ad hoc: Apple silicon runs nothing without a signature,
# and this one names nobody. The engine comes signed and is copied as it is.
set -euo pipefail
cd "$(dirname "$0")/../.."
stage=${1:-target/ship}
out=${2:-target/dist}
here=packaging/macos
id=online.stellarr.Stellarr

fail() {
    echo "package.sh: $*" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -n 1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "version $version is not X.Y.Z"
system=$(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = "\(.*\)"$/\1/p' .cargo/config.toml)
[[ $system =~ ^[0-9]+\.[0-9]+$ ]] || fail 'no MACOSX_DEPLOYMENT_TARGET in .cargo/config.toml'
[[ $(lipo -archs "$stage/stellarr-desktop") == arm64 ]] ||
    fail "$stage/stellarr-desktop is not an executable for Apple silicon"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
app=$tmp/image/Stellarr.app
contents=$app/Contents
mkdir -p "$contents/MacOS" "$contents/Resources/licences" "$out"

install -m 755 "$stage/stellarr-desktop" "$contents/MacOS/"
sed -e "s/@VERSION@/$version/" -e "s/@SYSTEM@/$system/" "$here/Info.plist" > "$contents/Info.plist"
plutil -lint -s "$contents/Info.plist"
install -m 644 packaging/icons/stellarr.icns "$contents/Resources/"
# What the app came in, for its updates.
printf 'format=macos\n' > "$contents/Resources/packaged"
for language in "$here"/*.lproj; do
    mkdir "$contents/Resources/$(basename "$language")"
    plutil -lint -s "$language/InfoPlist.strings"
    install -m 644 "$language/InfoPlist.strings" "$contents/Resources/$(basename "$language")/"
done
for text in SONORA SPEEXDSP RNNOISE GTCRN PFFFT OGG SYMPHONIA CSSPARSER OPUS TURN ACCESSKIT TRANSLATE FFMPEG macos/MACOS; do
    install -m 644 "packaging/$text.txt" "$contents/Resources/licences/"
done
install -m 644 ../web/public/fonts/OFL.txt ../LICENSE "$contents/Resources/licences/"

if [[ -f $stage/ffmpeg ]]; then
    install -m 755 "$stage/ffmpeg" "$contents/MacOS/"
elif [[ ${STELLARR_PACKAGES_COMPLETE:-} == 1 ]]; then
    fail "$stage/ffmpeg is missing, and a release needs it"
else
    echo "::warning::The disk image is built without FFmpeg, so it has no video."
fi
if [[ -d "$stage/Stellarr Engine.app" ]]; then
    mkdir "$contents/Frameworks"
    ditto "$stage/Stellarr Engine.app" "$contents/Frameworks/Stellarr Engine.app"
    install -m 644 "$stage/licences/CEF-LICENSE.txt" "$stage/licences/CHROMIUM-CREDITS.html" \
        "$contents/Resources/licences/"
elif [[ ${STELLARR_PACKAGES_COMPLETE:-} == 1 ]]; then
    fail "$stage/Stellarr Engine.app is missing, and a release needs it"
else
    echo "::warning::The disk image is built without the activity engine, so activities do not run."
fi

# From the inside out: the app's signature covers the ones within it.
if [[ -f $contents/MacOS/ffmpeg ]]; then
    codesign --force --sign - --identifier "$id.ffmpeg" "$contents/MacOS/ffmpeg"
fi
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

ln -s /Applications "$tmp/image/Applications"
image=$out/Stellarr-arm64.dmg
# hdiutil now and then finds the volume it has just filled still busy.
for attempt in 1 2 3; do
    if hdiutil create -quiet -ov -volname Stellarr -fs APFS -format ULMO -srcfolder "$tmp/image" "$image"; then
        exit 0
    fi
    echo "hdiutil failed, attempt $attempt of 3" >&2
    sleep 10
done
fail 'hdiutil made no disk image'
