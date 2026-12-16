use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::config::HarnessConfig;
use crate::timeline::Timeline;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfmpegCommandPlan {
    pub description: String,
    pub program: String,
    pub args: Vec<String>,
}

/// Build command to extract 16kHz mono PCM WAV for Parakeet / WhisperX ASR.
pub fn plan_extract_audio_wav(input_media: &Path, output_wav: &Path) -> FfmpegCommandPlan {
    FfmpegCommandPlan {
        description: "Extract 16kHz mono PCM WAV for ASR transcription".to_string(),
        program: "ffmpeg".to_string(),
        args: vec![
            "-y".into(),
            "-i".into(),
            input_media.to_string_lossy().into_owned(),
            "-vn".into(),
            "-ac".into(),
            "1".into(),
            "-ar".into(),
            "16000".into(),
            "-c:a".into(),
            "pcm_s16le".into(),
            output_wav.to_string_lossy().into_owned(),
        ],
    }
}

/// Build command to extract a 3-frame QA contact sheet (25%, 50%, 85%) from a rendered scene clip.
pub fn plan_qa_contact_sheet(scene_clip: &Path, duration_ms: u64, out_png: &Path) -> FfmpegCommandPlan {
    let dur_s = (duration_ms as f64 / 1000.0).max(0.5);
    let t1 = dur_s * 0.25;
    let t2 = dur_s * 0.50;
    let t3 = dur_s * 0.85;
    let filter = format!(
        "select='isnan(prev_selected_t)+gte(t,{t1:.2})*lt(prev_selected_t,{t1:.2})+gte(t,{t2:.2})*lt(prev_selected_t,{t2:.2})+gte(t,{t3:.2})*lt(prev_selected_t,{t3:.2})',scale=640:-1,tile=3x1"
    );

    FfmpegCommandPlan {
        description: "Extract 3-frame visual QA contact sheet (25%, 50%, 85%)".to_string(),
        program: "ffmpeg".to_string(),
        args: vec![
            "-y".into(),
            "-i".into(),
            scene_clip.to_string_lossy().into_owned(),
            "-vf".into(),
            filter,
            "-frames:v".into(),
            "1".into(),
            out_png.to_string_lossy().into_owned(),
        ],
    }
}

/// Build the final mastering command: burn ASS captions, normalize audio to target LUFS, apply aspect crop/pad.
pub fn plan_master_render(
    base_video: &Path,
    subtitles_ass: Option<&Path>,
    output_mp4: &Path,
    aspect_ratio: &str,
    proxy: bool,
    cfg: &HarnessConfig,
    _timeline: &Timeline,
) -> FfmpegCommandPlan {
    let (w, h) = match (aspect_ratio, proxy) {
        ("9:16", true) => (405, 720),
        ("9:16", false) => (1080, 1920),
        ("1:1", true) => (720, 720),
        ("1:1", false) => (1080, 1080),
        (_, true) => (1280, 720),
        (_, false) => (1920, 1080),
    };

    let mut vf_parts = vec![format!(
        "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"
    )];

    if let Some(ass) = subtitles_ass {
        // Escape Windows backslashes and colons for FFmpeg ass filter
        let escaped = ass
            .to_string_lossy()
            .replace('\\', "/")
            .replace(':', "\\:");
        vf_parts.push(format!("ass='{escaped}'"));
    }

    let af = format!(
        "highpass=f=75,loudnorm=I={}:TP={}:LRA=11",
        cfg.providers.audio.target_lufs, cfg.providers.audio.true_peak_db
    );

    let preset = if proxy { "ultrafast" } else { "medium" };
    let crf = if proxy { "28" } else { "18" };

    FfmpegCommandPlan {
        description: format!(
            "Render {} {} ({}x{}) with loudness mastering ({} LUFS)",
            if proxy { "proxy" } else { "master" },
            aspect_ratio,
            w,
            h,
            cfg.providers.audio.target_lufs
        ),
        program: "ffmpeg".to_string(),
        args: vec![
            "-y".into(),
            "-i".into(),
            base_video.to_string_lossy().into_owned(),
            "-vf".into(),
            vf_parts.join(","),
            "-af".into(),
            af,
            "-r".into(),
            cfg.project.fps.to_string(),
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            preset.into(),
            "-crf".into(),
            crf.into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "192k".into(),
            output_mp4.to_string_lossy().into_owned(),
        ],
    }
}
