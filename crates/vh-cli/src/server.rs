use anyhow::Result;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::UNIX_EPOCH;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeFile;
use uuid::Uuid;

use vh_core::agent::{
    clear_driver_sessions, detect_cli_agents, register_zeiko_mcp, run_cli_agent_turn,
    stream_cli_agent_turn_resumable, AgentRunOptions, AgentStreamEvent, AgentUsage,
};
use vh_core::cache::ContentCache;
use vh_core::compositor::{render_master_mp4, MasterRenderRequest};
use vh_core::config::HarnessConfig;
use vh_core::doctor::inspect_environment;
use vh_core::integrations::{
    detect_external_mcp_servers, read_integrations, remove_integration, upsert_integration,
    McpIntegration, McpIntegrationSummary,
};
use vh_core::project::{init_project, list_projects, load_project};
use vh_core::qa::audit_project;
use vh_core::recorder::{
    list_native_devices, start_native_recording, stop_native_recording, ActiveRecording,
    RecorderPrefs, RecorderStatus,
};
use vh_core::router::{choose_animator, provider_catalog};
use vh_core::timeline::{SceneKind, StoryboardScene};
use vh_core::transcript::Transcript;
use vh_core::worker::{WorkerRequest, WorkerSupervisor};
use vh_core::workspace::{
    discover_skills, read_brand_memory, run_python_json_script, save_brand_memory,
    strip_win_prefix, SaveBrandMemoryReq,
};
use vh_core::zoom::{render_smooth_zoom_video, ZoomKeyframe, ZoomPlan};

struct PrompterAsrProc {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

struct AppState {
    projects_dir: PathBuf,
    harness_root: PathBuf,
    active_recording: Mutex<Option<ActiveRecording>>,
    prompter_asr: Mutex<Option<PrompterAsrProc>>,
    active_agent_cancel: Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>,
    /// Live and recently finished director runs, keyed by project, so the app can reconnect
    /// to a run after switching projects and show which projects are working in the background.
    agent_runs: Mutex<HashMap<String, AgentRun>>,
    /// First-run installer job (FFmpeg, Node, Python, browser…), read by the setup screen.
    setup_job: Arc<std::sync::Mutex<SetupJob>>,
}

#[derive(Default, Clone, Serialize)]
struct SetupJob {
    running: bool,
    finished: bool,
    ok: bool,
    error: Option<String>,
    log: Vec<String>,
}

#[derive(Clone)]
struct AgentRun {
    driver: String,
    prompt: String,
    started_ms: u64,
    finished_ms: Option<u64>,
    events: Vec<AgentStreamEvent>,
    /// Number of oldest events evicted past `MAX_RUN_EVENTS` so `from`/`next` cursors stay monotonic.
    dropped: usize,
    ok: Option<bool>,
}

/// Cap on buffered events per run; the newest are kept so a reconnecting viewer sees the latest work.
const MAX_RUN_EVENTS: usize = 4000;

fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn finalize_open_thought(steps: &mut [serde_json::Value], end_ms: u64) {
    if let Some(last) = steps.last_mut() {
        if last["kind"] == "thought" && last["status"] == "running" {
            let start_ms = last["started_ms"].as_u64().unwrap_or(end_ms);
            let dur_ms = end_ms.saturating_sub(start_ms);
            last["status"] = serde_json::json!("done");
            last["elapsed_ms"] = serde_json::json!(end_ms);
            last["label"] = serde_json::json!(if dur_ms >= 200 {
                format!("Thought for {:.1}s", dur_ms as f64 / 1000.0)
            } else {
                "Thought".to_string()
            });
        }
    }
}

/// Fold a run's events into the activity steps the chat shows (same shape as the app's AgentActivityStep).
fn steps_from_events(events: &[AgentStreamEvent]) -> Vec<serde_json::Value> {
    let mut steps: Vec<serde_json::Value> = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        match ev.kind.as_str() {
            "thinking" => {
                let is_replace = ev.tool_id.as_deref() == Some("replace");
                let chunk = ev.detail.as_deref().unwrap_or("");
                let append_existing = steps
                    .last()
                    .map(|s| s["kind"] == "thought" && s["status"] == "running")
                    .unwrap_or(false);
                if append_existing {
                    if let Some(last) = steps.last_mut() {
                        let next_detail = if is_replace {
                            chunk.to_string()
                        } else {
                            format!("{}{}", last["detail"].as_str().unwrap_or(""), chunk)
                        };
                        if !next_detail.is_empty() {
                            last["detail"] = serde_json::json!(next_detail);
                        }
                        last["elapsed_ms"] = serde_json::json!(ev.elapsed_ms);
                    }
                } else {
                    steps.push(serde_json::json!({
                        "id": format!("th{i}"),
                        "kind": "thought",
                        "label": "Thinking…",
                        "detail": if chunk.is_empty() { serde_json::Value::Null } else { serde_json::json!(chunk) },
                        "status": "running",
                        "started_ms": ev.elapsed_ms,
                        "elapsed_ms": ev.elapsed_ms,
                    }));
                }
                if ev.ok == Some(true) {
                    finalize_open_thought(&mut steps, ev.elapsed_ms);
                }
            }
            "progress" => {
                // Live sub-step of a long op ("Rendering type card (3 of 10)"): pin it to the running tool step.
                if let Some(last) = steps
                    .iter_mut()
                    .rev()
                    .find(|s| s["status"] == "running" && s["kind"] == "tool")
                {
                    last["progress"] = if ev.label.is_empty() {
                        serde_json::Value::Null
                    } else {
                        serde_json::json!(ev.label)
                    };
                    last["progress_ms"] = serde_json::json!(ev.elapsed_ms);
                }
            }
            "tool_start" => {
                finalize_open_thought(&mut steps, ev.elapsed_ms);
                steps.push(serde_json::json!({
                    "id": format!("s{i}"),
                    "kind": "tool",
                    "label": ev.label,
                    "detail": ev.detail,
                    "tool_id": ev.tool_id,
                    "status": "running",
                    "elapsed_ms": ev.elapsed_ms,
                }));
            }
            "tool_done" => {
                let target = steps.iter().rposition(|s| {
                    s["status"] == "running"
                        && s["kind"] == "tool"
                        && match &ev.tool_id {
                            Some(id) => s["tool_id"].as_str() == Some(id.as_str()),
                            None => true,
                        }
                });
                let target_tid = target.and_then(|idx| steps[idx]["tool_id"].as_str().map(str::to_string));
                // A batch that stopped part way: ops before the failure succeeded, ops after it never ran.
                let batch: Vec<usize> = match (&target_tid, ev.ok, ev.batch_done) {
                    (Some(tid), Some(false), Some(_)) => (0..steps.len())
                        .filter(|&j| steps[j]["tool_id"].as_str() == Some(tid.as_str()) && steps[j]["status"] == "running")
                        .collect(),
                    _ => Vec::new(),
                };
                if batch.len() > 1 {
                    let done = ev.batch_done.unwrap_or(0).min(batch.len() - 1);
                    for (k, &j) in batch.iter().enumerate() {
                        let s = &mut steps[j];
                        s["status"] = serde_json::json!(match k.cmp(&done) {
                            std::cmp::Ordering::Less => "done",
                            std::cmp::Ordering::Equal => "error",
                            std::cmp::Ordering::Greater => "skipped",
                        });
                        s["elapsed_ms"] = serde_json::json!(ev.elapsed_ms);
                        if k == done && ev.detail.is_some() {
                            s["output"] = serde_json::json!(ev.detail);
                        }
                    }
                } else if let Some(idx) = target {
                    let status_val = if ev.ok == Some(false) { "error" } else { "done" };
                    for (j, s) in steps.iter_mut().enumerate() {
                        let same_batch = target_tid
                            .as_deref()
                            .map(|tid| s["tool_id"].as_str() == Some(tid) && s["status"] == "running")
                            .unwrap_or(false);
                        if j == idx || same_batch {
                            s["status"] = serde_json::json!(status_val);
                            s["elapsed_ms"] = serde_json::json!(ev.elapsed_ms);
                            if j == idx && ev.detail.is_some() {
                                s["output"] = serde_json::json!(ev.detail);
                            }
                        }
                    }
                }
            }
            "text" => {
                finalize_open_thought(&mut steps, ev.elapsed_ms);
                steps.push(serde_json::json!({
                    "id": format!("n{i}"),
                    "kind": "note",
                    "label": ev.label,
                    "status": if ev.ok == Some(false) { "error" } else { "done" },
                    "elapsed_ms": ev.elapsed_ms,
                }));
            }
            "steer" => {
                // A message the user sent mid-run; shown in the activity where the agent picked it up.
                finalize_open_thought(&mut steps, ev.elapsed_ms);
                steps.push(serde_json::json!({
                    "id": format!("u{i}"),
                    "kind": "note",
                    "steer": true,
                    "label": ev.label,
                    "status": "done",
                    "elapsed_ms": ev.elapsed_ms,
                }));
            }
            "done" => finalize_open_thought(&mut steps, ev.elapsed_ms),
            _ => {}
        }
    }
    for s in steps.iter_mut() {
        if s["status"] == "running" {
            if s["kind"] == "thought" {
                let start_ms = s["started_ms"].as_u64().unwrap_or(0);
                let end_ms = s["elapsed_ms"].as_u64().unwrap_or(start_ms);
                let dur_ms = end_ms.saturating_sub(start_ms);
                s["label"] = serde_json::json!(if dur_ms >= 200 {
                    format!("Thought for {:.1}s", dur_ms as f64 / 1000.0)
                } else {
                    "Thought".to_string()
                });
            }
            s["status"] = serde_json::json!("done");
        }
    }
    steps
}

#[derive(Deserialize)]
struct TranscribeChunkReq {
    wav_base64: String,
}

#[derive(Deserialize)]
struct StartNativeRecReq {
    project: String,
    prefs: Option<RecorderPrefs>,
}

#[derive(Deserialize)]
struct InitReq {
    name: String,
    /// What the user is making (talking-video, voiceover, screen, montage, carousel, ...).
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct SwitchReq {
    stage: String,
    provider: String,
}

#[derive(Deserialize)]
struct SetSceneAnimatorReq {
    scene_id: String,
    animator: String,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct ToggleWordCutReq {
    word_id: String,
    cut: bool,
}

#[derive(Deserialize)]
struct AddSceneReq {
    title: String,
    prompt: String,
    kind: SceneKind,
    animator: Option<String>,
    duration_ms: Option<u64>,
}

#[derive(Deserialize)]
struct SubtitlesReq {
    filename: String,
    provider: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct AgentHistoryItem {
    role: String,
    text: String,
    #[serde(default)]
    driver: Option<String>,
    #[serde(default)]
    duration_ms: Option<u64>,
    /// Activity log of an assistant turn (tool calls, results, narration) so it survives reloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steps: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    usage: Option<AgentUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resumed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checkpoint_id: Option<String>,
    /// Per-run measurement (renders, time, tokens) shown under the assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metrics: Option<RunMetrics>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct OpStat {
    count: u32,
    ms: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct RenderStats {
    /// `render_composite` with `draft: false`.
    full: OpStat,
    /// `render_composite` with `draft: true`.
    draft: OpStat,
    /// `preview_frames`.
    preview: OpStat,
    matte_base: OpStat,
    scene: OpStat,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct RunTokens {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_write: Option<u64>,
}

/// One director run, measured: how long it took, what it rendered, what it cost.
#[derive(Clone, Default, Serialize, Deserialize)]
struct RunMetrics {
    started_ms: u64,
    finished_ms: u64,
    duration_ms: u64,
    driver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    ok: bool,
    cancelled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tokens: Option<RunTokens>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_usd: Option<f64>,
    renders: RenderStats,
    /// Sum of `elapsed_ms` over every counted render-log line.
    render_ms_total: u64,
    /// Finished files this run left in renders/, shown in the chat to open with one click.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outputs: Vec<RunOutput>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct RunOutput {
    /// Relative to the project, with forward slashes.
    path: String,
    kind: String,
    size_bytes: u64,
    #[serde(default)]
    draft: bool,
}

/// Videos, images and audio in renders/ written during `[started_ms, finished_ms + 2000]`.
/// Finals come before drafts, then newest first.
fn run_outputs(project_dir: &Path, started_ms: u64, finished_ms: u64) -> Vec<RunOutput> {
    fn walk(dir: &Path, rel: &str, depth: u32, found: &mut Vec<(u64, RunOutput)>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Some(name) = e.file_name().to_str().map(String::from) else { continue };
            if is_working_render(&name) {
                continue;
            }
            let (path, rel) = (e.path(), format!("{rel}/{name}"));
            if path.is_dir() {
                if depth < 3 {
                    walk(&path, &rel, depth + 1, found);
                }
                continue;
            }
            let kind = classify_preview_kind(&path);
            let Ok(meta) = e.metadata() else { continue };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64);
            if let (true, Some(ms)) = (matches!(kind, "video" | "image" | "audio"), modified) {
                let draft = name.to_ascii_lowercase().contains("_draft.");
                found.push((ms, RunOutput { path: rel, kind: kind.into(), size_bytes: meta.len(), draft }));
            }
        }
    }
    let mut found = Vec::new();
    walk(&project_dir.join("renders"), "renders", 0, &mut found);
    found.retain(|(ms, _)| (started_ms..=finished_ms.saturating_add(2000)).contains(ms));
    found.sort_by_key(|(ms, o)| (o.draft, std::cmp::Reverse(*ms)));
    found.into_iter().map(|(_, o)| o).take(24).collect()
}

/// Pure aggregation: `render_log` is the text of `logs/render_log.jsonl`. Lines that are
/// malformed (including a half-written last line) or outside
/// `[started_ms, finished_ms + 2000]` are skipped.
fn compute_run_metrics(
    render_log: &str,
    started_ms: u64,
    finished_ms: u64,
    driver: &str,
    model: Option<&str>,
    usage: Option<&AgentUsage>,
    ok: bool,
    cancelled: bool,
) -> RunMetrics {
    let mut renders = RenderStats::default();
    let mut total = 0u64;
    let upper = finished_ms.saturating_add(2000);
    for line in render_log.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(ts) = v.get("ts_ms").and_then(|x| x.as_u64()) else {
            continue;
        };
        if ts < started_ms || ts > upper {
            continue;
        }
        let elapsed = v.get("elapsed_ms").and_then(|x| x.as_u64()).unwrap_or(0);
        let draft = v.get("draft").and_then(|x| x.as_bool()).unwrap_or(false);
        let stat = match v.get("op").and_then(|x| x.as_str()) {
            Some("render_composite") if draft => &mut renders.draft,
            Some("render_composite") => &mut renders.full,
            Some("preview_frames") => &mut renders.preview,
            Some("matte_base") => &mut renders.matte_base,
            Some("scene") => &mut renders.scene,
            _ => continue,
        };
        stat.count += 1;
        stat.ms = stat.ms.saturating_add(elapsed);
        total = total.saturating_add(elapsed);
    }
    let tokens = usage.and_then(|u| {
        if u.input_tokens.is_none()
            && u.output_tokens.is_none()
            && u.cache_read_tokens.is_none()
            && u.cache_write_tokens.is_none()
        {
            None
        } else {
            Some(RunTokens {
                input: u.input_tokens,
                output: u.output_tokens,
                cache_read: u.cache_read_tokens,
                cache_write: u.cache_write_tokens,
            })
        }
    });
    RunMetrics {
        started_ms,
        finished_ms,
        duration_ms: finished_ms.saturating_sub(started_ms),
        driver: driver.to_string(),
        model: model.map(|m| m.to_string()),
        ok,
        cancelled,
        tokens,
        cost_usd: usage.and_then(|u| u.total_cost_usd),
        renders,
        render_ms_total: total,
        outputs: Vec::new(),
    }
}

/// Reads the render log (missing file is fine), aggregates, and appends to `logs/run_metrics.jsonl`.
fn record_run_metrics(
    project_dir: &Path,
    started_ms: u64,
    finished_ms: u64,
    driver: &str,
    model: Option<&str>,
    usage: Option<&AgentUsage>,
    ok: bool,
    cancelled: bool,
) -> RunMetrics {
    let log = fs::read(project_dir.join("logs").join("render_log.jsonl"))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let mut m = compute_run_metrics(&log, started_ms, finished_ms, driver, model, usage, ok, cancelled);
    m.outputs = run_outputs(project_dir, started_ms, finished_ms);
    if let Ok(line) = serde_json::to_string(&m) {
        let logs = project_dir.join("logs");
        let _ = fs::create_dir_all(&logs);
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(logs.join("run_metrics.jsonl"))
        {
            use std::io::Write;
            let _ = writeln!(f, "{line}");
        }
    }
    m
}

/// Last 50 recorded director runs, for trend inspection.
async fn get_run_metrics_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let path = state.projects_dir.join(&name).join("logs").join("run_metrics.jsonl");
    let text = fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let mut runs: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
        .collect();
    if runs.len() > 50 {
        runs.drain(..runs.len() - 50);
    }
    Json(serde_json::json!({ "runs": runs }))
}

#[derive(Deserialize)]
struct AgentPromptReq {
    driver: String,
    prompt: String,
    #[serde(default)]
    history: Vec<AgentHistoryItem>,
    #[serde(default = "default_agent_perm")]
    permission_mode: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
}

fn default_agent_perm() -> String {
    "full-access".to_string()
}

#[derive(Deserialize)]
struct CaptureUrlReq {
    url: String,
    preset: Option<String>,
    duration_sec: Option<u32>,
}

#[derive(Deserialize)]
struct AddZoomReq {
    source_file: String,
    start_ms: u64,
    end_ms: u64,
    cx: f64,
    cy: f64,
    scale: f64,
    #[serde(default)]
    easing: Option<String>,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
struct FetchAudioReq {
    query: String,
    name: String,
    #[serde(default = "default_audio_kind")]
    kind: String, // "sfx" | "music"
}

fn default_audio_kind() -> String {
    "sfx".to_string()
}

#[derive(Deserialize)]
struct ApplyZoomReq {
    source_file: Option<String>,
}

#[derive(Deserialize)]
struct SaveScriptReq {
    content: String,
}

#[derive(Deserialize)]
struct ProjectTtsReq {
    text: String,
    #[serde(default)]
    voice: Option<String>,
    #[serde(default)]
    speed: Option<f64>,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    write_words: Option<bool>,
    #[serde(default)]
    align_asr: Option<bool>,
}

pub async fn run_server(projects_dir: PathBuf, port: u16) -> Result<()> {
    fs::create_dir_all(&projects_dir)?;
    let cwd = std::env::current_dir()?;
    // Managed runtime (FFmpeg/Node/uv installed by the setup screen) and common CLI folders.
    vh_core::setup::augment_process_path(&cwd);
    let state = Arc::new(AppState {
        projects_dir,
        harness_root: cwd,
        active_recording: Mutex::new(None),
        prompter_asr: Mutex::new(None),
        active_agent_cancel: Mutex::new(HashMap::new()),
        agent_runs: Mutex::new(HashMap::new()),
        setup_job: Arc::new(std::sync::Mutex::new(SetupJob::default())),
    });

    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/doctor", get(doctor))
        .route("/api/setup", get(get_setup_api))
        .route("/api/setup/install", post(start_setup_install_api))
        .route("/api/setup/sign-in", post(open_sign_in_api))
        .route("/api/agents", get(get_agents))
        .route("/api/agents/update", post(update_agent_api))
        .route("/api/usage", get(usage_api))
        .route("/api/usage/limits", post(usage_limits_refresh_api))
        .route("/api/agents/register-mcp", post(register_agent_mcp_api))
        .route("/api/providers", get(providers))
        .route("/api/skills/catalog", get(get_skills_catalog_api))
        .route(
            "/api/brand-memory",
            get(get_brand_memory_api).post(save_brand_memory_api),
        )
        .route("/api/integrations", get(get_integrations_api).post(save_integration_api))
        .route(
            "/api/workspace/settings",
            get(get_workspace_settings_api).post(save_workspace_settings_api),
        )
        .route("/api/integrations/{name}", delete(delete_integration_api))
        .route("/api/audio-library", get(get_audio_library_api))
        .route("/api/audio-library/fetch", post(fetch_audio_library_api))
        .route("/api/prompter/transcribe-chunk", post(prompter_transcribe_chunk_api))
        .route("/api/recorder/devices", get(recorder_devices_api))
        .route("/api/recorder/prefs", post(recorder_save_prefs_api))
        .route("/api/recorder/status", get(recorder_status_api))
        .route("/api/recorder/start", post(recorder_start_api))
        .route("/api/recorder/stop", post(recorder_stop_api))
        .route("/api/projects", get(get_projects).post(create_project))
        .route("/api/projects/{name}", get(get_project).delete(delete_project))
        .route("/api/projects/{name}/agent/history", get(get_agent_history).delete(clear_agent_history))
        .route("/api/projects/{name}/checkpoints/{id}/restore", post(restore_checkpoint_api))
        .route("/api/projects/{name}/agent/prompt", post(agent_prompt))
        .route("/api/projects/{name}/agent/stream", post(agent_prompt_stream))
        .route("/api/projects/{name}/agent/cancel", post(agent_cancel_api))
        .route("/api/projects/{name}/agent/steer", post(agent_steer_api))
        .route("/api/projects/{name}/agent/run", get(get_agent_run_api))
        .route("/api/projects/{name}/run-metrics", get(get_run_metrics_api))
        .route("/api/projects/{name}/save-style", post(save_style_api))
        .route(
            "/api/projects/{name}/asset-review",
            get(get_asset_review_api).post(override_asset_review_api),
        )
        .route("/api/agent/runs", get(list_agent_runs_api))
        .route("/api/projects/{name}/files", get(list_project_files))
        .route("/api/projects/{name}/mtime", get(get_project_mtime_api))
        .route("/api/projects/{name}/files/{filename}", delete(delete_project_file))
        .route("/api/projects/{name}/open-folder", post(open_project_folder_api))
        .route("/api/projects/{name}/open-path", post(open_project_path_api))
        .route("/api/projects/{name}/file-preview", get(file_preview_api))
        .route("/api/projects/{name}/file-raw", get(serve_allowed_file_raw))
        .route("/api/projects/{name}/upload", post(upload_media))
        .route("/api/projects/{name}/media-role", post(set_media_role_api))
        .route("/api/projects/{name}/capture-url", post(capture_url_api))
        .route("/api/projects/{name}/zoom", get(get_zoom_plan).post(add_zoom_api))
        .route("/api/projects/{name}/zoom/{idx}", delete(delete_zoom_api))
        .route("/api/projects/{name}/zooms-replace", post(replace_zooms_api))
        .route("/api/projects/{name}/word-cuts-restore", post(restore_word_cuts_api))
        .route("/api/projects/{name}/apply-zooms", post(apply_zooms_api))
        .route("/api/projects/{name}/script", get(get_script_api).post(save_script_api))
        .route("/api/projects/{name}/tts", post(project_tts_api))
        .route("/api/projects/{name}/subtitles", post(run_subtitles))
        .route("/api/projects/{name}/cut-fillers", post(cut_all_fillers))
        .route("/api/projects/{name}/switch", post(switch_provider))
        .route("/api/projects/{name}/scenes", post(add_scene))
        .route("/api/projects/{name}/scene-animator", post(set_scene_animator))
        .route("/api/projects/{name}/route-scenes", post(route_scenes))
        .route("/api/projects/{name}/render-scenes", post(render_scenes_api))
        .route("/api/projects/{name}/render-scene-video", post(render_scene_video_api))
        .route("/api/projects/{name}/word-cut", post(toggle_word_cut))
        .route("/api/projects/{name}/qa", get(get_qa))
        .route("/api/projects/{name}/edit-plan", get(get_edit_plan_api).post(save_edit_plan_api))
        .route("/api/projects/{name}/versions", get(list_edit_versions_api))
        .route("/api/projects/{name}/versions/{ver}/restore", post(restore_edit_version_api))
        .route("/api/projects/{name}/ripple", post(ripple_cut_api))
        .route("/api/projects/{name}/waveform", get(get_waveform_api))
        .route("/api/projects/{name}/remix-audio", post(remix_audio_api))
        .route("/api/projects/{name}/render-master", post(render_master_api))
        .route("/api/projects/{name}/auto-produce", post(auto_produce_api))
        .route("/api/projects/{name}/export-otio", post(export_otio_api))
        .route("/api/projects/{name}/transcode", post(transcode_export_api))
        .route("/media/{name}/{*rel}", get(serve_media))
        .route("/assets/{*path}", get(serve_asset))
        .layer(DefaultBodyLimit::max(512 * 1024 * 1024))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any)
                .expose_headers(Any),
        )
        .with_state(state);

