#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Mutex;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

struct SidecarState(Mutex<Option<Child>>);
struct PrompterProject(Mutex<String>);

/// A source checkout: the folder holding `crates/` and `projects/`, found from the exe or the cwd.
fn find_repo_root() -> Option<PathBuf> {
    let is_repo = |d: &Path| d.join("crates").is_dir() && d.join("skills").is_dir();
    let mut starts = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        starts.extend(exe.parent().map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    for start in starts {
        let mut cur = Some(start);
        while let Some(dir) = cur {
            if is_repo(&dir) {
                return Some(dir);
            }
            cur = dir.parent().map(Path::to_path_buf);
        }
    }
    None
}

/// Where an installed app keeps projects, skills and assets: `ZEIKO_HOME`, else `~/Zeiko`
/// (outside Documents, so macOS doesn't prompt and OneDrive doesn't sync renders). Installs from
/// before the rename keep using `CUTROOM_HOME` / `~/Cutroom`, so their projects stay put.
fn user_workspace() -> PathBuf {
    for var in ["ZEIKO_HOME", "CUTROOM_HOME"] {
        if let Some(home) = std::env::var_os(var) {
            return PathBuf::from(home);
        }
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let (new, old) = (home.join("Zeiko"), home.join("Cutroom"));
    if !new.exists() && old.is_dir() {
        return old;
    }
    new
}

fn copy_tree(from: &Path, to: &Path, rel: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from.join(rel))? {
        let entry = entry?;
        let rel_child = rel.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(from, to, &rel_child)?;
            continue;
        }
        let dest = to.join(&rel_child);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if rel_child == Path::new("skills").join("style_catalog.json") && dest.is_file() {
            merge_style_catalog(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

/// New built-in styles replace the old ones; styles the user saved ("custom": true) are kept.
fn merge_style_catalog(bundled: &Path, existing: &Path) -> std::io::Result<()> {
    let read = |p: &Path| -> serde_json::Value {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({ "styles": [] }))
    };
    let mut merged = read(bundled);
    let mine = read(existing);
    if let (Some(out), Some(user)) = (
        merged.get_mut("styles").and_then(|v| v.as_array_mut()),
        mine.get("styles").and_then(|v| v.as_array()),
    ) {
        for style in user {
            let custom = style.get("custom").and_then(|v| v.as_bool()).unwrap_or(false);
            let id = style.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            if custom && !out.iter().any(|s| s.get("id").and_then(|v| v.as_str()) == Some(id)) {
                out.push(style.clone());
            }
        }
    }
    std::fs::write(existing, serde_json::to_string_pretty(&merged).unwrap_or_default())
}

/// Copy the bundled skills/assets/workers into the workspace on first run and after each update.
fn sync_payload(payload: &Path, workspace: &Path) -> std::io::Result<()> {
    let bundle_id = std::fs::read_to_string(payload.join("BUNDLE_ID")).unwrap_or_default();
    let stamp = workspace.join(".runtime").join("bundle-id");
    std::fs::create_dir_all(workspace.join("projects"))?;
    if !bundle_id.is_empty() && std::fs::read_to_string(&stamp).unwrap_or_default() == bundle_id {
        return Ok(());
    }
    copy_tree(payload, workspace, Path::new(""))?;
    std::fs::create_dir_all(stamp.parent().unwrap_or(workspace))?;
    std::fs::write(&stamp, bundle_id)
}

/// PATH for the engine sidecar. GUI apps on macOS start with a minimal PATH, so add Homebrew;
/// on Windows add scoop shims. The engine adds its own managed runtime on top.
fn sidecar_path() -> String {
    let cur_path = std::env::var("PATH").unwrap_or_default();
    if cfg!(windows) {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_default();
        format!("{user_profile}\\scoop\\shims;{cur_path}")
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        format!("/opt/homebrew/bin:/usr/local/bin:{home}/.cargo/bin:{home}/.local/bin:{cur_path}")
    }
}

/// Start `zeiko serve` unless an engine is already listening (e.g. one started from a terminal).
fn ensure_zeiko_api_running(app: &tauri::App) -> Option<Child> {
    if TcpStream::connect("127.0.0.1:4747").is_ok() {
        return None;
    }
    let exe_name = if cfg!(windows) { "zeiko.exe" } else { "zeiko" };
    let payload = app
        .path()
        .resource_dir()
        .ok()
        .map(|r| r.join("payload"))
        .filter(|p| p.join("skills").is_dir());

    let (root, bin) = match (payload, find_repo_root()) {
        // Installed app: engine binary ships next to this exe; data lives in the user workspace.
        (Some(payload), _) => {
            let ws = user_workspace();
            if let Err(e) = sync_payload(&payload, &ws) {
                eprintln!("Zeiko: couldn't prepare {}: {e}", ws.display());
            }
            let bin = std::env::current_exe().ok()?.parent()?.join(exe_name);
            (ws, bin)
        }
        // Source checkout: use the cargo-built engine inside the repo.
        (None, Some(repo)) => {
            let bin = [
                root_bin(&repo, "release", exe_name),
                root_bin(&repo, "debug", exe_name),
            ]
            .into_iter()
            .find(|p| p.exists())?;
            (repo, bin)
        }
        (None, None) => return None,
    };

    let mut cmd = Command::new(bin);
    cmd.args(["serve", "--projects-dir", "projects", "--port", "4747"])
        .current_dir(&root)
        .env("PATH", sidecar_path());

    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    cmd.spawn().ok()
}

fn root_bin(repo: &Path, profile: &str, exe_name: &str) -> PathBuf {
    repo.join("target").join(profile).join(exe_name)
}

#[tauri::command]
fn get_prompter_project(state: tauri::State<'_, PrompterProject>) -> String {
    state.0.lock().map(|g| g.clone()).unwrap_or_default()
}

/// Pop out (or close) a real native OS floating window for the Eye-Line Teleprompter.
/// MUST be `async fn` in Tauri v2 on Windows — synchronous window creation deadlocks WebView2!
#[tauri::command]
async fn toggle_floating_prompter(
    app: tauri::AppHandle,
    state: tauri::State<'_, PrompterProject>,
    project: String,
) -> Result<bool, String> {
    if let Ok(mut guard) = state.0.lock() {
        *guard = project;
    }

    if let Some(existing) = app.get_webview_window("prompter") {
        let _ = existing.close();
        return Ok(false);
    }

    let url = WebviewUrl::App("prompter.html".into());
    let mut builder = WebviewWindowBuilder::new(&app, "prompter", url)
        .title("Zeiko Eye-Line Prompter")
        .inner_size(460.0, 210.0)
        .min_inner_size(320.0, 140.0)
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .resizable(true)
        .focused(true);

    if let Ok(Some(mon)) = app.primary_monitor() {
        let scale = mon.scale_factor();
        let mon_w = mon.size().width as f64 / scale;
        let x = ((mon_w - 460.0) / 2.0).max(0.0);
        builder = builder.position(x, 8.0);
    }

    let win = builder.build().map_err(|e| format!("Window build failed: {e}"))?;
    let _ = win.set_always_on_top(true);
    let _ = win.show();
    let _ = win.set_focus();
    Ok(true)
}

#[tauri::command]
async fn close_prompter_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("prompter") {
        let _ = existing.close();
    }
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .manage(SidecarState(Mutex::new(None)))
        .manage(PrompterProject(Mutex::new(String::new())))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_prompter_project,
            toggle_floating_prompter,
            close_prompter_window
        ])
        .setup(|app| {
            let sidecar = ensure_zeiko_api_running(app);
            if let Ok(mut guard) = app.state::<SidecarState>().0.lock() {
                *guard = sidecar;
            }
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyR);
            let handle = app.handle().clone();
            let _ = app.global_shortcut().on_shortcut(shortcut, move |_app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    let _ = handle.emit("zeiko://toggle-record", ());
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Failed to build Zeiko Studio native app");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<SidecarState>() {
                if let Ok(mut guard) = state.0.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                    }
                }
            }
        }
    });
}
