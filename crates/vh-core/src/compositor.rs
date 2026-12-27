use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;

use crate::config::{BrandConfig, HarnessConfig};
use crate::transcript::{Transcript, WordToken};
use crate::zoom::{build_smooth_zoom_filter_with_mode, camera_filter, ZoomClock, ZoomPlan};
use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrollPlacement {
    /// Path relative to project dir, e.g. "raw/proof_example-com_9x16.mp4"
    pub file: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Layout mode: "fullscreen" (default) | "split-top" (B-roll top + face bottom) | "pip-corner" (B-roll full + face corner PiP) | "card-top" (floating showcase card)
    /// | "before-after" (main = before, b-roll = after, stacked or side by side) | "wipe-reveal" (b-roll wipes in over the main clip)
    #[serde(default = "default_broll_layout")]
    pub layout: String,
    /// J-Cut audio-lead offset in ms: starts visual B-roll earlier by `j_cut_ms` so cuts feel like Premiere Pro!
    #[serde(default)]
    pub j_cut_ms: u64,
    /// L-Cut visual-trail offset in ms: lets B-roll linger past `end_ms` while next phrase starts!
    #[serde(default)]
    pub l_cut_ms: u64,
    /// Optional entrance transition: "cut" (default) | "fade" | "slide-left" | "slide-right" | "slide-up"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_in: Option<String>,
    /// Optional exit transition: "cut" (default) | "fade"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_out: Option<String>,
    /// Transition duration in milliseconds (default 350ms, clamped 100..1500ms)
    #[serde(default = "default_transition_ms")]
    pub transition_ms: u64,
    /// Optional per-clip color matching (-0.5..0.5 brightness, 0.5..1.8 contrast, 0.0..2.0 saturation)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saturation: Option<f64>,
}

fn default_transition_ms() -> u64 {
    350
}

