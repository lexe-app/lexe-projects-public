#!/usr/bin/env nix
#!nix shell nixpkgs#bash nixpkgs#curl nixpkgs#jq nixpkgs#nix --command bash
# shellcheck shell=bash

set -euo pipefail

OWNER="tinfoilsh"
REPO="tinfoil-proxy"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOURCE_FILE="$SCRIPT_DIR/source.json"

# Latest release tag, e.g. "v0.3.0".
tag="$(curl -fsSL \
  "https://api.github.com/repos/$OWNER/$REPO/releases/latest" \
  | jq -r '.tag_name')"
version="${tag#v}"
echo "Latest Tinfoil Proxy release: $version" >&2

# Tags can move, so fetch the source by commit. GitHub's commits endpoint
# resolves annotated tags to their commits.
rev="$(curl -fsSL \
  "https://api.github.com/repos/$OWNER/$REPO/commits/$tag" \
  | jq -r '.sha')"
echo "Commit: $rev" >&2

# fetchFromGitHub uses the NAR hash of the unpacked commit tarball.
hash="$(nix hash convert --hash-algo sha256 --to sri \
  "$(nix-prefetch-url --unpack \
    "https://github.com/$OWNER/$REPO/archive/$rev.tar.gz")")"

# Write a placeholder vendorHash and read the actual hash from Nix's
# mismatch error. Capture the build output first so pipefail does not
# stop the script before awk can read the hash.
write_source() {
  jq -n --arg version "$version" --arg rev "$rev" --arg hash "$hash" \
    --arg vendor "$1" \
    '{version: $version, rev: $rev, hash: $hash, vendorHash: $vendor}' \
    > "$SOURCE_FILE"
}
write_source "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
echo "Building with a placeholder to find vendorHash" >&2
# The vendor hash is the same on every system. The flake exposes only
# Linux packages, so call the package for this machine with the flake's
# nixpkgs.
flake="$(cd "$SCRIPT_DIR/../../.." && pwd)"
pkgs="(builtins.getFlake \"path:$flake\").inputs.nixpkgs.legacyPackages"
build_log="$(nix build --impure --no-link --expr \
  "$pkgs.\${builtins.currentSystem}.callPackage $SCRIPT_DIR { }" \
  2>&1 || true)"
vendor="$(printf '%s\n' "$build_log" | awk '/got:/ { print $2; exit }')"
[ -n "$vendor" ] || { echo "Could not determine vendorHash" >&2; exit 1; }
write_source "$vendor"

echo "Updated $SOURCE_FILE to version $version"
