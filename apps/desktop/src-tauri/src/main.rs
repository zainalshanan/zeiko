#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

struct SidecarState(Mutex<Option<Child>>);
struct PrompterProject(Mutex<String>);

fn find_workspace_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf());
        while let Some(dir) = cur {
            if dir.join("projects").exists() && dir.join("crates").exists() {
                return dir;
            }
            cur = dir.parent().map(|p| p.to_path_buf());
        }
    }
    // Fallbacks: explicit CUTROOM_HOME, then the current directory (e.g. `cargo run` from the repo).
    if let Ok(home) = std::env::var("CUTROOM_HOME") {
        let p = PathBuf::from(home);
        if p.exists() {
            return p;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut cur = Some(cwd.clone());
        while let Some(dir) = cur {
            if dir.join("projects").exists() && dir.join("crates").exists() {
                return dir;
            }
            cur = dir.parent().map(|p| p.to_path_buf());
        }
        return cwd;
    }
    PathBuf::from(".")
}

/// PATH for the engine sidecar. GUI apps on macOS start with a minimal PATH, so add Homebrew;
/// on Windows add scoop shims.
fn sidecar_path() -> String {
    let cur_path = std::env::var("PATH").unwrap_or_default();
    if cfg!(windows) {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_default();
        format!("{user_profile}\\scoop\\shims;{user_profile}\\scoop\\apps\\python\\current;{cur_path}")
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        format!("/opt/homebrew/bin:/usr/local/bin:{home}/.cargo/bin:{home}/.local/bin:{cur_path}")
    }
}

fn ensure_cutroom_api_running() -> Option<Child> {
    if TcpStream::connect("127.0.0.1:4747").is_ok() {
        return None;
    }
    let root = find_workspace_root();
    let exe_name = if cfg!(windows) { "cutroom.exe" } else { "cutroom" };
    let candidates = [
        root.join("target").join("release").join(exe_name),
        root.join("target").join("debug").join(exe_name),
    ];
    let bin = candidates.into_iter().find(|p| p.exists())?;

    let enriched_path = sidecar_path();

    let mut cmd = Command::new(bin);
    cmd.args(["serve", "--projects-dir", "projects", "--port", "4747"])
        .current_dir(&root)
        .env("PATH", enriched_path);

    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    cmd.spawn().ok()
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
        .title("Cutroom Eye-Line Prompter")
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
    let sidecar = ensure_cutroom_api_running();

    let app = tauri::Builder::default()
        .manage(SidecarState(Mutex::new(sidecar)))
        .manage(PrompterProject(Mutex::new(String::new())))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_prompter_project,
            toggle_floating_prompter,
            close_prompter_window
        ])
        .setup(|app| {
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyR);
            let handle = app.handle().clone();
            let _ = app.global_shortcut().on_shortcut(shortcut, move |_app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    let _ = handle.emit("cutroom://toggle-record", ());
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Failed to build Cutroom Studio native app");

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
