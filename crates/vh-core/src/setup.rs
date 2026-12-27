//! First-run setup: detects the programs Zeiko renders with and installs missing ones into
//! `<workspace>/.runtime` without admin rights, package managers or a terminal.
//!
//! - FFmpeg + FFprobe: static builds (BtbN on Windows/Linux, martin-riedl.de on macOS)
//! - Node.js: the official LTS archive from nodejs.org (SHA-256 verified)
//! - Python: `uv` (SHA-256 verified) creates `workers/py/.venv` and downloads Python itself
//! - Voiceover: the Kokoro voice model (SHA-256 verified by the worker) in `~/.cache/kokoro-onnx`
//! - Headless browser: Playwright Chromium for website capture and motion graphics
//! - AI agents (optional, the user picks): Claude Code, Antigravity CLI, Codex CLI via their official installers
//!
//! Downloads use the `curl` and `tar` that ship with macOS and Windows 10+.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize)]
pub struct SetupComponent {
    pub id: &'static str,
    pub label: &'static str,
    pub why: &'static str,
    /// Zeiko can't render without it.
    pub required: bool,
    pub ok: bool,
    pub detail: String,
    /// Install button works on this OS.
    pub installable: bool,
    /// For AI CLI components: whether the CLI is already authenticated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
}

pub const COMPONENT_IDS: &[&str] = &["ffmpeg", "node", "browser", "python", "voice", "claude", "agy", "codex"];

/// AI director CLIs Zeiko can install. None is preferred: the user picks whichever plan they have.
pub const AGENT_IDS: &[&str] = &["claude", "agy", "codex"];

pub fn runtime_dir(root: &Path) -> PathBuf {
    root.join(".runtime")
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Folders added to PATH for every process Zeiko starts: the managed runtime plus the usual places
/// CLIs live, because apps launched from Finder/Explorer start with a minimal PATH.
pub fn extra_path_dirs(root: &Path) -> Vec<PathBuf> {
    let rt = runtime_dir(root);
    let mut dirs = vec![
        rt.join("ffmpeg"),
        if cfg!(windows) { rt.join("node") } else { rt.join("node").join("bin") },
        rt.join("uv"),
    ];
    if let Some(home) = home_dir() {
        dirs.push(home.join(".local").join("bin"));
        if cfg!(windows) {
            dirs.push(home.join("scoop").join("shims"));
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                dirs.push(PathBuf::from(local).join("agy").join("bin"));
            }
            if let Some(appdata) = std::env::var_os("APPDATA") {
                dirs.push(PathBuf::from(appdata).join("npm"));
            }
        } else {
            dirs.push(PathBuf::from("/opt/homebrew/bin"));
            dirs.push(PathBuf::from("/usr/local/bin"));
            dirs.push(home.join(".cargo").join("bin"));
            dirs.push(home.join(".bun").join("bin"));
            dirs.push(home.join(".volta").join("bin"));
            // nvm: newest installed Node's bin (where `npm i -g` CLIs such as claude land).
            if let Ok(entries) = std::fs::read_dir(home.join(".nvm").join("versions").join("node")) {
                let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path().join("bin")).collect();
                versions.sort();
                if let Some(latest) = versions.pop() {
                    dirs.push(latest);
                }
            }
        }
    }
    dirs
}

/// Prepend the managed runtime and common CLI folders to this process's PATH (children inherit it).
/// Safe to call again after installing something.
pub fn augment_process_path(root: &Path) {
    let current: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let mut front: Vec<PathBuf> = Vec::new();
    for d in extra_path_dirs(root) {
        if d.is_dir() && !current.iter().any(|c| c == &d) && !front.contains(&d) {
            front.push(d);
        }
    }
    if front.is_empty() {
        return;
    }
    front.extend(current);
    if let Ok(joined) = std::env::join_paths(front) {
        // SAFETY: called at startup and from the single setup job; std serialises its own env access.
        unsafe { std::env::set_var("PATH", joined) };
    }
}

fn first_line_of(bin: &Path, arg: &str) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.arg(arg).stdin(Stdio::null());
    no_window(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    text.lines().next().map(|l| l.split(" Copyright").next().unwrap_or(l).trim().to_string())
}

fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn venv_python(root: &Path) -> PathBuf {
    let venv = root.join("workers").join("py").join(".venv");
    if cfg!(windows) { venv.join("Scripts").join("python.exe") } else { venv.join("bin").join("python") }
}

fn requirements_hash(root: &Path) -> String {
    let req = std::fs::read(root.join("workers").join("py").join("requirements.txt")).unwrap_or_default();
    hex::encode(Sha256::digest(&req))
}

fn python_marker(root: &Path) -> PathBuf {
    runtime_dir(root).join("python-ready")
}

fn python_ready(root: &Path) -> bool {
    let py = venv_python(root);
    if !py.is_file() {
        return false;
    }
    let want = requirements_hash(root);
    if std::fs::read_to_string(python_marker(root)).map(|s| s.trim() == want).unwrap_or(false) {
        return true;
    }
    // Venv made by hand or by the setup script: verify once, then remember.
    let mut cmd = Command::new(&py);
    cmd.args(["-c", "import onnx_asr, soundfile, kokoro_onnx, yt_dlp"]).stdout(Stdio::null()).stderr(Stdio::null());
    no_window(&mut cmd);
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    if ok {
        let _ = std::fs::create_dir_all(runtime_dir(root));
        let _ = std::fs::write(python_marker(root), want);
    }
    ok
}

/// The Kokoro voice model, where `tts_kokoro.py` keeps it.
fn voice_model_ready() -> bool {
    let dir = home_dir().unwrap_or_default().join(".cache").join("kokoro-onnx");
    ["kokoro-v1.0.onnx", "voices-v1.0.bin"].iter().all(|f| dir.join(f).is_file())
}

fn playwright_cache_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH") {
        return Some(PathBuf::from(p));
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("ms-playwright"))
    } else if cfg!(target_os = "macos") {
        home_dir().map(|h| h.join("Library").join("Caches").join("ms-playwright"))
    } else {
        home_dir().map(|h| h.join(".cache").join("ms-playwright"))
    }
}

fn chromium_installed() -> bool {
    playwright_cache_dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("chromium"))
        })
        .unwrap_or(false)
}

fn browser_state(root: &Path) -> (bool, String) {
    let ts = root.join("workers").join("ts");
    if !ts.join("dist").join("index.js").is_file() {
        return (false, "Motion-graphics worker isn't built yet".into());
    }
    if !ts.join("node_modules").join("playwright").is_dir() {
        return (false, "Playwright isn't installed yet".into());
    }
    if !chromium_installed() {
        return (false, "Chromium isn't downloaded yet".into());
    }
    (true, "Playwright Chromium".into())
}

