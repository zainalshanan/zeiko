# Installing Cutroom Studio: instructions for an AI agent

You are an AI coding agent (Claude Code, Antigravity, Codex or similar) helping a user install Cutroom Studio. Follow these steps in order. Keep the user informed in plain language; they may not be technical.

## Rules

- Don't use `sudo` or change system settings. Everything installs for the current user.
- Two steps can need the user. Pause, tell them exactly what to click, and wait:
  - **macOS:** Apple's Command Line Tools install dialog.
  - **Windows:** the admin prompt for Visual Studio C++ Build Tools.
- Don't edit the repo's files and don't commit anything. If a step fails, read the error, fix the cause if it's environmental (missing tool, closed app, network), and re-run the same script. The scripts are safe to re-run.
- Setup takes **10–20 minutes** the first time (compiling plus about 1 GB of downloads). Run it in the background or with a long timeout, and check its log rather than assuming it hung.

## 0. Choose the install type

Ask the user which they want, if it isn't clear:

- **The app (recommended for most people).** Installs the ready-made app in about 2 minutes, with nothing to compile. Needs a published release on GitHub, and while the repo is private, the GitHub CLI (`gh`) signed in. Check with `gh auth status`; if it isn't signed in, ask the user to run `gh auth login` themselves, because it opens a browser.

  | OS | Command |
  |---|---|
  | macOS | `gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install-app.sh \| bash` |
  | Windows (PowerShell) | `gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install-app.ps1 \| Out-String \| iex` |

  Set `CUTROOM_NO_LAUNCH=1` to skip opening the app at the end. If it reports that no release exists, use the source install instead. When it succeeds, skip to step 5: the installed app sets up FFmpeg and the other tools from its welcome screen (**Install everything**). Projects are saved in `~/Cutroom/projects`.

- **From source.** Needed to change Cutroom or to run unreleased work. Takes 10–20 minutes. Continue with step 1.

## 1. Get the code

- If the user already downloaded or cloned the repo, use that folder. A downloaded ZIP unzips to a folder named `videoharness-master`.
- Otherwise clone it to `~/Cutroom-src` (`%USERPROFILE%\Cutroom-src` on Windows):
  - With the GitHub CLI signed in (needed while the repo is private): `gh repo clone zainalshanan/videoharness ~/Cutroom-src`
  - Otherwise: `git clone https://github.com/zainalshanan/videoharness.git ~/Cutroom-src`
  - If both fail because the repo is private, ask the user to download the ZIP from GitHub (green **Code** button → **Download ZIP**), unzip it, and tell you where it is.
- **macOS:** if `git` asks for the Command Line Tools, a dialog opens. Ask the user to click **Install**, wait for it to finish, then continue.

## 2. Make sure Cutroom isn't running

If an older Cutroom is open, ask the user to quit it. Rebuilding replaces the app's files.

## 3. Run setup

From the repo folder:

| OS | Command |
|---|---|
| macOS / Linux | `bash scripts/setup.sh > setup.log 2>&1` |
| Windows (PowerShell) | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\setup.ps1 *> setup.log` |

What it does:
1. Installs Rust (rustup), Node.js 22 (a private copy in `.runtime/` if the computer doesn't have Node 20+) and pnpm.
2. Builds the UI, the engine and the desktop app.
3. Downloads FFmpeg, a headless browser and the transcription engine into `.runtime/`.
4. Adds a shortcut: `~/Applications/Cutroom Studio.app` on macOS, Desktop and Start menu on Windows.
5. Opens the app. Set `CUTROOM_NO_LAUNCH=1` to skip this.

Check progress with `tail -n 30 setup.log` (PowerShell: `Get-Content setup.log -Tail 30`). It ends with `==> Cutroom is ready.`

Known pauses and errors:
- **"Finish the Command Line Tools install, then run this script again"** (macOS): ask the user to complete the Apple dialog, then re-run.
- **Visual Studio Build Tools** (Windows): an admin prompt appears and the install takes several minutes. Ask the user to approve it.
- **"Cutroom is open"**: ask the user to close Cutroom, then re-run.
- **"winget isn't available"** (Windows): ask the user to install **App Installer** from the Microsoft Store, then re-run.
- **"This folder's path is too long"** (Windows): move the repo folder somewhere shorter, such as `%USERPROFILE%\Cutroom-src`, and re-run.
- **Network errors while downloading**: re-run; downloads are retried and finished steps are skipped.

## 4. Verify

```bash
./target/release/cutroom setup --check        # Windows: .\target\release\cutroom.exe setup --check
```

FFmpeg, Node.js, Headless browser and Transcription engine should all show ✓. If one shows ✗, run `./target/release/cutroom setup` (no flags) to install what's missing.

## 5. AI director (only with the user's agreement)

Cutroom's AI director runs on whichever agent CLI the user already pays for. Don't pick one for them; ask which they use. You can install it with:

```bash
./target/release/cutroom setup claude    # Claude Code (Claude plan)
./target/release/cutroom setup agy       # Antigravity CLI (Google account)
./target/release/cutroom setup codex     # Codex CLI (ChatGPT plan)
```

With the installed app, the user does this from Cutroom's welcome screen instead: **Install**, then **Sign in**. With a source install they can also do it there. Signing in happens once, in a terminal the app opens for them.

## 6. Tell the user

Finish with a short summary:
- **How to open Cutroom:**
  - macOS: Applications → Cutroom Studio, or double-click `Cutroom.command`.
  - Windows: Start menu or Desktop → Cutroom Studio, or double-click `Cutroom.cmd`.
- **Where their projects are saved:** for a source install, the `projects` folder inside the repo folder; for the installed app, `~/Cutroom/projects` (give the full path).
- **What's left:** pick or sign in to an AI director on the welcome screen, if they haven't.
- **Recording on macOS:** the Capture tab records on Windows only for now. On a Mac they can record with QuickTime and upload the file.
