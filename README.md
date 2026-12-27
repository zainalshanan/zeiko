<p align="center">
  <img src="assets/brand/app-icon.png" width="112" alt="Zeiko Studio icon">
</p>

<h1 align="center">Zeiko Studio</h1>

<p align="center">
  <strong>The AI video studio that edits with you.</strong><br>
  Record or upload, tell your AI director what you want, and export a finished short-form video.<br>
  Everything renders on your own computer, using the AI plan you already have.
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#your-first-video">Your first video</a> ·
  <a href="#a-tour-of-the-studio">Tour</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="#for-developers">Developers</a>
</p>

<p align="center">
  <img src="docs/images/editor.png" alt="The Zeiko editor: a vertical video preview with captions in the centre, the AI director's chat beside it showing the steps it took, and a timeline underneath" width="100%">
</p>

## What it does

Zeiko pairs a full video editor with an **AI director**: the coding agent you already pay for (**Claude Code**, **Antigravity** or **Codex**), running on your computer with Zeiko's editing tools. You describe the edit in plain words, and it does the work:

- **Cuts the boring parts:** filler words, retakes and long pauses, from a word-level transcript.
- **Picks the better take:** it listens to every take and checks where you look, so lines read off a script lose to the ones said to camera.
- **Adds captions:** animated, word-timed, in seven styles. After each final render, Zeiko checks that they don't cover a face or an app's buttons and that they match the speech.
- **Builds the visuals:** motion graphics, B-roll, website captures, zooms that follow the action, colour grades and effects.
- **Copies a style you like:** paste a TikTok, Reels, Shorts or YouTube link. It studies the pacing, captions and look, then makes your video that way with your own footage.
- **Turns one long video into many:** finds the moments that stand on their own, makes each one a project, and writes the posts to go with them.
- **Gives you a voice:** natural AI voiceover that runs on your computer, in several languages.
- **Mixes the sound:** music that ducks under your voice automatically, plus sound effects on the beats.
- **Checks its own work:** it renders, looks at frames from the result, and fixes what's off before handing it back.

You stay in control: changes show on the timeline, you can point at any frame and tell the director what to fix, and edits can be undone. Every version is kept: play two of them side by side, or go back to an earlier one. With Claude Code you can also send a message while it works: it reads it at its next step and adjusts without starting over.

**No API keys, no uploads, no subscription.** Your footage never leaves your computer. Zeiko uses the AI plan you have, and rendering, transcription and effects all run locally.

<p align="center">
  <img src="docs/images/demo-frames.png" alt="Five frames from a vertical video made in Zeiko, each with bold captions: a logo reveal, a chat prompt, a checklist of edits and a finished render" width="100%">
  <br><sub>Frames from a 15-second teaser made in Zeiko: AI voiceover, motion graphics, word-timed captions, music and sound effects.</sub>
</p>

## Install

Zeiko runs on **macOS 11+** (Apple Silicon or Intel) and **Windows 10/11**. Pick one option.

### Option 1: Ask your AI agent (easiest)

Paste this into Claude Code, Codex, Antigravity or any AI agent that can run commands on your computer:

```text
Set up Zeiko for me: https://github.com/zainalshanan/zeiko
```

It downloads the app, installs it with the tools it needs (FFmpeg, Node.js, a headless browser, transcription and voiceover), opens it, and tells you where your projects are saved. You don't type any commands.

> **AI agents:** follow [INSTALL_WITH_AI.md](INSTALL_WITH_AI.md) step by step. Default to the ready-made app; don't build from source unless the user asks.

### Option 2: Install the app yourself (about 2 minutes)

Nothing to build. Download it from the Releases tab, or use one command.

#### Download from the Releases tab

