//! Watches a finished render for captions that cover a face, sit under the app's buttons, are hard to
//! read, hit graphics or don't match the voice. The looking and listening is in `check_captions.py`;
//! this hands it the output-time words, caption file and placements the render used.

use serde_json::{Value, json};
use std::path::Path;

use crate::compositor::{MasterRenderRequest, burned_captions, media_duration_ms, resolve_caption_fonts_dir};
use crate::config::{BrandConfig, HarnessConfig};
use crate::transcript::Transcript;
use crate::workspace::{run_python_json_script, strip_win_prefix};
use crate::{VhError, VhResult};

/// Check the captions in `video`, a render of `plan`. `None` when it has no burned-in captions.
pub async fn check_captions(
    project_dir: &Path,
    harness_root: &Path,
    cfg: &HarnessConfig,
    brand: &BrandConfig,
    transcript: Option<&Transcript>,
    plan: &MasterRenderRequest,
    video: &Path,
) -> VhResult<Option<Value>> {
    if !plan.burn_subtitles {
        return Ok(None);
    }
    let source = project_dir.join("raw").join(&plan.source_file);
    let source_ms = media_duration_ms(&source).await.unwrap_or(0);
    let Some(words) = crate::ripple::output_timeline(transcript, plan, source_ms).1.filter(|t| !t.words.is_empty()) else {
        return Ok(None);
    };
    let Some(zone) = brand.safe_zones.get(&plan.aspect_ratio).or_else(|| brand.safe_zones.get("16:9")) else {
        return Err(VhError::Config("No safe zones in the brand settings".into()));
    };

    // libass scales the caption file to the frame, so one size does for drafts and finals.
    let (w, h) = match plan.aspect_ratio.as_str() {
        "16:9" => (1920, 1080),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        _ => (1080, 1920),
    };
    let cache = project_dir.join(".vh-cache");
    std::fs::create_dir_all(&cache)?;
    let stem = video.file_stem().and_then(|s| s.to_str()).unwrap_or("video").to_string();
    let ass = cache.join(format!("check_{stem}.ass"));
    std::fs::write(&ass, burned_captions(&words, cfg, brand, plan, w, h))?;

    let overlays: Vec<Value> = plan
        .motion_overlays
        .iter()
        // `_matte.mov` is the speaker laid back over a type card: a person, not a graphic.
        .filter(|o| !o.clip_path.ends_with("_matte.mov"))
        .filter(|o| project_dir.join(&o.clip_path).is_file() && o.end_ms > o.start_ms)
        .map(|o| json!({ "path": strip_win_prefix(&project_dir.join(&o.clip_path)), "start_ms": o.start_ms, "end_ms": o.end_ms }))
        .collect();
    let broll: Vec<Value> = plan
        .broll_clips
        .iter()
        .map(|b| json!({ "start_ms": b.start_ms.saturating_sub(b.j_cut_ms), "end_ms": b.end_ms + b.l_cut_ms, "layout": b.layout }))
        .collect();
    let spoken: Vec<Value> = words
        .words
        .iter()
        .filter(|w| !w.cut)
        .map(|w| json!({ "text": w.text, "start_ms": w.start_ms, "end_ms": w.end_ms }))
        .collect();
    let context = json!({
        "video": strip_win_prefix(video),
        "ass": strip_win_prefix(&ass),
        "fonts_dir": resolve_caption_fonts_dir(project_dir).map(|d| strip_win_prefix(&d)),
        "sheet": strip_win_prefix(&project_dir.join("qa").join(format!("captions_{stem}.png"))),
        "aspect_ratio": plan.aspect_ratio,
        "safe_zone": zone,
        "words": spoken,
        "suppress": plan.caption_suppress_ranges,
        "overlays": overlays,
        "broll": broll,
    });
    let context_path = cache.join(format!("check_{stem}.json"));
    std::fs::write(&context_path, context.to_string())?;
    let args = ["--context".to_string(), strip_win_prefix(&context_path)];
    let out = run_python_json_script(harness_root, "check_captions.py", &args, Some(project_dir)).await;
    let _ = std::fs::remove_file(&ass);
    let _ = std::fs::remove_file(&context_path);
    out.map(Some)
}
