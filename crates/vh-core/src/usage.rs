//! Usage: what each director run cost (a local ledger, for every agent) and how much of the
//! subscription's plan limits is used (Claude, read from its own CLI at no cost).
//!
//! The ledger lives at `<harness root>/.vh-cache/usage_ledger.jsonl`, one run per line, so it
//! survives "new conversation" (which clears a project's chat history). On first use it is filled
//! from the runs already in each project's chat history.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::agent::AgentUsage;

const LEDGER_FILE: &str = "usage_ledger.jsonl";
const BACKFILL_MARKER: &str = "usage_ledger.backfilled";
const LIMITS_FILE: &str = "plan_limits.json";

/// One director run.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RunUsage {
    pub ts_ms: u64,
    pub project: String,
    pub driver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default = "yes")]
    pub ok: bool,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

fn yes() -> bool {
    true
}

impl RunUsage {
    pub fn from_usage(
        ts_ms: u64,
        project: &str,
        driver: &str,
        model: Option<String>,
        duration_ms: u64,
        ok: bool,
        usage: Option<&AgentUsage>,
    ) -> Self {
        let u = usage.cloned().unwrap_or_default();
        RunUsage {
            ts_ms,
            project: project.to_string(),
            driver: driver.to_string(),
            model,
            duration_ms,
            ok,
            input_tokens: u.input_tokens.unwrap_or(0),
            cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
            cache_write_tokens: u.cache_write_tokens.unwrap_or(0),
            output_tokens: u.output_tokens.unwrap_or(0),
            cost_usd: u.total_cost_usd,
        }
    }
}

fn cache_dir(root: &Path) -> PathBuf {
    root.join(".vh-cache")
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Runs already in the projects' chat histories (from before the ledger existed).
fn runs_from_histories(projects_dir: &Path) -> Vec<RunUsage> {
    let mut out = Vec::new();
    for entry in fs::read_dir(projects_dir).into_iter().flatten().flatten() {
        let project = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path().join(".vh-cache").join("ai_chat_history.json");
        let Ok(raw) = fs::read_to_string(&path) else { continue };
        let Ok(items) = serde_json::from_str::<Vec<Value>>(&raw) else { continue };
        let file_ms = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        // Before the ledger, a resumed Claude turn saved the whole session's cost so far: the
        // turn's own cost is the difference from the turn before it.
        let mut session_total: Option<f64> = None;
        for item in items.iter().filter(|i| i["role"] == "assistant") {
            let mut usage: Option<AgentUsage> = item.get("usage").and_then(|u| serde_json::from_value(u.clone()).ok());
            if usage.as_ref().is_none_or(|u| u.is_empty()) {
                continue;
            }
            if item["driver"] == "claude" {
                if let Some(u) = usage.as_mut() {
                    if let Some(total) = u.total_cost_usd {
                        let resumed = item["resumed"].as_bool().unwrap_or(false);
                        if let Some(prev) = session_total.filter(|p| resumed && *p <= total + 1e-9) {
                            u.total_cost_usd = Some(total - prev);
                        }
                        session_total = Some(total);
                    }
                }
            }
            // Checkpoint ids are `cp_<unix ms>_<hash>`: the turn's start.
            let ts_ms = item["checkpoint_id"]
                .as_str()
                .and_then(|c| c.strip_prefix("cp_"))
                .and_then(|c| c.split('_').next())
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(file_ms);
            out.push(RunUsage::from_usage(
                ts_ms,
                &project,
                item["driver"].as_str().unwrap_or("unknown"),
                None,
                item["duration_ms"].as_u64().unwrap_or(0),
                !item["text"].as_str().unwrap_or("").starts_with("Error:"),
                usage.as_ref(),
            ));
        }
    }
    out.sort_by_key(|r| r.ts_ms);
    out
}

fn append(path: &Path, runs: &[RunUsage]) -> std::io::Result<()> {
    if runs.is_empty() {
        return Ok(());
    }
    let mut f = fs::OpenOptions::new().create(true).append(true).open(path)?;
    for r in runs {
        writeln!(f, "{}", serde_json::to_string(r).unwrap_or_default())?;
    }
    Ok(())
}

/// Fill the ledger from chat histories once, before the first run is recorded or read.
fn ensure_backfilled(root: &Path, projects_dir: &Path) {
    let dir = cache_dir(root);
    let marker = dir.join(BACKFILL_MARKER);
    if marker.exists() {
        return;
    }
    let _ = fs::create_dir_all(&dir);
    if append(&dir.join(LEDGER_FILE), &runs_from_histories(projects_dir)).is_ok() {
        let _ = fs::write(marker, now_ms().to_string());
    }
}

/// Add a finished run to the ledger. Call it before the run is saved to the chat history.
pub fn record_run(root: &Path, projects_dir: &Path, run: &RunUsage) {
    ensure_backfilled(root, projects_dir);
    let _ = append(&cache_dir(root).join(LEDGER_FILE), std::slice::from_ref(run));
}

/// Every recorded run since `since_ms`, oldest first.
pub fn load_runs(root: &Path, projects_dir: &Path, since_ms: u64) -> Vec<RunUsage> {
    ensure_backfilled(root, projects_dir);
    let Ok(raw) = fs::read_to_string(cache_dir(root).join(LEDGER_FILE)) else { return vec![] };
    let mut runs: Vec<RunUsage> = raw
        .lines()
        .filter_map(|l| serde_json::from_str::<RunUsage>(l).ok())
        .filter(|r| r.ts_ms >= since_ms)
        .collect();
    runs.sort_by_key(|r| r.ts_ms);
    runs
}

/// One plan limit, e.g. the 5-hour session or the weekly allowance.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LimitWindow {
    /// "session" | "weekly_all" | another kind the CLI reports
    pub id: String,
    pub label: String,
    pub used_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PlanLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default)]
    pub windows: Vec<LimitWindow>,
    pub checked_ms: u64,
    /// Percent at which the CLI starts warning (Claude reports 75).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn window_label(kind: &str, scope: Option<&str>) -> String {
    match kind {
        "session" => "5-hour session".into(),
        "weekly_all" => "Weekly, all models".into(),
        _ => {
            let base = kind.replace('_', " ");
            let mut s = base[..1].to_uppercase() + &base[1..];
            if let Some(scope) = scope.filter(|s| !s.is_empty()) {
                s = format!("{s} ({scope})");
            }
            s
        }
    }
}