fn default_broll_layout() -> String {
    "fullscreen".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionOverlayPlacement {
    /// Path relative to project dir, e.g. "scenes/hook_overlay_rendered.mov"
    pub clip_path: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfxPlacement {
    /// Bundled or custom SFX name ("imessage_ding" | "whoosh" | "vine_boom" | "thud" | "pop" | "camera_flash" | "ding_success" | custom .wav/.mp3 stem)
    pub kind: String,
    pub at_ms: u64,
    #[serde(default)]
    pub volume: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualEffectPlacement {
    /// "flash" | "bw-punch" | "shake" | "whip-zoom" | "vignette" | "film-grain" | "rgb-split" | "blur-focus"
    /// | "letterbox" | "punch-cut" | "glitch" | "vhs" | "glow" | "light-leak"
    pub kind: String,
    pub at_ms: u64,
    #[serde(default = "default_fx_dur")]
    pub duration_ms: u64,
}

fn default_fx_dur() -> u64 {
    160
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionSuppressRange {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MasterRenderRequest {
    pub source_file: String,
    #[serde(default = "default_aspect")]
    pub aspect_ratio: String, // "9:16" | "16:9" | "1:1"
    #[serde(default = "default_true")]
    pub trim_cuts: bool,
    /// Automatically remove dead-air silences longer than this (default 1200ms = only true dead air).
    /// 0 disables auto silence trim. Ignored when `pacing` is set.
    #[serde(default = "default_silence_trim_ms")]
    pub trim_silences_ms: u64,
    /// Silence pacing preset: "natural" (default: cut only dead air > 1.2s, keep breaths and dramatic
    /// beats), "tight" (cut pauses > 0.45s, fast jump-cut shorts) or "off" (never cut pauses).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pacing: Option<String>,
    /// Edit energy: "calm" | "standard" (default) | "high" | "max". Scales the edit budget and the
    /// face-zoom limit. "max" is for meme / chaos edits: no density warnings at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<String>,
    #[serde(default = "default_true")]
    pub burn_subtitles: bool,
    #[serde(default = "default_true")]
    pub apply_zooms: bool,
    /// Mirror / flip the camera horizontally (hflip) — fixes webcam selfie-mirror feel!
    #[serde(default)]
    pub flip_horizontal: bool,
    /// CapCut-style caption preset: "hormozi-pop" | "karaoke-read" | "box-pill" | "viral-bounce" | "minimal-clean" | "editorial-sub" | "editorial-thin"
    #[serde(default)]
    pub caption_style: Option<String>,
    /// Source-time ranges of the A-roll left out of the edit (ripple cuts). Applied after word cuts
    /// and pacing, with or without a transcript; everything placed after a cut was already pulled
    /// earlier by `ripple_cut`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<crate::ripple::SourceCut>,
    /// Optional `[start_ms, end_ms]` windows where burned captions are muted (prevents doubling up over kinetic typography or title cards!)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caption_suppress_ranges: Vec<CaptionSuppressRange>,
    /// Height of burned captions, 0 (top) to 1 (bottom). Unset = the caption style's own height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_y: Option<f64>,
    #[serde(default)]
    pub broll_clips: Vec<BrollPlacement>,
    #[serde(default)]
    pub motion_overlays: Vec<MotionOverlayPlacement>,
    #[serde(default)]
    pub sfx_cues: Vec<SfxPlacement>,
    #[serde(default)]
    pub effects: Vec<VisualEffectPlacement>,
    /// Optional project-wide color grade: "cinematic" | "moody" | "vibrant" | "warm" | "teal-orange" | "film" | "faded" | "noir"
    #[serde(default)]
    pub color_grade: Option<String>,
    /// Optional path to a `.cube` 3D LUT file (relative to project dir or `assets/luts/`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lut_file: Option<String>,
    #[serde(default)]
    pub music_file: Option<String>,
    /// Background music base gain before auto-ducking (0.05..0.5, default 0.16)
    #[serde(default)]
    pub music_volume: Option<f64>,
    /// Normalized horizontal subject center (0.0=left, 0.5=center, 1.0=right) for 16:9 -> 9:16 auto-reframe!
    #[serde(default = "default_focus_x")]
    pub focus_x: f64,
    /// Base framing scale multiplier (0.4..=2.5, default 1.0). Values < 1.0 zoom out cleanly!
    #[serde(default = "default_frame_scale")]
    pub frame_scale: f64,
    /// Normalized vertical subject center (0.0=top, 0.5=center, 1.0=bottom, default 0.5)
    #[serde(default = "default_frame_y")]
    pub frame_y: f64,
    /// Base framing fit mode: "fill" | "fit-blur" | "fit-dark" (default "fill")
    #[serde(default = "default_frame_fit")]
    pub frame_fit: String,
    /// Optional variant label (e.g. a style id) so several versions of one edit render side by side
    /// as `final_<clip>_<aspect>_<label>.mp4` instead of overwriting each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_name: Option<String>,
    /// Fast 720p draft preview render for rapid AI iteration before final 1080p master export.
    #[serde(default, skip_serializing_if = "is_false")]
    pub draft: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Lowercase file-safe slug for variant labels ("Apple Keynote" -> "apple-keynote").
fn variant_slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(48).collect()
}

fn default_focus_x() -> f64 {
    0.5
}
fn default_frame_scale() -> f64 {
    1.0
}
fn default_frame_y() -> f64 {
    0.5
}
fn default_frame_fit() -> String {
    "fill".to_string()
}

fn default_aspect() -> String {
    "9:16".to_string()
}
fn default_true() -> bool {
    true
}
fn default_silence_trim_ms() -> u64 {
    DEFAULT_SILENCE_TRIM_MS
}

/// Default dead-air threshold: only pauses longer than this are cut automatically.
pub const DEFAULT_SILENCE_TRIM_MS: u64 = 1200;

/// Resolve the auto silence trim into `(max_gap_ms, pad_ms)`.
/// `max_gap_ms` = pauses longer than this are removed (`u64::MAX`-ish when off);
/// `pad_ms` = breathing room kept around every spoken word at a cut.
pub fn silence_policy(pacing: Option<&str>, trim_silences_ms: u64) -> (u64, u64) {
    match pacing.map(|p| p.trim().to_ascii_lowercase()) {
        Some(p) if p == "tight" => (450, 90),
        Some(p) if p == "off" || p == "none" => (10_000_000, 150),
        Some(p) if p == "natural" => (DEFAULT_SILENCE_TRIM_MS, 150),
        _ => {
            if trim_silences_ms == 0 {
                (10_000_000, 150)
            } else if trim_silences_ms < 700 {
                (trim_silences_ms, 90)
            } else {
                (trim_silences_ms, 150)
            }
        }
    }
}

impl MasterRenderRequest {
    /// `(max_gap_ms, pad_ms)` for this plan's silence pacing.
    pub fn silence_policy(&self) -> (u64, u64) {
        silence_policy(self.pacing.as_deref(), self.trim_silences_ms)
    }

    pub fn load_edit_plan(project_dir: &Path) -> Option<Self> {
        let p = project_dir.join("edit_plan.json");
        let raw = fs::read_to_string(p).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save_edit_plan(&self, project_dir: &Path) -> VhResult<()> {
        let p = project_dir.join("edit_plan.json");
        fs::write(p, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MasterRenderResult {
    pub output_path: String,
    pub filename: String,
    pub aspect_ratio: String,
    pub width: u32,
    pub height: u32,
    pub segments_kept: usize,
    pub broll_applied: usize,
    pub overlays_applied: usize,
    pub sfx_applied: usize,
    pub burned_subtitles: bool,
    pub applied_zooms: usize,
    pub normalized_lufs: f64,
    pub qa_contact_sheet: Option<String>,
    /// Output timestamps (ms) of the 6 contact-sheet frames, left-to-right then top-to-bottom.
    #[serde(default)]
    pub qa_contact_times_ms: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct KeepSegment {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Compute contiguous keep-segments from uncut words (excising struck-through words AND silences > max_gap_ms).
/// Returns both the keep-segments AND a remapped Transcript aligned 1:1 with the tightened timeline!
pub fn compute_keep_segments_and_remap(
    transcript: &Transcript,
    max_gap_ms: u64,
    pad_ms: u64,
) -> (Vec<KeepSegment>, Transcript) {
    let uncut: Vec<&WordToken> = transcript.words.iter().filter(|w| !w.cut).collect();
    if uncut.is_empty() {
        return (vec![], transcript.clone());
    }

    // Breathing room around each kept word, but never reaching into a neighbouring cut word
    // (so a cut "um" or a fluffed take can't leak back in through the padding).
    let all = &transcript.words;
    let mut padded: Vec<(u64, u64, bool)> = Vec::with_capacity(uncut.len());
    let mut cut_since_last_kept = false;
    for (i, w) in all.iter().enumerate() {
        if w.cut {
            cut_since_last_kept = true;
            continue;
        }
        let lo = if i > 0 && all[i - 1].cut { all[i - 1].end_ms.min(w.start_ms) } else { 0 };
        let hi = match all.get(i + 1) {
            Some(n) if n.cut => n.start_ms.max(w.end_ms),
            _ => u64::MAX,
        };
        padded.push((
            w.start_ms.saturating_sub(pad_ms).max(lo),
            (w.end_ms + pad_ms).min(hi),
            cut_since_last_kept,
        ));
        cut_since_last_kept = false;
    }

    let mut segments: Vec<KeepSegment> = Vec::new();
    for (ws, we, after_cut) in padded {
        if let Some(last) = segments.last_mut() {
            // A cut word in between always forces a jump cut, however short the gap.
            if !after_cut && ws <= last.end_ms + max_gap_ms {
                last.end_ms = last.end_ms.max(we);
                continue;
            }
        }
        segments.push(KeepSegment {
            start_ms: ws,
            end_ms: we,
        });
    }

    let mut remapped_words = Vec::with_capacity(uncut.len());
    let mut timeline_cursor = 0u64;
    for seg in &segments {
        for w in &uncut {
            if w.start_ms >= seg.start_ms && w.start_ms <= seg.end_ms {
                let rel_start = w.start_ms.saturating_sub(seg.start_ms);
                let rel_end = w.end_ms.saturating_sub(seg.start_ms);
                let mut nw = (*w).clone();
                nw.start_ms = timeline_cursor + rel_start;
                nw.end_ms = timeline_cursor + rel_end.max(rel_start + 50);
                remapped_words.push(nw);
            }
        }
        timeline_cursor += seg.end_ms.saturating_sub(seg.start_ms);
    }

    let remapped = Transcript {
        source_media: transcript.source_media.clone(),
        provider: transcript.provider.clone(),
        language: transcript.language.clone(),
        duration_ms: timeline_cursor,
        words: remapped_words,
        silences: vec![],
    };

    (segments, remapped)
}

/// Locate a real .wav or .mp3 SFX file in `project/audio/sfx/` or workspace `assets/sfx/`.
fn resolve_sfx_file(project_dir: &Path, kind: &str) -> Option<PathBuf> {
    let clean = kind.trim().trim_end_matches(".wav").trim_end_matches(".mp3");
    let mut roots = vec![project_dir.join("audio").join("sfx")];
    if let Some(p) = project_dir.parent().and_then(|p| p.parent()) {
        roots.push(p.join("assets").join("sfx"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("assets").join("sfx"));
    }
    for root in roots {
        for ext in ["wav", "mp3", "ogg"] {
            let candidate = root.join(format!("{clean}.{ext}"));
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Locate the bundled caption font folder (`assets/fonts/stack`) in the workspace.
pub(crate) fn resolve_caption_fonts_dir(project_dir: &Path) -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Some(p) = project_dir.parent().and_then(|p| p.parent()) {
        roots.push(p.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    roots
        .into_iter()
        .map(|r| r.join("assets").join("fonts").join("stack"))
        .find(|d| d.is_dir())
}

/// Locate a real .mp3 or .wav BGM track in `project/audio/` or workspace `assets/music/`.
fn resolve_music_file(project_dir: &Path, name: &str) -> Option<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean = trimmed.trim_end_matches(".mp3").trim_end_matches(".wav");
    let mut roots = vec![project_dir.join("audio")];
    if let Some(p) = project_dir.parent().and_then(|p| p.parent()) {
        roots.push(p.join("assets").join("music"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("assets").join("music"));
    }
    for root in roots {
        let exact = root.join(trimmed);
        if exact.exists() {
            return Some(exact);
        }
        for ext in ["mp3", "wav", "m4a", "ogg"] {
            let candidate = root.join(format!("{clean}.{ext}"));
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

async fn probe_has_audio(media_path: &Path) -> bool {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
            media_path.to_string_lossy().as_ref(),
        ])
        .output()
        .await;
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).contains("audio"),
        _ => false,
    }
}

async fn probe_has_video(media_path: &Path) -> bool {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
            media_path.to_string_lossy().as_ref(),
        ])
        .output()
        .await;
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).contains("video"),
        _ => false,
    }
}

/// Length of a media file in ms, or `None` when it is missing or ffprobe can't read it.
pub async fn media_duration_ms(media_path: &Path) -> Option<u64> {
    if !media_path.exists() {
        return None;
    }
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(media_path)
        .output()
        .await
        .ok()?;
    let sec: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    (sec > 0.0).then(|| (sec * 1000.0).round() as u64)
}

async fn probe_duration_sec(media_path: &Path) -> f64 {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
            media_path.to_string_lossy().as_ref(),
        ])
        .output()
        .await;
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse::<f64>()
            .unwrap_or(10.0),
        _ => 10.0,
    }
}

/// Pick the 6 contact-sheet timestamps (ms, output timeline) so QA actually sees the risky moments:
/// the hook, then the peak of the biggest zooms, then type cards / overlays once they have landed,
/// then evenly spread frames to fill the gaps. Zoom tuples are `(start_ms, end_ms, scale)`.
pub fn pick_contact_times(
    dur_ms: u64,
    zooms: &[(u64, u64, f64)],
    overlays: &[(u64, u64)],
) -> Vec<u64> {
    const SLOTS: usize = 6;
    const MIN_SPACING: u64 = 700;
    if dur_ms < 1_500 {
        return (0..SLOTS as u64).map(|i| dur_ms * (2 * i + 1) / (2 * SLOTS as u64)).collect();
    }
    let lo = 150u64;
    let hi = dur_ms.saturating_sub(150).max(lo + 1);
    let clamp = |t: u64| t.clamp(lo, hi);
    let mut picked: Vec<u64> = Vec::new();
    let try_push = |t: u64, picked: &mut Vec<u64>| {
        let t = clamp(t);
        if picked.len() < SLOTS && picked.iter().all(|p| p.abs_diff(t) >= MIN_SPACING) {
            picked.push(t);
        }
    };

    // 1. The hook.
    try_push(dur_ms.min(1_000).min(dur_ms / 2), &mut picked);

    // 2. Zoom peaks, biggest scale first (up to 3), at the middle of the hold.
    let mut zs: Vec<&(u64, u64, f64)> = zooms.iter().filter(|z| z.1 > z.0 && z.2 > 1.02).collect();
    zs.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    for z in zs.iter().take(3) {
        try_push(z.0 + (z.1 - z.0) / 2, &mut picked);
    }

    // 3. Overlays / type cards after their entrance has landed, spread across the video.
    let mut ov: Vec<&(u64, u64)> = overlays.iter().filter(|o| o.1 > o.0).collect();
    ov.sort_by_key(|o| o.0);
    let room = SLOTS.saturating_sub(picked.len()).saturating_sub(1).max(1);
    if !ov.is_empty() {
        let stride = (ov.len() as f64 / room as f64).max(1.0);
        let mut k = 0.0f64;
        while (k as usize) < ov.len() && picked.len() < SLOTS - 1 {
            let o = ov[k as usize];
            try_push(o.0 + (o.1 - o.0) * 3 / 5, &mut picked);
            k += stride;
        }
    }

    // 4. Fill the biggest remaining gaps evenly.
    let mut guard = 0;
    while picked.len() < SLOTS && guard < 24 {
        guard += 1;
        let mut pts = picked.clone();
        pts.push(lo);
        pts.push(hi);
        pts.sort_unstable();
        pts.dedup();
        let (a, b) = pts
            .windows(2)
            .map(|w| (w[0], w[1]))
            .max_by_key(|(a, b)| b - a)
            .unwrap_or((lo, hi));
        let before = picked.len();
        try_push(a + (b - a) / 2, &mut picked);
        if picked.len() == before {
            break;
        }
    }
    // Very short videos: relax spacing so we still get 6 frames.
    while picked.len() < SLOTS {
        let i = picked.len() as u64;
        picked.push(clamp(dur_ms * (2 * i + 1) / (2 * SLOTS as u64)));
    }
    picked.sort_unstable();
    picked
}

/// Contact sheet at chosen timestamps (ms). Falls back to evenly spaced frames on failure.
pub async fn generate_qa_contact_sheet_at(
    video_path: &Path,
    out_png: &Path,
    times_ms: &[u64],
) -> Option<String> {
    if times_ms.is_empty() {
        return generate_qa_contact_sheet(video_path, out_png).await;
    }
    if let Some(parent) = out_png.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let expr = build_select_expr(times_ms);
    let vf = format!("select='{expr}',scale=360:-1,tile=3x2");
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-i",
            video_path.to_string_lossy().as_ref(),
            "-vf",
            &vf,
            "-fps_mode",
            "vfr",
            "-frames:v",
            "1",
            out_png.to_string_lossy().as_ref(),
        ])
        .output()
        .await
        .ok();
    match out {
        Some(o) if o.status.success() && out_png.exists() => Some(out_png.to_string_lossy().into_owned()),
        _ => generate_qa_contact_sheet(video_path, out_png).await,
    }
}

/// Generate a 3x2 visual QA contact sheet (6 frames across the rendered MP4) for AI & human verification.
pub async fn generate_qa_contact_sheet(video_path: &Path, out_png: &Path) -> Option<String> {
    if let Some(parent) = out_png.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let dur = probe_duration_sec(video_path).await.max(2.0);
    let interval = (dur / 6.0).max(0.4);
    let vf = format!("fps=1/{interval:.3},scale=360:-1,tile=3x2");
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-i",
            video_path.to_string_lossy().as_ref(),
            "-vf",
            &vf,
            "-frames:v",
            "1",
            out_png.to_string_lossy().as_ref(),
        ])
        .output()
        .await
        .ok()?;
    if out.status.success() && out_png.exists() {
        Some(out_png.to_string_lossy().into_owned())
    } else {
        None
    }
}

/// Build V1 Base filter stages (BEFORE color grade / visual FX / B-roll / overlays / subtitles):
/// 1. WYSIWYG horizontal mirror (`hflip`) BEFORE cropping/framing so `focus_x` matches on-screen coordinates.
/// 2. Base framing (`fill`, `fit-blur`, `fit-dark`) with `frame_scale` (0.4..=2.5), `focus_x` (0.0..=1.0), `frame_y` (0.0..=1.0).
/// 3. Smooth zoom keyframes applied on top of the exact base frame.
/// Always outputs `[vbase]` in `rgba` format at `out_w x out_h`.
pub fn build_v1_base_filters(
    v_after_trim: &str,
    req: &MasterRenderRequest,
    active_zooms: &[crate::zoom::ZoomKeyframe],
    out_w: u32,
    out_h: u32,
    fps: u32,
) -> Vec<String> {
    build_v1_base_filters_with_mode(v_after_trim, req, active_zooms, out_w, out_h, fps, false, ZoomClock::Frames { fps, first_s: 0.0 })
}

pub fn build_v1_base_filters_with_mode(
    v_after_trim: &str,
    req: &MasterRenderRequest,
    active_zooms: &[crate::zoom::ZoomKeyframe],
    out_w: u32,
    out_h: u32,
    fps: u32,
    fast: bool,
    clock: ZoomClock,
) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let sflags = if fast { "bilinear" } else { "bicubic" };

    // Apply hflip BEFORE framing/cropping so focus_x is 100% WYSIWYG with the mirrored preview!
    let v_in = if req.flip_horizontal {
        parts.push(format!("{v_after_trim}hflip[vflip]"));
        "[vflip]"
    } else {
        v_after_trim
    };

    let fx = req.focus_x.clamp(0.0, 1.0);
    let fy = req.frame_y.clamp(0.0, 1.0);
    let scale = req.frame_scale.clamp(0.4, 2.5);
    let fg_w = (((out_w as f64) * scale).round() as u32 & !1).max(64);
    let fg_h = (((out_h as f64) * scale).round() as u32 & !1).max(64);
    let fit_mode = req.frame_fit.trim().to_lowercase();
    let fps = fps.max(1);

    let framed_lbl = if active_zooms.is_empty() {
        "[vbase]"
    } else {
        "[vframed]"
    };

    // Keep the base canvas in yuv420p (instead of 32-bit rgba) so scaling, zooming, grading, and
    // FFmpeg overlay compositing run 2-4x faster with no redundant rgba <-> yuv420p conversions.
    match fit_mode.as_str() {
        "fit-blur" => {
            parts.push(format!("{v_in}split=2[vbg_src][vfg_src]"));
            parts.push(format!(
                "[vbg_src]scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags={sflags},crop={out_w}:{out_h},format=yuv420p,boxblur=24:2,eq=brightness=-0.12[vbg]"
            ));
            parts.push(format!(
                "[vfg_src]scale={fg_w}:{fg_h}:force_original_aspect_ratio=decrease:flags={sflags},format=yuv420p[vfg]"
            ));
            parts.push(format!(
                "[vbg][vfg]overlay=x='(W-w)*{fx:.3}':y='(H-h)*{fy:.3}',format=yuv420p{framed_lbl}"
            ));
        }
        "fit-dark" => {
            parts.push(format!(
                "color=c=#0B0E14:s={out_w}x{out_h}:r={fps},format=yuv420p[vbg]"
            ));
            parts.push(format!(
                "{v_in}scale={fg_w}:{fg_h}:force_original_aspect_ratio=decrease:flags={sflags},format=yuv420p[vfg]"
            ));
            parts.push(format!(
                "[vbg][vfg]overlay=x='(W-w)*{fx:.3}':y='(H-h)*{fy:.3}':shortest=1,format=yuv420p{framed_lbl}"
            ));
        }
        _ => {
            // Default "fill": zoom >= 99% fills & crops canvas; zoom < 99% zooms out inside matte dark canvas
            if scale >= 0.99 {
                let fill_w = fg_w.max(out_w);
                let fill_h = fg_h.max(out_h);
                parts.push(format!(
                    "{v_in}scale={fill_w}:{fill_h}:force_original_aspect_ratio=increase:flags={sflags},crop={out_w}:{out_h}:x='clip(iw*{fx:.3}-ow/2,0,iw-ow)':y='clip(ih*{fy:.3}-oh/2,0,ih-oh)',format=yuv420p{framed_lbl}"
                ));
            } else {
                parts.push(format!(
                    "color=c=#0B0E14:s={out_w}x{out_h}:r={fps},format=yuv420p[vbg]"
                ));
                parts.push(format!(
                    "{v_in}scale={fg_w}:{fg_h}:force_original_aspect_ratio=decrease:flags={sflags},format=yuv420p[vfg]"
                ));
                parts.push(format!(
                    "[vbg][vfg]overlay=x='(W-w)*{fx:.3}':y='(H-h)*{fy:.3}':shortest=1,format=yuv420p{framed_lbl}"
                ));
            }
        }
    }

    if !active_zooms.is_empty() {
        parts.push(format!(
            "[vframed]{},format=yuv420p[vbase]",
            build_smooth_zoom_filter_with_mode(active_zooms, out_w, out_h, 0.5, fast, clock)
        ));
    }

    parts
}

/// Cheap still-frame preview of the real composite: `times_ms` are output-timeline timestamps.
#[derive(Debug, Clone, Default)]
pub struct PreviewSpec {
    pub times_ms: Vec<u64>,
    /// Output width in pixels (height follows the aspect ratio).
    pub width: u32,
}

/// Internal render switches (not part of the serialized edit plan).
#[derive(Debug, Clone, Default)]
pub struct RenderOpts {
    /// Render only stills at these times into one tiled PNG (no audio, no MP4).
    pub preview: Option<PreviewSpec>,
    /// Skip the whole audio graph (intermediates such as the matte base).
    pub video_only: bool,
    /// Stop after this many ms of OUTPUT timeline (timing and framing stay exact).
    pub limit_ms: Option<u64>,
    /// Fast, near-lossless x264 intermediate (not a deliverable).
    pub intermediate: bool,
    /// Start of the wanted window (ms, output timeline). Earlier frames are dropped before the
    /// heavy graph and the output is shifted so it starts at 0 (frame content is unchanged).
    pub start_ms: Option<u64>,
}

fn even(v: f64) -> u32 {
    (((v / 2.0).round() as u32) * 2).max(2)
}

/// Output size for an aspect ratio at a given width (height even, aspect kept).
pub fn dims_for_width(aspect: &str, width: u32) -> (u32, u32) {
    let w = even(width as f64);
    let ratio = match aspect {
        "16:9" => 9.0 / 16.0,
        "1:1" => 1.0,
        "4:5" => 5.0 / 4.0,
        _ => 16.0 / 9.0,
    };
    (w, even(w as f64 * ratio))
}

/// Draft render size: 540 wide (960x540 for 16:9 so captions stay legible).
pub fn draft_dims(aspect: &str) -> (u32, u32) {
    if aspect == "16:9" {
        (960, 540)
    } else {
        dims_for_width(aspect, 540)
    }
}

/// `select` expression that passes exactly one frame at/after each timestamp.
pub fn build_select_expr(times_ms: &[u64]) -> String {
    times_ms
        .iter()
        .map(|t| {
            let s = *t as f64 / 1000.0;
            format!("gte(t,{s:.3})*(lt(prev_t,{s:.3})+isnan(prev_t))")
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Early-decimation window: keep only frames within +-`WINDOW_S` of a preview time so the heavy
/// per-frame graph (zoom crops, FX, grade) runs on a handful of frames. Every downstream filter is
/// stateless and keyed on the frame timestamp, so the surviving frames come out identical.
const PREVIEW_WINDOW_S: f64 = 0.12;

pub fn build_window_expr(times_ms: &[u64]) -> String {
    times_ms
        .iter()
        .map(|t| {
            let s = *t as f64 / 1000.0;
            format!("between(t,{:.3},{:.3})", (s - PREVIEW_WINDOW_S).max(0.0), s + PREVIEW_WINDOW_S)
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Rewrite an overlay / B-roll input chain (`[N:v]...,setpts=PTS-STARTPTS+X/TB...`) so frames far from
/// every preview time are dropped right after the timeline offset, before scale/format work.
fn decimate_placed_input(line: &str, window_expr: &str) -> String {
    const MARK: &str = ",setpts=PTS-STARTPTS+";
    let Some(rest) = line.strip_prefix('[') else { return line.to_string() };
    let Some(close) = rest.find(":v]") else { return line.to_string() };
    if rest[..close].parse::<usize>().map(|n| n == 0).unwrap_or(true) {
        return line.to_string();
    }
    let head_end = 1 + close + 3;
    let (head, body) = line.split_at(head_end);
    let Some(m) = body.find(MARK) else { return line.to_string() };
    let pre = &body[..m];
    let tail = &body[m + MARK.len()..];
    let Some(tb) = tail.find("/TB") else { return line.to_string() };
    let offset = &tail[..tb];
    let post = &tail[tb + 3..];
    if pre.is_empty() {
        return format!("{head}setpts=PTS-STARTPTS+{offset}/TB,select='{window_expr}'{post}");
    }
    // Fades in `pre` are timed from the clip's own start, so run them on clip time.
    format!("{head}setpts=PTS-STARTPTS+{offset}/TB,select='{window_expr}',setpts=PTS-{offset}/TB,{pre},setpts=PTS+{offset}/TB{post}")
}

/// A clip named in the edit plan: relative to the project, or just the name of a file in raw/.
fn resolve_clip(project_dir: &Path, file: &str) -> PathBuf {
    let direct = project_dir.join(file);
    if direct.exists() {
        return direct;
    }
    let in_raw = project_dir.join("raw").join(file);
    if in_raw.exists() { in_raw } else { direct }
}

/// B-roll and overlays the plan names that don't exist, so a render would leave them out.
pub fn missing_media(project_dir: &Path, plan: &MasterRenderRequest) -> Option<String> {
    let missing: Vec<&str> = plan
        .broll_clips
        .iter()
        .map(|b| b.file.as_str())
        .filter(|f| !resolve_clip(project_dir, f).exists())
        .chain(plan.motion_overlays.iter().map(|o| o.clip_path.as_str()).filter(|f| !project_dir.join(f).exists()))
        .collect();
    (!missing.is_empty()).then(|| format!("Not found, so left out of the video: {}. Fix these paths in edit_plan.json.", missing.join(", ")))
}

/// Filename of a draft sibling of a final render (`x.mp4` -> `x_draft.mp4`).
pub fn draft_filename(final_name: &str) -> String {
    match final_name.strip_suffix(".mp4") {
        Some(stem) => format!("{stem}_draft.mp4"),
        None => format!("{final_name}_draft"),
    }
}

/// Keep only the segments needed to cover `limit_ms` of output timeline (last one is shortened).
pub fn truncate_segments(segs: &[KeepSegment], limit_ms: u64) -> Vec<KeepSegment> {
    let mut out = Vec::new();
    let mut acc = 0u64;
    for s in segs {
        if acc >= limit_ms {
            break;
        }
        let len = s.end_ms.saturating_sub(s.start_ms);
        let remaining = limit_ms - acc;
        if len > remaining {
            out.push(KeepSegment { start_ms: s.start_ms, end_ms: s.start_ms + remaining });
        } else {
            out.push(s.clone());
        }
        acc += len;
    }
    out
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Append one JSON line to `<project>/logs/render_log.jsonl`. Best-effort, never fails.
pub fn append_render_log(project_dir: &Path, op: &str, draft: bool, elapsed_ms: u64, output: &str) {
    use std::io::Write;
    let dir = project_dir.join("logs");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let line = serde_json::json!({
        "ts_ms": unix_ms(),
        "op": op,
        "draft": draft,
        "elapsed_ms": elapsed_ms,
        "output": output,
    });
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("render_log.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Project-relative path with forward slashes (for logs / results).
fn rel_to_project(project_dir: &Path, p: &Path) -> String {
    p.strip_prefix(project_dir)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

// ---------------------------------------------------------------------------
// Picture lock: overlays / B-roll are timed to the cut timeline. Record a signature of
// the cut state when they are placed so later cut changes can be flagged as stale.
// ---------------------------------------------------------------------------

pub const PICTURE_LOCK_FILE: &str = ".vh-picture-lock.json";
pub const PICTURE_LOCK_WARNING: &str = "Cuts changed since overlays/B-roll were timed (picture lock broken): their timings are now stale. Re-time them (re-run stack_type for type cards) before rendering.";

/// Identifies an intermediate render: its ffmpeg inputs (with size and date), filter graph and window.
fn intermediate_key(args: &[String], graph: &[String], window: (Option<u64>, Option<u64>, u64)) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for a in args {
        h.update(a.as_bytes());
        h.update([0]);
        // The filter script is rewritten every time; its contents are hashed below.
        if a.ends_with(".filter.txt") {
            continue;
        }
        if let Ok(m) = fs::metadata(a) {
            let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            h.update(format!("{}:{:?}", m.len(), modified).as_bytes());
        }
    }
    h.update(graph.join(";").as_bytes());
    h.update(format!("{window:?}").as_bytes());
    hex::encode(h.finalize())
}

/// Hash of the cut state: every word's cut flag + start/end of uncut words + the silence policy +
/// the plan's source-time cuts. `None` when nothing can be cut (no transcript and no cuts).
pub fn cut_signature(transcript: Option<&Transcript>, policy: (u64, u64), cuts: &[crate::ripple::SourceCut]) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let cuts = crate::ripple::normalize_cuts(cuts);
    if transcript.is_none() && cuts.is_empty() {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    policy.hash(&mut h);
    for w in transcript.map(|t| t.words.as_slice()).unwrap_or_default() {
        w.cut.hash(&mut h);
        if !w.cut {
            w.start_ms.hash(&mut h);
            w.end_ms.hash(&mut h);
        }
    }
    for c in &cuts {
        (c.start_ms, c.end_ms).hash(&mut h);
    }
    Some(format!("{:016x}", h.finish()))
}

/// Record the current cut signature (call when overlays are placed). Best-effort.
pub fn record_picture_lock(project_dir: &Path, transcript: Option<&Transcript>, plan: &MasterRenderRequest) {
    let Some(sig) = cut_signature(transcript, plan.silence_policy(), &plan.cuts) else { return };
    let _ = fs::write(
        project_dir.join(PICTURE_LOCK_FILE),
        serde_json::json!({ "signature": sig, "recorded_ms": unix_ms() }).to_string(),
    );
}

/// True when overlays/B-roll were timed against a different cut state than the current one.
pub fn picture_lock_broken(project_dir: &Path, transcript: Option<&Transcript>, plan: &MasterRenderRequest) -> bool {
    let Some(sig) = cut_signature(transcript, plan.silence_policy(), &plan.cuts) else { return false };
    let Ok(raw) = fs::read_to_string(project_dir.join(PICTURE_LOCK_FILE)) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return false };
    match v["signature"].as_str() {
        Some(rec) => rec != sig,
        None => false,
    }
}

/// Picture-lock warning for a plan, if its overlays/B-roll are stale.
pub fn picture_lock_warning(
    project_dir: &Path,
    transcript: Option<&Transcript>,
    plan: &MasterRenderRequest,
) -> Option<String> {
    if plan.motion_overlays.is_empty() && plan.broll_clips.is_empty() {
        return None;
    }
    if picture_lock_broken(project_dir, transcript, plan) {
        Some(PICTURE_LOCK_WARNING.to_string())
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewResult {
    pub sheet: String,
    pub times_ms: Vec<u64>,
    pub width: u32,
    pub elapsed_ms: u64,
    pub note: String,
}

/// Render real-composite stills (all layers, no audio, no MP4) at `times_ms` into one tiled PNG.
pub async fn render_preview_frames(
    project_dir: &Path,
    cfg: &HarnessConfig,
    brand: &BrandConfig,
    transcript: Option<&Transcript>,
    req: &MasterRenderRequest,
    times_ms: &[u64],
    width: u32,
) -> VhResult<PreviewResult> {
    let started = std::time::Instant::now();
    let mut times: Vec<u64> = times_ms.to_vec();
    times.sort_unstable();
    times.dedup();
    if times.is_empty() || times.len() > 9 {
        return Err(VhError::Validation("preview_frames needs 1..=9 times_ms".into()));
    }
    let width = width.clamp(120, 1920);
    crate::progress::report(project_dir, "preview_frames", "Rendering preview frames", 1, 1);
    let opts = RenderOpts {
        preview: Some(PreviewSpec { times_ms: times.clone(), width }),
        video_only: true,
        limit_ms: Some(times[times.len() - 1] + 150),
        intermediate: false,
        start_ms: None,
    };
    let res = render_master_with(project_dir, cfg, brand, transcript, req, &opts).await?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let sheet = rel_to_project(project_dir, Path::new(&res.output_path));
    append_render_log(project_dir, "preview_frames", false, elapsed_ms, &sheet);
    Ok(PreviewResult {
        sheet,
        times_ms: times,
        width: res.width,
        elapsed_ms,
        note: "Real composite stills (cuts, zooms, B-roll, overlays, captions, FX, grade) at reduced width; no audio. Use render_composite draft:true for motion/audio.".into(),
    })
}

/// The `.ass` captions a render burns in, for a transcript already in output time.
pub fn burned_captions(
    transcript: &Transcript,
    cfg: &HarnessConfig,
    brand: &BrandConfig,
    req: &MasterRenderRequest,
    width: u32,
    height: u32,
) -> String {
    let style = req
        .caption_style
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&brand.captions.style);
    let suppress: Vec<(u64, u64)> = req
        .caption_suppress_ranges
        .iter()
        .filter(|r| r.end_ms > r.start_ms)
        .map(|r| (r.start_ms, r.end_ms))
        .collect();
    let max_words = cfg.providers.asr.options.max_words_per_caption;
    transcript.to_ass_styled_filtered(brand, width, height, max_words, style, &suppress, req.caption_y)
}

/// Full Multi-Track AI CapCut Compositor:
/// - Track V1: A-Roll trimmed of dead air & cut words (30ms crossfades) + smooth zooms + 9:16/16:9 reframe
/// - Track V2: B-Roll cutaways (e.g. website proof clips) spliced cleanly over exact windows
/// - Track V3: Alpha-transparent Playwright motion graphic overlays composited directly on top
/// - Track V4: Brand-styled karaoke `.ass` subtitles burned cleanly on top
/// - Track A2/A3: Synced procedural SFX (`whoosh`, `pop`, `thud`) + optional auto-ducked music + -14 LUFS master
/// - Post-Pass: Generates 6-frame `qa/contact_sheet.png` for visual QA
/// Full render of the edit plan to `renders/` (final or draft per `req.draft`).
pub async fn render_master_mp4(
    project_dir: &Path,
    cfg: &HarnessConfig,
    brand: &BrandConfig,
    transcript: Option<&Transcript>,
    req: &MasterRenderRequest,
) -> VhResult<MasterRenderResult> {
    render_master_with(project_dir, cfg, brand, transcript, req, &RenderOpts::default()).await
}

pub async fn render_master_with(
    project_dir: &Path,
    cfg: &HarnessConfig,
    brand: &BrandConfig,
    transcript: Option<&Transcript>,
    req: &MasterRenderRequest,
    opts: &RenderOpts,
) -> VhResult<MasterRenderResult> {
    let render_started = std::time::Instant::now();
    let is_preview = opts.preview.is_some();
    let skip_audio = is_preview || opts.video_only;
    let input = project_dir.join("raw").join(&req.source_file);
    if !input.exists() {
        return Err(VhError::NotFound(format!(
            "Source video not found: {}",
            input.display()
        )));
    }

    let (out_w, out_h) = if let Some(pv) = &opts.preview {
        dims_for_width(&req.aspect_ratio, pv.width)
    } else if req.draft {
        draft_dims(&req.aspect_ratio)
    } else {
        match req.aspect_ratio.as_str() {
            "16:9" => (1920u32, 1080u32),
            "1:1" => (1080u32, 1080u32),
            "4:5" => (1080u32, 1350u32),
            _ => (1080u32, 1920u32),
        }
    };
    if req.draft && !is_preview {
        crate::progress::report(project_dir, "render_composite", "Rendering draft (540p)", 1, 2);
    } else if !is_preview && !opts.video_only {
        crate::progress::report(project_dir, "render_composite", "Rendering the final video", 1, 2);
    }

    // Working copies (the silent matte base) stay out of renders/, where they'd pass for the final video.
    let renders_dir = if opts.intermediate {
        project_dir.join(".vh-cache").join("matte")
    } else {
        project_dir.join("renders")
    };
    fs::create_dir_all(&renders_dir)?;

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("master");
    let aspect_slug = req.aspect_ratio.replace(':', "x");
    let variant = req
        .output_name
        .as_deref()
        .map(variant_slug)
        .filter(|v| !v.is_empty())
        .map(|v| format!("_{v}"))
        .unwrap_or_default();
    let mut filename = format!("final_{stem}_{aspect_slug}{variant}.mp4");
    if req.draft {
        filename = draft_filename(&filename);
    }
    let out_path = renders_dir.join(&filename);
    // Previews never touch renders/: scratch files and the sheet live in qa/.
    let qa_dir = project_dir.join("qa");
    let preview_stamp = unix_ms();
    let preview_png = qa_dir.join(format!("preview_{preview_stamp}.png"));
    let scratch_dir = if is_preview { qa_dir.clone() } else { renders_dir.clone() };
    if is_preview {
        fs::create_dir_all(&qa_dir)?;
    }

    let has_audio = probe_has_audio(&input).await;
    let has_video = probe_has_video(&input).await;

    // 1. Compute rough-cut segments (cut words, dead air per `pacing` / trim_silences_ms, then
    //    the plan's source-time ripple cuts)
    let source_ms = if req.cuts.is_empty() { 0 } else { (probe_duration_sec(&input).await * 1000.0) as u64 };
    let (segments, effective_transcript) = crate::ripple::output_timeline(transcript, req, source_ms);
    if segments.is_empty() && !crate::ripple::normalize_cuts(&req.cuts).is_empty() {
        return Err(VhError::Validation("The edit's cuts remove the whole video".into()));
    }

    // Bounded renders (preview / matte base) only need the first `limit_ms` of output.
    let mut input_limit_sec: Option<f64> = None;
    let segments = match opts.limit_ms {
        Some(limit) if !segments.is_empty() => {
            let t = truncate_segments(&segments, limit);
            if let Some(last) = t.last() {
                input_limit_sec = Some(last.end_ms as f64 / 1000.0 + 0.5);
            }
            t
        }
        Some(limit) => {
            input_limit_sec = Some(limit as f64 / 1000.0 + 0.5);
            segments
        }
        None => segments,
    };

    // 2. Always export a clean sidecar .srt (toggleable CC on YouTube/editorial) and optionally burn styled .ass captions
    if let (Some(t), false) = (&effective_transcript, is_preview) {
        let srt_p = renders_dir.join(format!("subtitles_{aspect_slug}.srt"));
        let _ = fs::write(&srt_p, t.to_srt(cfg.providers.asr.options.max_words_per_caption));
    }
    let ass_path: Option<PathBuf> = if req.burn_subtitles {
        if let Some(t) = &effective_transcript {
            let p = if is_preview {
                scratch_dir.join(format!("preview_{preview_stamp}.ass"))
            } else if req.draft || opts.video_only {
                // Draft / intermediate renders use a different PlayRes: keep the final's .ass intact.
                renders_dir.join(format!("subtitles_{aspect_slug}{variant}_{}.ass", if req.draft { "draft" } else { "tmp" }))
            } else {
                renders_dir.join(format!("subtitles_{aspect_slug}.ass"))
            };
            fs::write(&p, burned_captions(t, cfg, brand, req, out_w, out_h))?;
            Some(p)
        } else {
            None
        }
    } else {
        None
    };

    // 3. Load zoom keyframes
    let zoom_plan = ZoomPlan::load(&project_dir.join("zoom_keyframes.json")).unwrap_or_default();
    let active_zooms = if req.apply_zooms
        && !zoom_plan.keyframes.is_empty()
        && (zoom_plan.source_file.is_empty() || zoom_plan.source_file == req.source_file)
    {
        zoom_plan.keyframes.clone()
    } else {
        vec![]
    };

    // 4. Filter existing B-roll & alpha motion overlay files
    let valid_brolls: Vec<(&BrollPlacement, PathBuf)> = req
        .broll_clips
        .iter()
        .filter_map(|b| {
            let p = resolve_clip(project_dir, &b.file);
            if p.exists() && b.end_ms > b.start_ms {
                Some((b, p))
            } else {
                None
            }
        })
        .collect();

    let valid_overlays: Vec<(&MotionOverlayPlacement, PathBuf)> = req
        .motion_overlays
        .iter()
        .filter_map(|o| {
            let p = project_dir.join(&o.clip_path);
            if p.exists() && o.end_ms > o.start_ms {
                Some((o, p))
            } else {
                None
            }
        })
        .collect();

    let music_path = if skip_audio {
        None
    } else {
        req.music_file
            .as_deref()
            .and_then(|m| resolve_music_file(project_dir, m))
    };

    // 5. Register all FFmpeg inputs in deterministic order
    let mut base_args: Vec<String> = vec!["-y".into()];
    if let (Some(lim), true) = (input_limit_sec, has_video) {
        base_args.push("-t".into());
        base_args.push(format!("{lim:.3}"));
    }
    base_args.push("-i".into());
    base_args.push(input.to_string_lossy().into_owned()); // input 0 = A-roll
    let mut next_input_idx = 1usize;

    let mut broll_input_indices = Vec::new();
    for (_b, path) in &valid_brolls {
        base_args.push("-i".into());
        base_args.push(path.to_string_lossy().into_owned());
        broll_input_indices.push(next_input_idx);
        next_input_idx += 1;
    }

    let mut overlay_input_indices = Vec::new();
    for (_o, path) in &valid_overlays {
        base_args.push("-i".into());
        base_args.push(path.to_string_lossy().into_owned());
        overlay_input_indices.push(next_input_idx);
        next_input_idx += 1;
    }

    let music_input_idx = if let Some(mp) = &music_path {
        base_args.push("-stream_loop".into());
        base_args.push("-1".into());
        base_args.push("-i".into());
        base_args.push(mp.to_string_lossy().into_owned());
        let idx = next_input_idx;
        next_input_idx += 1;
        Some(idx)
    } else {
        None
    };

    // Resolve real WAV/MP3 files for SFX cues (checks project/audio/sfx and workspace assets/sfx)
    let mut sfx_input_indices: Vec<Option<usize>> = Vec::new();
    for sfx in req.sfx_cues.iter().take(if skip_audio { 0 } else { 16 }) {
        if let Some(sfx_path) = resolve_sfx_file(project_dir, &sfx.kind) {
            base_args.push("-i".into());
            base_args.push(sfx_path.to_string_lossy().into_owned());
            sfx_input_indices.push(Some(next_input_idx));
            next_input_idx += 1;
        } else {
            sfx_input_indices.push(None);
        }
    }
    let _ = next_input_idx;

    // 6. Build Multi-Track FFmpeg filter_complex
    let mut filter_parts: Vec<String> = Vec::new();
    let v_after_trim: String;
    let a_after_trim: Option<String>;

    if !segments.is_empty() {
        if has_video {
            let mut v_concat_in = String::new();
            for (i, seg) in segments.iter().enumerate() {
                let s = seg.start_ms as f64 / 1000.0;
                let e = seg.end_ms as f64 / 1000.0;
                filter_parts.push(format!(
                    "[0:v]trim=start={s:.3}:end={e:.3},setpts=PTS-STARTPTS[vseg{i}]"
                ));
                v_concat_in.push_str(&format!("[vseg{i}]"));
            }
            filter_parts.push(format!(
                "{v_concat_in}concat=n={}:v=1:a=0[vtrim]",
                segments.len()
            ));
            v_after_trim = "[vtrim]".to_string();
        } else {
            v_after_trim = String::new();
        }

        if has_audio && !skip_audio {
            for (i, seg) in segments.iter().enumerate() {
                let s = seg.start_ms as f64 / 1000.0;
                let e = seg.end_ms as f64 / 1000.0;
                filter_parts.push(format!(
                    "[0:a]atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS[aseg{i}]"
                ));
            }
            // Keep sample-exact A/V sync across all jump-cuts with micro 12ms edge fades (no pops, zero drift!)
            let mut a_concat_in = String::new();
            for (i, seg) in segments.iter().enumerate() {
                let dur_sec = (seg.end_ms.saturating_sub(seg.start_ms) as f64 / 1000.0).max(0.05);
                let fade = 0.012_f64.min(dur_sec * 0.25);
                let fade_out_st = (dur_sec - fade).max(0.0);
                filter_parts.push(format!(
                    "[aseg{i}]afade=t=in:st=0:d={fade:.3},afade=t=out:st={fade_out_st:.3}:d={fade:.3}[afseg{i}]"
                ));
                a_concat_in.push_str(&format!("[afseg{i}]"));
            }
            filter_parts.push(format!(
                "{a_concat_in}concat=n={}:v=0:a=1[atrim]",
                segments.len()
            ));
            a_after_trim = Some("[atrim]".to_string());
        } else {
            a_after_trim = None;
        }
    } else {
        v_after_trim = if has_video { "[0:v]".to_string() } else { String::new() };
        a_after_trim = if has_audio && !skip_audio { Some("[0:a]".to_string()) } else { None };
    }

    // Preview: decimate the A-roll right after the cut/concat so the heavy graph sees only the
    // frames around the requested times (timestamps are preserved, so results are identical).
    let window_start_s = opts.start_ms.filter(|&a| a > 0).map(|a| a as f64 / 1000.0);
    let (main_keep, placed_keep): (Option<String>, Option<String>) = match (&opts.preview, window_start_s) {
        (Some(pv), _) => {
            let w = build_window_expr(&pv.times_ms);
            (Some(w.clone()), Some(w))
        }
        (None, Some(a)) => (
            Some(format!("gte(t,{a:.3})")),
            Some(format!("gte(t,{:.3})", (a - 0.5).max(0.0))),
        ),
        _ => (None, None),
    };
    let v_after_trim = match (&main_keep, has_video) {
        (Some(w), true) => {
            filter_parts.push(format!("{v_after_trim}select='{w}'[vsel]"));
            "[vsel]".to_string()
        }
        _ => v_after_trim,
    };

    // V1 Base: Either real A-roll video (hflip/reframe/zooms) OR a clean synthetic canvas for audio-only faceless voiceovers!
    let fast_render = req.draft || is_preview || opts.intermediate;
    let clock = if is_preview {
        ZoomClock::Timestamps
    } else {
        let fps = cfg.project.fps.max(1);
        ZoomClock::Frames { fps, first_s: (window_start_s.unwrap_or(0.0) * fps as f64 - 0.01).ceil().max(0.0) / fps as f64 }
    };
    if has_video {
        filter_parts.extend(build_v1_base_filters_with_mode(
            &v_after_trim,
            req,
            &active_zooms,
            out_w,
            out_h,
            cfg.project.fps,
            fast_render,
            clock,
        ));
    } else {
        let dur_sec = if !segments.is_empty() {
            let sum_ms: u64 = segments.iter().map(|s| s.end_ms.saturating_sub(s.start_ms)).sum();
            (sum_ms as f64 / 1000.0).max(0.5)
        } else {
            probe_duration_sec(&input).await.max(0.5)
        };
        let fps = cfg.project.fps.max(1);
        filter_parts.push(format!(
            "color=c=#0B0E14:s={out_w}x{out_h}:r={fps}:d={dur_sec:.3},format=yuv420p[vbase]"
        ));
    }
    let mut cur_v = "[vbase]".to_string();

    // V1.2 Optional Color Grade Look ("cinematic" | "moody" | "vibrant" | "warm"); anything else = ungraded.
    // "cinematic" must keep neutral walls neutral: phone footage is already contrasty and saturated.
    if let Some(grade) = req.color_grade.as_deref() {
        let g_expr = match grade.trim().to_lowercase().as_str() {
            "cinematic" => Some("eq=contrast=1.06:saturation=1.03,colorbalance=rs=-0.01:bs=0.015"),
            "moody" => Some("eq=contrast=1.18:saturation=0.82:brightness=-0.05,vignette=angle=PI/5"),
            "vibrant" => Some("eq=contrast=1.08:saturation=1.22:brightness=0.03"),
            "warm" => Some("eq=contrast=1.06:saturation=1.10,colorbalance=rs=0.04:gs=0.01:bs=-0.04"),
            // Cool shadows, warm highlights; the mid-tones (skin) are left where they are.
            "teal-orange" => Some("eq=contrast=1.08:saturation=1.06,colorbalance=rs=-0.06:bs=0.07:rh=0.06:bh=-0.06"),
            // Print stock: lifted blacks, rolled-off whites, a little warmth.
            "film" => Some("curves=all='0/0.03 0.25/0.23 0.75/0.79 1/0.97':r='0/0 0.5/0.515 1/1':b='0/0.01 0.5/0.49 1/0.96',eq=saturation=0.94"),
            "faded" => Some("curves=all='0/0.10 0.5/0.52 1/0.93',eq=saturation=0.78"),
            "noir" => Some("hue=s=0,curves=all='0/0 0.25/0.17 0.75/0.84 1/1'"),
            _ => None,
        };
        if let Some(expr) = g_expr {
            filter_parts.push(format!("{cur_v}{expr}[vgrade]"));
            cur_v = "[vgrade]".to_string();
        }
    }

    // V1.3 Optional custom `.cube` 3D LUT color grading
    if let Some(lut_raw) = req.lut_file.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let lut_path = {
            let p = Path::new(lut_raw);
            if p.is_absolute() && p.exists() {
                Some(p.to_path_buf())
            } else {
                [
                    project_dir.join(lut_raw),
                    project_dir.join("assets").join("luts").join(lut_raw),
                    project_dir.join("assets").join(lut_raw),
                ]
                .into_iter()
                .find(|c| c.exists())
            }
        };
        if let Some(lp) = lut_path {
            let esc = lp
                .to_string_lossy()
                .replace('\\', "/")
                .replace(':', "\\:")
                .replace('\'', "\\'");
            filter_parts.push(format!("{cur_v}format=rgb24,lut3d=file='{esc}',format=yuv420p[vlut]"));
            cur_v = "[vlut]".to_string();
        }
    }

    // V1.5 Timed CapCut Visual FX (flash, bw-punch, camera shake, whip-zoom, vignette)
    let scale_flags = if fast_render { "bilinear" } else { "bicubic" };
    for (i, fx_cue) in req.effects.iter().take(16).enumerate() {
        let s = fx_cue.at_ms as f64 / 1000.0;
        // These need time to be seen at all, so a short or missing duration is stretched.
        let shortest = match fx_cue.kind.as_str() {
            "light-leak" => 700,
            "vhs" | "glow" => 400,
            _ => 60,
        };
        let dur = (fx_cue.duration_ms.max(shortest) as f64) / 1000.0;
        let e = s + dur;
        let next_v = format!("[vfx{i}]");
        let fx_expr = match fx_cue.kind.as_str() {
            "flash" => format!(
                "{cur_v}eq=brightness=0.72:contrast=1.25:enable='between(t,{s:.3},{e:.3})'{next_v}"
            ),
            "bw-punch" | "bw" => format!(
                "{cur_v}eq=saturation=0:contrast=1.18:brightness=-0.04:enable='between(t,{s:.3},{e:.3})'{next_v}"
            ),
            "shake" => {
                let sw = ((out_w as f64) * 1.07).round() as u32 & !1;
                let sh = ((out_h as f64) * 1.07).round() as u32 & !1;
                format!(
                    "{cur_v}scale={sw}:{sh}:flags={scale_flags},\
                     crop={out_w}:{out_h}:\
                     x='clip((iw-ow)/2+if(between(t,{s:.3},{e:.3}),18*sin(t*62)*exp(-(t-{s:.3})*7),0),0,iw-ow)':\
                     y='clip((ih-oh)/2+if(between(t,{s:.3},{e:.3}),14*cos(t*74)*exp(-(t-{s:.3})*7),0),0,ih-oh)'{next_v}"
                )
            }
            "whip-zoom" => {
                let z = format!("(1+if(between(t,{s:.3},{e:.3}),0.16*sin(PI*(t-{s:.3})/{dur:.3}),0))");
                format!("{cur_v}{}{next_v}", camera_filter(&z, "0.5", "0.38", out_w, out_h, fast_render, clock))
            }
            "vignette" => format!(
                "{cur_v}vignette=angle=PI/5:enable='between(t,{s:.3},{e:.3})'{next_v}"
            ),
            "film-grain" => format!(
                "{cur_v}noise=alls=7:allf=t+u:enable='between(t,{s:.3},{e:.3})'{next_v}"
            ),
            "rgb-split" | "chromatic" => format!(
                "{cur_v}format=rgba,rgbashift=rh=-8:bh=8:enable='between(t,{s:.3},{e:.3})',format=yuv420p{next_v}"
            ),
            "blur-focus" => format!(
                "{cur_v}boxblur=luma_radius=6:luma_power=1:enable='between(t,{s:.3},{e:.3})'{next_v}"
            ),
            "letterbox" => {
                let bar_h = ((out_h as f64) * 0.11).round() as u32;
                let bot_y = out_h.saturating_sub(bar_h);
                format!(
                    "{cur_v}drawbox=x=0:y=0:w={out_w}:h={bar_h}:color=black:t=fill:enable='between(t,{s:.3},{e:.3})',drawbox=x=0:y={bot_y}:w={out_w}:h={bar_h}:color=black:t=fill:enable='between(t,{s:.3},{e:.3})'{next_v}"
                )
            }
            "punch-cut" => {
                let z = format!("if(between(t,{s:.3},{e:.3}),1.14,1)");
                format!("{cur_v}{}{next_v}", camera_filter(&z, "0.5", "0.36", out_w, out_h, fast_render, clock))
            }
            // A torn, colour-split copy jumps sideways ten times a second over the clean picture.
            "glitch" => format!(
                "{cur_v}split=2[gla{i}][glb{i}];\
                 [glb{i}]format=rgba,rgbashift=rh=-{px}:bh={px}:gv={half},noise=alls=12:allf=t,crop=iw:ih*0.42:0:'ih*0.58*mod(abs(sin(floor(t*10)*78.233))*4375.85,1)'[glc{i}];\
                 [gla{i}][glc{i}]overlay=x='W*0.05*(2*mod(abs(sin(floor(t*10)*12.9898))*4375.85,1)-1)':\
                 y='H*0.58*mod(abs(sin(floor(t*10)*78.233))*4375.85,1)':enable='between(t,{s:.3},{e:.3})'{next_v}",
                px = (out_w.min(out_h) / 70).max(4),
                half = (out_w.min(out_h) / 180).max(2),
            ),
            "vhs" => format!(
                "{cur_v}eq=saturation=0.8:contrast=1.06:brightness=0.02:enable='between(t,{s:.3},{e:.3})',\
                 chromashift=cbh={px}:crh=-{px}:enable='between(t,{s:.3},{e:.3})',\
                 gblur=sigma={blur:.2}:sigmaV=0:enable='between(t,{s:.3},{e:.3})',\
                 noise=alls=16:allf=t+u:enable='between(t,{s:.3},{e:.3})',\
                 drawgrid=w=iw+4:h={line}:t={thick}:c=black@0.22:enable='between(t,{s:.3},{e:.3})'{next_v}",
                px = (out_w.min(out_h) / 150).max(2),
                blur = out_w.min(out_h) as f64 / 700.0,
                line = (out_h / 240).max(3),
                thick = (out_h / 640).max(1),
            ),
            // Highlights bloom softly over the sharp picture.
            "glow" => format!(
                "{cur_v}format=gbrp,split=2[gwa{i}][gwb{i}];[gwb{i}]curves=all='0/0 0.45/0.06 1/1',gblur=sigma={sigma:.1}[gwc{i}];\
                 [gwa{i}][gwc{i}]blend=all_mode=screen:all_opacity=0.65:enable='between(t,{s:.3},{e:.3})',format=yuv420p{next_v}",
                sigma = out_w.min(out_h) as f64 / 36.0,
            ),
            // A warm flare drifts across, drawn tiny and enlarged because it has no detail.
            "light-leak" => format!(
                "color=c=black:s=64x64:r=30:d={dur:.3},format=gbrp,\
                 geq=r='255*exp(-(pow(X/W-1.25+1.5*T/{dur:.3},2)*7+pow(Y/H-0.3,2)*2.2))*sin(PI*T/{dur:.3})':\
                 g='122*exp(-(pow(X/W-1.25+1.5*T/{dur:.3},2)*11+pow(Y/H-0.3,2)*3))*sin(PI*T/{dur:.3})':\
                 b='46*exp(-(pow(X/W-1.25+1.5*T/{dur:.3},2)*16+pow(Y/H-0.3,2)*4))*sin(PI*T/{dur:.3})',\
                 scale={out_w}:{out_h}:flags=bicubic,setsar=1,setpts=PTS+{s:.3}/TB[lk{i}];\
                 {cur_v}format=gbrp,setsar=1[lkb{i}];\
                 [lkb{i}][lk{i}]blend=all_mode=screen:eof_action=pass:enable='between(t,{s:.3},{e:.3})',format=yuv420p{next_v}"
            ),
            _ => continue,
        };
        filter_parts.push(fx_expr);
        cur_v = next_v;
    }

    // V2 B-Roll Cutaways & PiP Split-Screen Layouts (with J-Cut / L-Cut visual timing offsets!)
    for (i, ((broll, _), in_idx)) in valid_brolls.iter().zip(broll_input_indices.iter()).enumerate() {
        let s = broll.start_ms.saturating_sub(broll.j_cut_ms) as f64 / 1000.0;
        let e = (broll.end_ms + broll.l_cut_ms) as f64 / 1000.0;
        let b_lbl = format!("[broll{i}]");
        let next_v = format!("[vbr{i}]");

        match broll.layout.trim().to_lowercase().as_str() {
            "split-top" => {
                // Top 54% B-roll + 6px accent divider, Bottom 46% live talking-head face centered cleanly!
                let top_h = ((out_h as f64) * 0.54).round() as u32 & !1;
                let bot_h = out_h.saturating_sub(top_h) & !1;
                let main_a = format!("[vsp_a{i}]");
                let main_b = format!("[vsp_b{i}]");
                let cam_bot = format!("[vcambot{i}]");
                let split_comp = format!("[vsplit{i}]");
                filter_parts.push(format!("{cur_v}split=2{main_a}{main_b}"));
                filter_parts.push(format!(
                    "[{in_idx}:v]scale={out_w}:{top_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={out_w}:{top_h}:x='(iw-ow)/2':y=0,drawbox=x=0:y={}:w={out_w}:h=6:color=#10B981:t=fill,format=rgba,setpts=PTS-STARTPTS+{s:.3}/TB{b_lbl}",
                    top_h.saturating_sub(6)
                ));
                filter_parts.push(format!(
                    "{main_b}scale={out_w}:{bot_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={out_w}:{bot_h}:x='(iw-ow)/2':y='(ih-oh)*0.52',format=rgba{cam_bot}"
                ));
                filter_parts.push(format!(
                    "{main_a}{b_lbl}overlay=0:0:enable='between(t,{s:.3},{e:.3})':eof_action=pass{split_comp}"
                ));
                filter_parts.push(format!(
                    "{split_comp}{cam_bot}overlay=0:{top_h}:enable='between(t,{s:.3},{e:.3})':eof_action=pass{next_v}"
                ));
            }
            "pip-corner" => {
                // Full-screen B-roll + framed live webcam PiP bubble in bottom-right above captions!
                let pip_w = ((out_w as f64) * 0.30).round() as u32 & !1;
                let pip_h = ((out_h as f64) * 0.22).round() as u32 & !1;
                let pip_x = out_w.saturating_sub(pip_w + 36);
                let pip_y = out_h.saturating_sub(pip_h + 440);
                let main_a = format!("[vpip_a{i}]");
                let main_b = format!("[vpip_b{i}]");
                let cam_pip = format!("[vcampip{i}]");
                let pip_mid = format!("[vpipmid{i}]");
                filter_parts.push(format!("{cur_v}split=2{main_a}{main_b}"));
                filter_parts.push(format!(
                    "[{in_idx}:v]scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={out_w}:{out_h},format=rgba,setpts=PTS-STARTPTS+{s:.3}/TB{b_lbl}"
                ));
                filter_parts.push(format!(
                    "{main_b}scale={pip_w}:{pip_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={pip_w}:{pip_h}:x='(iw-ow)/2':y='(ih-oh)*0.25',pad=w=iw+8:h=ih+8:x=4:y=4:color=#10B981,format=rgba{cam_pip}"
                ));
                filter_parts.push(format!(
                    "{main_a}{b_lbl}overlay=0:0:enable='between(t,{s:.3},{e:.3})':eof_action=pass{pip_mid}"
                ));
                filter_parts.push(format!(
                    "{pip_mid}{cam_pip}overlay={pip_x}:{pip_y}:enable='between(t,{s:.3},{e:.3})':eof_action=pass{next_v}"
                ));
            }
            "card-top" => {
                // Talking-head full screen with sleek framed showcase card floating in top half
                let cw = ((out_w as f64) * 0.78).round() as u32 & !1;
                let ch = ((out_h as f64) * 0.44).round() as u32 & !1;
                let cx = (out_w.saturating_sub(cw + 12)) / 2;
                let cy = 140u32;
                filter_parts.push(format!(
                    "[{in_idx}:v]scale={cw}:{ch}:force_original_aspect_ratio=increase:flags=lanczos,crop={cw}:{ch}:x='(iw-ow)/2':y=0,pad=w=iw+12:h=ih+12:x=6:y=6:color=#0B0E14,format=rgba,setpts=PTS-STARTPTS+{s:.3}/TB{b_lbl}"
                ));
                filter_parts.push(format!(
                    "{cur_v}{b_lbl}overlay={cx}:{cy}:enable='between(t,{s:.3},{e:.3})':eof_action=pass{next_v}"
                ));
            }
            "before-after" => {
                // Main clip (before) and b-roll (after) shown together: stacked in vertical video,
                // side by side in landscape, split by a thin white divider.
                let vertical = out_h >= out_w;
                let (half_w, half_h) = if vertical {
                    (out_w, (out_h / 2) & !1)
                } else {
                    ((out_w / 2) & !1, out_h)
                };
                let (after_x, after_y) = if vertical { (0, half_h) } else { (half_w, 0) };
                let main_a = format!("[vba_a{i}]");
                let main_b = format!("[vba_b{i}]");
                let before = format!("[vbefore{i}]");
                let with_before = format!("[vbamid{i}]");
                filter_parts.push(format!("{cur_v}split=2{main_a}{main_b}"));
                filter_parts.push(format!(
                    "{main_b}scale={half_w}:{half_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={half_w}:{half_h},format=rgba{before}"
                ));
                filter_parts.push(format!(
                    "[{in_idx}:v]scale={half_w}:{half_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={half_w}:{half_h},format=rgba,setpts=PTS-STARTPTS+{s:.3}/TB{b_lbl}"
                ));
                let divider = if vertical {
                    format!("drawbox=x=0:y={}:w={out_w}:h=6:color=white:t=fill", half_h.saturating_sub(3))
                } else {
                    format!("drawbox=x={}:y=0:w=6:h={out_h}:color=white:t=fill", half_w.saturating_sub(3))
                };
                filter_parts.push(format!(
                    "{main_a}{before}overlay=0:0:enable='between(t,{s:.3},{e:.3})':eof_action=pass{with_before}"
                ));
                filter_parts.push(format!(
                    "{with_before}{b_lbl}overlay={after_x}:{after_y}:enable='between(t,{s:.3},{e:.3})':eof_action=pass,{divider}:enable='between(t,{s:.3},{e:.3})'{next_v}"
                ));
            }
            "wipe-reveal" => {
                // The b-roll (after) is revealed over the main clip (before) by a hard edge moving
                // left to right across the first 45% of the placement (capped at 1.6s).
                let reveal = ((e - s) * 0.45).clamp(0.3, 1.6);
                filter_parts.push(format!(
                    "[{in_idx}:v]scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags=lanczos,crop={out_w}:{out_h},format=rgba,setpts=PTS-STARTPTS+{s:.3}/TB,\
                     geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lte(X,W*min(1,max(0,(T-{s:.3})/{reveal:.3}))),255,0)'{b_lbl}"
                ));
                filter_parts.push(format!(
                    "{cur_v}{b_lbl}overlay=0:0:enable='between(t,{s:.3},{e:.3})':eof_action=pass{next_v}"
                ));
            }
            _ => {
                // Default fullscreen cutaway with optional smooth entrance/exit transition ("fade" | "slide-left" | "slide-right" | "slide-up")
                let dur = (e - s).max(0.2);
                let t_sec = (broll.transition_ms.clamp(100, 1500) as f64 / 1000.0).min(dur * 0.45);
                let tr_in = broll
                    .transition_in
                    .as_deref()
                    .unwrap_or("cut")
                    .trim()
                    .to_ascii_lowercase();
                let tr_out = broll
                    .transition_out
                    .as_deref()
                    .unwrap_or("cut")
                    .trim()
                    .to_ascii_lowercase();

                let mut alpha_fades = String::new();
                if tr_in == "fade" || tr_in == "dissolve" {
                    alpha_fades.push_str(&format!(",fade=t=in:st=0:d={t_sec:.3}:alpha=1"));
                }
                if tr_out == "fade" || tr_out == "dissolve" {
                    let out_st = (dur - t_sec).max(0.0);
                    alpha_fades.push_str(&format!(",fade=t=out:st={out_st:.3}:d={t_sec:.3}:alpha=1"));
                }

                let eq_filter = if broll.brightness.is_some() || broll.contrast.is_some() || broll.saturation.is_some() {
                    let br = broll.brightness.unwrap_or(0.0).clamp(-0.5, 0.5);
                    let ct = broll.contrast.unwrap_or(1.0).clamp(0.5, 1.8);
                    let st = broll.saturation.unwrap_or(1.0).clamp(0.0, 2.0);
                    format!(",eq=brightness={br:.3}:contrast={ct:.3}:saturation={st:.3}")
                } else {
                    String::new()
                };

                let b_fmt = if alpha_fades.is_empty() { "yuv420p" } else { "rgba" };
                filter_parts.push(format!(
                    "[{in_idx}:v]scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags={scale_flags},crop={out_w}:{out_h}{eq_filter},format={b_fmt}{alpha_fades},setpts=PTS-STARTPTS+{s:.3}/TB{b_lbl}"
                ));

                let (ox, oy) = match tr_in.as_str() {
                    "slide-left" => (
                        format!("if(lt(t,{s:.3}+{t_sec:.3}),W*pow(1-(t-{s:.3})/{t_sec:.3},2),0)"),
                        "0".to_string(),
                    ),
                    "slide-right" => (
                        format!("if(lt(t,{s:.3}+{t_sec:.3}),-W*pow(1-(t-{s:.3})/{t_sec:.3},2),0)"),
                        "0".to_string(),
                    ),
                    "slide-up" => (
                        "0".to_string(),
                        format!("if(lt(t,{s:.3}+{t_sec:.3}),H*pow(1-(t-{s:.3})/{t_sec:.3},2),0)"),
                    ),
                    _ => ("0".to_string(), "0".to_string()),
                };

                filter_parts.push(format!(
                    "{cur_v}{b_lbl}overlay=x='{ox}':y='{oy}':enable='between(t,{s:.3},{e:.3})':eof_action=pass{next_v}"
                ));
            }
        }
        cur_v = next_v;
    }

    // V3 Alpha-Transparent Playwright Motion Overlays (floats crisp animations directly over video!)
    for (i, ((ov, _), in_idx)) in valid_overlays.iter().zip(overlay_input_indices.iter()).enumerate() {
        let s = ov.start_ms as f64 / 1000.0;
        let e = ov.end_ms as f64 / 1000.0;
        let o_lbl = format!("[mov{i}]");
        let next_v = format!("[vov{i}]");
        filter_parts.push(format!(
            "[{in_idx}:v]scale={out_w}:{out_h}:flags={scale_flags},format=rgba,setpts=PTS-STARTPTS+{s:.3}/TB{o_lbl}"
        ));
        filter_parts.push(format!(
            "{cur_v}{o_lbl}overlay=0:0:enable='between(t,{s:.3},{e:.3})':eof_action=pass{next_v}"
        ));
        cur_v = next_v;
    }

    // V4 Burn-in Viral Karaoke ASS Subtitles + convert back to yuv420p
    if let Some(ass) = &ass_path {
        let escaped = ass
            .to_string_lossy()
            .replace('\\', "/")
            .replace(':', "\\:");
        // Point libass at the bundled caption fonts (e.g. Inter Display Light for "editorial-thin")
        let fonts_opt = resolve_caption_fonts_dir(project_dir)
            .map(|d| {
                let raw = d.to_string_lossy();
                let esc = raw
                    .trim_start_matches(r"\\?\")
                    .replace('\\', "/")
                    .replace(':', "\\:");
                format!(":fontsdir='{esc}'")
            })
            .unwrap_or_default();
        filter_parts.push(format!("{cur_v}ass='{escaped}'{fonts_opt},format=yuv420p[vout]"));
    } else {
        filter_parts.push(format!("{cur_v}format=yuv420p[vout]"));
    }

    // A1/A2/A3 Audio Mastering: Voice + Procedural Synced SFX + Optional Auto-Ducked Music + -14 LUFS
    let mut sfx_applied = 0usize;
    let final_a_map = if let Some(al) = a_after_trim {
        let target_i = cfg.providers.audio.target_lufs;
        let tp = cfg.providers.audio.true_peak_db;

        let mut mix_inputs = vec!["[voice_clean]".to_string()];
        filter_parts.push(format!(
            "{al}highpass=f=75,aresample=48000,aformat=channel_layouts=stereo[voice_clean]"
        ));

        // Synced Creator SFX cues: loads real WAV/MP3 from project/audio/sfx or assets/sfx (fallback to synth)
        for (i, (sfx, maybe_in_idx)) in req
            .sfx_cues
            .iter()
            .take(16)
            .zip(sfx_input_indices.iter())
            .enumerate()
        {
            let delay = sfx.at_ms;
            let vol = sfx.volume.unwrap_or(0.30).clamp(0.05, 1.2);
            let sfx_lbl = format!("[sfx{i}]");
            let chain = if let Some(in_idx) = maybe_in_idx {
                format!(
                    "[{in_idx}:a]aresample=48000,aformat=channel_layouts=stereo,volume={vol:.2},adelay={delay}|{delay}{sfx_lbl}"
                )
            } else {
                match sfx.kind.as_str() {
                    "thud" | "vine_boom" => format!(
                        "sine=f=95:d=0.22,afade=t=in:st=0:d=0.01,afade=t=out:st=0.03:d=0.19,volume=0.32,aresample=48000,aformat=channel_layouts=stereo,adelay={delay}|{delay}{sfx_lbl}"
                    ),
                    "pop" | "imessage_ding" => format!(
                        "sine=f=880:d=0.14,afade=t=in:st=0:d=0.005,afade=t=out:st=0.02:d=0.12,volume=0.24,aresample=48000,aformat=channel_layouts=stereo,adelay={delay}|{delay}{sfx_lbl}"
                    ),
                    _ => format!(
                        "anoisesrc=c=pink:d=0.28,bandpass=f=750:w=500,afade=t=in:st=0:d=0.08,afade=t=out:st=0.12:d=0.16,volume=0.20,aresample=48000,aformat=channel_layouts=stereo,adelay={delay}|{delay}{sfx_lbl}"
                    ),
                }
            };
            filter_parts.push(chain);
            mix_inputs.push(sfx_lbl);
            sfx_applied += 1;
        }

        if let Some(m_idx) = music_input_idx {
            let mvol = req.music_volume.unwrap_or(0.16).clamp(0.03, 0.60);
            filter_parts.push(format!(
                "[voice_clean]asplit=2[vmain][vsc];\
                 [{m_idx}:a]aresample=48000,aformat=channel_layouts=stereo,volume={mvol:.2}[mbed];\
                 [mbed][vsc]sidechaincompress=threshold=0.035:ratio=6:attack=20:release=280[mduck]"
            ));
            mix_inputs[0] = "[vmain]".to_string();
            mix_inputs.push("[mduck]".to_string());
        }

        if mix_inputs.len() == 1 {
            filter_parts.push(format!(
                "{}loudnorm=I={target_i}:TP={tp}:LRA=11[aout]",
                mix_inputs[0]
            ));
        } else {
            filter_parts.push(format!(
                "{}amix=inputs={}:duration=first:dropout_transition=2:normalize=0,loudnorm=I={target_i}:TP={tp}:LRA=11[aout]",
                mix_inputs.join(""),
                mix_inputs.len()
            ));
        }
        Some("[aout]")
    } else {
        None
    };

    if let Some(w) = &placed_keep {
        for line in filter_parts.iter_mut() {
            *line = decimate_placed_input(line, w);
        }
    }

    // Preview: pick the requested frames AFTER all compositing, tile them into one sheet.
    let mut video_map = "[vout]";
    if let Some(pv) = &opts.preview {
        let rows = pv.times_ms.len().div_ceil(3).max(1);
        filter_parts.push(format!(
            "[vout]select='{}',tile=3x{rows}:padding=0:margin=0[vsheet]",
            build_select_expr(&pv.times_ms)
        ));
        video_map = "[vsheet]";
    }
    if let (Some(a), None) = (window_start_s, &opts.preview) {
        // Shift the kept window to start at 0 AFTER all compositing (frames were timed at their real t).
        filter_parts.push(format!("[vout]setpts=PTS-{a:.3}/TB[vshift]"));
        video_map = "[vshift]";
    }

    // Pass the graph via a script file: large multi-track graphs exceed the
    // Windows command-line limit (os error 206) when given inline.
    let filter_script = if is_preview {
        scratch_dir.join(format!("preview_{preview_stamp}.filter.txt"))
    } else {
        out_path.with_extension("filter.txt")
    };
    std::fs::write(&filter_script, filter_parts.join(";\n"))?;
    base_args.push("-/filter_complex".into());
    base_args.push(filter_script.to_string_lossy().into_owned());
    base_args.push("-map".into());
    base_args.push(video_map.into());
    if let Some(am) = final_a_map {
        base_args.push("-map".into());
        base_args.push(am.to_string());
        base_args.push("-c:a".into());
        base_args.push("aac".into());
        base_args.push("-b:a".into());
        base_args.push("192k".into());
        // loudnorm outputs 192 kHz, which AAC would otherwise keep as 96 kHz.
        base_args.push("-ar".into());
        base_args.push("48000".into());
    }

    // Same graph, window and source files as last time: keep the working copy instead of re-rendering it.
    let reuse_key = opts.intermediate.then(|| {
        intermediate_key(&base_args, &filter_parts, (opts.start_ms, opts.limit_ms, cfg.project.fps as u64))
    });
    let reuse_file = out_path.with_extension("key");
    let intermediate_result = |filename: String| MasterRenderResult {
        output_path: out_path.to_string_lossy().into_owned(),
        filename,
        aspect_ratio: req.aspect_ratio.clone(),
        width: out_w,
        height: out_h,
        segments_kept: if segments.is_empty() { 1 } else { segments.len() },
        broll_applied: valid_brolls.len(),
        overlays_applied: valid_overlays.len(),
        sfx_applied: 0,
        burned_subtitles: ass_path.is_some(),
        applied_zooms: active_zooms.len(),
        normalized_lufs: cfg.providers.audio.target_lufs,
        qa_contact_sheet: None,
        qa_contact_times_ms: vec![],
    };
    if let Some(key) = &reuse_key {
        if out_path.is_file() && fs::read_to_string(&reuse_file).is_ok_and(|k| &k == key) {
            let _ = fs::remove_file(&filter_script);
            return Ok(intermediate_result(filename));
        }
        let _ = fs::remove_file(&reuse_file);
    }

    // Write atomically to a temp file and rename ONLY after FFmpeg exits 0 so
    // interrupted/cancelled renders NEVER corrupt the playable final MP4!
    let tmp_out_path = if is_preview {
        scratch_dir.join(format!(".rendering_preview_{preview_stamp}.png"))
    } else {
        renders_dir.join(format!(".rendering_{filename}"))
    };
    let _ = std::fs::remove_file(&tmp_out_path);

    let detected_enc = tokio::task::spawn_blocking(crate::ffmpeg::detect_h264_encoder)
        .await
        .unwrap_or(crate::ffmpeg::H264Encoder::Libx264);
    let run_ffmpeg_with = |enc: crate::ffmpeg::H264Encoder| {
        let mut c = Command::new("ffmpeg");
        c.args(&base_args);
        if let Some(lim) = opts.limit_ms {
            let dur_ms = lim.saturating_sub(opts.start_ms.unwrap_or(0));
            c.args(["-t", &format!("{:.3}", dur_ms as f64 / 1000.0)]);
        }
        if is_preview {
            c.args(["-fps_mode", "vfr", "-frames:v", "1", "-update", "1", "-f", "image2"]);
        } else {
            c.args(["-r", &cfg.project.fps.to_string()]);
            if opts.intermediate {
                // Fast near-lossless x264 intermediate (matte base): never a deliverable.
                c.args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "18", "-pix_fmt", "yuv420p", "-an"]);
            } else if req.draft && enc == crate::ffmpeg::H264Encoder::Libx264 {
                c.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p"]);
            } else {
                c.args(crate::ffmpeg::h264_encode_args(enc, req.draft));
            }
            c.args(["-movflags", "+faststart"]);
        }
        c.arg(tmp_out_path.to_string_lossy().as_ref());
        #[cfg(windows)]
        c.creation_flags(0x0800_0000);
        c
    };

    let mut used_enc = if opts.intermediate || is_preview {
        crate::ffmpeg::H264Encoder::Libx264
    } else {
        detected_enc
    };
    let mut out = run_ffmpeg_with(used_enc).output().await?;
    // If a hardware GPU encoder fails on an unusual filtergraph, fall back seamlessly to software libx264.
    if !out.status.success() && used_enc.is_hardware() {
        let _ = std::fs::remove_file(&tmp_out_path);
        used_enc = crate::ffmpeg::H264Encoder::Libx264;
        out = run_ffmpeg_with(used_enc).output().await?;
    }
    let stderr_text = String::from_utf8_lossy(&out.stderr).trim().to_string();

    // Always persist full FFmpeg debug log + filtergraph to projects/<name>/logs/render_latest.log
    let logs_dir = project_dir.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);
    let log_content = format!(
        "=== Zeiko FFmpeg Master Render Log ===\nOutput: {}\nEncoder: {} (draft={})\nStatus: {:?}\nSegments: {} | B-Roll: {} | Overlays: {} | SFX: {}\n\n--- FILTERGRAPH ---\n{}\n\n--- FFMPEG STDERR ---\n{}\n",
        out_path.display(),
        used_enc.ffmpeg_name(),
        req.draft,
        out.status.code(),
        segments.len(),
        valid_brolls.len(),
        valid_overlays.len(),
        sfx_applied,
        filter_parts.join(";\n"),
        stderr_text
    );
    let log_name = if is_preview { "preview_latest.log" } else { "render_latest.log" };
    let _ = std::fs::write(logs_dir.join(log_name), log_content);
    let _ = std::fs::remove_file(&filter_script);
    if let Some(ass) = &ass_path {
        if is_preview {
            let _ = std::fs::remove_file(ass);
        }
    }

    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp_out_path);
        return Err(VhError::Worker {
            provider: "ffmpeg-master".into(),
            message: stderr_text,
        });
    }

    if let Some(pv) = &opts.preview {
        std::fs::rename(&tmp_out_path, &preview_png)?;
        return Ok(MasterRenderResult {
            output_path: preview_png.to_string_lossy().into_owned(),
            filename: preview_png.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            aspect_ratio: req.aspect_ratio.clone(),
            width: out_w,
            height: out_h,
            segments_kept: if segments.is_empty() { 1 } else { segments.len() },
            broll_applied: valid_brolls.len(),
            overlays_applied: valid_overlays.len(),
            sfx_applied: 0,
            burned_subtitles: ass_path.is_some(),
            applied_zooms: active_zooms.len(),
            normalized_lufs: cfg.providers.audio.target_lufs,
            qa_contact_sheet: Some(preview_png.to_string_lossy().into_owned()),
            qa_contact_times_ms: pv.times_ms.clone(),
        });
    }

    // Atomic swap onto final MP4 path
    let _ = std::fs::remove_file(&out_path);
    std::fs::rename(&tmp_out_path, &out_path)?;

    // 7. Generate 6-frame Visual QA contact sheet for agent/user inspection
    if opts.video_only {
        // Intermediate (matte base): no contact sheet, no audio.
        if let Some(key) = &reuse_key {
            let _ = fs::write(&reuse_file, key);
        }
        return Ok(intermediate_result(filename));
    }
    let draft_tag = if req.draft { "_draft" } else { "" };
    let qa_png = project_dir.join("qa").join(format!("contact_{stem}_{aspect_slug}{variant}{draft_tag}.png"));
    crate::progress::report(project_dir, "render_composite", "Building the contact sheet", 2, 2);
    // Frames are picked at the hook, zoom peaks and landed type cards so QA sees the risky moments.
    let out_dur_ms = (probe_duration_sec(&out_path).await * 1000.0) as u64;
    let zoom_spans: Vec<(u64, u64, f64)> =
        active_zooms.iter().map(|z| (z.start_ms, z.end_ms, z.scale)).collect();
    let overlay_spans: Vec<(u64, u64)> =
        req.motion_overlays.iter().map(|o| (o.start_ms, o.end_ms)).collect();
    let qa_times = pick_contact_times(out_dur_ms, &zoom_spans, &overlay_spans);
    let qa_sheet = generate_qa_contact_sheet_at(&out_path, &qa_png, &qa_times).await;
    if !opts.video_only {
        append_render_log(
            project_dir,
            "render_composite",
            req.draft,
            render_started.elapsed().as_millis() as u64,
            &rel_to_project(project_dir, &out_path),
        );
    }

    Ok(MasterRenderResult {
        output_path: out_path.to_string_lossy().into_owned(),
        filename,
        aspect_ratio: req.aspect_ratio.clone(),
        width: out_w,
        height: out_h,
        segments_kept: if segments.is_empty() { 1 } else { segments.len() },
        broll_applied: valid_brolls.len(),
        overlays_applied: valid_overlays.len(),
        sfx_applied,
        burned_subtitles: ass_path.is_some(),
        applied_zooms: active_zooms.len(),
        normalized_lufs: cfg.providers.audio.target_lufs,
        qa_contact_sheet: qa_sheet,
        qa_contact_times_ms: qa_times,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_transcript() -> Transcript {
        Transcript::from_srt(
            "1\n00:00:00,000 --> 00:00:02,000\nUm hello world\n\n2\n00:00:04,000 --> 00:00:06,000\nZeiko works.\n",
            "raw/a.mp4",
        )
        .unwrap()
    }

    #[test]
    fn picture_lock_signature_changes_with_cuts_and_policy() {
        let mut t = sample_transcript();
        let sig = |t: &Transcript, p: (u64, u64)| cut_signature(Some(t), p, &[]).unwrap();
        let a = sig(&t, (1200, 150));
        assert_eq!(a, sig(&t, (1200, 150)));
        assert_ne!(a, sig(&t, (450, 90)));
        t.words[0].cut = true;
        assert_ne!(a, sig(&t, (1200, 150)));
        let b = sig(&t, (1200, 150));
        // Retiming a CUT word does not matter; retiming a kept word does.
        t.words[0].start_ms += 10;
        assert_eq!(b, sig(&t, (1200, 150)));
        t.words[1].start_ms += 10;
        assert_ne!(b, sig(&t, (1200, 150)));
        // Ripple cuts count too, with or without a transcript.
        let cut = [crate::ripple::SourceCut { start_ms: 100, end_ms: 900 }];
        assert_ne!(b, cut_signature(Some(&t), (1200, 150), &cut).unwrap());
        assert!(cut_signature(None, (1200, 150), &[]).is_none());
        assert!(cut_signature(None, (1200, 150), &cut).is_some());
    }

    #[test]
    fn picture_lock_warns_only_after_cuts_change() {
        let dir = std::env::temp_dir().join(format!("vh_lock_{}", unix_ms()));
        fs::create_dir_all(&dir).unwrap();
        let mut t = sample_transcript();
        let mut plan: MasterRenderRequest = serde_json::from_value(serde_json::json!({ "source_file": "a.mp4" })).unwrap();
        assert!(!picture_lock_broken(&dir, Some(&t), &plan)); // nothing recorded
        record_picture_lock(&dir, Some(&t), &plan);
        assert!(!picture_lock_broken(&dir, Some(&t), &plan));
        t.words[2].cut = true;
        assert!(picture_lock_broken(&dir, Some(&t), &plan));
        record_picture_lock(&dir, Some(&t), &plan);
        plan.cuts.push(crate::ripple::SourceCut { start_ms: 0, end_ms: 500 });
        assert!(picture_lock_broken(&dir, Some(&t), &plan));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn intermediate_key_changes_with_sources_graph_and_window() {
        let src = std::env::temp_dir().join(format!("vh_key_{}.mp4", unix_ms()));
        fs::write(&src, b"one").unwrap();
        let args = vec!["-i".to_string(), src.to_string_lossy().into_owned()];
        let graph = vec!["[0:v]null[vout]".to_string()];
        let win = (Some(0), Some(1000), 30);
        let key = intermediate_key(&args, &graph, win);
        assert_eq!(key, intermediate_key(&args, &graph, win));
        assert_ne!(key, intermediate_key(&args, &["[0:v]hflip[vout]".to_string()], win));
        assert_ne!(key, intermediate_key(&args, &graph, (Some(0), Some(2000), 30)));
        fs::write(&src, b"longer").unwrap();
        assert_ne!(key, intermediate_key(&args, &graph, win));
        let _ = fs::remove_file(&src);
    }

    #[test]
    fn preview_select_expr_and_tile_dims() {
        let e = build_select_expr(&[1_000, 2_500]);
        assert_eq!(
            e,
            "gte(t,1.000)*(lt(prev_t,1.000)+isnan(prev_t))+gte(t,2.500)*(lt(prev_t,2.500)+isnan(prev_t))"
        );
        let line = "[3:v]scale=540:960,crop=540:960,format=rgba,setpts=PTS-STARTPTS+6.000/TB[broll0]";
        let d = decimate_placed_input(line, "W");
        assert_eq!(d, "[3:v]setpts=PTS-STARTPTS+6.000/TB,select='W',setpts=PTS-6.000/TB,scale=540:960,crop=540:960,format=rgba,setpts=PTS+6.000/TB[broll0]");
        // A-roll (input 0) and non-placement lines are untouched.
        assert_eq!(decimate_placed_input("[0:v]trim=start=1:end=2,setpts=PTS-STARTPTS[v]", "W"), "[0:v]trim=start=1:end=2,setpts=PTS-STARTPTS[v]");
        assert_eq!(dims_for_width("9:16", 540), (540, 960));
        assert_eq!(dims_for_width("16:9", 540), (540, 304));
        assert_eq!(draft_dims("16:9"), (960, 540));
        assert_eq!(draft_dims("9:16"), (540, 960));
        assert_eq!(draft_dims("4:5"), (540, 676));
    }

    #[test]
    fn draft_filename_never_collides_with_final() {
        assert_eq!(draft_filename("final_aroll_9x16.mp4"), "final_aroll_9x16_draft.mp4");
        assert_ne!(draft_filename("final_a_9x16_x.mp4"), "final_a_9x16_x.mp4");
    }

    #[test]
    fn truncate_segments_bounds_output_timeline() {
        let segs = vec![
            KeepSegment { start_ms: 0, end_ms: 2_000 },
            KeepSegment { start_ms: 5_000, end_ms: 9_000 },
            KeepSegment { start_ms: 12_000, end_ms: 15_000 },
        ];
        let t = truncate_segments(&segs, 3_000);
        assert_eq!(t.len(), 2);
        assert_eq!((t[1].start_ms, t[1].end_ms), (5_000, 6_000));
        assert_eq!(truncate_segments(&segs, 99_000).len(), 3);
    }

    #[test]
    fn draft_flag_not_serialized_when_false() {
        let plan: MasterRenderRequest = serde_json::from_str(r#"{"source_file":"a.mp4"}"#).unwrap();
        assert!(!serde_json::to_string(&plan).unwrap().contains("draft"));
    }

    #[test]
    fn keep_segments_trim_cut_words_and_remap_timings() {
        let mut t = Transcript::from_srt(
            "1\n00:00:00,000 --> 00:00:02,000\nUm hello world\n\n2\n00:00:04,000 --> 00:00:06,000\nZeiko works.\n",
            "raw/a.mp4",
        )
        .unwrap();
        t.words[0].cut = true;
        let (segs, remapped) = compute_keep_segments_and_remap(&t, 700, 50);
        assert_eq!(segs.len(), 2);
        assert_eq!(remapped.words.len(), 4);
        assert!(remapped.words[0].text.contains("hello"));
        assert!(remapped.duration_ms < 5000);
    }

    #[test]
    fn cut_word_always_forces_a_jump_cut_and_padding_never_leaks_into_it() {
        // "so [um] then" with tiny gaps: even under a 1.2s natural threshold the um must go.
        let mut t = Transcript::from_srt(
            "1\n00:00:00,000 --> 00:00:01,500\nso um then\n",
            "raw/a.mp4",
        )
        .unwrap();
        t.words[1].cut = true;
        let um = (t.words[1].start_ms, t.words[1].end_ms);
        let (segs, remapped) = compute_keep_segments_and_remap(&t, 1200, 150);
        assert_eq!(segs.len(), 2, "cut word must split the segment");
        assert!(segs[0].end_ms <= um.0, "padding leaked into the cut word");
        assert!(segs[1].start_ms >= um.1, "padding leaked into the cut word");
        assert_eq!(remapped.words.len(), 2);
    }

    #[test]
    fn natural_pacing_keeps_short_pauses() {
        let req: MasterRenderRequest = serde_json::from_str(r#"{"source_file":"clip.mp4"}"#).unwrap();
        assert_eq!(req.silence_policy(), (1200, 150));
        let tight: MasterRenderRequest =
            serde_json::from_str(r#"{"source_file":"clip.mp4","pacing":"tight"}"#).unwrap();
        assert_eq!(tight.silence_policy(), (450, 90));
        let legacy: MasterRenderRequest =
            serde_json::from_str(r#"{"source_file":"clip.mp4","trim_silences_ms":550}"#).unwrap();
        assert_eq!(legacy.silence_policy(), (550, 90));
    }

    #[test]
    fn contact_sheet_lands_on_hook_zoom_peaks_and_cards() {
        let times = pick_contact_times(90_000, &[(20_000, 24_000, 1.2), (50_000, 52_000, 1.15)], &[(30_000, 33_000), (70_000, 72_000)]);
        assert_eq!(times.len(), 6);
        assert!(times.windows(2).all(|w| w[0] < w[1]));
        assert!(times.contains(&1_000), "hook frame");
        assert!(times.contains(&22_000), "biggest zoom peak");
        assert!(times.contains(&51_000), "second zoom peak");
        assert!(times.iter().any(|t| (31_000..33_000).contains(t)), "landed card");
        // Very short clip still yields 6 frames.
        assert_eq!(pick_contact_times(3_000, &[], &[]).len(), 6);
    }

    #[test]
    fn plan_review_flags_unmotivated_and_mismatched_sfx() {
        let plan: MasterRenderRequest = serde_json::from_str(
            r#"{"source_file":"aroll.mp4",
                "effects":[{"kind":"flash","at_ms":5000,"duration_ms":120}],
                "sfx_cues":[{"kind":"whoosh_real","at_ms":5050},{"kind":"pop_real","at_ms":12000}]}"#,
        )
        .unwrap();
        let w = review_edit_plan(&plan, &[], Some(30_000));
        assert!(w.iter().any(|m| m.contains("Heavy sounds on subtle visuals") && m.contains("whoosh_real")));
        assert!(w.iter().any(|m| m.contains("nothing moving") && m.contains("pop_real")));
        let clean: MasterRenderRequest = serde_json::from_str(
            r#"{"source_file":"aroll.mp4","effects":[{"kind":"whip-zoom","at_ms":5000}],"sfx_cues":[{"kind":"whoosh_real","at_ms":5000}]}"#,
        )
        .unwrap();
        assert!(review_edit_plan(&clean, &[], Some(30_000)).is_empty());

        // Leaning on ready-made graphics is flagged; one or two next to custom scenes is not.
        let overlays = |files: &[&str]| -> MasterRenderRequest {
            let list: Vec<_> = files.iter().enumerate().map(|(i, f)| serde_json::json!({
                "clip_path": format!("scenes/{f}_rendered.mov"), "start_ms": i * 5000, "end_ms": i * 5000 + 3000 })).collect();
            serde_json::from_value(serde_json::json!({ "source_file": "aroll.mp4", "motion_overlays": list })).unwrap()
        };
        assert!(ready_made_graphics_note(&overlays(&["gfx_a", "gfx_b", "gfx_c"])).is_some());
        assert!(ready_made_graphics_note(&overlays(&["gfx_a", "gfx_b", "hook", "payoff"])).is_none());

        // A grade gets a "compare it with the original" nudge; "none" is the clean default.
        let mut graded = clean.clone();
        graded.color_grade = Some("cinematic".into());
        assert!(review_edit_plan(&graded, &[], Some(30_000)).iter().any(|m| m.contains("Colour grade `cinematic`")));
        graded.color_grade = Some("none".into());
        assert!(review_edit_plan(&graded, &[], Some(30_000)).is_empty());
    }

    #[test]
    fn master_render_request_defaults_new_framing_fields() {
        let req: MasterRenderRequest =
            serde_json::from_str(r#"{"source_file":"clip.mp4"}"#).unwrap();
        assert!((req.frame_scale - 1.0).abs() < f64::EPSILON);
        assert!((req.frame_y - 0.5).abs() < f64::EPSILON);
        assert_eq!(req.frame_fit, "fill");
        assert!((req.focus_x - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn v1_base_applies_hflip_before_crop_and_supports_fit_modes() {
        let mut req: MasterRenderRequest = serde_json::from_str(
            r#"{"source_file":"clip.mp4","flip_horizontal":true,"focus_x":0.38,"frame_y":0.42,"frame_scale":0.7,"frame_fit":"fit-blur"}"#,
        )
        .unwrap();

        // fit-blur: hflip runs first, then split + blurred bg + scaled fg + overlay
        let parts = build_v1_base_filters("[0:v]", &req, &[], 1080, 1920, 30);
        assert_eq!(parts[0], "[0:v]hflip[vflip]");
        assert_eq!(parts[1], "[vflip]split=2[vbg_src][vfg_src]");
        assert!(parts[2].contains("boxblur=24:2,eq=brightness=-0.12"));
        assert!(parts[3].contains("scale=756:1344:force_original_aspect_ratio=decrease"));
        assert!(parts[4].contains("overlay=x='(W-w)*0.380':y='(H-h)*0.420'"));
        assert!(parts[4].ends_with("[vbase]"));

        // fit-dark: dark canvas with shortest=1
        req.frame_fit = "fit-dark".into();
        let parts = build_v1_base_filters("[vtrim]", &req, &[], 1080, 1920, 30);
        assert_eq!(parts[0], "[vtrim]hflip[vflip]");
        assert!(parts[1].contains("color=c=#0B0E14:s=1080x1920:r=30"));
        assert!(parts[3].contains(":shortest=1"));

        // fill with scale < 0.99 falls back cleanly to dark studio backdrop
        req.frame_fit = "fill".into();
        let parts = build_v1_base_filters("[0:v]", &req, &[], 1080, 1920, 30);
        assert!(parts[1].contains("color=c=#0B0E14:s=1080x1920:r=30"));
        assert!(parts[3].contains(":shortest=1"));

        // fill with scale >= 0.99 uses increase + crop with focus_x & frame_y AFTER hflip
        req.frame_scale = 1.25;
        let parts = build_v1_base_filters("[0:v]", &req, &[], 1080, 1920, 30);
        assert_eq!(parts[0], "[0:v]hflip[vflip]");
        assert!(parts[1].starts_with("[vflip]scale=1350:2400:force_original_aspect_ratio=increase"));
        assert!(parts[1].contains("crop=1080:1920:x='clip(iw*0.380-ow/2,0,iw-ow)':y='clip(ih*0.420-oh/2,0,ih-oh)'"));

        // zooms apply AFTER base framing ([vframed] -> [vbase])
        let zoom = crate::zoom::ZoomKeyframe {
            start_ms: 1000,
            end_ms: 3000,
            cx: 0.5,
            cy: 0.4,
            scale: 1.5,
            easing: "ease-in-out".into(),
            label: None,
        };
        let parts = build_v1_base_filters("[0:v]", &req, &[zoom], 1080, 1920, 30);
        assert!(parts[1].ends_with("[vframed]"));
        assert!(parts[2].starts_with("[vframed]"));
        assert!(parts[2].ends_with(",format=yuv420p[vbase]"));
    }

    #[test]
    fn broll_placement_deserializes_with_and_without_transitions() {
        let plain: BrollPlacement = serde_json::from_str(
            r#"{"file":"scenes/s1.mp4","start_ms":0,"end_ms":4000,"layout":"fullscreen"}"#,
        )
        .unwrap();
        assert!(plain.transition_in.is_none());
        assert!(plain.transition_out.is_none());
        assert_eq!(plain.transition_ms, 350);

        let trans: BrollPlacement = serde_json::from_str(
            r#"{"file":"scenes/s2.mp4","start_ms":4000,"end_ms":9000,"layout":"fullscreen","transition_in":"slide-left","transition_out":"fade","transition_ms":400}"#,
        )
        .unwrap();
        assert_eq!(trans.transition_in.as_deref(), Some("slide-left"));
        assert_eq!(trans.transition_out.as_deref(), Some("fade"));
        assert_eq!(trans.transition_ms, 400);
    }
}

/// How busy the edit is meant to be. Chosen from the user's request or the style
/// (a calm documentary vs a meme edit), never assumed to be "tasteful".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Energy {
    Calm,
    Standard,
    High,
    /// Meme / chaos edits: maximal on purpose, so no density or matching warnings.
    Max,
}

impl Energy {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("calm") | Some("low") | Some("minimal") => Self::Calm,
            Some("high") | Some("hype") | Some("energetic") => Self::High,
            Some("max") | Some("chaos") | Some("meme") | Some("maximal") => Self::Max,
            _ => Self::Standard,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Standard => "standard",
            Self::High => "high",
            Self::Max => "max",
        }
    }
    fn multiplier(self) -> f64 {
        match self {
            Self::Calm => 0.6,
            Self::Standard => 1.0,
            Self::High => 2.0,
            Self::Max => f64::INFINITY,
        }
    }
}

/// Upper limits for a video of a given length and energy, shown to the director *before* it
/// plans (`list_project_state.edit_budget`) and used by the save-time review. Generous on
/// purpose: they mark "over-edited for this energy", not a target to fill. `None` = unlimited.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct EditBudget {
    pub energy: Energy,
    pub duration_s: f64,
    /// Face (talking-head) zooms; screen-recording zooms are not counted.
    pub max_face_zooms: Option<usize>,
    pub max_face_zoom_scale: f64,
    pub max_sfx: Option<usize>,
    /// whoosh / boom / riser / glitch type sounds.
    pub max_heavy_sfx: Option<usize>,
    pub max_overlays: Option<usize>,
}

pub fn edit_budget(duration_ms: u64, energy: Energy) -> EditBudget {
    let s = (duration_ms as f64 / 1000.0).max(5.0);
    let m = energy.multiplier();
    let lim = |base: f64, floor: usize| -> Option<usize> {
        if m.is_finite() {
            Some(((base * m).round() as usize).max(floor))
        } else {
            None
        }
    };
    EditBudget {
        energy,
        duration_s: (s * 10.0).round() / 10.0,
        max_face_zooms: lim(s / 12.0, 2),
        max_face_zoom_scale: crate::zoom::ZoomSubject::Face.max_scale_for(energy),
        max_sfx: lim(s / 7.5, 3),
        max_heavy_sfx: lim((s / 20.0).clamp(1.0, 4.0), 1),
        max_overlays: lim(s / 4.0, 3),
    }
}

/// SFX names that read as big physical moves. On a subtle flicker or a fade they feel wrong.
const HEAVY_SFX: &[&str] = &["whoosh", "swoosh", "boom", "impact", "riser", "glitch", "thud", "vine_boom", "slam"];
/// Effects / layouts that are big enough moves to earn a heavy SFX.
const BIG_MOVES: &[&str] = &["whip-zoom", "shake", "punch-cut", "wipe-reveal"];

/// Ready-made graphics (`graphic` op) are for plain working parts. When they carry a video, it starts
/// to look like every other one: say so while it is still cheap to change.
pub fn ready_made_graphics_note(plan: &MasterRenderRequest) -> Option<String> {
    let ready = plan.motion_overlays.iter().filter(|o| {
        Path::new(&o.clip_path).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("gfx_"))
    }).count();
    (ready > 2 && ready * 2 > plan.motion_overlays.len()).then(|| format!(
        "{ready} of {} graphics are ready-made. Fine for chats, notifications, name tags and terminals; design the hook, the key number and the payoff yourself (`write_overlay_scene`) so this video has its own look.",
        plan.motion_overlays.len()
    ))
}

/// Cheap edit-plan review run when the plan is saved: flags over-editing before any render
/// (SFX spam, SFX with nothing moving on screen, heavy whooshes on subtle effects, too many
/// zooms or overlays). Returns plain-language warnings; never changes the plan.
pub fn review_edit_plan(
    plan: &MasterRenderRequest,
    zooms: &[crate::zoom::ZoomKeyframe],
    video_ms: Option<u64>,
) -> Vec<String> {
    let mut w = Vec::new();
    let fmt = |ms: u64| format!("{:.1}s", ms as f64 / 1000.0);
    let span = video_ms
        .or_else(|| {
            let mut m = 0u64;
            for b in &plan.broll_clips { m = m.max(b.end_ms); }
            for o in &plan.motion_overlays { m = m.max(o.end_ms); }
            for s in &plan.sfx_cues { m = m.max(s.at_ms); }
            for z in zooms { m = m.max(z.end_ms); }
            (m > 0).then_some(m)
        })
        .unwrap_or(0)
        .max(1);
    let energy = Energy::parse(plan.energy.as_deref());
    if energy == Energy::Max {
        // Meme / chaos edit: maximal on purpose. Nothing to flag.
        return w;
    }
    if let Some(note) = ready_made_graphics_note(plan) {
        w.push(note);
    }
    let budget = edit_budget(span, energy);
    let over = |n: usize, lim: Option<usize>| lim.map(|l| n > l).unwrap_or(false);
    let lim_s = |lim: Option<usize>| lim.map(|l| l.to_string()).unwrap_or_else(|| "none".into());

    // Visual events a sound could be synced to: (time, is_big_move, description)
    let mut events: Vec<(u64, bool, String)> = Vec::new();
    for b in &plan.broll_clips {
        let big = b.layout == "fullscreen" || BIG_MOVES.contains(&b.layout.as_str());
        events.push((b.start_ms, big, format!("B-roll ({})", b.layout)));
        events.push((b.end_ms, false, "B-roll end".into()));
    }
    for o in &plan.motion_overlays {
        events.push((o.start_ms, false, "overlay entrance".into()));
    }
    for e in &plan.effects {
        events.push((e.at_ms, BIG_MOVES.contains(&e.kind.as_str()), format!("{} effect", e.kind)));
    }
    for z in zooms {
        events.push((z.start_ms, z.scale >= 1.3, "zoom".into()));
    }

    let n_sfx = plan.sfx_cues.len();
    if over(n_sfx, budget.max_sfx) {
        w.push(format!(
            "{n_sfx} SFX in {:.0}s is over the {} budget of {}. Keep sounds for real visible moments, or raise `energy` if a busy edit is the goal.",
            budget.duration_s, energy.as_str(), lim_s(budget.max_sfx)
        ));
    }
    let mut unmotivated = Vec::new();
    let mut mismatched = Vec::new();
    let mut heavy = 0usize;
    for s in &plan.sfx_cues {
        let kind = s.kind.to_ascii_lowercase();
        let is_heavy = HEAVY_SFX.iter().any(|h| kind.contains(h));
        if is_heavy {
            heavy += 1;
        }
        let near: Vec<&(u64, bool, String)> = events.iter().filter(|e| e.0.abs_diff(s.at_ms) <= 250).collect();
        // A sound during an overlay may be synced to animation inside it (a tick, a pop-in),
        // which this review can't see, so it is never called "unmotivated".
        let inside_overlay = plan
            .motion_overlays
            .iter()
            .any(|o| s.at_ms >= o.start_ms && s.at_ms <= o.end_ms);
        if near.is_empty() {
            if !inside_overlay {
                unmotivated.push(format!("{} at {}", s.kind, fmt(s.at_ms)));
            }
            continue;
        }
        // Several events at once (bw-punch + shake): any big move earns a heavy sound.
        let any_big = near.iter().any(|e| e.1);
        // High-energy edits may hit subtle visuals hard on purpose.
        if is_heavy && !any_big && energy != Energy::High {
            let what = &near.iter().min_by_key(|e| e.0.abs_diff(s.at_ms)).unwrap().2;
            mismatched.push(format!("{} at {} (on a {what})", s.kind, fmt(s.at_ms)));
        }
    }
    if !unmotivated.is_empty() {
        w.push(format!(
            "SFX with nothing moving on screen within 0.25s: {}. Sync each sound to a visible event or remove it.",
            unmotivated.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    if !mismatched.is_empty() {
        w.push(format!(
            "Heavy sounds on subtle visuals: {}. Use a soft tick/pop, or nothing, for flickers, fades and card entrances.",
            mismatched.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    if over(heavy, budget.max_heavy_sfx) {
        w.push(format!(
            "{heavy} whoosh/boom-type sounds ({} budget {}); save them for the real transitions.",
            energy.as_str(), lim_s(budget.max_heavy_sfx)
        ));
    }

    let is_face = crate::zoom::ZoomSubject::resolve(None, &plan.source_file) == crate::zoom::ZoomSubject::Face;
    let face_zooms = zooms.iter().filter(|z| z.scale > 1.02).count();
    if is_face && over(face_zooms, budget.max_face_zooms) {
        w.push(format!(
            "{face_zooms} face zooms in {:.0}s ({} budget {}). Keep them for the key lines, or raise `energy`.",
            budget.duration_s, energy.as_str(), lim_s(budget.max_face_zooms)
        ));
    }
    let n_ov = plan.motion_overlays.len();
    if over(n_ov, budget.max_overlays) {
        w.push(format!(
            "{n_ov} overlays in {:.0}s ({} budget {}). Illustrate the point being made, not each word, or raise `energy`.",
            budget.duration_s, energy.as_str(), lim_s(budget.max_overlays)
        ));
    }
    if let Some(g) = plan.color_grade.as_deref().map(str::trim).filter(|g| {
        matches!(g.to_lowercase().as_str(), "cinematic" | "moody" | "vibrant" | "warm")
    }) {
        w.push(format!(
            "Colour grade `{g}` is on. Unless the user asked for it, compare it with the original using `preview_frames` with and without `edit_plan: {{\"color_grade\":\"none\"}}` at the same times; if skin or neutral walls shift, or blacks lose detail, set it to `none`."
        ));
    }
    w
}
