#!/bin/bash
# Stops when Windows could not start the program although Wine can.
# A 64-bit program must not have 32-bit relocations (HIGHLOW). Some versions of Rust and GNU ld
# write them into the code that reads thread-local variables. Windows loads the program at a
# random address, changes these places and the program crashes before main.
set -euo pipefail
listing=$(x86_64-w64-mingw32-objdump -p "$1")
grep -q ' DIR64$' <<< "$listing" || { echo "::error::$1 has no relocation table to check." >&2; exit 1; }
count=$(grep -c ' HIGHLOW$' <<< "$listing" || true)
[ "$count" = 0 ] || { echo "::error::$1 has $count damaged relocations and would crash at start on Windows." >&2; exit 1; }
echo "$1 has no damaged relocations."
