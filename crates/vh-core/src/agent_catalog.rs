//! What each installed AI CLI offers right now: its models, its version, and whether a newer one is out.
//!
//! Everything is read from the CLI or its vendor's release channel, so new models show up as soon as the
//! CLI knows them. The approach (ask the CLI, compare with the release channel, offer an update) follows
//! T3 Code (MIT, https://github.com/pingdotgg/t3code).

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::agent::AgentModelOption;

const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

type Timed<T> = Option<HashMap<String, (Instant, Duration, T)>>;
static MODELS: Mutex<Timed<Vec<AgentModelOption>>> = Mutex::new(None);
static LATEST: Mutex<Timed<Option<String>>> = Mutex::new(None);

fn cached<T: Clone>(store: &Mutex<Timed<T>>, key: &str) -> Option<T> {
    let guard = store.lock().unwrap_or_else(|e| e.into_inner());
    let (at, ttl, value) = guard.as_ref()?.get(key)?;
    (at.elapsed() < *ttl).then(|| value.clone())
}

fn remember<T>(store: &Mutex<Timed<T>>, key: String, ttl: Duration, value: T) {
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(key, (Instant::now(), ttl, value));
}

/// Drop remembered models and release versions, so the next look asks again.
pub fn forget_cached() {
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Run a command, optionally feeding it one line, and return the first `Some` that `pick` makes of its
/// stdout lines. The process is stopped as soon as there is an answer or the time is up.
fn first_match<T: Send + 'static>(
    mut cmd: Command,
    input: Option<&str>,
    limit: Duration,
    pick: impl Fn(&str) -> Option<T> + Send + 'static,
) -> Option<T> {
    cmd.current_dir(std::env::temp_dir())
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hide_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    // Held open until there is an answer: Claude Code ends the session when stdin closes.
    let mut stdin = child.stdin.take();
    if let (Some(pipe), Some(line)) = (stdin.as_mut(), input) {
        let _ = pipe.write_all(line.as_bytes()).and_then(|_| pipe.write_all(b"\n")).and_then(|_| pipe.flush());
    }
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::io::BufReader::new(stdout).lines().map_while(Result::ok).find_map(|l| pick(&l)));
    });
    let found = rx.recv_timeout(limit).ok().flatten();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    found
}

// ---------------------------------------------------------------- versions

/// First `x.y.z` in a line such as `2.1.358 (Claude Code)` or `codex-cli 0.180.0`.
fn find_version(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|t| t.split('.').count() == 3 && t.split('.').all(|p| p.parse::<u64>().is_ok()))
        .map(String::from)
}

fn version_parts(v: &str) -> Vec<u64> {
    v.split('.').filter_map(|p| p.parse().ok()).collect()
}

pub fn is_newer(latest: &str, installed: &str) -> bool {
    version_parts(latest) > version_parts(installed)
}

pub fn installed_version(bin: &Path) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--version");
    first_match(cmd, None, Duration::from_secs(8), find_version)
}

/// Claude Code's own setting decides between its "latest" and "stable" channels.
fn claude_channel() -> &'static str {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| home.map(|h| Path::new(&h).join(".claude")));
    let settings = dir
        .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    match settings.as_ref().and_then(|s| s["autoUpdatesChannel"].as_str()) {
        Some("stable") => "stable",
        _ => "latest",
    }
}

/// The newest released version, from the vendor. Asked at most once an hour; `None` when offline.
pub fn latest_version(id: &str) -> Option<String> {
    if let Some(v) = cached(&LATEST, id) {
        return v;
    }
    let url = match id {
        "claude" => format!("https://downloads.claude.ai/claude-code-releases/{}", claude_channel()),
        "codex" => "https://registry.npmjs.org/@openai/codex/latest".to_string(),
        "agy" => {
            let os = match std::env::consts::OS {
                "macos" => "darwin",
                other => other,
            };
            let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };
            // The release channel Google's own installer script reads.
            format!("https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{os}_{arch}.json")
        }
        _ => return None,
    };
    let mut cmd = crate::setup::curl();
    cmd.args(["-fsSL", "--max-time", "4", &url]).stdin(Stdio::null());
    hide_window(&mut cmd);
    let body = cmd.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let version = body.and_then(|b| parse_release(&b));
    let ttl = Duration::from_secs(if version.is_some() { 3600 } else { 300 });
    remember(&LATEST, id.to_string(), ttl, version.clone());
    version
}

