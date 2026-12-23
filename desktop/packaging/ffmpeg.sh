#!/usr/bin/env bash
# Builds the ffmpeg executable the packages carry beside stellarr-desktop,
# from pinned upstream sources and LGPL-only. The client runs it for the
# camera, screen sharing, call video and video files in messages.
#
#   packaging/ffmpeg.sh build linux [OUT]    on x86-64 Linux, for the AppImage
#   packaging/ffmpeg.sh build windows [OUT]  on x86-64 Linux with MinGW-w64,
#                                            for the Windows packages
#   packaging/ffmpeg.sh build macos [OUT]    on Apple silicon with Xcode's
#                                            tools, for Stellarr.app
#   packaging/ffmpeg.sh check FILE           proves a built executable on its
#                                            own OS: licence, parts, round trips
#   packaging/ffmpeg.sh line linux|windows|macos
#                                            the configure line, one argument a line
#   packaging/ffmpeg.sh fetch                downloads the sources and stops
#   packaging/ffmpeg.sh sources FILE.tar     packs the downloaded sources with
#                                            this script, FFMPEG.txt and what
#                                            APPIMAGE.txt names, as a release
#                                            carries them
#
# OUT defaults to target/ffmpeg/<os>, relative to desktop/. Sources download
# to $FFMPEG_WORK/downloads (default target/ffmpeg-work) and must match the
# pins below before they unpack. Every library is linked statically: the
# Linux executable needs only glibc, the Windows one only system DLLs, the
# macOS one only what macOS 13 and later bring.
# FFMPEG.txt carries the licences and the configure lines that ship; check
# compares the executable's own configuration with it.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
desktop=$(dirname "$here")

# Pins: name, SHA-256, and the addresses that serve that very file: the
# project's own first, then distributions' copies for when it is down. www.x.org
# is no copy, it redirects to xorg.freedesktop.org.
FEDORA=https://src.fedoraproject.org/lookaside/pkgs/rpms
DEBIAN=https://snapshot.debian.org/file
PKGSRC=https://cdn.netbsd.org/pub/pkgsrc/distfiles
FFMPEG=(ffmpeg-9.1.tar.xz
    1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
    https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
    "$DEBIAN/07adb31107dce005427868ee912b961cd74fc304"
    "$PKGSRC/ffmpeg-9.1.tar.xz")
# GitHub's archive of the v1.17.0 tag of chromium.googlesource.com/webm/libvpx.
LIBVPX=(libvpx-1.17.0.tar.gz
    1020f184046187baa2985dbde38e0691f49c44088bca7a1842b0236c6081dc0a
    https://github.com/webmproject/libvpx/archive/refs/tags/v1.17.0.tar.gz
    "$FEDORA/libvpx/v1.17.0.tar.gz/sha512/be98d1b913575e538fefefe657c9944df85118fe2d0558361495a72c75ac6a2251048cb645fca49e60d6941c823a923f31d4ebc4de9b778008c267c42805b339/v1.17.0.tar.gz"
    "$DEBIAN/421f075d49c983054af842556c5aaac164f1aac8")
LIBVPX_COMMIT=6df3ec34557879fff673706f4a1d9fbd0f3a6f0e
DAV1D=(dav1d-1.5.5.tar.xz
    ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e
    https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz
    "$DEBIAN/c2b8307a967e3027eecaf2a9187058644692ec31")
# What dav1d's build runs: Meson, straight from its sources, and Ninja. They
# ship nothing. The last Meson that the Python in Xcode's tools runs.
MESON=(meson-1.11.2.tar.gz
    698feae069cef3ecd4d7aaf281d7df359bdfcf555a9a1564383d3b913fa8a736
    https://github.com/mesonbuild/meson/releases/download/1.11.2/meson-1.11.2.tar.gz
    https://files.pythonhosted.org/packages/06/ce/c4d3d849d5cf8d9193b075acf435fb5dc0f4bdab35a3486f1204fd8265a7/meson-1.11.2.tar.gz
    "$FEDORA/meson/meson-1.11.2.tar.gz/sha512/2be37c49c99b7882910956f513c251bd588e5222e2a69c5ee81a7f272bf9cbbb22402c9bc152ebd20ce81a522b4f60a68e39d755e8cd8fc11de5500e37436278/meson-1.11.2.tar.gz")
