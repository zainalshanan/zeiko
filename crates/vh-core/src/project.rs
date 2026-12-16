use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{BrandConfig, HarnessConfig};
use crate::timeline::{SceneKind, Storyboard, StoryboardScene, Timeline};
use crate::transcript::Transcript;
use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSnapshot {
    pub dir: String,
    pub config: HarnessConfig,
    pub brand: BrandConfig,
    pub transcript: Option<Transcript>,
    pub storyboard: Option<Storyboard>,
    pub timeline: Timeline,
}

pub fn init_project(project_dir: &Path, name: &str) -> VhResult<ProjectSnapshot> {
    fs::create_dir_all(project_dir)?;
    for sub in ["raw", "audio", "assets", "scenes", "renders", "proxy", "qa", ".vh-cache"] {
        fs::create_dir_all(project_dir.join(sub))?;
    }

    let config = HarnessConfig::default_for(name);
    config.save(&project_dir.join("harness.config.yaml"))?;

    let brand = BrandConfig::default();
    brand.save(&project_dir.join("brand.json"))?;

    let timeline = Timeline::empty(name, config.project.fps);
    timeline.save(&project_dir.join("timeline.json"))?;

    let starter_storyboard = Storyboard {
        project_name: name.to_string(),
        summary: "Starter multi-adapter storyboard — edit or let your AI agent plan scenes.".into(),
        scenes: vec![
            StoryboardScene {
                id: "scene-01-hook".into(),
                title: "Opening Hook".into(),
                kind: SceneKind::KineticTypography,
                animator: Some("auto".into()),
                animator_reason: None,
                word_anchor: None,
                start_ms: 0,
                duration_ms: 3500,
                prompt: "Bold kinetic title card introducing the core thesis with subtle grid glow.".into(),
                visual_assets: vec![],
                sfx_cue: Some("whoosh-soft".into()),
                rendered_clip: None,
                qa_frames: vec![],
            },
            StoryboardScene {
                id: "scene-02-architecture".into(),
                title: "System Breakdown".into(),
                kind: SceneKind::Diagram,
                animator: Some("auto".into()),
                animator_reason: None,
                word_anchor: None,
                start_ms: 3500,
                duration_ms: 5000,
                prompt: "Animated 3-node architecture diagram showing inputs, swappable workers, and mastered output.".into(),
                visual_assets: vec![],
                sfx_cue: Some("pop-ui".into()),
                rendered_clip: None,
                qa_frames: vec![],
            },
        ],
    };
    starter_storyboard.save(&project_dir.join("storyboard.json"))?;

    Ok(ProjectSnapshot {
        dir: project_dir.to_string_lossy().into_owned(),
        config,
        brand,
        transcript: None,
        storyboard: Some(starter_storyboard),
        timeline,
    })
}

pub fn load_project(project_dir: &Path) -> VhResult<ProjectSnapshot> {
    let cfg_path = project_dir.join("harness.config.yaml");
    if !cfg_path.exists() {
        return Err(VhError::NotFound(format!(
            "No harness.config.yaml found in {}",
            project_dir.display()
        )));
    }
    let config = HarnessConfig::load(&cfg_path)?;
    let brand_path = project_dir.join(&config.project.brand_file);
    let brand = if brand_path.exists() {
        BrandConfig::load(&brand_path)?
    } else {
        BrandConfig::default()
    };

    let words_path = project_dir.join("words.json");
    let transcript = if words_path.exists() {
        Some(Transcript::load(&words_path)?)
    } else {
        None
    };

    let sb_path = project_dir.join("storyboard.json");
    let storyboard = if sb_path.exists() {
        Some(Storyboard::load(&sb_path)?)
    } else {
        None
    };

    let tl_path = project_dir.join("timeline.json");
    let timeline = if tl_path.exists() {
        Timeline::load(&tl_path)?
    } else {
        Timeline::empty(&config.project.name, config.project.fps)
    };

    Ok(ProjectSnapshot {
        dir: project_dir.to_string_lossy().into_owned(),
        config,
        brand,
        transcript,
        storyboard,
        timeline,
    })
}

pub fn list_projects(projects_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(projects_root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && p.join("harness.config.yaml").exists() {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}
