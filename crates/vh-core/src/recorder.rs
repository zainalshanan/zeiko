use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeDeviceList {
    pub cameras: Vec<String>,
    pub microphones: Vec<String>,
    pub screens: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecorderPrefs {
    /// Capture mode: `"screen-cam"` | `"screen"` | `"webcam"` | `"voice"` (audio-only WAV mic capture)
    pub mode: String,
    pub camera: String,
    pub microphone: String,
    pub screen: String,
    pub bubble_corner: String, // "bottom-right" | "bottom-left" | "top-right"
    pub bubble_size: u32,
    pub fps: u32,
    #[serde(default = "default_mic_vol")]
    pub mic_volume: f64,
    #[serde(default)]
    pub mic_muted: bool,
}

fn default_mic_vol() -> f64 {
    1.0
}

impl Default for RecorderPrefs {
    fn default() -> Self {
        Self {
            mode: "screen-cam".into(),
            camera: String::new(),
            microphone: String::new(),
            screen: "desktop".into(),
            bubble_corner: "bottom-right".into(),
            bubble_size: 280,
            fps: 30,
            mic_volume: 1.0,
            mic_muted: false,
        }
    }
}

impl RecorderPrefs {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

/// Enumerate real native Windows DirectShow cameras & microphones via FFmpeg (zero browser popups!).
pub async fn list_native_devices() -> NativeDeviceList {
    let mut cameras = Vec::new();
    let mut microphones = Vec::new();

    if cfg!(windows) {
        if let Ok(out) = Command::new("ffmpeg")
            .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
            .output()
            .await
        {
            let text = String::from_utf8_lossy(&out.stderr);
            for line in text.lines() {
                if line.contains("Alternative name") {
                    continue;
                }
                if let Some(start) = line.find('"') {
                    if let Some(end) = line[start + 1..].find('"') {
                        let name = line[start + 1..start + 1 + end].to_string();
                        if line.contains("(video)") && !cameras.contains(&name) {
                            cameras.push(name);
                        } else if line.contains("(audio)") && !microphones.contains(&name) {
                            microphones.push(name);
                        }
                    }
                }
            }
        }
    }

    NativeDeviceList {
        cameras,
        microphones,
        screens: vec!["desktop".to_string()],
    }
}

pub struct ActiveRecording {
    pub child: Child,
    pub project: String,
    pub filename: String,
    pub output_path: PathBuf,
    pub mode: String,
    pub started_at: Instant,
    stderr_task: Option<JoinHandle<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecorderStatus {
    pub recording: bool,
    pub project: Option<String>,
    pub filename: Option<String>,
    pub mode: Option<String>,
    pub elapsed_sec: u64,
}

/// Build the output filename, path, and FFmpeg CLI args for any capture mode:
/// - `"voice"`: audio-only DirectShow microphone capture -> `raw/rec_voice_<ts>.wav` (48kHz mono PCM16)
/// - `"screen"`, `"webcam"`, `"screen-cam"`: native H.264 `.mp4` capture
fn build_recording_command_spec(
    raw_dir: &Path,
    prefs: &RecorderPrefs,
    ts: &str,
) -> VhResult<(String, PathBuf, Vec<String>)> {
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "warning".into(),
    ];

    let mic_trimmed = prefs.microphone.trim();
    let has_mic = !prefs.mic_muted && !mic_trimmed.is_empty();
    let has_cam = !prefs.camera.trim().is_empty();
    let clamped_vol = prefs.mic_volume.clamp(0.0, 2.0);
    let vol_filter = format!("volume={clamped_vol:.2}");

    if prefs.mode == "voice" {
        if mic_trimmed.is_empty() {
            return Err(VhError::Config(
                "No microphone selected. Pick a microphone in Recording Settings.".into(),
            ));
        }
        let filename = format!("rec_voice_{ts}.wav");
        let output_path = raw_dir.join(&filename);

        args.extend([
            "-f".into(),
            "dshow".into(),
            "-i".into(),
            format!("audio={mic_trimmed}"),
        ]);
        if prefs.mic_muted {
            args.extend(["-af".into(), "volume=0.00".into()]);
        } else if (clamped_vol - 1.0).abs() > 0.005 {
            args.extend(["-af".into(), vol_filter]);
        }
        args.extend([
            "-ar".into(),
            "48000".into(),
            "-ac".into(),
            "1".into(),
            "-c:a".into(),
            "pcm_s16le".into(),
            output_path.to_string_lossy().into_owned(),
        ]);

        return Ok((filename, output_path, args));
    }

    let filename = format!("rec_{}_{ts}.mp4", prefs.mode.replace('-', "_"));
    let output_path = raw_dir.join(&filename);
    let fps_num = prefs.fps.clamp(15, 60);
    let fps = fps_num.to_string();
    let gop = (fps_num * 2).to_string(); // 2-second keyframe interval for instant browser scrubbing

    match prefs.mode.as_str() {
        "screen" => {
            args.extend([
                "-f".into(),
                "gdigrab".into(),
                "-framerate".into(),
                fps,
                "-i".into(),
                "desktop".into(),
            ]);
            if has_mic {
                args.extend([
                    "-f".into(),
                    "dshow".into(),
                    "-i".into(),
                    format!("audio={mic_trimmed}"),
                ]);
            }
            args.extend([
                "-vf".into(),
                "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-crf".into(),
                "20".into(),
                "-g".into(),
                gop,
                "-pix_fmt".into(),
                "yuv420p".into(),
            ]);
            if has_mic {
                args.extend([
                    "-af".into(),
                    vol_filter,
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    "192k".into(),
                ]);
            }
        }
        "webcam" => {
            if !has_cam {
                return Err(VhError::Config(
                    "No camera selected. Pick a camera in Recording Settings.".into(),
                ));
            }
            let input_spec = if has_mic {
                format!("video={}:audio={mic_trimmed}", prefs.camera)
            } else {
                format!("video={}", prefs.camera)
            };
            args.extend([
                "-f".into(),
                "dshow".into(),
                "-rtbufsize".into(),
                "100M".into(),
                "-i".into(),
                input_spec,
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-crf".into(),
                "18".into(),
                "-g".into(),
                gop,
                "-pix_fmt".into(),
                "yuv420p".into(),
            ]);
            if has_mic {
                args.extend([
                    "-af".into(),
                    vol_filter,
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    "192k".into(),
                ]);
            }
        }
        _ => {
            // "screen-cam" OBS-style Picture-in-Picture
            args.extend([
                "-f".into(),
                "gdigrab".into(),
                "-framerate".into(),
                fps,
                "-i".into(),
                "desktop".into(),
            ]);
            if has_cam {
                let cam_spec = if has_mic {
                    format!("video={}:audio={mic_trimmed}", prefs.camera)
                } else {
                    format!("video={}", prefs.camera)
                };
                args.extend([
                    "-f".into(),
                    "dshow".into(),
                    "-rtbufsize".into(),
                    "100M".into(),
                    "-i".into(),
                    cam_spec,
                ]);

                let sz = prefs.bubble_size.clamp(160, 480);
                let pos = match prefs.bubble_corner.as_str() {
                    "bottom-left" => "x=36:y=H-h-36",
                    "top-right" => "x=W-w-36:y=36",
                    _ => "x=W-w-36:y=H-h-36",
                };
                let fc = format!(
                    "[0:v]scale=trunc(iw/2)*2:trunc(ih/2)*2[bg];\
                     [1:v]scale={sz}:-1[cam];\
                     [bg][cam]overlay={pos}:shortest=1[vout]"
                );
                args.extend(["-filter_complex".into(), fc, "-map".into(), "[vout]".into()]);
                if has_mic {
                    args.extend([
                        "-map".into(),
                        "1:a".into(),
                        "-af".into(),
                        vol_filter,
                        "-c:a".into(),
                        "aac".into(),
                        "-b:a".into(),
                        "192k".into(),
                    ]);
                }
            } else if has_mic {
                args.extend([
                    "-f".into(),
                    "dshow".into(),
                    "-i".into(),
                    format!("audio={mic_trimmed}"),
                    "-vf".into(),
                    "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
                    "-af".into(),
                    vol_filter,
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    "192k".into(),
                ]);
            } else {
                args.extend([
                    "-vf".into(),
                    "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
                ]);
            }
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-crf".into(),
                "20".into(),
                "-g".into(),
                gop,
                "-pix_fmt".into(),
                "yuv420p".into(),
            ]);
        }
    }

    args.extend([
        "-movflags".into(),
        "+faststart".into(),
        output_path.to_string_lossy().into_owned(),
    ]);

    Ok((filename, output_path, args))
}

