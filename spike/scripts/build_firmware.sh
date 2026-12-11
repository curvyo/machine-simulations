#!/usr/bin/env bash
# Fetches and builds the two firmware simulators of the spike at pinned commits into the gitignored
# firmware/ directory and applies the tap patches. Needs git, gcc, make and python3 (cmake comes
# from a venv in firmware/venv). Run from the repository root.
set -euo pipefail
ROOT=$(pwd)
FW=$ROOT/firmware
mkdir -p "$FW"
[ -x "$FW/venv/bin/cmake" ] || { python3 -m venv "$FW/venv"; "$FW/venv/bin/pip" install -q cmake; }

# grblHAL Simulator (core as submodule src/grbl)
GRBLHAL_SIM=63fd4109cb8205078382fd70d048650e753e7799
GRBLHAL_CORE=ed377feb8f359de214d093a75f0f84a84b86cc8e
[ -d "$FW/grblhal-sim" ] || git clone -q https://github.com/grblHAL/Simulator "$FW/grblhal-sim"
cd "$FW/grblhal-sim"
git checkout -q "$GRBLHAL_SIM" && git submodule update --init -q
[ "$(git -C src/grbl rev-parse HEAD)" = "$GRBLHAL_CORE" ] || echo "warning: core submodule is not $GRBLHAL_CORE"
git apply --check "$ROOT/spike/patches/grblhal-sim-event-tap.patch" 2>/dev/null && git apply "$ROOT/spike/patches/grblhal-sim-event-tap.patch"
mkdir -p build && cd build
# -include math.h: stepper2.c uses powf before including math.h, which GCC 14+ rejects
"$FW/venv/bin/cmake" .. -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_FLAGS="-include math.h" > /dev/null
make -j"$(nproc)" > /dev/null
echo "built $FW/grblhal-sim/build/grblHAL_sim"

# grbl-sim inside GRBL 1.1h
GRBL=v1.1h.20190825
GRBL_SIM=9bdd1654c7eb6cacf03e35340b38c962bcebe013
[ -d "$FW/gnea-grbl" ] || git clone -q https://github.com/gnea/grbl "$FW/gnea-grbl"
git -C "$FW/gnea-grbl" checkout -q "$GRBL"
[ -d "$FW/gnea-grbl/grbl/grbl-sim" ] || git clone -q https://github.com/grbl/grbl-sim "$FW/gnea-grbl/grbl/grbl-sim"
cd "$FW/gnea-grbl/grbl/grbl-sim"
git checkout -q "$GRBL_SIM"
git apply --check "$ROOT/spike/patches/grbl-sim-pin-tap.patch" 2>/dev/null && git apply "$ROOT/spike/patches/grbl-sim-pin-tap.patch"
# -fcommon: grbl-sim defines globals in headers, which GCC 10+ (-fno-common) rejects at link time
make new FLAGS="-g -O3 -fcommon" > /dev/null
echo "built $FW/gnea-grbl/grbl/grbl-sim/grbl_sim.exe"
