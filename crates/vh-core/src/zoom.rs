use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoomKeyframe {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Normalized focal center X (0.0 = left, 0.5 = center, 1.0 = right)
    pub cx: f64,
    /// Normalized focal center Y (0.0 = top, 0.5 = center, 1.0 = bottom)
    pub cy: f64,
    /// Zoom multiplier (e.g. 1.65 = 165%)
    pub scale: f64,
    #[serde(default = "default_easing")]
    pub easing: String,
    /// Optional human/AI label describing the camera move (e.g. "Follow booking button", "Punch in on face")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

fn default_easing() -> String {
    "ease-in-out".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ZoomPlan {
    pub source_file: String,
    #[serde(default)]
    pub keyframes: Vec<ZoomKeyframe>,
}

impl ZoomPlan {
    pub fn load(path: &Path) -> VhResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

/// Build an FFmpeg expression for smooth Loom/Screen-Studio camera zoom & multi-point pan/follow.
/// - Isolated keyframes ease smoothly in and out (cosine S-curve).
/// - Adjacent keyframes (gap <= 250ms, e.g. `0s-3s (0.25, 0.30, 1.8x)` -> `3s-6s (0.75, 0.65, 1.8x)`)
///   automatically crossfade across the boundary so `pulse_i + pulse_{i+1} == 1.0`, holding zoom smoothly
///   while panning from `(cx_0, cy_0)` to `(cx_1, cy_1)` without dipping back to 1.0x!
/// - Overlapping keyframes blend via normalized weights so zoom scale interpolates cleanly without spiking.
pub fn build_smooth_zoom_filter(
    keyframes: &[ZoomKeyframe],
    out_w: u32,
    out_h: u32,
    focus_x: f64,
    fps: u32,
) -> String {
    build_smooth_zoom_filter_with_mode(keyframes, out_w, out_h, focus_x, false, ZoomClock::Frames { fps, first_s: 0.0 })
}

/// Where a zoom reads the time from. FFmpeg's `crop` fixes its size once at the start, so it can't
/// zoom. `perspective` moves by fractions of a pixel but only counts frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomClock {
    /// Every frame arrives, `fps` a second, the first one at `first_s`. Smoothest: use it for video.
    Frames { fps: u32, first_s: f64 },
    /// Frames may be missing (preview stills): go by timestamp, accurate to a pixel.
    Timestamps,
}

/// Zoom by the expression `z` (1 = whole frame) around `cx`, `cy` (0..1); all may use `t`.
pub fn camera_filter(z: &str, cx: &str, cy: &str, out_w: u32, out_h: u32, fast: bool, clock: ZoomClock) -> String {
    match clock {
        ZoomClock::Frames { fps, first_s } => {
            // `on` is the frame's number; it is 1 for the first frame.
            let time = format!("((on-1)/{fps}+{first_s:.4})");
            let at = |e: &str| replace_time(e, &time);
            let (z, cx, cy) = (at(z), at(cx), at(cy));
            let (l, t) = (format!("(W-W/{z})*({cx})"), format!("(H-H/{z})*({cy})"));
            let mode = if fast { "linear" } else { "cubic" };
            format!(
                "fps={fps},perspective=x0='{l}':y0='{t}':x1='{l}+W/{z}':y1='{t}':x2='{l}':y2='{t}+H/{z}':\
                 x3='{l}+W/{z}':y3='{t}+H/{z}':interpolation={mode}:eval=frame"
            )
        }
        ZoomClock::Timestamps => format!(
            "scale=w='{out_w}*{z}':h='{out_h}*{z}':eval=frame:flags=bicubic,\
             crop={out_w}:{out_h}:x='clip((iw-ow)*({cx}),0,iw-ow)':y='clip((ih-oh)*({cy}),0,ih-oh)'"
        ),
    }
}

/// Swap the variable `t` (not the letter inside a name such as `lt`) for another expression.
fn replace_time(expr: &str, time: &str) -> String {
    let b = expr.as_bytes();
    let word = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    let mut out = String::with_capacity(expr.len() * 2);
    for (i, c) in expr.char_indices() {
        if c == 't' && (i == 0 || !word(i - 1)) && !word(i + 1) {
            out.push_str(time);
        } else {
            out.push(c);
        }
    }
    out
}

/// Same as [`build_smooth_zoom_filter`]; `fast` (drafts, intermediates) samples more cheaply.
pub fn build_smooth_zoom_filter_with_mode(
    keyframes: &[ZoomKeyframe],
    out_w: u32,
    out_h: u32,
    focus_x: f64,
    fast: bool,
    clock: ZoomClock,
) -> String {
    let fx = focus_x.clamp(0.0, 1.0);
    let scale_flags = if fast { "bilinear" } else { "bicubic" };
    let mut sorted: Vec<ZoomKeyframe> = keyframes
        .iter()
        .filter(|kf| kf.end_ms > kf.start_ms)
        .cloned()
        .collect();
    if sorted.is_empty() {
        return format!(
            "scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags={scale_flags},\
             crop={out_w}:{out_h}:x='clip(iw*{fx:.3}-ow/2,0,iw-ow)':y='(ih-oh)/2'"
        );
    }
    sorted.sort_by_key(|kf| (kf.start_ms, kf.end_ms));

    // Compute per-keyframe effective start/end and ramp-in/ramp-out windows.
    // Adjacent keyframes (gap <= 250ms) crossfade symmetrically across their boundary for continuous camera pan!
    let n = sorted.len();
    let mut s_eff: Vec<f64> = Vec::with_capacity(n);
    let mut e_eff: Vec<f64> = Vec::with_capacity(n);
    let mut ramp_in: Vec<f64> = Vec::with_capacity(n);
    let mut ramp_out: Vec<f64> = Vec::with_capacity(n);

    for kf in &sorted {
        let s = kf.start_ms as f64 / 1000.0;
        let e = kf.end_ms as f64 / 1000.0;
        let default_ramp = 0.45_f64.min((e - s) / 3.0).max(0.08);
        s_eff.push(s);
        e_eff.push(e);
        ramp_in.push(default_ramp);
        ramp_out.push(default_ramp);
    }

    for i in 0..n.saturating_sub(1) {
        let cur_end_ms = sorted[i].end_ms;
        let next_start_ms = sorted[i + 1].start_ms;
        // Adjacent or touching within 250ms (and not already deeply overlapping)
        if next_start_ms <= cur_end_ms + 250 && next_start_ms + 50 >= cur_end_ms {
            let s0 = sorted[i].start_ms as f64 / 1000.0;
            let e0 = cur_end_ms as f64 / 1000.0;
            let s1 = next_start_ms as f64 / 1000.0;
            let e1 = sorted[i + 1].end_ms as f64 / 1000.0;
            let mid = (e0 + s1) * 0.5;
            let dur0 = (e0 - s0).max(0.2);
            let dur1 = (e1 - s1).max(0.2);
            let half_blend = 0.35_f64
                .min(dur0 * 0.3)
                .min(dur1 * 0.3)
                .min(mid)
                .max(0.08);
            let full_blend = 2.0 * half_blend;

            e_eff[i] = mid + half_blend;
            ramp_out[i] = full_blend;
            s_eff[i + 1] = (mid - half_blend).max(0.0);
            ramp_in[i + 1] = full_blend;
        }
    }

    // Build normalized smooth pulse for each keyframe:
    // z(t) = 1 + sum((scale_i - 1) * pulse_i) / max(sum(pulse_i), 1)
    // cx(t) = sum(cx_i * pulse_i) / sum(pulse_i)
    // cy(t) = sum(cy_i * pulse_i) / sum(pulse_i)
    let mut z_terms = Vec::with_capacity(n);
    let mut cx_num = Vec::with_capacity(n);
    let mut cy_num = Vec::with_capacity(n);
    let mut weight_sum = Vec::with_capacity(n);

    for (i, kf) in sorted.iter().enumerate() {
        let s = s_eff[i];
        let e = e_eff[i];
        let ri = ramp_in[i].max(0.05);
        let ro = ramp_out[i].max(0.05);
        let sr = (s + ri).min(e);
        let er = (e - ro).max(sr);
        let delta = (kf.scale - 1.0).clamp(0.05, 2.5);
        let cx = kf.cx.clamp(0.0, 1.0);
        let cy = kf.cy.clamp(0.0, 1.0);

        let linear = kf.easing.eq_ignore_ascii_case("linear");
        let in_expr = if linear {
            format!("(t-{s:.3})/{ri:.3}")
        } else {
            format!("0.5-0.5*cos(PI*(t-{s:.3})/{ri:.3})")
        };
        let out_expr = if linear {
            format!("1-(t-{er:.3})/{ro:.3}")
        } else {
            format!("0.5+0.5*cos(PI*(t-{er:.3})/{ro:.3})")
        };

        // Smooth ramp in [s, sr], hold [sr, er], smooth ramp out [er, e]
        let pulse = format!(
            "(if(lt(t,{s:.3}),0,if(lt(t,{sr:.3}),{in_expr},if(lt(t,{er:.3}),1,if(lt(t,{e:.3}),{out_expr},0)))))"
        );

        z_terms.push(format!("({delta:.3}*{pulse})"));
        cx_num.push(format!("({cx:.3}*{pulse})"));
        cy_num.push(format!("({cy:.3}*{pulse})"));
        weight_sum.push(pulse);
    }

    let w_sum = format!("({})", weight_sum.join("+"));
    let z_expr = format!("(1+({})/max({w_sum},1))", z_terms.join("+"));
    let cx_expr = format!("if(gt({w_sum},0.001),({})/{w_sum},0.5)", cx_num.join("+"));
    let cy_expr = format!("if(gt({w_sum},0.001),({})/{w_sum},0.5)", cy_num.join("+"));

    // The picture is usually framed already; this only matters for a source of another shape.
    format!(
        "scale={out_w}:{out_h}:force_original_aspect_ratio=increase:flags={scale_flags},\
         crop={out_w}:{out_h}:x='clip(iw*{fx:.3}-ow/2,0,iw-ow)':y='(ih-oh)/2',{}",
        camera_filter(&z_expr, &cx_expr, &cy_expr, out_w, out_h, fast, clock)
    )
}

/// Render a smooth zoomed MP4 from `projects/<name>/raw/<source_file>` into `renders/zoomed_<stem>.mp4`.
pub async fn render_smooth_zoom_video(
    project_dir: &Path,
    plan: &ZoomPlan,
) -> VhResult<PathBuf> {
    let input = project_dir.join("raw").join(&plan.source_file);
    if !input.exists() {
        return Err(VhError::NotFound(format!(
            "Source recording not found: {}",
            input.display()
        )));
    }

    let renders_dir = project_dir.join("renders");
    fs::create_dir_all(&renders_dir)?;

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("clip");
    let out_path = renders_dir.join(format!("zoomed_{stem}.mp4"));

    // Detect input dimensions via ffprobe so we preserve 9:16 or 16:9 automatically
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=s=x:p=0",
            input.to_string_lossy().as_ref(),
        ])
        .output()
        .await;

    let (w, h) = match probe {
        Ok(o) if o.status.success() => {
            let txt = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let mut parts = txt.split('x');
            let pw = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(1080);
            let ph = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(1920);
            // Keep dimensions even for yuv420p
            (pw - (pw % 2), ph - (ph % 2))
        }
        _ => (1080, 1920),
    };

    let vf = build_smooth_zoom_filter(&plan.keyframes, w, h, 0.5, 30);

    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-i",
            input.to_string_lossy().as_ref(),
            "-vf",
            &vf,
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            out_path.to_string_lossy().as_ref(),
        ])
        .output()
        .await?;

    if !out.status.success() {
        return Err(VhError::Worker {
            provider: "ffmpeg-zoom".into(),
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }

    Ok(out_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_zoom_filter_contains_eased_crop() {
        let f = build_smooth_zoom_filter(
            &[ZoomKeyframe {
                start_ms: 1000,
                end_ms: 4000,
                cx: 0.5,
                cy: 0.35,
                scale: 1.7,
                easing: "ease-in-out".into(),
                label: Some("Punch in on face".into()),
            }],
            1080,
            1920,
            0.5,
            30,
        );
        assert!(f.contains("crop="));
        assert!(f.contains("cos(PI*"));
        assert!(f.contains("max("));
        assert!(f.contains("scale=1080:1920"));
        // `crop` can't change size over time, so the zoom itself must be a perspective.
        assert!(f.contains("perspective=") && f.contains("eval=frame"));
        assert!(!f.contains("lt(t,"), "perspective has no `t`: {f}");
    }

    #[test]
    fn only_the_time_variable_is_replaced() {
        assert_eq!(replace_time("if(lt(t,1.5),clip(t-2,0,ot),t)", "X"), "if(lt(X,1.5),clip(X-2,0,ot),X)");
    }

    #[test]
    fn adjacent_keyframes_crossfade_for_smooth_camera_pan() {
        let f = build_smooth_zoom_filter(
            &[
                ZoomKeyframe {
                    start_ms: 0,
                    end_ms: 3000,
                    cx: 0.25,
                    cy: 0.30,
                    scale: 1.8,
                    easing: "ease-in-out".into(),
                    label: Some("Follow sidebar".into()),
                },
                ZoomKeyframe {
                    start_ms: 3000,
                    end_ms: 6000,
                    cx: 0.75,
                    cy: 0.65,
                    scale: 1.8,
                    easing: "ease-in-out".into(),
                    label: Some("Follow booking button".into()),
                },
            ],
            1920,
            1080,
            0.5,
            30,
        );
        // Keyframe 0 extends past 3.0s to 3.350 and Keyframe 1 starts early at 2.650 so they blend seamlessly
        assert!(f.contains("3.350"), "expected extended end 3.350 in {f}");
        assert!(f.contains("2.650"), "expected early start 2.650 in {f}");
        assert!(f.contains("0.250"));
        assert!(f.contains("0.750"));
    }

    #[test]
    fn zoom_keyframe_label_is_optional_in_serde() {
        let without_label: ZoomKeyframe = serde_json::from_str(
            r#"{"start_ms":0,"end_ms":2000,"cx":0.5,"cy":0.5,"scale":1.5}"#,
        )
        .unwrap();
        assert!(without_label.label.is_none());
        assert_eq!(without_label.easing, "ease-in-out");

        let with_label: ZoomKeyframe = serde_json::from_str(
            r#"{"start_ms":0,"end_ms":2000,"cx":0.5,"cy":0.5,"scale":1.5,"label":"Follow CTA"}"#,
        )
        .unwrap();
        assert_eq!(with_label.label.as_deref(), Some("Follow CTA"));
    }
}

/// What a zoom plan is framing. Faces need far gentler zooms than screen recordings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomSubject {
    /// Talking head / person on camera: emphasis punch-ins only.
    Face,
    /// Screen recording / website capture: zooming into UI detail is the point.
    Screen,
}

impl ZoomSubject {
    /// Parse `"face"` / `"screen"`; otherwise guess from the file name.
    pub fn resolve(explicit: Option<&str>, source_file: &str) -> Self {
        match explicit.map(|s| s.trim().to_ascii_lowercase()) {
            Some(s) if s == "screen" || s == "ui" || s == "screen-recording" => return Self::Screen,
            Some(s) if s == "face" || s == "talking-head" || s == "person" => return Self::Face,
            _ => {}
        }
        let f = source_file.to_ascii_lowercase();
        let screenish = ["capture", "screen", "record", "demo", "desktop", "site", "browser", "_9x16", "_16x9", "ui_"];
        if screenish.iter().any(|k| f.contains(k)) {
            Self::Screen
        } else {
            Self::Face
        }
    }

    pub fn max_scale(self) -> f64 {
        self.max_scale_for(crate::compositor::Energy::Standard)
    }

    /// Scale limit for this subject at a given edit energy (meme edits punch in hard on purpose).
    pub fn max_scale_for(self, energy: crate::compositor::Energy) -> f64 {
        use crate::compositor::Energy;
        match (self, energy) {
            (Self::Face, Energy::Calm) => 1.15,
            (Self::Face, Energy::Standard) => 1.25,
            (Self::Face, Energy::High) => 1.5,
            (Self::Face, Energy::Max) => 3.0,
            (Self::Screen, Energy::Max) => 3.5,
            (Self::Screen, _) => 2.2,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Face => "face",
            Self::Screen => "screen",
        }
    }
}

/// Minimum quiet time between two face zooms.
pub const FACE_ZOOM_MIN_GAP_MS: u64 = 4_000;

/// Apply guardrails to a zoom plan before it is saved: clamp scales to what suits the subject
/// (unless `max_scale_override` is given) and return plain-language warnings about spacing and
/// density so the director can fix them. Never drops keyframes; the director decides.
pub fn review_zoom_plan(
    plan: &mut ZoomPlan,
    subject: ZoomSubject,
    energy: crate::compositor::Energy,
    max_scale_override: Option<f64>,
    video_ms: Option<u64>,
) -> Vec<String> {
    use crate::compositor::Energy;
    let mut warnings = Vec::new();
    let cap = max_scale_override.unwrap_or(subject.max_scale_for(energy)).clamp(1.0, 3.5);
    let mut clamped = 0usize;
    for kf in &mut plan.keyframes {
        if kf.scale > cap {
            kf.scale = cap;
            clamped += 1;
        }
        if kf.end_ms < kf.start_ms {
            std::mem::swap(&mut kf.start_ms, &mut kf.end_ms);
        }
    }
    if clamped > 0 {
        warnings.push(format!(
            "{clamped} zoom(s) were clamped to {cap:.2}x, the limit for a {} shot at {} energy. Pass max_scale (or raise edit_plan `energy`) to go further on purpose.",
            subject.as_str(),
            energy.as_str()
        ));
    }
    if subject == ZoomSubject::Face && energy != Energy::Max {
        let mut kfs: Vec<&ZoomKeyframe> = plan.keyframes.iter().filter(|k| k.scale > 1.02).collect();
        kfs.sort_by_key(|k| k.start_ms);
        let tight: Vec<String> = kfs
            .windows(2)
            .filter(|w| w[1].start_ms < w[0].end_ms + FACE_ZOOM_MIN_GAP_MS)
            .map(|w| format!("{:.1}s", w[1].start_ms as f64 / 1000.0))
            .collect();
        if !tight.is_empty() && energy != Energy::High {
            warnings.push(format!(
                "Zooms start less than {}s after the previous one at {}. Back-to-back face zooms read as over-edited; keep zooms for the key lines.",
                FACE_ZOOM_MIN_GAP_MS / 1000,
                tight.join(", ")
            ));
        }
        let span = video_ms
            .or_else(|| plan.keyframes.iter().map(|k| k.end_ms).max())
            .unwrap_or(0);
        if span > 0 {
            let budget = crate::compositor::edit_budget(span, energy).max_face_zooms.unwrap_or(usize::MAX);
            if kfs.len() > budget {
                warnings.push(format!(
                    "{} face zooms in {:.0}s is a lot (budget {} for this length). Consider cutting the weakest.",
                    kfs.len(),
                    span as f64 / 1000.0,
                    budget
                ));
            }
        }
        let long: Vec<String> = kfs
            .iter()
            .filter(|k| k.end_ms - k.start_ms > 6_000 && k.scale > 1.12)
            .map(|k| format!("{:.1}s", k.start_ms as f64 / 1000.0))
            .collect();
        if !long.is_empty() {
            warnings.push(format!(
                "Zooms held over 6s at {} feel cramped on a face; shorten them or ease the scale.",
                long.join(", ")
            ));
        }
    }
    warnings
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    fn kf(s: u64, e: u64, scale: f64) -> ZoomKeyframe {
        ZoomKeyframe { start_ms: s, end_ms: e, cx: 0.5, cy: 0.4, scale, easing: "ease-in-out".into(), label: None }
    }

    #[test]
    fn face_zooms_are_clamped_and_flagged() {
        let mut plan = ZoomPlan {
            source_file: "aroll.mp4".into(),
            keyframes: vec![kf(1000, 3000, 1.65), kf(4000, 6000, 1.2), kf(6500, 8000, 1.1)],
        };
        let subject = ZoomSubject::resolve(None, "aroll.mp4");
        assert_eq!(subject, ZoomSubject::Face);
        let w = review_zoom_plan(&mut plan, subject, crate::compositor::Energy::Standard, None, Some(10_000));
        assert!((plan.keyframes[0].scale - 1.25).abs() < 1e-9);
        assert!(w.iter().any(|m| m.contains("clamped")));
        assert!(w.iter().any(|m| m.contains("less than 4s")));
        assert!(w.iter().any(|m| m.contains("is a lot")));
    }

    #[test]
    fn screen_recordings_keep_deep_zooms() {
        let mut plan = ZoomPlan { source_file: "capture_site_9x16.mp4".into(), keyframes: vec![kf(0, 2000, 1.8)] };
        let subject = ZoomSubject::resolve(None, &plan.source_file.clone());
        assert_eq!(subject, ZoomSubject::Screen);
        let w = review_zoom_plan(&mut plan, subject, crate::compositor::Energy::Standard, None, None);
        assert!((plan.keyframes[0].scale - 1.8).abs() < 1e-9);
        assert!(w.is_empty());
    }

    #[test]
    fn meme_energy_lifts_the_face_limits() {
        let mut plan = ZoomPlan {
            source_file: "aroll.mp4".into(),
            keyframes: vec![kf(1000, 1600, 2.4), kf(1800, 2400, 2.0), kf(2600, 3000, 2.8)],
        };
        let w = review_zoom_plan(&mut plan, ZoomSubject::Face, crate::compositor::Energy::Max, None, Some(5_000));
        assert!((plan.keyframes[2].scale - 2.8).abs() < 1e-9);
        assert!(w.is_empty());
    }
}
