#!/bin/sh
# Tests the Java code of the connection against the real engine.
# Needs a JDK and the Bouncy Castle library (see build.sh).
set -eu
cd "$(dirname "$0")/.."
library=${BOUNCY_CASTLE:?set it to the path of bcprov-jdk18on.jar}
classes=$(mktemp -d)
trap 'rm -rf "$classes"' EXIT
javac --release 8 -Xlint:-options -encoding UTF-8 -cp "$library" -d "$classes" $(find android/core android/check -name '*.java')
PARAPAR_CLASSES="$classes:$library" cargo test --test link -- --ignored --nocapture android_code
