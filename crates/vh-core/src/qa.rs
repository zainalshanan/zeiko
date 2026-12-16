use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::config::HarnessConfig;
use crate::timeline::{Storyboard, Timeline};
use crate::transcript::Transcript;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum QaSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QaIssue {
    pub code: String,
    pub severity: QaSeverity,
    pub message: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QaReport {
    pub passed: bool,
    pub summary: String,
    pub issues: Vec<QaIssue>,
}

/// Run deterministic pre-render & post-subtitle QA checks before burning full render time.
pub fn audit_project(
    project_dir: &Path,
    cfg: &HarnessConfig,
    transcript: Option<&Transcript>,
    storyboard: Option<&Storyboard>,
    timeline: Option<&Timeline>,
) -> QaReport {
    let mut issues = Vec::new();

    if let Some(t) = transcript {
        let cues = t.build_captions(cfg.providers.asr.options.max_words_per_caption, 650);
        if cues.is_empty() {
            issues.push(QaIssue {
                code: "SUB_EMPTY".into(),
                severity: QaSeverity::Warning,
                message: "Transcript contains 0 active subtitle cues.".into(),
                suggestion: "Run `vh subtitles` on your recording or import an .srt file.".into(),
            });
        }
        for cue in &cues {
            let dur_s = (cue.end_ms.saturating_sub(cue.start_ms) as f64 / 1000.0).max(0.1);
            let cps = cue.text.chars().count() as f64 / dur_s;
            if cps > 28.0 {
                issues.push(QaIssue {
                    code: "SUB_TOO_FAST".into(),
                    severity: QaSeverity::Warning,
                    message: format!(
                        "Caption #{} reads at {:.1} chars/sec ('{}').",
                        cue.index, cps, cue.text
                    ),
                    suggestion: "Lower `max_words_per_caption` or trim cue text for readability.".into(),
                });
            }
        }
        let filler_count = t.words.iter().filter(|w| w.is_filler && !w.cut).count();
        if filler_count > 0 && cfg.providers.asr.options.remove_fillers {
            issues.push(QaIssue {
                code: "FILLERS_PRESENT".into(),
                severity: QaSeverity::Info,
                message: format!("{filler_count} filler words detected ('um', 'uh', etc.) not yet cut."),
                suggestion: "Review transcript or run filler trim before final render.".into(),
            });
        }
    } else {
        issues.push(QaIssue {
            code: "NO_TRANSCRIPT".into(),
            severity: QaSeverity::Info,
            message: "No words.json transcript found yet.".into(),
            suggestion: "Run `vh subtitles --input <recording>` to extract word-level subtitles.".into(),
        });
    }

    if let Some(sb) = storyboard {
        for scene in &sb.scenes {
            if scene.duration_ms < 500 {
                issues.push(QaIssue {
                    code: "SCENE_TOO_SHORT".into(),
                    severity: QaSeverity::Error,
                    message: format!("Scene '{}' is under 500ms ({}ms).", scene.id, scene.duration_ms),
                    suggestion: "Increase scene duration to at least 1500ms for viewer comprehension.".into(),
                });
            }
            if let (Some(anchor), Some(t)) = (&scene.word_anchor, transcript) {
                if t.word_time_range(&anchor.start_word_id, &anchor.end_word_id).is_none() {
                    issues.push(QaIssue {
                        code: "BROKEN_WORD_ANCHOR".into(),
                        severity: QaSeverity::Error,
                        message: format!(
                            "Scene '{}' references missing word IDs ({}..{}).",
                            scene.id, anchor.start_word_id, anchor.end_word_id
                        ),
                        suggestion: "Re-anchor the scene to valid word IDs in words.json.".into(),
                    });
                }
            }
            if let Some(clip) = &scene.rendered_clip {
                let p = project_dir.join(clip);
                if !p.exists() {
                    issues.push(QaIssue {
                        code: "MISSING_RENDERED_CLIP".into(),
                        severity: QaSeverity::Warning,
                        message: format!("Scene '{}' expects clip '{}' which does not exist yet.", scene.id, clip),
                        suggestion: "Run `vh render-scenes` to compile motion graphics clips.".into(),
                    });
                }
            }
        }
    }

    if let Some(tl) = timeline {
        if tl.total_duration_ms() == 0 {
            issues.push(QaIssue {
                code: "TIMELINE_EMPTY".into(),
                severity: QaSeverity::Info,
                message: "Timeline currently has 0ms duration.".into(),
                suggestion: "Ingest media or compile storyboard scenes into timeline.json.".into(),
            });
        }
    }

    let has_error = issues.iter().any(|i| i.severity == QaSeverity::Error);
    let warn_count = issues.iter().filter(|i| i.severity == QaSeverity::Warning).count();

    QaReport {
        passed: !has_error,
        summary: if has_error {
            "QA failed with blocking errors.".into()
        } else if warn_count > 0 {
            format!("QA passed with {warn_count} warning(s).")
        } else {
            "QA passed cleanly.".into()
        },
        issues,
    }
}
