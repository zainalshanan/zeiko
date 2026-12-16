# Cutroom Studio

An AI video studio for short-form content. Record or upload, tell your AI director what you want, and export finished videos, all rendered on your own computer.

Cutroom works with the AI agent you already pay for: **Claude Code**, **Antigravity** or **Codex**. You don't need API keys.

## Quick start

Takes about 15 minutes the first time, mostly waiting.

1. **Get the code.** On GitHub, click the green **Code** button → **Download ZIP**, then unzip it. Or clone it with `git clone`.
2. **Run setup.** In the folder:
   - **Mac:** double-click **`Setup.command`**. The first time, macOS may block it: right-click → **Open** → **Open**.
   - **Windows:** double-click **`Setup.cmd`**. If Windows warns you, click **More info → Run anyway**.

   Setup installs everything it needs, builds Cutroom and opens it when it's done.
3. **Choose your AI director** on the welcome screen: Claude Code, Antigravity or Codex. Press **Install** if needed, then **Sign in** once.

**Next time,** open Cutroom from **Applications → Cutroom Studio** (Mac) or the **Start menu / Desktop** (Windows). You can also double-click `Cutroom.command` / `Cutroom.cmd` in the folder.

> **Where things live:** the app is built inside this folder, and your projects are saved in its `projects` folder. Keep the folder where it is. If you move it, run setup again so the shortcut follows.

## Other ways to install

### One command

The code goes to `~/Cutroom-src` and setup runs straight after. While the repo is private, this needs the [GitHub CLI](https://cli.github.com) signed in (`gh auth login`).

**Mac / Linux (Terminal):**

```bash
gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install.sh | bash
```

**Windows (PowerShell):**

```powershell
gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install.ps1 | Out-String | iex
```

### Ask your AI agent to install it

Paste this into Claude Code, Antigravity or Codex:

```text
Install Cutroom Studio on this computer. The code is at https://github.com/zainalshanan/videoharness
(if I've already downloaded it, it's in this folder: <paste the folder path, or delete this line>).
Read INSTALL_WITH_AI.md in the repo and follow it step by step. Tell me before anything needs my
approval, and finish by telling me how to open Cutroom and where my projects are saved.
```

If your agent can't reach the private repo, download the ZIP first and give it the folder path. The agent follows [INSTALL_WITH_AI.md](INSTALL_WITH_AI.md).

## Troubleshooting

| Problem | Fix |
|---|---|
| Mac: *"cannot be opened because it is from an unidentified developer"* | Right-click the file → **Open** → **Open**. Or in Terminal: `bash scripts/setup.sh` |
| Windows: *"Windows protected your PC"* or a security warning | Click **More info → Run anyway** (or **Run**) |
| Setup says *"Cutroom is open"* or *"Access is denied"* | Close Cutroom, then run setup again |
| Cutroom shows old or missing projects | Another copy of Cutroom is still running in the background. Quit it (Activity Monitor / Task Manager → `cutroom`), then reopen |
| `pnpm` or `cargo`: *command not found* | You don't need them to use Cutroom; use the shortcut or `Cutroom.command` / `Cutroom.cmd`. For development, open a new terminal; on Mac, also run `export PATH="$PWD/.runtime/node/bin:$HOME/.cargo/bin:$PATH"` |
| Rendering or captions fail | In Cutroom: **Settings → System check → Install everything** |
| Windows: setup stops at Visual Studio Build Tools | Approve the admin prompt. Rust needs Microsoft's C++ build tools (one-time, a few GB) |
| Mac: setup stops at Command Line Tools | Click **Install** in Apple's dialog, wait for it to finish, then run setup again |

**Recording on Mac:** the Capture tab records on Windows only for now. Record with QuickTime or OBS and upload the file. Everything else works the same on both.

---

## For developers

```bash
pnpm dev        # engine (debug) + studio UI with hot reload at http://localhost:5173
pnpm start      # incremental release build, then open the desktop app
pnpm test       # Rust tests + UI type-check
pnpm bundle     # build an installer for this machine (.dmg / setup .exe)
pnpm doctor     # show which runtime programs are installed

./target/release/cutroom setup            # install missing FFmpeg / Node / browser / transcription
./target/release/cutroom setup codex      # install an AI agent: claude, agy or codex
```

CI runs the tests on macOS and Windows for every push and PR. To publish downloadable installers, push a tag (`git tag v0.2.0 && git push --tags`). The **Release** workflow builds the Apple Silicon, Intel and Windows installers and attaches them to a draft release. Installed copies keep their projects in `~/Cutroom`.

### How it fits together

```
crates/vh-core     engine: compositor, transcripts, agent harness, style packs, setup/installer
crates/vh-cli      `cutroom`: CLI + local API server (port 4747)
crates/vh-mcp      `cutroom-mcp`: stdio MCP server the AI agent uses (cutroom_search / cutroom_execute)
apps/studio        React 19 + Vite UI
apps/desktop       Tauri v2 shell; starts the engine (installed builds copy skills/assets to ~/Cutroom)
workers/ts         Playwright workers (motion graphics, website capture, slides)
workers/py         transcription (Parakeet ONNX), SFX and helper scripts
skills/            style packs and workflow skills the AI director reads
assets/            royalty-free music and SFX, style previews, app icon
scripts/           setup, start, dev and bundle scripts; install.sh / install.ps1 are the one-line installers
```

Runtime tools are installed into `.runtime/`: FFmpeg (static build), Node.js (checksum-verified), uv, and Python 3.12 in `workers/py/.venv`. The engine adds them to `PATH` for everything it launches, including your AI agent.

### Private, per-machine files (never committed)

`brand.json`, `NOTES.md`, `blacklist.md`, `integrations.json` (MCP API keys), `cutroom_settings.json`, `workspace_folders.json`, `cutroom_devices.json`, `.runtime/` and everything in `projects/`.

Your brand kit is shared with the AI only when **Settings → Brand kit → Share with the AI director** is on. It's off by default.
