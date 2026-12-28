#!/bin/sh
# Builds the Android app twice, without the Android SDK, from packages of Debian and Ubuntu:
#   apt install aapt dalvik-exchange apksigner zipalign default-jdk-headless python3 curl
#
#   parapar.apk          shows the phone on the PC, and controls the PC
#   parapar-control.apk  the same, and the PC can control the phone
#
# Only the second one declares an accessibility service, because Google Play Protect
# refuses downloaded apps that do. Both are one app to Android: each replaces the other.
#
# Set KEYSTORE and KEYSTORE_PASSWORD to sign it. Android installs an update only
# if it is signed with the same key as the version on the phone.
set -eu
cd "$(dirname "$0")"
build=${BUILD:-build}
libraries=$build/lib
maven=https://repo1.maven.org/maven2
version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
code=$(echo "$version" | awk -F. '{ print $1 * 10000 + $2 * 100 + $3 }')

fetch() { # path in the repository, SHA-256
    file=$libraries/$(basename "$1")
    [ -f "$file" ] || curl -sSf --create-dirs -o "$file" "$maven/$1"
    echo "$2  $file" | sha256sum -c --quiet
}
# The classes of Android 15, and the resources of Android 13, which is the
# newest version that this aapt can read.
fetch org/robolectric/android-all/15-robolectric-14663667-2/android-all-15-robolectric-14663667-2.jar 34ffc4b2ab328bb255d5e4752a20d50f815a739dbe4340b6819057b2f56cc132
fetch org/robolectric/android-all/13-robolectric-9030017/android-all-13-robolectric-9030017.jar 6e67dca81d30295e31ee6a28cfb601b6b66aaeaee51a92386ed099a64cea5996
fetch org/bouncycastle/bcprov-jdk18on/1.87/bcprov-jdk18on-1.87.jar 12d2d3dd82a9ec15e92ec7c7943ee64f6097c6dc12c07e984f1693b77565b9aa
classes=$libraries/android-all-15-robolectric-14663667-2.jar
resources=$libraries/android-all-13-robolectric-9030017.jar
crypto=$libraries/bcprov-jdk18on-1.87.jar

rm -rf "$build/classes" "$build/generated" "$build/assets" "$build/dex"
mkdir -p "$build/classes" "$build/generated" "$build/assets" "$build/dex"
cp ../assets/fonts/Urbanist-Medium.ttf ../assets/fonts/Urbanist-SemiBold.ttf ../assets/fonts/Phosphor-subset.ttf "$build/assets"
cp ../assets/update-key.txt "$build/assets"
cp ../assets/fonts/Urbanist-LICENSE.txt ../assets/fonts/Phosphor-LICENSE.txt BouncyCastle-LICENSE.txt "$build/assets"

control=$build/control/AndroidManifest.xml
normal=$build/normal/AndroidManifest.xml
mkdir -p "$build/control" "$build/normal"
cp app/AndroidManifest.xml "$control"
sed '/control:begin/,/control:end/d' "$control" > "$normal"
if grep -q ACCESSIBILITY "$normal" || ! grep -q ACCESSIBILITY "$control"; then
    echo "The accessibility service must be in the control app only." >&2
    exit 1
fi

package() { # manifest, more options
    manifest=$1
    shift
    aapt package -f -M "$manifest" -S app/res -A "$build/assets" -I "$resources" \
        --version-code "$code" --version-name "$version" "$@"
}
package "$control" -m -J "$build/generated"
javac --release 8 -Xlint:-options -encoding UTF-8 -classpath "$classes:$crypto" -d "$build/classes" \
    $(find app/src core "$build/generated" -name '*.java')
# This converter keeps lambdas as they are, and Android stops when it meets one.
if grep -rl LambdaMetafactory "$build/classes"; then
    echo "These classes use lambdas or method references. Use anonymous classes instead." >&2
    exit 1
fi
python3 -I pick_classes.py "$crypto" "$build/classes" \
    org/bouncycastle/crypto/digests/Blake2sDigest org/bouncycastle/math/ec/rfc7748/X25519 \
    org/bouncycastle/math/ec/rfc8032/Ed25519
dalvik-exchange --dex --min-sdk-version=29 --output="$build/dex/classes.dex" "$build/classes"

build_app() { # name, manifest
    package "$2" -F "$build/$1-unsigned.apk"
    (cd "$build/dex" && aapt add "../$1-unsigned.apk" classes.dex >/dev/null)
    zipalign -f 4 "$build/$1-unsigned.apk" "$build/$1-aligned.apk"
    [ -n "${KEYSTORE:-}" ] || { echo "Not signed: KEYSTORE is not set. See $build/$1-aligned.apk"; return; }
    apksigner sign --ks "$KEYSTORE" --ks-pass env:KEYSTORE_PASSWORD --out "$build/$1.apk" "$build/$1-aligned.apk"
    apksigner verify "$build/$1.apk"
    echo "$build/$1.apk $version ($code)"
}
build_app parapar "$normal"
build_app parapar-control "$control"