    let addr = format!("127.0.0.1:{port}");
    println!("Zeiko Studio API listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "service": "video-harness" }))
}

async fn doctor() -> Json<serde_json::Value> {
    Json(serde_json::to_value(inspect_environment()).unwrap_or_default())
}

async fn get_setup_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let root = state.harness_root.clone();
    let components = tokio::task::spawn_blocking(move || vh_core::setup::status(&root))
        .await
        .unwrap_or_default();
    let job = state.setup_job.lock().map(|j| j.clone()).unwrap_or_default();
    Json(serde_json::json!({
        "components": components,
        "job": job,
        "os": std::env::consts::OS,
        "workspace": state.harness_root.to_string_lossy().trim_start_matches(r"\\?\"),
    }))
}

#[derive(Deserialize, Default)]
struct SetupInstallReq {
    #[serde(default)]
    components: Vec<String>,
}

async fn start_setup_install_api(
    State(state): State<Arc<AppState>>,
    body: Option<Json<SetupInstallReq>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let ids = body.map(|Json(b)| b.components).unwrap_or_default();
    if let Some(bad) = ids.iter().find(|i| !vh_core::setup::COMPONENT_IDS.contains(&i.as_str())) {
        return Err((StatusCode::BAD_REQUEST, format!("Unknown component: {bad}")));
    }
    let root = state.harness_root.clone();
    start_setup_job(&state, move |log| vh_core::setup::install(&root, &ids, log))
}

/// Update one installed AI CLI. Waits for the director, whose run uses that same program.
#[derive(Deserialize)]
struct UsageQuery {
    /// How far back to return runs (default 90 days).
    days: Option<u64>,
}

/// Usage page: every director run (cost, tokens, time) and the plan limits last seen.
async fn usage_api(
    State(state): State<Arc<AppState>>,
    Query(q): Query<UsageQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let days = q.days.unwrap_or(90).clamp(1, 3650);
    let since = epoch_ms().saturating_sub(days * 86_400_000);
    let root = state.harness_root.clone();
    let projects = state.projects_dir.clone();
    let runs = tokio::task::spawn_blocking(move || vh_core::usage::load_runs(&root, &projects, since))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({
        "runs": runs,
        "limits": vh_core::usage::cached_limits(&state.harness_root),
        "now_ms": epoch_ms(),
    })))
}

/// Ask the Claude CLI for the plan's current limits (free, ~2 s) and save them.
async fn usage_limits_refresh_api(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let limits = vh_core::usage::probe_claude_limits().await;
    // A failed check keeps the last good numbers visible, with the error alongside.
    let mut saved = vh_core::usage::cached_limits(&state.harness_root).remove("claude");
    match (&limits.error, saved.as_mut()) {
        (Some(err), Some(prev)) if !prev.windows.is_empty() => prev.error = Some(err.clone()),
        _ => saved = Some(limits.clone()),
    }
    if let Some(s) = &saved {
        vh_core::usage::save_limits(&state.harness_root, "claude", s);
    }
    Ok(Json(serde_json::json!({ "limits": vh_core::usage::cached_limits(&state.harness_root) })))
}

async fn update_agent_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SignInReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if !vh_core::setup::AGENT_IDS.contains(&req.agent.as_str()) {
        return Err((StatusCode::BAD_REQUEST, format!("Unknown agent: {}", req.agent)));
    }
    if state.agent_runs.lock().await.values().any(|r| r.finished_ms.is_none()) {
        return Err((StatusCode::CONFLICT, "The director is working. Update when it's finished.".into()));
    }
    start_setup_job(&state, move |log| vh_core::setup::update_agent(&req.agent, log))
}

/// Run one install or update in the background; `/api/setup` reports its progress.
fn start_setup_job(
    state: &AppState,
    work: impl FnOnce(&mut dyn FnMut(String)) -> Result<(), String> + Send + 'static,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    {
        let mut job = state.setup_job.lock().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "lock".to_string()))?;
        if job.running {
            return Err((StatusCode::CONFLICT, "Setup is already running".into()));
        }
        *job = SetupJob { running: true, ..Default::default() };
    }
    let job = state.setup_job.clone();
    tokio::task::spawn_blocking(move || {
        let log_job = job.clone();
        let mut log = move |line: String| {
            if let Ok(mut j) = log_job.lock() {
                j.log.push(line);
                if j.log.len() > 2000 {
                    let drop_n = j.log.len() - 2000;
                    j.log.drain(..drop_n);
                }
            }
        };
        let result = work(&mut log);
        if let Ok(mut j) = job.lock() {
            j.running = false;
            j.finished = true;
            j.ok = result.is_ok();
            j.error = result.err();
        }
    });
    Ok(Json(serde_json::json!({ "started": true })))
}

#[derive(Deserialize)]
struct SignInReq {
    agent: String,
}

async fn open_sign_in_api(Json(req): Json<SignInReq>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    // Only CLIs Zeiko knows about can be opened, never an arbitrary command.
    let agent = detect_cli_agents()
        .into_iter()
        .find(|a| a.id == req.agent)
        .ok_or((StatusCode::BAD_REQUEST, format!("Unknown agent: {}", req.agent)))?;
    vh_core::setup::open_sign_in_terminal(&agent.binary).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(serde_json::json!({ "opened": true })))
}

#[derive(Deserialize)]
struct AgentsQuery {
    /// Ask the CLIs and release channels again instead of using what was remembered.
    #[serde(default)]
    refresh: bool,
}

async fn get_agents(Query(q): Query<AgentsQuery>) -> Json<serde_json::Value> {
    if q.refresh {
        vh_core::agent_catalog::forget_cached();
    }
    let list = tokio::task::spawn_blocking(detect_cli_agents)
        .await
        .unwrap_or_default();
    Json(serde_json::to_value(list).unwrap_or_default())
}

async fn register_agent_mcp_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SignInReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let root = state.harness_root.clone();
    let agent = req.agent.clone();
    let msg = tokio::task::spawn_blocking(move || register_zeiko_mcp(&agent, &root))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "message": msg })))
}

fn load_chat_history(project_dir: &Path) -> Vec<AgentHistoryItem> {
    let p = project_dir.join(".vh-cache").join("ai_chat_history.json");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<AgentHistoryItem>>(&s).ok())
        .unwrap_or_default()
}

fn save_chat_history(project_dir: &Path, items: &[AgentHistoryItem]) {
    let p = project_dir.join(".vh-cache").join("ai_chat_history.json");
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let trimmed: Vec<AgentHistoryItem> = items.iter().rev().take(40).rev().cloned().collect();
    if let Ok(raw) = serde_json::to_string_pretty(&trimmed) {
        let _ = fs::write(p, raw);
    }
}

async fn get_agent_history(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let dir = state.projects_dir.join(&name);
    let mut messages = load_chat_history(&dir);
    for m in messages.iter_mut().filter_map(|m| m.metrics.as_mut()) {
        // Runs from before outputs were recorded: work them out from the file times.
        if m.outputs.is_empty() {
            m.outputs = run_outputs(&dir, m.started_ms, m.finished_ms);
        }
        m.outputs.retain(|o| dir.join(&o.path).is_file());
    }
    Json(serde_json::json!({ "messages": messages }))
}

async fn clear_agent_history(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let dir = state.projects_dir.join(&name);
    let _ = fs::remove_file(dir.join(".vh-cache").join("ai_chat_history.json"));
    clear_driver_sessions(&dir);
    Json(serde_json::json!({ "ok": true }))
}

#[derive(Serialize, Deserialize)]
struct TurnCheckpoint {
    id: String,
    created_ms: u64,
    edit_plan: Option<String>,
    zoom_keyframes: Option<String>,
    words: Option<String>,
}

fn save_turn_checkpoint(dir: &Path) -> Option<String> {
    let cp_dir = dir.join(".vh-cache").join("checkpoints");
    fs::create_dir_all(&cp_dir).ok()?;
    let id = format!("cp_{}_{}", epoch_ms(), &Uuid::new_v4().to_string()[..8]);
    let cp = TurnCheckpoint {
        id: id.clone(),
        created_ms: epoch_ms(),
        edit_plan: fs::read_to_string(dir.join("edit_plan.json")).ok(),
        zoom_keyframes: fs::read_to_string(dir.join("zoom_keyframes.json")).ok(),
        words: fs::read_to_string(dir.join("words.json")).ok(),
    };
    let body = serde_json::to_string(&cp).ok()?;
    fs::write(cp_dir.join(format!("{id}.json")), body).ok()?;
    Some(id)
}

async fn restore_checkpoint_api(
    State(state): State<Arc<AppState>>,
    AxumPath((name, id)): AxumPath<(String, String)>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err((StatusCode::BAD_REQUEST, "Invalid project name".into()));
    }
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err((StatusCode::BAD_REQUEST, "Invalid checkpoint id".into()));
    }
    let dir = state.projects_dir.join(&name);
    let cp_path = dir
        .join(".vh-cache")
        .join("checkpoints")
        .join(format!("{id}.json"));
    let raw = fs::read_to_string(&cp_path)
        .map_err(|_| (StatusCode::NOT_FOUND, format!("Checkpoint '{id}' not found")))?;
    let cp: TurnCheckpoint = serde_json::from_str(&raw)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Corrupt checkpoint: {e}")))?;

    let restore_file = |fname: &str, contents: Option<&str>| -> Result<(), (StatusCode, String)> {
        let p = dir.join(fname);
        if let Some(txt) = contents {
            fs::write(&p, txt).map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Failed to restore {fname}: {e}"),
                )
            })?;
        } else if p.exists() {
            let _ = fs::remove_file(&p);
        }
        Ok(())
    };

    restore_file("edit_plan.json", cp.edit_plan.as_deref())?;
    restore_file("zoom_keyframes.json", cp.zoom_keyframes.as_deref())?;
    restore_file("words.json", cp.words.as_deref())?;
    sync_project_subtitles(&dir);

    Ok(Json(serde_json::json!({
        "ok": true,
        "checkpoint_id": cp.id,
        "restored_ms": cp.created_ms,
    })))
}

struct NdjsonEventStream(tokio::sync::mpsc::Receiver<AgentStreamEvent>);

