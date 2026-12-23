#!/usr/bin/env bash
# Installs Arch packages, by name or from a file, and tells a server at fault
# from a package at fault, as rpm-install.sh does.
#
#   bash tools/pacman-install.sh ./stellarr-desktop-0.2.0-1-x86_64.pkg.tar.zst xorg-server-xvfb ...
#
# Arch has no versions: its mirrors hold what is newest today and nothing else,
# and a package of today does not go with the rest of a system of last month.
# Its images name the day they were made, and Arch's archive keeps what the
# mirrors held on every day. So in such an image the packages come from the
# archive of its own day, and a test finds the same system whenever it runs,
# until somebody takes a newer image. Without an answer from the archive the
# last try takes today's packages, for the whole system.
set -euo pipefail

files=()
names=()
for wanted; do
    case $wanted in
    */*) files+=("$wanted") ;;
    *) names+=("$wanted") ;;
    esac
done

# Root in a container has no sudo, and needs none.
sudo=()
if (( EUID != 0 )); then
    sudo=(sudo)
fi
# A newer pacman cuts the scripts of packages off from the network, which root
# in a container may not do, and then leaves them out with no more than a word.
scripts_run() {
    [[ -e /.dockerenv ]] && grep -q DisableSandboxNetwork /usr/bin/pacman || return 0
    grep -q '^DisableSandboxNetwork' /etc/pacman.conf ||
        "${sudo[@]}" sed -i '/^\[options\]$/a DisableSandboxNetwork' /etc/pacman.conf
}
# Runs pacman for so many seconds at most.
within() {
    scripts_run
    "${sudo[@]}" env LC_ALL=C timeout -k 15 "$1" pacman --noconfirm "${@:2}"
}
servers() {
    echo "Server = $1" | "${sudo[@]}" tee /etc/pacman.d/mirrorlist > /dev/null
}

# IMAGE_VERSION is 20261220.0.641360.
day=$(. /etc/os-release && [[ ${IMAGE_ID:-} == archlinux ]] && sed -E 's/^(....)(..)(..).*/\1\/\2\/\3/' <<< "$IMAGE_VERSION") || day=
if [[ -n $day ]]; then
    servers "https://archive.archlinux.org/repos/$day/\$repo/os/\$arch"
    # The keys that signed those packages end one by one, and the image cannot
    # hear of it when they are prolonged. Files of our own are checked as ever.
    "${sudo[@]}" sed -i '/^\[\(core\|extra\)\]$/a SigLevel = Never' /etc/pacman.conf
fi

for attempt in 1 2 3; do
    if (( attempt == 3 )) && [[ -n $day ]]; then
        echo '::warning::The archive of Arch does not answer: this is tried on the Arch of today.'
        servers "https://geo.mirror.pkgbuild.com/\$repo/os/\$arch"
    fi
    # uu: the system goes back where the image is ahead of the archive.
    if ! within 600 -Syyuu --needed "${names[@]}"; then
        failed='bring the system and its packages'
    elif (( ${#files[@]} == 0 )); then
        exit 0
    elif ! within 60 -U --print "${files[@]}"; then
        echo "::error::pacman read every repository and cannot resolve: ${files[*]}. The packages are at fault, not a server."
        exit 1
    elif ! within 600 -U --downloadonly "${files[@]}"; then
        failed='download every package'
    elif ! within 300 -U "${files[@]}"; then
        echo "::error::pacman has every package and could not install: ${files[*]}. The packages are at fault, not a server."
        exit 1
    else
        exit 0
    fi
    echo "::warning::pacman attempt $attempt of 3 failed: it could not $failed."
    (( attempt == 3 )) || sleep 15
done
echo "::error::The server is at fault, not the packages: pacman could not $failed in three tries, so it did not install: $*"
exit 1