pub fn status(root: &Path) -> Vec<SetupComponent> {
    let ffmpeg = which::which("ffmpeg").ok();
    let ffprobe = which::which("ffprobe").ok();
    let (ff_ok, ff_detail) = match (&ffmpeg, &ffprobe) {
        (Some(f), Some(_)) => (true, first_line_of(f, "-version").unwrap_or_else(|| "installed".into())),
        (Some(_), None) => (false, "FFprobe is missing".into()),
        _ => (false, "Not installed".into()),
    };
    let node = which::which("node").ok();
    let node_detail = node
        .as_ref()
        .and_then(|n| first_line_of(n, "--version"))
        .map(|v| format!("Node {v}"));
    let (browser_ok, browser_detail) = browser_state(root);
    let py_ok = python_ready(root);
    let voice_ok = voice_model_ready();
    let agent = |id: &'static str, label: &'static str, why: &'static str| {
        let found = which::which(id).ok();
        let (signed_in, account_label) = match &found {
            Some(p) => crate::agent::probe_cli_auth(id, p),
            None => (None, None),
        };
        let detail = match (&found, &signed_in, &account_label) {
            (Some(_), Some(true), Some(acct)) => format!("Signed in · {acct}"),
            (Some(_), Some(true), None) => "Signed in".into(),
            (Some(_), Some(false), _) => "Installed · sign in needed".into(),
            (Some(p), _, _) => p.to_string_lossy().into_owned(),
            (None, _, _) => "Not installed".into(),
        };
        SetupComponent {
            id,
            label,
            why,
            required: false,
            ok: found.is_some(),
            detail,
            installable: true,
            signed_in,
            account_label,
        }
    };

    vec![
        SetupComponent {
            id: "ffmpeg",
            label: "FFmpeg",
            why: "Renders and exports every video",
            required: true,
            ok: ff_ok,
            detail: ff_detail,
            installable: true,
            signed_in: None,
            account_label: None,
        },
        SetupComponent {
            id: "node",
            label: "Node.js",
            why: "Runs motion graphics, slides and website capture",
            required: true,
            ok: node.is_some() && node_detail.is_some(),
            detail: node_detail.unwrap_or_else(|| "Not installed".into()),
            installable: true,
            signed_in: None,
            account_label: None,
        },
        SetupComponent {
            id: "browser",
            label: "Headless browser",
            why: "Draws animated overlays and records websites",
            required: true,
            ok: browser_ok,
            detail: browser_detail,
            installable: true,
            signed_in: None,
            account_label: None,
        },
        SetupComponent {
            id: "python",
            label: "Transcription engine",
            why: "Local word-level captions (Python + Parakeet ASR)",
            required: true,
            ok: py_ok,
            detail: if py_ok { "Ready".into() } else { "Not installed".into() },
            installable: true,
            signed_in: None,
            account_label: None,
        },
        SetupComponent {
            id: "voice",
            label: "Voiceover engine",
            why: "Reads scripts aloud in a natural voice, on this computer (Kokoro, 340 MB)",
            required: true,
            ok: py_ok && voice_ok,
            detail: match (py_ok, voice_ok) {
                (true, true) => "Ready".into(),
                (true, false) => "The voice model isn't downloaded yet".into(),
                _ => "Not installed".into(),
            },
            installable: true,
            signed_in: None,
            account_label: None,
        },
        agent("claude", "Claude Code", "AI director · uses your Claude plan"),
        agent("agy", "Antigravity CLI", "AI director · uses your Google account"),
        agent("codex", "Codex CLI", "AI director · uses your ChatGPT plan"),
    ]
}

// ---------------------------------------------------------------- install

type Log<'a> = &'a mut dyn FnMut(String);

/// Install the given components (or every missing one when `ids` is empty), in dependency order.
pub fn install(root: &Path, ids: &[String], log: Log) -> Result<(), String> {
    let current = status(root);
    let wanted = |id: &str| -> bool {
        let missing = current.iter().any(|c| c.id == id && !c.ok);
        if ids.is_empty() {
            // "Install everything" skips the optional AI agents; the user picks one.
            missing && current.iter().any(|c| c.id == id && c.required)
        } else {
            missing && ids.iter().any(|i| i == id)
        }
    };
    let rt = runtime_dir(root);
    std::fs::create_dir_all(rt.join("downloads")).map_err(|e| e.to_string())?;

    let mut failures = Vec::new();
    let mut step = |name: &str, f: &mut dyn FnMut(Log) -> Result<(), String>, log: Log| {
        log(format!("── {name}"));
        match f(log) {
            Ok(()) => log(format!("✓ {name} ready")),
            Err(e) => {
                log(format!("✗ {name} failed: {e}"));
                failures.push(name.to_string());
            }
        }
    };

    if wanted("ffmpeg") {
        step("FFmpeg", &mut |log| install_ffmpeg(root, log), log);
    }
    // The browser step needs Node, so install Node first when either is requested.
    let need_browser = wanted("browser");
    let need_node_for = need_browser || wanted("codex");
    if wanted("node") || (need_node_for && which::which("node").is_err()) {
        step("Node.js", &mut |log| install_node(root, log), log);
    }
    augment_process_path(root);
    if need_browser {
        step("Headless browser", &mut |log| install_browser(root, log), log);
    }
    // The voice runs in the same Python environment as transcription.
    let need_voice = wanted("voice");
    if wanted("python") || (need_voice && !python_ready(root)) {
        step("Transcription engine", &mut |log| install_python(root, log), log);
    }
    if need_voice {
        step("Voiceover engine", &mut |log| install_voice(root, log), log);
    }
    for (id, name) in [("claude", "Claude Code"), ("agy", "Antigravity CLI"), ("codex", "Codex CLI")] {
        if wanted(id) {
            step(name, &mut |log| install_agent(id, log), log);
        }
    }
    augment_process_path(root);
    let _ = std::fs::remove_dir_all(rt.join("downloads"));

    if failures.is_empty() {
        log("All done.".into());
        Ok(())
    } else {
        Err(format!("{} didn't install. See the log above.", failures.join(", ")))
    }
}