impl futures_core::Stream for NdjsonEventStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.0.poll_recv(cx) {
            Poll::Ready(Some(ev)) => {
                let mut line = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
                line.push('\n');
                Poll::Ready(Some(Ok(Bytes::from(line))))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

fn build_prompt_with_history(
    dir: &Path,
    req: &AgentPromptReq,
) -> (Vec<AgentHistoryItem>, String) {
    // Merge persisted history (works seamlessly across model switches: Claude <-> Antigravity <-> Codex!)
    let persisted = load_chat_history(dir);
    let effective_history = if !req.history.is_empty() {
        &req.history
    } else {
        &persisted
    };

    let prompt_with_history = if effective_history.is_empty() {
        req.prompt.clone()
    } else {
        let mut ctx = String::from(
            "SHARED CONVERSATION HISTORY (may span multiple AI models—continue seamlessly from this context):\n",
        );
        for m in effective_history.iter().rev().take(12).rev() {
            let speaker = if m.role == "user" {
                "USER".to_string()
            } else {
                format!("ASSISTANT ({})", m.driver.as_deref().unwrap_or("ai"))
            };
            let snippet: String = m.text.chars().take(1600).collect();
            ctx.push_str(&format!("[{speaker}]: {snippet}\n\n"));
        }
        ctx.push_str("LATEST USER MESSAGE:\n");
        ctx.push_str(&req.prompt);
        ctx
    };
    (persisted, prompt_with_history)
}

fn sync_project_subtitles(dir: &Path) {
    // Sync .srt & .ass automatically if the agent updated words.json or brand.json
    if let Ok(snap) = load_project(dir) {
        if let Some(t) = &snap.transcript {
            let max_w = snap.config.providers.asr.options.max_words_per_caption;
            let _ = fs::write(dir.join("subtitles.srt"), t.to_srt(max_w));
            let _ = fs::write(
                dir.join("subtitles.ass"),
                t.to_ass(&snap.brand, 1920, 1080, max_w),
            );
        }
    }
}

async fn agent_prompt(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<AgentPromptReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let abs_dir = fs::canonicalize(&dir).unwrap_or(dir.clone());
    let (mut persisted, prompt_with_history) = build_prompt_with_history(&dir, &req);

    let result = run_cli_agent_turn(
        &req.driver,
        &abs_dir,
        &state.harness_root,
        &prompt_with_history,
        &req.permission_mode,
    )
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Persist turn to project chat history so model switches & restarts preserve conversation!
    persisted.push(AgentHistoryItem {
        role: "user".into(),
        text: req.prompt.clone(),
        driver: None,
        duration_ms: None,
        steps: None,
        usage: None,
        resumed: None,
        checkpoint_id: None,
        metrics: None,
    });
    persisted.push(AgentHistoryItem {
        role: "assistant".into(),
        text: result.output.clone(),
        driver: Some(result.driver.clone()),
        duration_ms: Some(result.duration_ms),
        steps: None,
        usage: result.usage.clone(),
        resumed: Some(result.resumed),
        checkpoint_id: None,
        metrics: None,
    });
    save_chat_history(&dir, &persisted);

    sync_project_subtitles(&dir);

    Ok(Json(serde_json::to_value(result).unwrap_or_default()))
}

async fn agent_prompt_stream(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<AgentPromptReq>,
) -> Result<Response, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let abs_dir = fs::canonicalize(&dir).unwrap_or(dir.clone());
    let (mut persisted, prompt_with_history) = build_prompt_with_history(&dir, &req);

    let (tx, rx) = tokio::sync::mpsc::channel::<AgentStreamEvent>(64);
    let (agent_tx, mut agent_rx) = tokio::sync::mpsc::channel::<AgentStreamEvent>(256);
    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();

    state.agent_runs.lock().await.insert(
        name.clone(),
        AgentRun {
            driver: req.driver.clone(),
            prompt: req.prompt.clone(),
            started_ms: epoch_ms(),
            finished_ms: None,
            events: Vec::new(),
            dropped: 0,
            ok: None,
        },
    );
    // Record every event for reconnecting viewers, then forward it to this request's stream
    // (which may already be gone if the user switched projects; the run continues regardless).
    let forward_state = Arc::clone(&state);
    let forward_name = name.clone();
    let forwarder = tokio::spawn(async move {
        while let Some(ev) = agent_rx.recv().await {
            {
                let mut runs = forward_state.agent_runs.lock().await;
                if let Some(run) = runs.get_mut(&forward_name) {
                    if run.events.len() >= MAX_RUN_EVENTS {
                        run.events.remove(0);
                        run.dropped += 1;
                    }
                    run.events.push(ev.clone());
                }
            }
            let _ = tx.send(ev).await;
        }
    });

    {
        let mut map = state.active_agent_cancel.lock().await;
        if let Some(prev) = map.insert(name.clone(), cancel_tx) {
            let _ = prev.send(());
        }
    }

    let checkpoint_id = save_turn_checkpoint(&dir);
    let state_bg = Arc::clone(&state);
    let project_name = name.clone();
    let dir_bg = dir.clone();
    let abs_dir_bg = abs_dir.clone();
    let driver = req.driver.clone();
    let user_prompt_raw = req.prompt.clone();
    let perm_mode = req.permission_mode.clone();
    let run_model = req.model.clone();
    let run_started_ms = epoch_ms();
    let run_options = AgentRunOptions {
        model: req.model.clone(),
        effort: req.effort.clone(),
    };

    // Relay `.vh-progress.json` (written by long Zeiko ops) as `progress` events so a
    // multi-minute step shows what it is doing instead of an unexplained spinner.
    vh_core::progress::clear(&dir);
    let (progress_stop_tx, mut progress_stop_rx) = tokio::sync::oneshot::channel::<()>();
    {
        let progress_tx = agent_tx.clone();
        let progress_dir = dir.clone();
        let run_started = std::time::Instant::now();
        tokio::spawn(async move {
            let mut last_seen: Option<u64> = None;
            let mut ticker = tokio::time::interval(std::time::Duration::from_millis(1000));
            loop {
                tokio::select! {
                    _ = &mut progress_stop_rx => break,
                    _ = ticker.tick() => {}
                }
                let current = vh_core::progress::read(&progress_dir);
                let stamp = current.as_ref().map(|p| p.updated_ms);
                if stamp == last_seen {
                    continue;
                }
                // Cleared after we showed something: an empty label tells the UI to drop the line.
                let label = current.as_ref().map(vh_core::progress::describe).unwrap_or_default();
                last_seen = stamp;
                let ev = AgentStreamEvent {
                    kind: "progress".into(),
                    label,
                    detail: current.as_ref().map(|p| p.op.clone()),
                    tool_name: None,
                    tool_id: None,
                    elapsed_ms: run_started.elapsed().as_millis() as u64,
                    output: None,
                    ok: None,
                    usage: None,
                    resumed: None,
                    batch_done: None,
                };
                if progress_tx.send(ev).await.is_err() {
                    break;
                }
            }
        });
    }

    tokio::spawn(async move {
        let res = stream_cli_agent_turn_resumable(
            &driver,
            &abs_dir_bg,
            &state_bg.harness_root,
            &user_prompt_raw,
            &prompt_with_history,
            &perm_mode,
            run_options,
            agent_tx.clone(),
            cancel_rx,
        )
        .await;
        let _ = progress_stop_tx.send(());
        vh_core::progress::clear(&dir_bg);

        state_bg.active_agent_cancel.lock().await.remove(&project_name);
        sync_project_subtitles(&dir_bg);

        let recorded_steps = {
            let runs = state_bg.agent_runs.lock().await;
            runs.get(&project_name).map(|r| steps_from_events(&r.events))
        };
        let (m_ok, m_cancelled, m_usage) = match &res {
            Ok(t) => (t.ok, !t.ok && t.stderr == "Cancelled by user", t.usage.clone()),
            Err(_) => (false, false, None),
        };
        let run_metrics = record_run_metrics(
            &dir_bg,
            run_started_ms,
            epoch_ms(),
            &driver,
            run_model.as_deref(),
            m_usage.as_ref(),
            m_ok,
            m_cancelled,
        );
        // The Usage page's ledger (recorded before the chat history, which it backfills from once).
        vh_core::usage::record_run(
            &state_bg.harness_root,
            &state_bg.projects_dir,
            &vh_core::usage::RunUsage::from_usage(
                run_started_ms,
                &project_name,
                &driver,
                run_model.clone(),
                epoch_ms().saturating_sub(run_started_ms),
                m_ok,
                m_usage.as_ref(),
            ),
        );
        let _ = agent_tx
            .send(AgentStreamEvent {
                kind: "metrics".into(),
                label: "Run metrics".into(),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms: run_metrics.duration_ms,
                output: serde_json::to_string(&run_metrics).ok(),
                ok: Some(m_ok),
                usage: None,
                resumed: None,
                batch_done: None,
            })
            .await;
        match res {
            Ok(turn) => {
                let was_cancelled = !turn.ok && turn.stderr == "Cancelled by user";
                if !was_cancelled {
                    let trimmed_out = turn.output.trim();
                    let persisted_text = if !trimmed_out.is_empty() {
                        trimmed_out.to_string()
                    } else if !turn.ok && !turn.stderr.trim().is_empty() {
                        format!("Error: {}", turn.stderr.trim())
                    } else if turn.ok {
                        "Done.".to_string()
                    } else {
                        "Finished with error.".to_string()
                    };
                    persisted.push(AgentHistoryItem {
                        role: "user".into(),
                        text: user_prompt_raw,
                        driver: None,
                        duration_ms: None,
                        steps: None,
                        usage: None,
                        resumed: None,
                        checkpoint_id: None,
                        metrics: None,
                    });
                    persisted.push(AgentHistoryItem {
                        role: "assistant".into(),
                        text: persisted_text,
                        driver: Some(turn.driver),
                        duration_ms: Some(turn.duration_ms),
                        steps: recorded_steps.filter(|s| !s.is_empty()),
                        usage: turn.usage,
                        resumed: Some(turn.resumed),
                        checkpoint_id,
                        metrics: Some(run_metrics),
                    });
                    save_chat_history(&dir_bg, &persisted);
                }
            }
            Err(e) => {
                let _ = agent_tx
                    .send(AgentStreamEvent {
                        kind: "error".into(),
                        label: e.to_string(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms: 0,
                        output: None,
                        ok: Some(false),
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    })
                    .await;
            }
        }
        drop(agent_tx);
        let _ = forwarder.await;
        if let Some(run) = state_bg.agent_runs.lock().await.get_mut(&project_name) {
            run.finished_ms = Some(epoch_ms());
            if run.ok.is_none() {
                run.ok = Some(
                    run.events
                        .iter()
                        .rev()
                        .find(|e| e.kind == "done" || e.kind == "error")
                        .map(|e| e.kind == "done" && e.ok != Some(false))
                        .unwrap_or(false),
                );
            }
        }
    });

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-ndjson"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );

    Ok((headers, Body::from_stream(NdjsonEventStream(rx))).into_response())
}

/// The director's verdict on each uploaded file (`ads/asset_review.json`), written by the ad-maker skill.
async fn get_asset_review_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let path = state.projects_dir.join(&name).join("ads").join("asset_review.json");
    Json(
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .unwrap_or_else(|| serde_json::json!({ "assets": [] })),
    )
}

#[derive(Deserialize)]
struct AssetOverrideReq {
    file: String,
    /// "use" | "trim" | "remake" | "skip", or empty to go back to the director's verdict.
    #[serde(default)]
    verdict: String,
}

/// Record the user's own verdict for one file; the director must respect `user_verdict` over its own.
async fn override_asset_review_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<AssetOverrideReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let verdict = req.verdict.trim().to_lowercase();
    if !verdict.is_empty() && !["use", "trim", "remake", "skip"].contains(&verdict.as_str()) {
        return Err((StatusCode::BAD_REQUEST, format!("Unknown verdict '{verdict}'")));
    }
    let path = state.projects_dir.join(&name).join("ads").join("asset_review.json");
    let mut doc = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .unwrap_or_else(|| serde_json::json!({ "assets": [] }));
    let base = |f: &str| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string();
    let target = base(&req.file);
    let assets = doc["assets"].as_array_mut().ok_or((StatusCode::BAD_REQUEST, "Malformed asset review".into()))?;
    let pos = assets.iter().position(|a| a["file"].as_str().map(|f| base(f) == target).unwrap_or(false));
    let idx = match pos {
        Some(i) => i,
        None => {
            assets.push(serde_json::json!({ "file": format!("raw/{target}"), "verdict": "use", "reason": "Added by the user" }));
            assets.len() - 1
        }
    };
    if verdict.is_empty() {
        if let Some(obj) = assets[idx].as_object_mut() {
            obj.remove("user_verdict");
        }
    } else {
        assets[idx]["user_verdict"] = serde_json::json!(verdict);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    fs::write(&path, serde_json::to_string_pretty(&doc).unwrap_or_default())
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(doc))
}

#[derive(Deserialize)]
struct SaveStyleReq {
    name: String,
    #[serde(default)]
    description: String,
}

/// Snapshot a project's look into `skills/<slug>/` and add it to the style gallery.
async fn save_style_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<SaveStyleReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    vh_core::style_pack::save_project_as_style(&dir, &state.harness_root, &req.name, &req.description)
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))
}

#[derive(Deserialize)]
struct RunEventsQuery {
    #[serde(default)]
    from: usize,
}

/// All projects with a director run that is in progress or finished in the last 10 minutes.
async fn list_agent_runs_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let mut runs = state.agent_runs.lock().await;
    let cutoff = epoch_ms().saturating_sub(10 * 60 * 1000);
    runs.retain(|_, r| r.finished_ms.map(|f| f >= cutoff).unwrap_or(true));
    let list: Vec<serde_json::Value> = runs
        .iter()
        .map(|(project, r)| {
            serde_json::json!({
                "project": project,
                "running": r.finished_ms.is_none(),
                "started_ms": r.started_ms,
                "finished_ms": r.finished_ms,
                "ok": r.ok,
            })
        })
        .collect();
    Json(serde_json::json!({ "runs": list }))
}

/// Events of a project's current or last run, from index `from`, for reconnecting to a background run.
async fn get_agent_run_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<RunEventsQuery>,
) -> Json<serde_json::Value> {
    let runs = state.agent_runs.lock().await;
    match runs.get(&name) {
        Some(r) => {
            let rel = q.from.saturating_sub(r.dropped).min(r.events.len());
            Json(serde_json::json!({
                "exists": true,
                "running": r.finished_ms.is_none(),
                "ok": r.ok,
                "driver": r.driver,
                "prompt": r.prompt,
                "started_ms": r.started_ms,
                "events": &r.events[rel..],
                "next": r.dropped + r.events.len(),
            }))
        }
        None => Json(serde_json::json!({ "exists": false, "running": false, "events": [], "next": 0 })),
    }
}

async fn agent_cancel_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let cancelled = {
        let mut map = state.active_agent_cancel.lock().await;
        if let Some(cancel_tx) = map.remove(&name) {
            cancel_tx.send(()).is_ok()
        } else {
            false
        }
    };
    Json(serde_json::json!({ "ok": true, "cancelled": cancelled }))
}

#[derive(Deserialize)]
struct SteerReq {
    text: String,
}

/// Send a message into the running director turn; it reads it at its next step without stopping.
/// `delivered: false` (nothing running, agent can't take mid-run messages, or the turn just ended)
/// means the Studio should queue it as the next message instead.
async fn agent_steer_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<SteerReq>,
) -> Json<serde_json::Value> {
    let text = req.text.trim();
    let delivered = !text.is_empty() && vh_core::agent::steer_agent(&state.projects_dir.join(&name), text).await;
    Json(serde_json::json!({ "delivered": delivered }))
}

async fn providers() -> Json<serde_json::Value> {
    Json(serde_json::to_value(provider_catalog()).unwrap_or_default())
}

/// Real-time 100% local Parakeet speech-to-text endpoint for the Floating Eye-Line Teleprompter.
/// Keeps `workers/py/prompter_asr.py` warm in memory so 1.4s mic chunks transcribe in ~80-150ms offline.
async fn prompter_transcribe_chunk_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TranscribeChunkReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let mut guard = state.prompter_asr.lock().await;

    if guard.is_none() {
        let py_bin = vh_core::workspace::resolve_python_bin(&state.harness_root);
        let script = state.harness_root.join("workers").join("py").join("prompter_asr.py");
        let mut cmd = Command::new(&py_bin);
        cmd.arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Spawn prompter_asr failed: {e}")))?;
        let stdin = child.stdin.take().ok_or((StatusCode::INTERNAL_SERVER_ERROR, "No stdin".into()))?;
        let stdout = child.stdout.take().ok_or((StatusCode::INTERNAL_SERVER_ERROR, "No stdout".into()))?;
        let mut reader = BufReader::new(stdout);
        let mut ready_line = String::new();
        reader
            .read_line(&mut ready_line)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Parakeet init failed: {e}")))?;
        let ready_json: serde_json::Value =
            serde_json::from_str(&ready_line).unwrap_or_else(|_| serde_json::json!({"ok": false}));
        if !ready_json.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                ready_json
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Parakeet failed to load")
                    .to_string(),
            ));
        }
        *guard = Some(PrompterAsrProc {
            _child: child,
            stdin,
            stdout: reader,
        });
    }

    let proc = guard.as_mut().unwrap();
    let payload = serde_json::json!({ "wav_base64": req.wav_base64 }).to_string() + "\n";
    if proc.stdin.write_all(payload.as_bytes()).await.is_err() {
        *guard = None;
        return Err((StatusCode::INTERNAL_SERVER_ERROR, "Parakeet worker pipe closed".into()));
    }
    let _ = proc.stdin.flush().await;

    let mut resp_line = String::new();
    proc.stdout
        .read_line(&mut resp_line)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let val: serde_json::Value =
        serde_json::from_str(resp_line.trim()).unwrap_or_else(|_| serde_json::json!({"ok": false, "text": ""}));
    Ok(Json(val))
}

async fn recorder_devices_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let devices = list_native_devices().await;
    let prefs_path = state.harness_root.join("cutroom_devices.json");
    let mut prefs = RecorderPrefs::load(&prefs_path);
    // Auto-pick first detected camera & mic on very first run so it works out of the box!
    if prefs.camera.is_empty() {
        if let Some(first_cam) = devices.cameras.first() {
            prefs.camera = first_cam.clone();
        }
    }
    if prefs.microphone.is_empty() {
        if let Some(first_mic) = devices.microphones.first() {
            prefs.microphone = first_mic.clone();
        }
    }
    Json(serde_json::json!({ "devices": devices, "prefs": prefs }))
}

async fn recorder_save_prefs_api(
    State(state): State<Arc<AppState>>,
    Json(prefs): Json<RecorderPrefs>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let prefs_path = state.harness_root.join("cutroom_devices.json");
    prefs
        .save(&prefs_path)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "prefs": prefs })))
}

async fn recorder_status_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let guard = state.active_recording.lock().await;
    let status = match &*guard {
        Some(active) => RecorderStatus {
            recording: true,
            project: Some(active.project.clone()),
            filename: Some(active.filename.clone()),
            mode: Some(active.mode.clone()),
            elapsed_sec: active.started_at.elapsed().as_secs(),
        },
        None => RecorderStatus {
            recording: false,
            project: None,
            filename: None,
            mode: None,
            elapsed_sec: 0,
        },
    };
    Json(serde_json::to_value(status).unwrap_or_default())
}

async fn recorder_start_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<StartNativeRecReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let mut guard = state.active_recording.lock().await;
    if guard.is_some() {
        return Err((StatusCode::CONFLICT, "Already recording".into()));
    }
    let dir = state.projects_dir.join(&req.project);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{}' not found", req.project)));
    }
    let prefs_path = state.harness_root.join("cutroom_devices.json");
    let prefs = match req.prefs {
        Some(p) => {
            let _ = p.save(&prefs_path);
            p
        }
        None => RecorderPrefs::load(&prefs_path),
    };
    let active = start_native_recording(&req.project, &dir, &prefs)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let fname = active.filename.clone();
    let mode = active.mode.clone();
    *guard = Some(active);
    Ok(Json(serde_json::json!({
        "ok": true,
        "recording": true,
        "filename": fname,
        "mode": mode
    })))
}

async fn recorder_stop_api(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let active = {
        let mut guard = state.active_recording.lock().await;
        guard.take()
    };
    let Some(active) = active else {
        return Err((StatusCode::BAD_REQUEST, "No active recording".into()));
    };
    let project = active.project.clone();
    let (filename, path) = stop_native_recording(active)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "filename": filename,
        "path": path.to_string_lossy(),
        "url": format!("/media/{project}/raw/{filename}")
    })))
}

async fn get_projects(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let dirs = list_projects(&state.projects_dir);
    let projects: Vec<String> = dirs
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let details: Vec<serde_json::Value> = dirs.iter().map(|d| project_summary(d)).collect();
    Json(serde_json::json!({ "projects": projects, "details": details }))
}

fn modified_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Lightweight card data for the project sidebar / home grid.
fn project_summary(dir: &Path) -> serde_json::Value {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = fs::read_to_string(dir.join("cutroom_project.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(str::to_string));
    let files_in = |sub: &str, exts: &[&str]| -> Vec<(String, u64)> {
        fs::read_dir(dir.join(sub))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.path().is_file())
                    .filter_map(|e| {
                        let fname = e.file_name().to_string_lossy().into_owned();
                        let lower = fname.to_lowercase();
                        exts.iter()
                            .any(|x| lower.ends_with(x))
                            .then(|| (fname, modified_ms(&e.path())))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let clips = files_in("raw", &[".mp4", ".mov", ".webm", ".mkv", ".wav", ".mp3", ".m4a"]);
    let mut renders = files_in("renders", &[".mp4"]);
    renders.retain(|r| !is_working_render(&r.0));
    let mut sheets = files_in("qa", &[".png", ".jpg"]);
    sheets.sort_by(|a, b| b.1.cmp(&a.1));
    let updated = [
        modified_ms(dir),
        modified_ms(&dir.join("edit_plan.json")),
        clips.iter().map(|c| c.1).max().unwrap_or(0),
        renders.iter().map(|r| r.1).max().unwrap_or(0),
    ]
    .into_iter()
    .max()
    .unwrap_or(0);
    serde_json::json!({
        "name": name,
        "kind": kind,
        "updated_ms": updated,
        "clip_count": clips.len(),
        "render_count": renders.len(),
        "thumb_url": sheets.first().map(|(f, _)| format!(
            "/media/{}/qa/{}",
            urlencoding_component(&name),
            urlencoding_component(f)
        )),
    })
}

fn urlencoding_component(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn is_valid_project_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.contains("..")
        && !name.starts_with('.')
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

async fn create_project(
    State(state): State<Arc<AppState>>,
    Json(req): Json<InitReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let name = req.name.trim();
    if !is_valid_project_name(name) {
        return Err((StatusCode::BAD_REQUEST, "Invalid project name".into()));
    }
    let dir = state.projects_dir.join(name);
    if dir.exists() {
        return Err((StatusCode::CONFLICT, format!("A project named '{name}' already exists")));
    }
    let snap = init_project(&dir, name)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if let Some(kind) = req.kind.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        let meta = serde_json::json!({ "kind": kind });
        let _ = fs::write(
            dir.join("cutroom_project.json"),
            serde_json::to_string_pretty(&meta).unwrap_or_default(),
        );
    }
    Ok(Json(serde_json::to_value(snap).unwrap_or_default()))
}

async fn delete_project(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err((StatusCode::BAD_REQUEST, "Invalid project name".into()));
    }
    // Cancel any running AI Director turn for this project first
    if let Some(cancel_tx) = state.active_agent_cancel.lock().await.remove(trimmed) {
        let _ = cancel_tx.send(());
    }
    let dir = state.projects_dir.join(trimmed);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{trimmed}' not found")));
    }
    fs::remove_dir_all(&dir)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to delete project: {e}")))?;
    Ok(Json(serde_json::json!({ "ok": true, "deleted": trimmed })))
}

fn modified_ms_of(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct ProjectMediaScan {
    raw_files: Vec<serde_json::Value>,
    audio_files: Vec<serde_json::Value>,
    renders: Vec<serde_json::Value>,
    qa_sheets: Vec<serde_json::Value>,
    slides: Vec<serde_json::Value>,
}

fn collect_slides_in_root(
    base_dir: &Path,
    cur_dir: &Path,
    root_name: &str,
    project_name: &str,
    depth: usize,
    out: &mut Vec<(u64, String, serde_json::Value)>,
) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(cur_dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let Some(fname) = e.file_name().to_str().map(String::from) else {
            continue;
        };
        if fname.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            collect_slides_in_root(base_dir, &p, root_name, project_name, depth + 1, out);
            continue;
        }
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "pdf") {
            continue;
        }
        let rel_inside = p
            .strip_prefix(base_dir)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| fname.clone());
        let rel_path = format!("{root_name}/{rel_inside}");
        let deck = rel_inside
            .split('/')
            .next()
            .filter(|seg| *seg != fname.as_str())
            .unwrap_or(root_name)
            .to_string();
        let lower_fname = fname.to_ascii_lowercase();
        let kind = if ext == "pdf" {
            "pdf"
        } else if lower_fname == "sheet.png"
            || lower_fname == "sheet.jpg"
            || lower_fname.starts_with("contact_")
        {
            "sheet"
        } else {
            "image"
        };
        let meta = e.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mod_ms = meta.as_ref().map(modified_ms_of).unwrap_or(0);
        let item = serde_json::json!({
            "name": fname,
            "rel_path": rel_path,
            "root": root_name,
            "deck": deck,
            "kind": kind,
            "size_bytes": size,
            "modified_ms": mod_ms,
            "url": format!("/media/{project_name}/{rel_path}")
        });
        out.push((mod_ms, rel_path, item));
    }
}

