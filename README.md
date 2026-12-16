# Cutroom Studio

An AI video harness for short-form content. A Rust engine does the editing and rendering (FFmpeg compositor, captions, b-roll layouts, loudness). An MCP server exposes it to your own AI CLI (Claude Code, Antigravity, Codex). A React/Tauri desktop app is the visual layer: capture, edit, export, and an AI Director chat that runs the real work.

```
crates/vh-core     engine (compositor, transcripts, agent harness, style packs, integrations)
crates/vh-cli      `cutroom` binary: CLI + local API server (port 4747)
crates/vh-mcp      `cutroom-mcp` binary: stdio MCP server (cutroom_search / cutroom_execute)
apps/studio        React 19 + Vite UI
apps/desktop       Tauri v2 shell (spawns the `cutroom` server as a sidecar)
workers/ts         Playwright / HTML-scene workers
workers/py         ASR, SFX and helper scripts
skills/            style packs + workflow skills the AI Director reads
assets/            music, sfx, style previews
projects/          your video projects (git-ignored)
```

## Setup: macOS

```bash
# 1. Tools
brew install ffmpeg node python@3.12 rust pnpm
# (or: curl https://sh.rustup.rs -sSf | sh)

# 2. JS dependencies (studio + workers)
pnpm install
cd workers/ts && pnpm build && npx playwright install chromium && cd ../..

# 3. Python worker venv
python3 -m venv workers/py/.venv
workers/py/.venv/bin/pip install -r workers/py/requirements.txt

# 4. Engine + MCP server
cargo build --workspace
cargo test --workspace
```

### Run (dev mode, two terminals)

```bash
./target/debug/cutroom serve --projects-dir projects --port 4747
pnpm --filter @video-harness/studio dev     # http://localhost:5173
```

### Run (desktop app)

```bash
pnpm --filter @video-harness/studio build
cd apps/desktop/src-tauri && cargo build --release
./target/release/cutroom-studio        # run from inside the repo
```

The desktop app looks for the repo by walking up from its own location, then `CUTROOM_HOME`, then the current folder. If you bundle it into a `.app`, set `CUTROOM_HOME=/path/to/repo`.

### AI Director

Install and sign in to at least one CLI: `claude` (Claude Code), `agy` (Antigravity) or `codex`. Cutroom spawns it per turn with the project folder, the Cutroom MCP server and any extra folders you allow in **Settings → AI director**.

### macOS notes

- **Recording** in the Capture tab currently uses Windows capture devices (dshow/gdigrab). On a Mac, record with QuickTime or OBS and **upload** the file. Upload, the Director, editing and export all work.
- **FFmpeg, Python and Node** are found on `PATH`. The desktop app adds `/opt/homebrew/bin` and `/usr/local/bin`, because macOS GUI apps start with a minimal PATH.

## Setup: Windows

```powershell
scoop install ffmpeg python nodejs rustup pnpm   # or winget equivalents
pnpm install
cd workers\ts; pnpm build; npx playwright install chromium; cd ..\..
python -m venv workers\py\.venv
workers\py\.venv\Scripts\pip install -r workers\py\requirements.txt
cargo build --workspace
```

## Private, per-machine files (never committed)

`brand.json`, `NOTES.md`, `blacklist.md`, `integrations.json` (MCP API keys), `cutroom_settings.json`, `workspace_folders.json`, `cutroom_devices.json` and everything in `projects/`. Copy projects across machines yourself if you need them.

Your brand kit is shared with the AI only when **Settings → Brand kit → Share with the AI director** is on. It is off by default.
