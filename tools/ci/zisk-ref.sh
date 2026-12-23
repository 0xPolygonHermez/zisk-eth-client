#!/usr/bin/env bash
# Print the git SHA of the 0xPolygonHermez/zisk repo that matches the zisk-sdk
# the root Cargo.lock pins. Used by CI and by the guests' build-elf.sh.
#
# Usage: tools/ci/zisk-ref.sh
set -euo pipefail

ZISK_REPO=https://github.com/0xPolygonHermez/zisk.git
LOCK="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/Cargo.lock"

# The zisk-sdk [[package]] block.
block="$(awk '
  /^\[\[package\]\]/      { in_zisk = 0 }
  /^name = "zisk-sdk"$/   { in_zisk = 1 }
  in_zisk                 { print }
' "$LOCK")"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' <<<"$block")"
source="$(sed -n 's/^source = "\(.*\)"$/\1/p' <<<"$block")"

ref=""
case "$source" in
  git+*)
    # Git dependency: the lock pins the exact SHA after '#'.
    ref="${source##*#}"
    ;;
  registry+*)
    # crates.io dependency: map the crate version to a repo ref and resolve it
    # to a SHA. Prefer the v<version> release tag; fall back to the
    # pre-develop-<version> branch while the tag isn't published yet. The
    # trailing ^{} pattern peels annotated tags to their commit SHA (that line
    # sorts after the tag line, so take the last one); it matches nothing for
    # lightweight tags/branches.
    for candidate in "refs/tags/v$version" "refs/heads/pre-develop-$version"; do
      ref="$(git ls-remote "$ZISK_REPO" "$candidate" "$candidate^{}" | awk 'END { print $1 }')"
      if [[ -n "$ref" ]]; then
        echo "Matched zisk-sdk $version to $candidate" >&2
        break
      fi
    done
    ;;
esac

[[ "$ref" =~ ^[0-9a-f]{40}$ ]] || {
  echo "ERROR: could not resolve a ZisK repo SHA for zisk-sdk (version='$version', source='$source')." >&2
  echo "Expected a git-pinned zisk-sdk in Cargo.lock, or a v$version tag / pre-develop-$version branch on 0xPolygonHermez/zisk." >&2
  exit 1
}
echo "$ref"
