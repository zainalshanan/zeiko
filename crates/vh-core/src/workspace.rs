use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillEntry {
    pub name: String,
    /// `"file"` for `skills/<name>.md` or `"dir"` for community drop-in `skills/<name>/SKILL.md`
    pub kind: String,
    pub file: String,
    pub summary: String,
    pub has_scripts: bool,
    pub has_assets: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillDocument {
    pub name: String,
    pub kind: String,
    pub file: String,
    pub content: String,
    pub has_scripts: bool,
    pub has_assets: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrandMemory {
    pub brand: Value,
    pub notes: String,
    pub blacklist: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SaveBrandMemoryReq {
    #[serde(default)]
    pub brand: Option<Value>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub append_note: Option<String>,
    #[serde(default)]
    pub blacklist: Option<String>,
}

/// Strip Windows extended-length path prefix (`\\?\`) for clean paths passed to CLIs/workers.
pub fn strip_win_prefix(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// Extract a crisp summary from a skill markdown file:
/// - Prefers YAML frontmatter `description:` if present (standard community `SKILL.md` format)
/// - Falls back to the first up to 6 non-empty lines joined by space.
pub fn extract_skill_summary(content: &str) -> String {
    let trimmed = content.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---") {
        if let Some(end_idx) = rest.find("\n---") {
            let frontmatter = &rest[..end_idx];
            for line in frontmatter.lines() {
                let l = line.trim();
                if let Some(desc) = l.strip_prefix("description:") {
                    let clean = desc
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .trim();
                    if !clean.is_empty() {
                        return truncate_chars(clean, 240);
                    }
                }
            }
        }
    }

    let preview = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "---")
        .take(6)
        .collect::<Vec<_>>()
        .join(" ");
    truncate_chars(&preview, 240)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Auto-discover BOTH:
/// 1. Flat files: `skills/<name>.md` (`kind = "file"`)
/// 2. Drop-in community folders: `skills/<name>/SKILL.md` (`kind = "dir"`, with `has_scripts` & `has_assets`)
pub fn discover_skills(harness_root: &Path) -> Vec<SkillEntry> {
    let skills_dir = harness_root.join("skills");
    let mut by_name: BTreeMap<String, SkillEntry> = BTreeMap::new();

    let Ok(entries) = fs::read_dir(&skills_dir) else {
        return Vec::new();
    };

    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let skill_md = p.join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let content = fs::read_to_string(&skill_md).unwrap_or_default();
            let has_scripts = p.join("scripts").is_dir();
            let has_assets = p.join("assets").is_dir();
            by_name.insert(
                name.to_string(),
                SkillEntry {
                    name: name.to_string(),
                    kind: "dir".to_string(),
                    file: strip_win_prefix(&skill_md),
                    summary: extract_skill_summary(&content),
                    has_scripts,
                    has_assets,
                },
            );
        } else if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("md") {
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.starts_with('.') {
                continue;
            }
            // Prefer drop-in folder SKILL.md if both exist for the same name
            if by_name.contains_key(stem) {
                continue;
            }
            let content = fs::read_to_string(&p).unwrap_or_default();
            by_name.insert(
                stem.to_string(),
                SkillEntry {
                    name: stem.to_string(),
                    kind: "file".to_string(),
                    file: strip_win_prefix(&p),
                    summary: extract_skill_summary(&content),
                    has_scripts: false,
                    has_assets: false,
                },
            );
        }
    }

    by_name.into_values().collect()
}

/// Read a skill by name, supporting:
/// - `skills/<name>/SKILL.md`
/// - `skills/<name>.md`
/// - Nested micro-rule files: `skills/<name>/rules/<rule>.md` (e.g. `motion-craft/rules/maps-geo`)
pub fn read_skill_doc(harness_root: &Path, raw_name: &str) -> VhResult<SkillDocument> {
    let trimmed = raw_name.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.starts_with('/') || trimmed.contains(':') {
        return Err(VhError::Validation(format!("Invalid skill name: '{raw_name}'")));
    }

    let prefer_file = trimmed.ends_with(".md") && !trimmed.ends_with("/SKILL.md");

    let clean = trimmed
        .trim_end_matches("/SKILL.md")
        .trim_end_matches(".md")
        .trim_matches('/');

    if clean.is_empty()
        || clean.split('/').any(|seg| {
            seg.is_empty()
                || seg == "."
                || seg == ".."
                || !seg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    {
        return Err(VhError::Validation(format!("Invalid skill name: '{raw_name}'")));
    }

    let skills_dir = harness_root.join("skills");
    let rel_path = PathBuf::from(clean);
    let dir_path = skills_dir.join(&rel_path);
    let dir_skill = dir_path.join("SKILL.md");
    let flat_skill = skills_dir.join(format!("{clean}.md"));

    let candidates: [(&str, PathBuf); 2] = if prefer_file || clean.contains('/') {
        [("file", flat_skill), ("dir", dir_skill)]
    } else {
        [("dir", dir_skill), ("file", flat_skill)]
    };

    for (kind, path) in candidates {
        if path.is_file() {
            let content = fs::read_to_string(&path)?;
            let (has_scripts, has_assets) = if kind == "dir" {
                (dir_path.join("scripts").is_dir(), dir_path.join("assets").is_dir())
            } else {
                (false, false)
            };
            return Ok(SkillDocument {
                name: clean.to_string(),
                kind: kind.to_string(),
                file: strip_win_prefix(&path),
                content,
                has_scripts,
                has_assets,
            });
        }
    }

    Err(VhError::NotFound(format!("Skill not found: {clean}")))
}

/// Read workspace-level brand memory files (`brand.json`, `NOTES.md`, `blacklist.md`) from `harness_root`.
pub fn read_brand_memory(harness_root: &Path) -> BrandMemory {
    let brand_path = harness_root.join("brand.json");
    let brand = fs::read_to_string(&brand_path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({}));

    let notes = fs::read_to_string(harness_root.join("NOTES.md")).unwrap_or_default();
    let blacklist = fs::read_to_string(harness_root.join("blacklist.md")).unwrap_or_default();

    BrandMemory {
        brand,
        notes,
        blacklist,
    }
}

/// Update any subset of `brand.json`, `NOTES.md` (overwrite or `append_note` bullet), and `blacklist.md`.
pub fn save_brand_memory(
    harness_root: &Path,
    req: &SaveBrandMemoryReq,
) -> VhResult<BrandMemory> {
    fs::create_dir_all(harness_root)?;

    if let Some(brand) = &req.brand {
        let pretty = serde_json::to_string_pretty(brand)?;
        fs::write(harness_root.join("brand.json"), format!("{pretty}\n"))?;
    }

    let notes_path = harness_root.join("NOTES.md");
    if let Some(notes) = &req.notes {
        fs::write(&notes_path, notes)?;
    }

    if let Some(raw_note) = &req.append_note {
        let trimmed = raw_note.trim();
        if !trimmed.is_empty() {
            let existing = fs::read_to_string(&notes_path).unwrap_or_default();
            let bullet = if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                trimmed.to_string()
            } else {
                format!("- {trimmed}")
            };
            let updated = if existing.trim().is_empty() {
                format!("{bullet}\n")
            } else if existing.ends_with('\n') {
                format!("{existing}{bullet}\n")
            } else {
                format!("{existing}\n{bullet}\n")
            };
            fs::write(&notes_path, updated)?;
        }
    }

    if let Some(blacklist) = &req.blacklist {
        fs::write(harness_root.join("blacklist.md"), blacklist)?;
    }

    Ok(read_brand_memory(harness_root))
}

/// Build a compact, safely truncated `CREATOR BRAND KIT & PERMANENT RULES` prompt block
/// from `brand.json`, `NOTES.md`, and `blacklist.md` in `harness_root`.
pub fn build_brand_memory_prompt_block(harness_root: &Path) -> Option<String> {
    let mem = read_brand_memory(harness_root);
    let brand_empty = match &mem.brand {
        Value::Null => true,
        Value::Object(m) => m.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::String(s) => s.trim().is_empty(),
        _ => false,
    };
    let notes_trimmed = mem.notes.trim();
    let blacklist_trimmed = mem.blacklist.trim();

    if brand_empty && notes_trimmed.is_empty() && blacklist_trimmed.is_empty() {
        return None;
    }

    let mut sections = Vec::new();
    if !brand_empty {
        let raw_brand = serde_json::to_string_pretty(&mem.brand).unwrap_or_default();
        sections.push(format!(
            "Brand Kit (brand.json):\n{}",
            truncate_chars(&raw_brand, 1500)
        ));
    }
    if !notes_trimmed.is_empty() {
        sections.push(format!(
            "Permanent Creator Rules (NOTES.md):\n{}",
            truncate_chars(notes_trimmed, 2500)
        ));
    }
    if !blacklist_trimmed.is_empty() {
        sections.push(format!(
            "Blacklist / Never Do (blacklist.md):\n{}",
            truncate_chars(blacklist_trimmed, 1500)
        ));
    }

    Some(format!(
        "CREATOR BRAND KIT & PERMANENT RULES (auto-loaded from workspace root — ALWAYS honor these without being reminded; use `save_brand_memory` to persist new creator preferences):\n{}",
        sections.join("\n\n")
    ))
}

/// Resolve the best Python executable:
/// 1. `workers/py/.venv/Scripts/python.exe` (Windows) or `workers/py/.venv/bin/python` (Unix)
/// 2. Scoop shim `%USERPROFILE%\scoop\shims\python.exe` (Windows fallback)
/// 3. `python` (Windows) / `python3` or `python` (Unix)
pub fn resolve_python_bin(harness_root: &Path) -> String {
    let py_venv_win = harness_root
        .join("workers")
        .join("py")
        .join(".venv")
        .join("Scripts")
        .join("python.exe");
    if py_venv_win.is_file() {
        return strip_win_prefix(&py_venv_win);
    }

    let py_venv_unix = harness_root
        .join("workers")
        .join("py")
        .join(".venv")
        .join("bin")
        .join("python");
    if py_venv_unix.is_file() {
        return py_venv_unix.to_string_lossy().into_owned();
    }

    if cfg!(windows) {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let scoop_py = PathBuf::from(&profile)
                .join("scoop")
                .join("shims")
                .join("python.exe");
            if scoop_py.is_file() {
                return scoop_py.to_string_lossy().into_owned();
            }
        }
        "python".to_string()
    } else if which::which("python3").is_ok() {
        "python3".to_string()
    } else {
        "python".to_string()
    }
}

/// Configure Scoop shims PATH and Windows `CREATE_NO_WINDOW` on a spawned command.
pub fn configure_subprocess_env(cmd: &mut Command) {
    if cfg!(windows) {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let cur_path = std::env::var("PATH").unwrap_or_default();
            let scoop_shims = format!(r"{profile}\scoop\shims");
            if !cur_path.contains(&scoop_shims) {
                cmd.env("PATH", format!("{scoop_shims};{cur_path}"));
            }
        }
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
}

/// Parse JSON output from a Python CLI script stdout (trying full stdout first, then last JSON line).
pub fn parse_script_json_stdout(stdout: &str) -> Value {
    let trimmed = stdout.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return val;
    }
    for line in trimmed.lines().rev() {
        let l = line.trim();
        if (l.starts_with('{') && l.ends_with('}')) || (l.starts_with('[') && l.ends_with(']')) {
            if let Ok(val) = serde_json::from_str::<Value>(l) {
                return val;
            }
        }
    }
    json!({ "ok": true, "stdout": trimmed })
}

