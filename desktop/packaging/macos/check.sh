#!/usr/bin/env bash
# Checks Stellarr-arm64.dmg as someone who downloaded it meets it: the image
# carries a browser's download mark, and the app in it is looked over and
# started from the mounted image.
#
#   bash packaging/macos/check.sh [image]
#
# Run from desktop/ on a Mac with Apple silicon that may be thrown away, as CI
# does: the app starts for a moment, with its smoke test. When that fails,
# target/failed-start holds what there is to read of it: the app's own words,
# where it hung, macOS's crash report and, from a runner, the screen and the
# app's log.
set -euo pipefail
cd "$(dirname "$0")/../.."
image=${1:-target/dist/Stellarr-arm64.dmg}

fail() {
    echo "::error::$*" >&2
    exit 1
}
ok() {
    echo "ok: $*"
}

tmp=$(mktemp -d)
mount=$tmp/mount
trap 'hdiutil detach -quiet -force "$mount" 2>/dev/null || true; rm -rf "$tmp"' EXIT
cp "$image" "$tmp/Stellarr-arm64.dmg"
xattr -w com.apple.quarantine "0083;$(printf %x "$(date +%s)");Safari;$(uuidgen)" "$tmp/Stellarr-arm64.dmg"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$mount" "$tmp/Stellarr-arm64.dmg"

app=$mount/Stellarr.app
contents=$app/Contents
[[ $(ls "$mount") == $'Applications\nStellarr.app' ]] || fail "the image holds $(ls "$mount")"
[[ $(readlink "$mount/Applications") == /Applications ]] || fail 'the link does not lead to Applications'
ok 'the image holds the app and a link to Applications'

codesign --verify --deep --strict --verbose=2 "$app"
signature=$(codesign --display --verbose=2 "$app" 2>&1)
grep -qx 'Identifier=online.stellarr.Stellarr' <<< "$signature" || fail "the app is signed as another: $signature"
ok 'the signature covers the app and all within it'