fn scan_project_media(project_dir: &Path, project_name: &str) -> ProjectMediaScan {
    // 1. raw_files (all files in raw/, sorted newest-first) + audio_files subset
    let mut raw_entries: Vec<(u64, String, u64, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(project_dir.join("raw")) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            if let Some(fname) = e.file_name().to_str() {
                let meta = e.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mod_ms = meta.as_ref().map(modified_ms_of).unwrap_or(0);
                let ext = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                raw_entries.push((mod_ms, fname.to_string(), size, ext));
            }
        }
    }
    raw_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let roles = vh_core::media_roles::load(project_dir);
    let mut raw_files = Vec::with_capacity(raw_entries.len());
    let mut audio_files = Vec::new();
    for (modified_ms, fname, size, ext) in raw_entries {
        let url = format!("/media/{project_name}/raw/{fname}");
        raw_files.push(serde_json::json!({
            "name": fname,
            "size_bytes": size,
            "url": url,
            "modified_ms": modified_ms,
            "role": vh_core::media_roles::role_of(&roles, &fname)
        }));
        if matches!(ext.as_str(), "wav" | "mp3" | "m4a" | "ogg" | "flac") {
            audio_files.push(serde_json::json!({
                "name": fname,
                "size_bytes": size,
                "url": format!("/media/{project_name}/raw/{fname}"),
                "modified_ms": modified_ms,
                "ext": ext
            }));
        }
    }

    // 2. renders (video files in renders/, sorted newest-first)
    let mut render_entries: Vec<(u64, String, u64)> = Vec::new();
    if let Ok(entries) = fs::read_dir(project_dir.join("renders")) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "mp4" | "mov" | "webm" | "mkv" | "m4v") {
                continue;
            }
            if let Some(fname) = e.file_name().to_str().filter(|n| !is_working_render(n)) {
                let meta = e.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mod_ms = meta.as_ref().map(modified_ms_of).unwrap_or(0);
                render_entries.push((mod_ms, fname.to_string(), size));
            }
        }
    }
    render_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let renders: Vec<serde_json::Value> = render_entries
        .into_iter()
        .map(|(modified_ms, fname, size)| {
            serde_json::json!({
                "name": fname,
                "size_bytes": size,
                "url": format!("/media/{project_name}/renders/{fname}"),
                "modified_ms": modified_ms
            })
        })
        .collect();

    // 3. qa_sheets (image files in qa/, sorted newest-first)
    let mut qa_entries: Vec<(u64, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(project_dir.join("qa")) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                continue;
            }
            if let Some(fname) = e.file_name().to_str() {
                let mod_ms = e.metadata().ok().as_ref().map(modified_ms_of).unwrap_or(0);
                qa_entries.push((mod_ms, fname.to_string()));
            }
        }
    }
    qa_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let qa_sheets: Vec<serde_json::Value> = qa_entries
        .into_iter()
        .map(|(modified_ms, fname)| {
            serde_json::json!({
                "name": fname,
                "url": format!("/media/{project_name}/qa/{fname}"),
                "modified_ms": modified_ms
            })
        })
        .collect();

    // 4. slides (decks/images/PDFs in slides/ and covers/)
    let mut slide_entries: Vec<(u64, String, serde_json::Value)> = Vec::new();
    for root_name in ["slides", "covers"] {
        let dir = project_dir.join(root_name);
        if dir.is_dir() {
            collect_slides_in_root(&dir, &dir, root_name, project_name, 0, &mut slide_entries);
        }
    }
    // Group newest decks first while keeping files inside a deck in clean alphabetical order (slide_01, slide_02, ...)
    let mut deck_newest: HashMap<String, u64> = HashMap::new();
    for (mod_ms, _, item) in &slide_entries {
        let key = format!(
            "{}/{}",
            item["root"].as_str().unwrap_or(""),
            item["deck"].as_str().unwrap_or("")
        );
        let entry = deck_newest.entry(key).or_insert(0);
        if *mod_ms > *entry {
            *entry = *mod_ms;
        }
    }
    slide_entries.sort_by(|a, b| {
        let ka = format!(
            "{}/{}",
            a.2["root"].as_str().unwrap_or(""),
            a.2["deck"].as_str().unwrap_or("")
        );
        let kb = format!(
            "{}/{}",
            b.2["root"].as_str().unwrap_or(""),
            b.2["deck"].as_str().unwrap_or("")
        );
        let ma = deck_newest.get(&ka).copied().unwrap_or(0);
        let mb = deck_newest.get(&kb).copied().unwrap_or(0);
        mb.cmp(&ma).then_with(|| a.1.cmp(&b.1))
    });
    let slides: Vec<serde_json::Value> = slide_entries.into_iter().map(|(_, _, v)| v).collect();

    ProjectMediaScan {
        raw_files,
        audio_files,
        renders,
        qa_sheets,
        slides,
    }
}

async fn get_project(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let snap = load_project(&dir)
        .map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let mut val = serde_json::to_value(snap).unwrap_or_default();
    let media = scan_project_media(&dir, &name);
    if let Some(obj) = val.as_object_mut() {
        obj.insert("audio_files".into(), serde_json::Value::Array(media.audio_files));
        obj.insert("renders".into(), serde_json::Value::Array(media.renders));
        obj.insert("qa_sheets".into(), serde_json::Value::Array(media.qa_sheets));
        obj.insert("slides".into(), serde_json::Value::Array(media.slides));
    }
    Ok(Json(val))
}

async fn list_project_files(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let dir = state.projects_dir.join(&name);
    let media = scan_project_media(&dir, &name);
    Json(serde_json::json!({
        "raw_files": media.raw_files,
        "audio_files": media.audio_files,
        "renders": media.renders,
        "qa_sheets": media.qa_sheets,
        "slides": media.slides
    }))
}

/// Lightweight change-detection token for passive UI sync while the AI Director is working.
/// Stats key project files and directory mtimes in <1ms so the UI avoids reloading 6 endpoints when nothing changed.
async fn get_project_mtime_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let dir = state.projects_dir.join(&name);
    let mut parts: Vec<String> = Vec::with_capacity(10);
    let stat_entry = |p: &Path| -> String {
        match fs::metadata(p) {
            Ok(m) => {
                let mt = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                format!("{}:{}", m.len(), mt)
            }
            Err(_) => "0".into(),
        }
    };
    for rel in ["edit_plan.json", "words.json", "zoom_keyframes.json", "media_roles.json"] {
        parts.push(stat_entry(&dir.join(rel)));
    }
    for sub in ["raw", "renders", "scenes", "qa"] {
        let p = dir.join(sub);
        let count = fs::read_dir(&p).map(|rd| rd.count()).unwrap_or(0);
        parts.push(format!("{count}@{}", stat_entry(&p)));
    }
    Json(serde_json::json!({ "token": parts.join("|") }))
}

#[derive(Deserialize, Default)]
struct OpenFolderReq {
    #[serde(default)]
    subfolder: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
struct OpenPathReq {
    path: String,
    #[serde(default)]
    mode: Option<String>, // "reveal" (default) | "open"
}

#[derive(Deserialize)]
struct FilePathQuery {
    path: String,
}

fn percent_encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn percent_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Normalize a path cited in chat markdown (strips `file://`, quotes, `#L10-L20`, `:12:4`).
fn clean_chat_path_input(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_matches('`')
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string();

    if let Some(rest) = s
        .strip_prefix("file:///")
        .or_else(|| s.strip_prefix("file://"))
    {
        s = percent_decode_path(rest);
        // On Windows, `file:///C:/foo` -> `C:/foo`; on Unix, preserve leading `/`
        #[cfg(not(windows))]
        if !s.starts_with('/') {
            s.insert(0, '/');
        }
        #[cfg(windows)]
        if s.starts_with('/') && s.as_bytes().get(2) == Some(&b':') {
            s.remove(0);
        }
    } else if s.contains("%20") || s.contains("%2F") || s.contains("%5C") {
        s = percent_decode_path(&s);
    }

    if let Some(hash_idx) = s.find('#') {
        s.truncate(hash_idx);
    }

    // Strip trailing `:line` or `:line:col` without touching a Windows drive letter (`C:\...`).
    loop {
        if let Some(colon_idx) = s.rfind(':') {
            let after = &s[colon_idx + 1..];
            if colon_idx > 1 && !after.is_empty() && after.bytes().all(|b| b.is_ascii_digit()) {
                s.truncate(colon_idx);
                continue;
            }
        }
        break;
    }

    s.trim().to_string()
}

fn path_within_root(candidate: &Path, root: &Path) -> bool {
    let cand_clean = strip_win_prefix(candidate);
    let root_clean = strip_win_prefix(root);
    #[cfg(windows)]
    {
        let c = cand_clean.replace('/', "\\").to_lowercase();
        let r = root_clean.replace('/', "\\").trim_end_matches('\\').to_lowercase();
        c == r || c.starts_with(&format!("{r}\\"))
    }
    #[cfg(not(windows))]
    {
        let c = Path::new(&cand_clean);
        let r = Path::new(&root_clean);
        c == r || c.starts_with(r)
    }
}

/// Resolve a relative or absolute local path inside the active project, Zeiko workspace, or shared folders.
fn resolve_allowed_local_path(
    state: &AppState,
    project_name: &str,
    raw_path: &str,
) -> Result<(PathBuf, Option<String>), (StatusCode, String)> {
    if project_name.contains("..") || project_name.contains('/') || project_name.contains('\\') {
        return Err((StatusCode::BAD_REQUEST, "Invalid project name".into()));
    }
    let project_dir = state.projects_dir.join(project_name);
    if !project_dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{project_name}' not found")));
    }

    let cleaned = clean_chat_path_input(raw_path);
    if cleaned.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Empty path".into()));
    }

    let proj_canon = fs::canonicalize(&project_dir).unwrap_or(project_dir.clone());
    let root_canon = fs::canonicalize(&state.harness_root).unwrap_or(state.harness_root.clone());
    let mut allowed_roots: Vec<PathBuf> = vec![proj_canon.clone(), root_canon.clone()];
    for extra in vh_core::workspace::read_workspace_folders(&state.harness_root) {
        let ep = PathBuf::from(&extra);
        if ep.exists() {
            allowed_roots.push(fs::canonicalize(&ep).unwrap_or(ep));
        }
    }

    let cand_path = PathBuf::from(&cleaned);
    let resolved = if cand_path.is_absolute() {
        cand_path
    } else {
        let rel = cleaned.trim_start_matches("./").trim_start_matches(".\\");
        let in_proj = proj_canon.join(rel);
        if in_proj.exists() {
            in_proj
        } else {
            let in_root = root_canon.join(rel);
            if in_root.exists() {
                in_root
            } else {
                let mut found = None;
                for extra_root in allowed_roots.iter().skip(2) {
                    let try_p = extra_root.join(rel);
                    if try_p.exists() {
                        found = Some(try_p);
                        break;
                    }
                }
                found.unwrap_or(in_proj)
            }
        }
    };

    if !resolved.exists() {
        return Err((
            StatusCode::NOT_FOUND,
            format!("Path not found: {cleaned}"),
        ));
    }

    let canonical = fs::canonicalize(&resolved).unwrap_or(resolved);
    if !allowed_roots.iter().any(|r| path_within_root(&canonical, r)) {
        return Err((
            StatusCode::FORBIDDEN,
            "Path is outside the project and shared workspace folders".into(),
        ));
    }

    let project_rel = if path_within_root(&canonical, &proj_canon) {
        let full = strip_win_prefix(&canonical).replace('\\', "/");
        let base = strip_win_prefix(&proj_canon).replace('\\', "/");
        let base_trimmed = base.trim_end_matches('/');
        if full.len() > base_trimmed.len() {
            Some(full[base_trimmed.len()..].trim_start_matches('/').to_string())
        } else {
            Some(String::new())
        }
    } else {
        None
    };

    Ok((canonical, project_rel))
}

fn spawn_reveal_or_open(target: &Path, open_externally: bool) -> Result<String, (StatusCode, String)> {
    let clean = strip_win_prefix(target);
    let is_file = target.is_file();

    #[cfg(windows)]
    {
        if open_externally {
            std::process::Command::new("cmd")
                .args(["/C", "start", "", &clean])
                .spawn()
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to open path: {e}")))?;
        } else {
            let mut cmd = std::process::Command::new("explorer.exe");
            if is_file {
                cmd.arg(format!("/select,{clean}"));
            } else {
                cmd.arg(&clean);
            }
            cmd.spawn()
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to open Explorer: {e}")))?;
        }
    }

    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if !open_externally && is_file {
            cmd.args(["-R", &clean]);
        } else {
            cmd.arg(&clean);
        }
        cmd.spawn()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to open Finder: {e}")))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target_arg = if !open_externally && is_file {
            target
                .parent()
                .map(strip_win_prefix)
                .unwrap_or_else(|| clean.clone())
        } else {
            clean.clone()
        };
        std::process::Command::new("xdg-open")
            .arg(&target_arg)
            .spawn()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to open path: {e}")))?;
    }

    Ok(clean)
}

fn classify_preview_kind(path: &Path) -> &'static str {
    if path.is_dir() {
        return "dir";
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mov" | "webm" | "mkv" | "m4v" => "video",
        "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" => "audio",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" => "image",
        "pdf" => "pdf",
        "json" | "md" | "markdown" | "txt" | "html" | "htm" | "css" | "js" | "mjs" | "cjs"
        | "ts" | "tsx" | "jsx" | "py" | "rs" | "toml" | "yaml" | "yml" | "srt" | "ass"
        | "vtt" | "csv" | "xml" | "sh" | "ps1" | "cmd" | "bat" | "log" | "otio" | "env" => "text",
        _ => "other",
    }
}

async fn open_project_path_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<OpenPathReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (canonical, project_rel) = resolve_allowed_local_path(&state, &name, &req.path)?;
    let open_externally = req.mode.as_deref() == Some("open");
    let opened = spawn_reveal_or_open(&canonical, open_externally)?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "path": opened,
        "project_rel": project_rel,
        "is_dir": canonical.is_dir(),
        "mode": if open_externally { "open" } else { "reveal" },
    })))
}

async fn file_preview_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(query): Query<FilePathQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (canonical, project_rel) = resolve_allowed_local_path(&state, &name, &query.path)?;
    let clean_abs = strip_win_prefix(&canonical);
    let kind = classify_preview_kind(&canonical);
    let file_name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| clean_abs.clone());
    let display_path = project_rel
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| clean_abs.clone());

    if canonical.is_dir() {
        let mut entries: Vec<serde_json::Value> = Vec::new();
        if let Ok(rd) = fs::read_dir(&canonical) {
            let mut items: Vec<(bool, String, PathBuf, u64)> = Vec::new();
            for entry in rd.flatten() {
                let p = entry.path();
                let is_dir = p.is_dir();
                let ename = entry.file_name().to_string_lossy().into_owned();
                if ename.starts_with('.') {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                items.push((!is_dir, ename, p, size));
            }
            items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            for (not_dir, ename, p, size) in items.into_iter().take(200) {
                let entry_path = if let Some(ref rel) = project_rel {
                    if rel.is_empty() {
                        ename.clone()
                    } else {
                        format!("{rel}/{ename}")
                    }
                } else {
                    strip_win_prefix(&p)
                };
                entries.push(serde_json::json!({
                    "name": ename,
                    "path": entry_path,
                    "is_dir": !not_dir,
                    "kind": classify_preview_kind(&p),
                    "size_bytes": size,
                }));
            }
        }
        return Ok(Json(serde_json::json!({
            "exists": true,
            "is_dir": true,
            "kind": "dir",
            "name": file_name,
            "display_path": display_path,
            "abs_path": clean_abs,
            "project_rel": project_rel,
            "entries": entries,
        })));
    }

    let size_bytes = fs::metadata(&canonical).map(|m| m.len()).unwrap_or(0);
    let media_url = if matches!(kind, "video" | "audio" | "image" | "pdf") {
        let encoded_name = percent_encode_query_component(&name);
        let encoded_path = percent_encode_query_component(&display_path);
        Some(format!("/api/projects/{encoded_name}/file-raw?path={encoded_path}"))
    } else {
        None
    };

    let (text_content, truncated, line_count) = if kind == "text" {
        const MAX_PREVIEW_BYTES: usize = 256 * 1024;
        match fs::read(&canonical) {
            Ok(bytes) => {
                let is_trunc = bytes.len() > MAX_PREVIEW_BYTES;
                let slice = if is_trunc { &bytes[..MAX_PREVIEW_BYTES] } else { &bytes[..] };
                let text = String::from_utf8_lossy(slice).into_owned();
                let lines = text.lines().count();
                (Some(text), is_trunc, Some(lines))
            }
            Err(_) => (None, false, None),
        }
    } else {
        (None, false, None)
    };

    Ok(Json(serde_json::json!({
        "exists": true,
        "is_dir": false,
        "kind": kind,
        "name": file_name,
        "display_path": display_path,
        "abs_path": clean_abs,
        "project_rel": project_rel,
        "size_bytes": size_bytes,
        "media_url": media_url,
        "text_content": text_content,
        "truncated": truncated,
        "line_count": line_count,
    })))
}

async fn serve_allowed_file_raw(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(query): Query<FilePathQuery>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    match resolve_allowed_local_path(&state, &name, &query.path) {
        Ok((canonical, _)) if canonical.is_file() => {
            serve_file_with_range(&canonical, &headers, &method).await
        }
        Ok(_) => (StatusCode::BAD_REQUEST, "Path is a directory").into_response(),
        Err((status, msg)) => (status, msg).into_response(),
    }
}

async fn open_project_folder_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err((StatusCode::BAD_REQUEST, "Invalid project name".into()));
    }
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let req: OpenFolderReq = if body.is_empty() {
        OpenFolderReq::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };

    if let Some(ref raw_path) = req.path {
        let (canonical, _) = resolve_allowed_local_path(&state, &name, raw_path)?;
        let opened = spawn_reveal_or_open(&canonical, false)?;
        return Ok(Json(serde_json::json!({ "ok": true, "path": opened })));
    }

    let target_dir = if let Some(sub) = req.subfolder.as_deref() {
        if sub.contains("..") {
            return Err((StatusCode::BAD_REQUEST, "Invalid subfolder".into()));
        }
        if sub.is_empty() || sub == "root" {
            dir.clone()
        } else {
            let candidate = dir.join(sub);
            if candidate.exists() { candidate } else { dir.clone() }
        }
    } else {
        let renders = dir.join("renders");
        if renders.exists() { renders } else { dir.clone() }
    };

    let abs_dir = fs::canonicalize(&target_dir).unwrap_or(target_dir);
    let target = if let Some(f) = req.file.as_deref() {
        if !f.is_empty() && !f.contains("..") && !f.contains('/') && !f.contains('\\') {
            let candidate = abs_dir.join(f);
            if candidate.is_file() { candidate } else { abs_dir }
        } else {
            abs_dir
        }
    } else {
        abs_dir
    };

    let opened = spawn_reveal_or_open(&target, false)?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "path": opened
    })))
}

async fn delete_project_file(
    State(state): State<Arc<AppState>>,
    AxumPath((name, filename)): AxumPath<(String, String)>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
        return Err((StatusCode::BAD_REQUEST, "Invalid filename".into()));
    }
    let raw_target = state.projects_dir.join(&name).join("raw").join(&filename);
    let render_target = state.projects_dir.join(&name).join("renders").join(&filename);
    if raw_target.exists() {
        fs::remove_file(&raw_target).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        vh_core::media_roles::forget(&state.projects_dir.join(&name), &filename);
    } else if render_target.exists() {
        fs::remove_file(&render_target).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        return Err((StatusCode::NOT_FOUND, format!("File '{filename}' not found")));
    }
    Ok(Json(serde_json::json!({ "ok": true, "deleted": filename })))
}

