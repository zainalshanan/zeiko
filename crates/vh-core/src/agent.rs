use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Stdio;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStreamEvent {
    /// "status" | "tool_start" | "tool_done" | "text" | "refresh" | "done" | "error"
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Pairs a `tool_done` with its `tool_start` when an agent runs tools in parallel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<String>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliAgentInfo {
    pub id: String,
    pub label: String,
    pub binary: String,
    pub available: bool,
    pub path: Option<String>,
    pub auth_model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTurnResult {
    pub ok: bool,
    pub driver: String,
    pub output: String,
    pub stderr: String,
    pub duration_ms: u64,
}

/// Detect installed local AI coding CLIs (Bring Your Own Subscription, T3-Code style).
pub fn detect_cli_agents() -> Vec<CliAgentInfo> {
    let specs = [
        ("claude", "Claude Code", "claude", "Anthropic Claude subscription"),
        ("gemini", "Gemini CLI", "gemini", "Google / Gemini subscription"),
        ("agy", "Antigravity CLI", "agy", "Antigravity / Gemini subscription"),
        ("codex", "Codex CLI", "codex", "OpenAI ChatGPT / Codex subscription"),
    ];

    specs
        .into_iter()
        .map(|(id, label, bin, auth_model)| {
            let found = which::which(bin).ok();
            CliAgentInfo {
                id: id.into(),
                label: label.into(),
                binary: bin.into(),
                available: found.is_some(),
                path: found.map(|p| p.to_string_lossy().into_owned()),
                auth_model: auth_model.into(),
            }
        })
        .collect()
}

fn resolve_target_bin(harness_root: &Path, name: &str) -> std::path::PathBuf {
    let bin_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    // Installed app: the binaries sit next to each other (Contents/MacOS, Program Files…).
    // From source: cargo puts them together in target/<profile> too.
    if let Some(sibling) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(&bin_name)))
        .filter(|p| p.is_file())
    {
        return sibling;
    }
    let debug = harness_root.join("target").join("debug").join(&bin_name);
    if debug.exists() {
        return debug;
    }
    let release = harness_root.join("target").join("release").join(&bin_name);
    if release.exists() {
        return release;
    }
    debug
}

