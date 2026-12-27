//! Ripple editing on the output timeline, the way an NLE does it: remove a range of the finished
//! video and pull everything after it earlier by the same amount.
//!
//! It works on any A-roll (camera footage, a generated motion-graphics video, an A-roll baked by a
//! script) with or without a transcript, because it never looks at words:
//! - the removed picture is stored as source-time ranges in `edit_plan.cuts`, so it survives later
//!   re-cuts (fillers, pacing) and a renamed or re-transcribed take still lines up;
//! - every timed item (B-roll, overlays and type cards, SFX, FX, zooms, caption mutes) is shifted,
//!   trimmed or dropped by plain interval arithmetic on output time.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::compositor::{KeepSegment, MasterRenderRequest};
use crate::transcript::Transcript;
use crate::zoom::{ZoomKeyframe, ZoomPlan};
use crate::{VhError, VhResult};

/// A range of the A-roll source (source time, ms) left out of the edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCut {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Items shorter than this after a ripple are dropped rather than left as a flash.
pub const MIN_ITEM_MS: u64 = 150;
/// A ripple edge this close to an existing cut snaps onto it, so no one-frame sliver is left.
pub const SNAP_MS: u64 = 40;

/// Sorted, merged, non-empty cuts.
pub fn normalize_cuts(cuts: &[SourceCut]) -> Vec<SourceCut> {
    let mut v: Vec<SourceCut> = cuts.iter().copied().filter(|c| c.end_ms > c.start_ms).collect();
    v.sort_by_key(|c| (c.start_ms, c.end_ms));
    let mut out: Vec<SourceCut> = Vec::with_capacity(v.len());
    for c in v {
        match out.last_mut() {
            Some(last) if c.start_ms <= last.end_ms => last.end_ms = last.end_ms.max(c.end_ms),
            _ => out.push(c),
        }
    }
    out
}

/// Keep-segments with the cut ranges taken out.
pub fn subtract_cuts(segments: &[KeepSegment], cuts: &[SourceCut]) -> Vec<KeepSegment> {
    let cuts = normalize_cuts(cuts);
    let mut out = Vec::with_capacity(segments.len() + cuts.len());
    for seg in segments {
        let mut cur = seg.start_ms;
        for c in &cuts {
            if c.end_ms <= cur || c.start_ms >= seg.end_ms {
                continue;
            }
            if c.start_ms > cur {
                out.push(KeepSegment { start_ms: cur, end_ms: c.start_ms });
            }
            cur = cur.max(c.end_ms);
            if cur >= seg.end_ms {
                break;
            }
        }
        if cur < seg.end_ms {
            out.push(KeepSegment { start_ms: cur, end_ms: seg.end_ms });
        }
    }
    out
}

/// Words laid onto the output timeline of `segments` (source time -> output time). A word is kept
/// when it starts inside a kept segment; `skip_cut_words` leaves out words flagged `cut`.
pub fn remap_transcript(transcript: &Transcript, segments: &[KeepSegment], skip_cut_words: bool) -> Transcript {
    let mut words = Vec::new();
    let mut cursor = 0u64;
    for seg in segments {
        for w in &transcript.words {
            if skip_cut_words && w.cut {
                continue;
            }
            if w.start_ms >= seg.start_ms && w.start_ms < seg.end_ms.max(seg.start_ms + 1) {
                let rel_start = w.start_ms - seg.start_ms;
                let rel_end = w.end_ms.saturating_sub(seg.start_ms);
                let mut nw = w.clone();
                nw.start_ms = cursor + rel_start;
                nw.end_ms = cursor + rel_end.max(rel_start + 50);
                words.push(nw);
            }
        }
        cursor += seg.end_ms.saturating_sub(seg.start_ms);
    }
    Transcript {
        source_media: transcript.source_media.clone(),
        provider: transcript.provider.clone(),
        language: transcript.language.clone(),
        duration_ms: cursor,
        words,
        silences: vec![],
    }
}

/// Total output length of a set of keep-segments.
pub fn timeline_ms(segments: &[KeepSegment]) -> u64 {
    segments.iter().map(|s| s.end_ms.saturating_sub(s.start_ms)).sum()
}

