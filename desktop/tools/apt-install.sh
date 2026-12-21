#!/usr/bin/env bash
# Installs Ubuntu packages on a CI runner without waiting on a stalled mirror.
# A plain `apt-get update` once sat for 40 minutes on a connection that never
# answered, so every download gets a deadline, each apt-get call gets one
# more, and a failed attempt starts again from the update.
#
#   bash tools/apt-install.sh cmake libasound2-dev ...
set -euo pipefail

# Root in a container has no sudo, and needs none.
sudo=()
if (( EUID != 0 )); then
  sudo=(sudo)
fi
apt=("${sudo[@]}" env DEBIAN_FRONTEND=noninteractive timeout 300 apt-get -q
  -o Acquire::Retries=3
  -o Acquire::http::Timeout=30
  -o Acquire::https::Timeout=30
  -o DPkg::Lock::Timeout=120)

for attempt in 1 2 3; do
  if "${apt[@]}" update && "${apt[@]}" install -y "$@"; then
    exit 0
  fi
  echo "::warning::apt-get attempt $attempt of 3 failed."
  # An install stopped by the deadline can leave packages half configured.
  "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive timeout 120 dpkg --configure -a || true
  sleep 15
done
echo "::error::apt-get could not install: $*"
exit 1