/// Build the director brief every CLI (Claude Code, Gemini CLI, Antigravity, Codex) receives: how Cutroom works,
/// every style pack on disk, the style-selection rules, the user's extra folders, brand memory and the request.
fn build_harness_prompt(project_dir: &Path, harness_root: &Path, user_prompt: &str) -> String {
    let cli_bin = resolve_target_bin(harness_root, "cutroom");
    let sdk_path = harness_root.join("sdk").join("cutroom.d.ts");
    // The brand kit is opt-in (Settings → Brand kit); without consent the director gets none of it.
    let brand_block = if crate::workspace::brand_kit_shared(harness_root) {
        crate::workspace::build_brand_memory_prompt_block(harness_root)
            .map(|b| format!("{b}\n\n"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let style_block = crate::workspace::build_style_catalog_prompt_block(harness_root);
    let folders = crate::workspace::read_workspace_folders(harness_root);
    let folders_block = if folders.is_empty() {
        String::new()
    } else {
        format!(
            "- Extra folders the user shared with you (read and write freely, e.g. client repos and brand assets):\n{}\n",
            folders.iter().map(|f| format!("  * {f}")).collect::<Vec<_>>().join("\n")
        )
    };

    format!(
        "You are the AI director inside Cutroom, a desktop video and content studio. The user talks to you; the Cutroom app is only a live view of the project folder you work in. Anything you can do as a coding agent (files, shell, Python, FFmpeg, Playwright, any MCP server, any skill) you can use here.\n\n\
         HOW CUTROOM WORKS (folder-based, like a code repo):\n\
         - The project folder is the source of truth. Put finished videos in `renders/`, carousels/decks in `slides/`, thumbnails in `covers/`, frame check sheets in `qa/`, scenes in `scenes/`. The app shows whatever is in those folders.\n\
         - `edit_plan.json`, `zoom_keyframes.json` and `words.json` drive the built-in compositor and the app's timeline. The `cutroom` MCP tools are fast shortcuts, not a cage: use raw FFmpeg, Remotion, Manim, Python or other MCP servers (image/video generators etc.) whenever that gives a better result.\n\
         - The user watches your work live. Before each group of tool calls, write one short plain sentence saying what you're about to do and why. Finish with a short summary: what you made, the output file names, and anything the user should check.\n\n\
         {brand_block}\
         - Project folder: {proj}\n\
         - Cutroom folder (skills, assets, brand kit): {root}\n\
         {folders_block}\
         - CLI binary: {cli}\n\
         - Compact SDK spec: {sdk}\n\n\
         {style_block}\n\n\
         CHOOSING A STYLE:\n\
         1. The user picked or named exactly ONE style pack -> use only that pack. Load it with `read_skill` and follow it; don't blend in others unless asked.\n\
         2. The user asked for several styles, \"variants\", \"versions\" or \"options\" -> make one separate version per style. Render each with `render_composite` and pass the style's settings (caption_style, color_grade, effects, overlays, music...) as overrides plus `output_name: \"<style-id>\"`, so files land side by side as `renders/final_<clip>_<aspect>_<style-id>.mp4` and nothing overwrites. Save each variant's settings to `variants/<style-id>.json` so it can be re-rendered. Finish with a short comparison of the versions.\n\
         3. No style specified -> you choose. Pick the best fit for the footage and audience (and the brand kit, if one is provided above), mix elements from several packs, or invent your own look. Say which you chose and why in one line.\n\
         4. Style packs are guidance, not templates: keep the user's content, brand and request first.\n\n\
         MCP CODE MODE TOOLS (`cutroom` server):\n\
         - `cutroom_search`: inspect ops, presets, and providers.\n\
         - `cutroom_execute`: run multi-step batches in ONE round-trip. Available ops:\n\
           * `list_project_state` — raw/, renders/, scenes/, slides/, covers/, qa/, assets/sfx/, assets/music/, edit_plan.json, zoom_keyframes.json, and post-trim remapped word timings.\n\
           * `list_skills` / `read_skill` — every flat `skills/<name>.md` and drop-in `skills/<name>/SKILL.md` pack.\n\
           * `read_brand_memory` / `save_brand_memory` — the user's brand kit and rules, only if they turned sharing on (otherwise these return `disabled`; don't ask for it).\n\
           * `cut_fillers` / `fix_subtitles` — mark fillers cut, fix misheard words, merge split tokens in words.json and regenerate .srt/.ass.\n\
           * `tts_kokoro` — local Kokoro voiceover WAV (`raw/vo_<ts>.wav`) plus optional word timings (`write_words: true`) for faceless videos.\n\
           * `beat_detect` — music BPM, beat grid, section energy and drops (`beats.json`) for beat-synced edits.\n\
           * `shot_sheets` — keyframe contact sheets from raw footage for choosing takes and b-roll.\n\
           * `subject_matte` — foreground subject alpha matte (image or video) for text-behind-subject and layered depth.\n\
           * `fetch_wikimedia` — Wikimedia Commons photography and archival visuals into project assets.\n\
           * `fetch_sfx` — download royalty-free SFX or music on demand (`{{ query, name, kind: 'sfx'|'music' }}`).\n\
           * `capture_url` — record a live website as b-roll (`{{ url, preset: 'mobile-9x16'|'desktop-16x9', duration_sec }}`).\n\
           * `render_slides` — HTML carousels, decks or 4-up thumbnails to PNG/JPEG slides, `sheet.png` and optional `deck.pdf` (`slides/<deck_id>/` or `covers/<deck_id>/`).\n\
           * `write_overlay_scene` — write a HyperFrames HTML/CSS/SVG/GSAP overlay to `scenes/<scene_id>/index.html` and render it to alpha `.mov` in one step (1080x1920 for 9:16 or 1920x1080 for 16:9; transparent background; expose `window.__VH_SEEK__(frame)`).\n\
           * `render_scene_video` — render a HyperFrames scene to a full-screen `.mp4` (`transparent: false`, e.g. 3D device product demos used as b-roll) or an alpha `.mov` (`transparent: true`).\n\
           * `set_zooms` / `add_zoom` — write `zoom_keyframes.json` for smooth zooms and multi-point pans.\n\
           * `save_edit_plan` — save the full `edit_plan.json` (the version shown in the app).\n\
           * `render_composite` — composite all tracks into the final MP4 plus a 6-frame `qa/contact_*.png`. Accepts any edit-plan field as a one-off override and `output_name` for variants.\n\
           * `qa_guardrails` — loudness (-14 LUFS), black frames, clipping and pacing checks (`qa/qa_report.md`).\n\
           * `qa` / `export_otio` / `switch_provider` / `doctor`\n\n\
         COMPOSITOR CONTROLS (`edit_plan.json` / `render_composite` overrides):\n\
         - Captions (`caption_style`): `hormozi-pop` | `karaoke-read` | `box-pill` | `viral-bounce` | `minimal-clean`\n\
         - Color (`color_grade`): `cinematic` | `moody` | `vibrant` | `warm`\n\
         - Timed effects (`effects: [{{ kind, at_ms, duration_ms }}]`): `flash` | `bw-punch` | `shake` | `whip-zoom` | `vignette` | `film-grain` | `rgb-split` | `blur-focus` | `letterbox` | `punch-cut`\n\
         - B-roll (`broll_clips: [{{ file, start_ms, end_ms, layout, j_cut_ms, l_cut_ms }}]`), layouts: `fullscreen` | `split-top` | `pip-corner` | `card-top` | `before-after` (main clip = before, b-roll = after, stacked or side by side) | `wipe-reveal` (b-roll wipes in over the main clip); `j_cut_ms` leads the visual before the audio beat, `l_cut_ms` trails it.\n\
         - Framing: `focus_x` / `frame_y` (0..1), `frame_scale` (0.4..2.5), `frame_fit` (`fill` | `fit-blur` | `fit-dark`), `flip_horizontal`. `zoom_keyframes.json`: `{{ source_file, keyframes: [{{ start_ms, end_ms, cx, cy, scale, easing, label }}] }}`; adjacent keyframes crossfade into smooth pans.\n\
         - Sound effects (`sfx_cues: [{{ kind, at_ms, volume }}]` from `assets/sfx/`), e.g. `message_pop`, `imessage_ding_real`, `whoosh_real`, `swoosh_transition`, `camera_shutter_real`, `boom_impact_real`, `pop_real`, `cash_register`, `bell_ding`, `typing_click`, `glitch_cut`, `tension_riser`; anything else via `fetch_sfx`.\n\
         - Music (`music_file` + `music_volume`, default 0.16, auto-ducked under speech) from `assets/music/` or `fetch_sfx` with `kind: 'music'`.\n\n\
         WORKFLOW:\n\
         1. Start with `list_project_state` (clips, audio, slides, assets, `script.md`, post-trim timings). Align b-roll, overlays, zooms, effects and sound to the remapped timeline.\n\
         2. Decide whether to ask first. If the user just uploaded footage with an open-ended request, asked you to plan, or the goal/CTA is unclear, reply with a one-line audit of the footage, 2–3 style directions (mark one [Recommended]) and at most 3 short questions, then wait. If they gave a clear request, picked a style, or said `Auto`/`Go`, do the whole job now. The `director-storyboard` skill has the details.\n\
         3. Check `words.json` against the script and context: fix misheard words, brand names and domains, merge split tokens, and mark fillers, stutters and repeated takes `cut: true` (keep the best take).\n\
         4. Build the visuals for the chosen style. When showcasing a website, app or product, pull real colors, logos and screenshots from any repo or URL the user gave into `assets/brand/` (the `apple-product-demo` and `remotion-hyperframes` skills cover 3D device demos). Keep effects intentional (about 3–5 per minute) and give every sound effect a visible cause.\n\
         5. Save with `save_edit_plan` and render with `render_composite` (or `render_slides` for carousels and thumbnails).\n\
         6. Check every render: open the `qa/contact_*.png` (or `sheet.png`) and run `qa_guardrails` on videos. Fix framing, caption safe zones, overlay contrast or b-roll layout problems and re-render before you finish.\n\n\
         USER REQUEST:\n{req}",
        brand_block = brand_block,
        style_block = style_block,
        folders_block = folders_block,
        proj = project_dir.display(),
        root = harness_root.display(),
        cli = cli_bin.display(),
        sdk = sdk_path.display(),
        req = user_prompt
    )
}

/// `--add-dir`-style flags giving an agent the Cutroom folder plus every folder the user shared.
fn workspace_dirs(clean_root: &str, harness_root: &Path) -> Vec<String> {
    let mut dirs = vec![clean_root.to_string()];
    for f in crate::workspace::read_workspace_folders(harness_root) {
        if !dirs.iter().any(|d| d.eq_ignore_ascii_case(&f)) {
            dirs.push(f);
        }
    }
    dirs
}

fn prepare_mcp_and_paths(project_dir: &Path, harness_root: &Path) -> (String, String, String) {
    // Write MCP config pointing to cutroom-mcp so Claude Code can invoke Code Mode tools directly!
    let mcp_bin = resolve_target_bin(harness_root, "cutroom-mcp");
    let mcp_cfg_path = project_dir.join(".vh-cache").join("mcp-config.json");
    if let Some(parent) = mcp_cfg_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Strip Windows \\?\ prefix so MCP JSON config & Claude working directory stay clean
    let clean_dir = project_dir
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let clean_mcp_bin = mcp_bin
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    // Integrations connected in Settings (image/video generators etc.) ride along with cutroom.
    let mut servers = crate::integrations::managed_mcp_servers(harness_root);
    servers.insert(
        "cutroom".into(),
        serde_json::json!({ "command": clean_mcp_bin, "args": [] }),
    );
    let mcp_cfg = serde_json::json!({ "mcpServers": servers });
    let _ = std::fs::write(
        &mcp_cfg_path,
        serde_json::to_string_pretty(&mcp_cfg).unwrap_or_default(),
    );
    let mcp_cfg_arg = mcp_cfg_path
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let clean_root = harness_root
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();

    (clean_dir, clean_root, mcp_cfg_arg)
}

fn configure_cli_env_and_flags(cmd: &mut Command) {
    // Ensure Scoop shims (ffmpeg, ffprobe, python, node) are on PATH even when launched from Explorer
    if let (true, Ok(profile)) = (cfg!(windows), std::env::var("USERPROFILE")) {
        let cur_path = std::env::var("PATH").unwrap_or_default();
        let scoop_shims = format!(r"{profile}\scoop\shims");
        if !cur_path.contains(&scoop_shims) {
            cmd.env("PATH", format!("{scoop_shims};{cur_path}"));
        }
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let single_line = s.replace(['\r', '\n'], " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Keep text readable in the activity feed: preserve line breaks, cap only very long payloads.
fn clip_str(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push_str("\n… (truncated)");
        out
    }
}

const DETAIL_MAX: usize = 4000;
const RESULT_MAX: usize = 4000;
const TEXT_MAX: usize = 12000;

/// Pretty JSON of a tool's input for the activity feed.
fn input_detail(input: Option<&serde_json::Value>) -> Option<String> {
    let v = input?;
    if v.is_null() || v.as_object().map(|o| o.is_empty()).unwrap_or(false) {
        return None;
    }
    serde_json::to_string_pretty(v).ok().map(|s| clip_str(&s, DETAIL_MAX))
}

/// "mcp__nanobanana__generate_image" -> "nanobanana · generate image"
fn humanize_tool_name(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("mcp__") {
        let mut parts = rest.splitn(2, "__");
        let server = parts.next().unwrap_or(rest);
        let tool = parts.next().unwrap_or("").replace('_', " ");
        if tool.is_empty() {
            return server.to_string();
        }
        return format!("{server} · {tool}");
    }
    name.replace('_', " ")
}

/// Plain text of a tool result block (string, or array of `{type:"text", text}` parts).
fn tool_result_text(content: Option<&serde_json::Value>) -> Option<String> {
    let text = match content? {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    };
    let t = text.trim();
    if t.is_empty() {
        None
    } else {
        Some(clip_str(t, RESULT_MAX))
    }
}

fn basename_of(path_str: &str) -> String {
    path_str
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path_str)
        .to_string()
}

/// Map a Cutroom `cutroom_execute` action `{ op, args }` to a crisp human-readable label & optional detail.
fn describe_cutroom_op(action: &serde_json::Value) -> (String, Option<String>) {
    let op = action
        .get("op")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let args = action.get("args").unwrap_or(action);

    let arg_str = |keys: &[&str]| -> Option<String> {
        for key in keys {
            if let Some(s) = args
                .get(*key)
                .or_else(|| action.get(*key))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(s.to_string());
            }
        }
        None
    };

    match op {
        "read_skill" => {
            let name = arg_str(&["name", "skill"]).unwrap_or_else(|| "skill".to_string());
            (format!("Loading style skill: {name}"), None)
        }
        "list_skills" => ("Listing Cutroom creator skills".to_string(), None),
        "list_project_state" => ("Inspecting clips, transcript & SFX library".to_string(), None),
        "fix_subtitles" | "cut_fillers" => ("Fixing subtitles & cutting retakes".to_string(), None),
        "capture_url" => {
            let url = arg_str(&["url"]).unwrap_or_else(|| "website".to_string());
            let short_url = truncate_str(&url, 60);
            (format!("Capturing live website B-roll ({short_url})"), Some(url))
        }
        "fetch_sfx" => {
            let query = arg_str(&["query", "name"]).unwrap_or_else(|| "audio".to_string());
            let short_q = truncate_str(&query, 50);
            (format!("Downloading royalty-free SFX ({short_q})"), Some(query))
        }
        "write_overlay_scene" | "render_scene_video" => {
            let scene_id = arg_str(&["scene_id", "id"]).unwrap_or_else(|| "overlay".to_string());
            (format!("Rendering transparent overlay ({scene_id})"), None)
        }
        "render_slides" => {
            let deck = arg_str(&["deck_id", "out_dir"]).unwrap_or_else(|| "deck".to_string());
            (format!("Rendering carousel slides ({})", truncate_str(&deck, 40)), None)
        }
        "tts_kokoro" => {
            let voice = arg_str(&["voice"]);
            match voice {
                Some(v) => (format!("Generating local Kokoro voiceover ({v})"), None),
                None => ("Generating local Kokoro voiceover".to_string(), None),
            }
        }
        "beat_detect" => {
            let inp = arg_str(&["input"]).map(|s| basename_of(&s));
            match inp {
                Some(f) => (format!("Detecting music beats & drops ({f})"), Some(f)),
                None => ("Detecting music beats & drops".to_string(), None),
            }
        }
        "shot_sheets" => {
            let inp = arg_str(&["input"]).map(|s| basename_of(&s));
            match inp {
                Some(f) => (format!("Extracting shot contact sheets ({f})"), Some(f)),
                None => ("Extracting shot contact sheets".to_string(), None),
            }
        }
        "subject_matte" => {
            let mode = arg_str(&["mode"]);
            match mode {
                Some(m) => (format!("Extracting foreground subject matte ({m})"), None),
                None => ("Extracting foreground subject matte".to_string(), None),
            }
        }
        "fetch_wikimedia" => {
            let first_q = args
                .get("queries")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .map(|s| truncate_str(s, 45))
                .or_else(|| arg_str(&["queries", "query"]).map(|s| truncate_str(&s, 45)));
            match first_q {
                Some(q) => (format!("Fetching Wikimedia stock visuals ({q})"), Some(q)),
                None => ("Fetching Wikimedia stock visuals".to_string(), None),
            }
        }
        "qa_guardrails" => ("Running audio & visual QA guardrails".to_string(), None),
        "read_brand_memory" => ("Loading creator brand kit & rules".to_string(), None),
        "save_brand_memory" => ("Saving creator brand kit & rules".to_string(), None),
        "set_zooms" | "add_zoom" => ("Setting camera pan & zoom keyframes".to_string(), None),
        "save_edit_plan" => ("Saving multi-track edit plan".to_string(), None),
        "render_composite" => match arg_str(&["output_name"]) {
            Some(v) => (format!("Rendering version: {v}"), None),
            None => ("Rendering final MP4 + 6-frame QA sheet".to_string(), None),
        },
        "qa" => ("Running QA checks".to_string(), None),
        other => (format!("Running Cutroom op: {other}"), None),
    }
}

/// Label plus full argument detail for one `cutroom_execute` action.
fn describe_cutroom_op_full(action: &serde_json::Value) -> (String, Option<String>) {
    let (label, detail) = describe_cutroom_op(action);
    let args_detail = input_detail(action.get("args"));
    (label, args_detail.or(detail))
}

/// Map a `tool_use` content block to one or more `(label, detail)` pairs for live UI streaming.
fn describe_tool_use(tool_name: &str, input: Option<&serde_json::Value>) -> Vec<(String, Option<String>)> {
    match tool_name {
        "mcp__cutroom__cutroom_execute" | "cutroom_execute" => {
            if let Some(actions) = input
                .and_then(|v| v.get("actions"))
                .and_then(|v| v.as_array())
                .filter(|arr| !arr.is_empty())
            {
                actions.iter().map(describe_cutroom_op_full).collect()
            } else {
                vec![("Running Cutroom op: execute".to_string(), None)]
            }
        }
        "mcp__cutroom__cutroom_search" | "cutroom_search" => {
            let query = input
                .and_then(|v| v.get("query"))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX))
                .filter(|s| !s.is_empty());
            vec![("Searching Cutroom SDK & presets".to_string(), query)]
        }
        "Read" => {
            let path = input
                .and_then(|v| v.get("file_path").or_else(|| v.get("path")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let lower = path.to_ascii_lowercase();
            let base = basename_of(path);
            let full = if path.is_empty() { None } else { Some(path.to_string()) };
            if lower.contains("contact_") || lower.ends_with(".png") || lower.contains(".png") {
                vec![("Inspecting visual QA contact sheet".to_string(), full)]
            } else if base.is_empty() {
                vec![("Reading file".to_string(), None)]
            } else {
                vec![(format!("Reading {base}"), full)]
            }
        }
        "Write" | "Edit" => {
            let path = input
                .and_then(|v| v.get("file_path").or_else(|| v.get("path")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let base = basename_of(path);
            if base.is_empty() {
                vec![("Updating file".to_string(), None)]
            } else {
                vec![(format!("Updating {base}"), Some(path.to_string()))]
            }
        }
        "Bash" => {
            let cmd_text = input
                .and_then(|v| v.get("command"))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX))
                .filter(|s| !s.is_empty());
            let label = input
                .and_then(|v| v.get("description"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|d| truncate_str(d, 120))
                .unwrap_or_else(|| "Running command".to_string());
            vec![(label, cmd_text)]
        }
        "Glob" => {
            let pat = input
                .and_then(|v| v.get("pattern"))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            vec![("Searching project files".to_string(), pat)]
        }
        "Grep" => {
            let pat = input
                .and_then(|v| v.get("pattern"))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            vec![("Searching file contents".to_string(), pat)]
        }
        "ToolSearch" => vec![("Loading tools".to_string(), input_detail(input))],
        "TodoWrite" => vec![("Updating its to-do list".to_string(), input_detail(input))],
        "WebFetch" | "WebSearch" => {
            let target = input
                .and_then(|v| v.get("url").or_else(|| v.get("query")))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            let label = if tool_name == "WebFetch" { "Reading a web page" } else { "Searching the web" };
            vec![(label.to_string(), target)]
        }
        other => vec![(humanize_tool_name(other), input_detail(input))],
    }
}

/// Spawn the user's already-authenticated local CLI binary (T3-Code BYOS pattern)
/// with Cutroom's 2-tool Code Mode MCP server wired in and T3-Code-style runtime permission mode
/// (`"full-access"` | `"supervised"`).
pub async fn run_cli_agent_turn(
    driver: &str,
    project_dir: &Path,
    harness_root: &Path,
    user_prompt: &str,
    permission_mode: &str,
) -> VhResult<AgentTurnResult> {
    let started = Instant::now();
    let full_prompt = build_harness_prompt(project_dir, harness_root, user_prompt);
    let is_full_access = permission_mode != "supervised";
    let (clean_dir, clean_root, mcp_cfg_arg) = prepare_mcp_and_paths(project_dir, harness_root);

    let mut cmd = match driver {
        "claude" => {
            let mut c = Command::new("claude");
            c.args(["--mcp-config", &mcp_cfg_arg]);
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--dangerously-skip-permissions"]);
            } else {
                c.args(["--permission-mode", "acceptEdits"]);
            }
            c.args(["--output-format", "text", "-p", &full_prompt]);
            c
        }
        "gemini" => {
            let mode_arg = if is_full_access { "yolo" } else { "auto_edit" };
            if cfg!(windows) {
                let mut c = Command::new("cmd");
                c.args([
                    "/C",
                    "gemini",
                    "-p",
                    &full_prompt,
                    "--approval-mode",
                    mode_arg,
                    "-o",
                    "text",
                ]);
                c.env("GEMINI_CLI_TRUST_WORKSPACE", "true");
                c
            } else {
                let mut c = Command::new("gemini");
                c.env("GEMINI_CLI_TRUST_WORKSPACE", "true");
                c.args([
                    "-p",
                    &full_prompt,
                    "--approval-mode",
                    mode_arg,
                    "-o",
                    "text",
                ]);
                c
            }
        }
        "agy" => {
            let mut c = Command::new("agy");
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--mode", "auto", "--dangerously-skip-permissions"]);
            } else {
                c.args(["--mode", "accept-edits"]);
            }
            c.args(["--output-format", "text", "-p", &full_prompt]);
            c
        }
        "codex" => {
            let mut c = Command::new("codex");
            if is_full_access {
                c.args(["exec", "--full-auto", &full_prompt]);
            } else {
                c.args(["exec", &full_prompt]);
            }
            c
        }
        other => {
            return Err(VhError::Config(format!(
                "Unknown CLI driver '{other}'. Expected one of: claude, gemini, agy, codex"
            )));
        }
    };

    configure_cli_env_and_flags(&mut cmd);

    let output = cmd
        .current_dir(&clean_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| VhError::Worker {
            provider: driver.to_string(),
            message: format!("Failed to spawn local CLI '{driver}': {e}"),
        })?;

    let duration_ms = started.elapsed().as_millis() as u64;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    Ok(AgentTurnResult {
        ok: output.status.success(),
        driver: driver.to_string(),
        output: if stdout.is_empty() && !output.status.success() {
            stderr.clone()
        } else {
            stdout
        },
        stderr,
        duration_ms,
    })
}

#[derive(Default)]
struct StreamParseState {
    last_text: String,
    /// Streaming assistant text not yet emitted (Gemini sends token deltas).
    text_buffer: String,
    final_result: Option<String>,
    result_is_error: bool,
    last_tool_name: Option<String>,
    raw_lines: Vec<String>,
}

fn flush_text_buffer(state: &mut StreamParseState, elapsed_ms: u64, events: &mut Vec<AgentStreamEvent>) {
    let t = state.text_buffer.trim().to_string();
    state.text_buffer.clear();
    if t.is_empty() {
        return;
    }
    state.last_text = t.clone();
    events.push(AgentStreamEvent {
        kind: "text".into(),
        label: clip_str(&t, TEXT_MAX),
        detail: None,
        tool_name: None,
        tool_id: None,
        elapsed_ms,
        output: None,
        ok: None,
    });
}

/// Parse one stdout line from Claude/Agy stream-json (or plain-text CLIs) into zero or more `AgentStreamEvent`s.
fn parse_agent_stdout_line(
    line: &str,
    is_stream_json: bool,
    elapsed_ms: u64,
    state: &mut StreamParseState,
) -> Vec<AgentStreamEvent> {
    let mut events = Vec::new();
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return events;
    }

    if !is_stream_json {
        state.raw_lines.push(trimmed.to_string());
        state.last_text = trimmed.to_string();
        events.push(AgentStreamEvent {
            kind: "text".into(),
            label: clip_str(trimmed, TEXT_MAX),
            detail: None,
            tool_name: None,
            tool_id: None,
            elapsed_ms,
            output: None,
            ok: None,
        });
        return events;
    }

    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        // Non-JSON diagnostic line emitted by CLI
        state.raw_lines.push(trimmed.to_string());
        events.push(AgentStreamEvent {
            kind: "text".into(),
            label: clip_str(trimmed, TEXT_MAX),
            detail: None,
            tool_name: None,
            tool_id: None,
            elapsed_ms,
            output: None,
            ok: None,
        });
        return events;
    };

    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match ev_type {
        "system" => {
            if val.get("subtype").and_then(|v| v.as_str()) == Some("init") {
                events.push(AgentStreamEvent {
                    kind: "status".into(),
                    label: "Connected · Cutroom MCP tools ready".into(),
                    detail: None,
                    tool_name: None,
                    tool_id: None,
                    elapsed_ms,
                    output: None,
                    ok: None,
                });
            }
        }
        "assistant" => {
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array())
            {
                for block in content {
                    let btype = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match btype {
                        "tool_use" => {
                            let name = block
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool");
                            state.last_tool_name = Some(name.to_string());
                            let input = block.get("input");
                            let tool_id = block.get("id").and_then(|v| v.as_str()).map(str::to_string);
                            for (label, detail) in describe_tool_use(name, input) {
                                events.push(AgentStreamEvent {
                                    kind: "tool_start".into(),
                                    label,
                                    detail,
                                    tool_name: Some(name.to_string()),
                                    tool_id: tool_id.clone(),
                                    elapsed_ms,
                                    output: None,
                                    ok: None,
                                });
                            }
                        }
                        "text" => {
                            if let Some(txt) = block.get("text").and_then(|v| v.as_str()) {
                                let t = txt.trim();
                                if !t.is_empty() {
                                    state.last_text = t.to_string();
                                    events.push(AgentStreamEvent {
                                        kind: "text".into(),
                                        label: clip_str(t, TEXT_MAX),
                                        detail: None,
                                        tool_name: None,
                                        tool_id: None,
                                        elapsed_ms,
                                        output: None,
                                        ok: None,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => {
            let content = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array());
            if let Some(blocks) = content {
                let mut saw_tool_result = false;
                for block in blocks {
                    if block.get("type").and_then(|v| v.as_str()) != Some("tool_result") {
                        continue;
                    }
                    saw_tool_result = true;
                    let is_err = block.get("is_error").and_then(|v| v.as_bool()).unwrap_or(false);
                    events.push(AgentStreamEvent {
                        kind: "tool_done".into(),
                        label: if is_err { "Tool finished with error".into() } else { "Step completed".into() },
                        detail: tool_result_text(block.get("content")),
                        tool_name: state.last_tool_name.clone(),
                        tool_id: block.get("tool_use_id").and_then(|v| v.as_str()).map(str::to_string),
                        elapsed_ms,
                        output: None,
                        ok: Some(!is_err),
                    });
                }
                if saw_tool_result {
                    events.push(AgentStreamEvent {
                        kind: "refresh".into(),
                        label: "Refreshing studio timeline & preview".into(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms,
                        output: None,
                        ok: None,
                    });
                }
            }
        }
        "result" => {
            flush_text_buffer(state, elapsed_ms, &mut events);
            if val
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || val.get("status").and_then(|v| v.as_str()) == Some("error")
            {
                state.result_is_error = true;
            }
            if let Some(res_str) = val.get("result").and_then(|v| v.as_str()) {
                let t = res_str.trim();
                if !t.is_empty() {
                    state.final_result = Some(t.to_string());
                }
            }
        }
        // Gemini CLI stream-json: assistant text arrives as `message` deltas; buffer them into one entry.
        "message" => {
            if val.get("role").and_then(|v| v.as_str()) == Some("assistant") {
                if let Some(txt) = val.get("content").and_then(|v| v.as_str()) {
                    let is_delta = val.get("delta").and_then(|v| v.as_bool()).unwrap_or(false);
                    if is_delta {
                        state.text_buffer.push_str(txt);
                    } else {
                        state.text_buffer = txt.to_string();
                        flush_text_buffer(state, elapsed_ms, &mut events);
                    }
                }
            }
        }
        "error" => {
            let msg = val
                .get("message")
                .or_else(|| val.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("Agent error");
            state.result_is_error = true;
            events.push(AgentStreamEvent {
                kind: "text".into(),
                label: clip_str(msg, TEXT_MAX),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms,
                output: None,
                ok: Some(false),
            });
        }
        // Fallback support for top-level tool_use / tool_result / text events (e.g. Agy variants)
        "tool_use" => {
            flush_text_buffer(state, elapsed_ms, &mut events);
            let name = val
                .get("name")
                .or_else(|| val.get("tool_name"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool");
            state.last_tool_name = Some(name.to_string());
            let input = val.get("input").or_else(|| val.get("parameters"));
            let tool_id = val
                .get("id")
                .or_else(|| val.get("tool_id"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            for (label, detail) in describe_tool_use(name, input) {
                events.push(AgentStreamEvent {
                    kind: "tool_start".into(),
                    label,
                    detail,
                    tool_name: Some(name.to_string()),
                    tool_id: tool_id.clone(),
                    elapsed_ms,
                    output: None,
                    ok: None,
                });
            }
        }
        "tool_result" => {
            let is_err = val.get("is_error").and_then(|v| v.as_bool()).unwrap_or(false)
                || val.get("status").and_then(|v| v.as_str()) == Some("error");
            let detail = tool_result_text(val.get("output").or_else(|| val.get("content"))).or_else(|| {
                val.get("error")
                    .and_then(|e| e.get("message").or(Some(e)))
                    .and_then(|m| m.as_str())
                    .map(|m| clip_str(m, RESULT_MAX))
            });
            events.push(AgentStreamEvent {
                kind: "tool_done".into(),
                label: if is_err {
                    "Tool finished with error".into()
                } else {
                    "Step completed".into()
                },
                detail,
                tool_name: state.last_tool_name.clone(),
                tool_id: val
                    .get("tool_use_id")
                    .or_else(|| val.get("tool_id"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                elapsed_ms,
                output: None,
                ok: Some(!is_err),
            });
            events.push(AgentStreamEvent {
                kind: "refresh".into(),
                label: "Refreshing studio timeline & preview".into(),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms,
                output: None,
                ok: None,
            });
        }
        "text" => {
            if let Some(txt) = val
                .get("text")
                .or_else(|| val.get("content"))
                .and_then(|v| v.as_str())
            {
                let t = txt.trim();
                if !t.is_empty() {
                    state.last_text = t.to_string();
                    events.push(AgentStreamEvent {
                        kind: "text".into(),
                        label: clip_str(t, TEXT_MAX),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms,
                        output: None,
                        ok: None,
                    });
                }
            }
        }
        _ => {}
    }

    events
}

/// Stream a local CLI AI Director turn in real time over an `mpsc` channel, supporting instant cancellation.
pub async fn stream_cli_agent_turn(
    driver: &str,
    project_dir: &Path,
    harness_root: &Path,
    user_prompt: &str,
    permission_mode: &str,
    tx: tokio::sync::mpsc::Sender<AgentStreamEvent>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> VhResult<AgentTurnResult> {
    let started = Instant::now();
    let full_prompt = build_harness_prompt(project_dir, harness_root, user_prompt);
    let is_full_access = permission_mode != "supervised";
    let (clean_dir, clean_root, mcp_cfg_arg) = prepare_mcp_and_paths(project_dir, harness_root);

    let startup_label = match driver {
        "claude" => "Starting Claude Code (Cutroom MCP)...".to_string(),
        "agy" => "Starting Antigravity CLI...".to_string(),
        "gemini" => "Starting Gemini CLI...".to_string(),
        "codex" => "Starting Codex CLI...".to_string(),
        other => format!("Starting {other}..."),
    };
    let _ = tx
        .send(AgentStreamEvent {
            kind: "status".into(),
            label: startup_label,
            detail: None,
            tool_name: None,
            tool_id: None,
            elapsed_ms: started.elapsed().as_millis() as u64,
            output: None,
            ok: None,
        })
        .await;

    let is_stream_json = matches!(driver, "claude" | "agy" | "gemini");
    let mut cmd = match driver {
        "claude" => {
            let mut c = Command::new("claude");
            c.args(["--mcp-config", &mcp_cfg_arg]);
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--dangerously-skip-permissions"]);
            } else {
                c.args(["--permission-mode", "acceptEdits"]);
            }
            c.args([
                "--output-format",
                "stream-json",
                "--verbose",
                "-p",
                &full_prompt,
            ]);
            c
        }
        "agy" => {
            let mut c = Command::new("agy");
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--mode", "auto", "--dangerously-skip-permissions"]);
            } else {
                c.args(["--mode", "accept-edits"]);
            }
            c.args(["--output-format", "stream-json", "-p", &full_prompt]);
            c
        }
        "gemini" => {
            let mode_arg = if is_full_access { "yolo" } else { "auto_edit" };
            let mut c = if cfg!(windows) {
                let mut c = Command::new("cmd");
                c.args(["/C", "gemini"]);
                c
            } else {
                Command::new("gemini")
            };
            c.args(["-p", &full_prompt, "--approval-mode", mode_arg, "-o", "stream-json"]);
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--include-directories", &d]);
            }
            // Headless Gemini ignores the approval mode in folders it hasn't been told to trust.
            c.env("GEMINI_CLI_TRUST_WORKSPACE", "true");
            c
        }
        "codex" => {
            let mut c = Command::new("codex");
            if is_full_access {
                c.args(["exec", "--full-auto", &full_prompt]);
            } else {
                c.args(["exec", &full_prompt]);
            }
            c
        }
        other => {
            return Err(VhError::Config(format!(
                "Unknown CLI driver '{other}'. Expected one of: claude, gemini, agy, codex"
            )));
        }
    };

    configure_cli_env_and_flags(&mut cmd);

    let mut child = cmd
        .current_dir(&clean_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| VhError::Worker {
            provider: driver.to_string(),
            message: format!("Failed to spawn local CLI '{driver}': {e}"),
        })?;

    let stdout = child.stdout.take().ok_or_else(|| VhError::Worker {
        provider: driver.to_string(),
        message: "Failed to capture CLI stdout".to_string(),
    })?;
    let stderr = child.stderr.take();

    // Drain stderr concurrently (keeping up to 4KB) so stderr never fills the OS pipe buffer.
    let stderr_task = tokio::spawn(async move {
        const MAX_STDERR_BYTES: usize = 4096;
        let mut kept = Vec::new();
        if let Some(mut err_pipe) = stderr {
            let mut chunk = [0u8; 1024];
            loop {
                match err_pipe.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => {
                        if kept.len() < MAX_STDERR_BYTES {
                            let take = (MAX_STDERR_BYTES - kept.len()).min(n);
                            kept.extend_from_slice(&chunk[..take]);
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        kept
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut parse_state = StreamParseState::default();
    let mut cancelled = false;

    loop {
        tokio::select! {
            biased;
            _ = &mut cancel_rx => {
                cancelled = true;
                let _ = child.kill().await;
                let _ = child.wait().await;
                let _ = tx
                    .send(AgentStreamEvent {
                        kind: "error".into(),
                        label: "Cancelled by user".into(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        output: None,
                        ok: Some(false),
                    })
                    .await;
                break;
            }
            line_res = lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        let elapsed = started.elapsed().as_millis() as u64;
                        let events = parse_agent_stdout_line(&line, is_stream_json, elapsed, &mut parse_state);
                        for ev in events {
                            let _ = tx.send(ev).await;
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        }
    }

    if cancelled {
        stderr_task.abort();
        return Ok(AgentTurnResult {
            ok: false,
            driver: driver.to_string(),
            output: String::new(),
            stderr: "Cancelled by user".to_string(),
            duration_ms: started.elapsed().as_millis() as u64,
        });
    }

    let exit_status = child.wait().await.ok();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stderr_str = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    let duration_ms = started.elapsed().as_millis() as u64;
    let ok = exit_status.map(|s| s.success()).unwrap_or(false) && !parse_state.result_is_error;

    let output_text = if let Some(res) = parse_state.final_result {
        res
    } else if !parse_state.last_text.is_empty() {
        parse_state.last_text
    } else if !parse_state.raw_lines.is_empty() {
        parse_state.raw_lines.join("\n").trim().to_string()
    } else if !ok && !stderr_str.is_empty() {
        stderr_str.clone()
    } else {
        String::new()
    };

    let _ = tx
        .send(AgentStreamEvent {
            kind: "done".into(),
            label: if ok {
                "Done".into()
            } else {
                "Finished with error".into()
            },
            detail: if !ok && !stderr_str.is_empty() {
                Some(truncate_str(&stderr_str, 240))
            } else {
                None
            },
            tool_name: None,
            tool_id: None,
            elapsed_ms: duration_ms,
            output: Some(output_text.clone()),
            ok: Some(ok),
        })
        .await;

    Ok(AgentTurnResult {
        ok,
        driver: driver.to_string(),
        output: output_text,
        stderr: stderr_str,
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_stream_json_events() {
        let mut st = StreamParseState::default();

        let init = r#"{"type":"system","subtype":"init","tools":[]}"#;
        let evs = parse_agent_stdout_line(init, true, 120, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "status");
        assert_eq!(evs[0].label, "Connected · Cutroom MCP tools ready");

        let tool_call = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Checking project state and rendering."},{"type":"tool_use","name":"mcp__cutroom__cutroom_execute","input":{"project_dir":".","actions":[{"op":"read_skill","args":{"name":"hormozi-viral"}},{"op":"capture_url","args":{"url":"https://example.com"}},{"op":"write_overlay_scene","args":{"scene_id":"hero_card"}},{"op":"render_composite","args":{}}]}}]}}"#;
        let evs = parse_agent_stdout_line(tool_call, true, 450, &mut st);
        assert_eq!(evs.len(), 5);
        assert_eq!(evs[0].kind, "text");
        assert_eq!(evs[1].kind, "tool_start");
        assert_eq!(evs[1].label, "Loading style skill: hormozi-viral");
        assert_eq!(
            evs[2].label,
            "Capturing live website B-roll (https://example.com)"
        );
        assert_eq!(evs[3].label, "Rendering transparent overlay (hero_card)");
        assert_eq!(evs[4].label, "Rendering final MP4 + 6-frame QA sheet");

        let read_qa = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"C:\\proj\\qa\\contact_123.png"}}]}}"#;
        let evs = parse_agent_stdout_line(read_qa, true, 800, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].label, "Inspecting visual QA contact sheet");

        let user_res = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#;
        let evs = parse_agent_stdout_line(user_res, true, 900, &mut st);
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].kind, "tool_done");
        assert_eq!(evs[1].kind, "refresh");

        let final_res = r#"{"type":"result","subtype":"success","is_error":false,"result":"All done! Rendered master.mp4."}"#;
        let evs = parse_agent_stdout_line(final_res, true, 1200, &mut st);
        assert!(evs.is_empty());
        assert_eq!(
            st.final_result.as_deref(),
            Some("All done! Rendered master.mp4.")
        );
    }

    #[test]
    fn maps_remaining_tool_labels() {
        let sfx = describe_tool_use(
            "mcp__cutroom__cutroom_execute",
            Some(&serde_json::json!({
                "actions": [
                    { "op": "list_skills", "args": {} },
                    { "op": "list_project_state", "args": {} },
                    { "op": "fix_subtitles", "args": {} },
                    { "op": "fetch_sfx", "args": { "query": "whoosh swoosh" } },
                    { "op": "set_zooms", "args": {} },
                    { "op": "save_edit_plan", "args": {} },
                    { "op": "qa", "args": {} },
                    { "op": "export_otio", "args": {} }
                ]
            })),
        );
        let labels: Vec<&str> = sfx.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Listing Cutroom creator skills",
                "Inspecting clips, transcript & SFX library",
                "Fixing subtitles & cutting retakes",
                "Downloading royalty-free SFX (whoosh swoosh)",
                "Setting camera pan & zoom keyframes",
                "Saving multi-track edit plan",
                "Running QA checks",
                "Running Cutroom op: export_otio",
            ]
        );

        let search = describe_tool_use("mcp__cutroom__cutroom_search", None);
        assert_eq!(search[0].0, "Searching Cutroom SDK & presets");

        let write = describe_tool_use(
            "Write",
            Some(&serde_json::json!({ "file_path": "/tmp/edit_plan.json" })),
        );
        assert_eq!(write[0].0, "Updating edit_plan.json");

        let bash = describe_tool_use(
            "Bash",
            Some(&serde_json::json!({ "command": "ffmpeg -version" })),
        );
        assert_eq!(bash[0].0, "Running command");
        assert_eq!(bash[0].1.as_deref(), Some("ffmpeg -version"));
    }

    #[test]
    fn streams_full_tool_input_and_results_with_ids() {
        let mut st = StreamParseState::default();
        let long_cmd = format!("ffmpeg -i in.mp4 {} out.mp4", "-vf scale=1080:1920 ".repeat(20));
        let start = serde_json::json!({
            "type": "assistant",
            "message": { "content": [
                { "type": "text", "text": "First I'll check the footage.\nThen render." },
                { "type": "tool_use", "id": "tu_1", "name": "Bash", "input": { "command": long_cmd, "description": "Render vertical cut" } },
                { "type": "tool_use", "id": "tu_2", "name": "mcp__nanobanana__generate_image", "input": { "prompt": "neon barber pole" } }
            ]}
        });
        let evs = parse_agent_stdout_line(&start.to_string(), true, 10, &mut st);
        assert_eq!(evs[0].kind, "text");
        assert!(evs[0].label.contains("\n"), "narration keeps its line breaks");
        assert_eq!(evs[1].label, "Render vertical cut");
        assert_eq!(evs[1].detail.as_deref(), Some(long_cmd.trim()));
        assert_eq!(evs[1].tool_id.as_deref(), Some("tu_1"));
        assert_eq!(evs[2].label, "nanobanana · generate image");
        assert!(evs[2].detail.as_deref().unwrap().contains("neon barber pole"));

        let done = serde_json::json!({
            "type": "user",
            "message": { "content": [
                { "type": "tool_result", "tool_use_id": "tu_2", "content": [{ "type": "text", "text": "saved assets/pole.png" }] },
                { "type": "tool_result", "tool_use_id": "tu_1", "is_error": true, "content": "ffmpeg: no such file" }
            ]}
        });
        let evs = parse_agent_stdout_line(&done.to_string(), true, 20, &mut st);
        assert_eq!(evs[0].tool_id.as_deref(), Some("tu_2"));
        assert_eq!(evs[0].detail.as_deref(), Some("saved assets/pole.png"));
        assert_eq!(evs[1].tool_id.as_deref(), Some("tu_1"));
        assert_eq!(evs[1].ok, Some(false));
        assert_eq!(evs[2].kind, "refresh");
    }

    #[test]
    fn parses_gemini_stream_json_events() {
        let mut st = StreamParseState::default();
        let mut all = Vec::new();
        for line in [
            r#"{"type":"message","role":"assistant","content":"Listing ","delta":true}"#,
            r#"{"type":"message","role":"assistant","content":"the folder.","delta":true}"#,
            r#"{"type":"tool_use","tool_name":"list_directory","tool_id":"g1","parameters":{"path":"."}}"#,
            r#"{"type":"tool_result","tool_id":"g1","status":"success","output":"a.txt"}"#,
            r#"{"type":"result","status":"success"}"#,
        ] {
            all.extend(parse_agent_stdout_line(line, true, 5, &mut st));
        }
        assert_eq!(all[0].kind, "text");
        assert_eq!(all[0].label, "Listing the folder.");
        assert_eq!(all[1].kind, "tool_start");
        assert_eq!(all[1].tool_id.as_deref(), Some("g1"));
        assert_eq!(all[2].kind, "tool_done");
        assert_eq!(all[2].detail.as_deref(), Some("a.txt"));
        assert!(!st.result_is_error);
    }

    #[test]
    fn maps_multimodal_tool_labels_and_injects_brand_memory() {
        let multimodal = describe_tool_use(
            "mcp__cutroom__cutroom_execute",
            Some(&serde_json::json!({
                "actions": [
                    { "op": "render_slides", "args": { "deck_id": "ig_carousel_01" } },
                    { "op": "tts_kokoro", "args": { "voice": "af_heart" } },
                    { "op": "beat_detect", "args": { "input": "assets/music/gym_phonk.mp3" } },
                    { "op": "shot_sheets", "args": { "input": "raw/vlog.mp4" } },
                    { "op": "subject_matte", "args": { "mode": "video" } },
                    { "op": "fetch_wikimedia", "args": { "queries": ["marble bust"] } },
                    { "op": "qa_guardrails", "args": {} },
                    { "op": "read_brand_memory", "args": {} },
                    { "op": "save_brand_memory", "args": { "append_note": "Keep hooks under 2s" } }
                ]
            })),
        );
        let labels: Vec<&str> = multimodal.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Rendering carousel slides (ig_carousel_01)",
                "Generating local Kokoro voiceover (af_heart)",
                "Detecting music beats & drops (gym_phonk.mp3)",
                "Extracting shot contact sheets (vlog.mp4)",
                "Extracting foreground subject matte (video)",
                "Fetching Wikimedia stock visuals (marble bust)",
                "Running audio & visual QA guardrails",
                "Loading creator brand kit & rules",
                "Saving creator brand kit & rules",
            ]
        );

        let tmp = std::env::temp_dir().join(format!(
            "cutroom_agent_brand_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("brand.json"), r##"{"handle":"@testhandle","accent":"#FF5500"}"##).unwrap();
        std::fs::write(tmp.join("NOTES.md"), "- Always keep intros punchy\n").unwrap();
        std::fs::write(tmp.join("blacklist.md"), "- Never spam rgb-split\n").unwrap();

        std::fs::create_dir_all(tmp.join("skills")).unwrap();
        std::fs::write(
            tmp.join("skills").join("style_catalog.json"),
            r#"{"styles":[{"id":"canvas-minimal","skill":"canvas-minimal","name":"Canvas Minimal","tagline":"Editorial paper","formats":["16:9"]}]}"#,
        )
        .unwrap();

        // Brand kit is opt-in: nothing from it reaches the agent until the user shares it.
        let private = build_harness_prompt(&tmp.join("projects").join("demo"), &tmp, "Make a carousel");
        assert!(!private.contains("CREATOR BRAND KIT & PERMANENT RULES"));
        assert!(!private.contains("@testhandle"));
        assert!(private.contains("`canvas-minimal` (skill `canvas-minimal`) — Canvas Minimal"));
        assert!(private.contains("CHOOSING A STYLE"));

        crate::workspace::set_brand_kit_shared(&tmp, true).unwrap();
        let prompt = build_harness_prompt(&tmp.join("projects").join("demo"), &tmp, "Make a carousel");
        assert!(prompt.contains("CREATOR BRAND KIT & PERMANENT RULES"));
        assert!(prompt.contains("@testhandle"));
        assert!(prompt.contains("Always keep intros punchy"));
        assert!(prompt.contains("Never spam rgb-split"));
        assert!(prompt.contains("render_slides"));
        assert!(prompt.contains("tts_kokoro"));
        assert!(prompt.contains("save_brand_memory"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
