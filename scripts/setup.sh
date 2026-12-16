#!/usr/bin/env bash
# Cutroom setup for macOS / Linux: installs the build tools, builds everything, then downloads
# FFmpeg, the headless browser and the transcription engine into .runtime/. Safe to re-run.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

say() { printf "\n\033[1;35m==>\033[0m %s\n" "$*"; }
die() { printf "\n\033[1;31m✗\033[0m %s\n" "$*" >&2; exit 1; }

OS="$(uname -s)"
ARCH="$(uname -m)"

# 1. Compiler toolchain --------------------------------------------------------------------------
if [ "$OS" = "Darwin" ] && ! xcode-select -p >/dev/null 2>&1; then
  say "Installing Apple's Command Line Tools (a system window will open)"
  xcode-select --install >/dev/null 2>&1 || true
  die "Finish the Command Line Tools install, then run this script again."
fi
if [ "$OS" = "Linux" ]; then
  say "Linux: make sure the Tauri system packages are installed (webkit2gtk etc.):"
  echo "    https://v2.tauri.app/start/prerequisites/#linux"
fi

if ! command -v cargo >/dev/null 2>&1; then
  if [ ! -x "$HOME/.cargo/bin/cargo" ]; then
    say "Installing Rust (rustup, current user only)"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  fi
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi

# 2. Node.js 20+ ----------------------------------------------------------------------------------
node_ok() {
  command -v node >/dev/null 2>&1 && [ "$(node -p 'process.versions.node.split(".")[0]')" -ge 20 ]
}
if [ -x "$ROOT/.runtime/node/bin/node" ]; then
  export PATH="$ROOT/.runtime/node/bin:$PATH"
fi
if ! node_ok; then
  say "Installing Node.js 22 (portable, into .runtime/node)"
  case "$ARCH" in arm64|aarch64) NA=arm64 ;; *) NA=x64 ;; esac
  PLAT=$([ "$OS" = "Darwin" ] && echo darwin || echo linux)
  BASE="https://nodejs.org/dist/latest-v22.x"
  LINE="$(curl -fsSL "$BASE/SHASUMS256.txt" | grep " node-v.*-$PLAT-$NA.tar.gz$")"
  FILE="$(echo "$LINE" | awk '{print $2}')"
  SUM="$(echo "$LINE" | awk '{print $1}')"
  mkdir -p .runtime
  curl -fL --progress-bar -o ".runtime/$FILE" "$BASE/$FILE"
  echo "$SUM  .runtime/$FILE" | shasum -a 256 -c - >/dev/null || die "Node.js checksum mismatch"
  rm -rf .runtime/node && tar -xzf ".runtime/$FILE" -C .runtime && mv ".runtime/${FILE%.tar.gz}" .runtime/node
  rm -f ".runtime/$FILE"
  export PATH="$ROOT/.runtime/node/bin:$PATH"
fi

# 3. pnpm --------------------------------------------------------------------------------------------
if ! command -v pnpm >/dev/null 2>&1; then
  say "Installing pnpm"
  npm install -g pnpm >/dev/null 2>&1 || {
    npm install --prefix "$ROOT/.runtime/pnpm" pnpm >/dev/null
    export PATH="$ROOT/.runtime/pnpm/node_modules/.bin:$PATH"
  }
fi

echo "  rust  $(rustc --version | awk '{print $2}')"
echo "  node  $(node --version)"
echo "  pnpm  $(pnpm --version)"

# 4. Build ---------------------------------------------------------------------------------------------
say "Installing JavaScript packages"
pnpm install

say "Building the studio UI and motion-graphics worker"
pnpm --filter @video-harness/studio build
pnpm --filter @video-harness/ts-workers build

say "Building the engine and desktop app (first build takes 5-10 minutes)"
cargo build --release --workspace
cargo build --release --manifest-path apps/desktop/src-tauri/Cargo.toml

# 5. Runtime programs ---------------------------------------------------------------------------------
say "Installing FFmpeg, the headless browser and the transcription engine"
./target/release/cutroom setup

chmod +x Cutroom.command Setup.command 2>/dev/null || true
say "Cutroom is ready."
echo "    Start it with:  pnpm start      (or double-click Cutroom.command in Finder)"
echo "    AI director:    pick Claude Code, Antigravity or Codex on the welcome screen (Settings → AI director)"
echo "                    or from here:  ./target/release/cutroom setup claude   (or agy, codex)"
