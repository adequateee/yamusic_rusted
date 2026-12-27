#!/bin/bash
# Собирает релизный APK для arm64-v8a через Gradle + UniFFI + Rust (для CI и Linux).
# Нужны ANDROID_HOME (SDK с NDK, build-tools и platforms) и JAVA_HOME.
# Подпись: ключ из ANDROID_KEYSTORE (base64), ANDROID_KEYSTORE_PASSWORD и ANDROID_KEY_ALIAS.
# Результат: target/apk/yamusic_rusted-arm64-v8a.apk.
set -euo pipefail
cd "$(dirname "$0")/.."
KS=""
trap 'rm -f "${KS:-}"' EXIT

: "${ANDROID_HOME:?ANDROID_HOME не задан}"
: "${JAVA_HOME:?JAVA_HOME не задан}"

OUT=target/apk
mkdir -p "$OUT"
rm -f "$OUT/yamusic_rusted-arm64-v8a.apk"

if [ -n "${ANDROID_KEYSTORE:-}" ]; then
  KS="$(pwd)/$OUT/release.keystore"
  install -m 600 /dev/null "$KS"
  printf '%s' "$ANDROID_KEYSTORE" | base64 -d > "$KS"
  export ANDROID_KEYSTORE_PATH="$KS"
fi

chmod +x android/gradlew
(cd android && ./gradlew assembleRelease -PrustAbis=arm64-v8a -PrustProfile=release --no-daemon)

cp android/app/build/outputs/apk/release/app-release.apk "$OUT/yamusic_rusted-arm64-v8a.apk"

BT=$(ls -d "$ANDROID_HOME/build-tools"/*/ | sort -V | tail -1 | sed 's:/$::')
"$BT/apksigner" verify "$OUT/yamusic_rusted-arm64-v8a.apk"
ls -l "$OUT/yamusic_rusted-arm64-v8a.apk"
