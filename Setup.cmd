@echo off
rem Double-click to set up Cutroom (installs tools, builds, downloads FFmpeg etc.).
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup.ps1"
pause
