# Installing Zeiko Studio: instructions for an AI agent

You are an AI coding agent (Claude Code, Antigravity, Codex or similar) and a user asked you to set up Zeiko Studio, usually with just "set up https://github.com/zainalshanan/zeiko". Do the whole setup for them. They may not be technical: run every command yourself and say in plain language what is happening.

There are two ways to install. **Use part A (the ready-made app) without asking.** Use part B (from source) only if the user wants to change Zeiko's code or run unreleased work, or if they are on Linux.

## Rules

- Don't use `sudo` or change system settings. Everything installs for the current user.
- Only pause for things the user has to do themselves: signing in to an AI plan, closing an open Zeiko, or approving a system dialog. Tell them exactly what to click, and wait.
- Don't edit the repo's files and don't commit anything. If a step fails, read the error, fix the cause if it's environmental (missing tool, closed app, network), and run the same step again. Every step is safe to repeat.

# Part A: The app (default)

About 2 minutes for the app, then a few more to download its tools.

## A1. Install

Ask the user to quit Zeiko first if it's open. The same command updates an existing install; projects aren't touched.

| OS | Command |
|---|---|
| macOS | `curl -fsSL https://raw.githubusercontent.com/zainalshanan/zeiko/master/install-app.sh \| bash` |
| Windows (PowerShell) | `irm https://raw.githubusercontent.com/zainalshanan/zeiko/master/install-app.ps1 \| iex` |

No GitHub account is needed. It worked when it prints `Zeiko Studio is installed.` On Windows, check for that line rather than the exit code. The app then opens by itself; leave it open for the next step. If no release exists, use part B.

## A2. Install Zeiko's tools

The open app runs a local server on port 4747. Use it to install FFmpeg, Node.js, the headless browser, transcription and voiceover into Zeiko's own folder, the same as the **Install everything** button:

1. Wait until `http://127.0.0.1:4747/api/health` answers (up to a minute on first launch).
2. Start the install. It skips anything already there.
   - macOS: `curl -fsS -X POST http://127.0.0.1:4747/api/setup/install`
   - Windows (PowerShell): `Invoke-RestMethod -Method Post http://127.0.0.1:4747/api/setup/install`
   - A 409 "Setup is already running" means the user already pressed the button. Just wait for it.
3. Check `GET http://127.0.0.1:4747/api/setup` every 10 seconds or so until `job.finished` is `true`. `job.log` shows progress.
4. Done when `job.ok` is `true` and every item in `components` with `"required": true` has `"ok": true`. If not, read `job.error` and `job.log`, then start the install again.

The same reply lists the AI directors (`claude`, `agy`, `codex`), whether each is installed and signed in, and `workspace`, the folder that holds `projects`. It can include account emails; don't repeat them.

## A3. AI director

Zeiko's AI director runs on an agent CLI the user already pays for: **Claude Code**, **Antigravity** or **Codex**. If one shows `"ok": true` and `"signed_in": true`, nothing is needed: they pick it on Zeiko's welcome screen. Otherwise tell them to press **Install** and **Sign in** there. Don't choose a paid plan for them.

Now go to **Finish** at the end of this page.

# Part B: From source

Takes 10–20 minutes the first time (compiling plus about 1.5 GB of downloads). Run it in the background or with a long timeout, and check its log rather than assuming it hung. Two steps can need the user: Apple's Command Line Tools dialog (macOS) and the admin prompt for Visual Studio C++ Build Tools (Windows).

## B1. Get the code

- If the user already downloaded or cloned the repo, use that folder. A downloaded ZIP unzips to a folder named `zeiko-master`.
- Otherwise clone it: `git clone https://github.com/zainalshanan/zeiko.git ~/Zeiko-src` (`%USERPROFILE%\Zeiko-src` on Windows). If `git` is missing on Windows, use the one-line source installer instead: `irm https://raw.githubusercontent.com/zainalshanan/zeiko/master/install.ps1 | iex`. It downloads a ZIP and runs setup, so skip to B4.
- **macOS:** if `git` asks for the Command Line Tools, a dialog opens. Ask the user to click **Install**, wait for it to finish, then continue.

## B2. Make sure Zeiko isn't running

If an older Zeiko is open, ask the user to quit it. Rebuilding replaces the app's files.

## B3. Run setup

From the repo folder:

| OS | Command |
|---|---|
| macOS / Linux | `bash scripts/setup.sh > setup.log 2>&1` |
| Windows (PowerShell) | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\setup.ps1 *> setup.log` |

What it does:
1. Installs Rust (rustup), Node.js 22 (a private copy in `.runtime/` if the computer doesn't have Node 20+) and pnpm.
2. Builds the UI, the engine and the desktop app.
3. Downloads FFmpeg, a headless browser, transcription and voiceover into `.runtime/`.
4. Adds a shortcut: `~/Applications/Zeiko Studio.app` on macOS, Desktop and Start menu on Windows.
5. Opens the app. Set `ZEIKO_NO_LAUNCH=1` to skip this.

Check progress with `tail -n 30 setup.log` (PowerShell: `Get-Content setup.log -Tail 30`). It ends with `==> Zeiko is ready.`

Known pauses and errors:
- **"Finish the Command Line Tools install, then run this script again"** (macOS): ask the user to complete the Apple dialog, then re-run.
- **Visual Studio Build Tools** (Windows): an admin prompt appears and the install takes several minutes. Ask the user to approve it.
- **"Zeiko is open"**: ask the user to close Zeiko, then re-run.
- **"winget isn't available"** (Windows): ask the user to install **App Installer** from the Microsoft Store, then re-run.
- **"This folder's path is too long"** (Windows): move the repo folder somewhere shorter, such as `%USERPROFILE%\Zeiko-src`, and re-run.
- **Network errors while downloading**: re-run; downloads are retried and finished steps are skipped.

## B4. Verify

```bash
./target/release/zeiko setup --check        # Windows: .\target\release\zeiko.exe setup --check
```

FFmpeg, Node.js, Headless browser, Transcription engine and Voiceover engine should all show ✓. If one shows ✗, run `./target/release/zeiko setup` (no flags) to install what's missing.

## B5. AI director (only with the user's agreement)

Zeiko's AI director runs on whichever agent CLI the user already pays for. Don't pick one for them; ask which they use. You can install it with:

```bash
./target/release/zeiko setup claude    # Claude Code (Claude plan)
./target/release/zeiko setup agy       # Antigravity CLI (Google account)
./target/release/zeiko setup codex     # Codex CLI (ChatGPT plan)
```

The user can also do this from Zeiko's welcome screen: **Install**, then **Sign in**. Signing in happens once, in a terminal the app opens for them.

# Finish

Tell the user, in a short summary:
- **How to open Zeiko:**
  - macOS: Applications → Zeiko Studio.
  - Windows: Start menu or Desktop → Zeiko Studio.
- **Where their projects are saved:** for a source install, the `projects` folder inside the repo folder; for the installed app, `~/Zeiko/projects` (give the full path).
- **What's left:** pick or sign in to an AI director on the welcome screen, if they haven't.
- **Recording on macOS:** the Capture tab records on Windows only for now. On a Mac they can record with QuickTime and upload the file.
- **What to try first:** start a project, drop in a clip, and ask the director for something like *"cut the ums, add captions and music"*.
