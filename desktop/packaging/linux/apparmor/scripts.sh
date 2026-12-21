# Installs and removes the AppArmor profile of the engine helper. packages.sh
# copies these functions into the deb's postinst and postrm and the rpm's
# scriptlets, which call them; they run as root under /bin/sh.
#
# The profile needs AppArmor 4 (abi 4.0 and the userns rule). AppArmor 3, on
# Ubuntu 22.04 and Debian 12, cannot parse it, and a profile that does not
# parse fails apparmor.service at boot. AppArmor 3 does not restrict user
# namespaces either, so there the profile is simply left out. A later upgrade
# to AppArmor 4 runs install_profile again through a trigger.

profile_source=/usr/share/stellarr/apparmor/stellarr-engine-helper
profile=/etc/apparmor.d/stellarr-engine-helper

in_chroot() {
    command -v ischroot >/dev/null 2>&1 && ischroot
}

install_profile() {
    command -v apparmor_parser >/dev/null 2>&1 || return 0
    [ -f "$profile_source" ] || return 0
    if ! apparmor_parser --skip-kernel-load --skip-cache --quiet "$profile_source" >/dev/null 2>&1; then
        rm -f "$profile"
        return 0
    fi
    install -m 0644 "$profile_source" "$profile"
    # The administrator turned the profile off.
    [ -e /etc/apparmor.d/disable/stellarr-engine-helper ] && return 0
    # In a chroot or an image build, apparmor.service loads it at boot.
    in_chroot && return 0
    if command -v aa-enabled >/dev/null 2>&1 && ! aa-enabled --quiet 2>/dev/null; then
        return 0
    fi
    apparmor_parser --replace --skip-read-cache --write-cache "$profile" ||
        echo "stellarr-desktop: could not load $profile; activities may not start until the next boot" >&2
    return 0
}

remove_profile() {
    [ -f "$profile" ] || return 0
    if command -v apparmor_parser >/dev/null 2>&1 && ! in_chroot; then
        apparmor_parser --remove "$profile" >/dev/null 2>&1 || true
    fi
    rm -f "$profile" /etc/apparmor.d/cache/stellarr-engine-helper \
        /var/cache/apparmor/*/stellarr-engine-helper
    return 0
}