/// A release channel answers with the bare version or with JSON that has a `version` field.
fn parse_release(body: &str) -> Option<String> {
    let json = serde_json::from_str::<serde_json::Value>(body).ok();
    let text = json.as_ref().and_then(|v| v["version"].as_str()).unwrap_or(body.trim());
    find_version(text).filter(|v| v == text)
}

// ---------------------------------------------------------------- models

/// Models from the CLI itself (remembered for 10 minutes per installed version), or `None` if it can't say.
pub fn live_models(id: &str, bin: &Path, version: Option<&str>) -> Option<Vec<AgentModelOption>> {
    let key = format!("{id}@{}", version.unwrap_or("?"));
    if let Some(models) = cached(&MODELS, &key) {
        return (!models.is_empty()).then_some(models);
    }
    let limit = Duration::from_secs(12);
    let mut cmd = Command::new(bin);
    let models = match id {
        "claude" => {
            // The handshake lists the models. No prompt is sent, so this uses no tokens.
            cmd.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"]);
            cmd.args(["--strict-mcp-config", "--no-session-persistence"]);
            let hello = r#"{"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}"#;
            first_match(cmd, Some(hello), limit, parse_claude)
        }
        "codex" => {
            cmd.args(["debug", "models"]);
            first_match(cmd, None, limit, parse_codex)
        }
        "agy" => {
            cmd.arg("models").stdin(Stdio::null());
            hide_window(&mut cmd);
            cmd.output().ok().and_then(|o| parse_agy(&String::from_utf8_lossy(&o.stdout)))
        }
        _ => None,
    };
    let ttl = Duration::from_secs(if models.is_some() { 600 } else { 60 });
    remember(&MODELS, key, ttl, models.clone().unwrap_or_default());
    models
}

fn parse_claude(line: &str) -> Option<Vec<AgentModelOption>> {
    let val: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    if val.get("type")?.as_str()? != "control_response" {
        return None;
    }
    let mut out: Vec<AgentModelOption> = Vec::new();
    for m in val.pointer("/response/response/models")?.as_array()? {
        let text = |key: &str| m[key].as_str().unwrap_or_default();
        let value = text("value");
        // The picker has its own "Default" row.
        if value.is_empty() || value == "default" {
            continue;
        }
        let id = Some(text("resolvedModel")).filter(|s| !s.is_empty()).unwrap_or(value);
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        let name = Some(text("displayName")).filter(|s| !s.is_empty()).unwrap_or(id);
        let label = if name.to_ascii_lowercase().starts_with("claude") { name.into() } else { format!("Claude {name}") };
        out.push(AgentModelOption {
            id: id.into(),
            label,
            alias: (value != id).then(|| value.to_string()),
            effort_levels: Some(known_efforts(m["supportedEffortLevels"].as_array().into_iter().flatten().filter_map(|e| e.as_str()))),
            older: m["overflow"].as_bool().unwrap_or(false),
        });
    }
    (!out.is_empty()).then_some(out)
}

