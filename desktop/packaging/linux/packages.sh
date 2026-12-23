#!/usr/bin/env bash
# Builds the deb, the rpm and the Arch package of Stellarr Desktop with the
# distributions' own tools, dpkg-deb, rpmbuild and makepkg, from the files the
# AppImage carries. makepkg runs in an image of Arch's, for which Docker has to
# be there.
#
#   bash packaging/linux/packages.sh [stage] [out]
#
# stage, by default target/ship, holds stellarr-desktop, stellarr-monitor and
# stellarr-install-update, and beside them stellarr-engine-helper, the engine
# pack in engine/ and ffmpeg, with generated licence texts in licences/.
# Everything installs to /usr/lib/stellarr, beside the app, where the app looks
# for it. With STELLARR_PACKAGES_COMPLETE=1, as for a release, a missing helper,
# engine, FFmpeg or Docker is an error; otherwise a warning. STELLARR_PACKAGE_VERSION
# replaces the version of crates/app/Cargo.toml. The rpm comes out unsigned; see
# packaging/README.md for signing. Files are dated from SOURCE_DATE_EPOCH, by
# default the commit's time, so the same files give the same packages.
set -euo pipefail
cd "$(dirname "$0")/../.."
stage=${1:-target/ship}
out=${2:-target/dist}
here=packaging/linux
id=online.stellarr.Stellarr
name=stellarr-desktop
glibc_floor=2.35
# Fixed, so that the same files give the same package: it lists the versions of
# makepkg and of all that stood around it.
arch_image=archlinux:base-devel-20261220.0.641360@sha256:754e5935939a70ad97ee24578ecab61bd0d04575d9d6ad0a4063bda57c825d36

fail() {
    echo "packages.sh: $*" >&2
    exit 1
}

version=${STELLARR_PACKAGE_VERSION:-$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/app/Cargo.toml | head -n 1)}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(~[0-9A-Za-z.]+)?$ ]] ||
    fail "version $version is not X.Y.Z or X.Y.Z~suffix"
if [[ -z ${SOURCE_DATE_EPOCH:-} ]] && commit=$(git log -1 --format=%ct 2>/dev/null); then
    export SOURCE_DATE_EPOCH=$commit
fi
[[ -n ${SOURCE_DATE_EPOCH:-} ]] || fail 'set SOURCE_DATE_EPOCH outside a git checkout'
export TZ=UTC LC_ALL=C

is_elf() {
    [[ $(head -c 4 "$1" | od -An -tx1 | tr -d ' \n') == 7f454c46 ]]
}

# Inputs.
for file in stellarr-desktop stellarr-monitor stellarr-install-update; do
    [[ -f $stage/$file ]] && is_elf "$stage/$file" || fail "$stage/$file is not a Linux executable"
done
missing=()
[[ -f $stage/stellarr-engine-helper ]] || missing+=(stellarr-engine-helper)
[[ -f $stage/engine/libcef.so ]] || missing+=(engine/libcef.so)
[[ -f $stage/ffmpeg ]] || missing+=(ffmpeg)
if [[ -f $stage/engine/libcef.so ]]; then
    for file in CEF-LICENSE.txt CHROMIUM-CREDITS.html; do
        [[ -f $stage/licences/$file ]] || missing+=("licences/$file")
    done
fi
if [[ -f $stage/ffmpeg && ! -f packaging/FFMPEG.txt ]]; then
    missing+=(packaging/FFMPEG.txt)
fi
for file in "${missing[@]}"; do
    if [[ ${STELLARR_PACKAGES_COMPLETE:-} == 1 ]]; then
        echo "packages.sh: $stage/$file is missing" >&2
    else
        echo "::warning::The packages are built without $file."
    fi
