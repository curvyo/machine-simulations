#!/usr/bin/env bash
# Fetches grblHAL Simulator at a pinned commit into the gitignored firmware/ directory, applies our
# event-tap patch (firmware-patches/grblhal-sim-event-tap.patch, its src/grbl/ part applied to the core submodule) and builds
# firmware/grblhal-sim/build/grblHAL_sim. Needs git, gcc, make and python3 (cmake is taken from the
# PATH, or installed from PyPI into firmware/venv). Safe to run twice: the second run changes nothing.
# The firmware is a separate GPL program that we only run, never link or vendor (ADR ad4v).
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
FW=$ROOT/firmware
PATCH=$ROOT/firmware-patches/grblhal-sim-event-tap.patch
SIM_COMMIT=63fd4109cb8205078382fd70d048650e753e7799
CORE_COMMIT=ed377feb8f359de214d093a75f0f84a84b86cc8e
SRC=$FW/grblhal-sim

mkdir -p "$FW"
if command -v cmake > /dev/null; then
    CMAKE=cmake
else
    [ -x "$FW/venv/bin/cmake" ] || { python3 -m venv "$FW/venv"; "$FW/venv/bin/pip" install -q cmake; }
    CMAKE=$FW/venv/bin/cmake
fi

[ -d "$SRC/.git" ] || git clone -q https://github.com/grblHAL/Simulator "$SRC"
cd "$SRC"
if [ "$(git rev-parse HEAD)" != "$SIM_COMMIT" ]; then
    git checkout -q "$SIM_COMMIT"
fi
git submodule update --init -q
if [ "$(git -C src/grbl rev-parse HEAD)" != "$CORE_COMMIT" ]; then
    echo "error: core submodule is not $CORE_COMMIT" >&2
    exit 1
fi

# The stamp holds the hash of the patch the checkout was patched with. When it differs (or is missing) the
# working tree goes back to the pinned commit first, so an older version of the patch never blocks the new one.
STAMP=$FW/grblhal-sim.patch-stamp
WANT=$(sha256sum "$PATCH" | cut -c1-16)
if [ ! -f "$STAMP" ] || [ "$(cat "$STAMP")" != "$WANT" ]; then
    git checkout -q -- .
    git -C src/grbl checkout -q -- .
    # One patch file, two trees: the simulator's own files and its grbl core (a submodule: git apply stops at its edge).
    # The core's files are named relative to the core (`a/stepper.h`), the simulator's start with `src/`.
    git apply --include='src/*' "$PATCH"
    git -C src/grbl apply --exclude='src/*' "$PATCH"
    echo "$WANT" > "$STAMP"
    echo "event tap applied"
else
    echo "event tap already applied"
fi

mkdir -p build
cd build
# -include math.h: stepper2.c uses powf before including math.h, which GCC 14+ rejects.
# -DNGC_EXPRESSIONS_ENABLE=1: a program can store and use the probe result (#5063, #100 = ..., G43.1 Z[...]), spec n030.
"$CMAKE" .. -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_FLAGS="-include math.h -DNGC_EXPRESSIONS_ENABLE=1" > /dev/null
make -j"$(nproc)" > /dev/null
echo "built $SRC/build/grblHAL_sim"
