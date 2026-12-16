#!/usr/bin/env bash
# Cutroom one-line installer (macOS / Linux): downloads the code to ~/Cutroom-src and runs setup.
#   Private repo (GitHub CLI signed in):
#     gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install.sh | bash
#   Public repo:
#     curl -fsSL https://raw.githubusercontent.com/zainalshanan/videoharness/master/install.sh | bash
# Set CUTROOM_SRC to choose another folder, CUTROOM_BRANCH to install another branch.
set -euo pipefail
REPO="zainalshanan/videoharness"
DEST="${CUTROOM_SRC:-$HOME/Cutroom-src}"
BRANCH="${CUTROOM_BRANCH:-master}"

say() { printf "\n\033[1;35m==>\033[0m %s\n" "$*"; }
die() { printf "\n\033[1;31m✗\033[0m %s\n" "$*" >&2; exit 1; }

# On a fresh Mac, `git` is only a stub until Apple's Command Line Tools are installed.
if [ "$(uname -s)" = "Darwin" ] && ! xcode-select -p >/dev/null 2>&1; then
  say "Installing Apple's Command Line Tools (a system window will open)"
  xcode-select --install >/dev/null 2>&1 || true
  die "Finish the Command Line Tools install, then run this command again."
fi

if [ -f "$DEST/scripts/setup.sh" ]; then
  say "Updating the code in $DEST"
  if [ -d "$DEST/.git" ]; then git -C "$DEST" pull --ff-only || echo "  (couldn't update; using the copy you have)"; fi
elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  say "Downloading Cutroom to $DEST"
  gh repo clone "$REPO" "$DEST" -- --branch "$BRANCH"
else
  say "Downloading Cutroom to $DEST"
  git clone --branch "$BRANCH" "https://github.com/$REPO.git" "$DEST" || die "Couldn't download the code. If the repo is private, sign in with 'gh auth login' first, or download the ZIP from GitHub and run Setup.command inside it."
fi

exec bash "$DEST/scripts/setup.sh"