/// The edit's output timeline: which source ranges play, in order, and the transcript laid onto
/// them. Word cuts and pacing come first (when there is a transcript), then `plan.cuts`.
/// An empty segment list means "the whole source, untouched".
/// `source_ms` is the source length; it is only needed when there are cuts and nothing else
/// trimmed the source.
pub fn output_timeline(
    transcript: Option<&Transcript>,
    plan: &MasterRenderRequest,
    source_ms: u64,
) -> (Vec<KeepSegment>, Option<Transcript>) {
    let (segments, eff) = match (plan.trim_cuts, transcript) {
        (true, Some(t)) if !t.words.is_empty() => {
            let (gap, pad) = plan.silence_policy();
            let has_cuts = t.words.iter().any(|w| w.cut);
            let (segs, remapped) = crate::compositor::compute_keep_segments_and_remap(t, gap, pad);
            if has_cuts || segs.len() > 1 {
                (segs, Some(remapped))
            } else {
                (vec![], Some(t.clone()))
            }
        }
        (_, Some(t)) => (vec![], Some(t.clone())),
        _ => (vec![], None),
    };
    let cuts = normalize_cuts(&plan.cuts);
    if cuts.is_empty() {
        return (segments, eff);
    }
    let base = if segments.is_empty() {
        let words_end = transcript.and_then(|t| t.words.iter().map(|w| w.end_ms).max()).unwrap_or(0);
        let len = source_ms.max(words_end).max(cuts.last().map(|c| c.end_ms).unwrap_or(0));
        vec![KeepSegment { start_ms: 0, end_ms: len }]
    } else {
        segments
    };
    let kept = subtract_cuts(&base, &cuts);
    let eff = transcript.map(|t| remap_transcript(t, &kept, plan.trim_cuts));
    (kept, eff)
}

/// Map an output-time range onto the source ranges that play there. Edges within `SNAP_MS` of a
/// join or of either end snap onto it. Returns the source ranges and the snapped output range.
pub fn map_output_range(segments: &[KeepSegment], start_ms: u64, end_ms: u64) -> (Vec<SourceCut>, u64, u64) {
    let total = timeline_ms(segments);
    // Output-time joins, including both ends.
    let mut joins = vec![0u64];
    let mut acc = 0u64;
    for s in segments {
        acc += s.end_ms.saturating_sub(s.start_ms);
        joins.push(acc);
    }
    let snap = |t: u64| -> u64 {
        joins
            .iter()
            .copied()
            .find(|j| j.abs_diff(t) <= SNAP_MS)
            .unwrap_or(t)
    };
    let a = snap(start_ms.min(total));
    let b = snap(end_ms.min(total));
    let mut out = Vec::new();
    if b <= a {
        return (out, a, a);
    }
    let mut cursor = 0u64;
    for s in segments {
        let len = s.end_ms.saturating_sub(s.start_ms);
        let (o0, o1) = (cursor, cursor + len);
        let lo = a.max(o0);
        let hi = b.min(o1);
        if hi > lo {
            out.push(SourceCut { start_ms: s.start_ms + (lo - o0), end_ms: s.start_ms + (hi - o0) });
        }
        cursor = o1;
    }
    (normalize_cuts(&out), a, b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Kept,
    Moved,
    Trimmed,
    Removed,
}

/// Where an output-time span `[s, e)` ends up once `[a, b)` is rippled out.
pub fn ripple_span(s: u64, e: u64, a: u64, b: u64) -> (Fate, u64, u64) {
    let d = b.saturating_sub(a);
    if d == 0 || e <= a {
        return (Fate::Kept, s, e);
    }
    if s >= b {
        return (Fate::Moved, s - d, e - d);
    }
    let ns = s.min(a);
    let ne = if e > b { e - d } else { a };
    if ne < ns + MIN_ITEM_MS {
        return (Fate::Removed, ns, ne);
    }
    (Fate::Trimmed, ns, ne)
}

/// Where an output-time point ends up: `None` when it falls inside the removed range.
pub fn ripple_point(t: u64, a: u64, b: u64) -> Option<(Fate, u64)> {
    if t < a || b <= a {
        Some((Fate::Kept, t))
    } else if t >= b {
        Some((Fate::Moved, t - (b - a)))
    } else {
        None
    }
}

/// What a ripple did to the timed items.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RippleReport {
    pub moved: Vec<String>,
    pub trimmed: Vec<String>,
    pub removed: Vec<String>,
    /// Items cut through by the ripple that may want a look: an overlay or B-roll now ends early
    /// or plays across the join.
    pub check: Vec<String>,
}

