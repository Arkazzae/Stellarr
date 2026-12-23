#!/usr/bin/env bash
# Lets an older version of the app update itself to the packages of this build
# and checks what became of it: the new version runs, the person's files are
# as they were, an AppImage that does not start gives way to the one before,
# and what is not right is refused. Runs from desktop/, as root in a container
# or as a user with sudo on a CI machine.
#
#   bash packaging/linux/update-test.sh appimage <older> <release>
#   bash packaging/linux/update-test.sh package <older> <release>
#
# <older> holds packages of version 0.0.1, built with the feature `rehearsal`,
# and in broken/ an AppImage of a version 0.0.2 that does not start.
# <release> is what tools/update-rehearsal.mjs made of the new packages; its
# `serve` has to run. It installs packages, changes who may do what and starts
# services: run it only on a throwaway machine.
set -euo pipefail
what=$1
older=$(cd "$2" && pwd)
release=$(cd "$3" && pwd)
lib=/usr/lib/stellarr
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -n 1)
work=$(mktemp -d)
chmod 755 "$work"

as_root() {
    if (( EUID == 0 )); then "$@"; else sudo "$@"; fi
}
fail() {
    echo "::error::$*" >&2
    if [[ -n ${home:-} ]]; then
        cat "$home/output.txt" "$(journal)" "$home/.local/share/stellarr/updates/state.json" >&2 || true
    fi
    tail -n 20 "$release/requests.txt" >&2 || true
    exit 1
}
ok() {
    echo "ok: $*"
}
# The app runs as an ordinary person, with nothing of this script's around it.
person=$(id -un)
run=()
if (( EUID == 0 )); then
    person=tester
    id tester >/dev/null 2>&1 || useradd --create-home tester
    run=(runuser -u tester --)
fi