/// Read Claude's `get_usage` control response into plan limits.
pub fn parse_claude_usage(resp: &Value, checked_ms: u64) -> PlanLimits {
    let mut out = PlanLimits {
        plan: resp["subscription_type"].as_str().map(String::from),
        checked_ms,
        ..Default::default()
    };
    if resp["rate_limits_available"] != Value::Bool(true) {
        out.error = Some("This Claude sign-in has no plan limits (an API key, or limits not reported).".into());
        return out;
    }
    let rl = &resp["rate_limits"];
    out.warn_percent = rl["meter"]["warning"].as_f64();
    if let Some(limits) = rl["limits"].as_array() {
        for l in limits {
            let Some(kind) = l["kind"].as_str() else { continue };
            let Some(pct) = l["percent_precise"].as_f64().or_else(|| l["percent"].as_f64()) else { continue };
            out.windows.push(LimitWindow {
                id: kind.to_string(),
                label: window_label(kind, l["scope"].as_str()),
                used_percent: pct.clamp(0.0, 100.0),
                resets_at: l["resets_at"].as_str().map(String::from),
            });
        }
    }
    if out.windows.is_empty() {
        for (key, id) in [("five_hour", "session"), ("seven_day", "weekly_all")] {
            let w = &rl[key];
            if let Some(pct) = w["utilization_precise"].as_f64().or_else(|| w["utilization"].as_f64()) {
                out.windows.push(LimitWindow {
                    id: id.into(),
                    label: window_label(id, None),
                    used_percent: pct.clamp(0.0, 100.0),
                    resets_at: w["resets_at"].as_str().map(String::from),
                });
            }
        }
    }
    out
}

