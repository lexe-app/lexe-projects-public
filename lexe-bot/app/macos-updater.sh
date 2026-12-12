#!/usr/bin/env bash
set -euo pipefail

# Prints Sparkle's feed and key for deployment $1's Mac app, as lines for
# $GITHUB_ENV, whose FLUTTER_XCODE_ variables reach the app's Info.plist: the
# appcast at the deployment's backend, and its release key in base64. Both
# come from public/lexe-bot/core/src/deploy.rs, which `lexebot` trusts too.
# The app takes one key, so a deployment with none or more is refused.

die() {
  echo >&2 "error: $*"
  exit 1
}

[ "$#" -eq 1 ] || die "usage: $0 <staging|prod>"
case $1 in
  staging) name=STAGING variant=Staging ;;
  prod) name=PROD variant=Prod ;;
  *) die "No deployment $1" ;;
esac
deploy_rs=$(dirname "$0")/../../public/lexe-bot/core/src/deploy.rs

# The backend of `Origins::<name>`.
origin=$(awk -v start="pub const $name: Self = Self {" '
  index($0, start) { found = 1 }
  found && match($0, /backend: "[^"]*"/) {
    print substr($0, RSTART + 10, RLENGTH - 11)
    exit
  }
' "$deploy_rs")
[[ $origin == https://* ]] || die "deploy.rs names no backend for $1"

# The arm of `release_keys` for the deployment: `&[]`, or `&Self::<const>`.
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
  "&[]") die "$1 has no release key, so its Mac app couldn't update" ;;
  "&Self::"*) const=${keys#&Self::} ;;
  *) die "deploy.rs's release keys for $1 read \"$keys\"" ;;
esac

# The hex of each key in the const, from its name to its closing `];`.
hexes=$(awk -v start="const $const: " '
  index($0, start) { found = 1 }
  found { print }
  found && /\];/ { exit }
' "$deploy_rs" | grep -oE '"[0-9a-f]{64}"' | tr -d '"') || true
count=$(grep -c . <<< "$hexes") || true
[ "$count" -eq 1 ] || die "$1 has $count release keys, not the 1 the app takes"

key=$(xxd -r -p <<< "$hexes" | base64)
echo "FLUTTER_XCODE_LEXE_BOT_UPDATE_FEED=$origin/releases/app/macos/appcast.xml"
echo "FLUTTER_XCODE_LEXE_BOT_UPDATE_KEY=$key"