fn run_logged(cmd: &mut Command, log: Log) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    no_window(cmd);
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start {:?}: {e}", cmd.get_program()))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        }));
    }
    if let Some(err) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        }));
    }
    drop(tx);
    for line in rx {
        let line = line.trim_end().to_string();
        if !line.is_empty() {
            log(line);
        }
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("exited with {status}")) }
}

/// On Windows use the curl/tar that ship in System32: Git's GNU tar can't read zips or `C:` paths.
fn system_tool(name: &str) -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let p = root.join("System32").join(format!("{name}.exe"));
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from(name)
}

fn download(url: &str, dest: &Path, log: Log) -> Result<(), String> {
    log(format!("Downloading {url}"));
    let mut cmd = Command::new(system_tool("curl"));
    cmd.args(["-fL", "--retry", "3", "--retry-delay", "2", "-sS", "-o"]).arg(dest).arg(url);
    run_logged(&mut cmd, log)?;
    let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("download was empty".into());
    }
    log(format!("Downloaded {:.1} MB", size as f64 / 1_048_576.0));
    Ok(())
}

fn fetch_text(url: &str) -> Result<String, String> {
    let mut cmd = Command::new(system_tool("curl"));
    cmd.args(["-fsSL", "--retry", "3", url]);
    no_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("couldn't fetch {url}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn verify_sha256(file: &Path, expected: &str, log: Log) -> Result<(), String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let got = hex::encode(Sha256::digest(&bytes));
    if got.eq_ignore_ascii_case(expected.trim()) {
        log("Checksum verified".into());
        Ok(())
    } else {
        Err(format!("checksum mismatch (expected {expected}, got {got})"))
    }
}

fn extract(archive: &Path, into: &Path, log: Log) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(into);
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    log(format!("Extracting {}", archive.file_name().unwrap_or_default().to_string_lossy()));
    let mut cmd = Command::new(system_tool("tar"));
    cmd.arg("-xf").arg(archive).arg("-C").arg(into);
    run_logged(&mut cmd, log)
}

/// Archives usually hold one top-level folder; return it (or the folder itself if there isn't one).
fn single_child_dir(dir: &Path) -> PathBuf {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    if entries.len() == 1 && entries[0].is_dir() { entries[0].clone() } else { dir.to_path_buf() }
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p);
        } else if p.file_name().map(|f| f == name).unwrap_or(false) {
            return Some(p);
        }
    }
    subdirs.into_iter().find_map(|d| find_file(&d, name))
}

fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn replace_dir(from: &Path, to: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(to);
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::rename(from, to).map_err(|e| format!("couldn't move {} into place: {e}", from.display()))
}

fn install_ffmpeg(root: &Path, log: Log) -> Result<(), String> {
    let rt = runtime_dir(root);
    let dl = rt.join("downloads");
    let target = rt.join("ffmpeg");
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;

    if os == "macos" {
        let arch = if arch == "aarch64" { "arm64" } else { "amd64" };
        for tool in ["ffmpeg", "ffprobe"] {
            let zip = dl.join(format!("{tool}.zip"));
            download(
                &format!("https://ffmpeg.martin-riedl.de/redirect/latest/macos/{arch}/release/{tool}.zip"),
                &zip,
                log,
            )?;
            let out = dl.join(format!("{tool}-x"));
            extract(&zip, &out, log)?;
            let bin = find_file(&out, tool).ok_or(format!("{tool} not found in archive"))?;
            let dest = target.join(tool);
            std::fs::copy(&bin, &dest).map_err(|e| e.to_string())?;
            make_executable(&dest);
        }
    } else {
        let asset = match (os, arch) {
            ("windows", _) => "ffmpeg-master-latest-win64-gpl.zip",
            ("linux", "aarch64") => "ffmpeg-master-latest-linuxarm64-gpl.tar.xz",
            ("linux", _) => "ffmpeg-master-latest-linux64-gpl.tar.xz",
            _ => return Err(format!("no FFmpeg build for {os}/{arch}")),
        };
        let archive = dl.join(asset);
        download(
            &format!("https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/{asset}"),
            &archive,
            log,
        )?;
        let out = dl.join("ffmpeg-x");
        extract(&archive, &out, log)?;
        for tool in ["ffmpeg", "ffprobe"] {
            let name = exe(tool);
            let bin = find_file(&out, &name).ok_or(format!("{name} not found in archive"))?;
            let dest = target.join(&name);
            std::fs::copy(&bin, &dest).map_err(|e| e.to_string())?;
            make_executable(&dest);
        }
    }
    let v = first_line_of(&target.join(exe("ffmpeg")), "-version").ok_or("FFmpeg didn't start after install")?;
    log(v);
    Ok(())
}