# The app's folders of one round, with files of which it knows nothing among
# its own, as an older or a newer version would leave them.
begin() {
    home=$work/$1
    "${run[@]}" mkdir -p "$home/run" "$home/.config/stellarr/voice-participants" \
        "$home/.local/share/stellarr"/{session,e2ee,drafts}
    "${run[@]}" chmod 700 "$home/run"
    for file in .config/stellarr/voice-participants/made-up.json .config/stellarr/made-up-v1.json \
        .local/share/stellarr/{session,e2ee,drafts}/made-up; do
        head -c 3000 /dev/urandom | "${run[@]}" tee "$home/$file" > /dev/null
    done
    (cd "$home" && find . -type f -exec sha256sum {} +) > "$home.txt"
    rm -f "$release/fault.txt"
}
if (( EUID == 0 )); then chown tester "$work"; fi
journal() {
    echo "$home/.local/state/stellarr/stellarr.log"
}
start() {
    (cd /tmp && exec "${run[@]}" env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$home" SHELL=/bin/sh LANG=C.UTF-8 \
        DISPLAY=:99 XDG_RUNTIME_DIR="$home/run" STELLARR_REHEARSAL_PRESS=1 "$@" \
        >> "$home/output.txt" 2>&1) &
}
# An AppImage runs from where its runtime mounted or unpacked it.
ours='stellarr-desktop|Stellarr\.AppImage|/\.mount_Stell|/appimage_extracted_'
running() {
    pgrep -u "$person" -f "$ours" > /dev/null
}
stop() {
    for _ in $(seq 100); do
        as_root pkill -u "$person" -f "$ours" || return 0
        sleep 0.2
    done
    fail 'the app does not end'
}
# Waits until the app's log says so.
said() {
    for _ in $(seq 300); do
        if grep -qsF -- "$1" "$(journal)"; then
            return 0
        fi
        sleep 0.5
    done
    fail "the app's log never said: $1"
}
kept() {
    (cd "$home" && sha256sum --quiet --check "$home.txt") || fail "the person's files are not what they were"
}
# Lets the next start look for a version, as one some hours later would.
later() {
    sed -i -E 's/"looked": [0-9]+/"looked": null/' "$home/.local/share/stellarr/updates/state.json"
}
# The new version is the app now, and what was the person's still is.
arrived() {
    said "version $version started"
    running || fail 'the new version does not run'
    grep -F version "$(journal)"
    kept
    ok "$1: $version runs, with the person's files as they were"
}

setup=(xvfb mesa-vulkan-drivers libgl1-mesa-dri procps pkexec)
if command -v pacman >/dev/null; then
    setup=(xorg-server-xvfb vulkan-swrast findutils procps-ng util-linux shadow polkit dbus)
elif ! command -v apt-get >/dev/null; then
    setup=(xorg-x11-server-Xvfb findutils procps util-linux)
    if command -v dnf >/dev/null; then
        setup+=(mesa-dri-drivers mesa-vulkan-drivers mesa-libEGL shadow-utils dbus-daemon polkit dejavu-sans-fonts)
    else
        setup+=(Mesa-dri Mesa-libEGL1 libvulkan_lvp shadow dbus-1-daemon pkexec dejavu-fonts)
    fi
fi
screen() {
    Xvfb :99 -screen 0 1280x800x24 -nolisten tcp > /dev/null 2>&1 &
    trap 'kill %1 2>/dev/null || true' EXIT
    for _ in $(seq 50); do
        [[ -S /tmp/.X11-unix/X99 ]] && return 0
        sleep 0.2
    done
    fail 'Xvfb did not start'
}

appimage() {
    # What the app expects of a system with a desktop, and a runner lacks.
    bash tools/apt-install.sh "${setup[@]}" fuse3 libvulkan1 libx11-xcb1 libxcursor1 libxi6 \
        libxrandr2 libxkbcommon-x11-0
    screen
    local new=$release/files/Stellarr-x86_64.AppImage old=$older/Stellarr-x86_64.AppImage
    # The old version in a folder of the person's.
    place() {
        begin "$1"
        app=$home/Apps/Stellarr.AppImage
        mkdir "$home/Apps"
        cp "$old" "$app"
        chmod 750 "$app"
    }
    # What it says when something is wrong, and that nothing came of it.
    refused() {
        said "$2"
        cmp -s "$app" "$old" || fail "$1: the app is not the old one any more"
        running || fail "$1: the app does not run any more"
        ok "$1: refused, and the old version runs on"
    }

    # A version that ends as soon as it is opened: the one before comes back
    # by itself and leaves that one alone from then on.
    place mounted
    echo broken > "$release/fault.txt"
    start "$app"
    said 'version 0.0.2 took over from 0.0.1'
    said 'version 0.0.2 did not start, 0.0.1 is back'
    refused 'a version that does not start' '0.0.1 is back'
    stop
    later
    start "$app"
    refused 'the same version once more' 'version 0.0.2 is out, not for here: it did not start here'
    stop
    [[ $(grep -c 'version 0.0.2 took over' "$(journal)") == 1 ]] || fail 'it was tried again'
    [[ $(ls -A "$home/Apps") == Stellarr.AppImage ]] || fail 'something lies beside the app'
    kept
    # The version after that one is another matter.
    rm "$release/fault.txt"
    later
    start "$app"
    arrived 'the AppImage, mounted'
    cmp "$app" "$new"
    [[ $(stat -c %a "$app") == 750 ]] || fail 'the AppImage does not have its permissions any more'
    stop
    place unpacked
    start APPIMAGE_EXTRACT_AND_RUN=1 "$app"
    arrived 'the AppImage, unpacked to run'
    cmp "$app" "$new"
    stop

    for fault in signature key older byte down; do
        place "$fault"
        echo "$fault" > "$release/fault.txt"
        start "$app"
        case $fault in
        byte) refused "$fault" "version $version: not what the release says it is" ;;
        down) refused "$fault" 'looking for a version: no connection, or it broke off' ;;
        *) refused "$fault" 'looking for a version: not what the release says it is' ;;
        esac
        stop
        [[ $(ls -A "$home/Apps") == Stellarr.AppImage ]] || fail "$fault: something lies beside the app"
    done

    # Half of it came, and the next start asks for the rest.
    place cut
    echo cut > "$release/fault.txt"
    start "$app"
    refused cut "version $version: no connection, or it broke off"
    stop
    rm "$release/fault.txt" "$release/requests.txt"
    start "$app"
    arrived 'the rest of a download that broke off'
    grep -q ' bytes=[1-9]' "$release/requests.txt" || fail 'the download began anew'
    cmp "$app" "$new"
    stop

    begin full
    mkdir "$home/Apps"
    as_root mount -t tmpfs -o "size=$(($(stat -c %s "$old") + 50000000)),uid=$(id -u),mode=755" tmpfs "$home/Apps"
    app=$home/Apps/Stellarr.AppImage
    cp "$old" "$app"
    chmod 750 "$app"
    start "$app"
    refused 'a full disk' "version $version: the disk is full"
    stop
    as_root umount -l "$home/Apps"

    place locked
    chmod 555 "$home/Apps"
    rm "$release/requests.txt"
    start "$app"
    refused 'a folder of somebody else' "version $version is out, not for here: the app's place cannot be written to"
    stop
    ! grep -q AppImage "$release/requests.txt" || fail 'it was downloaded for nothing'
}