fn parse_codex(line: &str) -> Option<Vec<AgentModelOption>> {
    let val: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let out: Vec<_> = val["models"]
        .as_array()?
        .iter()
        .filter(|m| m["visibility"].as_str() == Some("list"))
        .filter_map(|m| {
            let id = m["slug"].as_str()?;
            let levels = m["supported_reasoning_levels"].as_array().into_iter().flatten();
            Some(AgentModelOption {
                id: id.into(),
                label: m["display_name"].as_str().unwrap_or(id).into(),
                alias: None,
                effort_levels: Some(known_efforts(levels.filter_map(|l| l["effort"].as_str()))),
                older: false,
            })
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

fn known_efforts<'a>(levels: impl Iterator<Item = &'a str>) -> Vec<String> {
    let given: Vec<&str> = levels.collect();
    EFFORTS.iter().filter(|e| given.contains(e)).map(|e| e.to_string()).collect()
}

/// `gemini-4-neon-high` -> (`gemini-4-neon`, `high`).
fn split_effort(id: &str) -> Option<(&str, &str)> {
    id.rsplit_once('-').filter(|(_, e)| EFFORTS.contains(e))
}

/// Antigravity lists one `id<TAB>name (Effort)` line per effort level; show each model once.
fn parse_agy(text: &str) -> Option<Vec<AgentModelOption>> {
    let mut out: Vec<AgentModelOption> = Vec::new();
    for (id, name) in text.lines().filter_map(|l| l.trim().split_once('\t')) {
        let (base, effort) = split_effort(id).map_or((id, None), |(b, e)| (b, Some(e)));
        let Some(effort) = effort else {
            out.push(AgentModelOption {
                id: id.into(),
                label: name.trim().into(),
                alias: None,
                effort_levels: Some(vec![]),
                older: false,
            });
            continue;
        };
        if let Some(m) = out.iter_mut().find(|m| split_effort(&m.id).is_some_and(|(b, _)| b == base)) {
            let mut levels = m.effort_levels.take().unwrap_or_default();
            levels.push(effort.into());
            m.effort_levels = Some(known_efforts(levels.iter().map(String::as_str)));
            // "high" is what runs when no effort is picked.
            if effort == "high" {
                m.id = id.into();
            }
        } else {
            out.push(AgentModelOption {
                id: id.into(),
                label: name.split(" (").next().unwrap_or(name).trim().into(),
                alias: None,
                effort_levels: Some(vec![effort.into()]),
                older: false,
            });
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Antigravity's effort is part of the model id, so a picked effort swaps the id's ending.
/// Returns the id to run and the effort still to pass as a flag.
pub fn agy_model_and_effort(model: Option<String>, effort: Option<String>) -> (Option<String>, Option<String>) {
    match (model, effort) {
        (Some(m), Some(e)) => match split_effort(&m) {
            Some((base, _)) => (Some(format!("{base}-{e}")), None),
            None => (Some(m), Some(e)),
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_compares_versions() {
        assert_eq!(find_version("2.1.358 (Claude Code)").as_deref(), Some("2.1.358"));
        assert_eq!(find_version("codex-cli 0.180.0").as_deref(), Some("0.180.0"));
        assert_eq!(find_version("no version"), None);
        assert!(is_newer("2.1.358", "2.1.46"));
        assert!(!is_newer("2.1.358", "2.1.358"));
        assert!(!is_newer("2.1.9", "2.1.10"));
        assert_eq!(parse_release("2.1.358\n").as_deref(), Some("2.1.358"));
        assert_eq!(parse_release(r#"{"version":"1.6.4","url":"x"}"#).as_deref(), Some("1.6.4"));
        assert_eq!(parse_release("<html>1.2.3</html>"), None);
    }

    #[test]
    fn claude_models_show_versions_and_keep_aliases() {
        let line = concat!(
            r#"{"type":"control_response","response":{"response":{"models":["#,
            r#"{"value":"default","resolvedModel":"claude-sonnet-5-6","displayName":"Default"},"#,
            r#"{"value":"opus","resolvedModel":"claude-opus-5-6","displayName":"Opus 5.6","supportedEffortLevels":["low","high"]},"#,
            r#"{"value":"claude-haiku-4-5","resolvedModel":"claude-haiku-4-5","displayName":"Haiku 4.5","overflow":true}]}}}"#
        );
        let m = parse_claude(line).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].label.as_str(), m[0].alias.as_deref()), ("Claude Opus 5.6", Some("opus")));
        assert_eq!(m[0].effort_levels.as_ref().unwrap(), &["low", "high"]);
        assert!(m[1].older && m[1].effort_levels.as_ref().unwrap().is_empty());
        assert!(parse_claude(r#"{"type":"system"}"#).is_none());
    }

    #[test]
    fn codex_models_skip_hidden_ones() {
        let line = r#"{"models":[{"slug":"gpt-a","display_name":"GPT-A","visibility":"list","supported_reasoning_levels":[{"effort":"low"},{"effort":"ultra"}]},{"slug":"x","visibility":"hide"}]}"#;
        let m = parse_codex(line).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].effort_levels.as_ref().unwrap(), &["low"]);
    }

    #[test]
    fn agy_models_collapse_effort_variants() {
        let m = parse_agy("Fetching available models...\ng-neon-xhigh\tGemini Neon (XHigh)\ng-neon-high\tGemini Neon (High)\ng-neon-low\tGemini Neon (Low)\norch\tOrchestrator (Neon)\n").unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].id.as_str(), m[0].label.as_str()), ("g-neon-high", "Gemini Neon"));
        assert_eq!(m[0].effort_levels.as_ref().unwrap(), &["low", "high", "xhigh"]);
        assert_eq!(m[1].label, "Orchestrator (Neon)");

        let s = |v: &str| Some(v.to_string());
        assert_eq!(agy_model_and_effort(s("g-neon-high"), s("low")), (s("g-neon-low"), None));
        assert_eq!(agy_model_and_effort(s("orch"), s("low")), (s("orch"), s("low")));
        assert_eq!(agy_model_and_effort(s("g-neon-high"), None), (s("g-neon-high"), None));
    }
}
