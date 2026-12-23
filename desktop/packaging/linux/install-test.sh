#!/usr/bin/env bash
# Installs the deb, the rpm or the Arch package, checks what it put where,
# starts the app once and removes it again, checking that nothing stays behind.
# Runs from desktop/, as root in a container or as a user with sudo on a CI
# machine.
#
#   bash packaging/linux/install-test.sh <package directory>
#
# The directory holds the deb, the Arch package, the rpm signed with a test key
# and that key as test-key.asc. EXPECT_PROFILE=loaded or absent checks the
# AppArmor profile of the engine helper on a machine with AppArmor; containers
# have none.
# VALIDATE_METADATA=1 also checks the installed desktop entry and AppStream
# file with the system's validators. ENGINE_TEST names the engine helper's
# boot test, built elsewhere, to start the installed helper in the sandbox
# the package requires.
# Installing and removing packages changes the system: run it only on a
# throwaway machine.
set -euo pipefail
dir=$(cd "$1" && pwd)
expect_profile=${EXPECT_PROFILE:-}
lib=/usr/lib/stellarr

as_root() {
    if (( EUID == 0 )); then "$@"; else sudo "$@"; fi
}
fail() {
    echo "::error::$*" >&2
    exit 1
}
is_elf() {
    [[ $(head -c 4 "$1" | od -An -tx1 | tr -d ' \n') == 7f454c46 ]]
}

. /etc/os-release
case " $ID ${ID_LIKE:-} " in
    *' debian '* | *' ubuntu '*) format=deb ;;
    *' fedora '* | *' suse '* | *' opensuse '*) format=rpm ;;
    *' arch '*) format=pacman ;;
    *) fail "no package format known for $PRETTY_NAME" ;;
esac
echo "Testing the $format package on $PRETTY_NAME"

# Install the package, with an X server and software rendering for the smoke
# test and a user to run it as.
case $format in
deb)
    deb=$(ls "$dir"/stellarr-desktop_*_amd64.deb)
    extra=()
    [[ ${VALIDATE_METADATA:-} == 1 ]] && extra=(appstream desktop-file-utils)
    bash tools/apt-install.sh "$deb" xvfb mesa-vulkan-drivers libgl1-mesa-dri passwd "${extra[@]}"
    ;;
rpm)
    rpm=$(ls "$dir"/stellarr-desktop-*.x86_64.rpm)
    as_root rpm --import "$dir/test-key.asc"
    rpm -K "$rpm" | tee /dev/stderr | grep -q ': digests signatures OK$' ||
        fail 'the rpm does not carry a good signature by the test key'
    if command -v dnf >/dev/null; then
        bash tools/rpm-install.sh "$rpm" xorg-x11-server-Xvfb mesa-dri-drivers mesa-vulkan-drivers \
            mesa-libEGL shadow-utils util-linux findutils
    else
        bash tools/rpm-install.sh "$rpm" xorg-x11-server-Xvfb Mesa-dri Mesa-libEGL1 \
            libvulkan_lvp shadow util-linux findutils
    fi
    ;;
pacman)
    package=$(ls "$dir"/stellarr-desktop-*-x86_64.pkg.tar.zst)
    bash tools/pacman-install.sh "$package" xorg-server-xvfb vulkan-swrast shadow util-linux findutils
    # The files are as makepkg wrote them down, with their owners and rights.
    pacman -Qkk stellarr-desktop
    ;;
esac

# The checks below need these; a missing one would pass them unseen.
for tool in find ldd od; do
    command -v "$tool" >/dev/null || fail "$tool is missing on $PRETTY_NAME"
done

# The files.
[[ $(readlink -f /usr/bin/stellarr-desktop) == "$lib/stellarr-desktop" ]] ||
    fail '/usr/bin/stellarr-desktop does not lead to the app'
grep -qx "format=$format" "$lib/packaged" || fail "$lib/packaged does not name the $format"
for file in /usr/share/applications/online.stellarr.Stellarr.desktop \
    /usr/share/metainfo/online.stellarr.Stellarr.metainfo.xml \
    /usr/share/polkit-1/actions/online.stellarr.Stellarr.policy \
    /usr/share/icons/hicolor/scalable/apps/online.stellarr.Stellarr.svg \
    /usr/share/icons/hicolor/256x256/apps/online.stellarr.Stellarr.png; do
    [[ -f $file ]] || fail "$file is missing"
done
found=$(find "$lib" \( -name chrome-sandbox -o -perm /6000 \) -print)
[[ -z $found ]] || fail "$lib holds chrome-sandbox or a setuid or setgid file: $found"
# What runs as root nobody else may change. The folders above are the system's:
# on GitHub's machines everybody can write to /usr/share.
found=$(find "$lib" "$lib/stellarr-install-update" \
    /usr/share/polkit-1/actions/online.stellarr.Stellarr.policy -maxdepth 0 \
    \( ! -user root -o ! -group root -o -perm /022 \) -print)
