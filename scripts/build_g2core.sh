#!/usr/bin/env bash
# Fetches g2core at a pinned commit into the gitignored firmware/g2core/ and builds its upstream host simulator
# firmware/g2core/sim/build/g2core-sim (`make -C sim`, no patch). Needs git, python3, make and a C++ toolchain (g++).
# The simulator is a 32-bit program (-m32). With the system's 32-bit libraries (Ubuntu: g++-multilib) it is built as is;
# otherwise (Arch) the 32-bit C library and libgcc are unpacked in user space from two pinned, sha256-checked packages
# into firmware/lib32-root/ and the program is linked statically. No root. Safe to run twice: the second run changes
# nothing. The firmware is a separate GPL program that we only run, never link or vendor (ADR ad4v).
set -euo pipefail

# No dirname here: the tool check below must be the first thing that can fail, with one line.
HERE=${BASH_SOURCE[0]%/*}
[ "$HERE" != "${BASH_SOURCE[0]}" ] || HERE=.
ROOT=$(cd "$HERE/.." && pwd)
FW=$ROOT/firmware
SRC=$FW/g2core
COMMIT=2007f9bd9b0d0a2509cceeb148203d284fac6809
PROGRAM=$SRC/sim/build/g2core-sim
LIB32=$FW/lib32-root
PKGDIR=$FW/lib32-pkgs
ARCHIVE=https://archive.archlinux.org/packages/l
# Package file name and sha256 of the two Arch packages the spike built with (the archive keeps old packages).
PKGS=(
    "lib32-glibc 2.44+r95+ga19add984c22-1 ab5dd83028d075aa3ea0a03eab1f01121aaf77d1f7e4b606d7cc6c9dab5aa963"
    "lib32-gcc-libs 16.2.1+r23+gd564253eb6c8-1 21fde8d5c5fda174b0277515fb6e49a450763a9c8a05f1956f719779e459465a"
)

for tool in git python3 make g++; do
    command -v "$tool" > /dev/null || { echo "error: $tool is not installed (needed to build g2core)" >&2; exit 1; }
done

mkdir -p "$FW"

# Does a 32-bit C++ program with the standard library compile, link and run with what the system has?
system_multilib() {
    local dir
    dir=$(mktemp -d "$FW/g2core-probe.XXXXXX")
    printf '#include <string>\n#include <cmath>\nint main() { std::string s("x"); return s.size() == 1 && std::sqrt(4.0) == 2.0 ? 0 : 1; }\n' > "$dir/probe.cpp"
    local ok=1
    (cd "$dir" && g++ -m32 probe.cpp -o probe > /dev/null 2>&1 && ./probe) > /dev/null 2>&1 || ok=0
    rm -rf "$dir"
    [ "$ok" = 1 ]
}

# Verifies (fetching when missing) the pinned packages and unpacks them once; sets L32 to the library directory.
unpack_lib32() {
    local entry name version sha file
    for entry in "${PKGS[@]}"; do
        read -r name version sha <<< "$entry"
        file=$PKGDIR/$name-$version-x86_64.pkg.tar.zst
        if [ ! -f "$file" ]; then
            command -v curl > /dev/null || { echo "error: curl is not installed (needed to fetch $name)" >&2; exit 1; }
            mkdir -p "$PKGDIR"
            curl -sSfL -o "$file" "$ARCHIVE/$name/$name-$version-x86_64.pkg.tar.zst" \
                || { rm -f "$file"; echo "error: cannot download $name-$version from the Arch archive" >&2; exit 1; }
        fi
        [ "$(sha256sum "$file" | cut -d' ' -f1)" = "$sha" ] \
            || { echo "error: $name-$version does not match its pinned sha256" >&2; exit 1; }
    done
    if [ "$(cat "$LIB32/.sha256" 2> /dev/null || true)" != "$(printf '%s\n' "${PKGS[@]}" | sha256sum | cut -c1-16)" ]; then
        command -v zstd > /dev/null || { echo "error: zstd is not installed (needed to unpack the 32-bit libraries)" >&2; exit 1; }
        rm -rf "$LIB32"
        mkdir -p "$LIB32"
        for entry in "${PKGS[@]}"; do
            read -r name version sha <<< "$entry"
            tar --zstd -xf "$PKGDIR/$name-$version-x86_64.pkg.tar.zst" -C "$LIB32" usr
        done
        printf '%s\n' "${PKGS[@]}" | sha256sum | cut -c1-16 > "$LIB32/.sha256"
    fi
    L32=$LIB32/usr/lib32
}

if system_multilib; then
    MODE=system
    WANT="$COMMIT system"
else
    if ! grep -qx 'ID=arch' /etc/os-release 2> /dev/null; then
        echo "error: no 32-bit C++ toolchain; install g++-multilib (Debian/Ubuntu) or the 32-bit glibc and libstdc++ for your distribution" >&2
        exit 1
    fi
    MODE=lib32
    unpack_lib32
    WANT="$COMMIT lib32 $(cat "$LIB32/.sha256")"
fi

if [ ! -d "$SRC/.git" ]; then
    git init -q "$SRC"
    git -C "$SRC" remote add origin https://github.com/synthetos/g2
fi
if [ "$(git -C "$SRC" rev-parse -q --verify HEAD 2> /dev/null || true)" != "$COMMIT" ]; then
    git -C "$SRC" fetch -q --depth 1 origin "$COMMIT" \
        || { echo "error: cannot fetch g2core $COMMIT from github.com/synthetos/g2" >&2; exit 1; }
    git -C "$SRC" checkout -q --force "$COMMIT"
    rm -f "$FW/g2core.build-stamp"
fi

STAMP=$FW/g2core.build-stamp
if [ ! -f "$STAMP" ] || [ "$(cat "$STAMP")" != "$WANT" ] || [ ! -x "$PROGRAM" ]; then
    if [ "$MODE" = system ]; then
        make -C "$SRC/sim" -j"$(nproc)" > "$FW/g2core-build.log" 2>&1 \
            || { echo "error: the g2core build failed, see $FW/g2core-build.log" >&2; exit 1; }
    else
        make -C "$SRC/sim" -j"$(nproc)" \
            CXX="g++ -idirafter $LIB32/usr/include -B$L32/ -L$L32 -static" \
            CC="gcc -idirafter $LIB32/usr/include -B$L32/ -L$L32 -static" > "$FW/g2core-build.log" 2>&1 \
            || { echo "error: the g2core build failed, see $FW/g2core-build.log" >&2; exit 1; }
    fi
    echo "$WANT" > "$STAMP"
    echo "built ($MODE 32-bit libraries)"
else
    echo "program up to date ($MODE 32-bit libraries)"
fi
echo "g2core commit $COMMIT"
echo "built $PROGRAM"
