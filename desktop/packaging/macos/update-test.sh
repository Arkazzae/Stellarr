#!/usr/bin/env bash
# Lets an older version of the app update itself to the disk image of this
# build and checks what became of it: the new version runs from Applications
# without another word from macOS, the person's files are as they were, a
# version that does not start gives way to the one before, and what is not
# right is refused. Run from desktop/ on a Mac with Apple silicon that may be
# thrown away, as CI does.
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

# Ends the round, and leaves what is needed to see why.
fail() {
    echo "::error::$round: $*" >&2
    cat "$log" "$data/updates/state.json" >&2 || true
    tail -n 20 "$release/requests.txt" >&2 || true
    pgrep -fl stellarr >&2 || true
    if [[ -n ${GITHUB_ACTIONS:-} ]]; then
        mkdir -p target/failed-start
        screencapture -x "target/failed-start/update-$round.png" || true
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
# The older version in Applications, and the app's folders with files of which
# it knows nothing among its own.
begin() {
    stop
    rm -rf "$app" "$data" "$log" "$release/fault.txt"
    ditto "$work/older-image/Stellarr.app" "$app"
    mkdir -p "$data"/{session,e2ee,drafts,voice-participants}
    for file in session/made-up e2ee/made-up drafts/made-up voice-participants/made-up.json made-up-v1.json; do
        head -c 3000 /dev/urandom > "$data/$file"
    done
    (cd "$data" && find . -type f -exec shasum -a 256 {} +) > "$work/kept.txt"
}
kept() {
    (cd "$data" && shasum -a 256 --quiet --check "$work/kept.txt")
}
is_older() {
    diff -r "$work/older-image/Stellarr.app" "$app" || fail 'the older version is not what it was'
}

refused() {
    begin
    echo "$1" > "$release/fault.txt"
    start "$app"
    said "$2"
    pgrep -qx stellarr-desktop || fail 'the older version does not run any more'
    stop
    is_older
    ok "$1: refused, and the older version runs on"
}
byte() {
    refused byte "version $version: not what the release says it is"
}
key() {
    refused key 'looking for a version: not what the release says it is'
}

image() {
    begin
    start "$work/older-image/Stellarr.app"
    said "version $version is out, not for here: the app does not stand in a place of its own"
    ok 'an app in its disk image is told to move first'
}

# A version that ends as soon as it is opened: the one before comes back by
# itself and leaves that one alone from then on.
broken() {
    begin
    echo broken > "$release/fault.txt"
    start "$app"
    said 'version 0.0.2 took over from 0.0.1'
    said 'version 0.0.2 did not start, 0.0.1 is back'
    # macOS opens that one in its own time.
    for _ in {1..60}; do
        [[ -z $(sed '1,/0.0.1 is back$/d' "$log" | grep -F 'graphics: ') ]] || break
        sleep 0.5
    done
    pgrep -qx stellarr-desktop || fail 'the version before does not run'
    stop
    is_older
    # The next start looks for a version, as one some hours later would.
    sed -i '' -E 's/"looked": [0-9]+/"looked": null/' "$data/updates/state.json"
    start "$app"
    said 'version 0.0.2 is out, not for here: it did not start here'
    pgrep -qx stellarr-desktop || fail 'the version before does not run on'
    stop
    is_older
    [[ $(grep -c 'version 0.0.2 took over' "$log") == 1 ]] || fail 'the version that does not start was tried again'
    kept || fail "the person's files are not what they were"
    ok 'a version that does not start gives way to the one before, once and for all'
}

update() {
    begin
    start "$app"
    said "version $version started"
    grep -F version "$log"
    local wrong=()
    diff -r "$work/new-image/Stellarr.app" "$app" || wrong+=('the app is not the new version')
    codesign --verify --deep --strict "$app" || wrong+=('its signature does not hold')
    # So Gatekeeper has nothing to ask.
    ! xattr -r "$app" | grep -F com.apple.quarantine || wrong+=('it is marked as a download')
    [[ $(ps -o comm= -p "$(pgrep -nx stellarr-desktop)") == "$app/Contents/MacOS/stellarr-desktop" ]] ||
        wrong+=('it does not run from Applications')
    [[ $(stat -f %Su "$app") == "$(id -un)" ]] || wrong+=('it belongs to somebody else')
    kept || wrong+=("the person's files are not what they were")
    (( ${#wrong[@]} == 0 )) || fail "$(printf '%s; ' "${wrong[@]}")"
    ok "$version runs from Applications, with the person's files as they were"
}

round='the images'
[[ ! -e $app ]] || fail "$app is there already"
for name in older new; do mkdir "$work/$name-image"; done
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/older-image" "$older"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/new-image" "$release/files/Stellarr-arm64.dmg"

# Each round starts anew, so one that fails says nothing of the next.
failed=()
for round in byte key image broken update; do
    # Not as a condition, in which bash would go on after an error.
    set +e
    (set -e; "$round")
    code=$?
    set -e
    (( code == 0 )) || failed+=("$round")
done
stop
rm -rf "$app"
# Not one request says more than a plain name.
! grep REFUSED "$release/requests.txt" || failed+=(requests)
if (( ${#failed[@]} > 0 )); then
    echo "::error::These rounds failed: ${failed[*]}" >&2
    exit 1
fi
