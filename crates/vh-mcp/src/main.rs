use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use vh_core::cache::{CacheEntry, ContentCache};
use vh_core::compositor::{
    compute_keep_segments_and_remap, render_master_mp4, render_master_with, render_preview_frames,
    MasterRenderRequest, RenderOpts,
};
use vh_core::config::HarnessConfig;
use vh_core::doctor::inspect_environment;
use vh_core::project::load_project;
use vh_core::qa::audit_project;
use vh_core::router::provider_catalog;
use vh_core::timeline::{SceneKind, StoryboardScene};
use vh_core::worker::{WorkerRequest, WorkerSupervisor};
use vh_core::workspace::{
    discover_skills, read_brand_memory, read_skill_doc, run_python_json_script, save_brand_memory,
    strip_win_prefix, SaveBrandMemoryReq,
};
use vh_core::zoom::{render_smooth_zoom_video, review_zoom_plan, ZoomKeyframe, ZoomPlan, ZoomSubject};

/// Face or screen? An explicit `subject` arg wins; otherwise guess from the file name.
fn zoom_subject_for(_dir: &Path, args: &Value, source_file: &str) -> ZoomSubject {
    ZoomSubject::resolve(args.get("subject").and_then(|v| v.as_str()), source_file)
}

/// Edit energy for zoom limits: `energy` arg, else the saved edit plan's, else standard.
fn zoom_energy_for(dir: &Path, args: &Value) -> vh_core::compositor::Energy {
    let from_args = args.get("energy").and_then(|v| v.as_str()).map(String::from);
    let raw = from_args.or_else(|| MasterRenderRequest::load_edit_plan(dir).and_then(|p| p.energy));
    vh_core::compositor::Energy::parse(raw.as_deref())
}

#[derive(Deserialize)]
struct RpcRequest {
    #[allow(dead_code)]
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Serialize)]
struct RpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

/// Cutroom Code Mode MCP Server (Cloudflare-style 2-tool architecture).
/// Cuts tool-schema context token bloat by ~85% by exposing only:
///   1. `cutroom_search`  — inspect compact TypeScript SDK & provider catalog
///   2. `cutroom_execute` — run a multi-step batch of video edits in ONE round-trip
#[tokio::main]
async fn main() -> Result<()> {
    // When an external AI CLI launches this server, make Cutroom's managed FFmpeg/Node/uv visible too.
    if let Ok(cwd) = std::env::current_dir() {
        vh_core::setup::augment_process_path(&find_harness_root(&cwd));
    }
    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut reader = BufReader::new(stdin).lines();

    while let Some(line) = reader.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: RpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err = RpcResponse {
                    jsonrpc: "2.0",
                    id: Value::Null,
                    result: None,
                    error: Some(json!({ "code": -32700, "message": format!("Parse error: {e}") })),
                };
                write_line(&mut stdout, &err).await?;
                continue;
            }
        };

        let Some(id) = req.id else {
            continue;
        };

        let resp = match req.method.as_str() {
            "initialize" => RpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "cutroom-mcp",
                        "version": env!("CARGO_PKG_VERSION"),
                        "mode": "code-mode"
                    }
                })),
                error: None,
            },
            "tools/list" => RpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({ "tools": code_mode_tools() })),
                error: None,
            },
            "tools/call" => {
                let name = req.params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = req.params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match dispatch_code_mode(name, args).await {
                    Ok(val) => RpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: Some(json!({
                            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val)? }]
                        })),
                        error: None,
                    },
                    Err(e) => RpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: Some(json!({
                            "isError": true,
                            "content": [{ "type": "text", "text": e.to_string() }]
                        })),
                        error: None,
                    },
                }
            }
            other => RpcResponse {
                jsonrpc: "2.0",
                id,
                result: None,
                error: Some(json!({ "code": -32601, "message": format!("Method not found: {other}") })),
            },
        };

        write_line(&mut stdout, &resp).await?;
    }

    Ok(())
}

async fn write_line(stdout: &mut tokio::io::Stdout, resp: &RpcResponse) -> Result<()> {
    let mut s = serde_json::to_string(resp)?;
    s.push('\n');
    stdout.write_all(s.as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}

/// Only 2 tiny tools instead of 15+ verbose schemas (Cloudflare Code Mode).
fn code_mode_tools() -> Value {
    json!([
        {
            "name": "cutroom_search",
            "description": "Search Cutroom's compact TypeScript SDK and available swappable providers (saves tokens vs loading full schemas).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional filter (e.g. 'zoom', 'animator', 'asr')" }
                }
            }
        },
        {
            "name": "cutroom_execute",
            "description": "Optional shortcuts: run a batch of Cutroom editing ops in ONE round-trip. Mix freely with direct ffmpeg/scripts/file edits whenever those give a better result. Ops: (list_project_state, set_media_role, list_skills, read_skill, read_brand_memory, save_brand_memory, render_slides, tts_kokoro, beat_detect, audio_envelope, shot_sheets, subject_matte, fetch_wikimedia, fetch_stock, fetch_icon, analyze_reference, check_timeline, qa_guardrails, fetch_sfx, synth_sfx, capture_url, preview_scene, write_overlay_scene, render_scene_video, stack_type, join_takes, set_zooms, add_zoom, apply_zooms, cut_fillers, fix_subtitles, save_storyboard, save_edit_plan, list_edit_versions, restore_edit_version, preview_frames (cheap stills of the real composite at times_ms, no audio/MP4: check before rendering), render_composite (draft:true = fast 540p preview render), add_scene, set_scene_animator, switch_provider, qa, export_otio, doctor).",
            "inputSchema": {
                "type": "object",
                "required": ["project_dir", "actions"],
                "properties": {
                    "project_dir": { "type": "string" },
                    "actions": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["op"],
                            "properties": {
                                "op": { "type": "string" },
                                "args": { "type": "object" }
                            }
                        }
                    }
                }
            }
        }
    ])
}

async fn dispatch_code_mode(name: &str, args: Value) -> Result<Value> {
    match name {
        "cutroom_search" => {
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let providers: Vec<_> = provider_catalog()
                .into_iter()
                .filter(|p| {
                    q.is_empty()
                        || p.id.to_lowercase().contains(&q)
                        || p.stage.to_lowercase().contains(&q)
                        || p.description.to_lowercase().contains(&q)
                })
                .map(|p| json!({ "stage": p.stage, "id": p.id, "runtime": p.runtime, "best_for": p.best_for }))
                .collect();

            Ok(json!({
                "ops": [
                    "doctor",
                    "list_project_state",
                    "set_media_role",
                    "list_skills",
                    "read_skill",
                    "read_brand_memory",
                    "save_brand_memory",
                    "switch_provider",
                    "cut_fillers",
                    "fix_subtitles",
                    "add_scene",
                    "set_scene_animator",
                    "preview_scene",
                    "write_overlay_scene",
                    "render_scene_video",
                    "stack_type",
                    "join_takes",
                    "render_slides",
                    "tts_kokoro",
                    "beat_detect",
                    "audio_envelope",
                    "shot_sheets",
                    "subject_matte",
                    "fetch_wikimedia",
                    "fetch_stock",
                    "fetch_icon",
                    "analyze_reference",
                    "check_timeline",
                    "qa_guardrails",
                    "capture_url",
                    "fetch_sfx",
                    "synth_sfx",
                    "add_zoom",
                    "set_zooms",
                    "apply_zooms",
                    "save_storyboard",
                    "save_edit_plan",
                    "list_edit_versions",
                    "restore_edit_version",
                    "preview_frames",
                    "render_composite",
                    "qa",
                    "export_otio"
                ],
                "presets": {
                    "caption_styles": ["hormozi-pop", "karaoke-read", "box-pill", "viral-bounce", "minimal-clean", "editorial-sub", "editorial-thin"],
                    "edit_energy": ["calm", "standard", "high", "max"],
                    "pacing": ["natural", "tight", "off"],
                    "visual_effects": ["flash", "bw-punch", "shake", "whip-zoom", "vignette", "film-grain", "rgb-split", "blur-focus", "letterbox", "punch-cut"],
                    "color_grades": ["cinematic", "moody", "vibrant", "warm"],
                    "broll_layouts": ["fullscreen", "split-top", "pip-corner", "card-top"],
                    "broll_transitions": ["fade", "slide-left", "slide-right", "slide-up"],
                    "frame_fits": ["fill", "fit-blur", "fit-dark"],
                    "capture_presets": ["mobile-9x16", "desktop-16x9"]
                },
                "providers": providers
            }))
        }
        "cutroom_execute" => {
            let dir = PathBuf::from(
                args.get("project_dir")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Missing project_dir"))?,
            );
            let actions = args
                .get("actions")
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow::anyhow!("Missing actions array"))?;

            let mut summary = Vec::with_capacity(actions.len());
            let mut idx = 0usize;
            // Live progress for the Studio (".vh-progress.json"); cleared when the batch ends, even on error.
            let _progress_guard = ProgressGuard(dir.clone());
            while idx < actions.len() {
                let op = actions[idx].get("op").and_then(|v| v.as_str()).unwrap_or("");
                let is_scene_render = matches!(op, "write_overlay_scene" | "render_scene_video");

                if is_scene_render {
                    // Collect a contiguous run of scene renders with distinct scene_ids and run up to 3 in parallel.
                    let mut batch_end = idx + 1;
                    let mut seen_ids = std::collections::HashSet::new();
                    let first_id = actions[idx]
                        .get("args")
                        .and_then(|a| a.get("scene_id"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    seen_ids.insert(first_id);

                    while batch_end < actions.len() {
                        let next_op = actions[batch_end]
                            .get("op")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if !matches!(next_op, "write_overlay_scene" | "render_scene_video") {
                            break;
                        }
                        let next_id = actions[batch_end]
                            .get("args")
                            .and_then(|a| a.get("scene_id"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        if !next_id.is_empty() && !seen_ids.insert(next_id) {
                            break;
                        }
                        batch_end += 1;
                    }

                    if batch_end - idx > 1 {
                        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
                        let mut join_set = tokio::task::JoinSet::new();
                        for pos in idx..batch_end {
                            let sem = sem.clone();
                            let dir_clone = dir.clone();
                            let op_str = actions[pos]
                                .get("op")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let a_val = actions[pos]
                                .get("args")
                                .cloned()
                                .unwrap_or_else(|| json!({}));
                            join_set.spawn(async move {
                                let _permit = sem.acquire_owned().await;
                                let res = run_action(&dir_clone, &op_str, a_val).await;
                                (pos, op_str, res)
                            });
                        }

                        let mut ordered: Vec<(usize, Value)> = Vec::with_capacity(batch_end - idx);
                        let mut first_err: Option<anyhow::Error> = None;
                        while let Some(joined) = join_set.join_next().await {
                            match joined {
                                Ok((pos, op_str, Ok(res))) => {
                                    ordered.push((pos, json!({ "op": op_str, "result": res })));
                                }
                                Ok((_pos, _op_str, Err(e))) => {
                                    if first_err.is_none() {
                                        first_err = Some(e);
                                    }
                                }
                                Err(e) => {
                                    if first_err.is_none() {
                                        first_err = Some(anyhow::anyhow!("Scene render task failed: {e}"));
                                    }
                                }
                            }
                        }
                        if let Some(err) = first_err {
                            return Err(err);
                        }
                        ordered.sort_by_key(|(pos, _)| *pos);
                        summary.extend(ordered.into_iter().map(|(_, v)| v));
                        idx = batch_end;
                        continue;
                    }
                }

                let a = actions[idx].get("args").cloned().unwrap_or_else(|| json!({}));
                vh_core::progress::report(&dir, op, op_progress_label(op), (idx + 1) as u32, actions.len() as u32);
                let res = run_action(&dir, op, a).await?;
                summary.push(json!({ "op": op, "result": res }));
                idx += 1;
            }
            Ok(json!({ "ok": true, "executed": summary.len(), "results": summary }))
        }
        other => anyhow::bail!("Unknown Code Mode tool: {other}"),
    }
}

/// Clears `.vh-progress.json` when a batch finishes or fails.
struct ProgressGuard(PathBuf);
impl Drop for ProgressGuard {
    fn drop(&mut self) {
        vh_core::progress::clear(&self.0);
    }
}

/// Plain sentence for the Studio's progress line while an op runs.
fn op_progress_label(op: &str) -> &'static str {
    match op {
        "render_composite" | "render_master" => "Compositing the video",
        "preview_frames" => "Rendering preview frames",
        "stack_type" => "Rendering stacked type cards",
        "subject_matte" => "Cutting the speaker out of the frame",
        "join_takes" => "Joining takes into one A-roll",
        "transcribe" | "run_subtitles" => "Transcribing speech",
        "capture_url" => "Recording the website",
        "write_overlay_scene" | "render_scene_video" => "Rendering a motion graphic",
        "render_slides" => "Rendering slides",
        "tts_kokoro" => "Generating voiceover",
        "fetch_sfx" | "fetch_stock" | "fetch_wikimedia" | "fetch_icon" => "Downloading media",
        "analyze_reference" | "shot_sheets" => "Studying the footage",
        _ => "Working",
    }
}

fn find_harness_root(project_dir: &Path) -> PathBuf {
    let mut candidates = Vec::new();
    candidates.push(project_dir.to_path_buf());
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.to_path_buf());
        }
    }
    for start in candidates {
        let mut cur = Some(start);
        while let Some(d) = cur {
            if d.join("workers").join("ts").exists() || d.join("assets").join("sfx").exists() {
                return d;
            }
            cur = d.parent().map(Path::to_path_buf);
        }
    }
    project_dir.to_path_buf()
}