NINJA=(ninja-1.13.2.tar.gz
    974d6b2f4eeefa25625d34da3cb36bdcebe7fbce40f4c16ac0835fd1c0cbae17
    https://github.com/ninja-build/ninja/archive/refs/tags/v1.13.2.tar.gz
    "$FEDORA/ninja-build/ninja-1.13.2.tar.gz/sha512/c0b401b4db91a2eea01a474ee979b2c6f1daa97b4c8d1f856871ce5f6d567c4b26d6246bc57e2a5f914329302abcd9c00ab0d4394a25f2ad502b6b00a07903d2/ninja-1.13.2.tar.gz"
    "$DEBIAN/814c89873e905fd07dfb13c3ebbcfbc0dfc277ca")
# The assembler for FFmpeg's, libvpx's and dav1d's x86 code; it ships nothing.
NASM=(nasm-3.02.tar.xz
    87336eba53b4acfe917424ab5d500d2b0054d9f5148d35c2273ccf2cfb712f0d
    https://www.nasm.us/pub/nasm/releasebuilds/3.02/nasm-3.02.tar.xz
    "$FEDORA/nasm/nasm-3.02.tar.xz/sha512/dc80d8a9a582423e62703da3cc3f37ee57735939b975faa8a72d061a8b596f763d206c7cc3e48c32d2ad726f38e430dc3b85cffd0c3b32e71e20ad9cc24f4804/nasm-3.02.tar.xz"
    "$PKGSRC/nasm-3.02.tar.xz")
# libxcb for X11 screen capture, linked in so ffmpeg starts without X11
# libraries on the system.
XORGPROTO=(xorgproto-2026.1.tar.xz
    f9bfe4a9ed8c8ab9d2a3b0d49797f046052dadd06b7a8b45dbffaffb137e8290
    https://xorg.freedesktop.org/archive/individual/proto/xorgproto-2026.1.tar.xz
    "$FEDORA/xorg-x11-proto-devel/xorgproto-2026.1.tar.xz/sha512/5d89ffd23edb3c57cbc33d3572b20b356f83ca0cef5c82e66c9073734fb1962c9a28b3169c9517a4d960256883dfd553078a47fd1149e91e86189d58c5079aea/xorgproto-2026.1.tar.xz"
    "$PKGSRC/xorgproto-2026.1.tar.xz")
LIBXAU=(libXau-1.0.12.tar.xz
    74d0e4dfa3d39ad8939e99bda37f5967aba528211076828464d2777d477fc0fb
    https://xorg.freedesktop.org/archive/individual/lib/libXau-1.0.12.tar.xz
    "$FEDORA/libXau/libXau-1.0.12.tar.xz/sha512/4bbe8796f4a14340499d5f75046955905531ea2948944dfc3d6069f8b86c1710042bfc7918d459320557883e6631359d48e6173c69c62ff572314e864ff97c5e/libXau-1.0.12.tar.xz"
    "$PKGSRC/libXau-1.0.12.tar.xz")
XCBPROTO=(xcb-proto-1.17.0.tar.xz
    2c1bacd2110f4799f74de6ebb714b94cf6f80fb112316b1219480fd22562148c
    https://xorg.freedesktop.org/archive/individual/proto/xcb-proto-1.17.0.tar.xz
    "$FEDORA/xcb-proto/xcb-proto-1.17.0.tar.xz/sha512/34c3795e5a48a66d89b72ee1777fb0bede489d5ec07018e6c9ef3c13bdd60b0358fc2c04a1f0ed0acb5b681aeeb92033db579036e4f5edd967fe56714c03acdf/xcb-proto-1.17.0.tar.xz"
    "$PKGSRC/xcb-proto-1.17.0.tar.xz")
LIBXCB=(libxcb-1.17.0.tar.xz
    599ebf9996710fea71622e6e184f3a8ad5b43d0e5fa8c4e407123c88a59a6d55
    https://xorg.freedesktop.org/archive/individual/lib/libxcb-1.17.0.tar.xz
    "$FEDORA/libxcb/libxcb-1.17.0.tar.xz/sha512/945b1f28e8b407a4d0ebf88c99ef3cbef763fd75e6eaa8e971946e44ce8dbe9b478c56ae85aaaadab7fdb25987e88570d9d4fb9ad2febd6d6bf21d644a0e10d0/libxcb-1.17.0.tar.xz"
    "$PKGSRC/libxcb-1.17.0.tar.xz")
