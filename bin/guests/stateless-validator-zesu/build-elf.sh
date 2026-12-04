#!/usr/bin/env bash
# Rebuild elf/zec-zesu.elf: zesu (Consensys' stateless EVM block executor, in
# Zig) as a ZisK guest, from zesu-zkvm's ZisK target.
#
# zesu-zkvm targets the ZisK version it pins. Until it matches ours,
# zesu-zkvm-zisk-1.5.patch moves its linker script and host to the ZisK 1.5
# memory map. libziskos is built from the ZisK commit in Cargo.lock.
#
# Needs git, curl, and the ZisK Rust toolchain (`cargo-zisk toolchain install`).
# Downloads its own Zig.
#
# Usage: build-elf.sh [--work-dir DIR]
set -euo pipefail

# Pins. ZISK_REF follows Cargo.lock.
ZESU_ZKVM_REPO=https://github.com/Consensys-Incorporated/zesu-zkvm.git
ZESU_ZKVM_REF=0c1267f09468e47966bf03175c0203fcf66c4f4d
ZESU_REPO=https://github.com/Consensys/zesu.git
ZESU_REF=61c5c78845dabbb9cd2112f3274b20bb39f2afbf
ZISK_REPO=https://github.com/0xPolygonHermez/zisk.git
ZIG_VERSION=0.16.0
ZIG_SHA256=70e49664a74374b48b51e6f3fdfbf437f6395d42509050588bd49abe52ba3d00

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
WORK="$REPO/target/zesu-guest"
[[ "${1:-}" == "--work-dir" ]] && WORK="$(mkdir -p "$2" && cd "$2" && pwd)"
mkdir -p "$WORK"

ZISK_REF=$(grep -A2 '^name = "ziskos"$' "$REPO/Cargo.lock" | sed -n 's/^source = ".*#\([0-9a-f]\{40\}\)"$/\1/p')
[[ -n "$ZISK_REF" ]] || { echo "error: no ziskos commit in Cargo.lock" >&2; exit 1; }
echo "ZisK $ZISK_REF, zesu-zkvm $ZESU_ZKVM_REF, zesu $ZESU_REF, Zig $ZIG_VERSION"

checkout() { # repo ref dir
  [[ -d "$3/.git" ]] || git init -q "$3"
  git -C "$3" fetch -q --depth=1 "$1" "$2"
  git -C "$3" checkout -q --force --detach FETCH_HEAD
}

# Zig, checksum-verified.
ZIG_DIR="$WORK/zig-x86_64-linux-$ZIG_VERSION"
if [[ ! -x "$ZIG_DIR/zig" ]]; then
  tarball="$WORK/zig.tar.xz"
  curl -fsSL -o "$tarball" "https://ziglang.org/download/$ZIG_VERSION/zig-x86_64-linux-$ZIG_VERSION.tar.xz"
  echo "$ZIG_SHA256  $tarball" | sha256sum -c -
  tar -xf "$tarball" -C "$WORK"
  rm "$tarball"
fi
export PATH="$ZIG_DIR:$PATH"

checkout "$ZISK_REPO" "$ZISK_REF" "$WORK/zisk"
checkout "$ZESU_REPO" "$ZESU_REF" "$WORK/zesu"
checkout "$ZESU_ZKVM_REPO" "$ZESU_ZKVM_REF" "$WORK/zesu-zkvm"
git -C "$WORK/zesu-zkvm" apply "$HERE/zesu-zkvm-zisk-1.5.patch"

# libziskos for our ZisK version, then the guest against the pinned zesu.
cd "$WORK/zesu-zkvm/zisk"
rm -f lib/libziskos_staticlib.a
make lib/libziskos_staticlib.a ZISK_DIR="$WORK/zisk"
zig build -Doptimize=ReleaseFast --fork="$WORK/zesu"

mkdir -p "$HERE/elf"
cp zig-out/bin/zesu-zisk "$HERE/elf/zec-zesu.elf"
echo "Wrote $HERE/elf/zec-zesu.elf — commit it."
sha256sum "$HERE/elf/zec-zesu.elf"