fn ms(t: u64) -> String {
    format!("{:.2}s", t as f64 / 1000.0)
}

/// Shift, trim or drop every timed item of `plan` (and `zooms`) for removing output `[a, b)`.
/// Music is a bed and keeps playing; it is not touched.
pub fn ripple_items(plan: &mut MasterRenderRequest, zooms: &mut Vec<ZoomKeyframe>, a: u64, b: u64) -> RippleReport {
    let mut r = RippleReport::default();
    if b <= a {
        return r;
    }
    fn note(fate: Fate, label: String, r: &mut RippleReport) {
        match fate {
            Fate::Kept => {}
            Fate::Moved => r.moved.push(label),
            Fate::Trimmed => r.trimmed.push(label),
            Fate::Removed => r.removed.push(label),
        }
    }

    plan.broll_clips.retain_mut(|c| {
        let (fate, s, e) = ripple_span(c.start_ms, c.end_ms, a, b);
        let label = format!("B-roll {} ({}-{})", c.file, ms(c.start_ms), ms(c.end_ms));
        if fate == Fate::Trimmed {
            r.check.push(format!("{label} now {}-{}: it plays from its first frame, so check it still matches", ms(s), ms(e)));
        }
        note(fate, label, &mut r);
        c.start_ms = s;
        c.end_ms = e;
        fate != Fate::Removed
    });

    plan.motion_overlays.retain_mut(|o| {
        let (fate, s, e) = ripple_span(o.start_ms, o.end_ms, a, b);
        let label = format!("overlay {} ({}-{})", o.clip_path, ms(o.start_ms), ms(o.end_ms));
        if fate == Fate::Trimmed {
            r.check.push(format!(
                "{label} now {}-{}: its clip plays from the start and gets cut off at the end; re-render it to the new length if it must finish (a card cut behind the speaker no longer matches the picture across the join)",
                ms(s),
                ms(e)
            ));
        }
        note(fate, label, &mut r);
        o.start_ms = s;
        o.end_ms = e;
        fate != Fate::Removed
    });

    plan.caption_suppress_ranges.retain_mut(|c| {
        let (fate, s, e) = ripple_span(c.start_ms, c.end_ms, a, b);
        c.start_ms = s;
        c.end_ms = e;
        fate != Fate::Removed
    });

    plan.sfx_cues.retain_mut(|c| match ripple_point(c.at_ms, a, b) {
        Some((fate, t)) => {
            note(fate, format!("SFX {} at {}", c.kind, ms(c.at_ms)), &mut r);
            c.at_ms = t;
            true
        }
        None => {
            r.removed.push(format!("SFX {} at {}", c.kind, ms(c.at_ms)));
            false
        }
    });

    plan.effects.retain_mut(|fx| match ripple_point(fx.at_ms, a, b) {
        Some((fate, t)) => {
            note(fate, format!("effect {} at {}", fx.kind, ms(fx.at_ms)), &mut r);
            fx.at_ms = t;
            true
        }
        None => {
            r.removed.push(format!("effect {} at {}", fx.kind, ms(fx.at_ms)));
            false
        }
    });

    zooms.retain_mut(|z| {
        let (fate, s, e) = ripple_span(z.start_ms, z.end_ms, a, b);
        let label = format!(
            "zoom {}x{} ({}-{})",
            z.scale,
            z.label.as_deref().map(|l| format!(" \"{l}\"")).unwrap_or_default(),
            ms(z.start_ms),
            ms(z.end_ms)
        );
        note(fate, label, &mut r);
        z.start_ms = s;
        z.end_ms = e;
        fate != Fate::Removed
    });

    r
}

