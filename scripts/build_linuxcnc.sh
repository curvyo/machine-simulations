#!/usr/bin/env bash
# Builds a pinned LinuxCNC release in user space under the gitignored firmware/ directory (spec td2h, Frage x3vg way B):
# no sudo, no system packages beyond a C/C++ toolchain, git, curl and tar. The missing parts (Tcl/Tk 8.6, Boost.Python,
# Python 3.11, autotools, libraries) come from conda-forge through a pinned micromamba into firmware/lcnc-env; LinuxCNC
# is patched to serve linuxcncrsh on 127.0.0.1 only (firmware-patches/linuxcnc-rsh-loopback.patch) and configured for uspace (no real-time kernel) and run in place from firmware/linuxcnc-src. Safe to run twice: the
# second run changes nothing. LinuxCNC is a separate GPL-2.0 program that we only run, never link or vendor (ADR ad4v).
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
FW=$ROOT/firmware
TAG=v2.9.9
COMMIT=633d4706483327ef946c1acb96833dae8b497d60
MAMBA_VERSION=2.10.0
ENV=$FW/lcnc-env
SRC=$FW/linuxcnc-src
PATCH=$ROOT/firmware-patches/linuxcnc-rsh-loopback.patch
STAMP=$SRC/.machsim-built
WANT="$TAG $COMMIT $(sha256sum "$PATCH" | cut -c1-12)"

for tool in git curl tar bzip2 gcc g++ make; do
    command -v "$tool" > /dev/null || { echo "error: missing program '$tool' (install it with your package manager)" >&2; exit 1; }
done

if [ -f "$STAMP" ] && [ "$(cat "$STAMP")" = "$WANT" ] && [ -x "$SRC/bin/rtapi_app" ]; then
    echo "LinuxCNC $(cat "$SRC/VERSION") ($TAG, $COMMIT) already built in $SRC"
    exit 0
fi

mkdir -p "$FW/mm"
export MAMBA_ROOT_PREFIX=$FW/mm/root
if [ ! -x "$FW/mm/bin/micromamba" ]; then
    curl -fsSL "https://micro.mamba.pm/api/micromamba/linux-64/$MAMBA_VERSION" | tar -xj -C "$FW/mm" bin/micromamba
fi
if [ ! -x "$ENV/bin/python3" ]; then
    "$FW/mm/bin/micromamba" create -y -q -p "$ENV" -c conda-forge \
        python=3.11.18 "tk=8.6.13" libboost-devel=1.92.0 libboost-python-devel=1.92.0 libtirpc libusb readline libglu \
        autoconf automake libtool pkg-config make psutil setuptools procps-ng gettext intltool
fi
"$ENV/bin/python3" -c 'import yapps' 2> /dev/null || "$ENV/bin/python3" -m pip install -q yapps2==2.2.0

if [ ! -d "$SRC/.git" ]; then
    git clone -q --depth 1 --branch "$TAG" https://github.com/LinuxCNC/linuxcnc "$SRC"
fi
if [ "$(git -C "$SRC" rev-parse HEAD)" != "$COMMIT" ]; then
    echo "error: $SRC is not $COMMIT ($TAG); delete it and run again" >&2
    exit 1
fi

# linuxcncrsh binds every interface; the patch (one line) makes it bind 127.0.0.1 only. Applied once.
if git -C "$SRC" apply --reverse --check "$PATCH" 2> /dev/null; then
    echo "loopback patch already applied"
else
    git -C "$SRC" apply "$PATCH"
    echo "loopback patch applied"
fi

cd "$SRC/src"
export PATH=$ENV/bin:$PATH PKG_CONFIG_PATH=$ENV/lib/pkgconfig
export CPPFLAGS="-I$ENV/include" LDFLAGS="-L$ENV/lib -Wl,-rpath,$ENV/lib"
./autogen.sh > "$FW/lcnc-autogen.log" 2>&1
./configure --with-realtime=uspace --disable-gtk --disable-gtk2 --without-libmodbus \
    --with-python="$ENV/bin/python3" --with-boost-python=boost_python311 \
    --with-tclConfig="$ENV/lib/tclConfig.sh" --with-tkConfig="$ENV/lib/tkConfig.sh" \
    --disable-build-documentation --disable-check-runtime-deps --disable-nls > "$FW/lcnc-configure.log" 2>&1 \
    || { echo "error: configure failed, see $FW/lcnc-configure.log (last line: $(tail -1 "$FW/lcnc-configure.log"))" >&2; exit 1; }
# GENERATED_MANPAGES= skips the man pages (they need asciidoc).
make -j"$(nproc)" GENERATED_MANPAGES= > "$FW/lcnc-make.log" 2>&1 \
    || { echo "error: make failed, see $FW/lcnc-make.log" >&2; exit 1; }

# What the launcher sources: LinuxCNC's run-in-place environment plus our Python and Tcl.
cat > "$FW/linuxcnc-env.sh" <<ENVSH
unset DISPLAY
. "$SRC/scripts/rip-environment" > /dev/null
export PATH="$ENV/bin:\$PATH"
ENVSH
echo "$WANT" > "$STAMP"
echo "LinuxCNC $(cat "$SRC/VERSION") ($TAG, $COMMIT) built in $SRC; environment: $FW/linuxcnc-env.sh"
