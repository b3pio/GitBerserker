#!/usr/bin/env bash
# Starts the AppImage on a virtual display for a while, takes a screenshot, and says whether it kept
# running. Run it under xvfb-run (and dbus-run-session, for the single-window check).
# Usage: scripts/linux-smoke.sh <AppImage> <out-dir>
set -u
image="$1"
out="$2"
mkdir -p "$out"
chmod +x "$image"
export GITBERSERKER_CONFIG_DIR="$out/config"
# No FUSE on the build machine; software rendering on the virtual display.
export APPIMAGE_EXTRACT_AND_RUN=1 LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1
"$image" > "$out/run.log" 2>&1 &
app=$!
sleep 25
import -window root "$out/shot.png" || true
if kill -0 "$app" 2>/dev/null; then
  echo "still running after 25 s" >> "$out/run.log"
  kill "$app"
  exit 0
fi
wait "$app"
echo "exited early with code $?" >> "$out/run.log"
exit 1
