@echo off
rem Double-click to open Zeiko Studio (run Setup.cmd once first).
set APP=%~dp0apps\desktop\src-tauri\target\release\zeiko-studio.exe
if not exist "%APP%" (
  echo Zeiko isn't built yet. Double-click Setup.cmd first.
  pause
  exit /b 1
)
start "" "%APP%"
