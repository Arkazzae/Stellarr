#!/usr/bin/env bash
# Signs the rpms named, then writes SHA256SUMS for the packages in the current
# directory and signs it. desktop-release.yml runs it for the draft and again
# when the disk image joins the draft.
#
#   bash desktop/packaging/sums.sh [rpm...]
#
# STELLARR_PACKAGE_SIGNING_KEY holds the secret key, armored, and
# STELLARR_PACKAGE_SIGNING_PASSPHRASE its passphrase, if it has one. Without a
# key nothing is signed and a warning says so. packaging/README.md tells how
# to make the key.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

fail() {
    echo "::error::$*" >&2
    exit 1
}

fingerprint=
if [[ -n ${STELLARR_PACKAGE_SIGNING_KEY:-} ]]; then
    private=$(mktemp -d)
    trap 'gpgconf --kill gpg-agent || true; rm -rf "$private" || true' EXIT
    export GNUPGHOME=$private/gnupg
    install -d -m 700 "$GNUPGHOME"
    printf '%s\n' "$STELLARR_PACKAGE_SIGNING_KEY" | gpg --batch --import
    mapfile -t keys < <(gpg --list-secret-keys --with-colons | awk -F: '/^sec/ { getline; print $10 }')
    (( ${#keys[@]} == 1 )) || fail "STELLARR_PACKAGE_SIGNING_KEY holds ${#keys[@]} secret keys, not one."
    fingerprint=${keys[0]}
    unlock=()
    if [[ -n ${STELLARR_PACKAGE_SIGNING_PASSPHRASE:-} ]]; then
        (umask 077 && printf '%s' "$STELLARR_PACKAGE_SIGNING_PASSPHRASE" > "$private/passphrase")
        export STELLARR_SIGNING_PASSPHRASE_FILE=$private/passphrase
        unlock=(--pinentry-mode loopback --passphrase-file "$STELLARR_SIGNING_PASSPHRASE_FILE")
    fi
    gpg --armor --export "$fingerprint" > stellarr-packages.asc
    committed=$here/linux/stellarr-packages.asc
    if [[ -f $committed ]]; then
        published=$(gpg --show-keys --with-colons "$committed" | awk -F: '/^fpr/ { print $10; exit }')
        [[ $published == "$fingerprint" ]] ||
            fail "The signing key $fingerprint is not the published key $published."
    fi
    if (( $# )); then
        bash "$here/linux/sign-rpm.sh" "$fingerprint" stellarr-packages.asc "$@"
    fi
elif [[ -f SHA256SUMS.asc ]]; then
    fail 'SHA256SUMS is signed here, and STELLARR_PACKAGE_SIGNING_KEY is not set to sign it anew.'
else
    echo '::warning::STELLARR_PACKAGE_SIGNING_KEY is not set: the rpm and SHA256SUMS go out unsigned.'
fi

files=(Stellarr-x86_64.AppImage Stellarr-Setup-x64.exe Stellarr-Portable-x64.zip
    stellarr-desktop_*_amd64.deb stellarr-desktop-*.x86_64.rpm
    stellarr-desktop-*-x86_64.pkg.tar.zst
    stellarr-desktop-*-ffmpeg-libfuse-sources.tar)
[[ ! -f Stellarr-arm64.dmg ]] || files+=(Stellarr-arm64.dmg)
sha256sum "${files[@]}" > SHA256SUMS
sha256sum --check SHA256SUMS
cat SHA256SUMS
if [[ -n $fingerprint ]]; then
    gpg --batch --yes "${unlock[@]}" --local-user "$fingerprint" --armor --detach-sign SHA256SUMS
    # Check it as a user would, with the published key alone.
    gpg --dearmor < stellarr-packages.asc > "$private/stellarr-packages.gpg"
    gpgv --keyring "$private/stellarr-packages.gpg" SHA256SUMS.asc SHA256SUMS
    echo "Signed with $fingerprint." >> "${GITHUB_STEP_SUMMARY:-/dev/stdout}"
fi
