#!/usr/bin/env bash
# Open a document, capture the screen once the window has drawn, and let the app quit by itself.
# Run under xvfb-run: window-shot.sh APP FILE OUTDIR
set -euo pipefail
app=$1
file=$2
out=$3

unset WAYLAND_DISPLAY
# A window manager, so the window is placed and mapped as on a desktop.
openbox &
sleep 1

"$app" --quit-after 15 "$file" 2>"$out/app.log" &
pid=$!
sleep 10
import -window root "$out/window.png"
if ! wait "$pid"; then
  cat "$out/app.log"
  exit 1
fi
