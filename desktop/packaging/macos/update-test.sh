#!/usr/bin/env bash
# Lets an older version of the app update itself to the disk image of this
# build and checks what became of it: the new version runs from Applications
# without another word from macOS, the person's files are as they were, a
# version that does not start gives way to the one before, and what is not
# right is refused. Run from desktop/ on a Mac with Apple silicon
# that may be thrown away, as CI does.
#
#   bash packaging/macos/update-test.sh <older> <release>
#
# <older> holds the disk image of version 0.0.1, built with the feature
# `rehearsal`, and in broken/ that of a version 0.0.2 that does not start.
# <release> is what tools/update-rehearsal.mjs made of the new image; its
# `serve` has to run.
set -euo pipefail
older=$1/Stellarr-arm64.dmg
release=$(cd "$2" && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -n 1)
app=/Applications/Stellarr.app
log=$HOME/Library/Logs/stellarr/stellarr.log
data="$HOME/Library/Application Support/stellarr"
work=$(mktemp -d)
trap 'for image in "$work"/*-image; do hdiutil detach -quiet -force "$image" 2>/dev/null || true; done; rm -rf "$work"' EXIT

fail() {
    echo "::error::$*" >&2
    cat "$log" "$data/updates/state.json" >&2 || true
    tail -n 20 "$release/requests.txt" >&2 || true
    pgrep -fl stellarr >&2 || true
    if [[ -n ${GITHUB_ACTIONS:-} ]]; then
        mkdir -p target/failed-start
        screencapture -x target/failed-start/update.png || true
    fi
    exit 1
}
ok() {
    echo "ok: $*"
}
# Waits until the app's log says so, and no longer than until it says since the
# last start that a version came to nothing: no other word follows that one.
said() {
    local over
    for _ in {1..240}; do
        over=$(tail -n "+$from" "$log" 2>/dev/null |
            grep -E 'not for here:|looking for a version:|version [0-9.]+:|did not take over:|is (not )?back$' || true)
        if grep -qsF -- "$1" "$log"; then
            return 0
        fi
        [[ -z $over ]] || break
        sleep 0.5
    done
    fail "the app's log never said: $1"
}
start() {
    from=$(($(wc -l 2>/dev/null < "$log" || echo 0) + 1))
    open -n --env STELLARR_REHEARSAL_PRESS=1 "$1"
}
stop() {
    for _ in {1..100}; do
        pkill -x stellarr-desktop || return 0
        sleep 0.2
    done
    fail 'the app does not end'
}
# The app's folders, with files of which it knows nothing among its own.
begin() {
    rm -rf "$data" "$log" "$release/fault.txt"
    mkdir -p "$data"/{session,e2ee,drafts,voice-participants}
    for file in session/made-up e2ee/made-up drafts/made-up voice-participants/made-up.json made-up-v1.json; do
        head -c 3000 /dev/urandom > "$data/$file"
    done
    (cd "$data" && find . -type f -exec shasum -a 256 {} +) > "$work/kept.txt"
}

for name in older new; do mkdir "$work/$name-image"; done
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/older-image" "$older"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/new-image" "$release/files/Stellarr-arm64.dmg"

[[ ! -e $app ]] || fail "$app is there already"
for fault in byte key; do
    begin
    ditto "$work/older-image/Stellarr.app" "$app"
    echo "$fault" > "$release/fault.txt"
    start "$app"
    case $fault in
    byte) said "version $version: not what the release says it is" ;;
    key) said 'looking for a version: not what the release says it is' ;;
    esac
    pgrep -qx stellarr-desktop || fail 'the older version does not run any more'
    diff -r "$work/older-image/Stellarr.app" "$app" || fail 'the older version is not what it was'
    stop
    ok "$fault: refused, and the older version runs on"
done

begin
start "$work/older-image/Stellarr.app"
said "version $version is out, not for here: the app does not stand in a place of its own"
stop
ok 'an app in its disk image is told to move first'

begin
# A version that ends as soon as it is opened: the one before comes back by
# itself and leaves that one alone from then on.
returned() {
    pgrep -qx stellarr-desktop || fail 'the version before does not run'
    stop
    diff -r "$work/older-image/Stellarr.app" "$app" || fail 'the version before is not what it was'
}
later() {
    sed -i '' -E 's/"looked": [0-9]+/"looked": null/' "$data/updates/state.json"
}
echo broken > "$release/fault.txt"
start "$app"
said 'version 0.0.2 took over from 0.0.1'
said 'version 0.0.2 did not start, 0.0.1 is back'
# macOS opens that one in its own time.
for _ in {1..60}; do
    [[ -z $(sed '1,/0.0.1 is back$/d' "$log" | grep -F 'graphics: ') ]] || break
    sleep 0.5
done
returned
later
start "$app"
said 'version 0.0.2 is out, not for here: it did not start here'
returned
[[ $(grep -c 'version 0.0.2 took over' "$log") == 1 ]] || fail 'the version that does not start was tried again'
ok 'a version that does not start gives way to the one before, once and for all'

rm "$release/fault.txt"
later
start "$app"
said "version $version started"
grep -F version "$log"
diff -r "$work/new-image/Stellarr.app" "$app" || fail 'the app is not the new version'
codesign --verify --deep --strict "$app"
# So Gatekeeper has nothing to ask.
! xattr -r "$app" | grep -F com.apple.quarantine || fail 'the new version is marked as a download'
[[ $(ps -o comm= -p "$(pgrep -nx stellarr-desktop)") == "$app/Contents/MacOS/stellarr-desktop" ]] ||
    fail 'the new version does not run from Applications'
(cd "$data" && shasum -a 256 --quiet --check "$work/kept.txt") || fail "the person's files are not what they were"
[[ $(stat -f %Su "$app") == "$(id -un)" ]] || fail 'the app belongs to somebody else now'
stop
rm -rf "$app"
! grep -q REFUSED "$release/requests.txt" || fail 'a request says more than it should'
ok "$version runs from Applications, with the person's files as they were"
