use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    pub project: ProjectMetaConfig,
    pub providers: ProvidersConfig,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMetaConfig {
    pub name: String,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_aspect_ratios")]
    pub aspect_ratios: Vec<String>,
    #[serde(default = "default_brand_file")]
    pub brand_file: String,
}

fn default_fps() -> u32 {
    30
}

fn default_aspect_ratios() -> Vec<String> {
    vec!["16:9".to_string(), "9:16".to_string()]
}

fn default_brand_file() -> String {
    "brand.json".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvidersConfig {
    pub asr: AsrProviderConfig,
    pub animator: AnimatorProviderConfig,
    pub visuals: VisualsProviderConfig,
    pub audio: AudioProviderConfig,
    pub renderer: RendererProviderConfig,
    #[serde(default)]
    pub tts: TtsExtensionConfig,
    #[serde(default)]
    pub capture: CaptureExtensionConfig,
    #[serde(default)]
    pub publisher: PublisherConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsrProviderConfig {
    pub active: String,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    #[serde(default)]
    pub options: AsrOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsrOptions {
    #[serde(default = "default_asr_model")]
    pub model: String,
    #[serde(default = "default_vad_chunk")]
    pub vad_chunk_seconds: u32,
    #[serde(default = "default_max_words")]
    pub max_words_per_caption: usize,
    #[serde(default = "default_true")]
    pub remove_fillers: bool,
}

fn default_asr_model() -> String {
    "nemo-parakeet-tdt-0.6b-v3".to_string()
}
fn default_vad_chunk() -> u32 {
    25
}
fn default_max_words() -> usize {
    5
}
fn default_true() -> bool {
    true
}

impl Default for AsrOptions {
    fn default() -> Self {
        Self {
            model: default_asr_model(),
            vad_chunk_seconds: default_vad_chunk(),
            max_words_per_caption: default_max_words(),
            remove_fillers: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorProviderConfig {
    /// "auto" lets the AI pick per scene, or force a single adapter ("html-gsap", "hyperframes", "remotion", "manim")
    pub active: String,
    #[serde(default = "default_allowed_animators")]
    pub allowed: Vec<String>,
    #[serde(default = "default_animator_fallback")]
    pub default_fallback: String,
}

fn default_allowed_animators() -> Vec<String> {
    vec![
        "html-gsap".to_string(),
        "hyperframes".to_string(),
        "remotion".to_string(),
        "manim".to_string(),
    ]
}

fn default_animator_fallback() -> String {
    "html-gsap".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualsProviderConfig {
    pub active: String,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    #[serde(default)]
    pub options: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProviderConfig {
    pub active: String,
    #[serde(default = "default_lufs")]
    pub target_lufs: f64,
    #[serde(default = "default_true_peak")]
    pub true_peak_db: f64,
    #[serde(default = "default_crossfade")]
    pub crossfade_ms: u32,
    #[serde(default = "default_ducking")]
    pub ducking_db: f64,
}

fn default_lufs() -> f64 {
    -14.0
}
fn default_true_peak() -> f64 {
    -1.0
}
fn default_crossfade() -> u32 {
    30
}
fn default_ducking() -> f64 {
    -12.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RendererProviderConfig {
    pub active: String,
    #[serde(default = "default_hw_accel")]
    pub hardware_accel: String,
    #[serde(default = "default_proxy_height")]
    pub proxy_height: u32,
}

fn default_hw_accel() -> String {
    "auto".to_string()
}
fn default_proxy_height() -> u32 {
    720
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsExtensionConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_tts")]
    pub active: String,
}

fn default_tts() -> String {
    "kokoro-local".to_string()
}

impl Default for TtsExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            active: default_tts(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureExtensionConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_capture")]
    pub active: String,
}

fn default_capture() -> String {
    "deferred".to_string()
}

impl Default for CaptureExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            active: default_capture(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublisherConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_publisher")]
    pub active: String,
    #[serde(default = "default_true")]
    pub require_approval: bool,
}

fn default_publisher() -> String {
    "local-bundle".to_string()
}

impl Default for PublisherConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            active: default_publisher(),
            require_approval: true,
        }
    }
}

impl HarnessConfig {
    pub fn default_for(name: impl Into<String>) -> Self {
        Self {
            version: 1,
            project: ProjectMetaConfig {
                name: name.into(),
                fps: 30,
                aspect_ratios: default_aspect_ratios(),
                brand_file: default_brand_file(),
            },
            providers: ProvidersConfig {
                asr: AsrProviderConfig {
                    active: "parakeet-onnx".to_string(),
                    fallbacks: vec!["whisperx".to_string(), "srt-import".to_string()],
                    options: AsrOptions::default(),
                },
                animator: AnimatorProviderConfig {
                    active: "auto".to_string(),
                    allowed: default_allowed_animators(),
                    default_fallback: default_animator_fallback(),
                },
                visuals: VisualsProviderConfig {
                    active: "code-svg".to_string(),
                    fallbacks: vec!["code-svg".to_string()],
                    options: BTreeMap::new(),
                },
                audio: AudioProviderConfig {
                    active: "local-sfx".to_string(),
                    target_lufs: -14.0,
                    true_peak_db: -1.0,
                    crossfade_ms: 30,
                    ducking_db: -12.0,
                },
                renderer: RendererProviderConfig {
                    active: "ffmpeg-local".to_string(),
                    hardware_accel: "auto".to_string(),
                    proxy_height: 720,
                },
                tts: TtsExtensionConfig::default(),
                capture: CaptureExtensionConfig::default(),
                publisher: PublisherConfig::default(),
            },
        }
    }

    pub fn load(path: &Path) -> VhResult<Self> {
        let raw = fs::read_to_string(path)?;
        Ok(serde_yaml::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        let yaml = serde_yaml::to_string(self)?;
        fs::write(path, yaml)?;
        Ok(())
    }

    /// Hot-swap any stage provider, like switching models in an AI IDE.
    pub fn set_provider(&mut self, stage: &str, provider: &str) -> VhResult<()> {
        match stage {
            "asr" | "subtitles" => self.providers.asr.active = provider.to_string(),
            "animator" | "motion" => self.providers.animator.active = provider.to_string(),
            "visuals" | "images" => self.providers.visuals.active = provider.to_string(),
            "audio" | "sfx" => self.providers.audio.active = provider.to_string(),
            "renderer" => self.providers.renderer.active = provider.to_string(),
            "tts" => {
                self.providers.tts.active = provider.to_string();
                self.providers.tts.enabled = provider != "none" && provider != "disabled";
            }
            "capture" => {
                self.providers.capture.active = provider.to_string();
                self.providers.capture.enabled = provider != "deferred" && provider != "disabled";
            }
            "publisher" => {
                self.providers.publisher.active = provider.to_string();
                self.providers.publisher.enabled = provider != "none" && provider != "disabled";
            }
            other => {
                return Err(VhError::Config(format!(
                    "Unknown stage '{other}'. Expected one of: asr, animator, visuals, audio, renderer, tts, capture, publisher"
                )))
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandConfig {
    pub name: String,
    pub palette: BrandPalette,
    pub typography: BrandTypography,
    pub captions: CaptionStyle,
    pub motion: MotionStyle,
    pub safe_zones: BTreeMap<String, SafeZone>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandPalette {
    pub background: String,
    pub surface: String,
    pub primary: String,
    pub accent: String,
    pub text: String,
    pub muted: String,
    pub danger: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandTypography {
    pub display_font: String,
    pub body_font: String,
    pub mono_font: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionStyle {
    pub style: String,
    pub font_size_1080p: u32,
    pub active_word_color: String,
    pub base_color: String,
    pub outline_color: String,
    pub outline_width: u32,
    pub position_y_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionStyle {
    pub default_easing: String,
    pub transition_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafeZone {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

impl Default for BrandConfig {
    fn default() -> Self {
        let mut safe_zones = BTreeMap::new();
        safe_zones.insert(
            "16:9".to_string(),
            SafeZone {
                top: 0.05,
                bottom: 0.08,
                left: 0.05,
                right: 0.05,
            },
        );
        safe_zones.insert(
            "9:16".to_string(),
            SafeZone {
                top: 0.12,
                bottom: 0.22,
                left: 0.06,
                right: 0.14,
            },
        );
        Self {
            name: "Default Studio Brand".to_string(),
            palette: BrandPalette {
                background: "#0B0E14".to_string(),
                surface: "#141923".to_string(),
                primary: "#6EE7B7".to_string(),
                accent: "#60A5FA".to_string(),
                text: "#F8FAFC".to_string(),
                muted: "#94A3B8".to_string(),
                danger: "#F87171".to_string(),
            },
            typography: BrandTypography {
                display_font: "Inter, system-ui, sans-serif".to_string(),
                body_font: "Inter, system-ui, sans-serif".to_string(),
                mono_font: "JetBrains Mono, Consolas, monospace".to_string(),
            },
            captions: CaptionStyle {
                style: "bold-highlight".to_string(),
                font_size_1080p: 58,
                active_word_color: "#6EE7B7".to_string(),
                base_color: "#FFFFFF".to_string(),
                outline_color: "#0B0E14".to_string(),
                outline_width: 4,
                position_y_ratio: 0.82,
            },
            motion: MotionStyle {
                default_easing: "power3.out".to_string(),
                transition_ms: 350,
            },
            safe_zones,
        }
    }
}

impl BrandConfig {
    pub fn load(path: &Path) -> VhResult<Self> {
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> VhResult<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }
}
