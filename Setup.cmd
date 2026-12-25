@echo off
rem Double-click to set up Zeiko (installs tools, builds, downloads FFmpeg etc.).
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup.ps1"
pause
