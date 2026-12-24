#!/usr/bin/env bash
set -euo pipefail

# Upload an Android App Bundle to the selected flavor's Google Play app.
# By default, the upload goes to the internal track and releases to its
# testers immediately. Set SUPPLY_TRACK to select a different track.
#
# The default bundle path is the output of
# `just build appbundle --flavor <flavor> --release`. Build with
# `--dart-define=LEXE_BOT_GOOGLE_PLAY=true` to disable in-app payments.
# The upload needs fastlane and a service account JSON key in SUPPLY_JSON_KEY_DATA.

if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
  echo >&2 "usage: $0 <staging|prod> <version_code> [<path/to/app.aab>]"
  exit 1
fi
case $1 in
  staging | prod) ;;
  *)
    echo >&2 "error: unknown flavor '$1'. Choose staging or prod."
    exit 1
    ;;
esac
if [[ -z ${SUPPLY_JSON_KEY_DATA:-} ]]; then
  echo >&2 "error: set SUPPLY_JSON_KEY_DATA to the service account JSON key"
  exit 1
fi

flavor="$1"
version_code="$2"
aab="$(readlink -f "${3:-build/app/outputs/bundle/${flavor}Release/app-$flavor-release.aab}")"
export SUPPLY_TRACK="${SUPPLY_TRACK:-internal}"

# A retry can find the version code already on the track. Skip that upload.
has_version_code="$(just android-google-play-has-version-code "$flavor" "$version_code")"
if [[ $has_version_code == "true" ]]; then
  echo >&2 "SKIP: Google Play already has $flavor on the $SUPPLY_TRACK track at version code $version_code"
  exit 0
fi

# By default, upload only the bundle and keep the listing, images,
# screenshots, and release notes in the Play Console. Google Play uses the
# bundle's version name for the release.
set -x
LEXE_BOT_FLAVOR="$flavor" \
  SUPPLY_SKIP_UPLOAD_METADATA="${SUPPLY_SKIP_UPLOAD_METADATA:-true}" \
  SUPPLY_SKIP_UPLOAD_CHANGELOGS="${SUPPLY_SKIP_UPLOAD_CHANGELOGS:-true}" \
  SUPPLY_SKIP_UPLOAD_IMAGES="${SUPPLY_SKIP_UPLOAD_IMAGES:-true}" \
  SUPPLY_SKIP_UPLOAD_SCREENSHOTS="${SUPPLY_SKIP_UPLOAD_SCREENSHOTS:-true}" \
  just fastlane-android supply --aab "$aab"
