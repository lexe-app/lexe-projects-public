#!/usr/bin/env bash
set -euo pipefail

# Read the deployment's backend URL and release key from ../core/src/deploy.rs,
# which `lexebot` also uses. The Mac app accepts exactly one release key.
# Print the appcast URL and base64-encoded key as FLUTTER_XCODE_ assignments
# for $GITHUB_ENV. Flutter passes these values to the app's Info.plist.

die() {
  echo >&2 "error: $*"
  exit 1
}

[ "$#" -eq 1 ] || die "usage: $0 <staging|prod>"
case $1 in
  staging) name=STAGING variant=Staging ;;
  prod) name=PROD variant=Prod ;;
  *) die "Unknown deployment $1. Use staging or prod." ;;
esac
deploy_rs=$(dirname "$0")/../core/src/deploy.rs

# The backend of `Origins::<name>`.
origin=$(awk -v start="pub const $name: Self = Self {" '
  index($0, start) { found = 1 }
  found && match($0, /backend: "[^"]*"/) {
    print substr($0, RSTART + 10, RLENGTH - 11)
    exit
  }
' "$deploy_rs")
[[ $origin == https://* ]] || die "No HTTPS backend URL in deploy.rs for $1"

# Read the deployment arm of `release_keys`. Expect `&[]` or `&Self::<const>`.
keys=$(awk -v arm="Self::$variant => " '
  /pub const fn release_keys/ { found = 1 }
  found && index($0, arm) {
    sub(/.*=> /, "")
    sub(/,$/, "")
    print
    exit
  }
' "$deploy_rs")
case $keys in
  "&[]") die "$1 has no release key. The Mac app needs exactly one." ;;
  "&Self::"*) const=${keys#&Self::} ;;
  *) die "Unrecognized release key expression for $1 in deploy.rs. Found \"$keys\"" ;;
esac

# Extract the hex keys from the constant through its closing `];`.
hexes=$(awk -v start="const $const: " '
  index($0, start) { found = 1 }
  found { print }
  found && /\];/ { exit }
' "$deploy_rs" | grep -oE '"[0-9a-f]{64}"' | tr -d '"') || true
count=$(grep -c . <<< "$hexes") || true
[ "$count" -eq 1 ] || die "$1 has $count release keys. The Mac app needs exactly one."

key=$(xxd -r -p <<< "$hexes" | base64)
echo "FLUTTER_XCODE_LEXE_BOT_UPDATE_FEED=$origin/releases/app/macos/appcast.xml"
echo "FLUTTER_XCODE_LEXE_BOT_UPDATE_KEY=$key"
