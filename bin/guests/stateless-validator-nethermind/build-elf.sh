#!/usr/bin/env bash
# Rebuild elf/zec-nethermind.elf: Nethermind's stateless ZisK guest (C#,
# compiled with bflat), linked against a ZiskOS runtime built for this repo's
# ZisK version.
#
# Nethermind's published runtime package (Nethermind.ZiskOS.Runtime) targets
# the ZisK version Nethermind uses. Until it matches ours, we build the runtime
# from upstream bflat-libziskos plus bflat-libziskos-zisk-1.5.patch (the ZisK
# memory map in the linker script and the bump-pointer address). Once
# Nethermind ships a runtime for our ZisK version, drop the patch and link the
# package Nethermind's Makefile pins.
#
# Needs Docker and git; no .NET or RISC-V toolchain on the host.
#
# Every input is pinned, but two builds are not byte-identical: about 20
# 16-byte GUIDs in .rodata change from build to build. .text is the same, so
# the guest behaves the same, but its program VK changes; rebuild only when the
# sources do.
#
# Usage: build-elf.sh [--work-dir DIR]
set -euo pipefail

# Pins. Bump NETHERMIND_REF to take a new guest; ZISK_REF follows Cargo.lock.
NETHERMIND_REPO=https://github.com/NethermindEth/nethermind.git
NETHERMIND_REF=072828074cb353401798252871860043ee75d321
LIBZISKOS_REPO=https://github.com/nethermindeth/bflat-libziskos.git
LIBZISKOS_REF=a59247c8b1b51bbbe52dfbee02fc1d2e7b2d0a64
# The .NET SDK that builds the assemblies (11.0.100), by digest: the `11.0` tag
# moves with every SDK patch release. Its line must be the one Nethermind's
# global.json asks for, which the build checks.
DOTNET_SDK_LINE=11.0
DOTNET_SDK_IMAGE=mcr.microsoft.com/dotnet/sdk:11.0@sha256:df45bb838cf806ad4436aac1bf2246187824dd6b87c7c6d08b35238a33a57112

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
WORK="$REPO/target/nethermind-guest"
[[ "${1:-}" == "--work-dir" ]] && WORK="$(mkdir -p "$2" && cd "$2" && pwd)"

# The ziskos commit the workspace locks, e.g. `...#b37c63d1fd7b...`.
ZISK_REF=$(grep -A2 '^name = "ziskos"$' "$REPO/Cargo.lock" | sed -n 's/^source = ".*#\([0-9a-f]\{40\}\)"$/\1/p')
[[ -n "$ZISK_REF" ]] || { echo "error: no ziskos commit in Cargo.lock" >&2; exit 1; }
echo "ZisK $ZISK_REF, Nethermind $NETHERMIND_REF, bflat-libziskos $LIBZISKOS_REF"

checkout() { # repo ref dir
  [[ -d "$3/.git" ]] || git init -q "$3"
  git -C "$3" fetch -q --depth=1 "$1" "$2"
  git -C "$3" checkout -q --force --detach FETCH_HEAD
  git -C "$3" clean -q -fdx -e .nuget -e .dotnet-home
}

# 1. The ZiskOS runtime for our ZisK version.
LIBZISKOS="$WORK/bflat-libziskos"
# Its build runs Docker as root: clear what a previous run left the same way.
[[ -d "$LIBZISKOS" ]] && docker run --rm -v "$LIBZISKOS":/w alpine:3.20 rm -rf /w/tmp /w/output
checkout "$LIBZISKOS_REPO" "$LIBZISKOS_REF" "$LIBZISKOS"
git -C "$LIBZISKOS" apply "$HERE/bflat-libziskos-zisk-1.5.patch"
(cd "$LIBZISKOS" && ZISK_REF="$ZISK_REF" bash build/build.sh)
RUNTIME="$LIBZISKOS/output"

# 2. The guest's .NET assemblies.
NETHERMIND="$WORK/nethermind"
checkout "$NETHERMIND_REPO" "$NETHERMIND_REF" "$NETHERMIND"
GUEST=src/Nethermind/Nethermind.Stateless.ZiskGuest
# The .NET SDK line Nethermind's global.json asks for (e.g. 11.0) must be the
# pinned image's.
# No NuGet audit: it checks the packages against advisories fetched at build
# time, and Nethermind makes a warning an error, so an advisory published after
# NETHERMIND_REF would stop the build. It changes no output.
SDK=$(sed -n 's/.*"version": "\([0-9]*\.[0-9]*\)\..*/\1/p' "$NETHERMIND/global.json" | head -1)
[[ -n "$SDK" ]] || { echo "error: no SDK version in Nethermind's global.json" >&2; exit 1; }
[[ "$SDK" == "$DOTNET_SDK_LINE" ]] || {
  echo "error: Nethermind asks for .NET SDK $SDK; pin DOTNET_SDK_IMAGE to an sdk:$SDK digest in $0" >&2; exit 1; }
docker run --rm -u "$(id -u):$(id -g)" \
  -e HOME=/tmp -e DOTNET_CLI_HOME=/src/.dotnet-home -e NUGET_PACKAGES=/src/.nuget -e DOTNET_CLI_TELEMETRY_OPTOUT=1 \
  -v "$NETHERMIND":/src -w /src "$DOTNET_SDK_IMAGE" \
  dotnet build -c release -p:EnableZkEvm=true -p:NuGetAudit=false "$GUEST/Nethermind.Stateless.ZiskGuest.csproj"

# 3. Link with Nethermind's own recipe (its bflat image, flags and checks),
#    swapping only the runtime package for ours. bflat does not check the
#    signature of a local .bflat.manifest.
script=$(make -n --no-print-directory -C "$NETHERMIND/$GUEST" -o dotnet-build NUGET_PACKAGES="$NETHERMIND/.nuget" build)
mount_re='--mount type=bind,source="[^"]*\.nupkg",target=/nethermind/package/[^ ]*\.nupkg,readonly'
extlib_re='--extlib /nethermind/package/[^ ]*\.nupkg'
for re in "$mount_re" "$extlib_re"; do
  [[ $(grep -cE -- "$re" <<< "$script") == 1 ]] || { echo "error: Nethermind's build recipe changed; update $0" >&2; exit 1; }
done
script=$(sed -E \
  -e "s#$mount_re#--mount type=bind,source=\"$RUNTIME\",target=/nethermind/package,readonly#" \
  -e "s#$extlib_re#--extlib /nethermind/package/libziskos.bflat.manifest#" <<< "$script")
(cd "$NETHERMIND/$GUEST" && bash -euo pipefail <<< "$script")

mkdir -p "$HERE/elf"
cp "$NETHERMIND/$GUEST/bin/nethermind" "$HERE/elf/zec-nethermind.elf"
echo "Wrote $HERE/elf/zec-nethermind.elf — commit it."
sha256sum "$HERE/elf/zec-nethermind.elf"
