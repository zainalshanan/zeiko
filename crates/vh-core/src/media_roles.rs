//! What each file in `raw/` is for: the user's main footage (A-roll), cutaways (B-roll),
//! a style reference to study but never cut in, or `auto` (the director decides).
//!
//! Stored as `media_roles.json` in the project folder, keyed by file name inside `raw/`:
//! `{ "talk.mp4": "a-roll", "ref_edit.mp4": "reference" }`. Files with no entry are `auto`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const ROLES: [&str; 4] = ["auto", "a-roll", "b-roll", "reference"];
const FILE_NAME: &str = "media_roles.json";

/// Normalise loose spellings ("A roll", "aroll", "ref", "broll") to a canonical role.
pub fn normalize_role(raw: &str) -> Option<&'static str> {
    let k: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match k.as_str() {
        "" | "auto" => Some("auto"),
        "a" | "aroll" | "main" | "primary" => Some("a-roll"),
        "b" | "broll" | "cutaway" => Some("b-roll"),
        "ref" | "reference" | "inspo" | "inspiration" => Some("reference"),
        _ => None,
    }
}

pub fn load(project_dir: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(project_dir.join(FILE_NAME))
        .ok()
        .and_then(|s| serde_json::from_str::<BTreeMap<String, String>>(&s).ok())
        .map(|m| {
            m.into_iter()
                .filter_map(|(k, v)| normalize_role(&v).map(|r| (k, r.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

pub fn role_of(roles: &BTreeMap<String, String>, file_name: &str) -> &'static str {
    let key = file_name.trim_start_matches("raw/");
    roles
        .get(key)
        .and_then(|r| normalize_role(r))
        .unwrap_or("auto")
}

/// Set (or clear, for `auto`) the role of one file in `raw/`. Returns the canonical role.
pub fn set_role(project_dir: &Path, file_name: &str, role: &str) -> std::io::Result<&'static str> {
    let canonical = normalize_role(role).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "Unknown media role '{role}'. Use one of: {}",
                ROLES.join(", ")
            ),
        )
    })?;
    let key = file_name.trim_start_matches("raw/").to_string();
    if key.is_empty() || key.contains('/') || key.contains('\\') || key.contains("..") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Media role file must be a plain file name inside raw/",
        ));
    }
    let mut roles = load(project_dir);
    if canonical == "auto" {
        roles.remove(&key);
    } else {
        roles.insert(key, canonical.to_string());
    }
    fs::write(
        project_dir.join(FILE_NAME),
        serde_json::to_string_pretty(&roles).unwrap_or_else(|_| "{}".into()),
    )?;
    Ok(canonical)
}

/// Drop the entry for a file that was deleted from `raw/`.
pub fn forget(project_dir: &Path, file_name: &str) {
    let key = file_name.trim_start_matches("raw/");
    let mut roles = load(project_dir);
    if roles.remove(key).is_some() {
        let _ = fs::write(
            project_dir.join(FILE_NAME),
            serde_json::to_string_pretty(&roles).unwrap_or_else(|_| "{}".into()),
        );
    }
}

fn is_media(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".mp4", ".mov", ".webm", ".mkv", ".m4v", ".wav", ".mp3", ".m4a", ".ogg", ".flac", ".png",
        ".jpg", ".jpeg", ".webp", ".gif",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// Every media file in `raw/` with its role, oldest first so the list reads in shooting order.
pub fn list_with_roles(project_dir: &Path) -> Vec<(String, &'static str)> {
    let roles = load(project_dir);
    let mut files: Vec<(std::time::SystemTime, String)> = fs::read_dir(project_dir.join("raw"))
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_file())
                .filter_map(|e| {
                    let name = e.file_name().to_str()?.to_string();
                    if !is_media(&name) {
                        return None;
                    }
                    let modified = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    Some((modified, name))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
        .into_iter()
        .map(|(_, name)| {
            let role = role_of(&roles, &name);
            (name, role)
        })
        .collect()
}

/// Short per-turn note telling the director what each file is for. `None` when `raw/` has no media.
pub fn prompt_block(project_dir: &Path) -> Option<String> {
    let files = list_with_roles(project_dir);
    if files.is_empty() {
        return None;
    }
    let mut out = String::from("PROJECT MEDIA (raw/, tagged by the user):\n");
    for (name, role) in &files {
        let label = match *role {
            "a-roll" => "A-roll: main footage, build the edit on this",
            "b-roll" => "B-roll: cutaways/inserts over the A-roll",
            "reference" => "REFERENCE: study its style, pacing, captions, framing and sound; never cut it into the video",
            _ => "auto: decide from the content",
        };
        out.push_str(&format!("- raw/{name} ({label})\n"));
    }
    if files.iter().any(|(_, r)| *r == "reference") {
        out.push_str(
            "For each reference: measure it (`analyze_reference`, out_dir `references/<name>/`), pull frames with ffmpeg and look at them, then match what makes it work.\n",
        );
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_loose_role_names() {
        assert_eq!(normalize_role("A roll"), Some("a-roll"));
        assert_eq!(normalize_role("B-Roll"), Some("b-roll"));
        assert_eq!(normalize_role("ref"), Some("reference"));
        assert_eq!(normalize_role(""), Some("auto"));
        assert_eq!(normalize_role("nonsense"), None);
    }

    #[test]
    fn sets_lists_and_clears_roles() {
        let tmp = std::env::temp_dir().join(format!("vh_roles_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("raw")).unwrap();
        fs::write(tmp.join("raw/talk.mp4"), b"x").unwrap();
        fs::write(tmp.join("raw/ref.mp4"), b"x").unwrap();
        fs::write(tmp.join("raw/notes.txt"), b"x").unwrap();

        assert_eq!(
            set_role(&tmp, "raw/ref.mp4", "reference").unwrap(),
            "reference"
        );
        assert_eq!(set_role(&tmp, "talk.mp4", "A-roll").unwrap(), "a-roll");
        assert!(set_role(&tmp, "../evil.mp4", "b-roll").is_err());

        let listed = list_with_roles(&tmp);
        assert_eq!(listed.len(), 2, "non-media files are skipped");
        let block = prompt_block(&tmp).unwrap();
        assert!(block.contains("raw/ref.mp4 (REFERENCE"));
        assert!(block.contains("raw/talk.mp4 (A-roll"));
        assert!(block.contains("analyze_reference"));

        set_role(&tmp, "talk.mp4", "auto").unwrap();
        assert_eq!(role_of(&load(&tmp), "talk.mp4"), "auto");
        forget(&tmp, "ref.mp4");
        assert!(load(&tmp).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