/// Spawn a native Windows FFmpeg capture process (OBS-style: gdigrab + dshow -> crisp H.264 .mp4,
/// or `"voice"` mode -> 48kHz mono PCM `.wav`).
pub fn start_native_recording(
    project_name: &str,
    project_dir: &Path,
    prefs: &RecorderPrefs,
) -> VhResult<ActiveRecording> {
    let raw_dir = project_dir.join("raw");
    fs::create_dir_all(&raw_dir)?;

    let ts = chrono_like_stamp();
    let (filename, output_path, args) = build_recording_command_spec(&raw_dir, prefs, &ts)?;

    let mut cmd = Command::new("ffmpeg");
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    crate::workspace::configure_subprocess_env(&mut cmd);

    let mut child = cmd.spawn().map_err(|e| VhError::Worker {
        provider: "native-recorder".into(),
        message: format!("Failed to start FFmpeg native recorder: {e}"),
    })?;

    // Continuously drain stderr so the OS pipe buffer never fills and stalls FFmpeg on long recordings.
    let stderr_task = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut tail = Vec::new();
            let mut chunk = [0u8; 1024];
            while let Ok(n) = stderr.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                tail.extend_from_slice(&chunk[..n]);
                if tail.len() > 4096 {
                    let excess = tail.len() - 4096;
                    tail.drain(..excess);
                }
            }
            String::from_utf8_lossy(&tail).trim().to_string()
        })
    });

    Ok(ActiveRecording {
        child,
        project: project_name.to_string(),
        filename,
        output_path,
        mode: prefs.mode.clone(),
        started_at: Instant::now(),
        stderr_task,
    })
}

