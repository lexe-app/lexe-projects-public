#!/usr/bin/env bash
set -euo pipefail

# Upload a flavor's Android app bundle to its app's internal track on Google
# Play, released to its testers at once, if not already uploaded for this
# version code. The bundle is by default where `just build appbundle --flavor
# <flavor> --release` writes it, built with
# `--dart-define=LEXE_BOT_GOOGLE_PLAY=true` so that it takes no payment.
# Needs fastlane, and the service account's JSON key in SUPPLY_JSON_KEY_DATA.

if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
  echo >&2 "usage: $0 <staging|prod> <version_code> [<path/to/app.aab>]"
  exit 1
fi
case $1 in
  staging | prod) ;;
  *)
    echo >&2 "error: Google Play has no $1 app"
    exit 1
    ;;
esac
if [[ -z ${SUPPLY_JSON_KEY_DATA:-} ]]; then
  echo >&2 "error: SUPPLY_JSON_KEY_DATA holds no service account key"
  exit 1
fi

flavor="$1"
version_code="$2"
aab="$(readlink -f "${3:-build/app/outputs/bundle/${flavor}Release/app-$flavor-release.aab}")"
export SUPPLY_TRACK="${SUPPLY_TRACK:-internal}"

# Skip uploading if the version code already exists on the track, as when a
# run is re-run.
has_version_code="$(just android-google-play-has-version-code "$flavor" "$version_code")"
if [[ $has_version_code == "true" ]]; then
  echo >&2 "SKIP: $flavor's $SUPPLY_TRACK track on Google Play has version code $version_code"
  exit 0
fi

# Only the bundle: the store listing, its images and screenshots, and the
# release notes are left as they are in the Play Console. Play names the
# release after the bundle's version name.
set -x
LEXE_BOT_FLAVOR="$flavor" \
  SUPPLY_SKIP_UPLOAD_METADATA="${SUPPLY_SKIP_UPLOAD_METADATA:-true}" \
  SUPPLY_SKIP_UPLOAD_CHANGELOGS="${SUPPLY_SKIP_UPLOAD_CHANGELOGS:-true}" \
  SUPPLY_SKIP_UPLOAD_IMAGES="${SUPPLY_SKIP_UPLOAD_IMAGES:-true}" \
  SUPPLY_SKIP_UPLOAD_SCREENSHOTS="${SUPPLY_SKIP_UPLOAD_SCREENSHOTS:-true}" \
  just fastlane-android supply --aab "$aab"
