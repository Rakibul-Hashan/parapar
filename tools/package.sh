#!/bin/bash
# Collects the built files in dist/ under the names that the website and the app download,
# and writes the notes of the release. Run it after the Windows and Android builds.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
folder=target/package/parapar-$version

rm -rf dist target/package
mkdir -p dist "$folder"

if [ -f android/build/parapar.apk ]; then
    cp android/build/parapar.apk dist/Parapar-Android.apk
    if [ -f android/build/parapar-control.apk ]; then
        cp android/build/parapar-control.apk dist/Parapar-Android-Control.apk
    fi
elif [ -d "android/signed/$version" ]; then
    cp "android/signed/$version"/*.apk dist/
else
    # Android accepts an update only with the same signature, so an unsigned app is of no use.
    echo "::warning::The Android signing key is not set. Using the Android app of the last release."
    gh release download --dir dist --pattern 'Parapar-Android*.apk' ||
        echo "::warning::There is no earlier Android app. This release has none."
fi

tools/check-exe.sh target/x86_64-pc-windows-gnu/release/parapar.exe
cp target/x86_64-pc-windows-gnu/release/parapar.exe README.md CHANGELOG.md LICENSE android/BouncyCastle-LICENSE.txt "$folder/"
cp assets/fonts/Urbanist-LICENSE.txt assets/fonts/Phosphor-LICENSE.txt "$folder/"
cp assets/display-driver/LICENSE.txt "$folder/Virtual-Display-Driver-LICENSE.txt"
if [ -f dist/Parapar-Android.apk ]; then cp dist/Parapar-Android.apk "$folder/parapar.apk"; fi
(cd target/package && zip -qrX ../../dist/Parapar-Windows.zip "parapar-$version")
# The program installs itself when it has this name.
cp target/x86_64-pc-windows-gnu/release/parapar.exe dist/Parapar-Setup.exe
(cd dist && sha256sum -- * > SHA256SUMS.txt)

awk -v heading="## [$version]" 'index($0, "## [") == 1 { on = index($0, heading) == 1; next } on' CHANGELOG.md > target/release-notes.md
grep -q '[^[:space:]]' target/release-notes.md || { echo "CHANGELOG.md has no section for $version" >&2; exit 1; }
ls -l dist
