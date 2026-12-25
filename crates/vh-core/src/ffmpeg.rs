use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

use crate::config::HarnessConfig;
use crate::timeline::Timeline;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum H264Encoder {
    Nvenc,
    Amf,
    Qsv,
    VideoToolbox,
    Libx264,
}

impl H264Encoder {
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Amf => "h264_amf",
            Self::Qsv => "h264_qsv",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::Libx264 => "libx264",
        }
    }

    pub fn is_hardware(self) -> bool {
        !matches!(self, Self::Libx264)
    }
}

fn smoke_test_encoder(enc: &str) -> bool {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:d=0.04",
        "-frames:v",
        "1",
        "-c:v",
        enc,
        "-pix_fmt",
        "yuv420p",
        "-f",
        "null",
        "-",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

/// Probe once per process for a working hardware H.264 encoder (NVENC / AMF / QSV / VideoToolbox),
/// falling back cleanly to software `libx264`. Override with `ZEIKO_VIDEO_ENCODER=libx264`.
pub fn detect_h264_encoder() -> H264Encoder {
    static CACHED: OnceLock<H264Encoder> = OnceLock::new();
    *CACHED.get_or_init(|| {
        if let Ok(forced) = std::env::var("ZEIKO_VIDEO_ENCODER").or_else(|_| std::env::var("CUTROOM_VIDEO_ENCODER")) {
            match forced.trim().to_ascii_lowercase().as_str() {
                "libx264" | "cpu" | "sw" => return H264Encoder::Libx264,
                "nvenc" | "h264_nvenc" => return H264Encoder::Nvenc,
                "amf" | "h264_amf" => return H264Encoder::Amf,
                "qsv" | "h264_qsv" => return H264Encoder::Qsv,
                "videotoolbox" | "h264_videotoolbox" => return H264Encoder::VideoToolbox,
                _ => {}
            }
        }

        let mut list_cmd = std::process::Command::new("ffmpeg");
        list_cmd.args(["-hide_banner", "-encoders"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            list_cmd.creation_flags(0x0800_0000);
        }
        let Ok(out) = list_cmd.output() else {
            return H264Encoder::Libx264;
        };
        let list_txt = String::from_utf8_lossy(&out.stdout);

        let candidates: &[H264Encoder] = if cfg!(target_os = "macos") {
            &[H264Encoder::VideoToolbox]
        } else {
            &[H264Encoder::Nvenc, H264Encoder::Amf, H264Encoder::Qsv]
        };

        for &cand in candidates {
            if list_txt.contains(cand.ffmpeg_name()) && smoke_test_encoder(cand.ffmpeg_name()) {
                return cand;
            }
        }
        H264Encoder::Libx264
    })
}

/// Encoder-specific FFmpeg video codec flags (quality-matched across hardware & software encoders).
pub fn h264_encode_args(encoder: H264Encoder, draft: bool) -> Vec<String> {
    let args: &[&str] = match (encoder, draft) {
        (H264Encoder::Nvenc, true) => &["-c:v", "h264_nvenc", "-preset", "p1", "-cq", "28", "-pix_fmt", "yuv420p"],
        (H264Encoder::Nvenc, false) => &["-c:v", "h264_nvenc", "-preset", "p4", "-cq", "19", "-pix_fmt", "yuv420p"],
        (H264Encoder::Amf, true) => &["-c:v", "h264_amf", "-quality", "speed", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28", "-pix_fmt", "yuv420p"],
        (H264Encoder::Amf, false) => &["-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "19", "-qp_p", "19", "-pix_fmt", "yuv420p"],
        (H264Encoder::Qsv, true) => &["-c:v", "h264_qsv", "-preset", "veryfast", "-global_quality", "28", "-pix_fmt", "yuv420p"],
        (H264Encoder::Qsv, false) => &["-c:v", "h264_qsv", "-preset", "medium", "-global_quality", "19", "-pix_fmt", "yuv420p"],
        (H264Encoder::VideoToolbox, true) => &["-c:v", "h264_videotoolbox", "-q:v", "55", "-pix_fmt", "yuv420p"],
        (H264Encoder::VideoToolbox, false) => &["-c:v", "h264_videotoolbox", "-q:v", "72", "-pix_fmt", "yuv420p"],
        (H264Encoder::Libx264, true) => &["-c:v", "libx264", "-preset", "ultrafast", "-crf", "26", "-pix_fmt", "yuv420p"],
        (H264Encoder::Libx264, false) => &["-c:v", "libx264", "-preset", "fast", "-crf", "18", "-pix_fmt", "yuv420p"],
    };
    args.iter().map(|s| (*s).to_string()).collect()
}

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
            "-ar".into(),
            "48000".into(),
            output_mp4.to_string_lossy().into_owned(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h264_encode_args_cover_all_encoders_and_draft_modes() {
        for enc in [
            H264Encoder::Nvenc,
            H264Encoder::Amf,
            H264Encoder::Qsv,
            H264Encoder::VideoToolbox,
            H264Encoder::Libx264,
        ] {
            let full = h264_encode_args(enc, false);
            let draft = h264_encode_args(enc, true);
            assert!(full.contains(&enc.ffmpeg_name().to_string()));
            assert!(draft.contains(&enc.ffmpeg_name().to_string()));
            assert!(full.contains(&"yuv420p".to_string()));
        }
    }
}
