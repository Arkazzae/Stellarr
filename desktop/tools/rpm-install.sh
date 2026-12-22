#!/usr/bin/env bash
# Installs rpm packages with zypper or dnf without waiting on a stalled
# mirror, as apt-install.sh does for Ubuntu. zypper skips a repository it
# cannot read and then finds packages missing, and one that never answers has
# held a job for over 11 minutes.
#
#   bash tools/rpm-install.sh ./stellarr-desktop-0.1.0-1.x86_64.rpm findutils ...
#
# What needs a mirror, reading the repositories and downloading, gets five
# minutes a try and three tries. The rest runs without the network: when the
# packages do not resolve against repositories that were all read, or do not
# install once they are all here, that is their own fault and fails at once.
set -euo pipefail

# Root in a container has no sudo, and needs none.
sudo=()
if (( EUID != 0 )); then
  sudo=(sudo)
fi
# Runs a command for so many seconds at most.
within() {
  "${sudo[@]}" env LC_ALL=C timeout -k 15 "$@"
}
# The same with what is left of this try.
in_try() {
  local left=$((deadline - SECONDS))
  within "$((left > 0 ? left : 1))" "$@"
}

if command -v dnf >/dev/null; then
  tool=dnf
  read_repositories() { in_try dnf -y --refresh makecache; }
  # dnf has no dry run. Told to answer no, it stops with an error of its own
  # once it has resolved everything and asks.
  resolve() {
    local said status=0
    said=$(within 120 dnf -C --assumeno install "$@" 2>&1) || status=$?
    echo "$said"
    (( status == 0 )) || grep -q '^Operation aborted' <<< "$said"
  }
  download() { in_try dnf -y install --downloadonly "$@"; }
  install() { within 300 dnf -y -C install "$@"; }
  # dnf goes through its list of mirrors by itself.
  leave_mirror() { :; }
else
  tool=zypper
  # Left alone, zypper waits three minutes on a silent connection and asks only
  # once. dnf's own limits are already like these.
  printf '%s\n' '[main]' 'download.connect_timeout = 30' \
    'download.transfer_timeout = 30' 'download.max_silent_tries = 3' |
    "${sudo[@]}" tee -a /etc/zypp/zypp.conf > /dev/null
  zypper=(zypper --non-interactive --no-refresh)
  # Leap's repositories come from a service. This fails when any repository
  # cannot be read, where an install only warns.
  read_repositories() { in_try zypper --non-interactive refresh --services; }
  resolve() { within 120 "${zypper[@]}" install --dry-run "$@"; }
  download() { in_try "${zypper[@]}" install --download-only "$@"; }
  install() { within 300 "${zypper[@]}" install "$@"; }
  # openSUSE's addresses pick a mirror for each file and keep picking one that
  # is down. Its own server, behind them, sends nobody on.
  leave_mirror() {
    local file
    for file in /etc/zypp/repos.d/*.repo /usr/share/zypp/local/service/*/repo/repoindex.xml; do
      [[ ! -e $file ]] || "${sudo[@]}" sed -Ei \
        's#//(cdn|download)\.opensuse\.org#//downloadcontent.opensuse.org#' "$file"
    done
  }
fi

for attempt in 1 2 3; do
  deadline=$((SECONDS + 300))
  if ! read_repositories; then
    failed='read every repository'
  elif ! resolve "$@"; then
    echo "::error::$tool read every repository and cannot resolve: $*. The packages are at fault, not a mirror."
    exit 1
  elif ! download "$@"; then
    failed='download every package'
  elif ! install "$@"; then
    echo "::error::$tool has every package and could not install: $*. The packages are at fault, not a mirror."
    exit 1
  else
    exit 0
  fi
  echo "::warning::$tool attempt $attempt of 3 failed: it could not $failed from the mirror."
  if (( attempt < 3 )); then
    leave_mirror
    sleep 15
  fi
done
echo "::error::The mirror is at fault, not the packages: $tool could not $failed in three tries, so it did not install: $*"
exit 1