fn install_node(root: &Path, log: Log) -> Result<(), String> {
    let rt = runtime_dir(root);
    let dl = rt.join("downloads");
    let suffix = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64.tar.gz",
        ("macos", _) => "darwin-x64.tar.gz",
        ("windows", "aarch64") => "win-arm64.zip",
        ("windows", _) => "win-x64.zip",
        ("linux", "aarch64") => "linux-arm64.tar.xz",
        ("linux", _) => "linux-x64.tar.xz",
        (os, arch) => return Err(format!("no Node.js build for {os}/{arch}")),
    };
    let base = "https://nodejs.org/dist/latest-v22.x";
    let sums = fetch_text(&format!("{base}/SHASUMS256.txt"))?;
    let (sha, file) = sums
        .lines()
        .filter_map(|l| l.split_once("  "))
        .find(|(_, f)| f.ends_with(suffix))
        .ok_or("couldn't find the Node.js download")?;
    let archive = dl.join(file);
    download(&format!("{base}/{file}"), &archive, log)?;
    verify_sha256(&archive, sha, log)?;
    let out = dl.join("node-x");
    extract(&archive, &out, log)?;
    replace_dir(&single_child_dir(&out), &rt.join("node"))?;
    let node_bin = if cfg!(windows) { rt.join("node").join("node.exe") } else { rt.join("node").join("bin").join("node") };
    let v = first_line_of(&node_bin, "--version").ok_or("Node didn't start after install")?;
    log(format!("Node {v}"));
    Ok(())
}

fn npm_command() -> Command {
    // npm is a .cmd shim on Windows, which Command can't launch directly.
    if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "npm"]);
        c
    } else {
        Command::new("npm")
    }
}

fn install_browser(root: &Path, log: Log) -> Result<(), String> {
    let ts = root.join("workers").join("ts");
    let node = which::which("node").map_err(|_| "Node.js is needed first")?;
    if !ts.join("node_modules").join("playwright").is_dir() || !ts.join("dist").join("index.js").is_file() {
        log("Installing worker packages (npm install)…".into());
        let mut cmd = npm_command();
        cmd.args(["install", "--no-audit", "--no-fund", "--loglevel=error"]).current_dir(&ts);
        run_logged(&mut cmd, log)?;
    }
    if !ts.join("dist").join("index.js").is_file() {
        log("Building the motion-graphics worker…".into());
        let mut cmd = npm_command();
        cmd.args(["run", "build"]).current_dir(&ts);
        run_logged(&mut cmd, log)?;
    }
    log("Downloading Chromium (about 150 MB)…".into());
    let cli = ts.join("node_modules").join("playwright").join("cli.js");
    let mut cmd = Command::new(node);
    cmd.arg(cli).args(["install", "chromium"]).current_dir(&ts);
    run_logged(&mut cmd, log)?;
    if !chromium_installed() {
        return Err("Chromium didn't appear after install".into());
    }
    Ok(())
}

fn uv_bin(root: &Path) -> Option<PathBuf> {
    let managed = runtime_dir(root).join("uv").join(exe("uv"));
    if managed.is_file() { Some(managed) } else { which::which("uv").ok() }
}

