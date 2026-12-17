#!/bin/sh
# Chrome as ../cdp.mjs starts it, plus what a call with a file for a
# microphone needs. call.mjs points STELLARR_CHROMIUM here and sets:
#
#   STELLARR_CALL_CHROME       the Chrome to run
#   STELLARR_CALL_MICROPHONE   the WAV file the fake microphone plays, in a loop
#
# Microphone and camera requests are granted without a prompt, and a request
# to capture the tab itself is granted too; picking any other screen is not
# automated. The flags go in front of the page address cdp.mjs passes last.
set -eu
n=$#
i=0
while [ "$i" -lt "$n" ]; do
  arg=$1
  shift
  if [ "$arg" = "about:blank" ]; then
    set -- "$@" --ignore-certificate-errors --use-fake-device-for-media-stream \
      --auto-accept-camera-and-microphone-capture --auto-accept-this-tab-capture \
      --autoplay-policy=no-user-gesture-required \
      "--use-file-for-fake-audio-capture=${STELLARR_CALL_MICROPHONE}" \
      --disable-features=AudioServiceSandbox
  fi
  set -- "$@" "$arg"
  i=$((i + 1))
done
exec "${STELLARR_CALL_CHROME}" "$@"
