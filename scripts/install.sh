#!/bin/sh
# Builds Agent Control, puts it in /Applications, and (re)starts it.
# Your agents are not touched: the app only watches them.
set -e
cd "$(dirname "$0")/../app"
npm install --silent
npx tauri build
APP="../target/release/bundle/macos/Agent Control.app"
pkill -x agent-control 2>/dev/null || true
# The app was called Ground Control at first. Remove that copy if it is there.
pkill -x ground-control 2>/dev/null || true
rm -rf "/Applications/Ground Control.app"
sleep 1
rm -rf "/Applications/Agent Control.app"
cp -R "$APP" /Applications/
# Launch Services needs a moment after the old copy quits.
open "/Applications/Agent Control.app" 2>/dev/null || { sleep 3; open "/Applications/Agent Control.app"; }
echo "Agent Control is installed and running. Look for the dots in your menu bar."