fn install_uv(root: &Path, log: Log) -> Result<PathBuf, String> {
    if let Some(uv) = uv_bin(root) {
        return Ok(uv);
    }
    let triple = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", _) => "x86_64-apple-darwin",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        ("windows", _) => "x86_64-pc-windows-msvc",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("linux", _) => "x86_64-unknown-linux-gnu",
        (os, arch) => return Err(format!("no uv build for {os}/{arch}")),
    };
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let asset = format!("uv-{triple}.{ext}");
    let base = "https://github.com/astral-sh/uv/releases/latest/download";
    let rt = runtime_dir(root);
    let archive = rt.join("downloads").join(&asset);
    download(&format!("{base}/{asset}"), &archive, log)?;
    let sha_line = fetch_text(&format!("{base}/{asset}.sha256"))?;
    let sha = sha_line.split_whitespace().next().unwrap_or_default().to_string();
    verify_sha256(&archive, &sha, log)?;
    let out = rt.join("downloads").join("uv-x");
    extract(&archive, &out, log)?;
    let target = rt.join("uv");
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    for tool in ["uv", "uvx"] {
        if let Some(bin) = find_file(&out, &exe(tool)) {
            let dest = target.join(exe(tool));
            std::fs::copy(&bin, &dest).map_err(|e| e.to_string())?;
            make_executable(&dest);
        }
    }
    uv_bin(root).ok_or_else(|| "uv didn't install".into())
}

fn install_python(root: &Path, log: Log) -> Result<(), String> {
    let uv = install_uv(root, log)?;
    let py_dir = root.join("workers").join("py");
    let venv = py_dir.join(".venv");
    if !venv_python(root).is_file() {
        log("Creating the Python environment (uv downloads Python 3.12 if needed)…".into());
        let mut cmd = Command::new(&uv);
        cmd.args(["venv", "--python", "3.12"]).arg(&venv);
        run_logged(&mut cmd, log)?;
    }
    if cfg!(windows) {
        // The plain and DirectML builds share one folder: clear both, or the old one keeps winning.
        let mut cmd = Command::new(&uv);
        cmd.args(["pip", "uninstall", "--python"]).arg(venv_python(root)).args(["onnxruntime", "onnxruntime-directml"]);
        run_logged(&mut cmd, log)?;
    }
    log("Installing transcription and voice packages…".into());
    let mut cmd = Command::new(&uv);
    cmd.args(["pip", "install", "--python"])
        .arg(venv_python(root))
        .arg("-r")
        .arg(py_dir.join("requirements.txt"))
        .arg("--override")
        .arg(py_dir.join("overrides.txt"));
    run_logged(&mut cmd, log)?;
    let _ = std::fs::remove_file(python_marker(root));
    if python_ready(root) { Ok(()) } else { Err("packages installed but failed to import".into()) }
}

fn install_voice(root: &Path, log: Log) -> Result<(), String> {
    log("Downloading the voice model (about 340 MB)…".into());
    let mut cmd = Command::new(venv_python(root));
    cmd.arg(root.join("workers").join("py").join("tts_kokoro.py")).arg("--prepare");
    run_logged(&mut cmd, log)?;
    if voice_model_ready() { Ok(()) } else { Err("the voice model didn't appear after the download".into()) }
}

/// `curl`, preferring the one that ships with the system.
pub(crate) fn curl() -> Command {
    Command::new(system_tool("curl"))
}

/// Update an installed agent CLI with its own updater, then check that the version really moved.
pub fn update_agent(id: &str, log: Log) -> Result<(), String> {
    use crate::agent_catalog as catalog;
    if !AGENT_IDS.contains(&id) {
        return Err(format!("unknown agent {id}"));
    }
    let bin = which::which(id).map_err(|_| "It isn't installed yet.".to_string())?;
    let before = catalog::installed_version(&bin);
    // An npm copy of Codex is replaced through npm; everything else updates itself.
    let from_npm = std::fs::canonicalize(&bin)
        .unwrap_or_else(|_| bin.clone())
        .to_string_lossy()
        .replace('\\', "/")
        .split('/')
        .any(|part| part == "npm" || part == "node_modules");
    let mut cmd = if id == "codex" && from_npm {
        let mut c = npm_command();
        c.args(["install", "-g", "@openai/codex@latest", "--no-audit", "--no-fund"]);
        c
    } else {
        let mut c = Command::new(&bin);
        c.arg("update");
        c
    };
    log(format!("Updating from {}…", before.as_deref().unwrap_or("the installed version")));
    let result = run_logged(&mut cmd, log);
    catalog::forget_cached();
    result?;
    let after = which::which(id).ok().and_then(|b| catalog::installed_version(&b));
    match (&after, catalog::latest_version(id)) {
        (Some(now), Some(latest)) if catalog::is_newer(&latest, now) => {
            Err(format!("The updater finished, but version {now} is still installed ({latest} is out)."))
        }
        _ => {
            log(format!("✓ Now on {}", after.as_deref().unwrap_or("the newest version")));
            Ok(())
        }
    }
}

