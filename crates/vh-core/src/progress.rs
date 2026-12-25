//! Lightweight progress reporting for long-running ops.
//!
//! Ops write `<project>/.vh-progress.json`; the Studio server watches that file during a
//! director run and relays it as `progress` events, so a multi-minute step (rendering 10
//! type cards, cutting a matte, a full composite) shows "Card 3 of 10 · cutting speaker
//! matte" instead of an unexplained spinner. Writes are best-effort and never fail an op.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROGRESS_FILE: &str = ".vh-progress.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Progress {
    /// Op that is running, e.g. "stack_type".
    pub op: String,
    /// Human sentence for the current sub-step, e.g. "Cutting speaker matte".
    pub label: String,
    /// 1-based index of the current sub-step (0 = not counted).
    #[serde(default)]
    pub step: u32,
    /// Total sub-steps (0 = unknown).
    #[serde(default)]
    pub total: u32,
    /// Milliseconds since epoch of this update.
    #[serde(default)]
    pub updated_ms: u64,
}

pub fn progress_path(project_dir: &Path) -> PathBuf {
    project_dir.join(PROGRESS_FILE)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Record the current sub-step of a long op. Best-effort.
pub fn report(project_dir: &Path, op: &str, label: &str, step: u32, total: u32) {
    let p = Progress {
        op: op.to_string(),
        label: label.to_string(),
        step,
        total,
        updated_ms: now_ms(),
    };
    if let Ok(s) = serde_json::to_string(&p) {
        let path = progress_path(project_dir);
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, s).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

/// Clear the progress file once an op (or a whole batch) is finished.
pub fn clear(project_dir: &Path) {
    let _ = fs::remove_file(progress_path(project_dir));
}

/// Read the current progress, if any.
pub fn read(project_dir: &Path) -> Option<Progress> {
    let s = fs::read_to_string(progress_path(project_dir)).ok()?;
    serde_json::from_str(&s).ok()
}

/// One-line text for the UI: "Card 3 of 10 · Cutting speaker matte".
pub fn describe(p: &Progress) -> String {
    if p.total > 1 && p.step > 0 {
        format!("{} ({} of {})", p.label, p.step, p.total)
    } else {
        p.label.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_describe() {
        let dir = std::env::temp_dir().join(format!("vh-progress-{}", now_ms()));
        fs::create_dir_all(&dir).unwrap();
        report(&dir, "stack_type", "Cutting speaker matte", 3, 10);
        let p = read(&dir).unwrap();
        assert_eq!(p.step, 3);
        assert_eq!(describe(&p), "Cutting speaker matte (3 of 10)");
        clear(&dir);
        assert!(read(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
