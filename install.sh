#!/bin/sh
# Installs Stellarr with Docker Compose, and updates an installation it made.
#
#   curl -fsSL https://raw.githubusercontent.com/Arkazzae/Stellarr/main/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/Arkazzae/Stellarr/main/install.sh | bash -s -- --yes --domain chat.example.com
#   ./install.sh               in a checkout
#   ./install.sh --build       in a checkout, building the image from it
#
# The installer itself is a program, built from init/installer/ in the repository
# and published in the server registry. This script fetches the one for this
# machine, checks its SHA-256 sum and runs it with the same arguments; --help
# lists them. Where the GitHub CLI is installed and signed in, it checks the
# installer's GitHub release attestation as well, and runs nothing that fails
# it. Without the GitHub CLI it says that the attestation went unchecked and
# carries on; STELLARR_INSTALLER_REQUIRE_ATTESTATION=1 stops there instead.
# In a terminal one line moves while it works, and then names the installer
# and how it was checked; a log gets that line alone.
# STELLARR_INSTALLER_BIN runs an executable already on the host.
# To run from source, use cargo run --locked --manifest-path init/installer/Cargo.toml.
# STELLARR_INSTALLER_VERSION takes the installer of another release, such as
# 1.5.0, in place of the latest one.
#
# It is POSIX sh, for any sh as for bash.

# Everything is in functions, run by the last line: a download cut off before
# it runs nothing.

repo_url=https://github.com/Arkazzae/Stellarr
server_downloads=https://stellarr.online/server-downloads

# Whether messages get glyphs: in a UTF-8 terminal, as the installer decides
# it, or where STELLARR_INSTALLER_UI=terminal says so.
terminal_mode() {
  case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
    *[Uu][Tt][Ff]-8* | *[Uu][Tt][Ff]8*) ;;
    *) return 1 ;;
  esac
  [ "${STELLARR_INSTALLER_UI:-}" = terminal ] ||
    { [ "${STELLARR_INSTALLER_UI:-}" != plain ] && [ -t 2 ] &&
      [ -n "${TERM:-}" ] && [ "$TERM" != dumb ]; }
}

installer_message() {
  if terminal_mode; then
    printf '%s %s\n' "$2" "$3" >&2
  else
    printf '[%s] %s\n' "$1" "$3" >&2
  fi
}

# The colours of the activity line and of the line that ends it, none with
# NO_COLOR or --no-color. The accent is the brand's violet, as the installer
# shows it.
colours() {
  accent='' dim='' reset=''
  for arg in "$@"; do
    [ "$arg" != --no-color ] || return 0
  done
  if ! terminal_mode || [ -n "${NO_COLOR:-}" ]; then
    return 0
  fi
  dim=$(printf '\033[2m') reset=$(printf '\033[0m')
  case "${COLORTERM:-}" in
    truecolor | 24bit) accent=$(printf '\033[38;2;111;101;209m') ;;
    *)
      case "${TERM:-}" in
        *256color*) accent=$(printf '\033[38;5;62m') ;;
        *) accent=$(printf '\033[35m') ;;
      esac
      ;;
  esac
}

# Says what the script does now on a line that a background loop redraws,
# with a twinkle after the label, until activity_end erases it. Only a
# terminal gets it; elsewhere it prints nothing, so a log reads the same on
# every run.
activity() {
  activity_end
  if ! terminal_mode || [ ! -t 2 ]; then
    return 0
  fi
  if [ -z "${tick:-}" ]; then
    tick=1
    if sleep 0.01 2>/dev/null; then tick=0.12; fi
  fi
  printf '\033[?25l' >&2
  (
    frame=0
    # The loop ends with the script, should the script end without a word.
    while kill -0 "$$" 2>/dev/null; do
      case "$frame" in
        0) twinkle='·' ;;
        1 | 5) twinkle='⋆' ;;
        2 | 4) twinkle='✧' ;;
        *) twinkle='✦' ;;
      esac
      printf '\r\033[K📦 %s %s%s%s' "$1" "$accent" "$twinkle" "$reset" >&2
      frame=$(((frame + 1) % 6))
      sleep "$tick"
    done
  ) &
  spinner=$!
  # The traps must never take this loop for the installer.
  spun=$spinner
}

# Stops the activity line's loop and erases the line. An asynchronous loop
# ignores the interrupt, so TERM stops it, on every way out.
activity_end() {
  if [ -n "${spinner:-}" ]; then
    kill "$spinner" 2>/dev/null || :
    wait "$spinner" 2>/dev/null || :
    spinner=''
    printf '\r\033[K\033[?25h' >&2
  fi
}

fail() {
  activity_end
  installer_message error '❌' "$1"
  shift
  if [ "$#" -gt 0 ]; then
    printf '\n' >&2
    printf '%s\n' "$@" >&2
  fi
  exit 1
}

have() { command -v "$1" >/dev/null 2>&1; }

