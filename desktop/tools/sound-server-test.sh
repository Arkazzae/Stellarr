#!/usr/bin/env bash
# Runs the client's sound tests on real sound servers, among made-up speakers
# and microphones that nobody hears: PipeWire answering as PulseAudio, then
# PulseAudio itself, each in a session of its own.
#
#   bash tools/sound-server-test.sh [pipewire | pulseaudio]...
#
# Ubuntu's packages for it: dbus pipewire pipewire-pulse wireplumber
# pulseaudio pulseaudio-utils
set -euo pipefail
self=$(realpath "$0")
cd "$(dirname "$self")/.."

tests() {
    cargo test --locked -p stellarr-client --lib "$1" -- --ignored --test-threads=1 --nocapture "${@:2}"
}
live=voice::audio::pulse::live

# Keeps a server up as a system does: one of the tests stops it.
keep() {
    while :; do
        "$@" 2>> "$XDG_RUNTIME_DIR/server.log" &
        echo $! > "$SOUND_SERVER_PID"
        wait $! || true
        sleep 0.2
    done
}

# Ends a session. The keeper goes first, or it would start the server again;
# the server writes its files as it goes, and they are deleted next.
stop() {
    kill "${parts[@]}" || true
    wait "${parts[@]}" || true
    local server i
    server=$(cat "$SOUND_SERVER_PID")
    kill "$server" || true
    for (( i = 0; i < 50; i++ )); do
        kill -0 "$server" 2> /dev/null || break
        sleep 0.1
    done
}

if [[ ${1:-} == --within ]]; then
    export SOUND_SERVER_PID=$XDG_RUNTIME_DIR/server.pid
    parts=()
    case $2 in
        pipewire)
            pipewire & parts+=($!)
            wireplumber 2> /dev/null & parts+=($!)
            # One of the tests holds it up for a while.
            export SOUND_MANAGER_PID=$!
            keep pipewire-pulse & parts+=($!)
            ;;
        pulseaudio)
            keep pulseaudio --daemonize=no --use-pid-file=no --exit-idle-time=-1 --log-level=error & parts+=($!)
            ;;
    esac
    trap stop EXIT
    for (( i = 0; i < 100; i++ )); do
        pactl info > /dev/null 2>&1 && break
        sleep 0.1
    done
    pactl info | grep '^Server'
    tests "$live" --skip without_a_server || { tail -n 40 "$XDG_RUNTIME_DIR/server.log"; exit 1; }
    exit
fi

(( $# )) || set -- pipewire pulseaudio
unset PULSE_SERVER PIPEWIRE_REMOTE
for server; do
    # Short, as the path of a socket has to be.
    home=$(mktemp -d /tmp/sound.XXXXXX)
    mkdir -m 700 "$home/run"
    export XDG_RUNTIME_DIR=$home/run XDG_CONFIG_HOME=$home/config XDG_STATE_HOME=$home/state
    tests "$live::without_a_server"
    timeout 300 dbus-run-session -- bash "$self" --within "$server"
    rm -rf "$home"
done