/// Spawn `workers/py/<script_name>` with `args`, applying venv/Scoop Python resolution + `CREATE_NO_WINDOW`,
/// and parse its JSON stdout.
pub async fn run_python_json_script(
    harness_root: &Path,
    script_name: &str,
    args: &[String],
    cwd: Option<&Path>,
) -> VhResult<Value> {
    let script = harness_root.join("workers").join("py").join(script_name);
    if !script.is_file() {
        return Err(VhError::NotFound(format!(
            "Python worker '{script_name}' not found at {}",
            script.display()
        )));
    }

    let py_bin = resolve_python_bin(harness_root);
    let mut cmd = Command::new(&py_bin);
    cmd.arg(strip_win_prefix(&script)).args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(strip_win_prefix(dir));
    }
    configure_subprocess_env(&mut cmd);

    let output = cmd.output().await.map_err(|e| VhError::Worker {
        provider: script_name.to_string(),
        message: format!("Failed to spawn '{py_bin}' for {script_name}: {e}"),
    })?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        // Workers explain a failure in JSON; stderr also holds progress lines and harmless warnings.
        let told = serde_json::from_str::<Value>(stdout.lines().last().unwrap_or_default())
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from));
        let detail = if let Some(told) = told {
            told
        } else if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("exited with status {}", output.status)
        };
        return Err(VhError::Worker {
            provider: script_name.to_string(),
            message: detail,
        });
    }

    Ok(parse_script_json_stdout(&stdout))
}

