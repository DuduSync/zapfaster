#!/usr/bin/env bash
set -euo pipefail

# Builds a signed, universal (arm64-v8a + armeabi-v7a) APK without Gradle/AndroidX.
# Works on GitHub Actions (SDK build-tools) and on Termux (host-native tools in PATH).

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SDK="${ANDROID_HOME:-$HOME/tmp/opencode/sdk}"
BUILD_TOOLS="${BUILD_TOOLS:-$SDK/build-tools/36.0.0}"
ANDROID_JAR="${ANDROID_JAR:-$SDK/platforms/android-36/android.jar}"
WORK="$ROOT/.build-apk"
OUT="$ROOT/dist"
VERSION="0.1.0"

mkdir -p "$WORK/gen" "$WORK/classes" "$WORK/dex" "$OUT"

choose() {
  if command -v "$1" >/dev/null 2>&1; then command -v "$1"; else echo "$BUILD_TOOLS/$1"; fi
}

AAPT2="$(choose aapt2)"
D8="$(choose d8)"
ZIPALIGN="$(choose zipalign)"
APKSIGNER="$(choose apksigner)"

"$AAPT2" compile --dir "$ROOT/android/res" -o "$WORK/res.zip"
"$AAPT2" link \
  -I "$ANDROID_JAR" \
  --manifest "$ROOT/android/AndroidManifest.xml" \
  -o "$WORK/base.apk" \
  --java "$WORK/gen" \
  --min-sdk-version 23 \
  --target-sdk-version 36 \
  --version-code 1 \
  --version-name "$VERSION" \
  --auto-add-overlay \
  "$WORK/res.zip"

{
  find "$ROOT/android/java" -name '*.java' -print
  find "$WORK/gen" -name '*.java' -print
} > "$WORK/sources.txt"

javac -source 8 -target 8 -Xlint:-options \
  -bootclasspath "$ANDROID_JAR" \
  -classpath "$ANDROID_JAR" \
  -d "$WORK/classes" @"$WORK/sources.txt"

find "$WORK/classes" -name '*.class' -print0 | xargs -0 "$D8" \
  --release --min-api 23 --lib "$ANDROID_JAR" --output "$WORK/dex"

python3 - "$WORK/base.apk" "$WORK/dex/classes.dex" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'a', compression=zipfile.ZIP_DEFLATED) as apk:
    apk.write(sys.argv[2], 'classes.dex')
PY

STAGE="$WORK/stage"
rm -rf "$STAGE"
for abi in arm64-v8a armeabi-v7a; do
  dir="$ROOT/android/jniLibs/$abi"
  if [ ! -f "$dir/libzapfaster_core.so" ]; then
    echo "missing native core library: $dir/libzapfaster_core.so" >&2
    exit 1
  fi
  for lib in "$dir"/lib*.so; do
    [ -f "$lib" ] || continue
    mkdir -p "$STAGE/lib/$abi"
    cp "$lib" "$STAGE/lib/$abi/"
  done
done

python3 - "$WORK/base.apk" "$STAGE" <<'PY'
import os, sys, zipfile
apk_path, stage = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk_path, 'a', compression=zipfile.ZIP_DEFLATED) as apk:
    for root, _dirs, files in os.walk(stage):
        for name in files:
            full = os.path.join(root, name)
            arc = os.path.relpath(full, stage)
            apk.write(full, arc)
PY

"$ZIPALIGN" -f 4 "$WORK/base.apk" "$WORK/aligned.apk"

KS="${ZAPFASTER_KEYSTORE:-$HOME/.zapfaster/zapfaster.jks}"
PASS="${ZAPFASTER_STOREPASS:-zapfaster}"
if [ ! -f "$KS" ]; then
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair \
    -alias zapfaster -keyalg RSA -keysize 2048 -validity 10000 \
    -keystore "$KS" -storepass "$PASS" -keypass "$PASS" \
    -dname "CN=ZapFaster, OU=DuduSync, O=DuduSync, L=Santo Andre, ST=SP, C=BR" \
    >/dev/null 2>&1
fi

"$APKSIGNER" sign \
  --ks "$KS" --ks-pass "pass:$PASS" --key-pass "pass:$PASS" \
  --v1-signing-enabled true --v2-signing-enabled true \
  --out "$OUT/zapfaster-$VERSION.apk" "$WORK/aligned.apk"

echo "APK: $OUT/zapfaster-$VERSION.apk"