/// Run the agent's official installer (Anthropic / Google / OpenAI). Each signs in on first run.
fn install_agent(id: &str, log: Log) -> Result<(), String> {
    let script = |unix: &str, win: &str| -> Command {
        if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &format!("irm {win} | iex")]);
            c
        } else {
            let mut c = Command::new("bash");
            c.args(["-c", &format!("curl -fsSL {unix} | bash")]);
            c
        }
    };
    let mut cmd = match id {
        "claude" => script("https://claude.ai/install.sh", "https://claude.ai/install.ps1"),
        "agy" => script("https://antigravity.google/cli/install.sh", "https://antigravity.google/cli/install.ps1"),
        "codex" => {
            which::which("node").map_err(|_| "Node.js is needed first")?;
            let mut c = npm_command();
            c.args(["install", "-g", "@openai/codex", "--no-audit", "--no-fund"]);
            c
        }
        other => return Err(format!("unknown agent {other}")),
    };
    log("Running the official installer…".into());
    run_logged(&mut cmd, log)?;
    log("Next: press Sign in to log in once.".into());
    Ok(())
}

/// Dedicated login subcommand for each AI CLI so clicking Sign in runs auth directly
/// instead of opening an interactive workspace REPL ("Do you trust this folder?").
pub fn sign_in_args_for(binary: &str) -> &'static [&'static str] {
    match binary {
        "claude" => &["auth", "login"],
        "agy" => &["login"],
        "codex" => &["login"],
        _ => &[],
    }
}

/// Open a terminal window running the AI CLI's dedicated sign-in flow.
pub fn open_sign_in_terminal(binary: &str) -> Result<(), String> {
    let bin = which::which(binary).map_err(|_| format!("{binary} isn't installed"))?;
    let bin = bin.to_string_lossy().into_owned();
    let sub_args = sign_in_args_for(binary);
    let cwd = home_dir().unwrap_or_else(|| PathBuf::from("."));

    if cfg!(target_os = "macos") {
        let joined_args = if sub_args.is_empty() {
            String::new()
        } else {
            format!(" {}", sub_args.join(" "))
        };
        let script = format!(
            "tell application \"Terminal\" to do script \"'{}'{}\"\ntell application \"Terminal\" to activate",
            bin.replace('\'', ""),
            joined_args
        );
        Command::new("osascript")
            .args(["-e", &script])
            .spawn()
            .map_err(|e| e.to_string())?;
    } else if cfg!(windows) {
        let mut cmd = Command::new("cmd");
        cmd.current_dir(&cwd)
            .args(["/C", "start", "Zeiko Sign In", "cmd", "/K"])
            .arg(&bin);
        for arg in sub_args {
            cmd.arg(arg);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
    } else {
        let mut cmd = Command::new("x-terminal-emulator");
        cmd.current_dir(&cwd).args(["-e", &bin]);
        for arg in sub_args {
            cmd.arg(arg);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_every_component_and_extends_path_with_runtime() {
        let tmp = std::env::temp_dir().join(format!("vh_setup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(runtime_dir(&tmp).join("ffmpeg")).unwrap();
        let comps = status(&tmp);
        let ids: Vec<&str> = comps.iter().map(|c| c.id).collect();
        assert_eq!(ids, COMPONENT_IDS);
        // No worker build in an empty folder.
        assert!(!comps.iter().find(|c| c.id == "browser").unwrap().ok);
        assert!(!comps.iter().find(|c| c.id == "python").unwrap().ok);
        // The voice model alone isn't enough: it runs in that Python environment.
        assert!(!comps.iter().find(|c| c.id == "voice").unwrap().ok);
        assert!(extra_path_dirs(&tmp).contains(&runtime_dir(&tmp).join("ffmpeg")));
        assert_eq!(sign_in_args_for("claude"), &["auth", "login"]);
        assert_eq!(sign_in_args_for("agy"), &["login"]);
        assert_eq!(sign_in_args_for("codex"), &["login"]);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
