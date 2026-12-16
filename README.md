# Cutroom Studio

An AI video studio for short-form content. Record or upload, tell your AI director what you want, and export finished videos, all rendered on your own computer.

Cutroom works with the AI agent you already pay for: **Claude Code**, **Antigravity CLI** or **Codex CLI**. You don't need API keys.

---

## Install the app (easiest)

1. Download the installer for your computer from the repo's **Releases** page. For a test build, use **Actions → Release → latest run → Artifacts**.
   - Mac: `Cutroom Studio_x.y.z_aarch64.dmg` (Apple Silicon) or `_x64.dmg` (Intel)
   - Windows: `Cutroom Studio_x.y.z_x64-setup.exe`
2. Open it.
   - **Mac:** builds aren't notarized yet. The first time, right-click the app → **Open** → **Open**. If macOS says the app is "damaged", run `xattr -cr "/Applications/Cutroom Studio.app"` once.
   - **Windows:** if SmartScreen appears, click **More info → Run anyway**.
3. The welcome screen walks you through the rest:
   - **Check your setup → Install everything** downloads FFmpeg, Node.js, a headless browser and the transcription engine. No admin password is needed, and it takes a few minutes.
   - **Choose your AI director:** install Claude Code, Antigravity or Codex with one click, then press **Sign in** once.

Your projects, styles and downloads live in **`~/Cutroom`** (`C:\Users\<you>\Cutroom` on Windows). Set `CUTROOM_HOME` to use another folder.

## Build from source

Clone the repo, then run one setup command. It installs the build tools (Rust, Node, pnpm), builds everything, and downloads the programs Cutroom renders with. It's safe to re-run.

| | Run once | Then start Cutroom |
|---|---|---|
| **macOS** | `bash scripts/setup.sh` (or double-click `Setup.command`) | `pnpm start` (or double-click `Cutroom.command`) |
| **Windows** | double-click `Setup.cmd` | `pnpm start` (or double-click `Cutroom.cmd`) |

The first build takes 5–10 minutes. On Windows, setup also installs the Visual Studio C++ Build Tools that Rust needs, which asks for admin approval once.

### Developer commands

```bash
pnpm dev        # engine (cargo, debug) + studio UI with hot reload at http://localhost:5173
pnpm start      # incremental release build, then open the desktop app
pnpm test       # Rust tests + UI type-check
pnpm bundle     # build an installer for this machine (.dmg / setup .exe)
pnpm doctor     # show which runtime programs are installed

./target/release/cutroom setup            # install missing FFmpeg / Node / browser / ASR
./target/release/cutroom setup codex      # install an AI agent: claude, agy or codex
```

### Releasing

Push a tag (`git tag v0.2.0 && git push --tags`). The **Release** workflow builds the Apple Silicon, Intel and Windows installers on GitHub's machines and attaches them to a draft release. CI runs the tests on macOS and Windows for every push.

---

## How it fits together

```
crates/vh-core     engine: compositor, transcripts, agent harness, style packs, setup/installer
crates/vh-cli      `cutroom`: CLI + local API server (port 4747)
crates/vh-mcp      `cutroom-mcp`: stdio MCP server the AI agent uses (cutroom_search / cutroom_execute)
apps/studio        React 19 + Vite UI
apps/desktop       Tauri v2 shell; starts the engine and, when installed, copies skills/assets to ~/Cutroom
workers/ts         Playwright workers (motion graphics, website capture, slides)
workers/py         transcription (Parakeet ONNX), SFX and helper scripts
skills/            style packs and workflow skills the AI director reads
assets/            royalty-free music and SFX, style previews, app icon
scripts/           setup, start, dev and bundle scripts
```

Tools are installed into `.runtime/` inside the workspace: FFmpeg (static build), Node.js (checksum-verified), uv, plus Python 3.12 in `workers/py/.venv`. The engine adds them to `PATH` for everything it launches, including your AI agent.

## Platform notes

- **Recording** in the Capture tab currently uses Windows capture devices. On a Mac, record with QuickTime or OBS and upload the file. Upload, the director, editing and export work on both platforms.
- **Linux** builds from source with `scripts/setup.sh` once the [Tauri system packages](https://v2.tauri.app/start/prerequisites/#linux) are installed.

## Private, per-machine files (never committed)

`brand.json`, `NOTES.md`, `blacklist.md`, `integrations.json` (MCP API keys), `cutroom_settings.json`, `workspace_folders.json`, `cutroom_devices.json`, `.runtime/` and everything in `projects/`.

Your brand kit is shared with the AI only when **Settings → Brand kit → Share with the AI director** is on. It's off by default.
