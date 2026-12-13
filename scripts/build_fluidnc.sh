#!/usr/bin/env bash
# Fetches FluidNC at a pinned commit into the gitignored firmware/fluidnc/, applies our patches
# (firmware-patches/fluidnc-*.patch, in the order of PATCHES below) and builds its POSIX target
# firmware/fluidnc/.pio/build/linux_x86_64/program. Needs git, python3 and a C++ toolchain (gcc, g++); PlatformIO is
# installed from PyPI into firmware/venv, its packages go to firmware/pio-core. No root. Safe to run twice: the second
# run changes nothing and rebuilds only when a patch file changed.
# The firmware is a separate GPL program that we only run, never link or vendor (ADR ad4v).
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
FW=$ROOT/firmware
SRC=$FW/fluidnc
COMMIT=166deb85f01554be0a7fe7994489117870aaa2e3
PROGRAM=$SRC/.pio/build/linux_x86_64/program
# tap-engine defines tap_log(), which tap-pins calls; the two telnet patches touch different files.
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
WANT=$(for name in "${PATCHES[@]}"; do cat "$ROOT/firmware-patches/$name.patch"; done | sha256sum | cut -c1-16)
STAMP=$FW/fluidnc.patch-stamp
if [ ! -f "$STAMP" ] || [ "$(cat "$STAMP")" != "$WANT" ] || [ ! -x "$PROGRAM" ]; then
    git -C "$SRC" checkout -q -- .
    git -C "$SRC" clean -fdq FluidNC
    for name in "${PATCHES[@]}"; do
        git -C "$SRC" apply "$ROOT/firmware-patches/$name.patch" \
            || { echo "error: patch $name.patch does not apply to FluidNC $COMMIT" >&2; exit 1; }
    done
    [ -x "$FW/venv/bin/python3" ] || python3 -m venv "$FW/venv"
    [ -x "$FW/venv/bin/pio" ] || "$FW/venv/bin/pip" install -q platformio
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
