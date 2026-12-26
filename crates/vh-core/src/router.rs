use serde::{Deserialize, Serialize};

use crate::config::AnimatorProviderConfig;
use crate::doctor::EnvironmentReport;
use crate::timeline::SceneKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCapability {
    pub id: String,
    pub stage: String,
    pub runtime: String,
    pub license: String,
    pub local: bool,
    pub description: String,
    pub best_for: Vec<String>,
    pub status: String, // "ready" | "optional" | "future-extension"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorDecision {
    pub provider: String,
    pub reason: String,
    pub alternatives: Vec<String>,
}

/// Returns the full swappable provider catalog across every stage (like a model registry).
pub fn provider_catalog() -> Vec<ProviderCapability> {
    vec![
        // --- ASR / Subtitles (Existing Recordings) ---
        ProviderCapability {
            id: "parakeet-onnx".into(),
            stage: "asr".into(),
            runtime: "python".into(),
            license: "CC-BY-4.0 / Apache-2.0".into(),
            local: true,
            description: "NVIDIA Parakeet TDT 0.6B v3 via onnx-asr/sherpa-onnx with native word timestamps & Silero VAD.".into(),
            best_for: vec!["fast-local-subtitles".into(), "english-and-eu-languages".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "whisperx".into(),
            stage: "asr".into(),
            runtime: "python".into(),
            license: "BSD-4-Clause".into(),
            local: true,
            description: "faster-whisper + Wav2Vec2 forced alignment + optional speaker diarization (99+ languages).".into(),
            best_for: vec!["multilingual".into(), "multi-speaker".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "deepgram".into(),
            stage: "asr".into(),
            runtime: "node".into(),
            license: "Commercial API".into(),
            local: false,
            description: "Deepgram Nova-3 cloud word timestamps (zero local Python/GPU requirement).".into(),
            best_for: vec!["cloud-fallback".into(), "fast-api".into()],
            status: "optional".into(),
        },
        ProviderCapability {
            id: "srt-import".into(),
            stage: "asr".into(),
            runtime: "rust-builtin".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "Zero-dependency Rust SRT importer that synthesizes proportional word timestamps.".into(),
            best_for: vec!["existing-captions".into(), "offline-testing".into()],
            status: "ready".into(),
        },
        // --- Motion / Scene Animators (AI chooses per scene!) ---
        ProviderCapability {
            id: "html-gsap".into(),
            stage: "animator".into(),
            runtime: "node".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "Zero-framework Claude-Motion-style standalone HTML/CSS/SVG + GSAP deterministic frame capture via Playwright.".into(),
            best_for: vec!["kinetic-typography".into(), "talking-head-overlay".into(), "illustration".into(), "diagram".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "hyperframes".into(),
            stage: "animator".into(),
            runtime: "node".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "HeyGen HyperFrames HTML/GSAP engine with built-in preview studio and atomic motion blueprints.".into(),
            best_for: vec!["kinetic-typography".into(), "ui-card".into(), "chart-data".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "remotion".into(),
            stage: "animator".into(),
            runtime: "node".into(),
            license: "Remotion License (free <=3 employees)".into(),
            local: true,
            description: "React/TypeScript programmatic video engine ideal for reusable data-driven UI templates and Tailwind components.".into(),
            best_for: vec!["ui-card".into(), "code-walkthrough".into(), "chart-data".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "manim".into(),
            stage: "animator".into(),
            runtime: "python".into(),
            license: "MIT".into(),
            local: true,
            description: "3Blue1Brown Python mathematical animation engine for equations, vectors, algorithms, and smooth morphs.".into(),
            best_for: vec!["math-formula".into(), "diagram".into()],
            status: "ready".into(),
        },
        // --- Visuals ---
        ProviderCapability {
            id: "code-svg".into(),
            stage: "visuals".into(),
            runtime: "node".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "Agent-authored crisp inline SVG graphics and diagrams (zero API cost, infinitely scalable).".into(),
            best_for: vec!["diagrams".into(), "icons".into(), "callouts".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "recraft-svg".into(),
            stage: "visuals".into(),
            runtime: "node".into(),
            license: "Commercial API".into(),
            local: false,
            description: "Recraft V4 native editable SVG vector illustration generator.".into(),
            best_for: vec!["vector-illustrations".into(), "brand-icons".into()],
            status: "optional".into(),
        },
        ProviderCapability {
            id: "nano-banana-3".into(),
            stage: "visuals".into(),
            runtime: "node".into(),
            license: "Google Gemini API".into(),
            local: false,
            description: "Gemini Nano Banana 3 with native alpha transparency and layer decomposition for parallax overlays.".into(),
            best_for: vec!["transparent-overlays".into(), "layered-parallax".into(), "thumbnails".into()],
            status: "optional".into(),
        },
        // --- Audio / SFX ---
        ProviderCapability {
            id: "local-sfx".into(),
            stage: "audio".into(),
            runtime: "rust-builtin".into(),
            license: "CC0 / Apache-2.0".into(),
            local: true,
            description: "Deterministic local SFX cues + FFmpeg -14 LUFS mastering, auto-ducking, and 30ms crossfades.".into(),
            best_for: vec!["ui-pops".into(), "transition-whooshes".into(), "voice-mastering".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "epidemic-mcp".into(),
            stage: "audio".into(),
            runtime: "mcp".into(),
            license: "Commercial Subscription".into(),
            local: false,
            description: "Epidemic Sound official MCP for licensed music & 250k SFX.".into(),
            best_for: vec!["commercial-music".into(), "foley".into()],
            status: "optional".into(),
        },
        ProviderCapability {
            id: "mmaudio-v2".into(),
            stage: "audio".into(),
            runtime: "python".into(),
            license: "MIT".into(),
            local: true,
            description: "Open-source video-to-audio foley synthesis synced directly to rendered frames.".into(),
            best_for: vec!["synced-foley".into(), "ambient-sfx".into()],
            status: "optional".into(),
        },
        // --- Renderer ---
        ProviderCapability {
            id: "ffmpeg-local".into(),
            stage: "renderer".into(),
            runtime: "rust-builtin".into(),
            license: "LGPL / GPL".into(),
            local: true,
            description: "Two-speed local FFmpeg compositor (720p proxy + NVENC/CPU master + 16:9 / 9:16 export).".into(),
            best_for: vec!["final-mp4".into(), "proxy-preview".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "otio-export".into(),
            stage: "renderer".into(),
            runtime: "rust-builtin".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "OpenTimelineIO (.otio) export so human editors can finish in DaVinci Resolve or Premiere.".into(),
            best_for: vec!["human-handoff".into(), "nle-editing".into()],
            status: "ready".into(),
        },
        ProviderCapability {
            id: "kokoro-local".into(),
            stage: "tts".into(),
            runtime: "python".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "Natural voiceover from a script on this computer (Kokoro 82M), with word timings for captions. Op: tts_kokoro.".into(),
            best_for: vec!["faceless-explainers".into(), "voiceover".into()],
            status: "ready".into(),
        },
        // --- Future Extensions (Wired Contracts) ---
        ProviderCapability {
            id: "playwright-telemetry".into(),
            stage: "capture".into(),
            runtime: "node".into(),
            license: "Apache-2.0".into(),
            local: true,
            description: "Future extension: automated browser screen capture with cursor_events.json auto-zoom.".into(),
            best_for: vec!["saas-demos".into()],
            status: "future-extension".into(),
        },
        ProviderCapability {
            id: "postiz".into(),
            stage: "publisher".into(),
            runtime: "node".into(),
            license: "AGPL-3.0".into(),
            local: true,
            description: "Optional open-source multi-platform publisher (YouTube, TikTok, Reels) via CLI/MCP.".into(),
            best_for: vec!["scheduled-drafts".into()],
            status: "optional".into(),
        },
    ]
}

/// Selects the best motion adapter for a scene while respecting explicit AI/user choice and installed runtimes.
pub fn choose_animator(
    scene_kind: &SceneKind,
    explicit_override: Option<&str>,
    cfg: &AnimatorProviderConfig,
    env: &EnvironmentReport,
) -> AnimatorDecision {
    let is_allowed = |id: &str| cfg.allowed.is_empty() || cfg.allowed.iter().any(|a| a == id);
    let is_runtime_ok = |id: &str| match id {
        "manim" => env.python.available,
        "html-gsap" | "hyperframes" | "remotion" => env.node.available,
        _ => true,
    };

    // 1. Respect explicit per-scene AI choice if valid & allowed
    if let Some(choice) = explicit_override {
        if choice != "auto" && !choice.is_empty() && is_allowed(choice) {
            return AnimatorDecision {
                provider: choice.to_string(),
                reason: format!("Explicit AI/scene choice '{choice}'."),
                alternatives: cfg.allowed.clone(),
            };
        }
    }

    // 2. Respect project-wide forced animator if not "auto"
    if cfg.active != "auto" {
        return AnimatorDecision {
            provider: cfg.active.clone(),
            reason: format!("Project config pinned animator to '{}'.", cfg.active),
            alternatives: cfg.allowed.clone(),
        };
    }

    // 3. Smart scene-aware routing
    let ranked: Vec<(&str, &str)> = match scene_kind {
        SceneKind::MathFormula => vec![
            ("manim", "Manim excels at equations, vectors, and geometric morphs."),
            ("html-gsap", "Fallback to SVG/KaTeX animation in HTML/GSAP."),
        ],
        SceneKind::UiCard | SceneKind::CodeWalkthrough | SceneKind::ChartData => vec![
            ("remotion", "Remotion excels at reusable React UI cards, code blocks, and data charts."),
            ("hyperframes", "HyperFrames renders web UI/chart animations cleanly under Apache 2.0."),
            ("html-gsap", "Zero-framework HTML/CSS/GSAP fallback."),
        ],
        SceneKind::KineticTypography | SceneKind::TalkingHeadOverlay => vec![
            ("html-gsap", "Lightweight HTML/CSS/GSAP gives Claude-Motion-style speed with zero framework lock-in."),
            ("hyperframes", "HyperFrames adds seekable GSAP blueprints and studio preview."),
            ("remotion", "React fallback for complex typography layouts."),
        ],
        SceneKind::Diagram | SceneKind::Illustration | SceneKind::BrollVideo => vec![
            ("hyperframes", "HyperFrames handles SVG/layered parallax and GSAP timelines cleanly."),
            ("html-gsap", "Standalone HTML/SVG + GSAP fallback."),
            ("manim", "Manim fallback for geometric diagrams."),
        ],
    };

    for (candidate, reason) in &ranked {
        if is_allowed(candidate) && is_runtime_ok(candidate) {
            return AnimatorDecision {
                provider: (*candidate).to_string(),
                reason: (*reason).to_string(),
                alternatives: cfg
                    .allowed
                    .iter()
                    .filter(|a| a.as_str() != *candidate)
                    .cloned()
                    .collect(),
            };
        }
    }

    AnimatorDecision {
        provider: cfg.default_fallback.clone(),
        reason: "Fell back to default_fallback animator.".to_string(),
        alternatives: cfg.allowed.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::ToolStatus;

    #[test]
    fn ai_override_wins_and_auto_routes_by_scene() {
        let cfg = AnimatorProviderConfig {
            active: "auto".into(),
            allowed: vec!["html-gsap".into(), "hyperframes".into(), "remotion".into(), "manim".into()],
            default_fallback: "html-gsap".into(),
        };
        let env = EnvironmentReport {
            node: ToolStatus::ready("node"),
            python: ToolStatus::ready("python"),
            ffmpeg: ToolStatus::ready("ffmpeg"),
            ffprobe: ToolStatus::ready("ffprobe"),
            pnpm: ToolStatus::ready("pnpm"),
        };

        let math = choose_animator(&SceneKind::MathFormula, None, &cfg, &env);
        assert_eq!(math.provider, "manim");

        let explicit = choose_animator(&SceneKind::MathFormula, Some("html-gsap"), &cfg, &env);
        assert_eq!(explicit.provider, "html-gsap");

        let ui = choose_animator(&SceneKind::UiCard, None, &cfg, &env);
        assert_eq!(ui.provider, "remotion");
    }
}
