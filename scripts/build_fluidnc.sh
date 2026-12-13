#!/usr/bin/env bash
# Fetches FluidNC at a pinned commit into the gitignored firmware/fluidnc/, applies our patches
# (firmware-patches/fluidnc-*.patch, in the order of PATCHES below) and builds its POSIX target
# firmware/fluidnc/.pio/build/linux_x86_64/program. Needs git, python3 and a C++ toolchain (gcc, g++); PlatformIO is
# installed from PyPI into firmware/venv, its packages go to firmware/pio-core. No root. Safe to run twice: the second
# run changes nothing and rebuilds only when a patch file changed.
# The firmware is a separate GPL program that we only run, never link or vendor (ADR ad4v).
set -euo pipefail

# No dirname here: the tool check below must be the first thing that can fail, with one line.
HERE=${BASH_SOURCE[0]%/*}
[ "$HERE" != "${BASH_SOURCE[0]}" ] || HERE=.
ROOT=$(cd "$HERE/.." && pwd)
FW=$ROOT/firmware
SRC=$FW/fluidnc
COMMIT=166deb85f01554be0a7fe7994489117870aaa2e3
PROGRAM=$SRC/.pio/build/linux_x86_64/program
# tap-engine defines tap_log(), which tap-pins calls; the two telnet patches touch different files.
# Everything the build downloads is pinned, so the same commit and patches always give the same program: PlatformIO, its
# native platform and the three library heads that upstream's posix_common leaves unpinned (revisions as built when the
# fixtures tests/fixtures/fluidnc-3axis.* were recorded). The pins are applied to platformio.ini after the patches.
PIO_VERSION=6.2.0
PIO_PLATFORM=native@1.2.1
PIO_LIBS=(
    "https://github.com/MitchBradley/PosixAsyncTCP.git#839287f7b1443a77025934cd53ffca0b90864079"
    "https://github.com/ESP32Async/ESPAsyncWebServer.git#091eedaa4bb9839b2b6d5c360662069ba2a6a9e6"
    "https://github.com/MitchBradley/json-streaming-parser#ddb90a2e4f798a62a2624f2ed21e8c2c64ae60e0"
)
PATCHES=(fluidnc-glibc-b10000000 fluidnc-tap-engine fluidnc-tap-pins fluidnc-telnet-loopback fluidnc-telnet-replies)

for tool in git python3 gcc g++; do
    command -v "$tool" > /dev/null || { echo "error: $tool is not installed (needed to build FluidNC)" >&2; exit 1; }
done

mkdir -p "$FW"
if [ ! -d "$SRC/.git" ]; then
    git init -q "$SRC"
    git -C "$SRC" remote add origin https://github.com/bdring/FluidNC
fi
if [ "$(git -C "$SRC" rev-parse -q --verify HEAD 2> /dev/null || true)" != "$COMMIT" ]; then
    git -C "$SRC" fetch -q --depth 1 origin "$COMMIT"
    git -C "$SRC" checkout -q --force "$COMMIT"
    rm -f "$FW/fluidnc.patch-stamp"
fi

# The stamp holds the hash of the patches the checkout was patched and built with. When it differs (or is missing) the
# working tree goes back to the pinned commit first, so an older version of a patch never blocks the new one.
WANT=$({ for name in "${PATCHES[@]}"; do cat "$ROOT/firmware-patches/$name.patch"; done; echo "$PIO_VERSION $PIO_PLATFORM ${PIO_LIBS[*]}"; } | sha256sum | cut -c1-16)
STAMP=$FW/fluidnc.patch-stamp
if [ ! -f "$STAMP" ] || [ "$(cat "$STAMP")" != "$WANT" ] || [ ! -x "$PROGRAM" ]; then
    git -C "$SRC" checkout -q -- .
    git -C "$SRC" clean -fdq FluidNC
    for name in "${PATCHES[@]}"; do
        git -C "$SRC" apply "$ROOT/firmware-patches/$name.patch" \
            || { echo "error: patch $name.patch does not apply to FluidNC $COMMIT" >&2; exit 1; }
    done
    for lib in "${PIO_LIBS[@]}"; do
        sed -i "s|^\( *${lib%%#*}\)\$|\1#${lib##*#}|" "$SRC/platformio.ini"
    done
    sed -i "s|^platform = native\$|platform = $PIO_PLATFORM|" "$SRC/platformio.ini"
    # A venv is complete when pip is in it; a half-made one (python3-venv missing) is removed, not reused.
    if [ ! -x "$FW/venv/bin/pip" ]; then
        rm -rf "$FW/venv"
        python3 -m venv "$FW/venv" > /dev/null 2>&1 \
            || { rm -rf "$FW/venv"; echo "error: python3 -m venv failed (Debian/Ubuntu: install python3-venv)" >&2; exit 1; }
    fi
    "$FW/venv/bin/pip" install -q "platformio==$PIO_VERSION" > /dev/null 2>&1 \
        || { echo "error: pip could not install platformio==$PIO_VERSION" >&2; exit 1; }
    export PLATFORMIO_CORE_DIR=$FW/pio-core
    (cd "$SRC" && "$FW/venv/bin/pio" run -e linux_x86_64 > "$FW/fluidnc-build.log" 2>&1) \
        || { echo "error: the FluidNC build failed, see $FW/fluidnc-build.log" >&2; exit 1; }
    echo "$WANT" > "$STAMP"
    echo "patches applied and built"
else
    echo "patches already applied, program up to date"
fi
echo "FluidNC commit $COMMIT"
echo "built $PROGRAM"
