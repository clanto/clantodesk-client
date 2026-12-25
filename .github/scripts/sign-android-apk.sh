#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
# SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0
set -euo pipefail

if [[ $# != 1 || "$1" != *.apk || ! -f "$1" ]]; then
  echo "Usage: sign-android-apk.sh <apk>" >&2
  exit 2
fi

: "${ANDROID_SIGNING_KEY:?ANDROID_SIGNING_KEY is required}"
: "${ANDROID_ALIAS:?ANDROID_ALIAS is required}"
: "${ANDROID_KEY_STORE_PASSWORD:?ANDROID_KEY_STORE_PASSWORD is required}"
: "${GITHUB_OUTPUT:?GITHUB_OUTPUT is required}"

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
: "${sdk:?ANDROID_HOME or ANDROID_SDK_ROOT is required}"
tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -n 1)
if [[ ! -x "$tools/zipalign" || ! -x "$tools/apksigner" ]]; then
  echo "Android signing tools not found in $tools" >&2
  exit 1
fi

apk="$1"
# Gradle aligns the APK; signing must preserve that layout.
"$tools/zipalign" -c 4 "$apk"

umask 077
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/clantodesk-apk-sign.XXXXXX")
trap 'rm -rf "$work"' EXIT
printf '%s' "$ANDROID_SIGNING_KEY" | base64 --decode > "$work/signing.jks"

signed="${apk%.apk}-signed.apk"
args=(sign --ks "$work/signing.jks" --ks-key-alias "$ANDROID_ALIAS"
  --ks-pass env:ANDROID_KEY_STORE_PASSWORD --out "$signed")
if [[ -n "${ANDROID_KEY_PASSWORD:-}" ]]; then
  args+=(--key-pass env:ANDROID_KEY_PASSWORD)
fi
"$tools/apksigner" "${args[@]}" "$apk"
"$tools/apksigner" verify "$signed"
printf 'signedReleaseFile=%s\n' "$signed" >> "$GITHUB_OUTPUT"