package() {
    local format=deb new old
    command -v apt-get >/dev/null || format=rpm
    ! command -v pacman >/dev/null || format=pacman
    # Installs what the rpm asks for. Where it leaves a choice, one of them is
    # in the list above, and dnf looks for files only when it may read more than
    # it has here.
    required() {
        local needs
        mapfile -t needs < <(rpm -qp --nosignature --requires "$1" | grep -vE '^((rpmlib)?\(|/)')
        bash tools/rpm-install.sh "${needs[@]}" "${@:2}"
    }
    case $format in
    deb)
        old=$(ls "$older"/stellarr-desktop_*_amd64.deb)
        new=$release/files/stellarr-desktop_${version}_amd64.deb
        bash tools/apt-install.sh "$old" "${setup[@]}"
        ;;
    rpm)
        old=$(ls "$older"/stellarr-desktop-*.x86_64.rpm)
        new=$release/files/stellarr-desktop-${version}-1.x86_64.rpm
        # What it asks for comes first, because nobody signed this one.
        required "$old" "${setup[@]}"
        as_root rpm --install --nosignature "$old"
        ;;
    pacman)
        old=$(ls "$older"/stellarr-desktop-*-x86_64.pkg.tar.zst)
        new=$release/files/stellarr-desktop-${version}-1-x86_64.pkg.tar.zst
        bash tools/pacman-install.sh "$old" "${setup[@]}"
        ;;
    esac
    installed() {
        case $format in
        deb) dpkg-query -W -f='${Version}' stellarr-desktop ;;
        rpm) rpm -q --queryformat '%{VERSION}' stellarr-desktop ;;
        pacman) pacman -Q stellarr-desktop | sed 's/.* //; s/-1$//' ;;
        esac
    }
    [[ $(installed) == 0.0.1 ]] || fail "the older version installed is $(installed)"

    # What root's program does with what it should not take.
    local program=$lib/stellarr-install-update manifest=$release/files/stellarr-desktop-update.json
    stops() {
        local code=0
        as_root "${@:3}" || code=$?
        [[ $code == "$2" ]] || fail "$1: the program for root ended with $code, not $2"
        [[ $(installed) == 0.0.1 ]] || fail "$1: installed all the same"
        ok "$1: refused by the program for root"
    }
    sed 's/"product"/"produkt"/' "$manifest" > "$work/changed.json"
    cp "$new" "$work/changed"
    printf 'x' | dd of="$work/changed" bs=1 seek=5000000 conv=notrunc status=none
    head -c 5000000 "$new" > "$work/cut"
    stops 'nothing said' 2 "$program"
    stops 'a word too many' 2 "$program" "$manifest" "$new" --force
    stops 'a changed manifest' 3 "$program" "$work/changed.json" "$new"
    stops 'a changed byte' 3 "$program" "$manifest" "$work/changed"
    stops 'half a package' 3 "$program" "$manifest" "$work/cut"
    stops 'an older version' 4 "$program" "$release/older.json" "$new"
    stops 'no package' 6 "$program" "$manifest" "$work/none"
    stops 'a second one at once' 5 flock /var/cache/stellarr-update/lock "$program" "$manifest" "$new"
    as_root mount -t tmpfs -o size=10m,mode=700 tmpfs /var/cache/stellarr-update
    stops 'a full disk' 7 "$program" "$manifest" "$new"
    as_root umount /var/cache/stellarr-update
    if [[ $format == pacman ]]; then
        # Another one is at work and does not end, or ends in time. Then the
        # new version needs more than the older one, which was built without
        # the engine: what pacman could fetch as of the system's last update,
        # or could not even name.
        local lock=/var/lib/pacman/db.lck lists=/var/lib/pacman/sync
        as_root touch "$lock"
        stops 'pacman at work' 5 "$program" "$manifest" "$new"
        (sleep 2 && as_root rm "$lock") &
        stops 'packages the system lacks' 8 "$program" "$manifest" "$new"
        wait $!
        as_root mv "$lists" "$lists.away"
        stops 'packages no list names' 8 "$program" "$manifest" "$new"
        as_root rm -rf "$lists"
        as_root mv "$lists.away" "$lists"
    fi
    [[ $(as_root ls -A /var/cache/stellarr-update) == lock ]] || fail 'the program for root left something'
    local code=0
    "${run[@]}" "$program" "$manifest" "$new" || code=$?
    [[ $code == 2 ]] || fail "the program for root ran for $person"

    screen
    # A container runs no services, and the question needs two.
    if [[ ! -S /run/dbus/system_bus_socket ]]; then
        as_root mkdir -p /run/dbus
        as_root dbus-daemon --system --fork
        for polkitd in /usr/lib/polkit-1/polkitd /usr/libexec/polkit-1/polkitd /usr/libexec/polkitd; do
            [[ ! -x $polkitd ]] || break
        done
        as_root "$polkitd" --no-debug > "$work/polkitd.txt" 2>&1 &
        sleep 2
        kill -0 $! || fail "polkit does not run: $(cat "$work/polkitd.txt")"
    fi
    # Nobody here can be asked for a password, so nothing is installed.
    begin asked
    start stellarr-desktop
    said "version $version: nothing here asks for the password"
    [[ $(installed) == 0.0.1 ]] || fail 'installed without a password'
    ok 'without the password nothing is installed'
    stop

    # In the place of the password: this person may, by the administrator's rule.
    as_root mkdir -p /etc/polkit-1/rules.d /etc/polkit-1/localauthority/50-local.d
    as_root tee /etc/polkit-1/rules.d/00-stellarr-test.rules > /dev/null <<RULE
