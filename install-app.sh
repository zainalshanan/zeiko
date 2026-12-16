#!/usr/bin/env bash
# Cutroom Studio: install the ready-made app on macOS (no build tools needed).
#
#   gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install-app.sh | bash
#
# Downloads the latest .dmg for this Mac (Apple Silicon or Intel) from GitHub
# Releases, copies Cutroom Studio into Applications and opens it. Files
# downloaded this way aren't quarantined, so macOS doesn't block the unsigned app.
#
# Options (environment variables):
#   CUTROOM_INSTALLER   use this local .dmg instead of downloading
#   CUTROOM_APP_DIR     install here instead of /Applications (or ~/Applications)
#   CUTROOM_NO_LAUNCH   set to 1 to skip opening Cutroom at the end
set -euo pipefail

REPO="zainalshanan/videoharness"
APP_NAME="Cutroom Studio.app"

say()  { printf '\033[1;36m==>\033[0m %s\n' "$*"; }
ok()   { printf '  \033[32m+\033[0m %s\n' "$*"; }
die()  { printf '  \033[31mx\033[0m %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "This installer is for macOS. On Windows use install-app.ps1; on Linux, build from source (scripts/setup.sh)."

case "$(uname -m)" in
  arm64)  PATTERN="*_aarch64.dmg"; CHIP="Apple Silicon" ;;
  x86_64) PATTERN="*_x64.dmg";     CHIP="Intel" ;;
  *) die "Unsupported Mac processor: $(uname -m)" ;;
esac

printf '\n\033[1mCutroom Studio installer\033[0m (%s Mac)\n\n' "$CHIP"

if pgrep -f "$APP_NAME/Contents/MacOS" >/dev/null 2>&1; then
  die "Cutroom is open. Quit it (Cutroom Studio → Quit), then run this again."
fi

WORK="$(mktemp -d -t cutroom-install)"
MOUNT=""
cleanup() {
  if [ -n "$MOUNT" ]; then hdiutil detach "$MOUNT" -quiet >/dev/null 2>&1 || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT

if [ -n "${CUTROOM_INSTALLER:-}" ]; then
  DMG="$CUTROOM_INSTALLER"
  [ -f "$DMG" ] || die "CUTROOM_INSTALLER not found: $DMG"
  say "Using local installer $DMG"
else
  say "Downloading the latest Cutroom Studio for $CHIP"
  if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
    gh release download --repo "$REPO" --pattern "$PATTERN" --dir "$WORK" --clobber \
      || die "Could not download the installer. Check that a release has been published and that you have access to the repo."
  else
    API_JSON="$(curl -fsSL -H 'User-Agent: cutroom-installer' "https://api.github.com/repos/$REPO/releases/latest")" \
      || die "Could not reach the release. If the repo is private, install the GitHub CLI and sign in first: brew install gh && gh auth login"
    SUFFIX="${PATTERN#\*}"
    URL="$(printf '%s' "$API_JSON" | grep -o '"browser_download_url": *"[^"]*"' | sed 's/.*"\(http[^"]*\)"/\1/' | grep -- "$SUFFIX\$" | head -n1)"
    [ -n "$URL" ] || die "The latest release has no $CHIP installer."
    curl -fL --progress-bar -o "$WORK/${URL##*/}" "$URL" || die "Download failed."
  fi
  DMG="$(ls "$WORK"/*.dmg 2>/dev/null | head -n1)"
  [ -n "$DMG" ] || die "Download finished but no .dmg was found."
  ok "Downloaded $(basename "$DMG")"
fi

say "Installing"
MOUNT="$(mktemp -d -t cutroom-dmg)"
hdiutil attach "$DMG" -nobrowse -readonly -quiet -mountpoint "$MOUNT" || die "Couldn't open the disk image."
[ -d "$MOUNT/$APP_NAME" ] || die "The disk image doesn't contain $APP_NAME."

if [ -n "${CUTROOM_APP_DIR:-}" ]; then
  DEST_DIR="$CUTROOM_APP_DIR"
elif [ -w /Applications ]; then
  DEST_DIR="/Applications"
else
  DEST_DIR="$HOME/Applications"
fi
mkdir -p "$DEST_DIR"
rm -rf "$DEST_DIR/$APP_NAME"
ditto "$MOUNT/$APP_NAME" "$DEST_DIR/$APP_NAME"
hdiutil detach "$MOUNT" -quiet >/dev/null 2>&1 || true
MOUNT=""
# Belt and braces: make sure Gatekeeper never sees a quarantine flag on the copy.
xattr -dr com.apple.quarantine "$DEST_DIR/$APP_NAME" 2>/dev/null || true
ok "Installed to $DEST_DIR/$APP_NAME"

WORKSPACE="${CUTROOM_HOME:-$HOME/Cutroom}"
printf '\n\033[1;32mCutroom Studio is installed.\033[0m\n'
echo "  Open it from:  $DEST_DIR → Cutroom Studio (or Spotlight: \"Cutroom\")"
echo "  Projects:      $WORKSPACE/projects"
echo "  First run:     pick your AI director (Claude Code, Antigravity or Codex) and"
echo "                 press \"Install everything\" to add FFmpeg and the other tools."
echo

if [ "${CUTROOM_NO_LAUNCH:-}" != "1" ]; then
  say "Opening Cutroom"
  open "$DEST_DIR/$APP_NAME"
fi