async fn upload_media(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let raw_name = headers
        .get("x-filename")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("recording.mp4");

    // Folders (code, docs, brand assets) and files that aren't footage go to context/ with their
    // folder layout kept, so the director can read them without them showing up as media.
    let relative = headers
        .get("x-relative-path")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode_path)
        .filter(|r| !r.trim().is_empty());
    if relative.is_some() || !is_media_upload(raw_name) {
        let rel = context_relative_path(relative.as_deref().unwrap_or(raw_name))
            .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("Can't save '{raw_name}'")))?;
        let dest = dir.join("context").join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        }
        fs::write(&dest, &body).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok(Json(serde_json::json!({
            "ok": true,
            "kind": "context",
            "filename": format!("context/{rel}"),
            "size_bytes": body.len(),
        })));
    }
    let safe_name: String = raw_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();

    let raw_dir = dir.join("raw");
    fs::create_dir_all(&raw_dir).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let dest = raw_dir.join(&safe_name);
    fs::write(&dest, &body).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Optional tag for what this file is for (a-roll | b-roll | reference | auto).
    let role = match headers.get("x-media-role").and_then(|v| v.to_str().ok()) {
        Some(r) => vh_core::media_roles::set_role(&dir, &safe_name, r)
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?,
        None => vh_core::media_roles::role_of(&vh_core::media_roles::load(&dir), &safe_name),
    };
    let is_reference = role == "reference";

    // If audio file uploaded, also place in project audio/ & audio/sfx/ so SFX & BGM cues work instantly!
    let lower_name = safe_name.to_lowercase();
    let is_audio = lower_name.ends_with(".mp3")
        || lower_name.ends_with(".wav")
        || lower_name.ends_with(".m4a")
        || lower_name.ends_with(".ogg")
        || lower_name.ends_with(".flac");
    // A reference track is for study only; don't drop it into the SFX/music folders.
    if is_audio && !is_reference {
        let audio_dir = dir.join("audio");
        let sfx_dir = audio_dir.join("sfx");
        let _ = fs::create_dir_all(&sfx_dir);
        let _ = fs::write(audio_dir.join(&safe_name), &body);
        let _ = fs::write(sfx_dir.join(&safe_name), &body);
    }

    // If user dropped an .srt file, immediately build words.json + subtitles.ass!
    let mut auto_subtitled = false;
    if !is_reference && safe_name.to_lowercase().ends_with(".srt") {
        if let Ok(text) = String::from_utf8(body.to_vec()) {
            if let Ok(snap) = load_project(&dir) {
                if let Ok(t) = Transcript::from_srt(&text, format!("raw/{safe_name}")) {
                    let max_w = snap.config.providers.asr.options.max_words_per_caption;
                    let _ = t.save(&dir.join("words.json"));
                    let _ = fs::write(dir.join("subtitles.srt"), t.to_srt(max_w));
                    let _ = fs::write(dir.join("subtitles.ass"), t.to_ass(&snap.brand, 1920, 1080, max_w));
                    auto_subtitled = true;
                }
            }
        }
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "filename": safe_name,
        "size_bytes": body.len(),
        "url": format!("/media/{name}/raw/{safe_name}"),
        "auto_subtitled": auto_subtitled,
        "role": role
    })))
}

/// Footage, audio, stills, subtitles and plain notes stay in raw/ as media; anything else is context.
fn is_media_upload(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" | "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac"
            | "png" | "jpg" | "jpeg" | "webp" | "gif" | "heic" | "srt" | "txt" | "md" | "csv"
    )
}

/// A safe path under context/: keeps folder names and code file names (`[slug].tsx`), drops `..`,
/// drive letters and characters Windows can't store. None when nothing usable is left.
fn context_relative_path(raw: &str) -> Option<String> {
    let parts: Vec<String> = raw
        .split(['/', '\\'])
        .map(|seg| {
            seg.chars()
                .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
                .collect::<String>()
                .trim()
                .trim_end_matches('.')
                .to_string()
        })
        .filter(|seg| !seg.is_empty() && seg != "..")
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

#[derive(Deserialize)]
struct MediaRoleReq {
    file: String,
    role: String,
}

/// Tag a file in `raw/` as a-roll, b-roll, reference or auto (the director decides).
async fn set_media_role_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<MediaRoleReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let file = req.file.trim_start_matches("raw/");
    if !dir.join("raw").join(file).is_file() {
        return Err((StatusCode::NOT_FOUND, format!("raw/{file} not found")));
    }
    let role = vh_core::media_roles::set_role(&dir, file, &req.role)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "file": file, "role": role })))
}

async fn capture_url_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<CaptureUrlReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let abs_dir = fs::canonicalize(&dir).unwrap_or(dir.clone());
    let sup = WorkerSupervisor::discover(&state.harness_root);
    let payload = serde_json::json!({
        "url": req.url,
        "preset": req.preset.unwrap_or_else(|| "mobile-9x16".into()),
        "duration_sec": req.duration_sec.unwrap_or(10),
    });
    let key = ContentCache::compute_key("capture", "playwright-capture", &payload);
    let wreq = WorkerRequest {
        job_id: Uuid::new_v4().to_string(),
        stage: "capture".into(),
        provider: "playwright-capture".into(),
        project_dir: abs_dir.to_string_lossy().into_owned(),
        cache_key: key,
        payload,
    };
    let resp = sup
        .invoke_ts(&wreq)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !resp.ok {
        return Err((
            StatusCode::BAD_REQUEST,
            resp.error.unwrap_or_else(|| "Browser capture failed".into()),
        ));
    }
    Ok(Json(serde_json::to_value(resp.outputs).unwrap_or_default()))
}

async fn get_zoom_plan(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let zpath = state.projects_dir.join(&name).join("zoom_keyframes.json");
    let plan = ZoomPlan::load(&zpath)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::to_value(plan).unwrap_or_default()))
}

async fn add_zoom_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<AddZoomReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let zpath = dir.join("zoom_keyframes.json");
    let mut plan = ZoomPlan::load(&zpath)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    plan.source_file = req.source_file;
    plan.keyframes.push(ZoomKeyframe {
        start_ms: req.start_ms,
        end_ms: req.end_ms,
        cx: req.cx,
        cy: req.cy,
        scale: req.scale,
        easing: req.easing.unwrap_or_else(|| "ease-in-out".into()),
        label: req.label,
    });
    plan.save(&zpath)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::to_value(plan).unwrap_or_default()))
}

async fn delete_zoom_api(
    State(state): State<Arc<AppState>>,
    AxumPath((name, idx)): AxumPath<(String, usize)>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let zpath = state.projects_dir.join(&name).join("zoom_keyframes.json");
    let mut plan = ZoomPlan::load(&zpath)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if idx < plan.keyframes.len() {
        plan.keyframes.remove(idx);
        plan.save(&zpath)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    Ok(Json(serde_json::to_value(plan).unwrap_or_default()))
}

async fn apply_zooms_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<ApplyZoomReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let zpath = dir.join("zoom_keyframes.json");
    let mut plan = ZoomPlan::load(&zpath)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if let Some(sf) = req.source_file {
        plan.source_file = sf;
    }
    if plan.source_file.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "No source_file set in zoom_keyframes.json".into()));
    }
    if plan.keyframes.is_empty() {
        // Default smooth demo zoom-in if user clicked Apply with no manual keyframes yet
        plan.keyframes.push(ZoomKeyframe {
            start_ms: 1200,
            end_ms: 4200,
            cx: 0.5,
            cy: 0.35,
            scale: 1.65,
            easing: "ease-in-out".into(),
            label: Some("Auto focus zoom".into()),
        });
        let _ = plan.save(&zpath);
    }
    let out = render_smooth_zoom_video(&dir, &plan)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let fname = out
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "zoomed.mp4".into());
    Ok(Json(serde_json::json!({
        "ok": true,
        "filename": fname,
        "url": format!("/media/{name}/renders/{fname}")
    })))
}

async fn get_script_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Json<serde_json::Value> {
    let spath = state.projects_dir.join(&name).join("script.md");
    let content = fs::read_to_string(&spath).unwrap_or_default();
    Json(serde_json::json!({ "content": content }))
}

async fn save_script_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<SaveScriptReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let spath = state.projects_dir.join(&name).join("script.md");
    fs::write(&spath, &req.content).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn run_subtitles(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<SubtitlesReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let input = dir.join("raw").join(&req.filename);
    if !input.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Raw file '{}' not found", req.filename)));
    }
    let provider = req
        .provider
        .unwrap_or_else(|| snap.config.providers.asr.active.clone());

    let is_srt = req.filename.to_lowercase().ends_with(".srt");
    let transcript = if is_srt || provider == "srt-import" {
        let raw = fs::read_to_string(&input).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
        Transcript::from_srt(&raw, format!("raw/{}", req.filename))
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?
    } else {
        let sup = WorkerSupervisor::discover(&state.harness_root);
        let payload = serde_json::json!({
            "input": fs::canonicalize(&input).unwrap_or(input.clone()).to_string_lossy(),
            "options": snap.config.providers.asr.options
        });
        let key = ContentCache::compute_key("asr", &provider, &payload);
        let wreq = WorkerRequest {
            job_id: Uuid::new_v4().to_string(),
            stage: "asr".into(),
            provider: provider.clone(),
            project_dir: fs::canonicalize(&dir).unwrap_or(dir.clone()).to_string_lossy().into_owned(),
            cache_key: key,
            payload,
        };
        let resp = if provider == "deepgram" {
            sup.invoke_ts(&wreq).await
        } else {
            sup.invoke_py("asr_worker.py", &wreq).await
        }
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;

        if !resp.ok {
            return Err((
                StatusCode::BAD_REQUEST,
                resp.error.unwrap_or_else(|| "ASR worker failed".into()),
            ));
        }
        Transcript::load(&dir.join("words.json"))
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };

    let max_w = snap.config.providers.asr.options.max_words_per_caption;
    transcript
        .save(&dir.join("words.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = fs::write(dir.join("subtitles.srt"), transcript.to_srt(max_w));
    let _ = fs::write(
        dir.join("subtitles.ass"),
        transcript.to_ass(&snap.brand, 1920, 1080, max_w),
    );
    Ok(Json(serde_json::to_value(transcript).unwrap_or_default()))
}

async fn cut_all_fillers(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let Some(mut t) = snap.transcript.take() else {
        return Err((StatusCode::NOT_FOUND, "No words.json".into()));
    };
    let mut cut_count = 0usize;
    for w in &mut t.words {
        if w.is_filler && !w.cut {
            w.cut = true;
            cut_count += 1;
        }
    }
    t.save(&dir.join("words.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let max_w = snap.config.providers.asr.options.max_words_per_caption;
    let _ = fs::write(dir.join("subtitles.srt"), t.to_srt(max_w));
    let _ = fs::write(
        dir.join("subtitles.ass"),
        t.to_ass(&snap.brand, 1920, 1080, max_w),
    );
    Ok(Json(serde_json::json!({ "ok": true, "cut_count": cut_count })))
}

async fn switch_provider(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<SwitchReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let cfg_path = dir.join("harness.config.yaml");
    let mut cfg = HarnessConfig::load(&cfg_path)
        .map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    cfg.set_provider(&req.stage, &req.provider)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    cfg.save(&cfg_path)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::to_value(cfg).unwrap_or_default()))
}

async fn add_scene(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<AddSceneReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let Some(mut sb) = snap.storyboard.take() else {
        return Err((StatusCode::NOT_FOUND, "No storyboard.json".into()));
    };
    let next_start = sb
        .scenes
        .iter()
        .map(|s| s.start_ms + s.duration_ms)
        .max()
        .unwrap_or(0);
    let idx = sb.scenes.len() + 1;
    let slug: String = req
        .title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(18)
        .collect();
    sb.scenes.push(StoryboardScene {
        id: format!("scene-{idx:02}-{slug}"),
        title: req.title,
        kind: req.kind,
        animator: Some(req.animator.unwrap_or_else(|| "auto".into())),
        animator_reason: None,
        word_anchor: None,
        start_ms: next_start,
        duration_ms: req.duration_ms.unwrap_or(4000),
        prompt: req.prompt,
        visual_assets: vec![],
        sfx_cue: Some("pop-ui".into()),
        rendered_clip: None,
        qa_frames: vec![],
    });
    sb.save(&dir.join("storyboard.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::to_value(sb).unwrap_or_default()))
}

async fn set_scene_animator(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<SetSceneAnimatorReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let Some(mut sb) = snap.storyboard.take() else {
        return Err((StatusCode::NOT_FOUND, "No storyboard.json".into()));
    };
    let Some(scene) = sb.scenes.iter_mut().find(|s| s.id == req.scene_id) else {
        return Err((StatusCode::NOT_FOUND, format!("Scene '{}' not found", req.scene_id)));
    };
    scene.animator = Some(req.animator);
    scene.animator_reason = req.reason.or_else(|| Some("Selected in Studio".into()));
    sb.save(&dir.join("storyboard.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::to_value(sb).unwrap_or_default()))
}

async fn route_scenes(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let env = inspect_environment();
    let Some(mut sb) = snap.storyboard.take() else {
        return Err((StatusCode::NOT_FOUND, "No storyboard.json".into()));
    };
    for scene in &mut sb.scenes {
        let decision = choose_animator(
            &scene.kind,
            scene.animator.as_deref(),
            &snap.config.providers.animator,
            &env,
        );
        scene.animator = Some(decision.provider);
        scene.animator_reason = Some(decision.reason);
    }
    sb.save(&dir.join("storyboard.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::to_value(sb).unwrap_or_default()))
}

async fn render_scenes_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let env = inspect_environment();
    let sup = WorkerSupervisor::discover(&state.harness_root);
    let Some(mut sb) = snap.storyboard.take() else {
        return Err((StatusCode::NOT_FOUND, "No storyboard.json".into()));
    };
    let proj_abs = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
    let mut results = Vec::new();

    for sc in &mut sb.scenes {
        let decision = choose_animator(
            &sc.kind,
            sc.animator.as_deref(),
            &snap.config.providers.animator,
            &env,
        );
        let provider = decision.provider.clone();
        sc.animator = Some(provider.clone());
        sc.animator_reason = Some(decision.reason);

        let payload = serde_json::json!({
            "scene": sc,
            "brand": snap.brand,
            "fps": snap.config.project.fps,
            "dry_run": true
        });
        let key = ContentCache::compute_key("animator", &provider, &payload);
        let req = WorkerRequest {
            job_id: Uuid::new_v4().to_string(),
            stage: "animator".into(),
            provider: provider.clone(),
            project_dir: proj_abs.to_string_lossy().into_owned(),
            cache_key: key,
            payload,
        };
        let resp = if provider == "manim" {
            sup.invoke_py("manim_worker.py", &req).await
        } else {
            sup.invoke_ts(&req).await
        }
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        if let Some(clip) = resp.outputs.get("artifact_path").and_then(|v| v.as_str()) {
            sc.rendered_clip = Some(clip.to_string());
        }
        results.push(serde_json::json!({
            "scene_id": sc.id,
            "provider": provider,
            "ok": resp.ok,
            "outputs": resp.outputs
        }));
    }

    sb.save(&dir.join("storyboard.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(serde_json::json!({ "ok": true, "compiled": results })))
}

async fn toggle_word_cut(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<ToggleWordCutReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let Some(mut t) = snap.transcript.take() else {
        return Err((StatusCode::NOT_FOUND, "No words.json".into()));
    };
    if let Some(w) = t.words.iter_mut().find(|w| w.id == req.word_id) {
        w.cut = req.cut;
    }
    t.save(&dir.join("words.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let max_w = snap.config.providers.asr.options.max_words_per_caption;
    let _ = fs::write(dir.join("subtitles.srt"), t.to_srt(max_w));
    let _ = fs::write(
        dir.join("subtitles.ass"),
        t.to_ass(&snap.brand, 1920, 1080, max_w),
    );
    Ok(Json(serde_json::to_value(t).unwrap_or_default()))
}

async fn get_qa(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let report = audit_project(
        &dir,
        &snap.config,
        snap.transcript.as_ref(),
        snap.storyboard.as_ref(),
        Some(&snap.timeline),
    );
    Ok(Json(serde_json::to_value(report).unwrap_or_default()))
}

async fn export_otio_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let tl = if let Some(plan) = MasterRenderRequest::load_edit_plan(&dir) {
        let fallback_ms = snap
            .transcript
            .as_ref()
            .map(|t| t.duration_ms)
            .unwrap_or(0);
        vh_core::timeline::Timeline::from_edit_plan(
            &dir,
            &state.harness_root,
            &name,
            snap.config.project.fps,
            &plan,
            fallback_ms,
        )
    } else {
        snap.timeline.clone()
    };
    let otio_json = serde_json::to_string_pretty(&tl.to_otio_json()).unwrap_or_default();
    let out = dir.join("timeline.otio");
    fs::write(&out, &otio_json).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let renders_dir = dir.join("renders");
    let _ = fs::create_dir_all(&renders_dir);
    let _ = fs::write(renders_dir.join(format!("{name}.otio")), &otio_json);
    let track_count = tl.tracks.iter().filter(|t| !t.clips.is_empty()).count();
    let clip_count: usize = tl.tracks.iter().map(|t| t.clips.len()).sum();
    Ok(Json(serde_json::json!({
        "ok": true,
        "path": out.to_string_lossy(),
        "tracks": track_count,
        "clips": clip_count
    })))
}

#[derive(Deserialize)]
struct TranscodeExportReq {
    /// "prores" (.mov Apple ProRes 422 HQ for Premiere/DaVinci/FCP) | "webm" (VP9+Opus) | "wav" (48kHz audio) | "mp3" (192k audio)
    format: String,
    render_file: Option<String>,
}

async fn transcode_export_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<TranscodeExportReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let renders_dir = dir.join("renders");
    let source_mp4 = if let Some(rf) = req.render_file.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        // Only a bare filename inside renders/: never follow `..` or an absolute path.
        std::path::Path::new(rf).file_name().map(|f| renders_dir.join(f)).filter(|c| c.is_file())
    } else {
        let mut mp4s: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&renders_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file()
                    && p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("mp4")).unwrap_or(false)
                    && !p.file_name().and_then(|s| s.to_str()).unwrap_or("").starts_with('.')
                {
                    let mt = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                    mp4s.push((mt, p));
                }
            }
        }
        mp4s.sort_by(|a, b| b.0.cmp(&a.0));
        mp4s.into_iter().next().map(|(_, p)| p)
    }
    .ok_or_else(|| (StatusCode::BAD_REQUEST, "Render a video first before exporting other formats".to_string()))?;

    let stem = source_mp4
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("final");
    let fmt = req.format.trim().to_ascii_lowercase();
    let (out_name, ff_args): (String, Vec<&str>) = match fmt.as_str() {
        "prores" | "mov" => (
            format!("{stem}_prores.mov"),
            vec![
                "-c:v", "prores_ks", "-profile:v", "3", "-vendor", "apl0",
                "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le", "-ar", "48000",
            ],
        ),
        "webm" => (
            format!("{stem}.webm"),
            vec![
                "-c:v", "libvpx-vp9", "-crf", "30", "-b:v", "0", "-deadline", "realtime", "-cpu-used", "5",
                "-c:a", "libopus", "-b:a", "128k",
            ],
        ),
        "wav" => (
            format!("{stem}_audio.wav"),
            vec!["-vn", "-c:a", "pcm_s16le", "-ar", "48000", "-ac", "2"],
        ),
        "mp3" => (
            format!("{stem}_audio.mp3"),
            vec!["-vn", "-c:a", "libmp3lame", "-b:a", "192k", "-ar", "48000"],
        ),
        _ => return Err((StatusCode::BAD_REQUEST, format!("Unsupported export format '{fmt}'"))),
    };

    let out_path = renders_dir.join(&out_name);
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-i", source_mp4.to_string_lossy().as_ref()]);
    cmd.args(&ff_args);
    cmd.arg(out_path.to_string_lossy().as_ref());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd
        .output()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err((StatusCode::INTERNAL_SERVER_ERROR, err));
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "format": fmt,
        "filename": out_name,
        "path": out_path.to_string_lossy(),
        "url": format!("/media/{name}/renders/{out_name}")
    })))
}