PINS=(FFMPEG LIBVPX DAV1D MESON NINJA NASM XORGPROTO LIBXAU XCBPROTO LIBXCB)
# The runtime appimage.sh puts before the AppImage comes built, with libfuse,
# which is under the LGPL, linked in: libfuse's source, and the runtime's with
# its patch for libfuse. GitHub alone serves the runtime's, from two hosts.
LIBFUSE=(fuse-3.15.0.tar.xz
    70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0
    https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz
    https://ftp.osuosl.org/pub/blfs/conglomeration/fuse/fuse-3.15.0.tar.xz
    https://ftp.lfs-matrix.net/pub/blfs/conglomeration/fuse/fuse-3.15.0.tar.xz)
RUNTIME=(type2-runtime-20251108.tar.gz
    4c4f6df4647c9f01f871d7edd3716d8aeeffda9d22ffbebe3fccd95a6ab52c95
    https://github.com/AppImage/type2-runtime/archive/refs/tags/20251108.tar.gz
    https://codeload.github.com/AppImage/type2-runtime/tar.gz/refs/tags/20251108)
APPIMAGE_PINS=(LIBFUSE RUNTIME)

# What the client asks of ffmpeg and nothing more. Names are configure's.
#
# Patent-licensed codecs, decode only, by the owner's decision of
# 2026-12-21: H.264 and AAC so that MP4 and MOV clips from phones play, and
# AAC without a container, whose HE-AAC only FFmpeg reads whole.
# HEVC stays out, and so does every encoder for these formats.
PATENTED=(--enable-decoder=h264,aac --enable-parser=h264,aac --enable-demuxer=aac)
COMMON=(
    --enable-protocol=file,pipe
    # The lavfi input hands over its pictures wrapped.
    --enable-indev=lavfi
    --enable-decoder=wrapped_avframe
    # Calls: VP8 and VP9 out through libvpx, in through FFmpeg's own decoders,
    # which are faster. MJPEG and raw are what cameras give. Raw frames
    # travel between processes bare or as YUV4MPEG.
    --enable-libvpx
    --enable-encoder=libvpx_vp8,libvpx_vp9,rawvideo,wrapped_avframe
    --enable-decoder=vp8,vp9,mjpeg,rawvideo
    --enable-parser=vp8,vp9,mjpeg
    --enable-demuxer=ivf,rawvideo,yuv4mpegpipe
    --enable-muxer=ivf,rawvideo,yuv4mpegpipe,nut
    # Decoding with nothing written, for checks and probes.
    --enable-muxer=null
    # Video files in messages: MP4 and MOV, WebM and Matroska, Ogg (the
    # server's video types), as pictures in PAM and sound in f32le: left,
    # right, and a centre that holds mono sound. Sound files that the client
    # does not decode itself come out the same way.
    --enable-demuxer=mov,matroska,ogg,mp3,wav,image2pipe
    --enable-decoder=theora,opus,vorbis,mp3float,flac
    --enable-decoder=pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_f32le,pcm_f32be,pcm_u8,pcm_alaw,pcm_mulaw
    --enable-parser=opus,vorbis,flac,mpegaudio,vp3
    --enable-encoder=pam,pcm_f32le
    --enable-muxer=image2pipe,pcm_f32le
    # AV1 in those files and in AVIF pictures, whose tiles the ffmpeg tool
    # joins itself. FFmpeg's own decoder of it needs a graphics card.
    --enable-libdav1d
    --enable-decoder=libdav1d
    --enable-parser=av1
    --enable-filter=xstack
    # The tests' synthetic clip: Matroska with VP8 and PCM.
    --enable-encoder=pcm_s16le
    --enable-muxer=matroska
    # Scaling, padding and rates for the presets; crop, rotation and trims
    # the ffmpeg tool inserts itself; split for layers from one capture.
    --enable-filter=scale,fps,format,null,setsar,pad,crop,split,setpts,transpose,hflip,vflip,rotate,trim,alphamerge
    --enable-filter=aresample,aformat,anull,atrim,asetpts
    # Test sources for the hardware-free checks.
    --enable-filter=color,testsrc2,sine
    "${PATENTED[@]}"
)
LINUX=(
    --enable-pthreads
    --enable-indev=v4l2,xcbgrab
    --enable-libxcb --enable-libxcb-shm --enable-libxcb-xfixes --enable-libxcb-shape
    --toolchain=hardened
    --extra-ldflags=-static-libgcc
)
WINDOWS=(
    --target-os=mingw32 --arch=x86_64 --cross-prefix=x86_64-w64-mingw32-
    # A cross build asks x86_64-w64-mingw32-pkg-config by default, which
    # is not installed; without it configure drops the libvpx encoders.
    --pkg-config=pkg-config
    --enable-w32threads
    --enable-indev=dshow,gdigrab,vfwcap
    # Desktop Duplication gives D3D11 frames; hwdownload brings them to
    # memory for the encoder. Windows Graphics Capture (gfxcapture) needs
    # WinRT headers that MinGW-w64 11 lacks.
    --enable-d3d11va
    --enable-filter=ddagrab,hwdownload
    --extra-ldflags=-static
    # No link time in the header, so the same sources give the same bytes.
    --extra-ldflags=-Wl,--no-insert-timestamp
)
# No capture input: the client reads cameras and screens itself there, since
# avfoundation asks for no permission and waits for ever for a camera that
# was refused or unplugged. No VideoToolbox: calls are encoded by libvpx.
MACOS=(
    --enable-pthreads
)
# The oldest macOS the app runs on, which is the activity engine's.
MACOS_TARGET=13.0
# Configure's base: nothing it is not told, no GPL, nothing non-free, no
# network, no documentation. Everything else is a list above.
BASE=(
    --disable-everything --disable-autodetect
    --disable-gpl --disable-nonfree --disable-version3
    --disable-network --disable-doc --disable-debug
    --disable-ffplay --disable-ffprobe
    --disable-shared --enable-static
    --pkg-config-flags=--static
)

die() {
    echo "ffmpeg.sh: $*" >&2
    exit 1
}
sha256() {
    if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}
# The configure line for an OS, one argument a line, as -buildconf prints it.
line() {
    local os=$1 arg
    case $os in
    linux) set -- "${BASE[@]}" "${COMMON[@]}" "${LINUX[@]}" ;;
    windows) set -- "${BASE[@]}" "${COMMON[@]}" "${WINDOWS[@]}" ;;
    macos) set -- "${BASE[@]}" "${COMMON[@]}" "${MACOS[@]}" ;;
    *) die "unknown OS $os" ;;
    esac
    for arg; do printf '%s\n' "$arg"; done
}