/// Ask the Claude CLI for the plan's limits. No model call and nothing billed; takes ~2 s.
pub async fn probe_claude_limits() -> PlanLimits {
    let checked_ms = now_ms();
    let fail = |e: String| PlanLimits { checked_ms, error: Some(e), ..Default::default() };
    let mut cmd = crate::agent::cli_command("claude");
    cmd.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return fail("Claude Code isn't installed.".into()),
    };
    let req = serde_json::json!({
        "type": "control_request",
        "request_id": "zeiko_usage",
        "request": { "subtype": "get_usage", "skip_behaviors": true }
    });
    if let Some(stdin) = child.stdin.as_mut() {
        if stdin.write_all(format!("{req}\n").as_bytes()).await.is_err() {
            return fail("Couldn't talk to Claude Code.".into());
        }
        let _ = stdin.flush().await;
    }
    let Some(stdout) = child.stdout.take() else { return fail("Couldn't talk to Claude Code.".into()) };
    let mut lines = BufReader::new(stdout).lines();
    let read = async {
        while let Ok(Some(line)) = lines.next_line().await {
            if !line.contains("control_response") {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            let r = &v["response"];
            if r["request_id"] != "zeiko_usage" {
                continue;
            }
            if r["subtype"] == "success" {
                return Ok(parse_claude_usage(&r["response"], checked_ms));
            }
            return Err(r["error"].as_str().unwrap_or("Claude Code couldn't read the plan limits.").to_string());
        }
        Err("Claude Code closed before reporting limits. Is it signed in?".to_string())
    };
    let res = tokio::time::timeout(Duration::from_secs(25), read).await;
    drop(child.stdin.take());
    let _ = child.kill().await;
    match res {
        Ok(Ok(limits)) => limits,
        Ok(Err(e)) => fail(e),
        Err(_) => fail("Claude Code took too long to report limits.".into()),
    }
}

