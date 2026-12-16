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

    /// Export a minimal OpenTimelineIO (.otio) JSON graph so editors can open this edit in DaVinci Resolve / Premiere.
    pub fn to_otio_json(&self) -> serde_json::Value {
        let fps = self.fps as f64;
        let otio_tracks: Vec<serde_json::Value> = self
            .tracks
            .iter()
            .map(|track| {
                let kind = match track.kind {
                    TrackKind::AudioVoice | TrackKind::AudioSfx | TrackKind::AudioMusic => "Audio",
                    _ => "Video",
                };
                let children: Vec<serde_json::Value> = track
                    .clips
                    .iter()
                    .map(|clip| {
                        serde_json::json!({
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
                                    "value": (clip.source_in_ms as f64 / 1000.0) * fps,
                                    "rate": fps
                                },
                                "duration": {
                                    "OTIO_SCHEMA": "RationalTime.1",
                                    "value": (clip.duration_ms as f64 / 1000.0) * fps,
                                    "rate": fps
                                }
                            }
                        })
                    })
                    .collect();

                serde_json::json!({
                    "OTIO_SCHEMA": "Track.1",
                    "name": track.id,
                    "kind": kind,
                    "children": children
                })
            })
            .collect();

        serde_json::json!({
            "OTIO_SCHEMA": "Timeline.1",
            "name": self.project_name,
            "tracks": {
                "OTIO_SCHEMA": "Stack.1",
                "name": "tracks",
                "children": otio_tracks
            }
        })
    }
}