fn list_dir_files(dir: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        let mut items: Vec<(String, bool, u64)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                let meta = e.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                Some((name, is_dir, size))
            })
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, is_dir, size_bytes) in items {
            if is_dir {
                out.push(json!({ "name": name, "dir": true }));
            } else {
                out.push(json!({ "name": name, "size_bytes": size_bytes }));
            }
        }
    }
    out
}

fn list_audio_stems(dir: &Path) -> Vec<Value> {
    let mut items: Vec<(String, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !matches!(ext.as_str(), "wav" | "mp3" | "ogg" | "m4a") {
                continue;
            }
            if let (Some(stem), Some(fname)) = (
                p.file_stem().and_then(|s| s.to_str()),
                p.file_name().and_then(|s| s.to_str()),
            ) {
                items.push((stem.to_string(), fname.to_string()));
            }
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items
        .into_iter()
        .map(|(name, filename)| json!({ "name": name, "filename": filename }))
        .collect()
}

fn resolve_project_or_asset_path(
    abs_dir: &Path,
    harness_root: &Path,
    raw: &str,
    project_subdirs: &[&str],
    check_harness_assets: bool,
) -> PathBuf {
    let trimmed = raw.trim();
    let p = PathBuf::from(trimmed);
    if p.is_absolute() {
        return p;
    }

    let direct = abs_dir.join(trimmed);
    if direct.exists() {
        return direct;
    }
    for sub in project_subdirs {
        let cand = abs_dir.join(sub).join(trimmed);
        if cand.exists() {
            return cand;
        }
    }
    if check_harness_assets {
        let h_direct = harness_root.join(trimmed);
        if h_direct.exists() {
            return h_direct;
        }
        let h_assets = harness_root.join("assets").join(trimmed);
        if h_assets.exists() {
            return h_assets;
        }
        let h_music = harness_root.join("assets").join("music").join(trimmed);
        if h_music.exists() {
            return h_music;
        }
        let h_sfx = harness_root.join("assets").join("sfx").join(trimmed);
        if h_sfx.exists() {
            return h_sfx;
        }
    }
    direct
}

fn resolve_output_path(abs_dir: &Path, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw.trim());
    if p.is_absolute() {
        p
    } else {
        abs_dir.join(p)
    }
}