#[derive(Deserialize)]
struct RenderSceneVideoReq {
    scene_id: String,
    html_path: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    fps: Option<u32>,
    duration_ms: Option<u64>,
    transparent: Option<bool>,
}

async fn render_scene_video_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<RenderSceneVideoReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let abs_dir = fs::canonicalize(&dir).unwrap_or(dir.clone());
    let rel_html = req
        .html_path
        .unwrap_or_else(|| format!("scenes/{}/index.html", req.scene_id));
    let html_abs = abs_dir.join(&rel_html);
    let payload = serde_json::json!({
        "scene_id": req.scene_id,
        "html_path": html_abs.to_string_lossy(),
        "width": req.width.unwrap_or(1080),
        "height": req.height.unwrap_or(1920),
        "fps": req.fps.unwrap_or(30),
        "duration_ms": req.duration_ms.unwrap_or(3000),
        "transparent": req.transparent.unwrap_or(true),
    });
    let key = ContentCache::compute_key("render_scene_video", "playwright", &payload);
    let sup = WorkerSupervisor::discover(&state.harness_root);
    let wreq = WorkerRequest {
        job_id: Uuid::new_v4().to_string(),
        stage: "render_scene_video".into(),
        provider: "playwright-scene-renderer".into(),
        project_dir: abs_dir.to_string_lossy().into_owned(),
        cache_key: key,
        payload,
    };
    let resp = sup
        .invoke_ts(&wreq)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !resp.ok {
        return Err((
            StatusCode::BAD_REQUEST,
            resp.error.unwrap_or_else(|| "Scene render failed".into()),
        ));
    }
    Ok(Json(resp.outputs))
}

/// Files in renders/ that aren't videos to watch: renders in progress, and the silent copies older
/// versions made for cutting out the speaker.
fn is_working_render(name: &str) -> bool {
    name.starts_with('.') || name.ends_with("_matte-base.mp4")
}

async fn render_master_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(mut req): Json<MasterRenderRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    // The director is still changing the edit, and a render holds files it needs to replace.
    if state.agent_runs.lock().await.get(&name).is_some_and(|r| r.finished_ms.is_none()) {
        return Err((StatusCode::CONFLICT, "The director is still working on this project. Render when it's finished.".into()));
    }
    let snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    // If edit_plan.json exists and request didn't override tracks, merge its B-roll/overlays/SFX!
    if let Some(plan) = MasterRenderRequest::load_edit_plan(&dir) {
        if req.broll_clips.is_empty() {
            req.broll_clips = plan.broll_clips;
        }
        if req.motion_overlays.is_empty() {
            req.motion_overlays = plan.motion_overlays;
        }
        if req.sfx_cues.is_empty() {
            req.sfx_cues = plan.sfx_cues;
        }
        if req.caption_suppress_ranges.is_empty() {
            req.caption_suppress_ranges = plan.caption_suppress_ranges;
        }
        req.caption_y = req.caption_y.or(plan.caption_y);
        if req.effects.is_empty() {
            req.effects = plan.effects;
        }
        if req.caption_style.is_none() {
            req.caption_style = plan.caption_style;
        }
        if req.color_grade.is_none() {
            req.color_grade = plan.color_grade;
        }
        if req.music_file.is_none() {
            req.music_file = plan.music_file;
        }
        if req.music_volume.is_none() {
            req.music_volume = plan.music_volume;
        }
        if !req.flip_horizontal && plan.flip_horizontal {
            req.flip_horizontal = true;
        }
        if (req.focus_x - 0.5).abs() < f64::EPSILON && (plan.focus_x - 0.5).abs() > f64::EPSILON {
            req.focus_x = plan.focus_x;
        }
        if (req.frame_scale - 1.0).abs() < f64::EPSILON
            && (plan.frame_scale - 1.0).abs() > f64::EPSILON
        {
            req.frame_scale = plan.frame_scale;
        }
        if (req.frame_y - 0.5).abs() < f64::EPSILON && (plan.frame_y - 0.5).abs() > f64::EPSILON {
            req.frame_y = plan.frame_y;
        }
        if req.frame_fit == "fill" && plan.frame_fit != "fill" {
            req.frame_fit = plan.frame_fit;
        }
    }
    let res = render_master_mp4(&dir, &snap.config, &snap.brand, snap.transcript.as_ref(), &req)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let url = format!("/media/{name}/renders/{}", res.filename);
    let mut val = serde_json::to_value(&res).unwrap_or_default();
    if let Some(obj) = val.as_object_mut() {
        obj.insert("url".into(), serde_json::Value::String(url));
    }
    Ok(Json(val))
}

#[derive(Deserialize)]
struct AutoProduceReq {
    source_file: String,
    #[serde(default = "default_tiktok_aspect")]
    aspect_ratio: String,
}

fn default_tiktok_aspect() -> String {
    "9:16".to_string()
}

/// 1-Click "Auto-Produce Viral TikTok":
/// 1. Runs local Parakeet ASR on the raw clip -> real word-level timestamps
/// 2. Cuts filler words ("um", "uh") & dead pauses (>700ms) with 30ms crossfades
/// 3. Auto-generates subtle dynamic punch-in zoom keyframes (viral talking-head pacing)
/// 4. Auto-reframes 1080p landscape -> 9:16 TikTok (1080x1920), burns karaoke .ass captions, masters to -14 LUFS
async fn auto_produce_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<AutoProduceReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let input = dir.join("raw").join(&req.source_file);
    if !input.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Source '{}' not found", req.source_file)));
    }

    // Step 1: Run local Parakeet ASR to extract clean word-level timestamps
    let sup = WorkerSupervisor::discover(&state.harness_root);
    let payload = serde_json::json!({
        "input": fs::canonicalize(&input).unwrap_or(input.clone()).to_string_lossy(),
        "options": snap.config.providers.asr.options
    });
    let key = ContentCache::compute_key("asr", "parakeet-onnx", &payload);
    let wreq = WorkerRequest {
        job_id: Uuid::new_v4().to_string(),
        stage: "asr".into(),
        provider: "parakeet-onnx".into(),
        project_dir: fs::canonicalize(&dir).unwrap_or(dir.clone()).to_string_lossy().into_owned(),
        cache_key: key,
        payload,
    };
    let asr_resp = sup
        .invoke_py("asr_worker.py", &wreq)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("ASR failed: {e}")))?;
    if !asr_resp.ok {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            asr_resp.error.unwrap_or_else(|| "ASR worker failed".into()),
        ));
    }

    // Step 2: Load words, auto-cut fillers, regenerate SRT + ASS
    let mut transcript = Transcript::load(&dir.join("words.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    transcript.annotate_fillers_and_silences(700);
    let mut fillers_cut = 0usize;
    for w in &mut transcript.words {
        // Keep expressive "hmm"/"ah" in one-click produce; they often carry tone.
        if w.is_filler && !vh_core::transcript::is_expressive_filler(&w.text) {
            w.cut = true;
            fillers_cut += 1;
        }
    }
    transcript
        .save(&dir.join("words.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let max_w = snap.config.providers.asr.options.max_words_per_caption;
    let _ = fs::write(dir.join("subtitles.srt"), transcript.to_srt(max_w));
    let _ = fs::write(
        dir.join("subtitles.ass"),
        transcript.to_ass(&snap.brand, 1080, 1920, max_w),
    );

    // Step 3: Auto-generate subtle dynamic talking-head punch-in zooms every ~10s
    let dur_ms = transcript.duration_ms.max(12_000);
    let mut auto_zooms = Vec::new();
    let mut t = 4_000u64;
    while t + 4_500 < dur_ms && auto_zooms.len() < 4 {
        auto_zooms.push(ZoomKeyframe {
            start_ms: t,
            end_ms: t + 4_000,
            cx: 0.5,
            cy: 0.38,
            scale: 1.18,
            easing: "ease-in-out".into(),
            label: Some("Talking-head punch-in".into()),
        });
        t += 10_000;
    }
    let zplan = ZoomPlan {
        source_file: req.source_file.clone(),
        keyframes: auto_zooms,
    };
    let _ = zplan.save(&dir.join("zoom_keyframes.json"));

    // Step 4: Render final 9:16 TikTok MP4 (merge edit_plan.json B-roll/overlays/SFX if present!)
    snap.transcript = Some(transcript.clone());
    let existing_plan = MasterRenderRequest::load_edit_plan(&dir);
    let mreq = MasterRenderRequest {
        source_file: req.source_file.clone(),
        aspect_ratio: req.aspect_ratio.clone(),
        trim_cuts: true,
        trim_silences_ms: existing_plan.as_ref().map(|p| p.trim_silences_ms).unwrap_or(vh_core::compositor::DEFAULT_SILENCE_TRIM_MS),
        pacing: existing_plan.as_ref().and_then(|p| p.pacing.clone()),
        energy: existing_plan.as_ref().and_then(|p| p.energy.clone()),
        burn_subtitles: true,
        apply_zooms: true,
        flip_horizontal: existing_plan.as_ref().map(|p| p.flip_horizontal).unwrap_or(false),
        caption_style: existing_plan.as_ref().and_then(|p| p.caption_style.clone()),
        // Ripple cuts are source time on this A-roll only.
        cuts: existing_plan
            .as_ref()
            .filter(|p| p.source_file == req.source_file)
            .map(|p| p.cuts.clone())
            .unwrap_or_default(),
        caption_suppress_ranges: existing_plan
            .as_ref()
            .map(|p| p.caption_suppress_ranges.clone())
            .unwrap_or_default(),
        caption_y: existing_plan.as_ref().and_then(|p| p.caption_y),
        broll_clips: existing_plan.as_ref().map(|p| p.broll_clips.clone()).unwrap_or_default(),
        motion_overlays: existing_plan.as_ref().map(|p| p.motion_overlays.clone()).unwrap_or_default(),
        sfx_cues: existing_plan.as_ref().map(|p| p.sfx_cues.clone()).unwrap_or_default(),
        effects: existing_plan.as_ref().map(|p| p.effects.clone()).unwrap_or_default(),
        color_grade: existing_plan.as_ref().and_then(|p| p.color_grade.clone()),
        lut_file: existing_plan.as_ref().and_then(|p| p.lut_file.clone()),
        music_file: existing_plan.as_ref().and_then(|p| p.music_file.clone()),
        music_volume: existing_plan.as_ref().and_then(|p| p.music_volume),
        focus_x: existing_plan.as_ref().map(|p| p.focus_x).unwrap_or(0.5),
        frame_scale: existing_plan.as_ref().map(|p| p.frame_scale).unwrap_or(1.0),
        frame_y: existing_plan.as_ref().map(|p| p.frame_y).unwrap_or(0.5),
        frame_fit: existing_plan
            .as_ref()
            .map(|p| p.frame_fit.clone())
            .unwrap_or_else(|| "fill".into()),
        output_name: None,
        draft: false,
    };
    let res = render_master_mp4(&dir, &snap.config, &snap.brand, Some(&transcript), &mreq)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let url = format!("/media/{name}/renders/{}", res.filename);
    Ok(Json(serde_json::json!({
        "ok": true,
        "filename": res.filename,
        "url": url,
        "width": res.width,
        "height": res.height,
        "words": transcript.words.len(),
        "fillers_cut": fillers_cut,
        "applied_zooms": res.applied_zooms,
        "burned_subtitles": res.burned_subtitles,
        "normalized_lufs": res.normalized_lufs
    })))
}

const MAX_RANGE_CHUNK: u64 = 4 * 1024 * 1024; // 4 MiB max per 206 Partial Content chunk
const INLINE_READ_LIMIT: u64 = 16 * 1024 * 1024; // 16 MiB max for direct non-Range GET read

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        "srt" | "ass" | "vtt" | "txt" | "tsx" | "py" | "md" => "text/plain; charset=utf-8",
        "json" | "otio" => "application/json",
        _ => "application/octet-stream",
    }
}

/// Parse an HTTP `Range` header value (e.g. `bytes=0-`, `bytes=100-199`, `bytes=-50`)
/// against `file_len`. Returns `Some((start, end))` inclusive byte offsets, or `None`
/// if malformed or unsatisfiable (caller returns `416 Range Not Satisfiable`).
fn parse_byte_range(range_header: &str, file_len: u64) -> Option<(u64, u64)> {
    if file_len == 0 {
        return None;
    }
    let trimmed = range_header.trim();
    let prefix = trimmed.get(..6)?;
    if !prefix.eq_ignore_ascii_case("bytes=") {
        return None;
    }
    let first_spec = trimmed[6..].split(',').next()?.trim();
    let (start_str, end_str) = first_spec.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        // Suffix byte range: `bytes=-N` -> last N bytes
        if end_str.is_empty() {
            return None;
        }
        let suffix: u64 = end_str.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = file_len.saturating_sub(suffix);
        return Some((start, file_len - 1));
    }

    let start: u64 = start_str.parse().ok()?;
    if start >= file_len {
        return None;
    }

    if end_str.is_empty() {
        // Open-ended range: `bytes=start-`
        return Some((start, file_len - 1));
    }

    let raw_end: u64 = end_str.parse().ok()?;
    if raw_end < start {
        return None;
    }
    let end = raw_end.min(file_len - 1);
    Some((start, end))
}

async fn serve_file_with_range(target: &Path, headers: &HeaderMap, method: &Method) -> Response {
    let meta = match tokio::fs::metadata(target).await {
        Ok(m) if m.is_file() => m,
        _ => return (StatusCode::NOT_FOUND, "File not found").into_response(),
    };
    let file_len = meta.len();
    let mime = mime_for_path(target);

    if let Some(range_val) = headers.get(header::RANGE) {
        let range_str = match range_val.to_str() {
            Ok(s) => s,
            Err(_) => {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{file_len}"))
                    .header(header::ACCEPT_RANGES, "bytes")
                    .body(Body::empty())
                    .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
            }
        };
        let Some((start, raw_end)) = parse_byte_range(range_str, file_len) else {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{file_len}"))
                .header(header::ACCEPT_RANGES, "bytes")
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
        };

        // Cap each 206 window cleanly to 4 MiB so large MP4 playback & scrubbing is instantaneous
        // without ever loading a 400MB file into RAM.
        let end = raw_end
            .min(start.saturating_add(MAX_RANGE_CHUNK - 1))
            .min(file_len - 1);
        let chunk_len = end - start + 1;

        if *method == Method::HEAD {
            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{file_len}"))
                .header(header::CONTENT_LENGTH, chunk_len.to_string())
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }

        let mut file = match tokio::fs::File::open(target).await {
            Ok(f) => f,
            Err(_) => return (StatusCode::NOT_FOUND, "File not found").into_response(),
        };
        if let Err(e) = file.seek(SeekFrom::Start(start)).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("Seek error: {e}")).into_response();
        }
        let mut buf = Vec::with_capacity(chunk_len as usize);
        if let Err(e) = file.take(chunk_len).read_to_end(&mut buf).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("Read error: {e}")).into_response();
        }
        if buf.is_empty() {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{file_len}"))
                .header(header::ACCEPT_RANGES, "bytes")
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
        }
        let actual_len = buf.len() as u64;
        let actual_end = start + actual_len - 1;

        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{actual_end}/{file_len}"),
            )
            .header(header::CONTENT_LENGTH, actual_len.to_string())
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(buf))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    // No Range header
    if *method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_LENGTH, file_len.to_string())
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    if file_len <= INLINE_READ_LIMIT {
        match tokio::fs::read(target).await {
            Ok(bytes) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_LENGTH, bytes.len().to_string())
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            Err(_) => (StatusCode::NOT_FOUND, "File not found").into_response(),
        }
    } else {
        // Stream large files asynchronously via tower-http ServeFile without buffering in RAM.
        let req = axum::http::Request::builder()
            .method(Method::GET)
            .uri("/")
            .body(Body::empty())
            .unwrap();
        match ServeFile::new(target).try_call(req).await {
            Ok(mut resp) => {
                resp.headers_mut()
                    .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                resp.headers_mut()
                    .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
                resp.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                resp.into_response()
            }
            Err(_) => (StatusCode::NOT_FOUND, "File not found").into_response(),
        }
    }
}

async fn serve_media(
    State(state): State<Arc<AppState>>,
    AxumPath((name, rel)): AxumPath<(String, String)>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if name.contains("..") || name.contains('/') || name.contains('\\') || rel.contains("..") {
        return (StatusCode::BAD_REQUEST, "Invalid path").into_response();
    }
    let target = state.projects_dir.join(&name).join(&rel);
    serve_file_with_range(&target, &headers, &method).await
}

async fn get_edit_plan_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    if let Some(plan) = MasterRenderRequest::load_edit_plan(&dir) {
        return Ok(Json(serde_json::to_value(plan).unwrap_or_default()));
    }
    // Sensible default plan picking the first raw video clip if present
    let mut default_source = String::new();
    if let Ok(entries) = fs::read_dir(dir.join("raw")) {
        let mut vids: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .filter(|f| {
                let low = f.to_lowercase();
                low.ends_with(".mp4")
                    || low.ends_with(".mov")
                    || low.ends_with(".webm")
                    || low.ends_with(".mkv")
            })
            .collect();
        vids.sort();
        if let Some(first) = vids.into_iter().next() {
            default_source = first;
        }
    }
    let default_plan = MasterRenderRequest {
        source_file: default_source,
        aspect_ratio: "9:16".into(),
        trim_cuts: true,
        trim_silences_ms: vh_core::compositor::DEFAULT_SILENCE_TRIM_MS,
        pacing: None,
        energy: None,
        burn_subtitles: true,
        apply_zooms: true,
        flip_horizontal: false,
        caption_style: None,
        cuts: vec![],
        caption_suppress_ranges: vec![],
        caption_y: None,
        broll_clips: vec![],
        motion_overlays: vec![],
        sfx_cues: vec![],
        effects: vec![],
        color_grade: None,
        lut_file: None,
        music_file: None,
        music_volume: Some(0.16),
        focus_x: 0.5,
        frame_scale: 1.0,
        frame_y: 0.5,
        frame_fit: "fill".into(),
        output_name: None,
        draft: false,
    };
    Ok(Json(serde_json::to_value(default_plan).unwrap_or_default()))
}

async fn save_edit_plan_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(raw): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let has_cuts_key = raw.get("cuts").is_some();
    let mut plan: MasterRenderRequest =
        serde_json::from_value(raw).map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()))?;
    // A client that doesn't know about ripple cuts must not drop them: everything after a cut
    // was already moved earlier, so losing the cut would put the picture out of step.
    if !has_cuts_key {
        if let Some(prev) = MasterRenderRequest::load_edit_plan(&dir).filter(|p| p.source_file == plan.source_file) {
            plan.cuts = prev.cuts;
        }
    }
    plan.save_edit_plan(&dir)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "edit_plan": plan })))
}

#[derive(Deserialize)]
struct WaveformQuery {
    file: Option<String>,
    bars: Option<usize>,
}