# Downloads one pin. Each address gets one try a round, so a dead host costs
# ten seconds a file, not a long wait, and a passing fault gets two more
# rounds. Only the pinned bytes take the file's name.
fetch() {
    local name=$1 sum=$2 file="$work/downloads/$1" round url got
    shift 2
    mkdir -p "$work/downloads"
    if [[ -f $file && $(sha256 "$file") == "$sum" ]]; then
        echo "$name: already here"
        return
    fi
    for round in 1 2 3; do
        for url; do
            rm -f "$file.part"
            # Ten seconds to connect, then no slower than 10 kB/s for 20
            # seconds, and five minutes in all.
            if ! curl -fsSL --connect-timeout 10 --speed-limit 10000 --speed-time 20 --max-time 300 \
                -o "$file.part" "$url"; then
                echo "$name: round $round, no file from $url" >&2
                continue
            fi
            got=$(sha256 "$file.part")
            if [[ $got == "$sum" ]]; then
                mv "$file.part" "$file"
                echo "$name: from $url"
                return
            fi
            echo "$name: refused $url, which is $got, not the pinned $sum" >&2
        done
        ((round == 3)) || sleep $((round * 10))
    done
    rm -f "$file.part"
    die "no address gave $name with the pinned SHA-256"
}
fetch_all() {
    local pin list
    for pin; do
        list="$pin[@]"
        fetch "${!list}"
    done
}
# Packs the tarballs, this script, FFMPEG.txt and APPIMAGE.txt under one folder
# named like the archive. FFmpeg's sources it does not download, so the archive
# holds what the build here used; the AppImage runtime's it does, since nothing
# here builds from them. NASM, Meson and Ninja ship nothing and go in all the
# same: with them the unpacked folder, given as FFMPEG_WORK, builds without
# the network.
sources() {
    local out=$1 top=${1##*/} pin list files=()
    top=${top%.tar}
    fetch_all "${APPIMAGE_PINS[@]}"
    for pin in "${PINS[@]}" "${APPIMAGE_PINS[@]}"; do
        list="$pin[@]"
        set -- "${!list}"
        [[ -f $work/downloads/$1 ]] || die "$work/downloads has no $1; build or fetch first"
        [[ $(sha256 "$work/downloads/$1") == "$2" ]] || die "$work/downloads/$1 does not match its pin"
        files+=("downloads/$1")
    done
    # The same sources give the same archive, dated from the commit.
    local epoch=${SOURCE_DATE_EPOCH:-$(git -C "$here" log -1 --format=%ct 2>/dev/null || true)}
    [[ -n $epoch ]] || die 'set SOURCE_DATE_EPOCH outside a git checkout'
    tar --format=ustar --owner=0 --group=0 --numeric-owner --mode=go=u,go-w --mtime="@$epoch" \
        --transform="s,^,$top/," -cf "$out" -C "$here" ffmpeg.sh FFMPEG.txt APPIMAGE.txt -C "$work" "${files[@]}"
    tar -tvf "$out"
}
unpack() {
    local name=$1 dir=$2
    rm -rf "$dir"
    mkdir -p "$dir"
    tar -xf "$work/downloads/$name" -C "$dir" --strip-components=1
}

build() {
    local os=$1 out=$2
    local jobs=${JOBS:-$(getconf _NPROCESSORS_ONLN)}
    local src="$work/src-$os" prefix="$work/prefix-$os" tools="$work/tools"
    if [[ $os == macos ]]; then
        fetch_all FFMPEG LIBVPX DAV1D MESON NINJA
        export MACOSX_DEPLOYMENT_TARGET=$MACOS_TARGET
    else
        fetch_all "${PINS[@]}"
    fi
    [[ $(gzip -dc "$work/downloads/${LIBVPX[0]}" | git get-tar-commit-id) == "$LIBVPX_COMMIT" ]] ||
        die "the libvpx archive is not commit $LIBVPX_COMMIT"
    rm -rf "$src" "$prefix"
    mkdir -p "$src" "$prefix" "$out"

    # NASM is for x86 code; clang assembles the arm64 code.
    if [[ $os != macos && ! -x $tools/bin/nasm ]]; then
        unpack "${NASM[0]}" "$src/nasm"
        (cd "$src/nasm" && ./configure -q --prefix="$tools" && make -j"$jobs" nasm && mkdir -p "$tools/bin" && cp nasm "$tools/bin/")
    fi
    export PATH="$tools/bin:$PATH"
    export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig:$prefix/share/pkgconfig"
    unset PKG_CONFIG_PATH

    # libvpx keeps its configure line in the library, and FFmpeg links it
    # in, so the line names no folder: make gets the install place instead.
    local vpx=(--enable-static --disable-shared --disable-examples --disable-tools
        --disable-docs --disable-unit-tests --disable-install-docs --disable-install-bins
        --disable-install-srcs --enable-vp8 --enable-vp9)
    [[ $os == macos ]] || vpx+=(--as=nasm)
    local vpxdir=(PREFIX="$prefix" DIST_DIR="$prefix")
    unpack "${LIBVPX[0]}" "$src/libvpx"
    case $os in
    linux)
        (cd "$src/libvpx" && ./configure --target=x86_64-linux-gcc --enable-pic "${vpx[@]}" &&
            make -j"$jobs" "${vpxdir[@]}" && make install "${vpxdir[@]}")
        # libxcb and libXau, static, for x11grab.
        local x=(--prefix="$prefix" --enable-static --disable-shared --with-pic)
        unpack "${XORGPROTO[0]}" "$src/xorgproto"
        (cd "$src/xorgproto" && ./configure -q --prefix="$prefix" && make install)
        unpack "${LIBXAU[0]}" "$src/libXau"
        (cd "$src/libXau" && ./configure -q "${x[@]}" && make -j"$jobs" && make install)
        unpack "${XCBPROTO[0]}" "$src/xcb-proto"
        (cd "$src/xcb-proto" && ./configure -q --prefix="$prefix" && make install)
        unpack "${LIBXCB[0]}" "$src/libxcb"
        (cd "$src/libxcb" && ./configure -q "${x[@]}" --disable-devel-docs --without-doxygen &&
            make -j"$jobs" && make install)
        ;;
    windows)
        # The win32 thread model, whichever one the system made the default:
        # FFmpeg and libvpx bring their own Windows threads, so no
        # winpthreads goes in. libvpx compiles some C++ as well.
        rm -rf "$work/mingw"
        mkdir -p "$work/mingw"
        local tool
        for tool in gcc g++ cpp; do
            command -v "x86_64-w64-mingw32-$tool-win32" >/dev/null ||
                die "needs MinGW-w64 with the win32 thread model (x86_64-w64-mingw32-$tool-win32)"
            ln -sf "$(command -v "x86_64-w64-mingw32-$tool-win32")" "$work/mingw/x86_64-w64-mingw32-$tool"
        done
        export PATH="$work/mingw:$PATH"
        (cd "$src/libvpx" && CROSS=x86_64-w64-mingw32- ./configure --target=x86_64-win64-gcc "${vpx[@]}" &&
            make -j"$jobs" "${vpxdir[@]}" && make install "${vpxdir[@]}")
        ;;
    macos)
        # Darwin 22 is macOS 13.
        (cd "$src/libvpx" && ./configure --target=arm64-darwin22-gcc "${vpx[@]}" &&
            make -j"$jobs" "${vpxdir[@]}" && make install "${vpxdir[@]}")
        ;;
    esac

    if [[ ! -x $tools/bin/ninja ]]; then
        unpack "${NINJA[0]}" "$src/ninja"
        (cd "$src/ninja" && python3 configure.py --bootstrap && mkdir -p "$tools/bin" && cp ninja "$tools/bin/")
    fi
    unpack "${MESON[0]}" "$src/meson"
    unpack "${DAV1D[0]}" "$src/dav1d"
    # What it logs would go to FFmpeg's log, which nobody reads.
    local dav1d=(--prefix="$prefix" --libdir=lib --buildtype=release --default-library=static
        --wrap-mode=nodownload -Denable_tools=false -Denable_tests=false -Dxxhash_muxer=disabled -Dlogging=false)
    if [[ $os == windows ]]; then
        # Nothing it builds is run, so Wine is not needed.
        sed '/^exe_wrapper/d' "$src/dav1d/package/crossfiles/x86_64-w64-mingw32.meson" >"$src/dav1d.cross"
        dav1d+=(--cross-file "$src/dav1d.cross")
    fi
    python3 "$src/meson/meson.py" setup "${dav1d[@]}" "$src/dav1d-build" "$src/dav1d"
    ninja -C "$src/dav1d-build" -j"$jobs" install

    unpack "${FFMPEG[0]}" "$src/ffmpeg"
    # macOS brings bash 3.2, which has no mapfile.
    local args=() arg
    while IFS= read -r arg; do args+=("$arg"); done < <(line "$os")
    (cd "$src/ffmpeg" && ./configure "${args[@]}" | tee "$work/configure-$os.txt")
    grep -q '^License: LGPL version 2.1 or later$' "$work/configure-$os.txt" ||
        die 'configure did not settle on LGPL version 2.1 or later'
    # Configure drops a component it was asked for, with a warning only,
    # when its library check fails.
    ! grep '^WARNING: Disabled' "$work/configure-$os.txt" || die 'configure dropped a component it was asked for'
    grep -qx '#define CONFIG_GPL 0' "$src/ffmpeg/config.h" && grep -qx '#define CONFIG_NONFREE 0' "$src/ffmpeg/config.h" &&
        grep -qx '#define CONFIG_VERSION3 0' "$src/ffmpeg/config.h" || die 'config.h enables GPL, non-free or version 3 code'
    make -C "$src/ffmpeg" -j"$jobs"
    local exe=ffmpeg linked=ffmpeg_g strip=strip
    if [[ $os == windows ]]; then
        exe=ffmpeg.exe linked=ffmpeg_g.exe strip=x86_64-w64-mingw32-strip
    fi
    # From the linker's output, not make's stripped copy: strip writes the
    # time into a Windows header unless SOURCE_DATE_EPOCH names one.
    SOURCE_DATE_EPOCH=0 "$strip" -o "$out/$exe" "$src/ffmpeg/$linked"
    # Apple silicon runs nothing unsigned, and stripping broke the linker's
    # own signature. The app's package signs it again with the rest.
    [[ $os != macos ]] || codesign --force --sign - "$out/$exe"
    imports "$os" "$out/$exe"
    ls -l "$out/$exe"
}