# The target the installer is built for on this machine.
installer_target() {
  os=$(uname -s 2>/dev/null) || os=unknown
  arch=$(uname -m 2>/dev/null) || arch=unknown
  case "$os" in
    Linux) system=unknown-linux-musl ;;
    Darwin) system=apple-darwin ;;
    MINGW* | MSYS* | CYGWIN*) fail "On Windows, run the installer inside WSL 2, with Docker Desktop" ;;
    *) fail "The installer supports Linux and macOS, and this machine runs $os" ;;
  esac
  case "$arch" in
    x86_64 | amd64) cpu=x86_64 ;;
    aarch64 | arm64) cpu=aarch64 ;;
    *)
      fail "There is no Stellarr installer or image for $arch, only for amd64 and arm64"
      ;;
  esac
  target=$cpu-$system
}

# Fetches $1 over HTTPS to $2 and writes the final URL to stdout. curl's
# complaint is kept for release_failed, as the activity line would draw over
# it.
download() {
  if have curl; then
    curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL \
      --connect-timeout 15 --max-time 300 --retry 3 --retry-delay 2 \
      -w '%{url_effective}\n' -o "$2" "$1" 2>"$work/download-errors"
  elif have wget; then
    # Follow redirects ourselves so wget cannot switch to an insecure URL.
    url=$1
    redirects=0
    while [ "$redirects" -le 10 ]; do
      case "$url" in https://*) ;; *) return 1 ;; esac
      if wget -S -T 20 --max-redirect=0 -O "$2" "$url" 2>"$work/response"; then
        printf '%s\n' "$url"
        return 0
      fi
      location=$(awk '
        $1 ~ /^HTTP\// { status = $2; target = "" }
        status ~ /^3[0-9][0-9]$/ && tolower($1) == "location:" { target = $2 }
        END { print target }
      ' "$work/response")
      case "$location" in
        https://*) url=$location ;;
        /*)
          case "$location" in //*) return 1 ;; esac
          origin=${url#https://}
          url=https://${origin%%/*}$location
          ;;
        *) return 1 ;;
      esac
      redirects=$((redirects + 1))
    done
    return 1
  else
    return 1
  fi
}

sha256() {
  if have sha256sum; then
    sha256sum <"$1" | cut -d ' ' -f 1
  elif have shasum; then
    shasum -a 256 <"$1" | cut -d ' ' -f 1
  elif have openssl; then
    openssl dgst -sha256 -r <"$1" | cut -d ' ' -f 1
  else
    return 1
  fi
}

# Whether the GitHub CLI here can check a release attestation: installed, new
# enough for attestation verify --source-ref, and signed in to github.com.
# Otherwise $unverified says what is missing, and $unverified_short says it
# in a few words for the terminal.
can_verify_attestation() {
  if ! have gh; then
    unverified="GitHub CLI (gh) is not installed"
    unverified_short="no gh"
  elif ! gh attestation verify --help 2>/dev/null | grep -q -e '--source-ref'; then
    unverified="this GitHub CLI (gh) is too old for attestation verify --source-ref"
    unverified_short="gh too old"
  elif ! gh auth token --hostname github.com >/dev/null 2>&1; then
    unverified="GitHub CLI (gh) is not signed in to github.com"
    unverified_short="gh not signed in"
  else
    return 0
  fi
  return 1
}

release_failed() {
  problem=$1
  set -- "Check that this machine reaches stellarr.online and the GitHub container registry. Use curl or GNU wget for HTTPS downloads." '' \
    "If no release carries the installer yet, run from a Stellarr checkout with Rust's cargo:" \
    "  cargo run --locked --manifest-path init/installer/Cargo.toml -- --dir . --build"
  if [ -s "$work/download-errors" ]; then
    set -- "$(awk '{ print "    " $0 }' "$work/download-errors")" '' "$@"
  fi
  fail "$problem" "$@"
}

# Fetches the installer for this machine into $work and checks it against
# the sums published with it.
fetch_installer() {
  installer_target
  if ! have curl && ! have wget; then
    fail "Neither curl nor wget is installed" "Install curl or GNU wget and run the installer again."
  fi
  activity 'Getting the installer'
  attested=1
  if ! can_verify_attestation; then
    attested=0
    case "${STELLARR_INSTALLER_REQUIRE_ATTESTATION:-}" in
      '' | 0 | false | no) ;;
      *)
        fail "Could not check the installer's release attestation: $unverified" \
          "Install a current GitHub CLI and run gh auth login, or unset STELLARR_INSTALLER_REQUIRE_ATTESTATION."
        ;;
    esac
  fi
  if [ -n "${STELLARR_INSTALLER_VERSION:-}" ]; then
    tag=v${STELLARR_INSTALLER_VERSION#v}
  else
    download "$server_downloads/latest" "$work/version" >/dev/null ||
      release_failed "Could not find the latest Stellarr release"
    tag=v$(cat "$work/version")
  fi
  case "$tag" in
    v[0-9]*.[0-9]*.[0-9]*) ;;
    *) fail "Invalid Stellarr installer release tag: $tag" ;;
  esac
  case "$tag" in
    *[!A-Za-z0-9.-]*) fail "Invalid Stellarr installer release tag: $tag" ;;
  esac
  base="$server_downloads/${tag#v}"
  name="stellarr-installer-$target"
  if ! download "$base/$name" "$work/$name" >/dev/null ||
    ! download "$base/stellarr-installer.sha256" "$work/sums" >/dev/null; then
    release_failed "Could not download the Stellarr installer for $target from $tag"
  fi
  activity 'Verifying the installer'
  expected=$(awk -v name="$name" '$2 == name || $2 == "*" name { print $1; exit }' "$work/sums")
  actual=$(sha256 "$work/$name") ||
    fail "Neither sha256sum, shasum nor openssl is installed to check the installer" \
      "Install one of them and run the installer again."
  if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
    fail "The downloaded installer does not match its published SHA-256 sum" \
      "Nothing was run. Try again; if it persists, report it at $repo_url/issues"
  fi
  # gh's own report matters only when the check fails.
  if [ "$attested" -eq 1 ] &&
    ! gh attestation verify "$work/$name" --repo Arkazzae/Stellarr \
      --signer-workflow Arkazzae/Stellarr/.github/workflows/release.yml \
      --source-ref "refs/tags/server-$tag" >"$work/attestation" 2>&1; then
    activity_end
    installer_message error '❌' "Could not verify the installer against the GitHub release workflow for server-$tag."
    printf '\n' >&2
    awk '{ print "    " $0 }' "$work/attestation" >&2
    printf '\n%s\n' "Nothing was run. Check gh auth status and try again; if it persists, report it at $repo_url/issues" >&2
    exit 1
  fi
  chmod 700 "$work/$name" || fail "Could not make the verified installer executable"
  installer="$work/$name"
  activity_end
  if [ "$attested" -eq 1 ]; then
    checked="verified against its GitHub release"
    checked_short=$checked
  else
    checked="checksum verified, attestation not checked ($unverified)"
    checked_short="checksum verified, attestation skipped ($unverified_short)"
  fi
  if terminal_mode; then
    printf '📦 Stellarr installer %s %s· %s%s\n' "${tag#v}" "$dim" "$checked_short" "$reset" >&2
  else
    printf '[info] Stellarr installer %s: %s\n' "${tag#v}" "$checked" >&2
  fi
}

# The signal traps call this while the shell is waiting for the installer.
# Until the installer starts, the last process in the background may be the
# activity line's loop, which is no installer to stop.
# shellcheck disable=SC2329
cancel() {
  activity_end
  pid=${child:-$!}
  if [ -n "$pid" ] && [ "$pid" != "${spun:-}" ]; then
    kill -s "$1" "$pid" 2>/dev/null || :
    wait "$pid" 2>/dev/null || :
  fi
  exit "$2"
}

main() {
  # The last line of this file starts main with its input from /dev/null. A
  # download cut off inside that line can still call main, with the pipe as
  # its input, and then it must run nothing. Without /proc, where /dev/stdin
  # leads nowhere, there is no telling, and main runs.
  if [ -e /dev/stdin ] && [ ! /dev/stdin -ef /dev/null ]; then
    fail "The installer was cut off while it downloaded; download it again"
  fi

  # A script run as a file in a checkout names it to the installer, which
  # then uses the checkout's files. One read from a pipe has no directory.
  checkout=''
  if [ -f "$0" ]; then
    case "$0" in */*) dir=${0%/*} ;; *) dir=. ;; esac
    dir=$(cd -P -- "$dir" 2>/dev/null && pwd -P) || dir=''
    if [ -n "$dir" ] && [ -f "$dir/Dockerfile" ] &&
      grep -Eq '^name:[[:space:]]*stellarr[[:space:]]*$' "$dir/docker-compose.yml" 2>/dev/null; then
      checkout=$dir
    fi
  fi

  if [ -n "${STELLARR_INSTALLER_BIN:-}" ]; then
    STELLARR_INSTALLER_CHECKOUT=$checkout
    export STELLARR_INSTALLER_CHECKOUT
    exec "$STELLARR_INSTALLER_BIN" "$@"
  fi

  work=$(mktemp -d "${TMPDIR:-/tmp}/stellarr-installer.XXXXXX") ||
    fail "Could not make a temporary directory for the installer"
  child='' spinner='' spun=''
  trap 'activity_end; rm -rf -- "$work"' EXIT
  trap 'cancel INT 130' INT
  trap 'cancel TERM 143' TERM
  trap 'cancel HUP 129' HUP
  colours "$@"
  fetch_installer

  STELLARR_INSTALLER_CHECKOUT=$checkout "$installer" "$@" </dev/null &
  child=$!
  wait "$child"
  status=$?
  if [ "$status" -eq 126 ]; then
    fail "Could not run the installer from ${TMPDIR:-/tmp}, which may not allow programs" \
      "Set TMPDIR to another directory and run the installer again."
  fi
  exit "$status"
}

main "$@" </dev/null