/// Real audio amplitude waveform (0..100 per bar) computed fast via FFmpeg 8kHz mono PCM.
async fn get_waveform_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<WaveformQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let bar_count = q.bars.unwrap_or(112).clamp(24, 240);
    let raw_file = q
        .file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            MasterRenderRequest::load_edit_plan(&dir)
                .map(|p| p.source_file)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    let resolved = if !raw_file.is_empty() {
        [
            dir.join(&raw_file),
            dir.join("raw").join(&raw_file),
            dir.join("audio").join(&raw_file),
            dir.join("renders").join(&raw_file),
        ]
        .into_iter()
        .find(|p| p.is_file())
    } else {
        None
    };

    let Some(path) = resolved else {
        return Ok(Json(serde_json::json!({ "ok": false, "bars": [] })));
    };

    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-v",
        "error",
        "-i",
        path.to_string_lossy().as_ref(),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "4000",
        "-f",
        "s16le",
        "-",
    ]);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd
        .output()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let bytes = &out.stdout;
    let total_samples = bytes.len() / 2;
    if total_samples == 0 {
        return Ok(Json(serde_json::json!({ "ok": false, "bars": [] })));
    }

    let chunk = (total_samples / bar_count).max(1);
    let mut rms_vals: Vec<f64> = Vec::with_capacity(bar_count);
    for b in 0..bar_count {
        let s0 = b * chunk;
        let s1 = ((b + 1) * chunk).min(total_samples);
        if s0 >= total_samples {
            rms_vals.push(0.0);
            continue;
        }
        let mut sum_sq = 0.0f64;
        let mut cnt = 0usize;
        for idx in s0..s1 {
            let lo = bytes[idx * 2];
            let hi = bytes[idx * 2 + 1];
            let sample = i16::from_le_bytes([lo, hi]) as f64 / 32768.0;
            sum_sq += sample * sample;
            cnt += 1;
        }
        rms_vals.push(if cnt > 0 { (sum_sq / cnt as f64).sqrt() } else { 0.0 });
    }
    let peak = rms_vals.iter().cloned().fold(1e-6_f64, f64::max);
    let bars: Vec<u8> = rms_vals
        .into_iter()
        .map(|v| ((v / peak).powf(0.65) * 90.0 + 8.0).clamp(6.0, 98.0).round() as u8)
        .collect();

    Ok(Json(serde_json::json!({
        "ok": true,
        "file": raw_file,
        "bars": bars
    })))
}

async fn list_edit_versions_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let ver_dir = dir.join("versions");
    let mut rows: Vec<(u64, serde_json::Value)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&ver_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(num_str) = fname
                .strip_prefix("edit_plan_v")
                .and_then(|s| s.strip_suffix(".json"))
            else {
                continue;
            };
            let Ok(num) = num_str.parse::<u64>() else {
                continue;
            };
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let ep = val.get("edit_plan").unwrap_or(&val);
                    rows.push((
                        num,
                        serde_json::json!({
                            "version": format!("v{num}"),
                            "saved_at_unix": val.get("saved_at_unix").and_then(|v| v.as_u64()).unwrap_or(0),
                            "note": val.get("note").and_then(|v| v.as_str()).unwrap_or(""),
                            "broll_clips": ep.get("broll_clips").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                            "overlays": ep.get("motion_overlays").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                            "sfx_cues": ep.get("sfx_cues").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                            "zooms": val.get("zoom_keyframes").and_then(|z| z.get("keyframes")).and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                            "cut_words": val.get("cut_word_ids").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                            "render_file": val.get("render_file").and_then(|v| v.as_str()),
                            "music_volume": ep.get("music_volume")
                        }),
                    ));
                }
            }
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    let versions: Vec<_> = rows.into_iter().map(|(_, v)| v).collect();
    Ok(Json(serde_json::json!({ "versions": versions })))
}

async fn restore_edit_version_api(
    State(state): State<Arc<AppState>>,
    AxumPath((name, ver)): AxumPath<(String, String)>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let plan = vh_core::ripple::restore_version(&dir, &ver).map_err(|e| match e {
        vh_core::VhError::NotFound(m) => (StatusCode::NOT_FOUND, m),
        other => (StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
    })?;
    Ok(Json(serde_json::json!({ "ok": true, "restored": ver, "edit_plan": plan })))
}

#[derive(Deserialize)]
struct RippleRange {
    start_ms: u64,
    end_ms: u64,
}

#[derive(Deserialize)]
struct RippleReq {
    ranges: Vec<RippleRange>,
    #[serde(default)]
    dry_run: bool,
}

/// Ripple delete from the timeline: remove output-time ranges and pull everything after them in.
async fn ripple_cut_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<RippleReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let plan = MasterRenderRequest::load_edit_plan(&dir)
        .ok_or_else(|| (StatusCode::NOT_FOUND, "This project has no edit yet".to_string()))?;
    let source_ms = vh_core::compositor::media_duration_ms(&dir.join("raw").join(&plan.source_file))
        .await
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Can't read the A-roll raw/{}", plan.source_file)))?;
    let transcript = load_project(&dir).ok().and_then(|s| s.transcript);
    let ranges: Vec<(u64, u64)> = req.ranges.iter().map(|r| (r.start_ms, r.end_ms)).collect();
    let out = vh_core::ripple::ripple_cut_project(&dir, transcript.as_ref(), source_ms, &ranges, req.dry_run)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "result": out })))
}

#[derive(Deserialize)]
struct RemixAudioReq {
    render_file: Option<String>,
    music_volume: Option<f64>,
    voice_gain_db: Option<f64>,
    mute_music: Option<bool>,
}

/// Fast (~2s) `-c:v copy` audio-only remix on top of the latest rendered MP4 (zero video re-encoding, zero AI tokens).
async fn remix_audio_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<RemixAudioReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let mut plan = MasterRenderRequest::load_edit_plan(&dir).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "No edit_plan.json found for this project".to_string(),
        )
    })?;

    // Find target rendered MP4
    let renders_dir = dir.join("renders");
    let target_mp4 = if let Some(rf) = req.render_file.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        // Only a bare filename inside renders/: never follow `..` or an absolute path.
        std::path::Path::new(rf).file_name().map(|f| renders_dir.join(f)).filter(|c| c.is_file())
    } else {
        let mut mp4s: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&renders_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file()
                    && p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("mp4")).unwrap_or(false)
                    && !p.file_name().and_then(|s| s.to_str()).unwrap_or("").starts_with('.')
                {
                    let mt = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                    mp4s.push((mt, p));
                }
            }
        }
        mp4s.sort_by(|a, b| b.0.cmp(&a.0));
        mp4s.into_iter().next().map(|(_, p)| p)
    }
    .ok_or_else(|| (StatusCode::BAD_REQUEST, "No rendered MP4 found in renders/ to remix".to_string()))?;

    let voice_path = [
        dir.join(&plan.source_file),
        dir.join("raw").join(&plan.source_file),
        dir.join("audio").join(&plan.source_file),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .unwrap_or_else(|| target_mp4.clone());

    let mute_music = req.mute_music.unwrap_or(false);
    let mvol = req
        .music_volume
        .unwrap_or_else(|| plan.music_volume.unwrap_or(0.16))
        .clamp(0.0, 0.65);
    let voice_db = req.voice_gain_db.unwrap_or(0.0).clamp(-18.0, 18.0);

    let music_path = if !mute_music && mvol > 0.001 {
        plan.music_file.as_deref().and_then(|mf| {
            let p = std::path::Path::new(mf);
            if p.is_absolute() && p.is_file() {
                Some(p.to_path_buf())
            } else {
                [
                    dir.join(mf),
                    dir.join("assets").join("music").join(mf),
                    state.harness_root.join("assets").join("music").join(mf),
                    state.harness_root.join(mf),
                ]
                .into_iter()
                .find(|c| c.is_file())
            }
        })
    } else {
        None
    };

    let fname = target_mp4
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("final.mp4")
        .to_string();
    let tmp_out = renders_dir.join(format!(".remix_{fname}"));
    let _ = fs::remove_file(&tmp_out);

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-i".into(),
        target_mp4.to_string_lossy().into_owned(),
        "-i".into(),
        voice_path.to_string_lossy().into_owned(),
    ];

    let filter = if let Some(mp) = &music_path {
        args.push("-stream_loop".into());
        args.push("-1".into());
        args.push("-i".into());
        args.push(mp.to_string_lossy().into_owned());
        format!(
            "[1:a]aresample=48000,aformat=channel_layouts=stereo,volume={voice_db:.1}dB,asplit=2[vmain][vsc];\
             [2:a]aresample=48000,aformat=channel_layouts=stereo,equalizer=f=2200:t=q:w=1.2:g=-3,volume={mvol:.3}[mbed];\
             [mbed][vsc]sidechaincompress=threshold=0.035:ratio=6:attack=20:release=280[mduck];\
             [vmain][mduck]amix=inputs=2:duration=first:dropout_transition=2:normalize=0,alimiter=limit=0.92[aout]"
        )
    } else {
        format!(
            "[1:a]aresample=48000,aformat=channel_layouts=stereo,volume={voice_db:.1}dB,alimiter=limit=0.92[aout]"
        )
    };

    args.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "[aout]".into(),
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-shortest".into(),
        "-movflags".into(),
        "+faststart".into(),
        tmp_out.to_string_lossy().into_owned(),
    ]);

    let mut cmd = Command::new("ffmpeg");
    cmd.args(&args);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd
        .output()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !out.status.success() {
        let _ = fs::remove_file(&tmp_out);
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err((StatusCode::INTERNAL_SERVER_ERROR, err));
    }

    let _ = fs::remove_file(&target_mp4);
    fs::rename(&tmp_out, &target_mp4)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Persist updated music volume back into edit_plan.json so future renders match!
    plan.music_volume = Some(if mute_music { 0.0 } else { mvol });
    let _ = plan.save_edit_plan(&dir);

    let url = format!("/media/{name}/renders/{fname}");
    Ok(Json(serde_json::json!({
        "ok": true,
        "filename": fname,
        "url": url,
        "music_volume": plan.music_volume,
        "voice_gain_db": voice_db
    })))
}

fn scan_audio_dir(dir: &std::path::Path, url_prefix: &str) -> Vec<serde_json::Value> {
    let mut items: Vec<(String, String, u64)> = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !matches!(ext.as_str(), "wav" | "mp3" | "ogg" | "m4a") {
                continue;
            }
            if let (Some(fname), Some(stem)) = (
                path.file_name().and_then(|s| s.to_str()),
                path.file_stem().and_then(|s| s.to_str()),
            ) {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                items.push((stem.to_string(), fname.to_string(), size));
            }
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items
        .into_iter()
        .map(|(name, filename, size_bytes)| {
            serde_json::json!({
                "name": name,
                "filename": filename,
                "url": format!("{url_prefix}/{filename}"),
                "size_bytes": size_bytes
            })
        })
        .collect()
}

async fn get_audio_library_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let assets_dir = state.harness_root.join("assets");
    let sfx = scan_audio_dir(&assets_dir.join("sfx"), "/assets/sfx");
    let music = scan_audio_dir(&assets_dir.join("music"), "/assets/music");
    Json(serde_json::json!({
        "sfx": sfx,
        "music": music
    }))
}

async fn fetch_audio_library_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<FetchAudioReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let kind = if req.kind.eq_ignore_ascii_case("music") {
        "music"
    } else {
        "sfx"
    };
    let out_dir = state.harness_root.join("assets").join(kind);
    fs::create_dir_all(&out_dir)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let py_venv_win = state
        .harness_root
        .join("workers")
        .join("py")
        .join(".venv")
        .join("Scripts")
        .join("python.exe");
    let py_venv_unix = state
        .harness_root
        .join("workers")
        .join("py")
        .join(".venv")
        .join("bin")
        .join("python");
    let py_bin = if py_venv_win.exists() {
        py_venv_win.to_string_lossy().into_owned()
    } else if py_venv_unix.exists() {
        py_venv_unix.to_string_lossy().into_owned()
    } else if cfg!(windows) {
        "python".to_string()
    } else {
        "python3".to_string()
    };

    let script = state
        .harness_root
        .join("workers")
        .join("py")
        .join("sfx_fetcher.py");
    if !script.exists() {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("sfx_fetcher.py not found at {}", script.display()),
        ));
    }

    let output = Command::new(&py_bin)
        .args([
            script.to_string_lossy().as_ref(),
            "download",
            req.query.trim(),
            "--name",
            req.name.trim(),
            "--kind",
            kind,
            "--out",
            out_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to spawn sfx_fetcher: {e}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let mut parsed: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_else(|_| {
        serde_json::json!({
            "ok": output.status.success(),
            "raw_stdout": stdout,
            "error": if stderr.is_empty() { "sfx_fetcher failed".to_string() } else { stderr.clone() }
        })
    });

    if !output.status.success() || !parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| if stderr.is_empty() { stdout } else { stderr });
        return Err((StatusCode::BAD_REQUEST, msg));
    }

    if let Some(obj) = parsed.as_object_mut() {
        if let Some(fname) = obj.get("filename").and_then(|v| v.as_str()).map(String::from) {
            obj.insert(
                "url".into(),
                serde_json::Value::String(format!("/assets/{kind}/{fname}")),
            );
        }
        obj.insert("kind".into(), serde_json::Value::String(kind.to_string()));
    }

    Ok(Json(parsed))
}

fn humanize_skill_title(slug: &str) -> String {
    slug.split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_skills_catalog_json(harness_root: &Path) -> serde_json::Value {
    let catalog_path = harness_root.join("skills").join("style_catalog.json");
    let mut root_obj = fs::read_to_string(&catalog_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let mut styles = root_obj
        .remove("styles")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();

    let mut known: std::collections::HashSet<String> = std::collections::HashSet::new();
    for item in &styles {
        if let Some(sk) = item.get("skill").and_then(|v| v.as_str()) {
            known.insert(sk.to_ascii_lowercase());
        }
        if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
            known.insert(id.to_ascii_lowercase());
        }
    }

    let discovered = discover_skills(harness_root);
    for sk in &discovered {
        let lower = sk.name.to_ascii_lowercase();
        if known.contains(&lower) {
            continue;
        }
        known.insert(lower);
        styles.push(serde_json::json!({
            "id": sk.name,
            "name": humanize_skill_title(&sk.name),
            "tagline": sk.summary,
            "skill": sk.name,
            "category": "custom",
            "formats": ["9:16", "16:9"],
            "palette": ["#111827", "#F8FAFC", "#6366F1", "#34D399"],
            "badge": if sk.kind == "dir" { "Drop-In" } else { "Skill" },
            "kind": sk.kind,
            "has_scripts": sk.has_scripts,
            "has_assets": sk.has_assets,
            "discovered": true,
            "prompt_hint": format!(
                "Use the {} skill (load via read_skill) to direct and produce this project.",
                sk.name
            )
        }));
    }

    root_obj.insert("styles".into(), serde_json::Value::Array(styles));
    root_obj.insert(
        "skills".into(),
        serde_json::to_value(&discovered).unwrap_or_else(|_| serde_json::json!([])),
    );
    serde_json::Value::Object(root_obj)
}

async fn get_skills_catalog_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(build_skills_catalog_json(&state.harness_root))
}

#[derive(Deserialize)]
struct WorkspaceSettingsReq {
    #[serde(default)]
    share_brand_kit: Option<bool>,
    #[serde(default)]
    all_claude_tools: Option<bool>,
    #[serde(default)]
    folders: Option<Vec<String>>,
}

fn workspace_settings_json(root: &Path) -> serde_json::Value {
    serde_json::json!({
        "share_brand_kit": vh_core::workspace::brand_kit_shared(root),
        "all_claude_tools": vh_core::workspace::all_claude_tools(root),
        "folders": vh_core::workspace::read_workspace_folders(root),
    })
}

async fn get_workspace_settings_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(workspace_settings_json(&state.harness_root))
}

async fn save_workspace_settings_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<WorkspaceSettingsReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if let Some(shared) = req.share_brand_kit {
        vh_core::workspace::set_brand_kit_shared(&state.harness_root, shared)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    if let Some(on) = req.all_claude_tools {
        vh_core::workspace::set_all_claude_tools(&state.harness_root, on)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    if let Some(folders) = req.folders {
        vh_core::workspace::save_workspace_folders(&state.harness_root, &folders)
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    }
    Ok(Json(workspace_settings_json(&state.harness_root)))
}

async fn get_integrations_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let managed: Vec<McpIntegrationSummary> = read_integrations(&state.harness_root)
        .iter()
        .map(McpIntegrationSummary::from)
        .collect();
    let detected = detect_external_mcp_servers(&state.harness_root);
    Json(serde_json::json!({ "managed": managed, "detected": detected }))
}

async fn save_integration_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<McpIntegration>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let saved = upsert_integration(&state.harness_root, req)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "integration": McpIntegrationSummary::from(&saved) })))
}

async fn delete_integration_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let removed = remove_integration(&state.harness_root, &name)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !removed {
        return Err((StatusCode::NOT_FOUND, format!("Integration '{name}' not found")));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn get_brand_memory_api(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let mem = read_brand_memory(&state.harness_root);
    Json(serde_json::to_value(mem).unwrap_or_else(|_| {
        serde_json::json!({ "brand": {}, "notes": "", "blacklist": "" })
    }))
}

async fn save_brand_memory_api(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SaveBrandMemoryReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let updated = save_brand_memory(&state.harness_root, &req)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "brand": updated.brand,
        "notes": updated.notes,
        "blacklist": updated.blacklist
    })))
}

async fn project_tts_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<ProjectTtsReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let trimmed_text = req.text.trim();
    if trimmed_text.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Text cannot be empty".into()));
    }
    let dir = state.projects_dir.join(&name);
    if !dir.exists() {
        return Err((StatusCode::NOT_FOUND, format!("Project '{name}' not found")));
    }
    let abs_dir = fs::canonicalize(&dir).unwrap_or(dir.clone());
    let raw_dir = abs_dir.join("raw");
    fs::create_dir_all(&raw_dir)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let ts = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let fname = match req
        .filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let safe: String = raw
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if safe.to_ascii_lowercase().ends_with(".wav") {
                safe
            } else {
                format!("{safe}.wav")
            }
        }
        None => format!("vo_{ts}.wav"),
    };

    let out_wav = raw_dir.join(&fname);
    let write_words = req.write_words.unwrap_or(true);
    let mut py_args = vec![
        "--text".to_string(),
        trimmed_text.to_string(),
        "--out-wav".to_string(),
        strip_win_prefix(&out_wav),
    ];
    if write_words {
        py_args.push("--out-words".into());
        py_args.push(strip_win_prefix(&abs_dir.join("words.json")));
    }
    if let Some(voice) = req
        .voice
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        py_args.push("--voice".into());
        py_args.push(voice.to_string());
    }
    if let Some(speed) = req.speed {
        py_args.push("--speed".into());
        py_args.push(format!("{speed:.3}"));
    }
    if req.align_asr.unwrap_or(false) {
        py_args.push("--align-asr".into());
    }

    let mut parsed =
        run_python_json_script(&state.harness_root, "tts_kokoro.py", &py_args, Some(&abs_dir))
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if !parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(true) {
        let msg = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("TTS generation failed")
            .to_string();
        return Err((StatusCode::BAD_REQUEST, msg));
    }

    if write_words {
        sync_project_subtitles(&dir);
    }

    if let Some(obj) = parsed.as_object_mut() {
        obj.insert("filename".into(), serde_json::Value::String(fname.clone()));
        obj.insert(
            "url".into(),
            serde_json::Value::String(format!("/media/{name}/raw/{fname}")),
        );
    }
    Ok(Json(parsed))
}

async fn serve_asset(
    State(state): State<Arc<AppState>>,
    AxumPath(path): AxumPath<String>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if path.contains("..") || path.starts_with('/') || path.starts_with('\\') {
        return (StatusCode::BAD_REQUEST, "Invalid asset path").into_response();
    }
    let target = state.harness_root.join("assets").join(&path);
    serve_file_with_range(&target, &headers, &method).await
}

#[derive(Deserialize)]
struct RestoreWordCutsReq {
    cut_word_ids: Vec<String>,
}