fn unix_secs_stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn run_action(dir: &PathBuf, op: &str, args: Value) -> Result<Value> {
    let harness_root = find_harness_root(dir);
    let abs_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());

    match op {
        "doctor" => Ok(serde_json::to_value(inspect_environment())?),
        "list_skills" => {
            let skills = discover_skills(&harness_root);
            Ok(json!({ "skills": skills }))
        }
        "read_skill" => {
            let raw_name = args
                .get("name")
                .or_else(|| args.get("skill"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let doc = read_skill_doc(&harness_root, raw_name)?;
            Ok(serde_json::to_value(doc)?)
        }
        "read_brand_memory" => {
            if !vh_core::workspace::brand_kit_shared(&harness_root) {
                return Ok(json!({
                    "disabled": true,
                    "message": "The user has not shared a brand kit. Work without one and don't ask for it."
                }));
            }
            let mem = read_brand_memory(&harness_root);
            Ok(serde_json::to_value(mem)?)
        }
        "save_brand_memory" => {
            if !vh_core::workspace::brand_kit_shared(&harness_root) {
                anyhow::bail!("Brand kit sharing is turned off in Cutroom Settings, so the AI can't change it.");
            }
            let req: SaveBrandMemoryReq = serde_json::from_value(args)?;
            let updated = save_brand_memory(&harness_root, &req)?;
            Ok(json!({
                "ok": true,
                "brand": updated.brand,
                "notes": updated.notes,
                "blacklist": updated.blacklist
            }))
        }
        "fix_subtitles" => {
            let mut snap = load_project(dir)?;
            let Some(mut t) = snap.transcript.take() else {
                anyhow::bail!("No words.json found in project");
            };
            let mut updated = 0usize;
            let mut cut_count = 0usize;

            // 1. Cut / uncut word ID lists
            if let Some(arr) = args.get("cut_word_ids").and_then(|v| v.as_array()) {
                let ids: std::collections::HashSet<&str> =
                    arr.iter().filter_map(|v| v.as_str()).collect();
                for w in &mut t.words {
                    if ids.contains(w.id.as_str()) {
                        w.cut = true;
                        cut_count += 1;
                    }
                }
            }
            if let Some(arr) = args.get("uncut_word_ids").and_then(|v| v.as_array()) {
                let ids: std::collections::HashSet<&str> =
                    arr.iter().filter_map(|v| v.as_str()).collect();
                for w in &mut t.words {
                    if ids.contains(w.id.as_str()) {
                        w.cut = false;
                        updated += 1;
                    }
                }
            }

            // 2. Per-word text/cut edits: [{ id, text?, cut? }]
            if let Some(edits) = args.get("edits").and_then(|v| v.as_array()) {
                for ed in edits {
                    let Some(id) = ed.get("id").and_then(|v| v.as_str()) else { continue };
                    if let Some(w) = t.words.iter_mut().find(|w| w.id == id) {
                        if let Some(txt) = ed.get("text").and_then(|v| v.as_str()) {
                            w.text = txt.to_string();
                            updated += 1;
                        }
                        if let Some(c) = ed.get("cut").and_then(|v| v.as_bool()) {
                            w.cut = c;
                            if c { cut_count += 1; }
                        }
                    }
                }
            }

            // 3. Merge consecutive ranges into a single clean token (e.g. "acme studio dot com" -> "acmestudio.com")
            if let Some(merges) = args.get("merge_ranges").and_then(|v| v.as_array()) {
                for m in merges {
                    let (Some(s_id), Some(e_id), Some(txt)) = (
                        m.get("start_id").and_then(|v| v.as_str()),
                        m.get("end_id").and_then(|v| v.as_str()),
                        m.get("text").and_then(|v| v.as_str()),
                    ) else { continue };
                    let s_idx = t.words.iter().position(|w| w.id == s_id);
                    let e_idx = t.words.iter().position(|w| w.id == e_id);
                    if let (Some(si), Some(ei)) = (s_idx, e_idx) {
                        if ei >= si {
                            let new_end = t.words[ei].end_ms;
                            t.words[si].text = txt.to_string();
                            t.words[si].end_ms = new_end;
                            if ei > si {
                                t.words.drain((si + 1)..=ei);
                            }
                            updated += 1;
                        }
                    }
                }
            }

            t.save(&dir.join("words.json"))?;
            let max_w = snap.config.providers.asr.options.max_words_per_caption;
            fs::write(dir.join("subtitles.srt"), t.to_srt(max_w))?;
            fs::write(dir.join("subtitles.ass"), t.to_ass(&snap.brand, 1080, 1920, max_w))?;
            Ok(json!({ "ok": true, "words_total": t.words.len(), "updated": updated, "cut_count": cut_count }))
        }
        "list_project_state" => {
            let include_set: Option<std::collections::HashSet<String>> = args
                .get("include")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_ascii_lowercase()))
                        .collect()
                });
            let want = |k: &str| -> bool {
                match &include_set {
                    Some(s) => s.contains(k),
                    None => true,
                }
            };
            let words_mode = args
                .get("words_mode")
                .and_then(|v| v.as_str())
                .unwrap_or("auto")
                .to_ascii_lowercase();

            let edit_plan = MasterRenderRequest::load_edit_plan(dir);
            let zoom_plan = if want("zooms") || want("zoom_keyframes") {
                Some(ZoomPlan::load(&dir.join("zoom_keyframes.json")).unwrap_or_default())
            } else {
                None
            };
            let (silence_gap_ms, silence_pad_ms) = edit_plan
                .as_ref()
                .map(|p| p.silence_policy())
                .unwrap_or_else(|| vh_core::compositor::silence_policy(None, vh_core::compositor::DEFAULT_SILENCE_TRIM_MS));

            let transcript_summary = if want("transcript") || want("words") {
                if let Ok(snap) = load_project(dir) {
                    if let Some(t) = snap.transcript {
                        let (segs, remapped) =
                            compute_keep_segments_and_remap(&t, silence_gap_ms, silence_pad_ms);
                        let cut_words = t.words.iter().filter(|w| w.cut).count();
                        let keep_segments: Vec<Value> = segs
                            .iter()
                            .map(|s| json!({ "start_ms": s.start_ms, "end_ms": s.end_ms }))
                            .collect();

                        let use_phrases = words_mode == "phrases"
                            || (words_mode == "auto" && remapped.words.len() > 100);
                        let use_summary_only = words_mode == "summary";

                        if use_summary_only {
                            json!({
                                "raw_duration_ms": t.duration_ms,
                                "remapped_duration_ms": remapped.duration_ms,
                                "total_words": t.words.len(),
                                "cut_words": cut_words,
                                "keep_segments_count": keep_segments.len(),
                                "words_path": "words.json"
                            })
                        } else if use_phrases {
                            // Group words into concise ~8-word timed phrases (saves ~80% tokens on long videos!).
                            let mut phrases: Vec<String> = Vec::new();
                            let mut cur_text = Vec::new();
                            let mut cur_start = 0u64;
                            let mut cur_end = 0u64;
                            for w in &remapped.words {
                                let gap_break = !cur_text.is_empty() && w.start_ms > cur_end + 350;
                                if gap_break || cur_text.len() >= 8 {
                                    phrases.push(format!(
                                        "[{:.2}-{:.2}s] {}",
                                        cur_start as f64 / 1000.0,
                                        cur_end as f64 / 1000.0,
                                        cur_text.join(" ")
                                    ));
                                    cur_text.clear();
                                }
                                if cur_text.is_empty() {
                                    cur_start = w.start_ms;
                                }
                                cur_end = w.end_ms;
                                cur_text.push(w.text.as_str());
                            }
                            if !cur_text.is_empty() {
                                phrases.push(format!(
                                    "[{:.2}-{:.2}s] {}",
                                    cur_start as f64 / 1000.0,
                                    cur_end as f64 / 1000.0,
                                    cur_text.join(" ")
                                ));
                            }
                            json!({
                                "raw_duration_ms": t.duration_ms,
                                "remapped_duration_ms": remapped.duration_ms,
                                "total_words": t.words.len(),
                                "cut_words": cut_words,
                                "keep_segments_count": keep_segments.len(),
                                "remapped_phrases": phrases,
                                "words_path": "words.json",
                                "note": "Compact phrase mode active to save tokens; pass words_mode:'words' or read words.json for per-word IDs."
                            })
                        } else {
                            let remapped_words: Vec<Value> = remapped
                                .words
                                .iter()
                                .map(|w| {
                                    json!({
                                        "id": w.id,
                                        "text": w.text,
                                        "start_ms": w.start_ms,
                                        "end_ms": w.end_ms
                                    })
                                })
                                .collect();
                            json!({
                                "raw_duration_ms": t.duration_ms,
                                "remapped_duration_ms": remapped.duration_ms,
                                "total_words": t.words.len(),
                                "cut_words": cut_words,
                                "keep_segments": keep_segments,
                                "remapped_words": remapped_words
                            })
                        }
                    } else {
                        Value::Null
                    }
                } else {
                    Value::Null
                }
            } else {
                Value::Null
            };

            let mut out = serde_json::Map::new();
            out.insert("project_dir".into(), json!(strip_win_prefix(&abs_dir)));
            // Limits for this video's length, read BEFORE planning so the first pass is restrained.
            if let Some(ms) = transcript_summary.get("remapped_duration_ms").and_then(|v| v.as_u64()) {
                let energy = vh_core::compositor::Energy::parse(
                    edit_plan.as_ref().and_then(|p| p.energy.as_deref()),
                );
                let b = vh_core::compositor::edit_budget(ms, energy);
                out.insert(
                    "edit_budget".into(),
                    json!({
                        "energy": energy.as_str(),
                        "duration_s": b.duration_s,
                        "max_face_zooms": b.max_face_zooms,
                        "max_face_zoom_scale": b.max_face_zoom_scale,
                        "max_sfx": b.max_sfx,
                        "max_heavy_sfx": b.max_heavy_sfx,
                        "max_overlays": b.max_overlays,
                        "pacing": match edit_plan.as_ref() {
                            Some(p) if p.pacing.is_some() => json!(p.pacing),
                            Some(p) if p.trim_silences_ms == 0 => json!("off"),
                            Some(p) if p.trim_silences_ms != vh_core::compositor::DEFAULT_SILENCE_TRIM_MS => {
                                json!(format!("custom: cuts pauses over {}ms (trim_silences_ms); set pacing to natural to keep beats", p.trim_silences_ms))
                            }
                            _ => json!("natural"),
                        },
                        "note": "Ceilings for this energy, not targets (null = unlimited). Set edit_plan `energy` (calm | standard | high | max) from the user's request or the style; a meme or hype edit should be high or max."
                    }),
                );
            }
            out.insert("harness_root".into(), json!(strip_win_prefix(&harness_root)));
            if want("raw") || want("files") {
                out.insert("raw".into(), json!(list_dir_files(&dir.join("raw"))));
                // What the user tagged each file as: a-roll | b-roll | reference (study only) | auto.
                let media: Vec<Value> = vh_core::media_roles::list_with_roles(&abs_dir)
                    .into_iter()
                    .map(|(file, role)| json!({ "file": format!("raw/{file}"), "role": role }))
                    .collect();
                out.insert("media_roles".into(), json!(media));
            }
            if want("renders") || want("files") {
                out.insert("renders".into(), json!(list_dir_files(&dir.join("renders"))));
            }
            if want("scenes") || want("files") {
                out.insert("scenes".into(), json!(list_dir_files(&dir.join("scenes"))));
            }
            if want("slides") || want("files") {
                out.insert("slides".into(), json!(list_dir_files(&dir.join("slides"))));
            }
            if want("covers") || want("files") {
                out.insert("covers".into(), json!(list_dir_files(&dir.join("covers"))));
            }
            if want("qa") || want("files") {
                out.insert("qa".into(), json!(list_dir_files(&dir.join("qa"))));
            }
            if want("audio") || want("sfx") {
                out.insert("assets_sfx".into(), json!(list_audio_stems(&harness_root.join("assets").join("sfx"))));
                out.insert("assets_music".into(), json!(list_audio_stems(&harness_root.join("assets").join("music"))));
            }
            if want("plan") || want("edit_plan") {
                out.insert("edit_plan".into(), json!(edit_plan));
            }
            if let Some(zp) = zoom_plan {
                out.insert("zoom_keyframes".into(), json!(zp));
            }
            if want("transcript") || want("words") {
                out.insert("transcript_remapped".into(), transcript_summary);
            }
            Ok(Value::Object(out))
        }
        "fetch_sfx" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'query' for fetch_sfx"))?;
            let kind = match args.get("kind").and_then(|v| v.as_str()) {
                Some(k) if k.eq_ignore_ascii_case("music") => "music",
                _ => "sfx",
            };
            let default_name: String = query
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&default_name);

            let out_dir = harness_root.join("assets").join(kind);
            fs::create_dir_all(&out_dir)?;

            let py_args = vec![
                "download".to_string(),
                query.to_string(),
                "--name".to_string(),
                name.to_string(),
                "--kind".to_string(),
                kind.to_string(),
                "--out".to_string(),
                strip_win_prefix(&out_dir),
            ];
            let parsed =
                run_python_json_script(&harness_root, "sfx_fetcher.py", &py_args, None).await?;
            Ok(parsed)
        }
        "render_slides" => {
            let mut payload = serde_json::Map::new();
            let allowed_keys = [
                "deck_id",
                "out_dir",
                "html_path",
                "html",
                "slides",
                "width",
                "height",
                "device_scale_factor",
                "selector",
                "format",
                "make_contact_sheet",
                "make_pdf",
            ];
            for k in allowed_keys {
                if let Some(v) = args.get(k) {
                    if !v.is_null() {
                        payload.insert(k.to_string(), v.clone());
                    }
                }
            }
            let payload_val = Value::Object(payload);
            let key =
                ContentCache::compute_key("render_slides", "playwright-slides", &payload_val);
            let sup = WorkerSupervisor::new(harness_root);
            let wreq = WorkerRequest {
                job_id: uuid::Uuid::new_v4().to_string(),
                stage: "render_slides".into(),
                provider: "playwright-slides".into(),
                project_dir: strip_win_prefix(&abs_dir),
                cache_key: key,
                payload: payload_val,
            };
            let resp = sup.invoke_ts(&wreq).await?;
            if !resp.ok {
                anyhow::bail!(
                    "{}",
                    resp.error.unwrap_or_else(|| "Slide deck render failed".into())
                );
            }
            Ok(resp.outputs)
        }
        "tts_kokoro" => {
            let mut py_args: Vec<String> = Vec::new();
            if let Some(text) = args
                .get("text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                py_args.push("--text".into());
                py_args.push(text.to_string());
            }
            if let Some(sf) = args
                .get("script_file")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let resolved = resolve_project_or_asset_path(&abs_dir, &harness_root, sf, &[], false);
                py_args.push("--script-file".into());
                py_args.push(strip_win_prefix(&resolved));
            }
            if py_args.is_empty() {
                anyhow::bail!("Provide 'text' or 'script_file' for tts_kokoro");
            }

            let out_wav = match args
                .get("out_wav")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir
                    .join("raw")
                    .join(format!("vo_{}.wav", unix_secs_stamp())),
            };
            if let Some(parent) = out_wav.parent() {
                fs::create_dir_all(parent)?;
            }
            py_args.push("--out-wav".into());
            py_args.push(strip_win_prefix(&out_wav));

            let write_words = args
                .get("write_words")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let out_words_opt = args
                .get("out_words")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|p| resolve_output_path(&abs_dir, p))
                .or_else(|| {
                    if write_words {
                        Some(abs_dir.join("words.json"))
                    } else {
                        None
                    }
                });
            if let Some(ow) = out_words_opt {
                if let Some(parent) = ow.parent() {
                    fs::create_dir_all(parent)?;
                }
                py_args.push("--out-words".into());
                py_args.push(strip_win_prefix(&ow));
            }

            if let Some(voice) = args
                .get("voice")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                py_args.push("--voice".into());
                py_args.push(voice.to_string());
            }
            if let Some(speed) = args.get("speed").and_then(|v| v.as_f64()) {
                py_args.push("--speed".into());
                py_args.push(format!("{speed:.3}"));
            }
            if args.get("align_asr").and_then(|v| v.as_bool()).unwrap_or(false) {
                py_args.push("--align-asr".into());
            }

            let parsed =
                run_python_json_script(&harness_root, "tts_kokoro.py", &py_args, Some(&abs_dir))
                    .await?;
            Ok(parsed)
        }
        "beat_detect" => {
            let raw_input = args
                .get("input")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'input' for beat_detect"))?;
            let resolved_in = resolve_project_or_asset_path(
                &abs_dir,
                &harness_root,
                raw_input,
                &["raw", "audio"],
                true,
            );

            let out_json = match args
                .get("out_json")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("beats.json"),
            };
            if let Some(parent) = out_json.parent() {
                fs::create_dir_all(parent)?;
            }

            let mut py_args = vec![
                "--input".into(),
                strip_win_prefix(&resolved_in),
                "--out-json".into(),
                strip_win_prefix(&out_json),
            ];
            if let Some(out_png) = args
                .get("out_png")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let resolved_png = resolve_output_path(&abs_dir, out_png);
                if let Some(parent) = resolved_png.parent() {
                    fs::create_dir_all(parent)?;
                }
                py_args.push("--out-png".into());
                py_args.push(strip_win_prefix(&resolved_png));
            }
            if let Some(sec) = args.get("section_sec").and_then(|v| v.as_f64()) {
                py_args.push("--section-sec".into());
                py_args.push(format!("{sec}"));
            }

            let parsed =
                run_python_json_script(&harness_root, "beat_detect.py", &py_args, Some(&abs_dir))
                    .await?;
            Ok(parsed)
        }
        "shot_sheets" => {
            // Agents often pass several clips at once; run one sheet per file instead of failing.
            if let Some(list) = args.get("files").or_else(|| args.get("inputs")).and_then(|v| v.as_array()).cloned() {
                let mut sheets = Vec::new();
                for f in list.iter().filter_map(|v| v.as_str()) {
                    let mut one = args.clone();
                    if let Some(obj) = one.as_object_mut() {
                        obj.remove("files");
                        obj.remove("inputs");
                        obj.insert("input".into(), json!(f));
                    }
                    let res = Box::pin(run_action(dir, "shot_sheets", one)).await?;
                    sheets.push(json!({ "input": f, "result": res }));
                }
                return Ok(json!({ "ok": true, "sheets": sheets }));
            }
            let raw_input = args
                .get("input")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'input' for shot_sheets"))?;
            let resolved_in = resolve_project_or_asset_path(
                &abs_dir,
                &harness_root,
                raw_input,
                &["raw", "renders"],
                false,
            );

            let out_dir = match args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("qa").join("shots"),
            };
            fs::create_dir_all(&out_dir)?;

            let mut py_args = vec![
                "--input".into(),
                strip_win_prefix(&resolved_in),
                "--out-dir".into(),
                strip_win_prefix(&out_dir),
            ];
            if let Some(max_shots) = args.get("max_shots").and_then(|v| v.as_u64()) {
                py_args.push("--max-shots".into());
                py_args.push(max_shots.to_string());
            }
            if let Some(threshold) = args.get("threshold").and_then(|v| v.as_f64()) {
                py_args.push("--threshold".into());
                py_args.push(format!("{threshold}"));
            }

            let parsed =
                run_python_json_script(&harness_root, "shot_sheets.py", &py_args, Some(&abs_dir))
                    .await?;
            Ok(parsed)
        }
        "subject_matte" => {
            let raw_input = args
                .get("input")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'input' for subject_matte"))?;
            let resolved_in = resolve_project_or_asset_path(
                &abs_dir,
                &harness_root,
                raw_input,
                &["raw", "renders", "assets"],
                true,
            );
            let mode = args
                .get("mode")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let out_path = match args
                .get("out")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => {
                    let default_name = if mode == Some("video") {
                        "subject_matte.mov"
                    } else {
                        "subject_matte.png"
                    };
                    abs_dir.join("scenes").join(default_name)
                }
            };
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }

            let mut py_args = vec![
                "--input".into(),
                strip_win_prefix(&resolved_in),
                "--out".into(),
                strip_win_prefix(&out_path),
            ];
            if let Some(m) = mode {
                py_args.push("--mode".into());
                py_args.push(m.to_string());
            }
            if let Some(fps) = args
                .get("fps")
                .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.round() as u64)))
            {
                py_args.push("--fps".into());
                py_args.push(fps.to_string());
            }
            if let Some(max_sec) = args.get("max_sec").and_then(|v| v.as_f64()) {
                py_args.push("--max-sec".into());
                py_args.push(format!("{max_sec}"));
            } else if let Some(d) = args.get("duration_ms").and_then(|v| v.as_f64()) {
                py_args.push("--max-sec".into());
                py_args.push(format!("{:.3}", d / 1000.0));
            }
            if let Some(st) = args.get("start_ms").and_then(|v| v.as_f64()) {
                py_args.push("--start".into());
                py_args.push(format!("{:.3}", st / 1000.0));
            }
            if let Some(m) = args.get("model").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                py_args.push("--model".into());
                py_args.push(m.trim().to_string());
            }
            if let Some(sm) = args.get("smooth").and_then(|v| v.as_f64()) {
                py_args.push("--smooth".into());
                py_args.push(format!("{sm}"));
            }

            let parsed =
                run_python_json_script(&harness_root, "subject_matte.py", &py_args, Some(&abs_dir))
                    .await?;
            Ok(parsed)
        }
        "fetch_wikimedia" => {
            let out_dir = match args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("assets").join("stock"),
            };
            fs::create_dir_all(&out_dir)?;

            let mut queries: Vec<String> = Vec::new();
            if let Some(arr) = args.get("queries").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        queries.push(s.to_string());
                    }
                }
            } else if let Some(single) = args
                .get("queries")
                .or_else(|| args.get("query"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                queries.push(single.to_string());
            }
            if queries.is_empty() {
                anyhow::bail!("Missing 'queries' for fetch_wikimedia");
            }

            let queries_json = serde_json::to_string(&queries)?;
            let mut py_args = vec![
                "--out-dir".into(),
                strip_win_prefix(&out_dir),
                "--queries".into(),
                queries_json,
            ];
            if let Some(per_q) = args.get("per_query").and_then(|v| v.as_u64()) {
                py_args.push("--per-query".into());
                py_args.push(per_q.to_string());
            }

            let parsed = run_python_json_script(
                &harness_root,
                "fetch_wikimedia.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "fetch_icon" => {
            let out_dir = match args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("assets").join("icons"),
            };
            fs::create_dir_all(&out_dir)?;

            let mut queries: Vec<String> = Vec::new();
            if let Some(arr) = args.get("queries").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        queries.push(s.to_string());
                    }
                }
            } else if let Some(single) = args
                .get("queries")
                .or_else(|| args.get("query"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                queries.push(single.to_string());
            }
            if queries.is_empty() {
                anyhow::bail!("Missing 'queries' for fetch_icon");
            }

            let queries_json = serde_json::to_string(&queries)?;
            let mut py_args = vec![
                "--out-dir".into(),
                strip_win_prefix(&out_dir),
                "--queries".into(),
                queries_json,
            ];
            if let Some(prefix) = args
                .get("prefix")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                py_args.push("--prefix".into());
                py_args.push(prefix.to_string());
            }
            if let Some(color) = args
                .get("color")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                py_args.push("--color".into());
                py_args.push(color.to_string());
            }

            let parsed = run_python_json_script(
                &harness_root,
                "icon_fetcher.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "analyze_reference" => {
            let raw_input = args
                .get("input")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'input' for analyze_reference"))?;
            let resolved_in = resolve_project_or_asset_path(
                &abs_dir,
                &harness_root,
                raw_input,
                &["raw", "renders", "assets"],
                false,
            );
            let out_dir = match args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("qa"),
            };
            fs::create_dir_all(&out_dir)?;

            let py_args = vec![
                "--input".into(),
                strip_win_prefix(&resolved_in),
                "--out-dir".into(),
                strip_win_prefix(&out_dir),
            ];
            let parsed = run_python_json_script(
                &harness_root,
                "analyze_reference.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "audio_envelope" => {
            let raw_input = args
                .get("input")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'input' for audio_envelope"))?;
            let resolved_in = resolve_project_or_asset_path(
                &abs_dir,
                &harness_root,
                raw_input,
                &["raw", "audio", "renders"],
                true,
            );
            let out_json = match args
                .get("out_json")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("assets").join("audio_envelope.json"),
            };
            if let Some(parent) = out_json.parent() {
                fs::create_dir_all(parent)?;
            }
            let fps = args.get("fps").and_then(|v| v.as_u64()).unwrap_or(30);
            let py_args = vec![
                "--input".into(),
                strip_win_prefix(&resolved_in),
                "--out-json".into(),
                strip_win_prefix(&out_json),
                "--fps".into(),
                fps.to_string(),
            ];
            let parsed = run_python_json_script(
                &harness_root,
                "audio_envelope.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "fetch_stock" => {
            let out_dir = match args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("assets").join("stock"),
            };
            fs::create_dir_all(&out_dir)?;

            let mut queries: Vec<String> = Vec::new();
            if let Some(arr) = args.get("queries").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        queries.push(s.to_string());
                    }
                }
            } else if let Some(single) = args
                .get("queries")
                .or_else(|| args.get("query"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                queries.push(single.to_string());
            }
            if queries.is_empty() {
                anyhow::bail!("Missing 'queries' for fetch_stock");
            }
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("video");
            let orientation = args
                .get("orientation")
                .and_then(|v| v.as_str())
                .unwrap_or("landscape");
            let per_query = args.get("per_query").and_then(|v| v.as_u64()).unwrap_or(2);

            let py_args = vec![
                "--out-dir".into(),
                strip_win_prefix(&out_dir),
                "--queries".into(),
                serde_json::to_string(&queries)?,
                "--kind".into(),
                kind.into(),
                "--orientation".into(),
                orientation.into(),
                "--per-query".into(),
                per_query.to_string(),
            ];
            let parsed = run_python_json_script(
                &harness_root,
                "fetch_stock.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "check_timeline" => {
            let mut py_args = vec![
                "--project-dir".into(),
                strip_win_prefix(&abs_dir),
                "--harness-root".into(),
                strip_win_prefix(&harness_root),
            ];
            if let Some(plan) = args
                .get("plan")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                py_args.push("--plan".into());
                py_args.push(strip_win_prefix(&resolve_output_path(&abs_dir, plan)));
            }
            let parsed = run_python_json_script(
                &harness_root,
                "check_timeline.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "synth_sfx" => {
            let prompt = args
                .get("prompt")
                .or_else(|| args.get("preset"))
                .or_else(|| args.get("query"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'prompt' or 'preset' for synth_sfx"))?;
            let out_dir = match args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("assets").join("sfx"),
            };
            fs::create_dir_all(&out_dir)?;

            let mut py_args = vec![
                "--out-dir".into(),
                strip_win_prefix(&out_dir),
                "--prompt".into(),
                prompt.to_string(),
            ];
            if let Some(name) = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                py_args.push("--name".into());
                py_args.push(name.to_string());
            }
            if let Some(dur) = args.get("duration_sec").and_then(|v| v.as_f64()) {
                py_args.push("--duration-sec".into());
                py_args.push(format!("{dur:.2}"));
            }
            let parsed = run_python_json_script(
                &harness_root,
                "sfx_synth.py",
                &py_args,
                Some(&abs_dir),
            )
            .await?;
            Ok(parsed)
        }
        "qa_guardrails" => {
            let raw_input = args
                .get("input")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'input' for qa_guardrails"))?;
            let resolved_in = resolve_project_or_asset_path(
                &abs_dir,
                &harness_root,
                raw_input,
                &["renders", "raw"],
                false,
            );

            let out_md = match args
                .get("out_md")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(p) => resolve_output_path(&abs_dir, p),
                None => abs_dir.join("qa").join("qa_report.md"),
            };
            if let Some(parent) = out_md.parent() {
                fs::create_dir_all(parent)?;
            }

            let mut py_args = vec![
                "--input".into(),
                strip_win_prefix(&resolved_in),
                "--out-md".into(),
                strip_win_prefix(&out_md),
            ];
            if let Some(lufs) = args.get("target_lufs").and_then(|v| v.as_f64()) {
                py_args.push("--target-lufs".into());
                py_args.push(format!("{lufs}"));
            }

            let parsed =
                run_python_json_script(&harness_root, "qa_guardrails.py", &py_args, Some(&abs_dir))
                    .await?;
            Ok(parsed)
        }
        "capture_url" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'url' for capture_url"))?;
            let preset = args
                .get("preset")
                .and_then(|v| v.as_str())
                .unwrap_or("mobile-9x16");
            let duration_sec = args
                .get("duration_sec")
                .and_then(|v| v.as_u64())
                .unwrap_or(10);

            let payload = json!({
                "url": url,
                "preset": preset,
                "duration_sec": duration_sec
            });
            let key = ContentCache::compute_key("capture", "playwright-capture", &payload);
            let sup = WorkerSupervisor::new(harness_root);
            let wreq = WorkerRequest {
                job_id: uuid::Uuid::new_v4().to_string(),
                stage: "capture".into(),
                provider: "playwright-capture".into(),
                project_dir: abs_dir.to_string_lossy().into_owned(),
                cache_key: key,
                payload,
            };
            let resp = sup.invoke_ts(&wreq).await?;
            if !resp.ok {
                anyhow::bail!(
                    "{}",
                    resp.error.unwrap_or_else(|| "Browser capture failed".into())
                );
            }
            Ok(resp.outputs)
        }
        "switch_provider" => {
            let stage = args["stage"].as_str().unwrap_or("");
            let provider = args["provider"].as_str().unwrap_or("");
            let cfg_path = dir.join("harness.config.yaml");
            let mut cfg = HarnessConfig::load(&cfg_path)?;
            cfg.set_provider(stage, provider)?;
            cfg.save(&cfg_path)?;
            Ok(json!({ "stage": stage, "active": provider }))
        }
        "cut_fillers" => {
            let mut snap = load_project(dir)?;
            let Some(mut t) = snap.transcript.take() else {
                return Ok(json!({ "cut_count": 0, "note": "No words.json" }));
            };
            // Pure fillers (um/uh/erm) are cut; expressive ones (hmm/ah) stay unless asked for,
            // so tone and reactions survive. Each cut is listed with context so it can be undone.
            let include_expressive = args["include_expressive"].as_bool().unwrap_or(false);
            let mut n = 0usize;
            let mut kept_expressive = 0usize;
            let mut cuts: Vec<Value> = Vec::new();
            let texts: Vec<String> = t.words.iter().map(|w| w.text.clone()).collect();
            for (i, w) in t.words.iter_mut().enumerate() {
                if !w.is_filler || w.cut {
                    continue;
                }
                if !include_expressive && vh_core::transcript::is_expressive_filler(&w.text) {
                    kept_expressive += 1;
                    continue;
                }
                w.cut = true;
                n += 1;
                if cuts.len() < 40 {
                    let before = texts[i.saturating_sub(3)..i].join(" ");
                    let after = texts[(i + 1).min(texts.len())..(i + 4).min(texts.len())].join(" ");
                    cuts.push(json!({ "index": i, "word": w.text, "start_ms": w.start_ms, "context": format!("{before} [{}] {after}", w.text) }));
                }
            }
            t.save(&dir.join("words.json"))?;
            let max_w = snap.config.providers.asr.options.max_words_per_caption;
            fs::write(dir.join("subtitles.srt"), t.to_srt(max_w))?;
            fs::write(dir.join("subtitles.ass"), t.to_ass(&snap.brand, 1920, 1080, max_w))?;
            Ok(json!({
                "cut_count": n,
                "kept_expressive": kept_expressive,
                "cuts": cuts,
                "note": "Restore any cut that carried tone by setting that word's `cut` back to false in words.json. Pauses under 1.2s are kept by default (edit_plan `pacing`: natural | tight | off)."
            }))
        }
        "add_scene" => {
            let mut snap = load_project(dir)?;
            let Some(mut sb) = snap.storyboard.take() else {
                anyhow::bail!("No storyboard.json");
            };
            let title = args["title"].as_str().unwrap_or("New Scene").to_string();
            let prompt = args["prompt"].as_str().unwrap_or(&title).to_string();
            let kind: SceneKind = serde_json::from_value(
                args.get("kind").cloned().unwrap_or_else(|| json!("kinetic-typography")),
            )?;
            let next_start = sb.scenes.iter().map(|s| s.start_ms + s.duration_ms).max().unwrap_or(0);
            let id = format!("scene-{:02}", sb.scenes.len() + 1);
            sb.scenes.push(StoryboardScene {
                id: id.clone(),
                title,
                kind,
                animator: args.get("animator").and_then(|v| v.as_str()).map(String::from),
                animator_reason: Some("Added via Code Mode".into()),
                word_anchor: None,
                start_ms: next_start,
                duration_ms: args.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(4000),
                prompt,
                visual_assets: vec![],
                sfx_cue: Some("pop-ui".into()),
                rendered_clip: None,
                qa_frames: vec![],
            });
            sb.save(&dir.join("storyboard.json"))?;
            Ok(json!({ "scene_id": id }))
        }
        "set_scene_animator" => {
            let scene_id = args["scene_id"].as_str().unwrap_or("");
            let animator = args["animator"].as_str().unwrap_or("auto");
            let mut snap = load_project(dir)?;
            let Some(mut sb) = snap.storyboard.take() else {
                anyhow::bail!("No storyboard.json");
            };
            let Some(sc) = sb.scenes.iter_mut().find(|s| s.id == scene_id) else {
                anyhow::bail!("Scene '{scene_id}' not found");
            };
            sc.animator = Some(animator.to_string());
            sc.animator_reason = args.get("reason").and_then(|v| v.as_str()).map(String::from);
            sb.save(&dir.join("storyboard.json"))?;
            Ok(json!({ "scene_id": scene_id, "animator": animator }))
        }
        "add_zoom" => {
            let zpath = dir.join("zoom_keyframes.json");
            let mut plan = ZoomPlan::load(&zpath)?;
            if let Some(sf) = args.get("source_file").and_then(|v| v.as_str()) {
                plan.source_file = sf.to_string();
            }
            let subject = zoom_subject_for(dir, &args, &plan.source_file);
            let energy = zoom_energy_for(dir, &args);
            let default_scale = if subject == ZoomSubject::Face { 1.12 } else { 1.65 };
            plan.keyframes.push(ZoomKeyframe {
                start_ms: args["start_ms"].as_u64().unwrap_or(1000),
                end_ms: args["end_ms"].as_u64().unwrap_or(4000),
                cx: args["cx"].as_f64().unwrap_or(0.5),
                cy: args["cy"].as_f64().unwrap_or(0.5),
                scale: args["scale"].as_f64().unwrap_or(default_scale),
                easing: args["easing"].as_str().unwrap_or("ease-in-out").to_string(),
                label: args.get("label").and_then(|v| v.as_str()).map(String::from),
            });
            let warnings = review_zoom_plan(&mut plan, subject, energy, args["max_scale"].as_f64(), None);
            plan.save(&zpath)?;
            Ok(json!({
                "keyframes": plan.keyframes.len(),
                "energy": energy.as_str(),
                "source_file": plan.source_file,
                "subject": subject.as_str(),
                "warnings": warnings,
                "next": "After rendering, check the zoom frames on the QA contact sheet (it samples zoom peaks)."
            }))
        }
        "set_zooms" => {
            let zpath = dir.join("zoom_keyframes.json");
            let existing = ZoomPlan::load(&zpath).unwrap_or_default();
            let source_file = args
                .get("source_file")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or(existing.source_file);
            let keyframes: Vec<ZoomKeyframe> = match args.get("keyframes") {
                Some(kfs) => serde_json::from_value(kfs.clone())?,
                None => vec![],
            };
            let mut plan = ZoomPlan {
                source_file,
                keyframes,
            };
            let subject = zoom_subject_for(dir, &args, &plan.source_file);
            let energy = zoom_energy_for(dir, &args);
            let warnings = review_zoom_plan(&mut plan, subject, energy, args["max_scale"].as_f64(), None);
            plan.save(&zpath)?;
            Ok(json!({
                "saved": "zoom_keyframes.json",
                "source_file": plan.source_file,
                "keyframes": plan.keyframes.len(),
                "subject": subject.as_str(),
                "energy": energy.as_str(),
                "warnings": warnings,
                "next": "After rendering, check the zoom frames on the QA contact sheet (it samples zoom peaks)."
            }))
        }
        "apply_zooms" => {
            let zpath = dir.join("zoom_keyframes.json");
            let mut plan = ZoomPlan::load(&zpath)?;
            if let Some(sf) = args.get("source_file").and_then(|v| v.as_str()) {
                plan.source_file = sf.to_string();
            }
            let out = render_smooth_zoom_video(dir, &plan).await?;
            Ok(json!({ "rendered": out.to_string_lossy() }))
        }
        "preview_scene" => {
            let raw_id = args
                .get("scene_id")
                .or_else(|| args.get("id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("scene");
            let scene_id: String = raw_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();

            let html_abs = if let Some(html) = args.get("html").and_then(|v| v.as_str()) {
                let scene_dir = abs_dir.join("scenes").join(&scene_id);
                fs::create_dir_all(&scene_dir)?;
                let p = scene_dir.join("index.html");
                fs::write(&p, html)?;
                p
            } else {
                let rel_html = args["html_path"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| format!("scenes/{scene_id}/index.html"));
                abs_dir.join(&rel_html)
            };

            let width = args["width"].as_u64().unwrap_or(1080);
            let height = args["height"].as_u64().unwrap_or(1920);
            let fps = args["fps"].as_u64().unwrap_or(30);
            let duration_ms = args["duration_ms"].as_u64().unwrap_or(5000);
            let transparent = args["transparent"].as_bool().unwrap_or(false);

            let worker_payload = json!({
                "scene_id": scene_id,
                "html_path": strip_win_prefix(&html_abs),
                "width": width,
                "height": height,
                "fps": fps,
                "duration_ms": duration_ms,
                "transparent": transparent,
                "preview_only": true
            });
            let sup = WorkerSupervisor::new(harness_root);
            let wreq = WorkerRequest {
                job_id: uuid::Uuid::new_v4().to_string(),
                stage: "render_scene_video".into(),
                provider: "playwright-scene-renderer".into(),
                project_dir: strip_win_prefix(&abs_dir),
                cache_key: format!("preview_{scene_id}"),
                payload: worker_payload,
            };
            let resp = sup.invoke_ts(&wreq).await?;
            if !resp.ok {
                anyhow::bail!(
                    "{}",
                    resp.error.unwrap_or_else(|| "Scene preview failed".into())
                );
            }
            Ok(resp.outputs)
        }
        "write_overlay_scene" => {
            let raw_id = args
                .get("scene_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'scene_id' for write_overlay_scene"))?;
            let scene_id: String = raw_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let html = args
                .get("html")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("Missing 'html' content for write_overlay_scene"))?;

            let scene_dir = abs_dir.join("scenes").join(&scene_id);
            fs::create_dir_all(&scene_dir)?;
            let html_abs = scene_dir.join("index.html");
            fs::write(&html_abs, html)?;

            let width = args["width"].as_u64().unwrap_or(1080);
            let height = args["height"].as_u64().unwrap_or(1920);
            let fps = args["fps"].as_u64().unwrap_or(30);
            let duration_ms = args["duration_ms"].as_u64().unwrap_or(3000);
            let transparent = args["transparent"].as_bool().unwrap_or(true);
            let force = args["force"].as_bool().unwrap_or(false);

            let render_out = render_scene_video_cached(
                &abs_dir,
                &harness_root,
                &scene_id,
                &html_abs,
                html,
                width,
                height,
                fps,
                duration_ms,
                transparent,
                force,
            )
            .await?;
            Ok(json!({
                "scene_id": scene_id,
                "html_path": format!("scenes/{scene_id}/index.html"),
                "render": render_out
            }))
        }
        "join_takes" => {
            // Join several recorded takes (different locations/cameras) into ONE normalized A-roll file
            // so the rest of the pipeline (transcribe, cut_fillers, edit plan) works on a single source.
            let takes = args
                .get("files")
                .and_then(|v| v.as_array())
                .filter(|a| !a.is_empty())
                .ok_or_else(|| anyhow::anyhow!("join_takes needs 'files': [\"take1.mp4\", {{\"file\": \"take2.mp4\", \"start_ms\": 500, \"end_ms\": 9000}}]"))?
                .clone();
            let width = args["width"].as_u64().unwrap_or(1080);
            let height = args["height"].as_u64().unwrap_or(1920);
            let fps = args["fps"].as_u64().unwrap_or(30);
            let out_name = args["out"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("aroll.mp4");
            let out_abs = abs_dir.join("raw").join(out_name);
            fs::create_dir_all(abs_dir.join("raw"))?;

            let mut ff: Vec<String> = vec!["-y".into(), "-v".into(), "error".into()];
            let mut filters: Vec<String> = Vec::new();
            let mut concat_in = String::new();
            let mut boundaries: Vec<Value> = Vec::new();
            let mut cursor_ms: f64 = 0.0;
            for (i, t) in takes.iter().enumerate() {
                let (name, st, en) = match t {
                    Value::String(sv) => (sv.clone(), None, None),
                    _ => (
                        t["file"].as_str().unwrap_or_default().to_string(),
                        t["start_ms"].as_u64(),
                        t["end_ms"].as_u64(),
                    ),
                };
                let src = resolve_project_or_asset_path(&abs_dir, &harness_root, &name, &["raw"], false);
                if !src.exists() {
                    anyhow::bail!("join_takes: take not found: {name}");
                }
                if let Some(s0) = st {
                    ff.push("-ss".into());
                    ff.push(format!("{:.3}", s0 as f64 / 1000.0));
                }
                if let (Some(e0), s0) = (en, st.unwrap_or(0)) {
                    ff.push("-t".into());
                    ff.push(format!("{:.3}", e0.saturating_sub(s0) as f64 / 1000.0));
                }
                ff.push("-i".into());
                ff.push(strip_win_prefix(&src));
                // Probe the (trimmed) duration for take boundaries
                let probe = std::process::Command::new("ffprobe")
                    .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
                    .arg(strip_win_prefix(&src))
                    .output()
                    .ok()
                    .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok())
                    .unwrap_or(0.0)
                    * 1000.0;
                let s0 = st.unwrap_or(0) as f64;
                let dur = en.map(|e| e as f64).unwrap_or(probe).min(probe.max(1.0)) - s0;
                boundaries.push(json!({ "take": name, "start_ms": cursor_ms.round() as u64, "end_ms": (cursor_ms + dur.max(0.0)).round() as u64 }));
                cursor_ms += dur.max(0.0);
                filters.push(format!(
                    "[{i}:v]scale={width}:{height}:force_original_aspect_ratio=increase:flags=lanczos,crop={width}:{height},fps={fps},setsar=1,format=yuv420p[v{i}]"
                ));
                let has_audio = std::process::Command::new("ffprobe")
                    .args(["-v", "error", "-select_streams", "a", "-show_entries", "stream=index", "-of", "csv=p=0"])
                    .arg(strip_win_prefix(&src))
                    .output()
                    .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
                    .unwrap_or(false);
                if has_audio {
                    filters.push(format!("[{i}:a]aresample=48000,aformat=channel_layouts=stereo[a{i}]"));
                } else {
                    // Silent take (e.g. a screen recording): pad with silence so the concat stays in sync
                    filters.push(format!(
                        "anullsrc=r=48000:cl=stereo,atrim=duration={:.3}[a{i}]",
                        dur.max(0.04) / 1000.0
                    ));
                }
                concat_in.push_str(&format!("[v{i}][a{i}]"));
            }
            filters.push(format!("{concat_in}concat=n={}:v=1:a=1[v][a]", takes.len()));
            ff.push("-filter_complex".into());
            ff.push(filters.join(";"));
            for a in ["-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "medium", "-crf", "16", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"] {
                ff.push(a.into());
            }
            ff.push(strip_win_prefix(&out_abs));
            let out = tokio::process::Command::new("ffmpeg").args(&ff).output().await?;
            if !out.status.success() {
                anyhow::bail!("join_takes ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).chars().rev().take(600).collect::<String>().chars().rev().collect::<String>());
            }
            Ok(json!({
                "out": format!("raw/{out_name}"),
                "takes": boundaries,
                "next": "Transcribe raw/<out> (Studio auto-transcribe or `cutroom subtitles`), then use it as source_file."
            }))
        }
        "stack_type" => {
            // Stacked editorial kinetic type cards (lead-in + hero word), one alpha .mov per card.
            // Cards with `behind_subject: true` also get a subject matte cut from `matte_source`
            // (a render of the same edit) so the hero word sits behind the speaker.
            let prefix_raw = args
                .get("scene_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("stack");
            let prefix: String = prefix_raw
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();
            let cards = args
                .get("cards")
                .and_then(|v| v.as_array())
                .filter(|a| !a.is_empty())
                .ok_or_else(|| anyhow::anyhow!("stack_type needs a non-empty 'cards' array"))?
                .clone();
            let width = args["width"].as_u64().unwrap_or(1080);
            let height = args["height"].as_u64().unwrap_or(1920);
            let fps = args["fps"].as_u64().unwrap_or(30);
            let force = args["force"].as_bool().unwrap_or(false);
            let mut matte_source = args
                .get("matte_source")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|raw| resolve_project_or_asset_path(&abs_dir, &harness_root, raw, &["renders", "raw"], false));
            let wants_matte = cards.iter().any(|c| c["behind_subject"].as_bool().unwrap_or(false));
            let mut matte_base_note: Option<String> = None;
            let mut matte_offset_ms: u64 = 0;
            if wants_matte && matte_source.is_none() {
                // Auto-render a clean base of the current edit (no burned captions, no overlays) to cut
                // the speaker from, so suppressed captions/old overlays never leak back in via the matte.
                if let Some(mut base) = MasterRenderRequest::load_edit_plan(dir) {
                    vh_core::progress::report(dir, "stack_type", "Rendering a clean copy of the edit to cut the speaker from", 0, 0);
                    base.burn_subtitles = false;
                    base.motion_overlays.clear();
                    base.output_name = Some("matte_base".into());
                    base.draft = false;
                    let snap = load_project(dir)?;
                    // Video-only, fast preset, and only as far as the last behind-subject card ends;
                    // framing stays identical to the final composite (same resolution, same graph).
                    let last_end = cards
                        .iter()
                        .filter(|c| c["behind_subject"].as_bool().unwrap_or(false))
                        .filter_map(|c| c["end_ms"].as_u64().or_else(|| c["start_ms"].as_u64().map(|s| s + 2000)))
                        .max();
                    let first_start = cards
                        .iter()
                        .filter(|c| c["behind_subject"].as_bool().unwrap_or(false))
                        .filter_map(|c| c["start_ms"].as_u64())
                        .min();
                    // The matte base only spans [first card - 400ms, last card end + 300ms]; its t=0
                    // is `matte_offset_ms` on the edit timeline (frames themselves are unchanged).
                    matte_offset_ms = first_start.map(|s| s.saturating_sub(400)).unwrap_or(0);
                    let opts = RenderOpts {
                        video_only: true,
                        intermediate: true,
                        limit_ms: last_end.map(|e| e + 300),
                        start_ms: Some(matte_offset_ms),
                        ..Default::default()
                    };
                    let t0 = std::time::Instant::now();
                    let res = render_master_with(dir, &snap.config, &snap.brand, snap.transcript.as_ref(), &base, &opts).await?;
                    vh_core::compositor::append_render_log(
                        dir,
                        "matte_base",
                        false,
                        t0.elapsed().as_millis() as u64,
                        &Path::new(&res.output_path)
                            .strip_prefix(dir)
                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_else(|_| res.output_path.clone()),
                    );
                    matte_base_note = Some(res.output_path.clone());
                    matte_source = Some(PathBuf::from(res.output_path));
                }
            }
            let matte_model = args
                .get("matte_model")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);

            let template_path = harness_root.join("assets").join("kinetic").join("stack_type.html");
            let template = fs::read_to_string(&template_path).map_err(|e| {
                anyhow::anyhow!("Missing stack_type template '{}': {e}", template_path.display())
            })?;
            let fonts_src = harness_root.join("assets").join("fonts").join("stack");

            let mut overlays: Vec<Value> = Vec::new();
            let mut suppress: Vec<Value> = Vec::new();
            let mut cards_out: Vec<Value> = Vec::new();
            let mut notes: Vec<String> = Vec::new();

            for (i, card) in cards.iter().enumerate() {
                let start_ms = card["start_ms"].as_u64().unwrap_or(0);
                let end_ms = card["end_ms"].as_u64().unwrap_or(start_ms + 2000);
                if end_ms <= start_ms + 100 {
                    notes.push(format!("card {} skipped: end_ms must be > start_ms", i + 1));
                    continue;
                }
                let dur = end_ms - start_ms;
                let scene_id = format!("{prefix}_{}", i + 1);
                let scene_dir = abs_dir.join("scenes").join(&scene_id);
                let fonts_dst = scene_dir.join("fonts");
                fs::create_dir_all(&fonts_dst)?;
                if let Ok(rd) = fs::read_dir(&fonts_src) {
                    for ent in rd.flatten() {
                        let src = ent.path();
                        if src.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("ttf")) == Some(true) {
                            let dst = fonts_dst.join(ent.file_name());
                            if !dst.exists() {
                                let _ = fs::copy(&src, &dst);
                            }
                        }
                    }
                }

                let spec = json!({
                    "width": width,
                    "height": height,
                    "fps": fps,
                    "duration_ms": dur,
                    "card": card
                });
                // Escape `</` so card text can never close the <script> tag
                let spec_js = serde_json::to_string(&spec)?.replace("</", "<\\/");
                let html = template.replace("/*__STACK_SPEC__*/null", &spec_js);
                let html_abs = scene_dir.join("index.html");
                fs::write(&html_abs, &html)?;

                vh_core::progress::report(dir, "stack_type", "Rendering type card", (i + 1) as u32, cards.len() as u32);
                let render = render_scene_video_cached(
                    &abs_dir, &harness_root, &scene_id, &html_abs, &html, width, height, fps, dur, true, force,
                )
                .await?;
                let text_rel = render["artifact_path"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| format!("scenes/{scene_id}_rendered.mov"));
                overlays.push(json!({ "clip_path": text_rel, "start_ms": start_ms, "end_ms": end_ms }));
                suppress.push(json!({ "start_ms": start_ms, "end_ms": end_ms }));

                let mut matte_rel: Option<String> = None;
                if card["behind_subject"].as_bool().unwrap_or(false) {
                    match &matte_source {
                        Some(src) if src.exists() => {
                            let rel = format!("scenes/{scene_id}_matte.mov");
                            let out_abs = abs_dir.join(&rel);
                            let mut py_args = vec![
                                "--input".to_string(),
                                strip_win_prefix(src),
                                "--out".to_string(),
                                strip_win_prefix(&out_abs),
                                "--mode".to_string(),
                                "video".to_string(),
                                "--fps".to_string(),
                                fps.to_string(),
                                "--start".to_string(),
                                format!("{:.3}", start_ms.saturating_sub(matte_offset_ms) as f64 / 1000.0),
                                "--max-sec".to_string(),
                                format!("{:.3}", dur as f64 / 1000.0),
                            ];
                            if let Some(m) = &matte_model {
                                py_args.push("--model".into());
                                py_args.push(m.clone());
                            }
                            vh_core::progress::report(dir, "stack_type", "Cutting the speaker out for card", (i + 1) as u32, cards.len() as u32);
                            let res = run_python_json_script(&harness_root, "subject_matte.py", &py_args, Some(&abs_dir)).await?;
                            if res["ok"].as_bool().unwrap_or(false) {
                                overlays.push(json!({ "clip_path": rel, "start_ms": start_ms, "end_ms": end_ms }));
                                matte_rel = Some(rel);
                            } else {
                                notes.push(format!(
                                    "card {}: matte failed ({}); text will sit in front of the speaker",
                                    i + 1,
                                    res["message"].as_str().unwrap_or("unknown error")
                                ));
                            }
                        }
                        _ => notes.push(format!(
                            "card {}: behind_subject needs edit_plan.json saved first (or pass `matte_source`, a caption-free render of the same edit)",
                            i + 1
                        )),
                    }
                }
                let _ = render;
                cards_out.push(json!({
                    "scene_id": scene_id,
                    "start_ms": start_ms,
                    "end_ms": end_ms,
                    "matte": matte_rel.is_some()
                }));
            }

            // By default write the cards straight into edit_plan.json (replacing this prefix's earlier
            // cards) so the agent never has to resend the whole plan. `apply: false` returns them instead.
            let apply = args["apply"].as_bool().unwrap_or(true);
            if apply {
                if let Some(mut plan) = MasterRenderRequest::load_edit_plan(dir) {
                    let own = format!("scenes/{prefix}_");
                    let old_windows: Vec<(u64, u64)> = plan
                        .motion_overlays
                        .iter()
                        .filter(|o| o.clip_path.starts_with(&own))
                        .map(|o| (o.start_ms, o.end_ms))
                        .collect();
                    plan.motion_overlays.retain(|o| !o.clip_path.starts_with(&own));
                    plan.caption_suppress_ranges
                        .retain(|r| !old_windows.contains(&(r.start_ms, r.end_ms)));
                    let new_overlays: Vec<vh_core::compositor::MotionOverlayPlacement> = serde_json::from_value(json!(overlays))?;
                    let new_suppress: Vec<vh_core::compositor::CaptionSuppressRange> = serde_json::from_value(json!(suppress))?;
                    plan.motion_overlays.extend(new_overlays);
                    plan.caption_suppress_ranges.extend(new_suppress);
                    let version = snapshot_edit_plan_version(&abs_dir, &plan, Some(&format!("stack_type {prefix}")))?;
                    plan.save_edit_plan(dir)?;
                    let lock_snap = load_project(dir).ok();
                    vh_core::compositor::record_picture_lock(
                        dir,
                        lock_snap.as_ref().and_then(|s| s.transcript.as_ref()),
                        plan.silence_policy(),
                    );
                    return Ok(json!({
                        "applied_to": "edit_plan.json",
                        "version": version,
                        "cards": cards_out,
                        "notes": notes,
                        "next": "render_composite"
                    }));
                }
                notes.push("no edit_plan.json yet: returning overlays instead of applying them".into());
            }

            Ok(json!({
                "cards": cards_out,
                "motion_overlays": overlays,
                "caption_suppress_ranges": suppress,
                "notes": notes,
                "matte_base": matte_base_note,
                "next": "Append `motion_overlays` (keep their order: text before its matte) and `caption_suppress_ranges` to edit_plan.json, then render_composite."
            }))
        }
        "render_scene_video" => {
            let scene_id = args["scene_id"].as_str().unwrap_or("scene");
            let rel_html = args["html_path"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| format!("scenes/{scene_id}/index.html"));
            let html_abs = abs_dir.join(&rel_html);
            let html_content = fs::read_to_string(&html_abs)
                .map_err(|e| anyhow::anyhow!("Failed to read scene HTML '{}': {e}", html_abs.display()))?;
            let width = args["width"].as_u64().unwrap_or(1080);
            let height = args["height"].as_u64().unwrap_or(1920);
            let fps = args["fps"].as_u64().unwrap_or(30);
            let duration_ms = args["duration_ms"].as_u64().unwrap_or(3000);
            let transparent = args["transparent"].as_bool().unwrap_or(true);
            let force = args["force"].as_bool().unwrap_or(false);

            render_scene_video_cached(
                &abs_dir,
                &harness_root,
                scene_id,
                &html_abs,
                &html_content,
                width,
                height,
                fps,
                duration_ms,
                transparent,
                force,
            )
            .await
        }
        "save_storyboard" => {
            let sb_val = args.get("storyboard").cloned().unwrap_or(args);
            let sb_path = abs_dir.join("storyboard.json");
            let pretty = serde_json::to_string_pretty(&sb_val)?;
            fs::write(&sb_path, pretty)?;
            let count = sb_val
                .get("scenes")
                .or_else(|| sb_val.get("beats"))
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            Ok(json!({
                "saved": "storyboard.json",
                "beats": count
            }))
        }
        "save_edit_plan" => {
            let note = args
                .get("version_note")
                .and_then(|v| v.as_str())
                .map(String::from);
            let plan_val = args.get("edit_plan").cloned().unwrap_or(args);
            let mut plan: MasterRenderRequest = serde_json::from_value(plan_val)?;
            plan.draft = false; // draft is a per-render switch, never part of the saved plan
            let prev_fp = MasterRenderRequest::load_edit_plan(dir).map(|p| placement_fingerprint(&p));
            let version_id = snapshot_edit_plan_version(&abs_dir, &plan, note.as_deref())?;
            plan.save_edit_plan(dir)?;
            let zoom_plan = ZoomPlan::load(&dir.join("zoom_keyframes.json")).unwrap_or_default();
            let zooms_for_plan: Vec<ZoomKeyframe> =
                if zoom_plan.source_file.is_empty() || zoom_plan.source_file == plan.source_file {
                    zoom_plan.keyframes
                } else {
                    vec![]
                };
            let mut review = vh_core::compositor::review_edit_plan(&plan, &zooms_for_plan, None);
            // Picture lock: overlays/B-roll are timed to the cut timeline. Re-recorded when the
            // director re-places them (placements changed) or none was recorded yet.
            let lock_snap = load_project(dir).ok();
            let lock_t = lock_snap.as_ref().and_then(|s| s.transcript.as_ref());
            let lock_file = dir.join(vh_core::compositor::PICTURE_LOCK_FILE);
            if !plan.motion_overlays.is_empty()
                && (!lock_file.exists() || prev_fp.as_deref() != Some(placement_fingerprint(&plan).as_str()))
            {
                vh_core::compositor::record_picture_lock(dir, lock_t, plan.silence_policy());
            }
            if let Some(w) = vh_core::compositor::picture_lock_warning(dir, lock_t, &plan) {
                review.push(w);
            }
            Ok(json!({
                "saved": "edit_plan.json",
                "version": version_id,
                "review": review,
                "source_file": plan.source_file,
                "aspect_ratio": plan.aspect_ratio,
                "broll_clips": plan.broll_clips.len(),
                "motion_overlays": plan.motion_overlays.len(),
                "sfx_cues": plan.sfx_cues.len(),
                "effects": plan.effects.len(),
                "color_grade": plan.color_grade,
                "lut_file": plan.lut_file,
                "music_file": plan.music_file,
                "frame_scale": plan.frame_scale,
                "frame_y": plan.frame_y,
                "frame_fit": plan.frame_fit
            }))
        }
        "list_edit_versions" => {
            let versions = list_edit_plan_versions(&abs_dir);
            Ok(json!({ "versions": versions, "count": versions.len() }))
        }
        "restore_edit_version" => {
            let ver = args
                .get("version")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Missing 'version' (e.g. 'v2') for restore_edit_version"))?;
            let safe_ver: String = ver
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            let vpath = abs_dir
                .join("versions")
                .join(format!("edit_plan_{safe_ver}.json"));
            if !vpath.exists() {
                anyhow::bail!("Edit plan version '{safe_ver}' not found");
            }
            // Snapshot current edit_plan before restoring so rollback is always reversible!
            if let Some(cur) = MasterRenderRequest::load_edit_plan(&abs_dir) {
                let _ = snapshot_edit_plan_version(&abs_dir, &cur, Some("pre-restore backup"));
            }
            let raw = fs::read_to_string(&vpath)?;
            let parsed: Value = serde_json::from_str(&raw)?;
            let plan_val = parsed.get("edit_plan").cloned().unwrap_or(parsed);
            let plan: MasterRenderRequest = serde_json::from_value(plan_val)?;
            plan.save_edit_plan(dir)?;
            Ok(json!({
                "restored": safe_ver,
                "saved": "edit_plan.json",
                "broll_clips": plan.broll_clips.len(),
                "motion_overlays": plan.motion_overlays.len(),
                "sfx_cues": plan.sfx_cues.len()
            }))
        }
        "preview_frames" => {
            let snap = load_project(dir)?;
            let times: Vec<u64> = args
                .get("times_ms")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|t| t.as_f64().map(|f| f.max(0.0) as u64)).collect())
                .unwrap_or_default();
            if times.is_empty() || times.len() > 9 {
                anyhow::bail!("preview_frames needs 'times_ms': 1 to 9 output-timeline timestamps in ms");
            }
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(540) as u32;
            let mut plan_override = args.get("edit_plan").cloned().unwrap_or_else(|| json!({}));
            if let Some(o) = plan_override.as_object_mut() {
                o.remove("draft");
            }
            let plan = merge_plan_with_saved(dir, &plan_override)?;
            let res = render_preview_frames(dir, &snap.config, &snap.brand, snap.transcript.as_ref(), &plan, &times, width).await?;
            let mut out = serde_json::to_value(res)?;
            if let (Some(obj), Some(w)) = (
                out.as_object_mut(),
                vh_core::compositor::picture_lock_warning(dir, snap.transcript.as_ref(), &plan),
            ) {
                obj.insert("warnings".into(), json!([w]));
            }
            Ok(out)
        }
        "render_composite" => {
            let snap = load_project(dir)?;
            let plan = merge_plan_with_saved(dir, &args)?;
            let res = render_master_mp4(dir, &snap.config, &snap.brand, snap.transcript.as_ref(), &plan).await?;
            let mut out = serde_json::to_value(res)?;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("draft".into(), json!(plan.draft));
                if let Some(w) = vh_core::compositor::picture_lock_warning(dir, snap.transcript.as_ref(), &plan) {
                    obj.insert("warnings".into(), json!([w]));
                }
            }
            Ok(out)
        }
        "qa" => {
            let snap = load_project(dir)?;
            let r = audit_project(dir, &snap.config, snap.transcript.as_ref(), snap.storyboard.as_ref(), Some(&snap.timeline));
            Ok(json!({ "passed": r.passed, "summary": r.summary, "issue_count": r.issues.len() }))
        }
        "set_media_role" => {
            let file = args
                .get("file")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("Missing 'file' for set_media_role"))?;
            let role = args.get("role").and_then(|v| v.as_str()).unwrap_or("auto");
            let file = file.trim_start_matches("raw/");
            if !abs_dir.join("raw").join(file).is_file() {
                anyhow::bail!("raw/{file} not found");
            }
            let canonical = vh_core::media_roles::set_role(&abs_dir, file, role)?;
            Ok(json!({ "file": format!("raw/{file}"), "role": canonical }))
        }
        "export_otio" => {
            let snap = load_project(dir)?;
            let tl = if let Some(plan) = MasterRenderRequest::load_edit_plan(&abs_dir) {
                let fallback_ms = snap.transcript.as_ref().map(|t| t.duration_ms).unwrap_or(0);
                vh_core::timeline::Timeline::from_edit_plan(
                    &abs_dir,
                    &harness_root,
                    &snap.config.project.name,
                    snap.config.project.fps,
                    &plan,
                    fallback_ms,
                )
            } else {
                snap.timeline.clone()
            };
            let out = abs_dir.join("timeline.otio");
            let otio_json = serde_json::to_string_pretty(&tl.to_otio_json())?;
            fs::write(&out, &otio_json)?;
            let _ = fs::create_dir_all(abs_dir.join("renders"));
            let _ = fs::write(abs_dir.join("renders").join("timeline.otio"), &otio_json);
            Ok(json!({
                "otio_path": out.to_string_lossy(),
                "tracks": tl.tracks.iter().filter(|t| !t.clips.is_empty()).count(),
                "clips": tl.tracks.iter().map(|t| t.clips.len()).sum::<usize>()
            }))
        }
        other => anyhow::bail!("Unknown Code Mode op: '{other}'"),
    }
}