1. Open the [latest release](https://github.com/zainalshanan/zeiko/releases/latest) (or click **Releases** on the right of the repo's home page).
2. Under **Assets**, download the file for your computer:

   | Your computer | File ending in |
   |---|---|
   | Windows 10/11 | `x64-setup.exe` |
   | Mac with Apple Silicon (M1 or newer) | `aarch64.dmg` |
   | Mac with Intel | `x64.dmg` |

   Not sure which Mac you have? Apple menu → **About This Mac**: "Chip: Apple…" is Apple Silicon, "Processor: …Intel…" is Intel. Ignore the two *Source code* files.
3. Install it:
   - **Windows:** double-click the `.exe`. If you see *"Windows protected your PC"*, click **More info → Run anyway**.
   - **Mac:** open the `.dmg` and drag **Zeiko Studio** to **Applications**. Open it once, then go to **System Settings → Privacy & Security** and click **Open Anyway**.
4. Open **Zeiko Studio** and continue with [Your first video](#your-first-video).

The warnings appear because Zeiko isn't signed with an Apple or Microsoft developer certificate yet. More detail in [Opening an unsigned app](#opening-an-unsigned-app).

#### Or install with one command

This downloads the latest release, installs it and opens it, without the security warnings.

**Mac:** open **Terminal** and paste:

```bash
curl -fsSL https://raw.githubusercontent.com/zainalshanan/zeiko/master/install-app.sh | bash
```

**Windows:** open **PowerShell** and paste:

```powershell
irm https://raw.githubusercontent.com/zainalshanan/zeiko/master/install-app.ps1 | iex
```

The app installs to **Applications** on a Mac, or the **Start menu and Desktop** on Windows. Your projects are saved in a **Zeiko** folder in your home folder.

### Option 3: Build it from the source code (about 15 minutes)

Use this if you want to change Zeiko or run the latest unreleased version.

1. **Get the code.** On GitHub, click the green **Code** button → **Download ZIP**, then unzip it. Or clone it with `git clone`.
2. **Run setup.** In the folder, double-click:
   - **Mac:** **`Setup.command`**. If macOS blocks it, right-click it → **Open** → **Open**.
   - **Windows:** **`Setup.cmd`**. If Windows warns you, click **More info → Run anyway**.

   Setup installs what's missing (Rust, Node.js, FFmpeg, a headless browser, transcription and voiceover), builds Zeiko, adds it to **Applications** (Mac) or the **Start menu and Desktop** (Windows), and opens it.

Your projects are saved in the `projects` folder inside the code folder, so keep the folder where it is. If you move it, run setup again so the shortcut follows.

<details>
<summary><strong>Prefer one command for this too?</strong></summary>

This downloads the code to `Zeiko-src` in your home folder and runs setup. Run it again later to update.

```bash
# Mac (Terminal)
curl -fsSL https://raw.githubusercontent.com/zainalshanan/zeiko/master/install.sh | bash
```

```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/zainalshanan/zeiko/master/install.ps1 | iex
```

</details>

## Your first video

### 1. Choose your AI director

The first time Zeiko opens, pick the agent you already use: **Claude Code**, **Antigravity** or **Codex**. If it isn't installed yet, press **Install**, then **Sign in** once. You can switch at any time.

<p align="center">
  <img src="docs/images/choose-director.png" alt="Zeiko's welcome screen asking you to choose your AI director, listing the agents found on this computer" width="85%">
</p>

### 2. Let Zeiko install its tools

The next screen checks the programs Zeiko renders with: **FFmpeg**, **Node.js**, a **headless browser**, the **transcription engine** and the **voiceover engine**. Press **Install everything** if any are missing. They install for you only, with no admin rights needed, and don't touch the rest of your system.

<p align="center">
  <img src="docs/images/system-check.png" alt="Settings, System check: FFmpeg, Node.js, Headless browser and Transcription engine all marked Installed" width="85%">
</p>

### 3. Start a project

Pick what you're making. Each starting point sets the director up for that kind of video, and any project can hold video, voiceover, slides and thumbnails.

<p align="center">
  <img src="docs/images/new-project.png" alt="New project screen with seven starting points: AI ad, Talking video, Voiceover video, Screen recording, Music and montage, Carousel and thumbnails, and Start from a style" width="85%">
</p>

### 4. Capture, edit, export

Every project has two workspaces, **Capture** and **Studio**, plus an **Export** button:

| Step | What you do |
|---|---|
| **Capture** | Record your camera, screen or voice (with a built-in teleprompter), or drop in files you already have. |
| **Studio** | Ask the director for what you want, such as *"cut the ums, add captions and music, record my website as B-roll"*. The director has its own column beside the video (drag to resize, or move it to the other side); a new project shows just the director until you add footage. Watch it work, then refine it: ask again, pin a frame (**C**) to point at what's wrong, cut words in the transcript, or adjust music and captions on the timeline. To drop a section, mark it with **I** and **O** (or **Mark range** on a clip) and press **Ripple delete**: that part goes and everything after it moves up, cards, B-roll, sounds and zooms included. It works on any video, with or without speech, and the director uses the same tool when you ask it to cut a section or end earlier. Open **Media** at the top to tag each file as **A-roll**, **B-roll** or **Reference**, or leave it on **Auto**. A reference is an edit you want yours to look like: the director studies it and matches the style, but never cuts it into your video. You can also attach a reference straight into the chat. |
| **Export** | Get your renders for TikTok, Reels, Shorts or YouTube, plus ProRes, WebM, WAV or MP3 copies, an `.srt` subtitle file and an `.otio` timeline for DaVinci Resolve or Premiere. |

## A tour of the studio

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/transcript.png" alt="Transcript view: every spoken word as a chip you can click to cut, next to the video preview">
      <p><strong>Edit by the words.</strong> The transcript shows every word. Click one to cut it, and the video, captions and timing update to match. Filler words are highlighted for you.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/styles.png" alt="Styles gallery with finished looks such as Apple Keynote Demo, Papercut Kinetic Collage, Hormozi Viral Short and Documentary">
      <p><strong>Start from a finished look.</strong> Fifteen styles, from keynote-style product demos and clean stacked editorial type to documentary, chat stories and beat-synced montages. A style sets the direction; the director still designs the graphics for your video. Pick one, blend two, or save your own. Your pick is attached to the project, and nothing starts until you add your files and send.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/export.png" alt="Export view: the rendered video on the left, with format, caption style, render button, quality check and frame preview on the right">
      <p><strong>Export with a quality check.</strong> Each render comes with a contact sheet of frames and an automatic check for caption placement and pacing.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/editor.png" alt="The editor with the AI director's completed steps listed in the chat">
      <p><strong>See every step.</strong> The director lists each action it takes. Expand any step to see exactly what ran, and undo anything you don't want.</p>
    </td>
  </tr>
</table>

**Better footage, on your own computer:** ask the director to upscale to 1080p or 4K, smooth to 60 fps or slow motion, steady a shaky shot, remove grain or clean up a noisy voice. Nothing is uploaded and your original file is kept. Upscaling and smoothing need a graphics card; the director checks yours first and tells you how long a big job will take.

**Also built in:** your **brand kit** (colours, fonts, social handle and notes the director follows), a **royalty-free library** of music and sound effects (the director can fetch more on request), **OpenTimelineIO export** (in the Export window) to finish an edit in DaVinci Resolve or Premiere, **integrations** with your own MCP servers, and **any file or folder** in the chat: attach documents or a folder, or link a folder on your computer (such as a website's code) so the director can work from it in place. **Settings → Usage** shows how much of your Claude plan is left (the 5-hour and weekly limits, also shown under the director in the sidebar) and what each director run used: time, tokens and what it would cost at API prices, per day, per project and per agent.

## Updating and uninstalling

| | Update | Uninstall |
|---|---|---|
| **Installed app** (Options 1 and 2) | Ask your agent to *"update Zeiko"* with the same link, or run the install command again. Your projects aren't touched. | **Mac:** drag Zeiko Studio from Applications to the Bin. **Windows:** Settings → Apps → Zeiko Studio → Uninstall. Your projects stay in the `Zeiko` folder in your home folder until you delete it. |
| **From source** (Option 3) | `git pull`, then run Setup again. With the one-command install, run the command again. | Delete the code folder (copy out the `projects` folder first if you want to keep your work), then the Zeiko shortcut. |

## Troubleshooting

| Problem | Fix |
|---|---|
| Mac: *"cannot be opened because it is from an unidentified developer"* or *"Apple could not verify…"* | See [Opening an unsigned app](#opening-an-unsigned-app). |
| Windows: *"Windows protected your PC"* | Click **More info → Run anyway**. |
| *"Zeiko is open"* or *"Access is denied"* during install or setup | Quit Zeiko, then run the command again. |
| Zeiko shows old or missing projects | Another copy of Zeiko is still running in the background. Quit it (Activity Monitor or Task Manager → `zeiko`), then reopen. |
| Rendering or captions fail | In Zeiko: **Settings → System check → Install everything**. |
| The AI director doesn't respond | **Settings → AI director**: check that your agent shows **Installed**, then press **Sign in**. |
| The director says it can't find Zeiko's tools (Antigravity or Codex) | **Settings → AI director → Connect Zeiko MCP**. Claude Code connects by itself. |
| Windows setup: *"path is too long"* | Move the code folder somewhere shorter, such as `C:\Users\you\Zeiko-src`, and run setup again. |
| Windows setup stops at Visual Studio Build Tools | Approve the admin prompt. Rust needs Microsoft's C++ build tools (a one-time install of a few GB). |
| Mac setup stops at Command Line Tools | Click **Install** in Apple's dialog, wait for it to finish, then run setup again. |
| `pnpm` or `cargo`: *command not found* | You only need these for development. Open a new terminal; on a Mac, also run `export PATH="$PWD/.runtime/node/bin:$HOME/.cargo/bin:$PATH"`. |

**Recording on a Mac:** the Capture tab records on Windows only for now. On a Mac, record with QuickTime or OBS and upload the file. Everything else works the same on both.

### Opening an unsigned app

Zeiko isn't signed with an Apple or Microsoft certificate yet. Installing with your AI agent (Option 1) or with one command (Option 2) avoids these steps. If you downloaded the installer in a browser:

- **Mac:** open the `.dmg` and drag **Zeiko Studio** to **Applications**. The first time you open it, macOS blocks it: open **System Settings → Privacy & Security**, scroll down, click **Open Anyway** and confirm. Or run this once in Terminal:
  ```bash
  xattr -cr "/Applications/Zeiko Studio.app"
  ```
- **Windows:** run the `setup.exe`. If SmartScreen appears, click **More info → Run anyway**. It installs for your user only, with no admin prompt.

---

## For developers

```bash
pnpm dev        # engine (debug) + studio UI with hot reload at http://localhost:5173
pnpm start      # incremental release build, then open the desktop app
pnpm test       # Rust tests + UI type-check
pnpm bundle     # build an installer for this machine (.dmg / setup .exe)
pnpm doctor     # show which runtime programs are installed

./target/release/zeiko setup            # install missing FFmpeg / Node / browser / transcription / voice
./target/release/zeiko setup codex      # install an AI agent: claude, agy or codex
```

### Releasing

1. Set the new version in `Cargo.toml`, `package.json`, `apps/studio/package.json`, `workers/ts/package.json`, `apps/desktop/src-tauri/Cargo.toml` and `apps/desktop/src-tauri/tauri.conf.json`, refresh both `Cargo.lock` files, and commit.
2. Once CI is green, tag that commit and push the tag (`git tag v1.2.3 && git push origin v1.2.3`).
3. The **Release** workflow builds the Apple Silicon, Intel and Windows installers and attaches them to a draft release. Check all three are there, then publish the draft. The Releases tab and the one-command install pick it up.

In Claude Code, `/release` walks through this, and a hook reminds the agent after each commit to check whether the README or a release is due (see `.claude/skills/release/`).

GitHub Actions also runs:
- **CI** on every push and PR: tests and builds on macOS and Windows.
- **Install test** on PRs that change the installers: a full one-command source install on a clean Mac, checking that the app starts. Run it from the Actions tab to also test the app installers on macOS and Windows against the latest release.

### How it fits together

```
crates/vh-core     engine: compositor, transcripts, agent harness, style packs, setup/installer
crates/vh-cli      `zeiko`: CLI + local API server (port 4747)
crates/vh-mcp      `zeiko-mcp`: stdio MCP server the AI agent uses (zeiko_search / zeiko_execute)
apps/studio        React 19 + Vite UI
apps/desktop       Tauri v2 shell; starts the engine (installed builds copy skills/assets to ~/Zeiko)
workers/ts         Playwright workers (motion graphics, website capture, slides)
workers/py         transcription (Parakeet), voiceover (Kokoro), caption checks, link downloads, local enhancement
skills/            style packs and workflow skills the AI director reads
assets/            royalty-free music and SFX, style previews, app icon
scripts/           setup, start, dev and bundle scripts
install*.sh/.ps1   one-command installers: install-app.* installs a release, install.* builds from source
```

Runtime tools are installed into `.runtime/` (or `~/Zeiko/.runtime` for the installed app): FFmpeg (static build), Node.js (checksum-verified), uv, and Python 3.12 for the transcription engine. The engine adds them to `PATH` for everything it launches, including your AI agent.

### Private, per-machine files (never committed)

`brand.json`, `NOTES.md`, `blacklist.md`, `integrations.json` (MCP API keys), `cutroom_settings.json`, `workspace_folders.json`, `cutroom_devices.json`, `.runtime/` and everything in `projects/`.

Your brand kit is shared with the AI only when **Settings → Brand kit → Share with the AI director** is on. It's off by default.

### Built with

Zeiko downloads and runs these open-source projects, each under its own licence: [FFmpeg](https://ffmpeg.org), [Playwright](https://playwright.dev), [Parakeet](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M), [yt-dlp](https://github.com/yt-dlp/yt-dlp), [Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN), [RIFE](https://github.com/nihui/rife-ncnn-vulkan), [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) and [OpenCV](https://opencv.org).

Linked videos are downloaded only for the director to study. Use them within the rules of the site and the rights of whoever made them.