[[ -z $found ]] || fail "others than root can change $found"
# Every library each executable and library links must be on the system.
files=$(find "$lib" -type f)
missing=0
linked=0
while read -r file; do
    is_elf "$file" || continue
    if out=$(ldd "$file" 2>&1); then
        linked=$((linked + 1))
        if grep 'not found' <<< "$out"; then
            echo "::error::$file links libraries the system lacks"
            missing=1
        fi
    fi
done <<< "$files"
(( missing == 0 )) || exit 1
# At least the app, the monitor and what installs a new version.
(( linked >= 3 )) || fail "ldd read only $linked of the files in $lib"
echo "ldd found every library for $linked files"
if [[ ${VALIDATE_METADATA:-} == 1 ]]; then
    appstreamcli validate --no-net /usr/share/metainfo/online.stellarr.Stellarr.metainfo.xml
    desktop-file-validate /usr/share/applications/online.stellarr.Stellarr.desktop
fi

# The AppArmor profile goes with the helper, and only where AppArmor 4 is.
profile=/etc/apparmor.d/stellarr-engine-helper
if [[ -f $lib/stellarr-engine-helper ]]; then
    case $expect_profile in
    loaded)
        [[ -f $profile ]] || fail "$profile is missing"
        as_root aa-status | grep -q stellarr-engine-helper || fail 'the profile is not loaded'
        ;;
    absent)
        [[ ! -e $profile ]] || fail "$profile was installed where AppArmor cannot parse it"
        ;;
    esac
fi

# Start the app once, as an ordinary user, on a virtual screen.
run=()
if (( EUID == 0 )); then
    id tester >/dev/null 2>&1 || useradd --create-home tester
    run=(runuser -u tester --)
fi
Xvfb :99 -screen 0 1280x800x24 -nolisten tcp >/tmp/xvfb.log 2>&1 &
xvfb=$!
for _ in $(seq 50); do
    [[ -S /tmp/.X11-unix/X99 ]] && break
    sleep 0.2
done
[[ -S /tmp/.X11-unix/X99 ]] || { cat /tmp/xvfb.log; fail 'Xvfb did not start'; }
status=0
output=$(cd /tmp && "${run[@]}" env DISPLAY=:99 timeout 120 stellarr-desktop --smoke-test 2>&1) || status=$?
kill "$xvfb" 2>/dev/null || true
echo "$output"
(( status == 0 )) && grep -q '^smoke-test OK' <<< "$output" ||
    fail "the installed app's smoke test ended with $status"

# The installed helper, from its real path and so under its profile where
# there is one, in the sandbox the package requires.
if [[ -n ${ENGINE_TEST:-} && -f $lib/stellarr-engine-helper ]]; then
    (cd /tmp && "${run[@]}" env STELLARR_ENGINE_HELPER="$lib/stellarr-engine-helper" \
        STELLARR_ENGINE_DIR="$lib/engine" STELLARR_ENGINE_SANDBOX_EXPECTED=required \
        STELLARR_ENGINE_SWITCHES='ozone-platform=headless;disable-gpu-compositing;enable-unsafe-swiftshader' \
        "$ENGINE_TEST" --ignored --exact a_tried_sandbox_runs_where_the_system_allows_it --nocapture) ||
        fail 'the installed engine helper did not start in its sandbox'
fi

# What installs new versions refuses to start without its two files, and has
# made its folder by then.
code=0
as_root "$lib/stellarr-install-update" /none /none || code=$?
[[ $code == 6 ]] || fail "stellarr-install-update ended with $code without a file to read"
as_root test -f /var/cache/stellarr-update/lock || fail 'stellarr-install-update made no folder'

# Remove it again.
case $format in
deb) as_root env DEBIAN_FRONTEND=noninteractive apt-get purge -y stellarr-desktop ;;
rpm)
    if command -v dnf >/dev/null; then
        as_root dnf -y remove stellarr-desktop
    else
        as_root zypper --non-interactive --no-refresh remove stellarr-desktop
    fi
    ;;
pacman) as_root pacman --noconfirm -Rs stellarr-desktop ;;
esac
for path in "$lib" /usr/share/stellarr /usr/bin/stellarr-desktop "$profile" /var/cache/stellarr-update \
    /usr/share/applications/online.stellarr.Stellarr.desktop \
    /usr/share/polkit-1/actions/online.stellarr.Stellarr.policy; do
    [[ ! -e $path && ! -L $path ]] || fail "$path is still there after removal"
done
if [[ $expect_profile == loaded ]] && as_root aa-status | grep -q stellarr-engine-helper; then
    fail 'the profile is still loaded after removal'
fi
echo "The $format package installs, starts and leaves cleanly on $PRETTY_NAME."
