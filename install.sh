#!/usr/bin/env bash
# Zeiko one-line installer (macOS / Linux): downloads the code to ~/Zeiko-src and runs setup.
#   Private repo (GitHub CLI signed in):
#     gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/zeiko/contents/install.sh | bash
#   Public repo:
#     curl -fsSL https://raw.githubusercontent.com/zainalshanan/zeiko/master/install.sh | bash
# Set ZEIKO_SRC to choose another folder, ZEIKO_BRANCH to install another branch.
set -euo pipefail
REPO="zainalshanan/zeiko"
DEST="${ZEIKO_SRC:-$HOME/Zeiko-src}"
BRANCH="${ZEIKO_BRANCH:-master}"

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
  say "Downloading Zeiko to $DEST"
  gh repo clone "$REPO" "$DEST" -- --branch "$BRANCH"
else
  say "Downloading Zeiko to $DEST"
  git clone --branch "$BRANCH" "https://github.com/$REPO.git" "$DEST" || die "Couldn't download the code. If the repo is private, sign in with 'gh auth login' first, or download the ZIP from GitHub and run Setup.command inside it."
fi

exec bash "$DEST/scripts/setup.sh"