value() {
    plutil -extract "$1" raw -o - "$contents/Info.plist"
}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -n 1)
system=$(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = "\(.*\)"$/\1/p' .cargo/config.toml)
[[ $(value CFBundleShortVersionString) == "$version" && $(value CFBundleVersion) == "$version" ]] ||
    fail "Info.plist does not say version $version"
[[ $("$contents/MacOS/stellarr-desktop" --version) == *" $version" ]] || fail "the app does not say version $version"
[[ $(value LSMinimumSystemVersion) == "$system" ]] || fail "Info.plist does not ask for macOS $system"
ok "version $version for macOS $system"
[[ $(cat "$contents/Resources/packaged") == format=macos ]] || fail 'the app does not say what it came in'
texts=$(plutil -convert json -o - "$contents/Info.plist" | grep -oE 'NS[A-Za-z]+UsageDescription' | sort)
[[ $texts == *NSCameraUsageDescription*NSMicrophoneUsageDescription* ]] || fail "Info.plist explains only $texts"
for language in en de pl; do
    translated=$(plutil -convert json -o - "$contents/Resources/$language.lproj/InfoPlist.strings" |
        grep -oE 'NS[A-Za-z]+UsageDescription' | sort)
    [[ $translated == "$texts" ]] || fail "$language does not explain every permission"
done
ok 'every permission is explained in English, German and Polish'
iconutil --convert iconset --output "$tmp/icon.iconset" "$contents/Resources/$(value CFBundleIconFile).icns"
[[ -f $tmp/icon.iconset/icon_512x512.png ]] || fail 'the icon has no 512 px picture'
ok 'the icon can be read'

# What each file links to must come with macOS or with the app, for Apple
# silicon and from a macOS no newer than the app asks for.
count=0
while IFS= read -r file; do
    [[ $(file -b "$file") == Mach-O* ]] || continue
    count=$((count + 1))
    name=${file#"$app/"}
    [[ $(lipo -archs "$file") == arm64 ]] || fail "$name is not for Apple silicon alone"
    # A library names itself first.
    foreign=$(otool -L "$file" | tail -n +2 | awk '{ print $1 }' |
        grep -vxF -- "$(otool -D "$file" | tail -n +2)" |
        grep -vE '^(/usr/lib/|/System/Library/|@rpath/|@executable_path/|@loader_path/)' || true)
    [[ -z $foreign ]] || fail "$name links to $foreign"
    needs=$(vtool -show-build "$file" | awk '$1 == "minos" { print $2 }')
    [[ $(printf '%s\n' "$needs" "$system" | sort -V | tail -n 1) == "$system" ]] || fail "$name needs macOS $needs"
done < <(find "$contents" -type f)
(( count > 0 )) || fail 'found no executable'
own=$(otool -L "$contents/MacOS/stellarr-desktop" | tail -n +2)
[[ $own != *@* ]] || fail "the app's own executable links to $own"
ok "$count executables and libraries link to nothing outside macOS and the app"

for text in SONORA SPEEXDSP RNNOISE GTCRN PFFFT OGG SYMPHONIA CSSPARSER OPUS TURN ACCESSKIT TRANSLATE FFMPEG macos/MACOS; do
    cmp "packaging/$text.txt" "$contents/Resources/licences/$(basename "$text").txt"
done
cmp ../LICENSE "$contents/Resources/licences/LICENSE"
cmp ../web/public/fonts/OFL.txt "$contents/Resources/licences/OFL.txt"
engine="$contents/Frameworks/Stellarr Engine.app"
if [[ -d $engine ]]; then
    [[ -s $contents/Resources/licences/CEF-LICENSE.txt && -s $contents/Resources/licences/CHROMIUM-CREDITS.html ]] ||
        fail "the engine's licences are missing"
fi
ok 'the licences are in the app'

# The mark is on the image and, once mounted, on the volume as a whole; the
# files in it show none of their own.
mount | grep -F " on $(cd "$mount" && pwd -P) "
if [[ -f $contents/MacOS/ffmpeg ]]; then
    bash packaging/ffmpeg.sh check "$contents/MacOS/ffmpeg"
    ok 'the FFmpeg in the app does what the app needs of it'
fi
if [[ -d $engine ]]; then
    # An application of its own, with no place in the Dock.
    [[ $(plutil -extract LSUIElement raw -o - "$engine/Contents/Info.plist") == true ]] ||
        fail 'the engine would show in the Dock'
    # The pictures a second it prints mean nothing here: what a job's shell
    # starts on GitHub's Macs has its timers woken late. The same app opened
    # with `open` there gets 60.
    { "$contents/MacOS/stellarr-desktop" --engine-test || true; } | tee "$tmp/engine.txt"
    grep -q '^engine-test OK: .*, sandbox on,' "$tmp/engine.txt" || fail 'the activity engine does not run in its sandbox'
    ok 'the activity engine starts and draws in its sandbox from the mounted image'
fi

left=$PWD/target/failed-start
rm -rf "$left"
mkdir -p "$left"
touch "$tmp/began"
"$contents/MacOS/stellarr-desktop" --smoke-test > "$left/output.txt" 2>&1 &
run=$!
# The app gives up by itself after a minute without frames, unless it is stuck.
for second in {1..90}; do
    kill -0 "$run" 2>/dev/null || break
    # A good start is over by then.
    if (( second == 10 )) && [[ -n ${GITHUB_ACTIONS:-} ]]; then
        screencapture -x "$left/screen.png" || true
    fi
    sleep 1
done
if kill -0 "$run" 2>/dev/null; then
    echo 'The app is stuck; stopped after 90 seconds.' | tee -a "$left/output.txt"
    sample "$run" 3 -file "$left/stuck.txt" > /dev/null 2>&1 || true
    kill -9 "$run" || true
fi
status=0
wait "$run" || status=$?
cat "$left/output.txt"
if (( status != 0 )) || ! grep -q '^smoke-test OK' "$left/output.txt"; then
    # macOS writes the report of a crash a moment after it.
    for _ in {1..20}; do
        (( status > 128 && status != 137 )) || break
        find "$HOME/Library/Logs/DiagnosticReports" /Library/Logs/DiagnosticReports -name 'stellarr-desktop*' \
            -newer "$tmp/began" -exec cp {} "$left/" \; 2>/dev/null || true
        [[ -z $(find "$left" -name 'stellarr-desktop*') ]] || break
        sleep 1
    done
    if [[ -n ${GITHUB_ACTIONS:-} ]]; then
        cp "$HOME/Library/Logs/stellarr/stellarr.log" "$left/" 2>/dev/null || true
    fi
    fail "the smoke test ended with status $status and is no good start; see target/failed-start"
fi
rm -rf "$left"
ok 'the smoke test passes from the mounted image'