/// Civil date-time (UTC) from unix seconds, as an RFC 3339 string.
fn iso_from_epoch_secs(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00", rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Saved plan limits per agent ("claude"), from the last probe or run.
pub fn cached_limits(root: &Path) -> BTreeMap<String, PlanLimits> {
    fs::read_to_string(cache_dir(root).join(LIMITS_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_limits(root: &Path, driver: &str, limits: &PlanLimits) {
    let mut all = cached_limits(root);
    all.insert(driver.to_string(), limits.clone());
    let _ = fs::create_dir_all(cache_dir(root));
    if let Ok(s) = serde_json::to_string_pretty(&all) {
        let _ = fs::write(cache_dir(root).join(LIMITS_FILE), s);
    }
}

/// Apply a `rate_limit_event` from a running Claude turn (utilization 0-1) to the saved limits,
/// so the numbers move while the director works without asking the CLI again.
pub fn apply_claude_rate_limit_event(limits: &mut PlanLimits, event: &Value, now: u64) -> bool {
    let info = &event["rate_limit_info"];
    let id = match info["rateLimitType"].as_str() {
        Some("five_hour") => "session",
        Some("seven_day") => "weekly_all",
        _ => return false,
    };
    let Some(util) = info["utilization"].as_f64() else { return false };
    let resets_at = info["resetsAt"].as_i64().filter(|s| *s > 0).map(iso_from_epoch_secs);
    let pct = (util * 100.0).clamp(0.0, 100.0);
    match limits.windows.iter_mut().find(|w| w.id == id) {
        Some(w) => {
            w.used_percent = pct;
            if resets_at.is_some() {
                w.resets_at = resets_at;
            }
        }
        None => limits.windows.push(LimitWindow {
            id: id.into(),
            label: window_label(id, None),
            used_percent: pct,
            resets_at,
        }),
    }
    limits.checked_ms = now;
    limits.error = None;
    true
}

/// Called for every line a Claude run prints: keeps the saved limits current.
pub fn note_claude_line(root: &Path, line: &str) {
    if !line.contains("\"rate_limit_event\"") {
        return;
    }
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    if v["type"] != "rate_limit_event" {
        return;
    }
    let mut limits = cached_limits(root).remove("claude").unwrap_or_default();
    if apply_claude_rate_limit_event(&mut limits, &v, now_ms()) {
        save_limits(root, "claude", &limits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_claude_get_usage() {
        let resp = json!({
            "subscription_type": "pro",
            "rate_limits_available": true,
            "rate_limits": {
                "five_hour": { "utilization": 45, "utilization_precise": 44.7, "resets_at": "2026-12-25T17:10:00+00:00" },
                "seven_day": { "utilization": 19, "utilization_precise": 18.1, "resets_at": "2026-12-27T10:00:00+00:00" },
                "limits": [
                    { "kind": "session", "percent": 45, "percent_precise": 44.7, "resets_at": "2026-12-25T17:10:00+00:00", "scope": null },
                    { "kind": "weekly_all", "percent": 19, "percent_precise": 18.1, "resets_at": "2026-12-27T10:00:00+00:00", "scope": null }
                ],
                "meter": { "show_from": 70, "warning": 75, "critical": 90 }
            }
        });
        let l = parse_claude_usage(&resp, 1);
        assert_eq!(l.plan.as_deref(), Some("pro"));
        assert_eq!(l.warn_percent, Some(75.0));
        assert_eq!(l.windows.len(), 2);
        assert_eq!(l.windows[0].label, "5-hour session");
        assert!((l.windows[0].used_percent - 44.7).abs() < 1e-9);
        assert_eq!(l.windows[1].resets_at.as_deref(), Some("2026-12-27T10:00:00+00:00"));

        // Older CLIs: only the named windows.
        let mut old = resp.clone();
        old["rate_limits"]["limits"] = json!(null);
        let l = parse_claude_usage(&old, 1);
        assert_eq!(l.windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), vec!["session", "weekly_all"]);

        let api = parse_claude_usage(&json!({ "rate_limits_available": false }), 1);
        assert!(api.windows.is_empty() && api.error.is_some());
    }

    #[test]
    fn rate_limit_events_update_the_saved_limits() {
        let mut l = PlanLimits::default();
        let ev = json!({ "type": "rate_limit_event", "rate_limit_info": { "rateLimitType": "five_hour", "utilization": 0.52, "resetsAt": 1798218600, "status": "allowed" } });
        assert!(apply_claude_rate_limit_event(&mut l, &ev, 5));
        assert_eq!(l.windows[0].id, "session");
        assert!((l.windows[0].used_percent - 52.0).abs() < 1e-9);
        assert_eq!(l.windows[0].resets_at.as_deref(), Some("2026-12-25T17:10:00+00:00"));
        let other = json!({ "type": "rate_limit_event", "rate_limit_info": { "rateLimitType": "overage", "utilization": 0.1 } });
        assert!(!apply_claude_rate_limit_event(&mut l, &other, 6));
    }

    #[test]
    fn ledger_backfills_once_then_appends() {
        let root = std::env::temp_dir().join(format!("zeiko_usage_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let projects = root.join("projects");
        let hist_dir = projects.join("clip").join(".vh-cache");
        fs::create_dir_all(&hist_dir).unwrap();
        fs::write(
            hist_dir.join("ai_chat_history.json"),
            json!([
                { "role": "user", "text": "edit it" },
                { "role": "assistant", "text": "Done.", "driver": "claude", "duration_ms": 9000,
                  "usage": { "input_tokens": 10, "output_tokens": 500, "total_cost_usd": 1.25 },
                  "checkpoint_id": "cp_1797864116882_5bce52c3" },
                { "role": "assistant", "text": "No usage here", "driver": "agy" },
                { "role": "assistant", "text": "Again.", "driver": "claude", "resumed": true,
                  "usage": { "output_tokens": 50, "total_cost_usd": 1.75 },
                  "checkpoint_id": "cp_1797864200000_aa" }
            ])
            .to_string(),
        )
        .unwrap();
        let runs = load_runs(&root, &projects, 0);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].ts_ms, 1_797_864_116_882);
        assert_eq!(runs[0].project, "clip");
        assert_eq!(runs[0].cost_usd, Some(1.25));
        // The resumed turn saved the session's running total; only its own 0.50 counts.
        assert!((runs[1].cost_usd.unwrap() - 0.5).abs() < 1e-9);

        record_run(&root, &projects, &RunUsage { ts_ms: 1_797_900_000_000, project: "clip".into(), driver: "codex".into(), ok: true, output_tokens: 7, ..Default::default() });
        let runs = load_runs(&root, &projects, 0);
        assert_eq!(runs.len(), 3); // not backfilled twice
        assert_eq!(runs[2].driver, "codex");
        assert_eq!(load_runs(&root, &projects, 1_797_890_000_000).len(), 1);
        let _ = fs::remove_dir_all(&root);
    }
}
