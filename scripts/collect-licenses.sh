#!/usr/bin/env bash
# Copy the licences and notices of what is built into the programs: collect-licenses.sh DEST
# installer/but.iss lists the same files for Windows.
set -euo pipefail
dest=$1
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$dest"
# The vendored WordCraft engine and the fonts it embeds.
cp "$root"/vendor/wordcraft/{LICENSE-MIT,LICENSE-APACHE,NOTICE,ATTRIBUTION.md} "$dest/"
cp "$root"/vendor/wordcraft/assets/fonts/OFL-*.txt "$dest/"
# The interface icons (gpui-kit-assets).
cp "$root/packaging/LICENSE-LUCIDE.txt" "$dest/"