async fn replace_zooms_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(plan): Json<ZoomPlan>,
) -> Result<Json<ZoomPlan>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    plan.save(&dir.join("zoom_keyframes.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(plan))
}

async fn restore_word_cuts_api(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<RestoreWordCutsReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let dir = state.projects_dir.join(&name);
    let mut snap = load_project(&dir).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
    let Some(mut t) = snap.transcript.take() else {
        return Ok(Json(serde_json::json!({ "ok": true })));
    };
    let cut_set: std::collections::HashSet<&str> =
        req.cut_word_ids.iter().map(String::as_str).collect();
    for w in &mut t.words {
        w.cut = cut_set.contains(w.id.as_str());
    }
    t.save(&dir.join("words.json"))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let max_w = snap.config.providers.asr.options.max_words_per_caption;
    let _ = fs::write(dir.join("subtitles.srt"), t.to_srt(max_w));
    let _ = fs::write(dir.join("subtitles.ass"), t.to_ass(&snap.brand, 1080, 1920, max_w));
    Ok(Json(serde_json::to_value(t).unwrap_or_default()))
}

#[cfg(test)]
mod tests {

    #[test]
    fn run_metrics_aggregates_window_and_skips_bad_lines() {
        let log = [
            r#"{"ts_ms":500,"op":"render_composite","draft":false,"elapsed_ms":9000,"output":"renders/old.mp4"}"#,
            r#"{"ts_ms":1000,"op":"render_composite","draft":false,"elapsed_ms":120000,"output":"renders/a.mp4"}"#,
            r#"{"ts_ms":2000,"op":"render_composite","draft":true,"elapsed_ms":30000,"output":"renders/d.mp4"}"#,
            "not json at all",
            r#"{"ts_ms":2500,"op":"preview_frames","draft":true,"elapsed_ms":1500}"#,
            r#"{"ts_ms":2600,"op":"preview_frames","elapsed_ms":2500}"#,
            r#"{"ts_ms":2700,"op":"matte_base","elapsed_ms":4000}"#,
            r#"{"ts_ms":2800,"op":"scene","elapsed_ms":700}"#,
            r#"{"ts_ms":2900,"op":"mystery","elapsed_ms":99}"#,
            r#"{"op":"scene","elapsed_ms":5}"#,
            r#"{"ts_ms":5900,"op":"scene","elapsed_ms":300}"#,
            r#"{"ts_ms":6001,"op":"scene","elapsed_ms":1}"#,
            r#"{"ts_ms":3000,"op":"render_comp"#,
        ]
        .join("\n");
        let usage = AgentUsage {
            input_tokens: Some(1000),
            output_tokens: Some(200),
            cache_read_tokens: None,
            cache_write_tokens: Some(50),
            total_cost_usd: Some(0.42),
        };
        let m = compute_run_metrics(&log, 1000, 4000, "claude", Some("opus"), Some(&usage), true, false);
        assert_eq!(m.duration_ms, 3000);
        assert_eq!((m.renders.full.count, m.renders.full.ms), (1, 120000));
        assert_eq!((m.renders.draft.count, m.renders.draft.ms), (1, 30000));
        assert_eq!((m.renders.preview.count, m.renders.preview.ms), (2, 4000));
        assert_eq!((m.renders.matte_base.count, m.renders.matte_base.ms), (1, 4000));
        assert_eq!((m.renders.scene.count, m.renders.scene.ms), (2, 1000));
        assert_eq!(m.render_ms_total, 159000);
        assert_eq!(m.cost_usd, Some(0.42));
        let t = m.tokens.unwrap();
        assert_eq!((t.input, t.output, t.cache_read, t.cache_write), (Some(1000), Some(200), None, Some(50)));
        let empty = compute_run_metrics("", 0, 10, "codex", None, None, false, true);
        assert!(empty.tokens.is_none() && empty.cost_usd.is_none() && empty.cancelled);
        assert_eq!(empty.render_ms_total, 0);
    }
    use super::*;
    use axum::body::to_bytes;

    #[test]
    fn run_outputs_lists_finished_files_from_this_run_only() {
        let dir = std::env::temp_dir().join(format!("vh_outputs_{}", epoch_ms()));
        let renders = dir.join("renders");
        fs::create_dir_all(renders.join("carousel")).unwrap();
        for f in ["final_a.mp4", "final_a_draft.mp4", "final_a_matte-base.mp4", "subtitles.srt", "carousel/01.png"] {
            fs::write(renders.join(f), b"x").unwrap();
        }
        let now = epoch_ms();
        let paths: Vec<String> = run_outputs(&dir, now - 60_000, now).into_iter().map(|o| o.path).collect();
        assert_eq!(paths.len(), 3, "{paths:?}");
        assert!(paths.contains(&"renders/final_a.mp4".to_string()));
        assert!(paths.contains(&"renders/carousel/01.png".to_string()));
        assert_eq!(paths[2], "renders/final_a_draft.mp4");
        assert!(run_outputs(&dir, now + 60_000, now + 90_000).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_byte_range_valid_and_invalid() {
        // Open-ended range
        assert_eq!(parse_byte_range("bytes=0-", 1000), Some((0, 999)));
        assert_eq!(parse_byte_range("bytes=250-", 1000), Some((250, 999)));
        assert_eq!(parse_byte_range("bytes=999-", 1000), Some((999, 999)));

        // Explicit range (including clamping end past EOF)
        assert_eq!(parse_byte_range("bytes=100-199", 1000), Some((100, 199)));
        assert_eq!(parse_byte_range("bytes=100-5000", 1000), Some((100, 999)));
        assert_eq!(parse_byte_range("bytes=0-0", 1000), Some((0, 0)));
        assert_eq!(parse_byte_range("BYTES=10-20", 1000), Some((10, 20)));

        // Suffix range
        assert_eq!(parse_byte_range("bytes=-50", 1000), Some((950, 999)));
        assert_eq!(parse_byte_range("bytes=-5000", 1000), Some((0, 999)));
        assert_eq!(parse_byte_range("bytes=-1", 1000), Some((999, 999)));

        // Invalid / unsatisfiable ranges
        assert_eq!(parse_byte_range("bytes=1000-", 1000), None);
        assert_eq!(parse_byte_range("bytes=1500-2000", 1000), None);
        assert_eq!(parse_byte_range("bytes=200-100", 1000), None);
        assert_eq!(parse_byte_range("bytes=-0", 1000), None);
        assert_eq!(parse_byte_range("bytes=-", 1000), None);
        assert_eq!(parse_byte_range("bytes=abc-def", 1000), None);
        assert_eq!(parse_byte_range("items=0-10", 1000), None);
        assert_eq!(parse_byte_range("bytes=0-", 0), None);
    }

    #[tokio::test]
    async fn test_serve_file_with_range_get_head_and_416() {
        let tmp_dir = std::env::temp_dir().join(format!("zeiko_range_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let sample_path = tmp_dir.join("clip.mp4");
        let payload: Vec<u8> = (0..1024u32).map(|i| (i % 251) as u8).collect();
        fs::write(&sample_path, &payload).unwrap();

        // 1. HEAD without Range -> 200 OK, Content-Length=1024, Accept-Ranges=bytes, empty body
        let resp = serve_file_with_range(&sample_path, &HeaderMap::new(), &Method::HEAD).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
        assert_eq!(resp.headers().get(header::CONTENT_LENGTH).unwrap(), "1024");
        assert_eq!(resp.headers().get(header::CONTENT_TYPE).unwrap(), "video/mp4");
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert!(body.is_empty());

        // 2. GET with explicit Range: bytes=100-199 -> 206 Partial Content
        let mut hdrs = HeaderMap::new();
        hdrs.insert(header::RANGE, HeaderValue::from_static("bytes=100-199"));
        let resp = serve_file_with_range(&sample_path, &hdrs, &Method::GET).await;
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp.headers().get(header::CONTENT_RANGE).unwrap(), "bytes 100-199/1024");
        assert_eq!(resp.headers().get(header::CONTENT_LENGTH).unwrap(), "100");
        assert_eq!(resp.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&body[..], &payload[100..200]);

        // 3. GET with suffix Range: bytes=-50 -> 206 Partial Content
        let mut hdrs = HeaderMap::new();
        hdrs.insert(header::RANGE, HeaderValue::from_static("bytes=-50"));
        let resp = serve_file_with_range(&sample_path, &hdrs, &Method::GET).await;
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp.headers().get(header::CONTENT_RANGE).unwrap(), "bytes 974-1023/1024");
        assert_eq!(resp.headers().get(header::CONTENT_LENGTH).unwrap(), "50");
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&body[..], &payload[974..1024]);

        // 4. GET with invalid Range -> 416 Range Not Satisfiable
        let mut hdrs = HeaderMap::new();
        hdrs.insert(header::RANGE, HeaderValue::from_static("bytes=5000-6000"));
        let resp = serve_file_with_range(&sample_path, &hdrs, &Method::GET).await;
        assert_eq!(resp.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(resp.headers().get(header::CONTENT_RANGE).unwrap(), "bytes */1024");

        // 5. Open-ended Range: bytes=0- on >4MB file caps single chunk to MAX_RANGE_CHUNK
        let big_path = tmp_dir.join("big.mp4");
        let big_size = (MAX_RANGE_CHUNK as usize) + 1024;
        fs::write(&big_path, vec![0xABu8; big_size]).unwrap();
        let mut hdrs = HeaderMap::new();
        hdrs.insert(header::RANGE, HeaderValue::from_static("bytes=0-"));
        let resp = serve_file_with_range(&big_path, &hdrs, &Method::GET).await;
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            resp.headers().get(header::CONTENT_RANGE).unwrap(),
            &format!("bytes 0-{}/{big_size}", MAX_RANGE_CHUNK - 1)
        );
        assert_eq!(
            resp.headers().get(header::CONTENT_LENGTH).unwrap(),
            &MAX_RANGE_CHUNK.to_string()
        );
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.len(), MAX_RANGE_CHUNK as usize);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_scan_project_media_lists_raw_audio_renders_qa_and_slides() {
        let tmp_dir = std::env::temp_dir().join(format!("zeiko_scan_test_{}", Uuid::new_v4()));
        fs::create_dir_all(tmp_dir.join("raw")).unwrap();
        fs::create_dir_all(tmp_dir.join("renders")).unwrap();
        fs::create_dir_all(tmp_dir.join("qa")).unwrap();
        fs::create_dir_all(tmp_dir.join("slides").join("my-deck")).unwrap();
        fs::create_dir_all(tmp_dir.join("covers").join("thumb")).unwrap();

        fs::write(tmp_dir.join("raw").join("take1.mp4"), b"rawdata").unwrap();
        fs::write(tmp_dir.join("raw").join("vo_01.wav"), b"wavdata").unwrap();
        fs::write(tmp_dir.join("raw").join("track.flac"), b"flacdata").unwrap();
        fs::write(tmp_dir.join("renders").join("final_9x16.mp4"), b"renderdata").unwrap();
        fs::write(tmp_dir.join("renders").join("subtitles_9x16.ass"), b"subdata").unwrap();
        fs::write(tmp_dir.join("qa").join("contact_sheet.png"), b"pngdata").unwrap();
        fs::write(
            tmp_dir.join("slides").join("my-deck").join("slide_01.png"),
            b"s1",
        )
        .unwrap();
        fs::write(
            tmp_dir.join("slides").join("my-deck").join("sheet.png"),
            b"sheet",
        )
        .unwrap();
        fs::write(
            tmp_dir.join("slides").join("my-deck").join("deck.pdf"),
            b"pdf",
        )
        .unwrap();
        fs::write(
            tmp_dir.join("covers").join("thumb").join("sheet.png"),
            b"cov",
        )
        .unwrap();

        let media = scan_project_media(&tmp_dir, "demo");
        assert_eq!(media.raw_files.len(), 3);
        assert_eq!(media.audio_files.len(), 2);
        let audio_names: Vec<&str> = media
            .audio_files
            .iter()
            .filter_map(|v| v["name"].as_str())
            .collect();
        assert!(audio_names.contains(&"vo_01.wav"));
        assert!(audio_names.contains(&"track.flac"));

        // Non-video .ass file in renders/ must be excluded from renders list
        assert_eq!(media.renders.len(), 1);
        assert_eq!(media.renders[0]["name"], "final_9x16.mp4");
        assert_eq!(media.renders[0]["url"], "/media/demo/renders/final_9x16.mp4");
        assert_eq!(media.renders[0]["size_bytes"], 10);
        assert!(media.renders[0]["modified_ms"].as_u64().unwrap() > 0);

        assert_eq!(media.qa_sheets.len(), 1);
        assert_eq!(media.qa_sheets[0]["name"], "contact_sheet.png");
        assert_eq!(media.qa_sheets[0]["url"], "/media/demo/qa/contact_sheet.png");

        // Slides & covers include images, contact sheets, and PDFs
        assert_eq!(media.slides.len(), 4);
        let rels: Vec<&str> = media
            .slides
            .iter()
            .filter_map(|v| v["rel_path"].as_str())
            .collect();
        assert!(rels.contains(&"slides/my-deck/slide_01.png"));
        assert!(rels.contains(&"slides/my-deck/sheet.png"));
        assert!(rels.contains(&"slides/my-deck/deck.pdf"));
        assert!(rels.contains(&"covers/thumb/sheet.png"));
        let pdf_entry = media
            .slides
            .iter()
            .find(|v| v["name"] == "deck.pdf")
            .unwrap();
        assert_eq!(pdf_entry["kind"], "pdf");
        assert_eq!(pdf_entry["url"], "/media/demo/slides/my-deck/deck.pdf");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_skills_catalog_merges_curated_and_dropin_skills() {
        let tmp_root =
            std::env::temp_dir().join(format!("zeiko_catalog_test_{}", Uuid::new_v4()));
        let skills_dir = tmp_root.join("skills");
        fs::create_dir_all(skills_dir.join("my-community-pack").join("assets")).unwrap();

        fs::write(
            skills_dir.join("style_catalog.json"),
            r#"{"styles":[{"id":"apple-product-demo","name":"Apple Keynote Demo","skill":"apple-product-demo"}],"devices":[{"id":"3d-iphone"}]}"#,
        )
        .unwrap();
        fs::write(
            skills_dir.join("apple-product-demo.md"),
            "# Apple Product Demo\nAlready in catalog.\n",
        )
        .unwrap();
        fs::write(
            skills_dir.join("my-community-pack").join("SKILL.md"),
            "---\nname: my-community-pack\ndescription: Custom anime kinetic typography pack.\n---\n# Body\n",
        )
        .unwrap();

        let catalog = build_skills_catalog_json(&tmp_root);
        let styles = catalog["styles"].as_array().unwrap();
        assert_eq!(styles.len(), 2);
        let custom = styles.iter().find(|s| s["id"] == "my-community-pack").unwrap();
        assert_eq!(custom["name"], "My Community Pack");
        assert_eq!(custom["badge"], "Drop-In");
        assert_eq!(custom["has_assets"], true);
        assert_eq!(custom["discovered"], true);
        assert_eq!(catalog["devices"].as_array().unwrap().len(), 1);
        assert_eq!(catalog["skills"].as_array().unwrap().len(), 2);

        // Verify MIME types for webp, png, mp4, pdf, flac
        assert_eq!(mime_for_path(Path::new("preview.webp")), "image/webp");
        assert_eq!(mime_for_path(Path::new("preview.png")), "image/png");
        assert_eq!(mime_for_path(Path::new("clip.mp4")), "video/mp4");
        assert_eq!(mime_for_path(Path::new("deck.pdf")), "application/pdf");
        assert_eq!(mime_for_path(Path::new("voice.flac")), "audio/flac");

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn folds_run_events_into_activity_steps() {
        let ev = |kind: &str, label: &str, detail: Option<&str>, id: Option<&str>, ok: Option<bool>| AgentStreamEvent {
            kind: kind.into(),
            label: label.into(),
            detail: detail.map(str::to_string),
            tool_name: None,
            tool_id: id.map(str::to_string),
            elapsed_ms: 1,
            output: None,
            ok,
            usage: None,
            resumed: None,
            batch_done: None,
        };
        let steps = steps_from_events(&[
            ev("status", "Starting", None, None, None),
            ev("text", "Checking footage", None, None, None),
            ev("tool_start", "Render A", Some("args a"), Some("t1"), None),
            ev("tool_start", "Render B", Some("args b"), Some("t2"), None),
            ev("tool_done", "Step completed", Some("b.mp4"), Some("t2"), Some(true)),
            ev("tool_done", "Tool finished with error", Some("boom"), Some("t1"), Some(false)),
            ev("tool_start", "Never finished", None, Some("t3"), None),
        ]);
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[0]["kind"], "note");
        assert_eq!(steps[1]["status"], "error");
        assert_eq!(steps[1]["output"], "boom");
        assert_eq!(steps[2]["output"], "b.mp4");
        assert_eq!(steps[3]["status"], "done");

        // A batch of 4 ops that stopped at the 3rd: 2 done, the 3rd failed, the 4th never ran.
        let mut failed = ev("tool_done", "Tool finished with error", Some("read_skill failed"), Some("b1"), Some(false));
        failed.batch_done = Some(2);
        let steps = steps_from_events(&[
            ev("tool_start", "Inspect", None, Some("b1"), None),
            ev("tool_start", "Review takes", None, Some("b1"), None),
            ev("tool_start", "Load skill", None, Some("b1"), None),
            ev("tool_start", "Load skill 2", None, Some("b1"), None),
            failed,
        ]);
        let status: Vec<_> = steps.iter().map(|s| s["status"].as_str().unwrap()).collect();
        assert_eq!(status, ["done", "done", "error", "skipped"]);
        assert_eq!(steps[2]["output"], "read_skill failed");

        let steps = steps_from_events(&[ev("steer", "Use the hero font from the site", None, None, None)]);
        assert_eq!((steps[0]["kind"].as_str(), steps[0]["steer"].as_bool()), (Some("note"), Some(true)));
    }

    #[test]
    fn non_media_uploads_go_to_context_with_their_folders() {
        assert!(is_media_upload("take1.MOV") && is_media_upload("script.md") && is_media_upload("logo.png"));
        assert!(!is_media_upload("App.tsx") && !is_media_upload("deck.pdf") && !is_media_upload("Makefile"));
        assert_eq!(context_relative_path("site/src/app/[slug]/page.tsx").as_deref(), Some("site/src/app/[slug]/page.tsx"));
        assert_eq!(context_relative_path("..\\..\\C:\\evil/../x.js").as_deref(), Some("C/evil/x.js"));
        assert_eq!(context_relative_path("../.."), None);
    }

    #[test]
    fn resolves_allowed_chat_file_and_folder_paths() {
        assert_eq!(
            clean_chat_path_input("`renders/forza_9x16.mp4`"),
            "renders/forza_9x16.mp4"
        );
        assert_eq!(
            clean_chat_path_input("scenes/beat_01/index.html:42:8"),
            "scenes/beat_01/index.html"
        );
        assert_eq!(
            clean_chat_path_input("script.md#L10-L20"),
            "script.md"
        );

        let tmp = std::env::temp_dir().join(format!("zeiko_path_test_{}", Uuid::new_v4()));
        let projects_dir = tmp.join("projects");
        let proj_dir = projects_dir.join("forza");
        fs::create_dir_all(proj_dir.join("renders")).unwrap();
        fs::create_dir_all(proj_dir.join("assets").join("brand")).unwrap();
        fs::write(proj_dir.join("renders").join("out.mp4"), b"mp4").unwrap();
        fs::write(proj_dir.join("assets").join("brand").join("logo.png"), b"png").unwrap();

        let outside = std::env::temp_dir().join(format!("zeiko_outside_{}.txt", Uuid::new_v4()));
        fs::write(&outside, b"secret").unwrap();

        let state = AppState {
            projects_dir,
            harness_root: tmp.clone(),
            active_recording: Mutex::new(None),
            prompter_asr: Mutex::new(None),
            active_agent_cancel: Mutex::new(HashMap::new()),
            agent_runs: Mutex::new(HashMap::new()),
            setup_job: Arc::new(std::sync::Mutex::new(SetupJob::default())),
        };

        let (resolved_file, rel_file) =
            resolve_allowed_local_path(&state, "forza", "renders/out.mp4").unwrap();
        assert!(resolved_file.is_file());
        assert_eq!(rel_file.as_deref(), Some("renders/out.mp4"));

        let (resolved_dir, rel_dir) =
            resolve_allowed_local_path(&state, "forza", "assets/brand/").unwrap();
        assert!(resolved_dir.is_dir());
        assert_eq!(rel_dir.as_deref(), Some("assets/brand"));

        // Must reject absolute paths outside allowed project/workspace roots
        let err = resolve_allowed_local_path(&state, "forza", &outside.to_string_lossy());
        assert!(err.is_err());

        let _ = fs::remove_file(&outside);
        let _ = fs::remove_dir_all(&tmp);
    }
}