/// Write `versions/edit_plan_vN.json` (the format `list_edit_versions` / `restore_edit_version`
/// read). Captures the full edit checkpoint: `edit_plan.json`, `zoom_keyframes.json`, and cut word IDs
/// from `words.json` so any restore brings back the exact complete state atomically.
pub fn snapshot_version(project_dir: &Path, plan: &MasterRenderRequest, note: Option<&str>, zooms: Option<&ZoomPlan>) -> VhResult<String> {
    let ver_dir = project_dir.join("versions");
    fs::create_dir_all(&ver_dir)?;
    let max_n = fs::read_dir(&ver_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("edit_plan_v")?.strip_suffix(".json")?.parse::<u64>().ok()
        })
        .max()
        .unwrap_or(0);
    let ver_id = format!("v{}", max_n + 1);
    let saved_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let loaded_zooms = if zooms.is_none() {
        ZoomPlan::load(&project_dir.join("zoom_keyframes.json")).ok()
    } else {
        None
    };
    let effective_zooms = zooms.or(loaded_zooms.as_ref());
    let cut_word_ids: Option<Vec<String>> = fs::read_to_string(project_dir.join("words.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Transcript>(&raw).ok())
        .map(|t| t.words.into_iter().filter(|w| w.cut).map(|w| w.id).collect());

    let mut payload = json!({
        "version": ver_id,
        "saved_at_unix": saved_at,
        "note": note.unwrap_or(""),
        "edit_plan": plan
    });
    if let Some(z) = effective_zooms {
        payload["zoom_keyframes"] = serde_json::to_value(z)?;
    }
    if let Some(cuts) = cut_word_ids {
        payload["cut_word_ids"] = serde_json::to_value(cuts)?;
    }
    fs::write(ver_dir.join(format!("edit_plan_{ver_id}.json")), serde_json::to_string_pretty(&payload)?)?;
    Ok(ver_id)
}

/// Tag the newest version snapshot with the rendered MP4 filename it produced (for A/B compare & history).
pub fn attach_render_to_latest_version(project_dir: &Path, render_filename: &str) {
    let ver_dir = project_dir.join("versions");
    let Some((_n, latest_path)) = fs::read_dir(&ver_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?.to_string();
            let n = name.strip_prefix("edit_plan_v")?.strip_suffix(".json")?.parse::<u64>().ok()?;
            Some((n, p))
        })
        .max_by_key(|(n, _)| *n)
    else {
        return;
    };
    if let Ok(raw) = fs::read_to_string(&latest_path) {
        if let Ok(mut val) = serde_json::from_str::<Value>(&raw) {
            val["render_file"] = json!(render_filename);
            if let Ok(out) = serde_json::to_string_pretty(&val) {
                let _ = fs::write(&latest_path, out);
            }
        }
    }
}

/// Restore `versions/edit_plan_<ver>.json` (plan, zoom keyframes, and cut word flags). The
/// current state is snapshotted first so a restore can itself be undone.
pub fn restore_version(project_dir: &Path, ver: &str) -> VhResult<MasterRenderRequest> {
    let safe: String = ver.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    let path = project_dir.join("versions").join(format!("edit_plan_{safe}.json"));
    if !path.exists() {
        return Err(VhError::NotFound(format!("Edit plan version '{safe}' not found")));
    }
    let parsed: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
    let plan: MasterRenderRequest = serde_json::from_value(parsed.get("edit_plan").cloned().unwrap_or(parsed.clone()))?;
    let zoom_path = project_dir.join("zoom_keyframes.json");
    if let Some(cur) = MasterRenderRequest::load_edit_plan(project_dir) {
        let cur_zooms = ZoomPlan::load(&zoom_path).ok();
        let _ = snapshot_version(project_dir, &cur, Some("pre-restore backup"), cur_zooms.as_ref());
    }
    plan.save_edit_plan(project_dir)?;
    if let Some(z) = parsed.get("zoom_keyframes").filter(|z| !z.is_null()) {
        let z: ZoomPlan = serde_json::from_value(z.clone())?;
        z.save(&zoom_path)?;
    }
    if let Some(cut_arr) = parsed.get("cut_word_ids").and_then(|v| v.as_array()) {
        let cut_set: std::collections::HashSet<&str> =
            cut_arr.iter().filter_map(|v| v.as_str()).collect();
        let words_path = project_dir.join("words.json");
        if let Ok(raw) = fs::read_to_string(&words_path) {
            if let Ok(mut t) = serde_json::from_str::<Transcript>(&raw) {
                for w in &mut t.words {
                    w.cut = cut_set.contains(w.id.as_str());
                }
                let _ = fs::write(&words_path, serde_json::to_string_pretty(&t)?);
            }
        }
    }
    Ok(plan)
}

