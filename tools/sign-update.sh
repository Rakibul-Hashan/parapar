#!/bin/bash
# Writes dist/Parapar-Update.txt: the list of the files in dist/, signed with the secret key in
# UPDATE_SIGNING_KEY. The installed apps believe only this list. Run it after tools/package.sh.
#
# The key is an Ed25519 key, PKCS#8 in Base64 on one line. Its public half is assets/update-key.txt.
#   tools/sign-update.sh --check   only tells whether the key is there and belongs to the public one
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT

fail() { echo "::error::$1" >&2; exit 1; }
hexadecimal() { od -An -v -tx1 | tr -d ' \n'; }

[ -n "${UPDATE_SIGNING_KEY:-}" ] || fail 'The secret UPDATE_SIGNING_KEY is not set. Installed apps would refuse this version, so it is not published.'
tr -d '[:space:]' <<< "$UPDATE_SIGNING_KEY" | base64 -d > "$temp/key" 2> /dev/null &&
    public=$(openssl pkey -inform DER -in "$temp/key" -pubout -outform DER 2> /dev/null | tail -c 32 | hexadecimal) ||
    fail 'The secret UPDATE_SIGNING_KEY is not a key. Copy the whole line into it again.'
[ "$public" = "$(tr -d '[:space:]' < assets/update-key.txt)" ] ||
    fail 'The secret UPDATE_SIGNING_KEY does not belong to assets/update-key.txt. Installed apps would refuse this version.'
[ "${1:-}" != --check ] || { echo 'The update key is right.'; exit; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
separator=
{
    printf '{"version": "%s", "files": [' "$version"
    for file in dist/Parapar-Windows.zip dist/Parapar-Android*.apk; do
        [ -f "$file" ] || continue
        own=$version
        # A release without the Android key repeats the apps of an earlier one.
        case $file in *.apk) own=$(aapt dump badging "$file" | sed -n "s/^package:.* versionName='\([^']*\)'.*/\1/p") ;; esac
        [ -n "$own" ] || fail "$file has no version."
        printf '%s\n  {"name": "%s", "version": "%s", "size": %s, "sha256": "%s"}' "$separator" "${file##*/}" "$own" \
            "$(wc -c < "$file")" "$(sha256sum "$file" | cut -d ' ' -f 1)"
        separator=,
    done
    printf '\n]}\n'
} > "$temp/list"

openssl pkeyutl -sign -rawin -keyform DER -inkey "$temp/key" -in "$temp/list" -out "$temp/signature"
openssl pkeyutl -verify -rawin -keyform DER -inkey "$temp/key" -in "$temp/list" -sigfile "$temp/signature" > /dev/null
umask 022
{ hexadecimal < "$temp/signature"; echo; cat "$temp/list"; } > dist/Parapar-Update.txt
cat "$temp/list"
