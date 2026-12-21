#!/usr/bin/env bash
# Signs rpm files in place with an OpenPGP key from the current GNUPGHOME,
# then checks each signature the way a user's rpm does, against the public
# key file alone.
#
#   bash packaging/linux/sign-rpm.sh <fingerprint> <public key file> <rpm>...
#
# STELLARR_SIGNING_PASSPHRASE_FILE names a file with the key's passphrase,
# when it has one; gpg then reads it instead of asking.
set -euo pipefail
fingerprint=$1
public=$2
shift 2
(( $# )) || { echo 'sign-rpm.sh: no rpm to sign' >&2; exit 1; }
# rpm on Debian and Ubuntu looks for gpg2, which they no longer have.
sign=(--define "__gpg $(command -v gpg)" --define "_gpg_name $fingerprint" --define '_gpg_digest_algo sha256')
if [[ -n ${STELLARR_SIGNING_PASSPHRASE_FILE:-} ]]; then
    sign+=(--define "_gpg_sign_cmd_extra_args --pinentry-mode loopback --passphrase-file $STELLARR_SIGNING_PASSPHRASE_FILE")
fi
rpmsign --addsign "${sign[@]}" "$@"

db=$(mktemp -d)
trap 'rm -rf "$db"' EXIT
rpmkeys --dbpath "$db" --import "$public"
for file in "$@"; do
    result=$(rpmkeys --dbpath "$db" --checksig "$file")
    echo "$result"
    [[ $result == *': digests signatures OK' ]] || {
        echo "sign-rpm.sh: $file does not carry a good signature by $fingerprint" >&2
        exit 1
    }
done