done
if [[ ${STELLARR_PACKAGES_COMPLETE:-} == 1 && ${#missing[@]} -gt 0 ]]; then
    fail 'a release needs every file above'
fi
# The engine's sandbox comes from user namespaces alone. A setuid-root
# chrome-sandbox would be a third-party root program any user can run.
if [[ -d $stage/engine ]] && [[ -n $(find -L "$stage/engine" \( -name chrome-sandbox -o -perm -4000 -o -perm -2000 \) -print -quit) ]]; then
    fail "$stage/engine holds chrome-sandbox or a setuid file; the packages ship none"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

# The tree every package installs, without the documentation and the marker,
# whose places differ.
root=$tmp/root
lib=$root/usr/lib/stellarr
install -d -m 755 "$lib" "$root/usr/bin"
install -m 755 "$stage/stellarr-desktop" "$stage/stellarr-monitor" "$stage/stellarr-install-update" "$lib/"
# The app has a new version of the package installed by that last program,
# which the system runs as root once it was given the password.
install -D -m 644 "$here/$id.policy" "$root/usr/share/polkit-1/actions/$id.policy"
helper=no
if [[ -f $stage/stellarr-engine-helper ]]; then
    helper=yes
    install -m 755 "$stage/stellarr-engine-helper" "$lib/"
    install -D -m 644 "$here/apparmor/stellarr-engine-helper" "$root/usr/share/stellarr/apparmor/stellarr-engine-helper"
fi
if [[ -d $stage/engine ]]; then
    cp -RL "$stage/engine" "$lib/engine"
    find "$lib/engine" -type d -exec chmod 755 {} +
    find "$lib/engine" -type f -exec chmod 644 {} +
fi
if [[ -f $stage/ffmpeg ]]; then
    install -m 755 "$stage/ffmpeg" "$lib/"
fi
ln -s ../lib/stellarr/stellarr-desktop "$root/usr/bin/stellarr-desktop"
install -D -m 644 "$here/$id.desktop" "$root/usr/share/applications/$id.desktop"
icons=$root/usr/share/icons/hicolor
for size in 16 24 32 48 64 128 256; do
    install -D -m 644 "$here/icons/$size.png" "$icons/${size}x$size/apps/$id.png"
done
install -D -m 644 ../web/public/pwa/icon-192.png "$icons/192x192/apps/$id.png"
install -D -m 644 ../web/public/pwa/icon-512.png "$icons/512x512/apps/$id.png"
install -D -m 644 ../website/src/images/logo/tile.svg "$icons/scalable/apps/$id.svg"
install -d -m 755 "$root/usr/share/metainfo"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date -u -d "@$SOURCE_DATE_EPOCH" +%F)/" \
    "$here/$id.metainfo.xml" > "$root/usr/share/metainfo/$id.metainfo.xml"
chmod 644 "$root/usr/share/metainfo/$id.metainfo.xml"

shopt -s nullglob
licences=(../LICENSE ../web/public/fonts/OFL.txt packaging/*.txt "$stage"/licences/*)
shopt -u nullglob

# What the files link: every NEEDED library not inside the package, and for
# glibc the newest symbol version any file asks for.
mapfile -t elves < <(find "$root" -type f | sort | while read -r file; do is_elf "$file" && echo "$file"; done)
inside=$(for file in "${elves[@]}"; do
    basename "$file"
    readelf -d "$file" | sed -n 's/.*(SONAME).*\[\(.*\)\]/\1/p'
done | sort -u)
mapfile -t needed < <(for file in "${elves[@]}"; do
    readelf -d "$file" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'
done | sort -u | comm -23 - <(echo "$inside"))
mapfile -t versions < <(for file in "${elves[@]}"; do
    readelf -V --wide "$file" | awk '/File:/ { lib = $0; sub(/.*File: /, "", lib); sub(/ .*/, "", lib) }
        /Name: GLIBC_[0-9]/ { v = $0; sub(/.*Name: /, "", v); sub(/ .*/, "", v); print lib "\t" v }'
done | sort -u | awk -F '\t' 'NR == FNR { inside[$0] = 1; next } !($1 in inside) { print $1 "(" $2 ")(64bit)" }' <(echo "$inside") -)
# Debug information would multiply the size; CEF's own libcef.so has 1.2 GB.
for file in "${elves[@]}"; do
    if readelf -S --wide "$file" | grep -q ' \.debug_info '; then
        fail "${file#"$root"} carries debug information; strip it first"
    fi
done
glibc=$(printf '%s\n' "${versions[@]}" | sed -n 's/.*(GLIBC_\([0-9.]*\)).*/\1/p' | sort -V | tail -n 1)
[[ -n $glibc ]] || fail 'found no glibc symbol versions'
if [[ $(printf '%s\n%s\n' "$glibc" "$glibc_floor" | sort -V | tail -n 1) != "$glibc_floor" ]]; then
    fail "a file needs glibc $glibc; the packages promise $glibc_floor"
fi

