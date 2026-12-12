#!/usr/bin/env bash
# Spike (issue #9, branch spike/more-controllers): fetch FluidNC, Marlin and g2core at pinned commits
# into the gitignored firmware/more/, apply the spike patches and build the host programs. No sudo:
# PlatformIO goes into firmware/venv, its packages into firmware/pio-core, and g2core's 32-bit C
# library comes from the Arch lib32-glibc/lib32-gcc-libs packages unpacked into firmware/lib32-root.
# Run from the repository root.
set -euo pipefail
root=$(pwd)
fw=$root/firmware
more=$fw/more
mkdir -p "$more"

fetch() { # <dir> <url> <commit>
    if [ ! -d "$more/$1/.git" ]; then
        git init -q "$more/$1"
        git -C "$more/$1" remote add origin "$2"
    fi
    if [ "$(git -C "$more/$1" rev-parse -q --verify HEAD 2>/dev/null)" != "$3" ]; then
        git -C "$more/$1" fetch -q --depth 1 origin "$3"
        git -C "$more/$1" checkout -q --force "$3"
        git -C "$more/$1" clean -qfdx -e .pio
    fi
}

fetch fluidnc https://github.com/bdring/FluidNC 166deb85f01554be0a7fe7994489117870aaa2e3
fetch marlin https://github.com/MarlinFirmware/Marlin e7f30d6958f0f6fdb6abc2e59687c5f8fba67431
fetch g2core https://github.com/synthetos/g2 2007f9bd9b0d0a2509cceeb148203d284fac6809

[ -x "$fw/venv/bin/python3" ] || python3 -m venv "$fw/venv"
[ -x "$fw/venv/bin/pio" ] || "$fw/venv/bin/pip" install -q platformio
export PLATFORMIO_CORE_DIR=$fw/pio-core

# FluidNC: POSIX build (env linux_x86_64) plus the "Tap" stepping engine.
git -C "$more/fluidnc" checkout -q -- . && git -C "$more/fluidnc" clean -qf FluidNC/posix
git -C "$more/fluidnc" apply "$root/spike/patches/fluidnc-posix-tap.patch"
(cd "$more/fluidnc" && "$fw/venv/bin/pio" run -e linux_x86_64 > "$more/fluidnc-build.log" 2>&1)
echo "FluidNC: $more/fluidnc/.pio/build/linux_x86_64/program"

# Marlin: LINUX HAL (env linux_native), 3-axis CNC configuration, GPIO_LOGGING on.
git -C "$more/marlin" checkout -q -- .
git -C "$more/marlin" apply "$root/spike/patches/marlin-linux-cnc-config.patch"
(cd "$more/marlin" && "$fw/venv/bin/pio" run -e linux_native > "$more/marlin-build.log" 2>&1)
echo "Marlin: $more/marlin/.pio/build/linux_native/program"

# g2core: upstream sim/ (32-bit host build), linked statically against the unpacked lib32 packages.
lib32=$fw/lib32-root
if [ ! -f "$lib32/usr/lib32/libc.a" ]; then
    mkdir -p "$fw/lib32-pkgs" "$lib32"
    for pkg in lib32-glibc-2.44+r95+ga19add984c22-1 lib32-gcc-libs-16.2.1+r23+gd564253eb6c8-1; do
        f=$fw/lib32-pkgs/$pkg-x86_64.pkg.tar.zst
        [ -f "$f" ] || curl -sSfL -o "$f" "https://archive.archlinux.org/packages/l/${pkg%%-[0-9]*}/$pkg-x86_64.pkg.tar.zst"
        tar --zstd -xf "$f" -C "$lib32" usr
    done
fi
L=$lib32/usr/lib32
make -C "$more/g2core/sim" -j"$(nproc)" \
    CXX="g++ -idirafter $lib32/usr/include -B$L/ -L$L -static" \
    CC="gcc -idirafter $lib32/usr/include -B$L/ -L$L -static" > "$more/g2core-build.log" 2>&1
echo "g2core: $more/g2core/sim/build/g2core-sim"