# The libraries the executable loads: glibc on Linux, system DLLs on Windows,
# the system's own on macOS, and there the oldest macOS it starts on.
imports() {
    local os=$1 file=$2 needed
    case $os in
    linux)
        needed=$(readelf -d "$file" | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')
        echo "needs: $needed"
        for lib in $needed; do
            [[ $lib =~ ^(libc|libm|libpthread|libdl|ld-linux-x86-64)\.so\. ]] || die "links $lib, which a system may lack"
        done
        ;;
    windows)
        needed=$(x86_64-w64-mingw32-objdump -p "$file" | sed -n 's/.*DLL Name: //p' | tr 'A-Z' 'a-z' | sort | tr '\n' ' ')
        echo "needs: $needed"
        for lib in $needed; do
            [[ $lib =~ ^(kernel32|user32|gdi32|ole32|oleaut32|shell32|shlwapi|psapi|advapi32|bcrypt|msvcrt|ucrtbase|api-ms-win-[a-z0-9-]+|avicap32|vfw32|msvfw32|d3d11|dxgi|dwmapi|d3dcompiler_47|combase|windowsapp|ws2_32|userenv|ntdll|mfplat|setupapi|strmiids|uuid|version|winmm|crypt32|cfgmgr32|runtimeobject|coremessaging)\.dll$ ]] ||
                die "imports $lib, which is not part of Windows"
        done
        ;;
    macos)
        needed=$(otool -L "$file" | sed -n '2,$s/^[[:space:]]*\(.*\) (compat.*/\1/p' | sort | tr '\n' ' ')
        echo "needs: $needed"
        for lib in $needed; do
            [[ $lib == /usr/lib/* || $lib == /System/Library/Frameworks/* ]] || die "links $lib, which is not part of macOS"
        done
        needed=$(otool -l "$file" | awk '$1 == "minos" {print $2}')
        [[ $needed == "$MACOS_TARGET" ]] || die "needs macOS $needed, not $MACOS_TARGET"
        ;;
    esac
}

# Proves an executable on the OS it runs on: its licence, its configuration
# against FFMPEG.txt, the parts the client uses and none it must not have,
# and VP8 and VP9 round trips through the call path's arguments.
check() {
    local exe=$1 os
    [[ -x $exe ]] || die "$exe is not an executable"
    case $(uname -s) in
    Linux) os=linux ;;
    MINGW* | MSYS* | CYGWIN*) os=windows ;;
    Darwin) os=macos ;;
    *) die "check runs on Linux, Windows or macOS" ;;
    esac
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    run() { "$exe" -hide_banner "$@" 2>&1 | tr -d '\r'; }

    run -version | head -n 1
    local licence
    licence=$(run -L)
    grep -q 'GNU Lesser General Public' <<<"$licence" && grep -q 'version 2.1 of the License' <<<"$licence" ||
        die "-L does not say LGPL 2.1: $licence"
    ! grep -qE 'GNU General Public License|version 3 of the License' <<<"$licence" || die "-L names the GPL or version 3"
    # The executable's configuration is exactly the one FFMPEG.txt lists.
    # -buildconf quotes an argument with a comma, and prints the argument
    # after one that ends in "pkg-config" on the same line.
    run -buildconf | sed -n 's/^ *\(--.*\)$/\1/p' | sed $'s/ --/\\\n--/g' | tr -d "'" >"$tmp/built"
    sed -n "/^Configure line ($os):$/,/^$/p" "$here/FFMPEG.txt" | sed -n 's/^    \(--.*\)$/\1/p' >"$tmp/listed"
    [[ -s $tmp/listed ]] || die "FFMPEG.txt lists no configure line for $os"
    diff -u "$tmp/listed" "$tmp/built" || die "the executable's configuration differs from FFMPEG.txt"
    diff -u <(line "$os") "$tmp/built" || die "the executable's configuration differs from this recipe"

    # Each listing: names after the dashes, the second word of a line;
    # protocols are one a line.
    names() {
        if [[ $1 == protocols ]]; then
            run -protocols | awk 'NF == 1 && !/:$/ {print $1}'
        else
            run "-$1" | sed -n '/^ *-\{2,\}/,$p' | sed 1d | awk '{print $2}' | tr ',' '\n'
        fi
    }
    need() {
        local kind=$1 list
        shift
        list=$(names "$kind")
        for name; do
            grep -qx -- "$name" <<<"$list" || die "no $name among the $kind"
        done
    }
    lack() {
        local kind=$1 list
        shift
        list=$(names "$kind")
        for name; do
            ! grep -qx -- "$name" <<<"$list" || die "$name is among the $kind, which it must not be"
        done
    }
    need encoders libvpx libvpx-vp9 rawvideo wrapped_avframe pam pcm_f32le pcm_s16le
    lack encoders libx264 libx265 h264_mf aac hevc_mf
    need decoders vp8 vp9 mjpeg rawvideo h264 aac libdav1d theora opus vorbis mp3float flac \
        pcm_s16le pcm_s16be pcm_s24le pcm_s24be pcm_s32le pcm_f32le pcm_f32be pcm_u8 pcm_alaw pcm_mulaw
    lack decoders hevc libvpx libvpx-vp9
    need demuxers ivf rawvideo yuv4mpegpipe mov mp4 matroska webm ogg mp3 wav aac image2pipe
    need muxers ivf rawvideo yuv4mpegpipe image2pipe f32le nut matroska null
    need protocols file pipe
    lack protocols http https tcp udp rtmp
    need filters scale fps format pad setsar crop transpose hflip vflip alphamerge xstack trim atrim aresample aformat color testsrc2 sine split
    case $os in
    linux) need devices lavfi v4l2 x11grab ;;
    windows)
        need devices lavfi dshow gdigrab vfwcap
        need filters ddagrab hwdownload
        ;;
    macos) need devices lavfi ;;
    esac

    # The call path: a camera's frames to VP8 or VP9 in IVF, then back to RGBA.
    local codec frames
    for codec in libvpx libvpx-vp9; do
        run -nostdin -loglevel error -f lavfi -i testsrc2=s=320x240:r=12:d=2 -an \
            -vf 'fps=12,scale=320:240:force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1' \
            -pix_fmt yuv420p -c:v "$codec" -deadline realtime -cpu-used 8 -lag-in-frames 0 -b:v 300k -g 12 \
            -f ivf "$tmp/$codec.ivf"
        run -nostdin -loglevel error -max_alloc 67108864 -f ivf -i "$tmp/$codec.ivf" -an -pix_fmt rgba -f rawvideo "$tmp/$codec.rgba"
        frames=$(($(wc -c <"$tmp/$codec.rgba") / (320 * 240 * 4)))
        ((frames == 24)) || die "$codec: $frames of 24 frames came back"
        echo "ok: $codec round trip, $frames frames"
    done
    # A clip as messages play it: Matroska from the start and from 1 s in.
    run -nostdin -loglevel error -f lavfi -i testsrc2=s=320x180:r=24:d=2 -f lavfi -i sine=frequency=440:duration=2 \
        -shortest -pix_fmt yuv420p -c:v libvpx -deadline realtime -cpu-used 8 -c:a pcm_s16le "$tmp/clip.mkv"
    run -nostdin -loglevel error -ss 1.000 -i "$tmp/clip.mkv" -map 0:v:0 -an -sn -dn -vf 'fps=30' \
        -pix_fmt rgba -c:v pam -f image2pipe "$tmp/clip.pam"
    # The client's own chain (SIDES in crates/client/src/voice/video/clip.rs).
    run -nostdin -loglevel error -ss 1.000 -i "$tmp/clip.mkv" -map '0:a:0?' -vn -sn -dn \
        -af 'aresample=48000:lfe_mix_level=1,aformat=sample_fmts=flt:channel_layouts=mono|stereo,aresample,aformat=channel_layouts=3.0' \
        -f f32le "$tmp/clip.f32"
    # A second of three channels is 576,000 bytes.
    [[ -s $tmp/clip.pam && $(wc -c <"$tmp/clip.f32") -gt 300000 ]] || die 'the clip did not decode'
    echo "ok: clip pictures and sound"
    echo "ok: $exe"
}

# Runs from desktop/ and makes the folder the sources and the build go to.
enter_work() {
    cd "$desktop"
    work=$(mkdir -p "${FFMPEG_WORK:-target/ffmpeg-work}" && cd "${FFMPEG_WORK:-target/ffmpeg-work}" && pwd)
}

cmd=${1:-}
case $cmd in
build)
    os=${2:-}
    case $os in
    linux | windows) [[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || die 'builds for Linux and Windows run on x86-64 Linux' ;;
    macos) [[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] || die 'the macOS build runs on Apple silicon' ;;
    *) die 'usage: ffmpeg.sh build linux|windows|macos [OUT]' ;;
    esac
    enter_work
    out=$(mkdir -p "${3:-target/ffmpeg/$os}" && cd "${3:-target/ffmpeg/$os}" && pwd)
    build "$os" "$out"
    ;;
check)
    [[ -n ${2:-} ]] || die 'usage: ffmpeg.sh check FILE'
    check "$2"
    ;;
line) line "${2:-}" ;;
fetch)
    enter_work
    fetch_all "${PINS[@]}"
    ;;
sources)
    [[ ${2:-} == *.tar ]] || die 'usage: ffmpeg.sh sources FILE.tar'
    enter_work
    mkdir -p "$(dirname "$2")"
    sources "$2"
    ;;
*) die 'usage: ffmpeg.sh build linux|windows|macos [OUT] | check FILE | line linux|windows|macos | fetch | sources FILE.tar' ;;
esac
