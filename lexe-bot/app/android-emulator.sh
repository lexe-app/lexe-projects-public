#!/usr/bin/env bash
set -euo pipefail

# Runs a command with a fresh headless Android emulator and passes its serial
# number in `ANDROID_SERIAL`. The script shares the system image, which is
# several GiB, but creates a temporary AVD and removes it on exit. Existing
# AVDs in `~/.android` are untouched.
#
# Android runs of `just flow` and `just flow-dev` use this script when
# ANDROID_SERIAL is unset.
#
# ```bash
# $ ./android-emulator.sh just _drive android design android scenarios
# ```
#
# To select a system image, set `LEXE_BOT_ANDROID_SYSTEM_IMAGE` to an image
# installed in the SDK at `ANDROID_SDK_ROOT`.

# The ADB server is shared, so use a unique AVD name to identify this emulator.
readonly AVD_NAME="lexe-bot-$$"
readonly BOOT_TIMEOUT_SECONDS=240
readonly SYSTEM_IMAGE="${LEXE_BOT_ANDROID_SYSTEM_IMAGE:-system-images;android-36;google_apis;arm64-v8a}"

adb=""
emulator_pid=""
serial=""
tmp_dir=""

# Stops the emulator and removes its temporary AVD on exit.
cleanup() {
  local status=$?

  trap - EXIT INT TERM

  if [[ -n $serial ]]; then
    timeout 5 "$adb" -s "$serial" emu kill &> /dev/null || true
  fi
  if [[ -n $emulator_pid ]]; then
    kill -KILL "$emulator_pid" &> /dev/null || true
    wait "$emulator_pid" 2> /dev/null || true
  fi

  if [[ -n $tmp_dir && -d $tmp_dir ]]; then
    rm -rf "$tmp_dir"
  fi

  exit "$status"
}

# Finds this run's emulator serial by its unique AVD name.
find_emulator_serial() {
  local avd_name
  local candidate

  while read -r candidate _; do
    if [[ $candidate != emulator-* ]]; then
      continue
    fi

    avd_name="$(
      "$adb" -s "$candidate" emu avd name 2> /dev/null |
        sed -n '1{s/\r$//;p;}' || true
    )"
    if [[ $avd_name == "$AVD_NAME" ]]; then
      serial="$candidate"
      return 0
    fi
  done < <("$adb" devices | tail -n +2)

  return 1
}

# Waits for the emulator to appear in ADB and finish booting.
wait_for_boot() {
  local deadline=$((SECONDS + BOOT_TIMEOUT_SECONDS))

  echo "Waiting for $AVD_NAME to boot..."
  until [[ -n $serial && $("$adb" -s "$serial" shell getprop sys.boot_completed 2> /dev/null | tr -d '\r') == 1 ]]; do
    if ! kill -0 "$emulator_pid" 2> /dev/null; then
      echo >&2 "error: Android emulator exited during boot"
      cat >&2 "$tmp_dir/emulator.log"
      return 1
    fi

    if [[ -z $serial ]]; then
      find_emulator_serial || true
    fi

    if ((SECONDS >= deadline)); then
      echo >&2 "error: Android emulator did not boot within $BOOT_TIMEOUT_SECONDS seconds"
      cat >&2 "$tmp_dir/emulator.log"
      return 1
    fi

    sleep 2
  done

  echo "$AVD_NAME booted as $serial"
}

# Boot the emulator and run the requested command.
main() {
  if [[ $# == 0 ]]; then
    echo >&2 "usage: $0 <command> [args...]"
    exit 2
  fi
  if [[ -z ${ANDROID_SDK_ROOT:-} ]]; then
    echo >&2 "error: ANDROID_SDK_ROOT is not set"
    exit 1
  fi

  local avdmanager
  local emulator

  adb="$ANDROID_SDK_ROOT/platform-tools/adb"
  emulator="$ANDROID_SDK_ROOT/emulator/emulator"
  avdmanager="$(find "$ANDROID_SDK_ROOT/cmdline-tools" \
    -path "*/bin/avdmanager" -type f -print -quit)"
  if [[ ! -x $adb || ! -x $emulator || -z $avdmanager ]]; then
    echo >&2 "error: set ANDROID_SDK_ROOT to an SDK with adb, emulator and avdmanager"
    exit 1
  fi

  tmp_dir="$(mktemp -d)"
  export ANDROID_USER_HOME="$tmp_dir/android-user"
  export ANDROID_AVD_HOME="$ANDROID_USER_HOME/avd"
  mkdir -p "$ANDROID_AVD_HOME"

  echo no | "$avdmanager" create avd \
    --force \
    --name "$AVD_NAME" \
    --package "$SYSTEM_IMAGE" \
    --device medium_phone

  "$adb" start-server &> /dev/null

  "$emulator" \
    -avd "$AVD_NAME" \
    -accel on \
    -gpu swiftshader \
    -no-audio \
    -no-boot-anim \
    -no-metrics \
    -no-snapshot \
    -no-window \
    > "$tmp_dir/emulator.log" 2>&1 &
  emulator_pid=$!

  wait_for_boot

  "$adb" -s "$serial" shell settings put global window_animation_scale 0
  "$adb" -s "$serial" shell settings put global transition_animation_scale 0
  "$adb" -s "$serial" shell settings put global animator_duration_scale 0

  ANDROID_SERIAL="$serial" "$@"
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

main "$@"
