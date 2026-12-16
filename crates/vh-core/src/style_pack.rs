//! "Save as a style": snapshot a finished project's look into a reusable drop-in skill pack
//! (`skills/<slug>/SKILL.md` + copied assets + recipe), and add it to the style gallery.
//! The deterministic part lives here; the director then writes the creative-direction section.

use crate::{VhError, VhResult};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Lowercase, dash-separated identifier ("Barber Launch Ad" -> "barber-launch-ad").
pub fn style_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(48).collect()
}

fn read_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok())
}

/// Copy `src` into `dest_dir`, keeping the file name. Returns the file name when copied.
fn copy_into(src: &Path, dest_dir: &Path) -> Option<String> {
    let name = src.file_name()?.to_string_lossy().into_owned();
    fs::create_dir_all(dest_dir).ok()?;
    fs::copy(src, dest_dir.join(&name)).ok()?;
    Some(name)
}

fn find_with_any_ext(dir: &Path, stem: &str) -> Option<PathBuf> {
    let direct = dir.join(stem);
    if direct.is_file() {
        return Some(direct);
    }
    ["wav", "mp3", "ogg", "m4a"]
        .iter()
        .map(|ext| dir.join(format!("{stem}.{ext}")))
        .find(|p| p.is_file())
}

/// Spoken length of the project in ms, from `words.json` (array or `{ words: [...] }`).
fn spoken_length_ms(project_dir: &Path) -> Option<u64> {
    let words = read_json(&project_dir.join("words.json"))?;
    let arr = words.get("words").and_then(Value::as_array).or_else(|| words.as_array())?;
    arr.iter().filter_map(|w| w.get("end_ms").and_then(Value::as_u64)).max()
}

fn latest_file(dir: &Path, ext: &str) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case(ext)).unwrap_or(false))
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

