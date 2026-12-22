#!/usr/bin/env bash
# Checks the workspace for macOS on Linux: types, borrows and clippy's rules.
# Nothing is linked and no C is compiled, so it takes no Apple SDK and no Mac.
# Tests and packages still need one.
#
#   bash tools/check-macos.sh
set -euo pipefail
cd "$(dirname "$0")/.."
target=aarch64-apple-darwin
rustup target add "$target"

# Stands in for clang and ar: answers what build scripts ask about the
# compiler and leaves an empty file for everything they have it build.
fake=$PWD/target/$target/no-compiler
mkdir -p "$fake/sdk" "$fake/lib"
cat > "$fake/cc" <<'CC'
#!/usr/bin/env bash
for argument; do
    case $argument in -E | --version | -v) exec clang "$@" ;; esac
done
while (( $# )); do
    if [[ $1 == -o ]]; then : > "$2"; fi
    shift
done
CC
cat > "$fake/ar" <<'AR'
#!/usr/bin/env bash
if [[ -n ${2:-} ]]; then : > "$2"; fi
AR
chmod +x "$fake/cc" "$fake/ar"
export CC_aarch64_apple_darwin=$fake/cc CXX_aarch64_apple_darwin=$fake/cc AR_aarch64_apple_darwin=$fake/ar
export RANLIB_aarch64_apple_darwin=/bin/true SDKROOT=$fake/sdk
# The bundled Opus would be built with CMake; a folder without one is enough here.
unset OPUS_NO_PKG
export OPUS_LIB_DIR=$fake/lib LIBOPUS_LIB_DIR=$fake/lib AWS_LC_SYS_CMAKE_BUILDER=0

cargo clippy --workspace --all-targets --locked --target "$target" -- -D warnings
