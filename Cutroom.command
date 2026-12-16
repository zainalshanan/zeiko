#!/bin/bash
# Double-click in Finder to open Cutroom Studio (run Setup.command once first).
cd "$(dirname "$0")" || exit 1
APP=apps/desktop/src-tauri/target/release/cutroom-studio
if [ ! -x "$APP" ]; then echo "Cutroom isn't built yet. Double-click Setup.command first."; read -n 1 -s -r; exit 1; fi
nohup "$APP" >/dev/null 2>&1 &
disown