/// Create `skills/<slug>/` from a project and register it in `skills/style_catalog.json`.
pub fn save_project_as_style(
    project_dir: &Path,
    harness_root: &Path,
    name: &str,
    description: &str,
) -> VhResult<Value> {
    let slug = style_slug(name);
    if slug.len() < 2 {
        return Err(VhError::Validation("Give the style a name with at least two letters or numbers.".into()));
    }
    let skills_dir = harness_root.join("skills");
    let pack_dir = skills_dir.join(&slug);
    let catalog_path = skills_dir.join("style_catalog.json");
    let mut catalog = read_json(&catalog_path).unwrap_or_else(|| json!({ "styles": [] }));
    let taken = pack_dir.exists()
        || skills_dir.join(format!("{slug}.md")).exists()
        || catalog["styles"]
            .as_array()
            .map(|a| a.iter().any(|s| s["id"].as_str() == Some(slug.as_str())))
            .unwrap_or(false);
    if taken {
        return Err(VhError::Validation(format!("A style called '{slug}' already exists. Pick another name.")));
    }

    let plan = read_json(&project_dir.join("edit_plan.json")).unwrap_or_else(|| json!({}));
    let assets_dir = pack_dir.join("assets");
    fs::create_dir_all(&assets_dir)?;

    // Recipe: the exact settings, for the director to reuse or adapt.
    let recipe_dir = pack_dir.join("recipe");
    fs::create_dir_all(&recipe_dir)?;
    let mut recipe_files = Vec::new();
    for f in ["edit_plan.json", "zoom_keyframes.json", "script.md"] {
        if let Some(n) = copy_into(&project_dir.join(f), &recipe_dir) {
            recipe_files.push(format!("recipe/{n}"));
        }
    }

    // Sound: music bed and every sound effect the edit uses.
    let mut asset_lines = Vec::new();
    if let Some(music) = plan["music_file"].as_str().filter(|m| !m.is_empty()) {
        let music_dir = harness_root.join("assets").join("music");
        if let Some(src) = find_with_any_ext(&music_dir, music) {
            if let Some(n) = copy_into(&src, &assets_dir.join("music")) {
                asset_lines.push(format!("- `assets/music/{n}`: music bed (volume {})", plan["music_volume"].as_f64().unwrap_or(0.16)));
            }
        }
    }
    let mut sfx_counts: BTreeMap<String, usize> = BTreeMap::new();
    for cue in plan["sfx_cues"].as_array().into_iter().flatten() {
        if let Some(kind) = cue["kind"].as_str() {
            *sfx_counts.entry(kind.to_string()).or_default() += 1;
        }
    }
    let sfx_dir = harness_root.join("assets").join("sfx");
    for kind in sfx_counts.keys() {
        if let Some(src) = find_with_any_ext(&sfx_dir, kind) {
            if let Some(n) = copy_into(&src, &assets_dir.join("sfx")) {
                asset_lines.push(format!("- `assets/sfx/{n}`"));
            }
        }
    }

    // Motion: every HyperFrames scene becomes a reusable template.
    let mut templates = Vec::new();
    if let Ok(entries) = fs::read_dir(project_dir.join("scenes")) {
        for e in entries.flatten() {
            let index = e.path().join("index.html");
            if index.is_file() {
                let id = e.file_name().to_string_lossy().into_owned();
                let dest = pack_dir.join("templates");
                fs::create_dir_all(&dest)?;
                fs::copy(&index, dest.join(format!("{id}.html")))?;
                templates.push(id);
            }
        }
    }
    templates.sort();

    // Brand assets the project pulled in (logos, colors, screenshots).
    let brand_src = project_dir.join("assets").join("brand");
    if let Ok(entries) = fs::read_dir(&brand_src) {
        for e in entries.flatten().filter(|e| e.path().is_file()) {
            if let Some(n) = copy_into(&e.path(), &assets_dir.join("brand")) {
                asset_lines.push(format!("- `assets/brand/{n}`"));
            }
        }
    }

    // Preview card for the gallery: the latest frame-check sheet of this project.
    let previews_dir = harness_root.join("assets").join("style-previews");
    fs::create_dir_all(&previews_dir)?;
    let preview_rel = latest_file(&project_dir.join("qa"), "png").and_then(|sheet| {
        fs::copy(&sheet, previews_dir.join(format!("{slug}.png"))).ok()?;
        Some(format!("/assets/style-previews/{slug}.png"))
    });

    // Facts about the look, straight from the edit.
    let aspect = plan["aspect_ratio"].as_str().unwrap_or("9:16").to_string();
    let mut fx_counts: BTreeMap<String, usize> = BTreeMap::new();
    for fx in plan["effects"].as_array().into_iter().flatten() {
        if let Some(kind) = fx["kind"].as_str() {
            *fx_counts.entry(kind.to_string()).or_default() += 1;
        }
    }
    let mut layouts: BTreeMap<String, usize> = BTreeMap::new();
    for b in plan["broll_clips"].as_array().into_iter().flatten() {
        *layouts.entry(b["layout"].as_str().unwrap_or("fullscreen").to_string()).or_default() += 1;
    }
    let zooms = read_json(&project_dir.join("zoom_keyframes.json"))
        .and_then(|z| z["keyframes"].as_array().cloned())
        .unwrap_or_default();
    let avg_zoom = if zooms.is_empty() {
        None
    } else {
        Some(zooms.iter().filter_map(|k| k["scale"].as_f64()).sum::<f64>() / zooms.len() as f64)
    };
    let minutes = spoken_length_ms(project_dir).map(|ms| (ms as f64 / 60_000.0).max(0.1));
    let per_min = |n: usize| minutes.map(|m| format!(" (about {:.1} per minute)", n as f64 / m)).unwrap_or_default();
    let list = |m: &BTreeMap<String, usize>| {
        if m.is_empty() {
            "none".to_string()
        } else {
            m.iter().map(|(k, v)| format!("`{k}` ×{v}")).collect::<Vec<_>>().join(", ")
        }
    };
    let overlays = plan["motion_overlays"].as_array().map(|a| a.len()).unwrap_or(0);
    let fx_total: usize = fx_counts.values().sum();
    let sfx_total: usize = sfx_counts.values().sum();
    let project_name = project_dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let desc = description.trim();

    let skill_md = format!(
        "---\nname: {slug}\ndescription: {summary}\n---\n\n# {title}\n\n{desc_block}\
         Saved from the project `{project_name}`. Use this pack when the user picks this style, and copy its look onto new footage: same pacing, captions, motion and sound, adapted to the new content.\n\n\
         ## Creative direction\n\n\
         _The director fills this section in by studying the original project: hook, pacing, caption treatment, motion language, color, typography, sound, and what to avoid._\n\n\
         ## Recipe (from the original edit)\n\n\
         - Format: {aspect}\n\
         - Captions: `{captions}`{burn}\n\
         - Color: `{grade}`\n\
         - Framing: fit `{fit}`, scale {scale}\n\
         - Effects: {fx_list}{fx_rate}\n\
         - Sound effects: {sfx_list}{sfx_rate}\n\
         - B-roll layouts: {layout_list}\n\
         - Motion overlays: {overlays}\n\
         - Zooms: {zoom_count}{zoom_avg}\n\
         - Exact settings: {recipe}. Pass them to `render_composite` as overrides (with new timings) rather than overwriting the user's edit plan.\n\n\
         ## Assets in this pack\n\n{assets}\n\n\
         ## Motion templates\n\n{templates}\n",
        summary = if desc.is_empty() { format!("Reusable style saved from {project_name}") } else { desc.replace('\n', " ") },
        title = name.trim(),
        desc_block = if desc.is_empty() { String::new() } else { format!("{desc}\n\n") },
        captions = plan["caption_style"].as_str().unwrap_or("hormozi-pop"),
        burn = if plan["burn_subtitles"].as_bool() == Some(false) { " (captions were off)" } else { "" },
        grade = plan["color_grade"].as_str().unwrap_or("none"),
        fit = plan["frame_fit"].as_str().unwrap_or("fill"),
        scale = plan["frame_scale"].as_f64().unwrap_or(1.0),
        fx_list = list(&fx_counts),
        fx_rate = per_min(fx_total),
        sfx_list = list(&sfx_counts),
        sfx_rate = per_min(sfx_total),
        layout_list = list(&layouts),
        zoom_count = zooms.len(),
        zoom_avg = avg_zoom.map(|a| format!(", average {a:.2}×")).unwrap_or_default(),
        recipe = if recipe_files.is_empty() { "none saved".to_string() } else { recipe_files.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ") },
        assets = if asset_lines.is_empty() { "None copied.".to_string() } else { asset_lines.join("\n") },
        templates = if templates.is_empty() {
            "None.".to_string()
        } else {
            templates.iter().map(|t| format!("- `templates/{t}.html` (HyperFrames scene; copy into the new project's `scenes/` and edit the text, then render)")).collect::<Vec<_>>().join("\n")
        },
    );
    fs::write(pack_dir.join("SKILL.md"), skill_md)?;

    let entry = json!({
        "id": slug,
        "name": name.trim(),
        "tagline": if desc.is_empty() { format!("Saved from {project_name}") } else { desc.to_string() },
        "skill": slug,
        "category": "custom",
        "formats": [aspect],
        "palette": ["#111114", "#EDEDF0", "#8B8EF9", "#4ADE80"],
        "preview_image": preview_rel,
        "badge": "Yours",
        "custom": true,
        "source_project": project_name,
        "prompt_hint": format!("Use the {slug} skill (load via read_skill) and apply its look to this project."),
    });
    match catalog["styles"].as_array_mut() {
        Some(styles) => styles.push(entry.clone()),
        None => catalog["styles"] = json!([entry.clone()]),
    }
    fs::write(&catalog_path, format!("{}\n", serde_json::to_string_pretty(&catalog)?))?;

    Ok(json!({
        "ok": true,
        "id": slug,
        "skill_dir": crate::workspace::strip_win_prefix(&pack_dir),
        "templates": templates.len(),
        "preview_image": preview_rel,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_project_into_a_skill_pack() {
        let root = std::env::temp_dir().join(format!("vh-style-pack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let proj = root.join("projects").join("demo");
        fs::create_dir_all(proj.join("scenes").join("s01_hook")).unwrap();
        fs::create_dir_all(proj.join("qa")).unwrap();
        fs::create_dir_all(root.join("assets").join("sfx")).unwrap();
        fs::create_dir_all(root.join("skills")).unwrap();
        fs::write(root.join("assets").join("sfx").join("whoosh_real.wav"), b"RIFF").unwrap();
        fs::write(proj.join("scenes").join("s01_hook").join("index.html"), "<html></html>").unwrap();
        fs::write(proj.join("qa").join("contact_demo.png"), b"PNG").unwrap();
        fs::write(
            proj.join("edit_plan.json"),
            r#"{"aspect_ratio":"9:16","caption_style":"minimal-clean","color_grade":"warm",
                "effects":[{"kind":"flash","at_ms":100},{"kind":"flash","at_ms":900}],
                "sfx_cues":[{"kind":"whoosh_real","at_ms":100}],"broll_clips":[{"layout":"split-top"}]}"#,
        )
        .unwrap();
        fs::write(proj.join("words.json"), r#"{"words":[{"end_ms":60000}]}"#).unwrap();

        let res = save_project_as_style(&proj, &root, "Warm Minimal Ad", "Calm, warm and minimal.").unwrap();
        assert_eq!(res["id"], "warm-minimal-ad");
        let md = fs::read_to_string(root.join("skills/warm-minimal-ad/SKILL.md")).unwrap();
        assert!(md.contains("`flash` ×2 (about 2.0 per minute)"));
        assert!(md.contains("templates/s01_hook.html"));
        assert!(root.join("skills/warm-minimal-ad/assets/sfx/whoosh_real.wav").is_file());
        assert!(root.join("skills/warm-minimal-ad/recipe/edit_plan.json").is_file());
        assert!(root.join("assets/style-previews/warm-minimal-ad.png").is_file());
        let catalog = read_json(&root.join("skills/style_catalog.json")).unwrap();
        assert_eq!(catalog["styles"][0]["badge"], "Yours");

        // Same name again is refused instead of overwriting the user's pack.
        assert!(save_project_as_style(&proj, &root, "Warm minimal ad", "").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
