#!/bin/sh
# Builds Ground Control, puts it in /Applications, and (re)starts it.
# Your agents are not touched: the app only watches them.
set -e
cd "$(dirname "$0")/../app"
npm install --silent
npx tauri build
APP="../target/release/bundle/macos/Ground Control.app"
pkill -x ground-control 2>/dev/null || true
sleep 1
rm -rf "/Applications/Ground Control.app"
cp -R "$APP" /Applications/
# Launch Services needs a moment after the old copy quits.
open "/Applications/Ground Control.app" 2>/dev/null || { sleep 3; open "/Applications/Ground Control.app"; }
echo "Ground Control is installed and running. Look for the dots in your menu bar."
