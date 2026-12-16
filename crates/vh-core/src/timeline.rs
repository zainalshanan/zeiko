use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::transcript::Transcript;
use crate::VhResult;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SceneKind {
    KineticTypography,
    Diagram,
    MathFormula,
    CodeWalkthrough,
    UiCard,
    ChartData,
    TalkingHeadOverlay,
    Illustration,
    BrollVideo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordAnchor {
    pub start_word_id: String,
    pub end_word_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryboardScene {
    pub id: String,
    pub title: String,
    pub kind: SceneKind,
    /// Optional explicit animator chosen by AI or user ("html-gsap", "hyperframes", "remotion", "manim").
    /// If None or "auto", the router picks the best adapter for `kind`.
    #[serde(default)]
    pub animator: Option<String>,
    #[serde(default)]
    pub animator_reason: Option<String>,
    #[serde(default)]
    pub word_anchor: Option<WordAnchor>,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub prompt: String,
    #[serde(default)]
    pub visual_assets: Vec<String>,
    #[serde(default)]
    pub sfx_cue: Option<String>,
    #[serde(default)]
    pub rendered_clip: Option<String>,
    #[serde(default)]
    pub qa_frames: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Storyboard {
    pub project_name: String,
    pub summary: String,
    pub scenes: Vec<StoryboardScene>,
}

impl Storyboard {
    pub fn load(path: &Path) -> VhResult<Self> {
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Re-sync every word-anchored scene whenever the transcript changes (e.g. cutting a sentence).
    pub fn sync_anchors_from_transcript(&mut self, transcript: &Transcript) -> usize {
        let mut updated = 0;
        for scene in &mut self.scenes {
            if let Some(anchor) = &scene.word_anchor {
                if let Some((start_ms, end_ms)) =
                    transcript.word_time_range(&anchor.start_word_id, &anchor.end_word_id)
                {
                    scene.start_ms = start_ms;
                    scene.duration_ms = end_ms.saturating_sub(start_ms).max(500);
                    updated += 1;
                }
            }
        }
        updated
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TrackKind {
    VideoBase,
    MotionOverlay,
    Subtitles,
    AudioVoice,
    AudioSfx,
    AudioMusic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineClip {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    #[serde(default)]
    pub source_in_ms: u64,
    #[serde(default)]
    pub word_anchor: Option<WordAnchor>,
    #[serde(default)]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineTrack {
    pub id: String,
    pub kind: TrackKind,
    pub clips: Vec<TimelineClip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timeline {
    pub version: u32,
    pub project_name: String,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub tracks: Vec<TimelineTrack>,
}

impl Timeline {
    pub fn empty(project_name: impl Into<String>, fps: u32) -> Self {
        Self {
            version: 1,
            project_name: project_name.into(),
            fps,
            width: 1920,
            height: 1080,
            tracks: vec![
                TimelineTrack {
                    id: "v1-base".to_string(),
                    kind: TrackKind::VideoBase,
                    clips: vec![],
                },
                TimelineTrack {
                    id: "v2-motion".to_string(),
                    kind: TrackKind::MotionOverlay,
                    clips: vec![],
                },
                TimelineTrack {
                    id: "v3-subtitles".to_string(),
                    kind: TrackKind::Subtitles,
                    clips: vec![],
                },
                TimelineTrack {
                    id: "a1-voice".to_string(),
                    kind: TrackKind::AudioVoice,
                    clips: vec![],
                },
                TimelineTrack {
                    id: "a2-sfx".to_string(),
                    kind: TrackKind::AudioSfx,
                    clips: vec![],
                },
                TimelineTrack {
                    id: "a3-music".to_string(),
                    kind: TrackKind::AudioMusic,
                    clips: vec![],
                },
            ],
        }
    }

    pub fn load(path: &Path) -> VhResult<Self> {
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn total_duration_ms(&self) -> u64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.start_ms + c.duration_ms)
            .max()
            .unwrap_or(0)
    }

    /// Build a complete multi-track Timeline directly from `edit_plan.json` so DaVinci Resolve /
    /// Premiere Pro `.otio` exports include every scene, B-roll clip, alpha overlay, voice, music, and SFX!
    pub fn from_edit_plan(
        project_dir: &Path,
        harness_root: &Path,
        project_name: impl Into<String>,
        fps: u32,
        plan: &crate::compositor::MasterRenderRequest,
        fallback_dur_ms: u64,
    ) -> Self {
        let mut tl = Self::empty(project_name, fps.max(1));
        let (w, h) = match plan.aspect_ratio.as_str() {
            "16:9" => (1920, 1080),
            "1:1" => (1080, 1080),
            _ => (1080, 1920),
        };
        tl.width = w;
        tl.height = h;

        let resolve_url = |raw: &str, subdirs: &[&str]| -> String {
            let p = Path::new(raw);
            let found = if p.is_absolute() && p.exists() {
                Some(p.to_path_buf())
            } else {
                let mut hit = None;
                for base in [project_dir, harness_root] {
                    let c = base.join(raw);
                    if c.exists() {
                        hit = Some(c);
                        break;
                    }
                    for sd in subdirs {
                        let c2 = base.join(sd).join(raw);
                        if c2.exists() {
                            hit = Some(c2);
                            break;
                        }
                    }
                    if hit.is_some() {
                        break;
                    }
                }
                hit
            };
            let abs = found
                .and_then(|f| fs::canonicalize(&f).ok().or(Some(f)))
                .unwrap_or_else(|| project_dir.join(raw));
            let s = abs.to_string_lossy();
            let clean = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/");
            if clean.starts_with("file://") {
                clean
            } else if clean.starts_with('/') {
                format!("file://{clean}")
            } else {
                format!("file:///{clean}")
            }
        };

        let max_broll_end = plan.broll_clips.iter().map(|b| b.end_ms).max().unwrap_or(0);
        let max_ov_end = plan.motion_overlays.iter().map(|o| o.end_ms).max().unwrap_or(0);
        let max_sfx_end = plan.sfx_cues.iter().map(|s| s.at_ms + 1500).max().unwrap_or(0);
        let total_ms = fallback_dur_ms
            .max(max_broll_end)
            .max(max_ov_end)
            .max(max_sfx_end)
            .max(1000);

        let src_lower = plan.source_file.to_ascii_lowercase();
        let src_is_audio = src_lower.ends_with(".wav")
            || src_lower.ends_with(".mp3")
            || src_lower.ends_with(".m4a")
            || src_lower.ends_with(".ogg")
            || src_lower.ends_with(".flac");

        // V1: the camera/screen source when it is a video. B-roll then sits on its own track above it
        // (talking head + cutaways). Faceless projects (audio-only source) put the scene clips on V1.
        let source_on_v1 = !plan.source_file.is_empty() && !src_is_audio;
        if source_on_v1 {
            if let Some(v1) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::VideoBase) {
                v1.clips.push(TimelineClip {
                    id: "v1-source".into(),
                    name: Path::new(&plan.source_file)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&plan.source_file)
                        .to_string(),
                    source_path: resolve_url(&plan.source_file, &["raw", "renders"]),
                    start_ms: 0,
                    duration_ms: total_ms,
                    source_in_ms: 0,
                    word_anchor: None,
                    metadata: BTreeMap::new(),
                });
            }
        }
        let broll_clips: Vec<TimelineClip> = plan
            .broll_clips
            .iter()
            .enumerate()
            .filter(|(_, b)| b.end_ms > b.start_ms)
            .map(|(idx, b)| TimelineClip {
                id: format!("broll-{}", idx + 1),
                name: Path::new(&b.file)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&b.file)
                    .to_string(),
                source_path: resolve_url(&b.file, &["raw", "scenes", "assets/stock", "assets"]),
                start_ms: b.start_ms,
                duration_ms: b.end_ms - b.start_ms,
                source_in_ms: 0,
                word_anchor: None,
                metadata: BTreeMap::new(),
            })
            .collect();
        if source_on_v1 {
            if !broll_clips.is_empty() {
                tl.tracks.insert(
                    1,
                    TimelineTrack {
                        id: "v1b-broll".to_string(),
                        kind: TrackKind::VideoBase,
                        clips: broll_clips,
                    },
                );
            }
        } else if let Some(v1) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::VideoBase) {
            v1.clips.extend(broll_clips);
        }

        // V2: Alpha motion overlays
        if let Some(v2) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::MotionOverlay) {
            for (idx, o) in plan.motion_overlays.iter().enumerate() {
                let dur = o.end_ms.saturating_sub(o.start_ms);
                if dur == 0 {
                    continue;
                }
                v2.clips.push(TimelineClip {
                    id: format!("v2-ov-{}", idx + 1),
                    name: Path::new(&o.clip_path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&o.clip_path)
                        .to_string(),
                    source_path: resolve_url(&o.clip_path, &["scenes", "raw", "assets"]),
                    start_ms: o.start_ms,
                    duration_ms: dur,
                    source_in_ms: 0,
                    word_anchor: None,
                    metadata: BTreeMap::new(),
                });
            }
        }

        // A1: Voice / source dialogue audio
        if !plan.source_file.is_empty() {
            if let Some(a1) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::AudioVoice) {
                a1.clips.push(TimelineClip {
                    id: "a1-voice".into(),
                    name: Path::new(&plan.source_file)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&plan.source_file)
                        .to_string(),
                    source_path: resolve_url(&plan.source_file, &["raw", "audio"]),
                    start_ms: 0,
                    duration_ms: total_ms,
                    source_in_ms: 0,
                    word_anchor: None,
                    metadata: BTreeMap::new(),
                });
            }
        }

        // A2: SFX cues
        if let Some(a2) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::AudioSfx) {
            for (idx, cue) in plan.sfx_cues.iter().enumerate() {
                let sfx_file = if cue.kind.ends_with(".wav") || cue.kind.ends_with(".mp3") {
                    cue.kind.clone()
                } else {
                    let wav = format!("{}.wav", cue.kind);
                    if project_dir.join("assets").join("sfx").join(&wav).exists()
                        || harness_root.join("assets").join("sfx").join(&wav).exists()
                    {
                        wav
                    } else {
                        format!("{}.mp3", cue.kind)
                    }
                };
                a2.clips.push(TimelineClip {
                    id: format!("a2-sfx-{}", idx + 1),
                    name: cue.kind.clone(),
                    source_path: resolve_url(&sfx_file, &["assets/sfx", "audio", "raw"]),
                    start_ms: cue.at_ms,
                    duration_ms: 1000,
                    source_in_ms: 0,
                    word_anchor: None,
                    metadata: BTreeMap::new(),
                });
            }
        }

        // A3: Background music bed
        if let Some(mf) = plan.music_file.as_deref().filter(|s| !s.trim().is_empty()) {
            if let Some(a3) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::AudioMusic) {
                a3.clips.push(TimelineClip {
                    id: "a3-music".into(),
                    name: Path::new(mf)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(mf)
                        .to_string(),
                    source_path: resolve_url(mf, &["assets/music", "audio", "raw"]),
                    start_ms: 0,
                    duration_ms: total_ms,
                    source_in_ms: 0,
                    word_anchor: None,
                    metadata: BTreeMap::new(),
                });
            }
        }

        tl
    }

    /// Export a valid OpenTimelineIO (.otio) JSON graph with proper `Gap.1` timing offsets so
    /// DaVinci Resolve / Premiere Pro place every video, overlay, voice, SFX, and music layer accurately.
    pub fn to_otio_json(&self) -> serde_json::Value {
        let fps = self.fps.max(1) as f64;
        // OTIO tracks are strictly sequential, so clips that overlap in time (stacked SFX, crossing
        // overlays) are spread over extra lanes instead of being pushed later and drifting out of sync.
        let mut lanes: Vec<(String, TrackKind, Vec<TimelineClip>)> = Vec::new();
        for track in self.tracks.iter().filter(|t| !t.clips.is_empty()) {
            let mut sorted = track.clips.clone();
            sorted.sort_by_key(|c| c.start_ms);
            let mut track_lanes: Vec<Vec<TimelineClip>> = Vec::new();
            for clip in sorted {
                let slot = track_lanes.iter().position(|lane| {
                    lane.last()
                        .map(|c| c.start_ms.saturating_add(c.duration_ms) <= clip.start_ms)
                        .unwrap_or(true)
                });
                match slot {
                    Some(i) => track_lanes[i].push(clip),
                    None => track_lanes.push(vec![clip]),
                }
            }
            for (i, lane) in track_lanes.into_iter().enumerate() {
                let id = if i == 0 { track.id.clone() } else { format!("{}-{}", track.id, i + 1) };
                lanes.push((id, track.kind.clone(), lane));
            }
        }
        let otio_tracks: Vec<serde_json::Value> = lanes
            .iter()
            .map(|(track_id, track_kind, sorted_clips)| {
                let kind = match track_kind {
                    TrackKind::AudioVoice | TrackKind::AudioSfx | TrackKind::AudioMusic => "Audio",
                    _ => "Video",
                };
                let mut children: Vec<serde_json::Value> = Vec::new();
                let mut cursor_ms: u64 = 0;

                for clip in sorted_clips {
                    if clip.start_ms > cursor_ms {
                        let gap_ms = clip.start_ms - cursor_ms;
                        children.push(serde_json::json!({
                            "OTIO_SCHEMA": "Gap.1",
                            "name": "",
                            "source_range": {
                                "OTIO_SCHEMA": "TimeRange.1",
                                "start_time": { "OTIO_SCHEMA": "RationalTime.1", "value": 0.0, "rate": fps },
                                "duration": {
                                    "OTIO_SCHEMA": "RationalTime.1",
                                    "value": ((gap_ms as f64 / 1000.0) * fps).round(),
                                    "rate": fps
                                }
                            }
                        }));
                    }
                    let dur_frames = ((clip.duration_ms.max(40) as f64 / 1000.0) * fps).round().max(1.0);
                    children.push(serde_json::json!({
                        "OTIO_SCHEMA": "Clip.2",
                        "name": clip.name,
                        "media_reference": {
                            "OTIO_SCHEMA": "ExternalReference.1",
                            "target_url": clip.source_path
                        },
                        "source_range": {
                            "OTIO_SCHEMA": "TimeRange.1",
                            "start_time": {
                                "OTIO_SCHEMA": "RationalTime.1",
                                "value": ((clip.source_in_ms as f64 / 1000.0) * fps).round(),
                                "rate": fps
                            },
                            "duration": {
                                "OTIO_SCHEMA": "RationalTime.1",
                                "value": dur_frames,
                                "rate": fps
                            }
                        }
                    }));
                    cursor_ms = clip.start_ms.saturating_add(clip.duration_ms);
                }

                serde_json::json!({
                    "OTIO_SCHEMA": "Track.1",
                    "name": track_id,
                    "kind": kind,
                    "children": children
                })
            })
            .collect();

        serde_json::json!({
            "OTIO_SCHEMA": "Timeline.1",
            "name": self.project_name,
            "global_start_time": { "OTIO_SCHEMA": "RationalTime.1", "value": 0.0, "rate": fps },
            "tracks": {
                "OTIO_SCHEMA": "Stack.1",
                "name": "tracks",
                "children": otio_tracks
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otio_export_from_edit_plan_emits_gaps_and_tracks() {
        let tmp = std::env::temp_dir().join(format!("cutroom_otio_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(tmp.join("raw")).unwrap();
        fs::create_dir_all(tmp.join("scenes")).unwrap();
        fs::write(tmp.join("raw/vo.wav"), b"fake").unwrap();
        fs::write(tmp.join("scenes/s1.mp4"), b"fake").unwrap();

        let plan: crate::compositor::MasterRenderRequest = serde_json::from_str(
            r#"{
                "source_file": "raw/vo.wav",
                "aspect_ratio": "16:9",
                "broll_clips": [{"file": "scenes/s1.mp4", "start_ms": 2000, "end_ms": 7000}],
                "sfx_cues": [{"kind": "pop", "at_ms": 2000}]
            }"#,
        )
        .unwrap();

        let tl = Timeline::from_edit_plan(&tmp, &tmp, "demo", 30, &plan, 10000);
        let otio = tl.to_otio_json();
        let tracks = otio["tracks"]["children"].as_array().unwrap();
        assert!(tracks.len() >= 3); // V1 + A1 + A2
        let v1 = tracks.iter().find(|t| t["name"] == "v1-base").unwrap();
        let v1_children = v1["children"].as_array().unwrap();
        assert_eq!(v1_children[0]["OTIO_SCHEMA"], "Gap.1");
        assert_eq!(v1_children[1]["OTIO_SCHEMA"], "Clip.2");
        assert!(v1_children[1]["media_reference"]["target_url"]
            .as_str()
            .unwrap()
            .starts_with("file:///"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn otio_talking_head_keeps_source_and_splits_overlaps() {
        let tmp = std::env::temp_dir().join(format!("cutroom_otio_th_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(tmp.join("raw")).unwrap();
        fs::write(tmp.join("raw/cam.mp4"), b"fake").unwrap();
        fs::write(tmp.join("raw/b.mp4"), b"fake").unwrap();
        let plan: crate::compositor::MasterRenderRequest = serde_json::from_str(
            r#"{
                "source_file": "raw/cam.mp4",
                "broll_clips": [{"file": "raw/b.mp4", "start_ms": 1000, "end_ms": 3000}],
                "sfx_cues": [{"kind": "pop", "at_ms": 1000}, {"kind": "whoosh", "at_ms": 1200}]
            }"#,
        )
        .unwrap();
        let tl = Timeline::from_edit_plan(&tmp, &tmp, "demo", 30, &plan, 10000);
        let otio = tl.to_otio_json();
        let tracks = otio["tracks"]["children"].as_array().unwrap();
        let names: Vec<&str> = tracks.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names[0], "v1-base");
        assert_eq!(names[1], "v1b-broll");
        assert!(tracks[0]["children"][0]["name"] == "cam.mp4");
        // two overlapping SFX -> two audio lanes
        assert!(names.contains(&"a2-sfx") && names.contains(&"a2-sfx-2"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