polkit.addRule(function(action, subject) {
    if (action.id == "online.stellarr.Stellarr.install-update" && subject.user == "$person") return polkit.Result.YES;
});
RULE
    as_root tee /etc/polkit-1/localauthority/50-local.d/stellarr-test.pkla > /dev/null <<RULE
[stellarr-test]
Identity=unix-user:$person
Action=online.stellarr.Stellarr.install-update
ResultAny=yes
ResultInactive=yes
ResultActive=yes
RULE
    as_root chmod 644 /etc/polkit-1/rules.d/00-stellarr-test.rules
    sleep 2
    # Nobody writes to the app's folder, not even root.
    begin fixed
    as_root mount --bind "$lib" "$lib"
    as_root mount -o remount,ro,bind "$lib"
    rm "$release/requests.txt"
    start stellarr-desktop
    said "version $version is out, not for here: the app's place cannot be written to"
    stop
    as_root umount -l "$lib"
    ! grep -E '\.(deb|rpm|zst)' "$release/requests.txt" || fail 'it was downloaded for nothing'
    ok 'a system that is never written to is told of the page at once'
    # What the app does not know of stops the package manager: the person told
    # apt to leave the package as it is, or the new version needs more than the
    # older one, which was built without the engine.
    begin unwilling
    case $format in
    deb) as_root apt-mark hold stellarr-desktop ;;
    rpm) ! as_root rpm --upgrade --nosignature --test "$new" || fail 'the new rpm needs no more than the old one' ;;
    pacman) [[ $(pacman -U --print --print-format=%n "$new") != stellarr-desktop ]] || fail 'the new package needs no more than the old one' ;;
    esac
    start stellarr-desktop
    said "version $version: the package manager would not install it"
    [[ $(installed) == 0.0.1 ]] || fail "the package manager has $(installed) after it failed"
    stop
    case $format in
    deb) as_root apt-mark unhold stellarr-desktop ;;
    rpm) required "$new" ;;
    pacman)
        local needs
        mapfile -t needs < <(bsdtar -xOf "$new" .PKGINFO | sed -n 's/^depend = //p')
        bash tools/pacman-install.sh "${needs[@]}"
        ;;
    esac
    ok 'what the package manager does not take is left to the person'
    if [[ $format == pacman ]]; then
        # Another one starts between the look at the lock and the installing.
        (until pgrep -f 'pacman -U --print' > /dev/null; do :; done && as_root touch "$lock") &
        stops 'pacman at work a moment later' 5 "$program" "$manifest" "$new"
        wait $!
        as_root rm "$lock"
        local conf=/etc/pacman.conf
        as_root sed -i.before '/^LocalFileSigLevel/d; /^\[options\]$/a LocalFileSigLevel = Required' "$conf"
        stops 'an administrator who wants signatures' 8 "$program" "$manifest" "$new"
        as_root mv "$conf.before" "$conf"
        # A hook of the person's own that fails does not make it a failure.
        as_root mkdir -p /etc/pacman.d/hooks
        as_root tee /etc/pacman.d/hooks/stellarr-test.hook > /dev/null <<'HOOK'
[Trigger]
Operation = Upgrade
Type = Package
Target = *
[Action]
When = PostTransaction
Exec = /usr/bin/false
HOOK
    fi

    home=$work/asked
    start stellarr-desktop
    arrived "the $format package"
    [[ $(installed) == "$version"* ]] || fail "the package manager has $(installed)"
    [[ $(as_root ls -A /var/cache/stellarr-update) == lock ]] || fail 'the program for root left the package'
    [[ $format != pacman ]] || grep -q "running 'stellarr-test.hook'" /var/log/pacman.log || fail 'the hook never ran'
    # The old program saw the new one start, and goes.
    lingers() {
        [[ -n $(as_root find /proc/[0-9]*/exe -maxdepth 0 -lname "$lib/*(deleted)" 2>/dev/null) ]]
    }
    for _ in $(seq 50); do
        lingers || break
        sleep 0.2
    done
    ! lingers || fail 'an old program still runs'
    stop
    ok "the $format package went from 0.0.1 to $(installed)"
}

"$what"
! grep -q REFUSED "$release/requests.txt" || fail "a request says more than it should: $(grep REFUSED "$release/requests.txt")"
ok 'no request said more than a plain name'