/// Ripple-delete output-time `ranges` from the project's edit: the picture there is left out
/// (`edit_plan.cuts`) and everything after each range moves earlier by its length. Works on any
/// A-roll, with or without a transcript. `dry_run` reports without saving. The plan and zooms as
/// they were are kept as a version, returned as `undo`.
pub fn ripple_cut_project(
    project_dir: &Path,
    transcript: Option<&Transcript>,
    source_ms: u64,
    ranges: &[(u64, u64)],
    dry_run: bool,
) -> VhResult<Value> {
    let mut plan = MasterRenderRequest::load_edit_plan(project_dir)
        .ok_or_else(|| VhError::NotFound("ripple_cut needs an edit_plan.json: save_edit_plan first".into()))?;
    let zoom_path = project_dir.join("zoom_keyframes.json");
    let zoom_plan = ZoomPlan::load(&zoom_path).unwrap_or_default();
    let zooms_apply = zoom_plan.source_file.is_empty() || zoom_plan.source_file == plan.source_file;
    let mut zooms = if zooms_apply { zoom_plan.keyframes.clone() } else { vec![] };
    let before_plan = plan.clone();

    // Merge overlapping ranges (all in the edit's current output time), then work from the last
    // one back so earlier ranges keep their coordinates.
    let mut merged: Vec<(u64, u64)> = ranges.iter().copied().filter(|(a, b)| b > a).collect();
    if merged.is_empty() {
        return Err(VhError::Validation("ripple_cut needs { start_ms, end_ms } (output time, end > start) or ranges: [...]".into()));
    }
    merged.sort_unstable();
    let mut ordered: Vec<(u64, u64)> = Vec::new();
    for (a, b) in merged {
        match ordered.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => ordered.push((a, b)),
        }
    }

    let full_ms = |plan: &MasterRenderRequest| -> (Vec<KeepSegment>, u64) {
        let (segs, eff) = output_timeline(transcript, plan, source_ms);
        let segs = if segs.is_empty() {
            let len = source_ms.max(eff.as_ref().map(|t| t.duration_ms).unwrap_or(0));
            vec![KeepSegment { start_ms: 0, end_ms: len }]
        } else {
            segs
        };
        let total = timeline_ms(&segs);
        (segs, total)
    };
    let (_, before_ms) = full_ms(&plan);

    let mut edits: Vec<Value> = Vec::new();
    let mut done: Vec<(u64, u64)> = Vec::new();
    let mut check: Vec<String> = Vec::new();
    for &(start, end) in ordered.iter().rev() {
        let (segs, total) = full_ms(&plan);
        let (cuts, a, b) = map_output_range(&segs, start, end);
        if cuts.is_empty() {
            edits.push(json!({ "start_ms": start, "end_ms": end, "skipped": format!("nothing plays there (the edit is {:.2}s long)", total as f64 / 1000.0) }));
            continue;
        }
        if a == 0 && b >= total {
            return Err(VhError::Validation("That range is the whole video: nothing would be left".into()));
        }
        plan.cuts.extend(cuts.iter().copied());
        plan.cuts = normalize_cuts(&plan.cuts);
        let report = ripple_items(&mut plan, &mut zooms, a, b);
        check.extend(report.check.iter().cloned());
        edits.push(json!({
            "removed": { "start_ms": a, "end_ms": b, "ms": b - a },
            "source_cuts": cuts,
            "moved_items": report.moved.len(),
            "trimmed_items": report.trimmed,
            "removed_items": report.removed,
        }));
        done.push((a, b));
    }
    edits.reverse();
    let (_, after_ms) = full_ms(&plan);

    // Where each join lands on the final timeline (earlier ripples pull later joins in).
    let mut joins: Vec<u64> = done
        .iter()
        .map(|&(a, _)| a - done.iter().filter(|&&(a2, _)| a2 < a).map(|&(a2, b2)| b2 - a2).sum::<u64>())
        .collect();
    joins.sort_unstable();
    let mut look_at: Vec<u64> = Vec::new();
    for j in &joins {
        look_at.push(j.saturating_sub(700));
        look_at.push((j + 300).min(after_ms.saturating_sub(1)));
    }
    look_at.sort_unstable();
    look_at.dedup();
    look_at.truncate(9);

    let mut out = json!({
        "dry_run": dry_run,
        "before_ms": before_ms,
        "after_ms": after_ms,
        "edits": edits,
        "joins_ms": joins,
        "cuts": plan.cuts,
        "notes": [
            "Everything after each range moved with its picture: overlays and type cards keep their rendered files, captions follow the words, the music bed plays on through the join.",
        ],
        "next": { "op": "preview_frames", "args": { "times_ms": look_at } },
    });
    if !check.is_empty() {
        out["check"] = json!(check);
    }
    if done.is_empty() || dry_run {
        return Ok(out);
    }

    let undo = snapshot_version(
        project_dir,
        &before_plan,
        Some("before ripple_cut"),
        zoom_path.exists().then_some(&zoom_plan),
    )?;
    plan.save_edit_plan(project_dir)?;
    if zooms_apply && zoom_path.exists() {
        ZoomPlan { source_file: zoom_plan.source_file.clone(), keyframes: zooms }.save(&zoom_path)?;
    }
    // Overlays moved together with the cut, so they are in step with it.
    crate::compositor::record_picture_lock(project_dir, transcript, &plan);
    out["undo"] = json!({ "op": "restore_edit_version", "args": { "version": undo } });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compositor::{BrollPlacement, CaptionSuppressRange, MotionOverlayPlacement, SfxPlacement, VisualEffectPlacement};
    use crate::transcript::WordToken;

    fn seg(a: u64, b: u64) -> KeepSegment {
        KeepSegment { start_ms: a, end_ms: b }
    }

    fn plan(source: &str) -> MasterRenderRequest {
        serde_json::from_value(serde_json::json!({ "source_file": source })).unwrap()
    }

    fn word(id: &str, text: &str, s: u64, e: u64) -> WordToken {
        WordToken {
            id: id.into(),
            text: text.into(),
            start_ms: s,
            end_ms: e,
            confidence: 1.0,
            speaker: None,
            is_filler: false,
            cut: false,
        }
    }

    #[test]
    fn subtracting_cuts_splits_and_drops_segments() {
        let segs = vec![seg(0, 4000), seg(5000, 9000)];
        let cuts = [SourceCut { start_ms: 1000, end_ms: 2000 }, SourceCut { start_ms: 3500, end_ms: 6000 }];
        let out = subtract_cuts(&segs, &cuts);
        let pairs: Vec<(u64, u64)> = out.iter().map(|s| (s.start_ms, s.end_ms)).collect();
        assert_eq!(pairs, vec![(0, 1000), (2000, 3500), (6000, 9000)]);
        assert_eq!(timeline_ms(&out), 1000 + 1500 + 3000);
    }

    #[test]
    fn output_range_maps_across_an_existing_join() {
        // Output 0-4000 is source 0-4000, output 4000-8000 is source 5000-9000.
        let segs = vec![seg(0, 4000), seg(5000, 9000)];
        let (cuts, a, b) = map_output_range(&segs, 3000, 5000);
        assert_eq!((a, b), (3000, 5000));
        assert_eq!(cuts, vec![SourceCut { start_ms: 3000, end_ms: 4000 }, SourceCut { start_ms: 5000, end_ms: 6000 }]);
        let after = subtract_cuts(&segs, &cuts);
        assert_eq!(timeline_ms(&segs) - timeline_ms(&after), b - a);
    }

    #[test]
    fn edges_near_a_join_snap_onto_it() {
        let segs = vec![seg(0, 4000), seg(5000, 9000)];
        let (cuts, a, b) = map_output_range(&segs, 3975, 6000);
        assert_eq!((a, b), (4000, 6000));
        assert_eq!(cuts, vec![SourceCut { start_ms: 5000, end_ms: 7000 }]);
        // Past the end clamps to the end.
        let (_, a, b) = map_output_range(&segs, 7000, 99_000);
        assert_eq!((a, b), (7000, 8000));
    }

    #[test]
    fn spans_and_points_ripple_like_an_nle() {
        // Remove 4000-6000.
        assert_eq!(ripple_span(1000, 3000, 4000, 6000), (Fate::Kept, 1000, 3000));
        assert_eq!(ripple_span(7000, 9000, 4000, 6000), (Fate::Moved, 5000, 7000));
        assert_eq!(ripple_span(4500, 5500, 4000, 6000).0, Fate::Removed);
        assert_eq!(ripple_span(3000, 5000, 4000, 6000), (Fate::Trimmed, 3000, 4000));
        assert_eq!(ripple_span(5000, 8000, 4000, 6000), (Fate::Trimmed, 4000, 6000));
        assert_eq!(ripple_span(3000, 8000, 4000, 6000), (Fate::Trimmed, 3000, 6000));
        // A sliver left behind is dropped.
        assert_eq!(ripple_span(3950, 5000, 4000, 6000).0, Fate::Removed);
        assert_eq!(ripple_point(3999, 4000, 6000), Some((Fate::Kept, 3999)));
        assert_eq!(ripple_point(4000, 4000, 6000), None);
        assert_eq!(ripple_point(6000, 4000, 6000), Some((Fate::Moved, 4000)));
    }

    #[test]
    fn ripple_moves_every_kind_of_item() {
        let mut p = plan("aroll.mp4");
        p.broll_clips.push(serde_json::from_value::<BrollPlacement>(serde_json::json!({"file":"raw/b.mp4","start_ms":7000,"end_ms":9000})).unwrap());
        p.broll_clips.push(serde_json::from_value::<BrollPlacement>(serde_json::json!({"file":"raw/c.mp4","start_ms":4200,"end_ms":5800})).unwrap());
        p.motion_overlays.push(MotionOverlayPlacement { clip_path: "scenes/card.mov".into(), start_ms: 6500, end_ms: 8000 });
        p.motion_overlays.push(MotionOverlayPlacement { clip_path: "scenes/span.mov".into(), start_ms: 3000, end_ms: 7000 });
        p.caption_suppress_ranges.push(CaptionSuppressRange { start_ms: 6500, end_ms: 8000 });
        p.sfx_cues.push(SfxPlacement { kind: "whoosh".into(), at_ms: 5000, volume: None });
        p.sfx_cues.push(SfxPlacement { kind: "pop".into(), at_ms: 6500, volume: None });
        p.effects.push(VisualEffectPlacement { kind: "flash".into(), at_ms: 1000, duration_ms: 160 });
        let mut zooms = vec![ZoomKeyframe {
            start_ms: 8000,
            end_ms: 10_000,
            cx: 0.5,
            cy: 0.4,
            scale: 1.2,
            easing: "ease-in-out".into(),
            label: None,
        }];
        let r = ripple_items(&mut p, &mut zooms, 4000, 6000);
        assert_eq!(p.broll_clips.len(), 1);
        assert_eq!((p.broll_clips[0].start_ms, p.broll_clips[0].end_ms), (5000, 7000));
        assert_eq!((p.motion_overlays[0].start_ms, p.motion_overlays[0].end_ms), (4500, 6000));
        assert_eq!((p.motion_overlays[1].start_ms, p.motion_overlays[1].end_ms), (3000, 5000));
        // Caption mutes move with the card they belong to.
        assert_eq!((p.caption_suppress_ranges[0].start_ms, p.caption_suppress_ranges[0].end_ms), (4500, 6000));
        assert_eq!(p.sfx_cues.len(), 1);
        assert_eq!(p.sfx_cues[0].at_ms, 4500);
        assert_eq!(p.effects[0].at_ms, 1000);
        assert_eq!((zooms[0].start_ms, zooms[0].end_ms), (6000, 8000));
        assert_eq!(r.removed.len(), 2); // c.mp4 and the whoosh
        assert_eq!(r.trimmed.len(), 1); // span.mov
        assert_eq!(r.check.len(), 1);
    }

    #[test]
    fn cuts_work_without_a_transcript() {
        // A generated motion-graphics A-roll: no words at all.
        let mut p = plan("motion.mp4");
        p.cuts.push(SourceCut { start_ms: 2000, end_ms: 3000 });
        let (segs, t) = output_timeline(None, &p, 10_000);
        assert!(t.is_none());
        let pairs: Vec<(u64, u64)> = segs.iter().map(|s| (s.start_ms, s.end_ms)).collect();
        assert_eq!(pairs, vec![(0, 2000), (3000, 10_000)]);
        // No cuts: the whole source plays untouched.
        p.cuts.clear();
        assert!(output_timeline(None, &p, 10_000).0.is_empty());
    }

    #[test]
    fn project_ripple_saves_cuts_moves_zooms_and_undoes() {
        let dir = std::env::temp_dir().join(format!("vh_ripple_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut p = plan("motion.mp4");
        p.motion_overlays.push(MotionOverlayPlacement { clip_path: "scenes/end.mov".into(), start_ms: 8000, end_ms: 9000 });
        p.save_edit_plan(&dir).unwrap();
        let zp = ZoomPlan {
            source_file: "motion.mp4".into(),
            keyframes: vec![ZoomKeyframe { start_ms: 6000, end_ms: 7000, cx: 0.5, cy: 0.5, scale: 1.3, easing: "ease-in-out".into(), label: None }],
        };
        zp.save(&dir.join("zoom_keyframes.json")).unwrap();

        // Dry run changes nothing.
        let r = ripple_cut_project(&dir, None, 10_000, &[(2000, 3000)], true).unwrap();
        assert_eq!(r["after_ms"], 9000);
        assert!(MasterRenderRequest::load_edit_plan(&dir).unwrap().cuts.is_empty());

        // Two ranges in one call, given in the current timeline's coordinates.
        let r = ripple_cut_project(&dir, None, 10_000, &[(4000, 5000), (2000, 3000)], false).unwrap();
        assert_eq!(r["before_ms"], 10_000);
        assert_eq!(r["after_ms"], 8000);
        assert_eq!(r["joins_ms"], json!([2000, 3000]));
        let saved = MasterRenderRequest::load_edit_plan(&dir).unwrap();
        assert_eq!(saved.cuts, vec![SourceCut { start_ms: 2000, end_ms: 3000 }, SourceCut { start_ms: 4000, end_ms: 5000 }]);
        assert_eq!((saved.motion_overlays[0].start_ms, saved.motion_overlays[0].end_ms), (6000, 7000));
        let z = ZoomPlan::load(&dir.join("zoom_keyframes.json")).unwrap();
        assert_eq!((z.keyframes[0].start_ms, z.keyframes[0].end_ms), (4000, 5000));

        // Undo brings back both the plan and the zooms.
        let undo = r["undo"]["args"]["version"].as_str().unwrap().to_string();
        let restored = restore_version(&dir, &undo).unwrap();
        assert!(restored.cuts.is_empty());
        assert_eq!(restored.motion_overlays[0].start_ms, 8000);
        assert_eq!(ZoomPlan::load(&dir.join("zoom_keyframes.json")).unwrap().keyframes[0].start_ms, 6000);

        // The whole video can't be removed.
        assert!(ripple_cut_project(&dir, None, 10_000, &[(0, 10_000)], false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn captions_drop_words_inside_a_cut_and_close_the_gap() {
        let t = Transcript {
            source_media: "raw/a.mp4".into(),
            provider: "test".into(),
            language: "en".into(),
            duration_ms: 6000,
            words: vec![
                word("w0", "keep", 0, 400),
                word("w1", "this", 450, 900),
                word("w2", "drop", 2100, 2500),
                word("w3", "after", 3200, 3600),
            ],
            silences: vec![],
        };
        let mut p = plan("a.mp4");
        p.pacing = Some("off".into());
        p.cuts.push(SourceCut { start_ms: 2000, end_ms: 3000 });
        let (segs, eff) = output_timeline(Some(&t), &p, 6000);
        let eff = eff.unwrap();
        let texts: Vec<&str> = eff.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, vec!["keep", "this", "after"]);
        let after = eff.words.iter().find(|w| w.text == "after").unwrap();
        assert_eq!(after.start_ms, 2200); // 3200 minus the 1000 ms cut
        assert_eq!(timeline_ms(&segs), eff.duration_ms);
    }
}