deb_depends=()
arch_depends=()
unknown=()
for soname in "${needed[@]}"; do
    relation=$(awk -F '\t' -v s="$soname" '$1 == s && $2 && $3 { print $2 "\t" $3 }' "$here/needed.txt")
    if [[ -z $relation ]]; then
        unknown+=("$soname")
    else
        deb_depends+=("${relation%$'\t'*}")
        arch_depends+=("${relation#*$'\t'}")
    fi
done
if (( ${#unknown[@]} )); then
    fail "add these libraries to $here/needed.txt: ${unknown[*]}"
fi
relations() {
    grep -v '^#' "$here/relations.txt" | awk -F '\t' -v f="$1" -v c="$2" 'NF && $1 == f { print $c }'
}
mapfile -t extra < <(relations Depends 2)
mapfile -t deb_depends < <(printf '%s\n' "${deb_depends[@]}" "${extra[@]}" | sed "s/^libc6\$/libc6 (>= $glibc)/" | sort -u)
# Of Arch's own rules: a package with icons brings the theme they go into.
mapfile -t extra < <(relations Depends 4 | tr ' ' '\n' && echo hicolor-icon-theme)
mapfile -t arch_depends < <(printf '%s\n' "${arch_depends[@]}" "${extra[@]}" | sed "s/^glibc\$/glibc>=$glibc/" | sort -u)
join() {
    local list='' item
    for item; do
        list+=${list:+, }$item
    done
    echo "$list"
}

# The licence of the whole: the project's, then its parts'. The bundled
# FFmpeg is built without its GPL parts and with dav1d (packaging/FFMPEG.txt).
spdx='MIT AND BSD-3-Clause AND ISC AND OFL-1.1 AND MPL-2.0 AND Apache-2.0 AND Zlib'
if [[ -f $lib/ffmpeg ]]; then
    spdx="$spdx AND LGPL-2.1-or-later AND BSD-2-Clause"
fi

summary='Chat and calls on your Stellarr server'
description='Stellarr Desktop is the native client for Stellarr, a chat platform you
run on your own server: text channels, direct messages with end-to-end
encryption, voice and video calls, and server settings. It draws its own
window; only activities run in a browser engine, which the package carries.'

marker() {
    printf 'format=%s\nsandbox=required\n' "$1" > "$2/usr/lib/stellarr/packaged"
    chmod 644 "$2/usr/lib/stellarr/packaged"
}
date_tree() {
    find "$1" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
}
# The maintainer scripts: the AppArmor functions, then what to run.
script() {
    printf '#!/bin/sh\nset -e\n\n'
    cat "$here/apparmor/scripts.sh"
    printf '\n%s\n' "$1"
}

# The deb, from links to the shared tree, which the engine makes large.
deb=$tmp/deb
cp -al "$root" "$deb"
docs=$deb/usr/share/doc/$name
install -d -m 755 "$docs"
install -m 644 "${licences[@]}" "$docs/"
{
    echo 'Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/'
    echo 'Upstream-Name: Stellarr Desktop'
    echo 'Source: https://github.com/Arkazzae/Stellarr'
    echo
    echo 'Files: *'
    echo 'Copyright: 2026 Arkazzae'
    echo "License: $spdx"
    echo ' The project is under the MIT licence in LICENSE. The libraries and'
    echo ' fonts it carries keep their own licences, each in its own file here:'
    for file in "${licences[@]}"; do
        echo " $(basename "$file")"
    done
} > "$docs/copyright"
chmod 644 "$docs/copyright"
marker deb "$deb"
install -d -m 755 "$deb/DEBIAN"
(cd "$deb" && find . -path ./DEBIAN -prune -o -type f -printf '%P\n' | sort | xargs -d '\n' md5sum) > "$deb/DEBIAN/md5sums"
size=$(du -sk --apparent-size --exclude=DEBIAN "$deb" | cut -f 1)
mapfile -t recommends < <(relations Recommends 2)
mapfile -t suggests < <(relations Suggests 2)
{
    echo "Package: $name"
    echo "Version: $version"
    echo 'Architecture: amd64'
    echo 'Maintainer: Stellarr <packages@stellarr.online>'
    echo "Installed-Size: $size"
    echo "Depends: $(join "${deb_depends[@]}")"
    echo "Recommends: $(join "${recommends[@]}")"
    echo "Suggests: $(join "${suggests[@]}")"
    echo 'Section: net'
    echo 'Priority: optional'
    echo 'Homepage: https://stellarr.online'
    echo "Description: $summary"
    sed 's/^/ /' <<< "$description"
} > "$deb/DEBIAN/control"
# What stellarr-install-update keeps goes with the package, but not on an
# upgrade, when that program may be at work.
script 'case "$1" in
    remove|purge)
        remove_profile
        rm -rf /var/cache/stellarr-update
        ;;
esac' > "$deb/DEBIAN/postrm"
chmod 755 "$deb/DEBIAN/postrm"
if [[ $helper == yes ]]; then
    script 'case "$1" in
    configure|triggered) install_profile ;;
esac' > "$deb/DEBIAN/postinst"
    chmod 755 "$deb/DEBIAN/postinst"
    # A later AppArmor 4 brings abi/4.0, and with it the profile.
    echo 'interest-noawait /etc/apparmor.d/abi' > "$deb/DEBIAN/triggers"
fi
find "$deb/DEBIAN" -type f ! -perm 755 -exec chmod 644 {} +
date_tree "$deb"
deb_file=$out/${name}_${version}_amd64.deb
# xz at level 9: the engine makes up most of the bytes, and level 9 takes
# a few per cent more off it than the default 6 for a minute more.
dpkg-deb --root-owner-group -Zxz -z9 --build "$deb" "$deb_file" >/dev/null
rm -rf "$deb"

# The Arch package. Nothing is built in the image: the PKGBUILD moves a tree of
# links into place, and makepkg, which wants an ordinary user, packs it.
arch_file=
if (( EUID == 0 )) || ! command -v docker > /dev/null; then
    [[ ${STELLARR_PACKAGES_COMPLETE:-} != 1 ]] || fail 'the Arch package needs Docker and a user who is not root'
    echo '::warning::There is no Arch package: it needs Docker and a user who is not root.'
else
    arch=$tmp/arch
    mkdir "$arch"
    cp -al "$root" "$arch/root"
    install -d -m 755 "$arch/root/usr/share/licenses/$name"
    install -m 644 "${licences[@]}" "$arch/root/usr/share/licenses/$name/"
    marker pacman "$arch/root"
    # pacman counts what follows a ~ as newer, and letters as older.
    arch_version=${version/\~/}
    mapfile -t arch_licences < <(sed 's/ AND /\n/g' <<< "$spdx")
    mapfile -t optional < <(awk -F '\t' '!/^#/ && NF && $1 != "Depends" { print $4 ": " $5 }' "$here/relations.txt")
    # A variable of the PKGBUILD that holds a list, one value a line.
    list() {
        printf '%s=(\n' "$1"
        printf '    %s\n' "${@:2}"
        echo ')'
    }
    {
        echo "pkgname=$name"
        echo "pkgver=$arch_version"
        echo 'pkgrel=1'
        echo "pkgdesc=${summary@Q}"
        echo 'arch=(x86_64)'
        echo 'url=https://stellarr.online'
        list license "${arch_licences[@]@Q}"
        list depends "${arch_depends[@]@Q}"
        list optdepends "${optional[@]@Q}"
        # The files go in as they are.
        echo 'options=(!strip !debug !zipman !purge)'
        echo "install=$name.install"
        if [[ $helper == yes ]]; then
            echo 'backup=(etc/apparmor.d/stellarr-engine-helper)'
        fi
        echo 'package() {'
        echo '    mv "$startdir"/root/* "$pkgdir/"'
        echo '}'
    } > "$arch/PKGBUILD"
    cp "$here/arch.install" "$arch/$name.install"
    if [[ $helper == yes ]]; then
        # Every AppArmor that Arch has can read it, so it lies where AppArmor
        # looks, instead of being copied there by a script.
        install -d -m 755 "$arch/root/etc/apparmor.d"
        mv "$arch/root/usr/share/stellarr/apparmor/stellarr-engine-helper" "$arch/root/etc/apparmor.d/"
        rm -r "$arch/root/usr/share/stellarr"
    fi
    # Packed as Arch packs its own, but on a fixed number of threads.
    {
        echo '. /etc/makepkg.conf'
        echo "PACKAGER='Stellarr <packages@stellarr.online>'"
        echo 'COMPRESSZST=(zstd -c -T4 --ultra -20 -)'
    } > "$arch/makepkg.conf"
    for attempt in 1 2 3; do
        docker pull --quiet "$arch_image" && break
        (( attempt < 3 )) || fail "Docker does not get $arch_image"
        sleep 15
    done
    docker run --rm --network none --user "$(id -u):$(id -g)" --env HOME=/tmp --env LC_ALL=C \
        --env SOURCE_DATE_EPOCH --volume "$arch:/arch" --workdir /arch "$arch_image" \
        makepkg --config /arch/makepkg.conf --nodeps
    arch_file=$out/$name-$arch_version-1-x86_64.pkg.tar.zst
    mv "$arch/${arch_file##*/}" "$arch_file"
    rm -rf "$arch"
fi

# The rpm, from the shared tree itself, which %install moves into place.
rpmroot=$tmp/rpmroot
mv "$root" "$rpmroot"
licence_dir=$rpmroot/usr/share/licenses/$name
install -d -m 755 "$licence_dir"
install -m 644 "${licences[@]}" "$licence_dir/"
marker rpm "$rpmroot"
date_tree "$rpmroot"
spec=$tmp/$name.spec
{
    echo "Name: $name"
    echo "Version: $version"
    echo 'Release: 1'
    echo "Summary: $summary"
    echo "License: $spdx"
    echo 'URL: https://stellarr.online'
    # The package names what it needs itself, and claims none of the
    # libraries it carries, so nothing else on the system is ever served
    # by its private copies.
    echo 'AutoReqProv: no'
    for capability in "${needed[@]}"; do
        echo "Requires: $capability()(64bit)"
    done
    for capability in "${versions[@]}"; do
        echo "Requires: $capability"
    done
    relations Depends 3 | sed 's/^/Requires: /'
    relations Recommends 3 | sed 's/^/Recommends: /'
    relations Suggests 3 | sed 's/^/Suggests: /'
    echo
    # rpmbuild on Debian and Ubuntu uses Debian's paths and post-install
    # steps; the files go in as they are, without build-id links.
    echo '%global __os_install_post %{nil}'
    echo '%global debug_package %{nil}'
    echo '%define _build_id_links none'
    # xz at level 9, as for the deb, on four threads: a fixed number, so the
    # payload stays the same bytes.
    echo '%define _binary_payload w9T4.xzdio'
    echo
    echo '%description'
    echo "$description"
    echo
    echo '%install'
    echo 'rm -rf %{buildroot}'
    echo "mv $rpmroot %{buildroot}"
    echo
    echo '%files'
    echo '/usr/lib/stellarr'
    echo '/usr/bin/stellarr-desktop'
    echo "/usr/share/applications/$id.desktop"
    echo "/usr/share/icons/hicolor/*/apps/$id.*"
    echo "/usr/share/metainfo/$id.metainfo.xml"
    echo "/usr/share/polkit-1/actions/$id.policy"
    echo "%dir /usr/share/licenses/$name"
    echo "%license /usr/share/licenses/$name/*"
    if [[ $helper == yes ]]; then
        echo '/usr/share/stellarr'
    fi
    echo
    # On an upgrade the new package's %post runs before the old one's %preun,
    # and stellarr-install-update is at work, so only a removal ($1 = 0) takes
    # the profile and that program's folder away.
    echo '%preun'
    echo 'if [ "$1" -eq 0 ]; then'
    cat "$here/apparmor/scripts.sh"
    echo 'remove_profile'
    echo 'rm -rf /var/cache/stellarr-update'
    echo 'fi'
    if [[ $helper == yes ]]; then
        echo
        echo '%post'
        cat "$here/apparmor/scripts.sh"
        echo 'install_profile'
        echo
        echo '%filetriggerin -- /etc/apparmor.d/abi'
        cat "$here/apparmor/scripts.sh"
        echo 'install_profile'
    fi
} > "$spec"
grep -q '%' "$here/apparmor/scripts.sh" && fail 'apparmor/scripts.sh must not contain %, which rpm expands'
rpmbuild -bb --quiet --nodeps --target x86_64-linux \
    --define "_topdir $tmp/rpmbuild" \
    --define "_rpmdir $tmp/rpms" \
    --define '_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm' \
    --define '_buildhost stellarr' \
    --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'clamp_mtime_to_source_date_epoch 1' \
    "$spec"
rpm_file=$out/$name-$version-1.x86_64.rpm
mv "$tmp/rpms/$name-$version-1.x86_64.rpm" "$rpm_file"

echo "$deb_file"
echo "$rpm_file"
[[ -z $arch_file ]] || echo "$arch_file"