/// Content-addressed Playwright scene render: skips re-rendering unchanged scenes on disk so
/// multi-scene builds survive interruptions, token limits, and single-beat tweaks.
#[allow(clippy::too_many_arguments)]
async fn render_scene_video_cached(
    abs_dir: &Path,
    harness_root: &Path,
    scene_id: &str,
    html_abs: &Path,
    html_content: &str,
    width: u64,
    height: u64,
    fps: u64,
    duration_ms: u64,
    transparent: bool,
    force: bool,
) -> Result<Value> {
    let out_ext = if transparent { "mov" } else { "mp4" };
    let expected_rel = format!("scenes/{scene_id}_rendered.{out_ext}");
    let expected_abs = abs_dir.join(&expected_rel);

    let cache_payload = json!({
        "scene_id": scene_id,
        "html_content": html_content,
        "width": width,
        "height": height,
        "fps": fps,
        "duration_ms": duration_ms,
        "transparent": transparent
    });
    let key = ContentCache::compute_key("render_scene_video", "playwright", &cache_payload);

    if !force {
        if let Ok(cache) = ContentCache::open(abs_dir) {
            if let Some(entry) = cache.get(&key) {
                let cached_path = PathBuf::from(&entry.output_path);
                if cached_path.exists() && expected_abs.exists() {
                    let total_frames = (((duration_ms as f64 / 1000.0) * fps as f64).round() as u64).max(1);
                    return Ok(json!({
                        "scene_id": scene_id,
                        "artifact_path": expected_rel,
                        "absolute_path": strip_win_prefix(&expected_abs),
                        "transparent": transparent,
                        "width": width,
                        "height": height,
                        "fps": fps,
                        "total_frames": total_frames,
                        "cached": true
                    }));
                }
            }
        }
    }

    let scene_started = std::time::Instant::now();
    let detected_encoder = if transparent {
        "png".to_string()
    } else {
        tokio::task::spawn_blocking(vh_core::ffmpeg::detect_h264_encoder)
            .await
            .map(|e| e.ffmpeg_name().to_string())
            .unwrap_or_else(|_| "libx264".to_string())
    };
    let worker_payload = json!({
        "scene_id": scene_id,
        "html_path": strip_win_prefix(html_abs),
        "width": width,
        "height": height,
        "fps": fps,
        "duration_ms": duration_ms,
        "transparent": transparent,
        "video_encoder": detected_encoder
    });
    let sup = WorkerSupervisor::new(harness_root.to_path_buf());
    let wreq = WorkerRequest {
        job_id: uuid::Uuid::new_v4().to_string(),
        stage: "render_scene_video".into(),
        provider: "playwright-scene-renderer".into(),
        project_dir: strip_win_prefix(abs_dir),
        cache_key: key.clone(),
        payload: worker_payload,
    };
    let resp = sup.invoke_ts(&wreq).await?;
    if !resp.ok {
        anyhow::bail!(
            "{}",
            resp.error.unwrap_or_else(|| "Scene render failed".into())
        );
    }

    if let Ok(cache) = ContentCache::open(abs_dir) {
        let out_abs = resp
            .outputs
            .get("absolute_path")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| strip_win_prefix(&expected_abs));
        let created_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs().to_string())
            .unwrap_or_default();
        let _ = cache.put(&CacheEntry {
            key,
            stage: "render_scene_video".into(),
            provider: "playwright-scene-renderer".into(),
            output_path: out_abs,
            created_at,
        });
    }

    vh_core::compositor::append_render_log(
        abs_dir,
        "scene",
        false,
        scene_started.elapsed().as_millis() as u64,
        &expected_rel,
    );
    let mut outputs = resp.outputs;
    if let Some(obj) = outputs.as_object_mut() {
        obj.insert("cached".into(), json!(false));
    }
    Ok(outputs)
}

