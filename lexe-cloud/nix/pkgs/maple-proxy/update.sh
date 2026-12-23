#!/usr/bin/env nix
#!nix shell nixpkgs#bash nixpkgs#curl nixpkgs#jq nixpkgs#nix --command bash
# shellcheck shell=bash

set -euo pipefail

OWNER="MaplePrivacyLabs"
REPO="Maple"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOURCE_FILE="$SCRIPT_DIR/source.json"
PLACEHOLDER="sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="

# The proxy ships with the Maple app, so use the latest Maple release tag.
tag="$(curl -fsSL \
  "https://api.github.com/repos/$OWNER/$REPO/releases/latest" \
  | jq -r '.tag_name')"
version="${tag#v}"
echo "Latest Maple release: $version" >&2

write_source() {
  jq -n --arg version "$version" --arg hash "$1" --arg cargo "$2" \
    '{version: $version, hash: $hash, cargoHash: $cargo}' \
    > "$SOURCE_FILE"
}

# nix-prefetch-url cannot hash the sparse checkout. For each hash, write a
# placeholder and read the actual hash from Nix's mismatch error. Capture
# the build output first so pipefail does not stop the script before awk
# can read the hash.
reported_hash() {
  local build_log
  build_log="$(nix build "path:$SCRIPT_DIR/../../..#maple-proxy" --no-link 2>&1 \
    || true)"
  printf '%s\n' "$build_log" | awk '/got:/ { print $2; exit }'
}

write_source "$PLACEHOLDER" "$PLACEHOLDER"
echo "Building with a placeholder to find the source hash" >&2
hash="$(reported_hash)"
[ -n "$hash" ] || { echo "Could not determine source hash" >&2; exit 1; }

write_source "$hash" "$PLACEHOLDER"
echo "Building with a placeholder to find cargoHash" >&2
cargo="$(reported_hash)"
[ -n "$cargo" ] || { echo "Could not determine cargoHash" >&2; exit 1; }
write_source "$hash" "$cargo"

echo "Updated $SOURCE_FILE to version $version"