/// Gracefully stop FFmpeg by sending 'q\n' to stdin so the MP4 moov atom & +faststart trailer
/// finalize cleanly, falling back to kill() only after a generous grace period.
pub async fn stop_native_recording(mut active: ActiveRecording) -> VhResult<(String, PathBuf)> {
    if let Some(mut stdin) = active.child.stdin.take() {
        let _ = stdin.write_all(b"q\n").await;
        let _ = stdin.flush().await;
        // Drop stdin immediately after flushing so EOF is also delivered cleanly.
    }

    let exited = tokio::time::timeout(std::time::Duration::from_secs(15), active.child.wait()).await;
    if exited.is_err() {
        let _ = active.child.kill().await;
        let _ = active.child.wait().await;
    }

    let stderr_tail = if let Some(handle) = active.stderr_task.take() {
        tokio::time::timeout(std::time::Duration::from_secs(1), handle)
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default()
    } else {
        String::new()
    };

    let file_size = fs::metadata(&active.output_path).map(|m| m.len()).unwrap_or(0);
    if !active.output_path.exists() || file_size == 0 {
        let detail = if stderr_tail.is_empty() {
            "check camera/mic availability".to_string()
        } else {
            stderr_tail
        };
        return Err(VhError::Worker {
            provider: "native-recorder".into(),
            message: format!("Recording stopped but output file was not written ({detail})."),
        });
    }
    Ok((active.filename, active.output_path))
}

fn chrono_like_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_mode_builds_audio_only_wav_ffmpeg_args() {
        let raw_dir = PathBuf::from("/tmp/project/raw");
        let prefs = RecorderPrefs {
            mode: "voice".into(),
            camera: String::new(),
            microphone: "Microphone (Shure MV7)".into(),
            mic_volume: 1.0,
            mic_muted: false,
            ..Default::default()
        };

        let (filename, out_path, args) =
            build_recording_command_spec(&raw_dir, &prefs, "1700000000").unwrap();
        assert_eq!(filename, "rec_voice_1700000000.wav");
        assert_eq!(out_path, raw_dir.join("rec_voice_1700000000.wav"));
        assert!(args.windows(2).any(|w| w == ["-f", "dshow"]));
        assert!(args.windows(2).any(|w| w == ["-i", "audio=Microphone (Shure MV7)"]));
        assert!(args.windows(2).any(|w| w == ["-ar", "48000"]));
        assert!(args.windows(2).any(|w| w == ["-ac", "1"]));
        assert!(args.windows(2).any(|w| w == ["-c:a", "pcm_s16le"]));
        assert!(!args.iter().any(|a| a == "gdigrab"));
        assert!(!args.iter().any(|a| a == "libx264"));
        assert!(!args.iter().any(|a| a == "-movflags"));
        // Unity gain & unmuted -> no unnecessary -af filter
        assert!(!args.iter().any(|a| a == "-af"));

        // Non-unity mic volume applies -af volume=...
        let boosted = RecorderPrefs {
            mic_volume: 1.45,
            ..prefs.clone()
        };
        let (_, _, boosted_args) =
            build_recording_command_spec(&raw_dir, &boosted, "1700000001").unwrap();
        assert!(boosted_args.windows(2).any(|w| w == ["-af", "volume=1.45"]));

        // Muted applies -af volume=0.00
        let muted = RecorderPrefs {
            mic_muted: true,
            ..prefs.clone()
        };
        let (_, _, muted_args) =
            build_recording_command_spec(&raw_dir, &muted, "1700000002").unwrap();
        assert!(muted_args.windows(2).any(|w| w == ["-af", "volume=0.00"]));

        // Missing microphone returns a clear config error
        let no_mic = RecorderPrefs {
            microphone: "   ".into(),
            ..prefs
        };
        assert!(build_recording_command_spec(&raw_dir, &no_mic, "1700000003").is_err());
    }
}