/// Saved edit plan (if any) with `overrides` merged over it (null values ignored), like render_composite.
fn merge_plan_with_saved(dir: &Path, overrides: &Value) -> Result<MasterRenderRequest> {
    if let Some(existing) = MasterRenderRequest::load_edit_plan(dir) {
        let mut merged = serde_json::to_value(existing)?;
        if let (Some(base_obj), Some(override_obj)) = (merged.as_object_mut(), overrides.as_object()) {
            for (k, v) in override_obj {
                if !v.is_null() {
                    base_obj.insert(k.clone(), v.clone());
                }
            }
        }
        Ok(serde_json::from_value(merged)?)
    } else {
        Ok(serde_json::from_value::<MasterRenderRequest>(overrides.clone())?)
    }
}

/// Fingerprint of overlay / B-roll placements, to tell whether the director re-timed them.
fn placement_fingerprint(plan: &MasterRenderRequest) -> String {
    let mut s = String::new();
    for o in &plan.motion_overlays {
        s.push_str(&format!("o|{}|{}|{};", o.clip_path, o.start_ms, o.end_ms));
    }
    for b in &plan.broll_clips {
        s.push_str(&format!("b|{}|{}|{};", b.file, b.start_ms, b.end_ms));
    }
    s
}

/// Persist a non-destructive snapshot of `edit_plan.json` into `<project>/versions/edit_plan_vN.json`.
fn snapshot_edit_plan_version(
    project_dir: &Path,
    plan: &MasterRenderRequest,
    note: Option<&str>,
) -> Result<String> {
    let ver_dir = project_dir.join("versions");
    fs::create_dir_all(&ver_dir)?;
    let mut max_n: u64 = 0;
    if let Ok(entries) = fs::read_dir(&ver_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if let Some(rest) = name
                    .strip_prefix("edit_plan_v")
                    .and_then(|s| s.strip_suffix(".json"))
                {
                    if let Ok(n) = rest.parse::<u64>() {
                        max_n = max_n.max(n);
                    }
                }
            }
        }
    }
    let next_n = max_n + 1;
    let ver_id = format!("v{next_n}");
    let payload = json!({
        "version": ver_id,
        "saved_at_unix": unix_secs_stamp(),
        "note": note.unwrap_or(""),
        "edit_plan": plan
    });
    fs::write(
        ver_dir.join(format!("edit_plan_{ver_id}.json")),
        serde_json::to_string_pretty(&payload)?,
    )?;
    Ok(ver_id)
}