/// Skills that drive the workflow rather than define a visual look.
const WORKFLOW_SKILLS: &[&str] = &[
    "ad-maker",
    "zeiko",
    "video-harness",
    "director-storyboard",
    "remotion-hyperframes",
    "viral-script-coach",
    "viral-hooks",
    "repurpose",
    "copy-style",
    "local-enhance",
    "content-machine",
];

/// Every style pack the director can use: `skills/style_catalog.json` plus any other
/// drop-in skills, so the agent always knows the full menu before choosing or mixing.
pub fn build_style_catalog_prompt_block(harness_root: &Path) -> String {
    let catalog: Vec<Value> = fs::read_to_string(harness_root.join("skills").join("style_catalog.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("styles").and_then(|s| s.as_array()).cloned())
        .unwrap_or_default();

    let mut known = std::collections::HashSet::new();
    let mut style_lines = Vec::new();
    for item in &catalog {
        let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let skill = item.get("skill").and_then(Value::as_str).unwrap_or(id);
        known.insert(id.to_ascii_lowercase());
        known.insert(skill.to_ascii_lowercase());
        let name = item.get("name").and_then(Value::as_str).unwrap_or(id);
        let tagline = item.get("tagline").and_then(Value::as_str).unwrap_or_default();
        let formats = item
            .get("formats")
            .and_then(Value::as_array)
            .map(|f| f.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let energy = item.get("energy").and_then(Value::as_str).unwrap_or("standard");
        style_lines.push(format!(
            "  * `{id}` (skill `{skill}`) — {name}: {tagline} [{formats}] energy: {energy}"
        ));
    }

    let mut workflow_lines = Vec::new();
    for sk in discover_skills(harness_root) {
        let lower = sk.name.to_ascii_lowercase();
        if known.contains(&lower) {
            continue;
        }
        let summary = truncate_chars(&sk.summary, 140);
        if WORKFLOW_SKILLS.contains(&lower.as_str()) {
            workflow_lines.push(format!("  * `{}` — {summary}", sk.name));
        } else {
            style_lines.push(format!("  * `{}` (skill `{}`) — {summary}", sk.name, sk.name));
        }
    }

    if style_lines.is_empty() && workflow_lines.is_empty() {
        return String::new();
    }
    let mut out = String::from("STYLE PACKS AVAILABLE (load any with `read_skill`; this is the full list):\n");
    out.push_str(&style_lines.join("\n"));
    if !workflow_lines.is_empty() {
        out.push_str("\nWORKFLOW SKILLS:\n");
        out.push_str(&workflow_lines.join("\n"));
    }
    out
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct WorkspaceSettingsFile {
    /// Off by default: the brand kit (brand.json, NOTES.md, blacklist.md) reaches the AI only if the user opts in.
    #[serde(default)]
    share_brand_kit: bool,
    /// Off by default: the director gets Zeiko, its integrations and the tools editing needs, not every
    /// connector and plugin the user has in Claude Code. Those cost tokens on each step of a run.
    #[serde(default)]
    all_claude_tools: bool,
}

fn workspace_settings(harness_root: &Path) -> WorkspaceSettingsFile {
    fs::read_to_string(harness_root.join("cutroom_settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_workspace_settings(harness_root: &Path, settings: &WorkspaceSettingsFile) -> VhResult<()> {
    let pretty = serde_json::to_string_pretty(settings)?;
    fs::write(harness_root.join("cutroom_settings.json"), format!("{pretty}\n"))?;
    Ok(())
}

/// Whether the director also gets the user's own Claude Code connectors, plugins and full tool set.
pub fn all_claude_tools(harness_root: &Path) -> bool {
    workspace_settings(harness_root).all_claude_tools
}

pub fn set_all_claude_tools(harness_root: &Path, on: bool) -> VhResult<()> {
    save_workspace_settings(harness_root, &WorkspaceSettingsFile { all_claude_tools: on, ..workspace_settings(harness_root) })
}

/// Whether the user lets the director see their brand kit and rules.
pub fn brand_kit_shared(harness_root: &Path) -> bool {
    workspace_settings(harness_root).share_brand_kit
}

pub fn set_brand_kit_shared(harness_root: &Path, shared: bool) -> VhResult<()> {
    save_workspace_settings(harness_root, &WorkspaceSettingsFile { share_brand_kit: shared, ..workspace_settings(harness_root) })
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct WorkspaceFoldersFile {
    #[serde(default)]
    folders: Vec<String>,
}

/// Extra folders (outside the project) the user lets the director read and write, e.g. a client repo.
pub fn read_workspace_folders(harness_root: &Path) -> Vec<String> {
    fs::read_to_string(harness_root.join("workspace_folders.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<WorkspaceFoldersFile>(&s).ok())
        .map(|f| f.folders)
        .unwrap_or_default()
}

/// Replace the folder list. Every entry must be an existing directory; duplicates are dropped.
pub fn save_workspace_folders(harness_root: &Path, folders: &[String]) -> VhResult<Vec<String>> {
    let mut clean: Vec<String> = Vec::new();
    for raw in folders {
        let trimmed = raw.trim().trim_matches('"').trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            continue;
        }
        let path = Path::new(trimmed);
        if !path.is_dir() {
            return Err(VhError::Validation(format!("Folder not found: {trimmed}")));
        }
        let canonical = strip_win_prefix(&fs::canonicalize(path)?);
        if !clean.iter().any(|c| c.eq_ignore_ascii_case(&canonical)) {
            clean.push(canonical);
        }
    }
    let pretty = serde_json::to_string_pretty(&WorkspaceFoldersFile { folders: clean.clone() })?;
    fs::write(harness_root.join("workspace_folders.json"), format!("{pretty}\n"))?;
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zeiko_ws_test_{}_{}",
            tag,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discovers_flat_and_dropin_community_skills() {
        let root = temp_root("skills");
        let skills_dir = root.join("skills");
        fs::create_dir_all(skills_dir.join("carousel-studio").join("scripts")).unwrap();
        fs::create_dir_all(skills_dir.join("carousel-studio").join("assets")).unwrap();
        fs::create_dir_all(skills_dir.join("empty-folder")).unwrap();

        fs::write(
            skills_dir.join("hormozi-viral.md"),
            "# Hormozi Viral\nFast kinetic reels with crisp captions.\n",
        )
        .unwrap();
        fs::write(
            skills_dir.join("carousel-studio").join("SKILL.md"),
            "---\nname: carousel-studio\ndescription: High-converting LinkedIn and IG carousels.\n---\n# Carousel Studio\nBody text.\n",
        )
        .unwrap();

        let list = discover_skills(&root);
        assert_eq!(list.len(), 2);

        let dir_skill = list.iter().find(|s| s.name == "carousel-studio").unwrap();
        assert_eq!(dir_skill.kind, "dir");
        assert!(dir_skill.has_scripts);
        assert!(dir_skill.has_assets);
        assert_eq!(
            dir_skill.summary,
            "High-converting LinkedIn and IG carousels."
        );

        let flat_skill = list.iter().find(|s| s.name == "hormozi-viral").unwrap();
        assert_eq!(flat_skill.kind, "file");
        assert!(!flat_skill.has_scripts);
        assert!(!flat_skill.has_assets);
        assert!(flat_skill.summary.contains("Hormozi Viral"));

        // read_skill_doc supports both formats seamlessly
        let doc_dir = read_skill_doc(&root, "carousel-studio").unwrap();
        assert_eq!(doc_dir.kind, "dir");
        assert!(doc_dir.content.contains("# Carousel Studio"));

        let doc_dir_explicit = read_skill_doc(&root, "carousel-studio/SKILL.md").unwrap();
        assert_eq!(doc_dir_explicit.name, "carousel-studio");

        let doc_flat = read_skill_doc(&root, "hormozi-viral").unwrap();
        assert_eq!(doc_flat.kind, "file");
        assert!(doc_flat.content.contains("Fast kinetic reels"));

        let doc_flat_ext = read_skill_doc(&root, "hormozi-viral.md").unwrap();
        assert_eq!(doc_flat_ext.name, "hormozi-viral");

        assert!(read_skill_doc(&root, "../secret").is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_saves_appends_and_formats_brand_memory() {
        let root = temp_root("brand");

        // Initially empty -> no prompt block
        assert!(build_brand_memory_prompt_block(&root).is_none());

        let saved = save_brand_memory(
            &root,
            &SaveBrandMemoryReq {
                brand: Some(json!({
                    "handle": "@yourhandle",
                    "primary_color": "#00E5A0",
                    "cta": "Link in bio"
                })),
                notes: Some("# Creator Rules\n- Keep intro under 2.5s\n".into()),
                append_note: Some("Never use generic stock handshakes".into()),
                blacklist: Some("- rgb-split spam\n- cheesy robot voices\n".into()),
            },
        )
        .unwrap();

        assert_eq!(saved.brand["handle"], "@yourhandle");
        assert!(saved.notes.contains("- Keep intro under 2.5s"));
        assert!(saved.notes.contains("- Never use generic stock handshakes"));
        assert!(saved.blacklist.contains("rgb-split spam"));

        // Second append adds another bullet cleanly without touching brand or blacklist
        let saved2 = save_brand_memory(
            &root,
            &SaveBrandMemoryReq {
                append_note: Some("- Always show live demo in first 5s".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(saved2.brand["handle"], "@yourhandle");
        assert!(saved2.notes.contains("- Always show live demo in first 5s"));

        let block = build_brand_memory_prompt_block(&root).unwrap();
        assert!(block.contains("CREATOR BRAND KIT & PERMANENT RULES"));
        assert!(block.contains("@yourhandle"));
        assert!(block.contains("Never use generic stock handshakes"));
        assert!(block.contains("rgb-split spam"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_json_from_noisy_python_stdout() {
        let noisy = "Loading Kokoro ONNX weights...\n{\"ok\": true, \"wav\": \"raw/vo_1.wav\"}\n";
        let val = parse_script_json_stdout(noisy);
        assert_eq!(val["ok"], true);
        assert_eq!(val["wav"], "raw/vo_1.wav");
    }
}