/// List non-destructive edit plan snapshots in chronological order (newest first).
fn list_edit_plan_versions(project_dir: &Path) -> Vec<Value> {
    let ver_dir = project_dir.join("versions");
    let Ok(entries) = fs::read_dir(&ver_dir) else {
        return Vec::new();
    };
    let mut rows: Vec<(u64, Value)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(num_str) = name
            .strip_prefix("edit_plan_v")
            .and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        let Ok(num) = num_str.parse::<u64>() else {
            continue;
        };
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                let ep = val.get("edit_plan").unwrap_or(&val);
                rows.push((
                    num,
                    json!({
                        "version": format!("v{num}"),
                        "saved_at_unix": val.get("saved_at_unix").and_then(|v| v.as_u64()).unwrap_or(0),
                        "note": val.get("note").and_then(|v| v.as_str()).unwrap_or(""),
                        "broll_clips": ep.get("broll_clips").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                        "sfx_cues": ep.get("sfx_cues").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                        "music_volume": ep.get("music_volume")
                    }),
                ));
            }
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    rows.into_iter().map(|(_, v)| v).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cutroom_search_lists_all_multimodal_ops() {
        let res = dispatch_code_mode("cutroom_search", json!({})).await.unwrap();
        let ops: Vec<&str> = res["ops"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for required in [
            "render_slides",
            "tts_kokoro",
            "beat_detect",
            "shot_sheets",
            "subject_matte",
            "fetch_wikimedia",
            "fetch_stock",
            "fetch_icon",
            "analyze_reference",
            "audio_envelope",
            "check_timeline",
            "synth_sfx",
            "save_storyboard",
            "list_edit_versions",
            "restore_edit_version",
            "qa_guardrails",
            "read_brand_memory",
            "save_brand_memory",
            "list_skills",
            "read_skill",
        ] {
            assert!(ops.contains(&required), "Missing op in cutroom_search: {required}");
        }
    }

    #[tokio::test]
    async fn mcp_skills_and_brand_memory_ops_roundtrip() {
        let root = std::env::temp_dir().join(format!(
            "cutroom_mcp_test_{}",
            uuid::Uuid::new_v4()
        ));
        let proj = root.join("projects").join("demo");
        fs::create_dir_all(root.join("workers").join("ts")).unwrap();
        fs::create_dir_all(root.join("skills").join("dropin-pack").join("scripts")).unwrap();
        fs::create_dir_all(&proj).unwrap();

        fs::write(root.join("skills").join("flat-pack.md"), "# Flat Pack\nDetails\n").unwrap();
        fs::write(
            root.join("skills").join("dropin-pack").join("SKILL.md"),
            "---\nname: dropin-pack\ndescription: Community drop-in pack\n---\n# Drop-In\n",
        )
        .unwrap();

        let listed = run_action(&proj, "list_skills", json!({})).await.unwrap();
        let skills = listed["skills"].as_array().unwrap();
        assert_eq!(skills.len(), 2);
        let dropin = skills.iter().find(|s| s["name"] == "dropin-pack").unwrap();
        assert_eq!(dropin["kind"], "dir");
        assert_eq!(dropin["has_scripts"], true);
        assert_eq!(dropin["has_assets"], false);

        let read_dir = run_action(&proj, "read_skill", json!({ "name": "dropin-pack" }))
            .await
            .unwrap();
        assert_eq!(read_dir["kind"], "dir");
        assert!(read_dir["content"].as_str().unwrap().contains("# Drop-In"));

        let read_flat = run_action(&proj, "read_skill", json!({ "name": "flat-pack" }))
            .await
            .unwrap();
        assert_eq!(read_flat["kind"], "file");

        // Brand kit is opt-in: the AI can neither read nor change it until the user shares it.
        let hidden = run_action(&proj, "read_brand_memory", json!({})).await.unwrap();
        assert_eq!(hidden["disabled"], true);
        assert!(run_action(&proj, "save_brand_memory", json!({ "append_note": "x" })).await.is_err());
        vh_core::workspace::set_brand_kit_shared(&root, true).unwrap();

        let saved = run_action(
            &proj,
            "save_brand_memory",
            json!({
                "brand": { "handle": "@cutroom" },
                "append_note": "Keep hooks under 2 seconds",
                "blacklist": "- stock handshakes"
            }),
        )
        .await
        .unwrap();
        assert_eq!(saved["ok"], true);
        assert_eq!(saved["brand"]["handle"], "@cutroom");
        assert!(saved["notes"].as_str().unwrap().contains("- Keep hooks under 2 seconds"));

        let loaded = run_action(&proj, "read_brand_memory", json!({})).await.unwrap();
        assert_eq!(loaded["brand"]["handle"], "@cutroom");
        assert!(loaded["blacklist"].as_str().unwrap().contains("stock handshakes"));

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn scene_render_hits_content_cache_without_spawning_worker() {
        let root = std::env::temp_dir().join(format!("cutroom_scene_cache_{}", uuid::Uuid::new_v4()));
        let proj = root.join("projects").join("demo");
        let scene_dir = proj.join("scenes").join("beat_01");
        fs::create_dir_all(&scene_dir).unwrap();

        let html = "<!doctype html><html><body>Beat 1</body></html>";
        let html_abs = scene_dir.join("index.html");
        fs::write(&html_abs, html).unwrap();

        let rendered_abs = proj.join("scenes").join("beat_01_rendered.mov");
        fs::write(&rendered_abs, b"fake-mov-data").unwrap();

        let cache_payload = json!({
            "scene_id": "beat_01",
            "html_content": html,
            "width": 1080u64,
            "height": 1920u64,
            "fps": 30u64,
            "duration_ms": 3000u64,
            "transparent": true
        });
        let key = ContentCache::compute_key("render_scene_video", "playwright", &cache_payload);
        let cache = ContentCache::open(&proj).unwrap();
        cache
            .put(&CacheEntry {
                key,
                stage: "render_scene_video".into(),
                provider: "playwright-scene-renderer".into(),
                output_path: strip_win_prefix(&rendered_abs),
                created_at: "1".into(),
            })
            .unwrap();

        let out = render_scene_video_cached(
            &proj, &root, "beat_01", &html_abs, html, 1080, 1920, 30, 3000, true, false,
        )
        .await
        .unwrap();
        assert_eq!(out["cached"], true);
        assert_eq!(out["artifact_path"], "scenes/beat_01_rendered.mov");

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn edit_plan_versioning_and_nested_skill_rules_work() {
        let root = std::env::temp_dir().join(format!("cutroom_ver_test_{}", uuid::Uuid::new_v4()));
        let proj = root.join("projects").join("demo");
        fs::create_dir_all(root.join("workers").join("ts")).unwrap();
        fs::create_dir_all(root.join("skills").join("motion-craft").join("rules")).unwrap();
        fs::create_dir_all(&proj).unwrap();

        fs::write(
            root.join("skills").join("motion-craft").join("rules").join("maps-geo.md"),
            "# Geo Maps Rule\nUse CutroomMaps.\n",
        )
        .unwrap();

        let rule_doc = run_action(&proj, "read_skill", json!({ "name": "motion-craft/rules/maps-geo" }))
            .await
            .unwrap();
        assert!(rule_doc["content"].as_str().unwrap().contains("CutroomMaps"));

        let s1 = run_action(
            &proj,
            "save_edit_plan",
            json!({ "source_file": "raw/vo.wav", "music_volume": 0.14, "version_note": "first cut" }),
        )
        .await
        .unwrap();
        assert_eq!(s1["version"], "v1");

        let s2 = run_action(
            &proj,
            "save_edit_plan",
            json!({ "source_file": "raw/vo.wav", "music_volume": 0.30, "version_note": "louder music" }),
        )
        .await
        .unwrap();
        assert_eq!(s2["version"], "v2");

        let listed = run_action(&proj, "list_edit_versions", json!({})).await.unwrap();
        assert_eq!(listed["count"], 2);

        let restored = run_action(&proj, "restore_edit_version", json!({ "version": "v1" }))
            .await
            .unwrap();
        assert_eq!(restored["restored"], "v1");
        let loaded = MasterRenderRequest::load_edit_plan(&proj).unwrap();
        assert!((loaded.music_volume.unwrap() - 0.14).abs() < 1e-6);

        let _ = fs::remove_dir_all(&root);
    }
}
