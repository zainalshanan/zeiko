use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentUsage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cost_usd: Option<f64>,
}

impl AgentUsage {
    pub fn is_empty(&self) -> bool {
        self.input_tokens.is_none()
            && self.cache_read_tokens.is_none()
            && self.cache_write_tokens.is_none()
            && self.output_tokens.is_none()
            && self.total_cost_usd.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStreamEvent {
    /// "status" | "thinking" | "tool_start" | "tool_done" | "text" | "refresh" | "done" | "error"
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Pairs a `tool_done` with its `tool_start` when an agent runs tools in parallel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<String>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<AgentUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed: Option<bool>,
    /// On a failed `tool_done` for a batched `zeiko_execute`: how many of its ops finished before the
    /// failing one, so only that op is marked as failed and the ops after it as not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_done: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentModelOption {
    pub id: String,
    pub label: String,
    /// Short name that currently resolves to this model (e.g. "opus"), so older saved picks still match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// Effort levels this model accepts, when the CLI reports them. Empty = takes no effort setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_levels: Option<Vec<String>>,
    /// A previous generation, listed after the current models.
    #[serde(default)]
    pub older: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AgentRunOptions {
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliAgentInfo {
    pub id: String,
    pub label: String,
    pub binary: String,
    pub available: bool,
    pub path: Option<String>,
    pub auth_model: String,
    /// `Some(true)` = verified signed in, `Some(false)` = installed but not signed in, `None` = not installed or unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// Short account/plan label when signed in (e.g. "user@example.com (Pro)").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
    /// Whether the Zeiko MCP server is already wired/registered for this agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_registered: Option<bool>,
    /// Selectable model presets shown in the Studio composer.
    #[serde(default)]
    pub models: Vec<AgentModelOption>,
    /// Selectable reasoning effort levels shown in the Studio composer.
    #[serde(default)]
    pub effort_levels: Vec<String>,
    /// Installed CLI version, e.g. "2.1.358".
    #[serde(default)]
    pub version: Option<String>,
    /// Newest released version, when the vendor could be reached.
    #[serde(default)]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTurnResult {
    pub ok: bool,
    pub driver: String,
    pub output: String,
    pub stderr: String,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<AgentUsage>,
    #[serde(default)]
    pub resumed: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AgentSessionStore {
    #[serde(default)]
    last_driver: Option<String>,
    #[serde(default)]
    sessions: std::collections::HashMap<String, String>,
    /// Claude reports `total_cost_usd` for the whole session so far; the last total per session id
    /// turns that into what each turn cost.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    session_costs: std::collections::HashMap<String, f64>,
}

/// Make `turn.usage.total_cost_usd` this turn's cost. Claude's figure covers the whole session
/// (a resumed conversation keeps adding to it), so subtract what the session had cost before.
fn keep_turn_cost_only(project_dir: &Path, resumed_from: Option<&str>, turn: &mut AgentTurnResult) {
    let Some(total) = turn.usage.as_ref().and_then(|u| u.total_cost_usd) else { return };
    let path = session_store_path(project_dir);
    let mut store: AgentSessionStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let before = resumed_from
        .or(turn.session_id.as_deref())
        .and_then(|sid| store.session_costs.get(sid).copied())
        .filter(|prev| *prev <= total + 1e-9);
    if let Some(u) = turn.usage.as_mut() {
        u.total_cost_usd = Some((total - before.unwrap_or(0.0)).max(0.0));
    }
    for sid in [resumed_from, turn.session_id.as_deref()].into_iter().flatten() {
        store.session_costs.insert(sid.to_string(), total);
    }
    // Only sessions this project can still resume matter.
    if store.session_costs.len() > 50 {
        let keep: Vec<String> = store.sessions.values().cloned().collect();
        store.session_costs.retain(|k, _| keep.contains(k));
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, serde_json::to_string_pretty(&store).unwrap_or_default());
}

fn session_store_path(project_dir: &Path) -> std::path::PathBuf {
    project_dir.join(".vh-cache").join("agent_sessions.json")
}

/// Return a saved CLI session ID if the previous turn in this project used the same driver.
/// Switching models (e.g. Claude -> Antigravity) intentionally returns None so cross-model history is handed off.
pub fn load_resumable_session(project_dir: &Path, driver: &str) -> Option<String> {
    let raw = std::fs::read_to_string(session_store_path(project_dir)).ok()?;
    let store: AgentSessionStore = serde_json::from_str(&raw).ok()?;
    if store.last_driver.as_deref() != Some(driver) {
        return None;
    }
    store
        .sessions
        .get(driver)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_driver_session(project_dir: &Path, driver: &str, session_id: Option<&str>) {
    let path = session_store_path(project_dir);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut store: AgentSessionStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    store.last_driver = Some(driver.to_string());
    if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
        store.sessions.insert(driver.to_string(), sid.to_string());
    }
    let _ = std::fs::write(&path, serde_json::to_string_pretty(&store).unwrap_or_default());
}

pub fn clear_driver_sessions(project_dir: &Path) {
    let _ = std::fs::remove_file(session_store_path(project_dir));
}

fn user_home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(std::path::PathBuf::from)
}

fn non_empty_env(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

fn title_case_plan(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    let mut chars = t.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn run_sync_probe(bin: &Path, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = std::process::Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().ok()
}

fn extract_email(text: &str) -> Option<String> {
    for tok in text.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '<' | '>' | ',' | ';' | '"' | '\'' | '.'));
        if let Some((local, domain)) = cleaned.split_once('@') {
            if !local.is_empty() && domain.contains('.') && !domain.contains('@') {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

/// Probe whether an installed local AI CLI is already authenticated (T3-Code BYOS pattern).
/// Returns `(Some(true), account_label)` when signed in, `(Some(false), None)` when sign-in is required,
/// or `(None, None)` if auth cannot be determined.
pub fn probe_cli_auth(id: &str, bin_path: &Path) -> (Option<bool>, Option<String>) {
    match id {
        "claude" => {
            if non_empty_env("ANTHROPIC_API_KEY") {
                return (Some(true), Some("API key".into()));
            }
            if non_empty_env("CLAUDE_CODE_OAUTH_TOKEN") {
                return (Some(true), Some("OAuth token".into()));
            }
            if let Some(out) = run_sync_probe(bin_path, &["auth", "status"]) {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                    if let Some(logged_in) = val.get("loggedIn").and_then(|v| v.as_bool()) {
                        if !logged_in {
                            return (Some(false), None);
                        }
                        let email = val
                            .get("email")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let plan = val
                            .get("planTier")
                            .or_else(|| val.get("subscriptionType"))
                            .and_then(|v| v.as_str())
                            .map(title_case_plan)
                            .filter(|s| !s.is_empty());
                        let label = match (email, plan) {
                            (Some(e), Some(p)) => Some(format!("{e} ({p})")),
                            (Some(e), None) => Some(e.to_string()),
                            (None, Some(p)) => Some(format!("Claude {p}")),
                            (None, None) => Some("Claude account".into()),
                        };
                        return (Some(true), label);
                    }
                }
            }
            // Fallback: check local Claude credentials file
            if let Some(home) = user_home_dir() {
                let creds = home.join(".claude").join(".credentials.json");
                if creds.metadata().map(|m| m.len() > 10).unwrap_or(false) {
                    return (Some(true), Some("Claude account".into()));
                }
            }
            (Some(false), None)
        }
        "agy" => {
            if let Some(out) = run_sync_probe(bin_path, &["login", "--status"]) {
                if out.status.success() {
                    let combined = format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    let label = extract_email(&combined).or_else(|| Some("Google account".into()));
                    return (Some(true), label);
                }
                return (Some(false), None);
            }
            (None, None)
        }
        "codex" => {
            if non_empty_env("OPENAI_API_KEY") {
                return (Some(true), Some("API key".into()));
            }
            if let Some(out) = run_sync_probe(bin_path, &["login", "status"]) {
                if out.status.success() {
                    let txt = format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    let label = extract_email(&txt)
                        .or_else(|| {
                            txt.lines()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .map(|l| truncate_str(l, 48))
                        })
                        .or_else(|| Some("ChatGPT account".into()));
                    return (Some(true), label);
                }
            }
            if let Some(home) = user_home_dir() {
                let auth_path = home.join(".codex").join("auth.json");
                if let Ok(raw) = std::fs::read_to_string(&auth_path) {
                    if raw.contains("\"tokens\"") || raw.contains("OPENAI_API_KEY") {
                        return (Some(true), Some("ChatGPT account".into()));
                    }
                }
            }
            (Some(false), None)
        }
        _ => (None, None),
    }
}

/// Used only when the CLI can't list its own models (see `agent_catalog`).
fn models_for_agent(id: &str) -> Vec<AgentModelOption> {
    let pairs: &[(&str, &str)] = match id {
        "claude" => &[
            ("claude-opus-5-6", "Claude Opus 5.6"),
            ("claude-opus-5-5", "Claude Opus 5.5"),
            ("claude-sonnet-5-6", "Claude Sonnet 5.6"),
            ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
            ("claude-fable-5-2", "Claude Fable 5.2"),
            ("claude-haiku-5-5", "Claude Haiku 5.5"),
        ],
        "agy" => &[
            ("gemini-4-neon-high", "Gemini 4 Neon"),
            ("gemini-4-carbon-high", "Gemini 4 Carbon"),
            ("gemini-4-hydrogen-high", "Gemini 4 Hydrogen"),
            ("gemini-pro-orchestrator-neon", "Orchestrator (Neon)"),
        ],
        "codex" => &[
            ("gpt-6.3-astra", "GPT-6.3 Astra"),
            ("gpt-6.2-sol", "GPT-6.2 Sol"),
            ("gpt-6.1-terra", "GPT-6.1 Terra"),
            ("gpt-6-luna", "GPT-6 Luna"),
        ],
        _ => &[],
    };
    pairs
        .iter()
        .map(|(mid, label)| AgentModelOption {
            id: (*mid).into(),
            label: (*label).into(),
            alias: None,
            effort_levels: None,
            older: false,
        })
        .collect()
}

fn effort_levels_for_agent(id: &str) -> Vec<String> {
    match id {
        "claude" => vec!["low", "medium", "high", "xhigh", "max"],
        "agy" => vec!["low", "medium", "high", "xhigh", "max"],
        "codex" => vec!["low", "medium", "high", "xhigh"],
        _ => vec![],
    }
    .into_iter()
    .map(String::from)
    .collect()
}

fn sanitize_cli_option(opt: Option<&str>) -> Option<String> {
    let s = opt?.trim();
    if s.is_empty() || s.starts_with('-') || s.len() > 80 {
        return None;
    }
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/'))
    {
        Some(s.to_string())
    } else {
        None
    }
}

/// Where Antigravity keeps its MCP servers. `agy mcp add` writes the first one; the rest are older layouts.
pub(crate) fn agy_mcp_config_paths(home: &Path) -> [std::path::PathBuf; 4] {
    let gemini = home.join(".gemini");
    [
        gemini.join("config").join("mcp_config.json"),
        gemini.join("antigravity-cli").join("settings.json"),
        gemini.join("antigravity-cli").join("mcp.json"),
        gemini.join("antigravity").join("mcp_config.json"),
    ]
}

/// The program an enabled MCP entry called `name` starts in Antigravity's settings.
fn agy_mcp_command(home: &Path, name: &str) -> Option<String> {
    agy_mcp_config_paths(home).iter().find_map(|path| {
        let val: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        let servers = val.get("mcpServers")?.as_object()?;
        let entry = servers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))?.1;
        if entry.get("disabled").and_then(|d| d.as_bool()).unwrap_or(false) {
            return None;
        }
        entry.get("command").and_then(|c| c.as_str()).map(String::from)
    })
}

fn agy_zeiko_connected(home: &Path) -> bool {
    // An entry left behind by a moved or uninstalled app can't start, so it doesn't count.
    agy_mcp_command(home, "zeiko").is_some_and(|c| Path::new(&c).is_file())
}

/// Check whether the Zeiko MCP server is registered for a given CLI driver.
pub fn probe_zeiko_mcp_registered(id: &str) -> Option<bool> {
    match id {
        // Claude Code receives Zeiko's `--mcp-config` automatically on every spawn.
        "claude" => Some(true),
        "agy" => Some(agy_zeiko_connected(&user_home_dir()?)),
        "codex" => {
            let home = user_home_dir()?;
            let cfg = home.join(".codex").join("config.toml");
            if let Ok(raw) = std::fs::read_to_string(&cfg) {
                let lower = raw.to_ascii_lowercase();
                if lower.contains("[mcp_servers.zeiko]") || lower.contains("[mcp_servers.\"zeiko\"]") {
                    return Some(true);
                }
            }
            Some(false)
        }
        _ => None,
    }
}

/// Antigravity takes no per-run MCP config, so a connection made earlier must point at this copy of
/// Zeiko. Repairs one that went stale (app moved or updated, or the pre-rename `cutroom` entry);
/// someone who never pressed Connect is left alone.
fn refresh_agy_mcp(harness_root: &Path) {
    let Some(home) = user_home_dir() else { return };
    let want = resolve_target_bin(harness_root, "zeiko-mcp");
    let want = want.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let current = agy_mcp_command(&home, "zeiko");
    let had_old = agy_mcp_command(&home, "cutroom").is_some();
    if current.as_deref() != Some(want.as_str()) && (current.is_some() || had_old) && Path::new(&want).is_file() {
        let _ = register_zeiko_mcp("agy", harness_root);
    }
}

/// One-click registration of Zeiko's local `zeiko-mcp` server for Antigravity CLI or Codex CLI.
pub fn register_zeiko_mcp(driver: &str, harness_root: &Path) -> VhResult<String> {
    let mcp_bin = resolve_target_bin(harness_root, "zeiko-mcp");
    let clean_bin = mcp_bin
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();

    match driver {
        "claude" => Ok("Claude Code already receives Zeiko MCP automatically on every run.".into()),
        "agy" => {
            let bin = which::which("agy").map_err(|_| {
                VhError::Config("Antigravity CLI (`agy`) is not installed.".into())
            })?;
            // The server was called `cutroom` before the rename; that entry points at a binary
            // that is no longer built.
            let _ = run_sync_probe(&bin, &["mcp", "remove", "cutroom"]);
            let out = run_sync_probe(&bin, &["mcp", "add", "zeiko", &clean_bin]).ok_or_else(|| {
                VhError::Worker {
                    provider: "agy".into(),
                    message: "Failed to run `agy mcp add`.".into(),
                }
            })?;
            if out.status.success() {
                if user_home_dir().is_some_and(|h| agy_zeiko_connected(&h)) {
                    Ok("Antigravity can now use Zeiko's tools.".into())
                } else {
                    Err(VhError::Worker {
                        provider: "agy".into(),
                        message: format!(
                            "`agy mcp add` finished, but Zeiko isn't in Antigravity's settings or {clean_bin} is missing."
                        ),
                    })
                }
            } else {
                let err = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stderr).trim(),
                    String::from_utf8_lossy(&out.stdout).trim()
                )
                .trim()
                .to_string();
                Err(VhError::Worker {
                    provider: "agy".into(),
                    message: if err.is_empty() {
                        "agy mcp add failed.".into()
                    } else {
                        err
                    },
                })
            }
        }
        "codex" => {
            if let Ok(bin) = which::which("codex") {
                let _ = run_sync_probe(&bin, &["mcp", "remove", "cutroom"]);
                if let Some(out) = run_sync_probe(&bin, &["mcp", "add", "zeiko", "--", &clean_bin]) {
                    if out.status.success() {
                        return Ok(format!("Registered Zeiko MCP in Codex CLI ({clean_bin})."));
                    }
                }
            }
            // Fallback: write `[mcp_servers.zeiko]` cleanly into `~/.codex/config.toml`.
            let home = user_home_dir().ok_or_else(|| {
                VhError::Config("Could not locate home directory for ~/.codex/config.toml".into())
            })?;
            let cfg_dir = home.join(".codex");
            std::fs::create_dir_all(&cfg_dir)?;
            let cfg_path = cfg_dir.join("config.toml");
            let mut body = std::fs::read_to_string(&cfg_path).unwrap_or_default();
            let lower = body.to_ascii_lowercase();
            if lower.contains("[mcp_servers.zeiko]") || lower.contains("[mcp_servers.\"zeiko\"]") {
                return Ok("Zeiko MCP is already registered in ~/.codex/config.toml.".into());
            }
            let escaped = clean_bin.replace('\\', "\\\\").replace('"', "\\\"");
            if !body.is_empty() && !body.ends_with('\n') {
                body.push('\n');
            }
            body.push_str(&format!(
                "\n[mcp_servers.zeiko]\ncommand = \"{escaped}\"\nargs = []\n"
            ));
            std::fs::write(&cfg_path, body)?;
            Ok(format!("Registered Zeiko MCP in {}", cfg_path.display()))
        }
        other => Err(VhError::Config(format!(
            "Unknown CLI driver '{other}'. Expected one of: claude, agy, codex"
        ))),
    }
}

/// Detect installed local AI coding CLIs + live auth status in parallel (Bring Your Own Subscription, T3-Code style).
pub fn detect_cli_agents() -> Vec<CliAgentInfo> {
    let specs = [
        ("claude", "Claude Code", "claude", "Anthropic Claude subscription"),
        ("agy", "Antigravity CLI", "agy", "Antigravity / Google subscription"),
        ("codex", "Codex CLI", "codex", "OpenAI ChatGPT / Codex subscription"),
    ];

    std::thread::scope(|s| {
        let handles: Vec<_> = specs
            .into_iter()
            .map(|(id, label, bin, auth_model)| {
                s.spawn(move || {
                    let found = which::which(bin).ok();
                    let (signed_in, account_label) = match &found {
                        Some(p) => probe_cli_auth(id, p),
                        None => (None, None),
                    };
                    let mcp_registered = if found.is_some() {
                        probe_zeiko_mcp_registered(id)
                    } else {
                        None
                    };
                    let version = found.as_deref().and_then(crate::agent_catalog::installed_version);
                    // Only offered when both versions are known.
                    let (models, latest_version) = match &found {
                        Some(p) => std::thread::scope(|s| {
                            let latest = s.spawn(|| crate::agent_catalog::latest_version(id));
                            let models = crate::agent_catalog::live_models(id, p, version.as_deref());
                            (models, latest.join().ok().flatten())
                        }),
                        None => (None, None),
                    };
                    let update_available = match (&version, &latest_version) {
                        (Some(v), Some(l)) => crate::agent_catalog::is_newer(l, v),
                        _ => false,
                    };
                    CliAgentInfo {
                        id: id.into(),
                        label: label.into(),
                        binary: bin.into(),
                        available: found.is_some(),
                        path: found.map(|p| p.to_string_lossy().into_owned()),
                        auth_model: auth_model.into(),
                        signed_in,
                        account_label,
                        mcp_registered,
                        models: models.unwrap_or_else(|| models_for_agent(id)),
                        version,
                        latest_version,
                        update_available,
                        effort_levels: effort_levels_for_agent(id),
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    })
}

fn resolve_target_bin(harness_root: &Path, name: &str) -> std::path::PathBuf {
    let bin_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    // Installed app: the binaries sit next to each other (Contents/MacOS, Program Files…).
    // From source: cargo puts them together in target/<profile> too.
    if let Some(sibling) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(&bin_name)))
        .filter(|p| p.is_file())
    {
        return sibling;
    }
    let debug = harness_root.join("target").join("debug").join(&bin_name);
    if debug.exists() {
        return debug;
    }
    let release = harness_root.join("target").join("release").join(&bin_name);
    if release.exists() {
        return release;
    }
    debug
}

/// Build the director brief every CLI (Claude Code, Antigravity, Codex) receives: how Zeiko works,
/// every style pack on disk, the style-selection rules, the user's extra folders, brand memory and the request.
fn build_harness_prompt(project_dir: &Path, harness_root: &Path, user_prompt: &str) -> String {
    let cli_bin = resolve_target_bin(harness_root, "zeiko");
    let sdk_path = harness_root.join("sdk").join("zeiko.d.ts");
    // The brand kit is opt-in (Settings → Brand kit); without consent the director gets none of it.
    let brand_block = if crate::workspace::brand_kit_shared(harness_root) {
        crate::workspace::build_brand_memory_prompt_block(harness_root)
            .map(|b| format!("{b}\n\n"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let style_block = crate::workspace::build_style_catalog_prompt_block(harness_root);
    let folders = crate::workspace::read_workspace_folders(harness_root);
    let folders_block = if folders.is_empty() {
        String::new()
    } else {
        format!(
            "- Extra folders the user shared with you (read and write freely, e.g. client repos and brand assets):\n{}\n",
            folders.iter().map(|f| format!("  * {f}")).collect::<Vec<_>>().join("\n")
        )
    };

    format!(
        "You are the AI director inside Zeiko, a folder-based desktop video studio. You are a full coding agent with direct access to the project folder: the app is just a live view of it (`raw/`, `renders/`, `scenes/`, `qa/`, `assets/`). Anything you write to `renders/` shows up in the app's player.\n\
         Narrate briefly before each group of tool calls, and end with a concise summary linking output paths in inline code (e.g. `renders/final.mp4`).\n\n\
         {brand_block}\
         - Project: {proj}\n\
         - Zeiko root: {root}\n\
         {folders_block}\
         - CLI: {cli} | SDK: {sdk} | Motion SDK: `{root}\\sdk\\cutroom-motion.js`\n\n\
         HOW TO WORK (you choose the method; Zeiko extends you, it never limits you):\n\
         - Edit directly whenever that gives a better result: run ffmpeg/ffprobe, write Python or Node scripts, hand-write HTML/GSAP, Remotion or Manim scenes, or edit `edit_plan.json`, `words.json` and `zoom_keyframes.json` yourself. You can mix this freely with Zeiko ops in the same job.\n\
         - Zeiko ops are shortcuts, not rules. Reach for them when they save work (transcription, filler cuts, captions, SFX/music library, ducking, alpha overlays, web capture, contact sheets, OTIO export). If an op's fixed pipeline can't do what the edit needs, drop down to ffmpeg or code rather than settling for less.\n\
         - Look at the footage and at your output: extract frames with ffmpeg and view them, check audio levels with `volumedetect`, and iterate until it looks right.\n\
         - References are the strongest brief. When the user shares a reference video or image, study it closely (frames, cut timing, caption look, framing, colour, sound) and match what makes it work.\n\n\
         {style_block}\n\n\
         CHOOSING A STYLE:\n\
         - One style named -> load its skill via `read_skill` and follow it. Multiple styles / \"variants\" -> render one version per style (`output_name: \"<style-id>\"`, settings in `variants/<style-id>.json`). None specified -> choose or blend the best fit and state why in one line. Styles guide, never cage.\n\n\
         ZEIKO TOOLS (load only what this task needs):\n\
         - `zeiko_search`: inspect ops, presets & providers on demand.\n\
         - `zeiko_execute`: batch ops (`list_project_state`, `list_skills`, `read_skill`, `read_brand_memory`, `save_brand_memory`, `cut_fillers`, `fix_subtitles`, `tts_kokoro`, `beat_detect`, `shot_sheets`, `review_takes`, `transcribe`, `check_eyeline`, `subject_matte`, `analyze_reference`, `fetch_reference`, `make_clips`, `enhance_video`, `check_captions`, `graphic`, `fetch_wikimedia`, `fetch_sfx`, `capture_url`, `preview_scene`, `write_overlay_scene`, `render_scene_video`, `stack_type`, `join_takes`, `render_slides`, `set_zooms`, `save_edit_plan`, `ripple_cut`, `preview_frames`, `render_composite`, `qa_guardrails`, `export_otio`).\n\
         - Skills on demand via `read_skill`: `'motion-craft'` for motion graphics, `'director-storyboard'` for planning, `'copy-style'` when the user shares a video link to match, `'viral-hooks'` for openings, `'repurpose'` for one long video into several, `'local-enhance'` for low-quality footage, or any style skill.\n\
         - Design graphics for THIS video: its subject, brand and footage decide type, colour, layout and motion, so two videos never look alike. `graphic` is only for plain working parts (chat bubbles, a notification, a name tag, a terminal); the hook, key numbers and payoff get their own scene via `write_overlay_scene`.\n\n\
         GOOD HABITS (a default playbook, not a state machine; skip passes that do not apply):\n\
         1. Inspect first (`list_project_state`; respect the media tags; ask up to 3 questions only if a critical decision is missing). Set edit_plan `energy` from the request and style: `calm` (documentary), `standard` (default), `high` (hype, ads), `max` (meme/chaos). Plan inside `edit_budget`; every zoom, sound and overlay needs a reason, and SFX sit on a visible event matching its weight.\n\
         2. Edit sheet before any render: write `edit_sheet.md`, one line per beat (output time, spoken line, what happens: cut/zoom/card/B-roll/SFX/nothing, and why). Re-read it and strike what a human editor would not do. A speaker saying \"recording\" does not need a REC overlay; a clean speaker is a valid choice.\n\
         3. Passes, cheapest check first. Cut & lock: for talking heads choose takes on picture AND sound: run `review_takes` BEFORE picking (words with times, marked where the speaker looks away; a transcript alone cannot show someone reading a script) and prefer the take where they face the camera, even if another reads slightly better; it only reports, so judge each one: trim or replace script-reading, keep deliberate turns (a look away that cuts into the next clip), and if unsure keep it and tell the user the time. Then `cut_fillers`, retakes, `pacing` (default `natural`: keep beats, punchline pauses, laughs; `tight` only for rapid-fire); check by reading the remapped transcript. If cuts change later, re-time overlays (watch for the \"picture lock broken\" warning). Structure: B-roll, zooms, FX; check with `preview_frames`. Colour: leave footage ungraded (`color_grade: \"none\"`) by default, even if a style names a grade; phone and indoor footage usually looks best as shot. Grade only when the user asks or a `preview_frames` comparison with and without it is clearly better on skin and neutral walls. Graphics: put all `write_overlay_scene`/`render_scene_video` in ONE `zeiko_execute` (they render in parallel), then check scene previews and `preview_frames`. Sound last: SFX + music; fix the `review` warnings from `save_edit_plan`; `volumedetect` if needed.\n\
         4. `preview_frames {{times_ms, width?}}` tiles real composite frames into one PNG in seconds with no encode; use it at zoom peaks, B-roll entrances and landed overlays. Final: one `render_composite`, read its contact sheet once; `draft: true` (540p) only to judge motion/timing. Max 2 full renders per turn unless asked.\n\
         5. Batch independent ops in one call, do not re-read big state, view one tiled image rather than many. For a revision, redo only the affected pass, check it with `preview_frames`, then render once. To drop a section or end the video earlier, `ripple_cut {{ start_ms, end_ms }}` (output time; any video, words or not) removes it and moves every later overlay, card, B-roll, SFX and zoom with its picture: no rebuilt A-roll, no hand-shifting, no re-rendered cards. Look at its `check` list and preview its `next` frames.\n\
         6. If a batch fails, its error lists what `finished` and what was `not_run`: carry on from there. Lock cuts, zooms and B-roll before `stack_type`; after that, card changes are quick.\n\
         7. The app lists the files you leave in `renders/` under your last message, with buttons to open them. Name each output once by its project path in backticks (`renders/...`) so it is clickable, say which one to watch, and give output times for anything the user should check.\n\
         USER REQUEST:\n{req}",
        brand_block = brand_block,
        style_block = style_block,
        folders_block = folders_block,
        proj = project_dir.display(),
        root = harness_root.display(),
        cli = cli_bin.display(),
        sdk = sdk_path.display(),
        req = user_prompt
    )
}

/// Prefix the user's message with what each file in `raw/` is for (A-roll, B-roll, reference, auto).
fn with_media_roles(project_dir: &Path, prompt: &str) -> String {
    match crate::media_roles::prompt_block(project_dir) {
        Some(block) => format!("{block}\n{prompt}"),
        None => prompt.to_string(),
    }
}

/// `--add-dir`-style flags giving an agent the Zeiko folder plus every folder the user shared.
fn workspace_dirs(clean_root: &str, harness_root: &Path) -> Vec<String> {
    let mut dirs = vec![clean_root.to_string()];
    for f in crate::workspace::read_workspace_folders(harness_root) {
        if !dirs.iter().any(|d| d.eq_ignore_ascii_case(&f)) {
            dirs.push(f);
        }
    }
    dirs
}

fn prepare_mcp_and_paths(project_dir: &Path, harness_root: &Path) -> (String, String, String) {
    // Write MCP config pointing to zeiko-mcp so Claude Code can invoke Code Mode tools directly!
    let mcp_bin = resolve_target_bin(harness_root, "zeiko-mcp");
    let mcp_cfg_path = project_dir.join(".vh-cache").join("mcp-config.json");
    if let Some(parent) = mcp_cfg_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Strip Windows \\?\ prefix so MCP JSON config & Claude working directory stay clean
    let clean_dir = project_dir
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let clean_mcp_bin = mcp_bin
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    // Integrations connected in Settings (image/video generators etc.) ride along with zeiko.
    let mut servers = crate::integrations::director_mcp_servers(harness_root);
    servers.insert(
        "zeiko".into(),
        serde_json::json!({ "command": clean_mcp_bin, "args": [] }),
    );
    let mcp_cfg = serde_json::json!({ "mcpServers": servers });
    let _ = std::fs::write(
        &mcp_cfg_path,
        serde_json::to_string_pretty(&mcp_cfg).unwrap_or_default(),
    );
    let mcp_cfg_arg = mcp_cfg_path
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let clean_root = harness_root
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();

    (clean_dir, clean_root, mcp_cfg_arg)
}

/// The built-in Claude Code tools video work uses. Left out: scheduling, remote triggers, artifacts,
/// worktrees and the like, whose descriptions alone are ~17k tokens re-read on every step.
const DIRECTOR_TOOLS: &str = "Bash,PowerShell,Read,Write,Edit,Glob,Grep,WebSearch,WebFetch,Skill,Agent,TaskStop";

/// Flags that keep a run to Zeiko, the integrations added in Settings and [`DIRECTOR_TOOLS`].
/// Empty when the user lets the director use everything they have in Claude Code.
fn focused_claude_args(project_dir: &Path, harness_root: &Path) -> Vec<String> {
    if crate::workspace::all_claude_tools(harness_root) {
        return Vec::new();
    }
    // Integrations can bring many tools; ToolSearch lets Claude load those only when needed.
    let tools = if crate::integrations::director_mcp_servers(harness_root).is_empty() {
        DIRECTOR_TOOLS.to_string()
    } else {
        format!("{DIRECTOR_TOOLS},ToolSearch")
    };
    let mut args = vec!["--strict-mcp-config".to_string(), "--tools".into(), tools];
    let plugins: serde_json::Map<String, serde_json::Value> = user_home_dir()
        .and_then(|h| std::fs::read_to_string(h.join(".claude").join("settings.json")).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["enabledPlugins"].as_object().cloned())
        .unwrap_or_default()
        .into_iter()
        .map(|(name, _)| (name, false.into()))
        .collect();
    if !plugins.is_empty() {
        // Only for this run: the user's own settings file is not touched.
        let path = project_dir.join(".vh-cache").join("claude-settings.json");
        if std::fs::write(&path, serde_json::json!({ "enabledPlugins": plugins }).to_string()).is_ok() {
            args.push("--settings".into());
            args.push(path.to_string_lossy().trim_start_matches(r"\\?\").to_string());
        }
    }
    args
}

fn build_cli_command(bin: &str) -> Command {
    if let Ok(resolved) = which::which(bin) {
        #[cfg(windows)]
        {
            let ext = resolved
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            if matches!(ext.as_deref(), Some("cmd") | Some("bat")) {
                let mut c = Command::new("cmd");
                c.arg("/C").arg(&resolved);
                return c;
            }
        }
        Command::new(resolved)
    } else {
        Command::new(bin)
    }
}

/// An agent CLI ready to spawn quietly (no console window, managed PATH).
pub(crate) fn cli_command(bin: &str) -> Command {
    let mut c = build_cli_command(bin);
    configure_cli_env_and_flags(&mut c);
    c
}

fn configure_cli_env_and_flags(cmd: &mut Command) {
    // Ensure Scoop shims (ffmpeg, ffprobe, python, node) are on PATH even when launched from Explorer
    if let (true, Ok(profile)) = (cfg!(windows), std::env::var("USERPROFILE")) {
        let cur_path = std::env::var("PATH").unwrap_or_default();
        let scoop_shims = format!(r"{profile}\scoop\shims");
        if !cur_path.contains(&scoop_shims) {
            cmd.env("PATH", format!("{scoop_shims};{cur_path}"));
        }
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let single_line = s.replace(['\r', '\n'], " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Keep text readable in the activity feed: preserve line breaks, cap only very long payloads.
fn clip_str(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push_str("\n… (truncated)");
        out
    }
}

const DETAIL_MAX: usize = 4000;
const RESULT_MAX: usize = 4000;
const TEXT_MAX: usize = 12000;

/// Pretty JSON of a tool's input for the activity feed.
fn input_detail(input: Option<&serde_json::Value>) -> Option<String> {
    let v = input?;
    if v.is_null() || v.as_object().map(|o| o.is_empty()).unwrap_or(false) {
        return None;
    }
    serde_json::to_string_pretty(v).ok().map(|s| clip_str(&s, DETAIL_MAX))
}

/// "mcp__nanobanana__generate_image" -> "nanobanana · generate image"
fn humanize_tool_name(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("mcp__") {
        let mut parts = rest.splitn(2, "__");
        let server = parts.next().unwrap_or(rest);
        let tool = parts.next().unwrap_or("").replace('_', " ");
        if tool.is_empty() {
            return server.to_string();
        }
        return format!("{server} · {tool}");
    }
    name.replace('_', " ")
}

/// Plain text of a tool result block (string, or array of `{type:"text", text}` parts).
fn tool_result_text(content: Option<&serde_json::Value>) -> Option<String> {
    let text = match content? {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    };
    let t = text.trim();
    if t.is_empty() {
        None
    } else {
        Some(clip_str(t, RESULT_MAX))
    }
}

/// A `zeiko_execute` batch that stopped part way (`{ok:false, failed, error, finished:[..], not_run:[..]}`):
/// how many ops finished, plus a short readable result in place of the full JSON of the finished ops.
fn batch_failure(content: Option<&serde_json::Value>) -> Option<(usize, String)> {
    let text = match content? {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let v: serde_json::Value = serde_json::from_str(&text[text.find('{')?..]).ok()?;
    let failed = v.get("failed")?.as_str()?;
    let finished = v.get("finished")?.as_array()?;
    let names = |list: &[serde_json::Value]| {
        list.iter()
            .filter_map(|a| a.get("op").and_then(|o| o.as_str()).or_else(|| a.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut summary = format!(
        "{failed} failed: {}",
        v.get("error").and_then(|e| e.as_str()).unwrap_or("unknown error")
    );
    if !finished.is_empty() {
        summary.push_str(&format!("\nFinished before it: {}", names(finished)));
    }
    if let Some(rest) = v.get("not_run").and_then(|r| r.as_array()).filter(|r| !r.is_empty()) {
        summary.push_str(&format!("\nNot run: {}", names(rest)));
    }
    Some((finished.len(), clip_str(&summary, RESULT_MAX)))
}

fn basename_of(path_str: &str) -> String {
    path_str
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path_str)
        .to_string()
}

/// Map a Zeiko `zeiko_execute` action `{ op, args }` to a crisp human-readable label & optional detail.
fn describe_zeiko_op(action: &serde_json::Value) -> (String, Option<String>) {
    let op = action
        .get("op")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let args = action.get("args").unwrap_or(action);

    let arg_str = |keys: &[&str]| -> Option<String> {
        for key in keys {
            if let Some(s) = args
                .get(*key)
                .or_else(|| action.get(*key))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(s.to_string());
            }
        }
        None
    };

    match op {
        "read_skill" => {
            let name = arg_str(&["name", "skill", "id"]).unwrap_or_else(|| "skill".to_string());
            (format!("Loading style skill: {name}"), None)
        }
        "list_skills" => ("Listing Zeiko creator skills".to_string(), None),
        "list_project_state" => ("Inspecting clips, transcript & SFX library".to_string(), None),
        "fix_subtitles" | "cut_fillers" => ("Fixing subtitles & cutting retakes".to_string(), None),
        "capture_url" => {
            let url = arg_str(&["url"]).unwrap_or_else(|| "website".to_string());
            let short_url = truncate_str(&url, 60);
            (format!("Capturing live website B-roll ({short_url})"), Some(url))
        }
        "fetch_sfx" => {
            let query = arg_str(&["query", "name"]).unwrap_or_else(|| "audio".to_string());
            let short_q = truncate_str(&query, 50);
            (format!("Downloading royalty-free SFX ({short_q})"), Some(query))
        }
        "write_overlay_scene" => {
            let scene_id = arg_str(&["scene_id", "id"]).unwrap_or_else(|| "overlay".to_string());
            (format!("Rendering transparent overlay ({scene_id})"), None)
        }
        "render_scene_video" => {
            let scene_id = arg_str(&["scene_id", "id"]).unwrap_or_else(|| "scene".to_string());
            (format!("Rendering motion scene ({scene_id})"), None)
        }
        "stack_type" => {
            let n = args.get("cards").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            (format!("Rendering stacked editorial type ({n} cards)"), None)
        }
        "preview_scene" => {
            let scene_id = arg_str(&["scene_id", "id"]).unwrap_or_else(|| "scene".to_string());
            (format!("Pre-flight 6-frame scene preview ({scene_id})"), None)
        }
        "render_slides" => {
            let deck = arg_str(&["deck_id", "out_dir"]).unwrap_or_else(|| "deck".to_string());
            (format!("Rendering carousel slides ({})", truncate_str(&deck, 40)), None)
        }
        "tts_kokoro" => {
            let voice = arg_str(&["voice"]);
            match voice {
                Some(v) => (format!("Generating local Kokoro voiceover ({v})"), None),
                None => ("Generating local Kokoro voiceover".to_string(), None),
            }
        }
        "beat_detect" => {
            let inp = arg_str(&["input"]).map(|s| basename_of(&s));
            match inp {
                Some(f) => (format!("Detecting music beats & drops ({f})"), Some(f)),
                None => ("Detecting music beats & drops".to_string(), None),
            }
        }
        "check_eyeline" => ("Checking where the speaker looks away".to_string(), None),
        "check_captions" => ("Checking the captions".to_string(), None),
        "fetch_reference" => ("Fetching the reference video".to_string(), None),
        "graphic" => ("Rendering graphics".to_string(), None),
        "make_clips" => {
            let n = args.get("clips").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            (format!("Cutting {n} clip{}", if n == 1 { "" } else { "s" }), None)
        }
        "enhance_video" => {
            let what = match arg_str(&["task"]).as_deref() {
                Some("check") => "Checking what this computer can enhance",
                Some("upscale") => "Upscaling video",
                Some("smooth") => "Smoothing motion",
                Some("stabilize") => "Stabilizing footage",
                Some("denoise") => "Cleaning up picture noise",
                Some("clean_audio") => "Cleaning up audio",
                _ => "Enhancing video",
            };
            let file = arg_str(&["file"]).map(|s| basename_of(&s));
            match file {
                Some(f) => (format!("{what} ({f})"), Some(f)),
                None => (what.to_string(), None),
            }
        }
        "review_takes" => ("Listening to and watching each take".to_string(), None),
        "transcribe" => ("Transcribing speech".to_string(), None),
        "shot_sheets" => {
            let inp = arg_str(&["input"]).map(|s| basename_of(&s));
            match inp {
                Some(f) => (format!("Extracting shot contact sheets ({f})"), Some(f)),
                None => ("Extracting shot contact sheets".to_string(), None),
            }
        }
        "subject_matte" => {
            let mode = arg_str(&["mode"]);
            match mode {
                Some(m) => (format!("Extracting foreground subject matte ({m})"), None),
                None => ("Extracting foreground subject matte".to_string(), None),
            }
        }
        "fetch_wikimedia" => {
            let first_q = args
                .get("queries")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .map(|s| truncate_str(s, 45))
                .or_else(|| arg_str(&["queries", "query"]).map(|s| truncate_str(&s, 45)));
            match first_q {
                Some(q) => (format!("Fetching Wikimedia stock visuals ({q})"), Some(q)),
                None => ("Fetching Wikimedia stock visuals".to_string(), None),
            }
        }
        "fetch_icon" => {
            let first_q = args
                .get("queries")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .map(|s| truncate_str(s, 45))
                .or_else(|| arg_str(&["queries", "query"]).map(|s| truncate_str(&s, 45)));
            match first_q {
                Some(q) => (format!("Fetching SVG vector icons ({q})"), Some(q)),
                None => ("Fetching SVG vector icons".to_string(), None),
            }
        }
        "analyze_reference" => {
            let inp = arg_str(&["input"]).map(|s| basename_of(&s));
            match inp {
                Some(f) => (format!("Analyzing reference video grammar ({f})"), Some(f)),
                None => ("Analyzing reference video grammar".to_string(), None),
            }
        }
        "audio_envelope" => {
            let inp = arg_str(&["input"]).map(|s| basename_of(&s));
            match inp {
                Some(f) => (format!("Extracting audio-reactive envelope ({f})"), Some(f)),
                None => ("Extracting audio-reactive envelope".to_string(), None),
            }
        }
        "fetch_stock" => {
            let first_q = args
                .get("queries")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .map(|s| truncate_str(s, 45))
                .or_else(|| arg_str(&["queries", "query"]).map(|s| truncate_str(&s, 45)));
            match first_q {
                Some(q) => (format!("Fetching HD stock B-roll ({q})"), Some(q)),
                None => ("Fetching HD stock B-roll".to_string(), None),
            }
        }
        "check_timeline" => ("Validating timeline, audio balance & pacing".to_string(), None),
        "synth_sfx" => {
            let p = arg_str(&["prompt", "preset", "name"]).unwrap_or_else(|| "foley".to_string());
            (format!("Synthesizing local SFX ({})", truncate_str(&p, 42)), Some(p))
        }
        "save_storyboard" => ("Saving structured storyboard beat sheet".to_string(), None),
        "list_edit_versions" => ("Listing saved edit plan versions".to_string(), None),
        "ripple_cut" => {
            let secs = |k: &str| args.get(k).and_then(|v| v.as_u64()).map(|ms| format!("{:.1}s", ms as f64 / 1000.0));
            let label = match (secs("start_ms"), secs("end_ms")) {
                (Some(a), Some(b)) => format!("Removing {a}-{b} and closing the gap"),
                _ => {
                    let n = args.get("ranges").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                    format!("Removing {n} section{} and closing the gaps", if n == 1 { "" } else { "s" })
                }
            };
            let label = if args.get("dry_run").and_then(|v| v.as_bool()).unwrap_or(false) {
                format!("Checking: {}", label.to_lowercase())
            } else {
                label
            };
            (label, None)
        }
        "restore_edit_version" => {
            let v = arg_str(&["version"]).unwrap_or_else(|| "version".to_string());
            (format!("Restoring edit plan snapshot ({v})"), None)
        }
        "qa_guardrails" => ("Running audio & visual QA guardrails".to_string(), None),
        "read_brand_memory" => ("Loading creator brand kit & rules".to_string(), None),
        "save_brand_memory" => ("Saving creator brand kit & rules".to_string(), None),
        "set_zooms" | "add_zoom" => ("Setting camera pan & zoom keyframes".to_string(), None),
        "save_edit_plan" => ("Saving multi-track edit plan".to_string(), None),
        "preview_frames" => {
            let n = args.get("times_ms").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            (format!("Previewing frames at {n} moments"), None)
        }
        "render_composite" if args.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) => {
            ("Rendering quick draft (540p)".to_string(), None)
        }
        "render_composite" => match arg_str(&["output_name"]) {
            Some(v) => (format!("Rendering version: {v}"), None),
            None => ("Rendering final MP4 + 6-frame QA sheet".to_string(), None),
        },
        "qa" => ("Running QA checks".to_string(), None),
        other => (format!("Running Zeiko op: {other}"), None),
    }
}

/// Label plus full argument detail for one `zeiko_execute` action.
fn describe_zeiko_op_full(action: &serde_json::Value) -> (String, Option<String>) {
    let (label, detail) = describe_zeiko_op(action);
    let args_detail = input_detail(action.get("args"));
    (label, args_detail.or(detail))
}

/// Map a `tool_use` content block to one or more `(label, detail)` pairs for live UI streaming.
fn describe_tool_use(tool_name: &str, input: Option<&serde_json::Value>) -> Vec<(String, Option<String>)> {
    match tool_name {
        "mcp__zeiko__zeiko_execute" | "zeiko_execute" => {
            if let Some(actions) = input
                .and_then(|v| v.get("actions"))
                .and_then(|v| v.as_array())
                .filter(|arr| !arr.is_empty())
            {
                actions.iter().map(describe_zeiko_op_full).collect()
            } else {
                vec![("Running Zeiko op: execute".to_string(), None)]
            }
        }
        "mcp__zeiko__zeiko_search" | "zeiko_search" => {
            let query = input
                .and_then(|v| v.get("query"))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX))
                .filter(|s| !s.is_empty());
            vec![("Searching Zeiko SDK & presets".to_string(), query)]
        }
        "call_mcp_tool" => {
            let inner_tool = input
                .and_then(|v| v.get("ToolName").or_else(|| v.get("tool_name")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let server = input
                .and_then(|v| v.get("ServerName").or_else(|| v.get("server_name")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let inner_args = input.and_then(|v| v.get("Arguments").or_else(|| v.get("arguments")));
            if !inner_tool.is_empty() {
                let canonical = if server.is_empty() || inner_tool.starts_with("mcp__") {
                    inner_tool.to_string()
                } else {
                    format!("mcp__{server}__{inner_tool}")
                };
                describe_tool_use(&canonical, inner_args)
            } else {
                vec![("Calling MCP tool".to_string(), input_detail(input))]
            }
        }
        "Read" | "read_file" | "view_file" => {
            let path = input
                .and_then(|v| {
                    v.get("file_path")
                        .or_else(|| v.get("Path"))
                        .or_else(|| v.get("AbsolutePath"))
                        .or_else(|| v.get("path"))
                })
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let lower = path.to_ascii_lowercase();
            let base = basename_of(path);
            let full = if path.is_empty() { None } else { Some(path.to_string()) };
            if lower.contains("contact_") || lower.ends_with(".png") || lower.contains(".png") {
                vec![("Inspecting visual QA contact sheet".to_string(), full)]
            } else if base.is_empty() {
                vec![("Reading file".to_string(), None)]
            } else {
                vec![(format!("Reading {base}"), full)]
            }
        }
        "Write" | "Edit" | "write_file" | "write_to_file" | "edit_file"
        | "replace_file_content" | "multi_replace_file_content" => {
            let path = input
                .and_then(|v| {
                    v.get("file_path")
                        .or_else(|| v.get("Path"))
                        .or_else(|| v.get("TargetFile"))
                        .or_else(|| v.get("path"))
                })
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let base = basename_of(path);
            let verb = if matches!(tool_name, "write_file" | "write_to_file") {
                "Writing"
            } else {
                "Updating"
            };
            if base.is_empty() {
                vec![(format!("{verb} file"), None)]
            } else {
                vec![(format!("{verb} {base}"), Some(path.to_string()))]
            }
        }
        "Bash" | "run_command" => {
            let cmd_text = input
                .and_then(|v| v.get("command").or_else(|| v.get("CommandLine")))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX))
                .filter(|s| !s.is_empty());
            let label = input
                .and_then(|v| v.get("description").or_else(|| v.get("toolSummary")))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|d| truncate_str(d, 120))
                .unwrap_or_else(|| "Running command".to_string());
            vec![(label, cmd_text)]
        }
        "manage_task" => {
            let action = input
                .and_then(|v| v.get("Action").or_else(|| v.get("action")))
                .and_then(|v| v.as_str())
                .unwrap_or("status");
            let label = match action {
                "kill" => "Stopping background task",
                "send_input" => "Sending input to background task",
                "list" => "Listing background tasks",
                _ => "Checking background task",
            };
            vec![(label.to_string(), input_detail(input))]
        }
        "Glob" | "find_by_name" => {
            let pat = input
                .and_then(|v| v.get("pattern").or_else(|| v.get("Pattern")))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            vec![("Searching project files".to_string(), pat)]
        }
        "list_dir" | "list_directory" => {
            let dir = input
                .and_then(|v| v.get("DirectoryPath").or_else(|| v.get("path")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let base = basename_of(dir);
            let label = if base.is_empty() || base == "." {
                "Listing directory".to_string()
            } else {
                format!("Listing {base}")
            };
            let detail = if dir.is_empty() { None } else { Some(dir.to_string()) };
            vec![(label, detail)]
        }
        "Grep" | "grep_search" => {
            let pat = input
                .and_then(|v| v.get("pattern").or_else(|| v.get("Query")))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            vec![("Searching file contents".to_string(), pat)]
        }
        "ToolSearch" => vec![("Loading tools".to_string(), input_detail(input))],
        "TodoWrite" | "update_steps" => {
            let active_step = input
                .and_then(|v| v.get("steps"))
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter().find(|s| {
                        s.get("status").and_then(|v| v.as_str()) == Some("in_progress")
                    })
                })
                .and_then(|s| s.get("title"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match active_step {
                Some(title) => vec![(format!("Plan: {}", truncate_str(title, 100)), None)],
                None => vec![("Updating its to-do list".to_string(), input_detail(input))],
            }
        }
        "invoke_subagent" => {
            let role = input
                .and_then(|v| v.get("Role").or_else(|| v.get("TypeName")))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let label = match role {
                Some(r) => format!("Delegating to {}", truncate_str(r, 80)),
                None => "Running subagent".to_string(),
            };
            let detail = input
                .and_then(|v| v.get("Prompt"))
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            vec![(label, detail)]
        }
        "WebFetch" | "WebSearch" | "search_web" | "read_url_content" => {
            let target = input
                .and_then(|v| {
                    v.get("url")
                        .or_else(|| v.get("Url"))
                        .or_else(|| v.get("query"))
                })
                .and_then(|v| v.as_str())
                .map(|s| clip_str(s, DETAIL_MAX));
            let label = if matches!(tool_name, "WebFetch" | "read_url_content") {
                "Reading a web page"
            } else {
                "Searching the web"
            };
            vec![(label.to_string(), target)]
        }
        other => vec![(humanize_tool_name(other), input_detail(input))],
    }
}

/// Spawn the user's already-authenticated local CLI binary (T3-Code BYOS pattern)
/// with Zeiko's 2-tool Code Mode MCP server wired in and T3-Code-style runtime permission mode
/// (`"full-access"` | `"supervised"`).
pub async fn run_cli_agent_turn(
    driver: &str,
    project_dir: &Path,
    harness_root: &Path,
    user_prompt: &str,
    permission_mode: &str,
) -> VhResult<AgentTurnResult> {
    let started = Instant::now();
    let full_prompt = build_harness_prompt(
        project_dir,
        harness_root,
        &with_media_roles(project_dir, user_prompt),
    );
    let is_full_access = permission_mode != "supervised";
    let (clean_dir, clean_root, mcp_cfg_arg) = prepare_mcp_and_paths(project_dir, harness_root);

    let mut stdin_prompt: Option<&str> = None;
    let mut cmd = match driver {
        "claude" => {
            let mut c = build_cli_command("claude");
            c.args(["--mcp-config", &mcp_cfg_arg]);
            c.args(focused_claude_args(project_dir, harness_root));
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--dangerously-skip-permissions"]);
            } else {
                c.args(["--permission-mode", "acceptEdits"]);
            }
            c.args(["--output-format", "text", "-p", &full_prompt]);
            c
        }
        "agy" => {
            refresh_agy_mcp(harness_root);
            let mut c = build_cli_command("agy");
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--mode", "auto", "--dangerously-skip-permissions"]);
            } else {
                c.args(["--mode", "accept-edits"]);
            }
            c.args(["--output-format", "text", "-p", &full_prompt]);
            c
        }
        "codex" => {
            let mut c = build_cli_command("codex");
            c.args(["exec", "--skip-git-repo-check"]);
            if is_full_access {
                c.arg("--full-auto");
            }
            c.arg("-");
            stdin_prompt = Some(&full_prompt);
            c
        }
        other => {
            return Err(VhError::Config(format!(
                "Unknown CLI driver '{other}'. Expected one of: claude, agy, codex"
            )));
        }
    };

    configure_cli_env_and_flags(&mut cmd);

    let mut child = cmd
        .current_dir(&clean_dir)
        .stdin(if stdin_prompt.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| VhError::Worker {
            provider: driver.to_string(),
            message: format!("Failed to spawn local CLI '{driver}': {e}"),
        })?;

    if let (Some(prompt_txt), Some(mut stdin_pipe)) = (stdin_prompt, child.stdin.take()) {
        let _ = stdin_pipe.write_all(prompt_txt.as_bytes()).await;
        let _ = stdin_pipe.shutdown().await;
    }

    let output = child.wait_with_output().await.map_err(|e| VhError::Worker {
        provider: driver.to_string(),
        message: format!("Failed waiting on local CLI '{driver}': {e}"),
    })?;

    let duration_ms = started.elapsed().as_millis() as u64;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    Ok(AgentTurnResult {
        ok: output.status.success(),
        driver: driver.to_string(),
        output: if stdout.is_empty() && !output.status.success() {
            stderr.clone()
        } else {
            stdout
        },
        stderr,
        duration_ms,
        session_id: None,
        usage: None,
        resumed: false,
    })
}

#[derive(Default)]
struct StreamParseState {
    last_text: String,
    /// Streaming assistant text not yet emitted (Antigravity & delta-streaming CLIs).
    text_buffer: String,
    /// Partial text preview buffer for Claude `--include-partial-messages` status updates.
    claude_partial_text: String,
    /// True once Claude emitted live `thinking_delta` chunks in the current turn so `assistant.thinking` won't duplicate.
    claude_streamed_thinking: bool,
    final_result: Option<String>,
    result_is_error: bool,
    last_tool_name: Option<String>,
    raw_lines: Vec<String>,
    session_id: Option<String>,
    usage: AgentUsage,
    /// Antigravity CLI `step_index` values for which `tool_start` was already emitted.
    active_agy_steps: HashSet<u64>,
    /// Codex CLI `item.id` values for which `tool_start` was already emitted.
    active_codex_items: HashSet<String>,
    /// Last live status string emitted (dedupes rapid streaming delta ticks).
    last_agy_status: Option<String>,
}

fn merge_usage_from_value(dst: &mut AgentUsage, val: &serde_json::Value) {
    if let Some(u) = val.get("usage").or_else(|| val.get("stats")) {
        if let Some(n) = u.get("input_tokens").and_then(|v| v.as_u64()) {
            dst.input_tokens = Some(n);
        }
        if let Some(n) = u
            .get("cache_read_input_tokens")
            .or_else(|| u.get("cache_read_tokens"))
            .or_else(|| u.get("cached_input_tokens"))
            .or_else(|| u.get("cached"))
            .or_else(|| u.get("cached_tokens"))
            .and_then(|v| v.as_u64())
        {
            dst.cache_read_tokens = Some(n);
        }
        if let Some(n) = u.get("cache_creation_input_tokens").and_then(|v| v.as_u64()) {
            dst.cache_write_tokens = Some(n);
        }
        if let Some(n) = u.get("output_tokens").and_then(|v| v.as_u64()) {
            dst.output_tokens = Some(n);
        }
    }
    if let Some(cost) = val.get("total_cost_usd").and_then(|v| v.as_f64()) {
        dst.total_cost_usd = Some(cost);
    }
}

fn flush_text_buffer(state: &mut StreamParseState, elapsed_ms: u64, events: &mut Vec<AgentStreamEvent>) {
    let t = state.text_buffer.trim().to_string();
    state.text_buffer.clear();
    if t.is_empty() {
        return;
    }
    state.last_text = t.clone();
    events.push(AgentStreamEvent {
        kind: "text".into(),
        label: clip_str(&t, TEXT_MAX),
        detail: None,
        tool_name: None,
        tool_id: None,
        elapsed_ms,
        output: None,
        ok: None,
        usage: None,
        resumed: None,
        batch_done: None,
    });
}

fn emit_agy_status(
    state: &mut StreamParseState,
    elapsed_ms: u64,
    label: String,
    events: &mut Vec<AgentStreamEvent>,
) {
    let trimmed = label.trim();
    if trimmed.is_empty() || state.last_agy_status.as_deref() == Some(trimmed) {
        return;
    }
    state.last_agy_status = Some(trimmed.to_string());
    events.push(AgentStreamEvent {
        kind: "status".into(),
        label: trimmed.to_string(),
        detail: None,
        tool_name: None,
        tool_id: None,
        elapsed_ms,
        output: None,
        ok: None,
        usage: None,
        resumed: None,
        batch_done: None,
    });
}

fn describe_agy_subagents(subagent_info: Option<&serde_json::Value>) -> (String, Option<String>) {
    let subs = subagent_info
        .and_then(|v| v.get("subagents"))
        .and_then(|v| v.as_array());
    let Some(arr) = subs.filter(|a| !a.is_empty()) else {
        return ("Running subagent".to_string(), None);
    };
    let names: Vec<String> = arr
        .iter()
        .map(|s| {
            let role = s
                .get("role")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            let kind = s
                .get("type_name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty());
            match (role, kind) {
                (Some(r), Some(k)) if !r.eq_ignore_ascii_case(k) => format!("{r} ({k})"),
                (Some(r), _) => r.to_string(),
                (None, Some(k)) => k.to_string(),
                (None, None) => "subagent".to_string(),
            }
        })
        .collect();
    if names.len() == 1 {
        (format!("Running subagent: {}", truncate_str(&names[0], 80)), None)
    } else {
        (
            format!("Running {} subagents", names.len()),
            Some(names.join(", ")),
        )
    }
}

/// Parse one NDJSON event emitted by Antigravity CLI (`agy --output-format stream-json`).
/// Official envelope uses `"event": "init" | "step_update" | "result"`.
fn parse_agy_stream_event(
    ev_name: &str,
    val: &serde_json::Value,
    elapsed_ms: u64,
    state: &mut StreamParseState,
    events: &mut Vec<AgentStreamEvent>,
) {
    match ev_name {
        "init" => {
            let init_obj = val.get("init").unwrap_or(val);
            if let Some(sid) = init_obj
                .get("conversation_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                state.session_id = Some(sid.to_string());
            }
            let model = init_obj
                .get("model")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let has_zeiko_mcp = init_obj
                .get("tools")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter().any(|t| {
                        t.as_str()
                            .map(|s| s.to_ascii_lowercase().contains("zeiko"))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            let label = match (model, has_zeiko_mcp) {
                (Some(m), true) => format!("Connected · Antigravity ({m}) · Zeiko MCP ready"),
                (Some(m), false) => format!("Connected · Antigravity ({m}) ready"),
                (None, true) => "Connected · Zeiko MCP tools ready".to_string(),
                (None, false) => "Connected · Antigravity ready".to_string(),
            };
            emit_agy_status(state, elapsed_ms, label, events);
        }
        "step_update" => {
            let su = val.get("step_update").unwrap_or(val);
            if let Some(sid) = su
                .get("conversation_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                state.session_id = Some(sid.to_string());
            }
            merge_usage_from_value(&mut state.usage, su);

            let step_index = su.get("step_index").and_then(|v| v.as_u64()).unwrap_or(0);
            let step_state = su.get("state").and_then(|v| v.as_str()).unwrap_or("");
            let step_type = su.get("step_type").and_then(|v| v.as_str()).unwrap_or("");
            let is_active = matches!(step_state, "ACTIVE" | "RUNNING" | "PENDING" | "IN_PROGRESS");
            let is_failed = matches!(step_state, "ERROR" | "FAILED" | "CANCELED");
            let is_done = matches!(
                step_state,
                "DONE" | "COMPLETED" | "SUCCESS" | "ERROR" | "FAILED" | "CANCELED"
            );

            if step_type == "tool" || su.get("tool_info").is_some() {
                flush_text_buffer(state, elapsed_ms, events);
                state.last_agy_status = None;
                let tool_info = su.get("tool_info");
                let name = tool_info
                    .and_then(|t| t.get("name"))
                    .or_else(|| su.get("tool_name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                let params = tool_info.and_then(|t| t.get("parameters").or_else(|| t.get("input")));
                let tool_id = format!("agy-step-{step_index}");

                if is_active {
                    if state.active_agy_steps.insert(step_index) {
                        state.last_tool_name = Some(name.to_string());
                        for (label, detail) in describe_tool_use(name, params) {
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label,
                                detail,
                                tool_name: Some(name.to_string()),
                                tool_id: Some(tool_id.clone()),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                    }
                } else if is_done {
                    let was_active = state.active_agy_steps.remove(&step_index);
                    if !was_active {
                        state.last_tool_name = Some(name.to_string());
                        for (label, detail) in describe_tool_use(name, params) {
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label,
                                detail,
                                tool_name: Some(name.to_string()),
                                tool_id: Some(tool_id.clone()),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                    }
                    let err_obj = tool_info.and_then(|t| t.get("error"));
                    let is_err = is_failed || err_obj.is_some();
                    let detail = err_obj
                        .and_then(|e| {
                            e.get("message")
                                .or(Some(e))
                                .and_then(|m| m.as_str())
                                .map(|m| clip_str(m, RESULT_MAX))
                        })
                        .or_else(|| {
                            tool_result_text(
                                tool_info.and_then(|t| t.get("output").or_else(|| t.get("content"))),
                            )
                        });
                    events.push(AgentStreamEvent {
                        kind: "tool_done".into(),
                        label: if is_err {
                            "Tool finished with error".into()
                        } else {
                            "Step completed".into()
                        },
                        detail,
                        tool_name: Some(name.to_string()),
                        tool_id: Some(tool_id),
                        elapsed_ms,
                        output: None,
                        ok: Some(!is_err),
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    });
                    events.push(AgentStreamEvent {
                        kind: "refresh".into(),
                        label: "Refreshing studio timeline & preview".into(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms,
                        output: None,
                        ok: None,
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    });
                }
                return;
            }

            if step_type == "subagent" || su.get("subagent_info").is_some() {
                flush_text_buffer(state, elapsed_ms, events);
                state.last_agy_status = None;
                let (label, detail) = describe_agy_subagents(su.get("subagent_info"));
                let tool_id = format!("agy-step-{step_index}");
                if is_active {
                    if state.active_agy_steps.insert(step_index) {
                        events.push(AgentStreamEvent {
                            kind: "tool_start".into(),
                            label,
                            detail,
                            tool_name: Some("subagent".into()),
                            tool_id: Some(tool_id),
                            elapsed_ms,
                            output: None,
                            ok: None,
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                } else if is_done {
                    if !state.active_agy_steps.remove(&step_index) {
                        events.push(AgentStreamEvent {
                            kind: "tool_start".into(),
                            label: label.clone(),
                            detail: detail.clone(),
                            tool_name: Some("subagent".into()),
                            tool_id: Some(tool_id.clone()),
                            elapsed_ms,
                            output: None,
                            ok: None,
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                    events.push(AgentStreamEvent {
                        kind: "tool_done".into(),
                        label: if is_failed {
                            "Subagent finished with error".into()
                        } else {
                            "Subagent completed".into()
                        },
                        detail: None,
                        tool_name: Some("subagent".into()),
                        tool_id: Some(tool_id),
                        elapsed_ms,
                        output: None,
                        ok: Some(!is_failed),
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    });
                    events.push(AgentStreamEvent {
                        kind: "refresh".into(),
                        label: "Refreshing studio timeline & preview".into(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms,
                        output: None,
                        ok: None,
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    });
                }
                return;
            }

            match step_type {
                "user_input" => {
                    emit_agy_status(state, elapsed_ms, "Reading prompt & planning…".into(), events);
                }
                "agent_response" => {
                    if let Some(delta) = su.get("text_delta").and_then(|v| v.as_str()) {
                        state.text_buffer.push_str(delta);
                    }
                    if is_done {
                        flush_text_buffer(state, elapsed_ms, events);
                        state.last_agy_status = None;
                    } else if is_active {
                        let preview = state
                            .text_buffer
                            .lines()
                            .rev()
                            .map(str::trim)
                            .find(|l| !l.is_empty())
                            .map(|l| truncate_str(l, 110))
                            .unwrap_or_else(|| "Thinking…".to_string());
                        emit_agy_status(state, elapsed_ms, preview, events);
                    }
                }
                "thinking" | "thought" | "reasoning" | "planner" => {
                    let delta = su
                        .get("text_delta")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| clip_str(s, TEXT_MAX));
                    if is_active || delta.is_some() {
                        events.push(AgentStreamEvent {
                            kind: "thinking".into(),
                            label: "Thinking…".into(),
                            detail: delta,
                            tool_name: None,
                            tool_id: Some("delta".into()),
                            elapsed_ms,
                            output: None,
                            ok: if is_done { Some(true) } else { None },
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                }
                "checkpoint" => {
                    if is_active {
                        emit_agy_status(state, elapsed_ms, "Saving checkpoint…".into(), events);
                    }
                }
                other => {
                    if is_active && !other.is_empty() {
                        emit_agy_status(
                            state,
                            elapsed_ms,
                            format!("Working ({})…", other.replace('_', " ")),
                            events,
                        );
                    }
                }
            }
        }
        "result" => {
            flush_text_buffer(state, elapsed_ms, events);
            state.last_agy_status = None;
            let res = val.get("result").unwrap_or(val);
            if let Some(sid) = res
                .get("conversation_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                state.session_id = Some(sid.to_string());
            }
            merge_usage_from_value(&mut state.usage, res);

            let status_str = res.get("status").and_then(|v| v.as_str()).unwrap_or("SUCCESS");
            if !status_str.eq_ignore_ascii_case("SUCCESS") {
                state.result_is_error = true;
            }
            if let Some(resp) = res
                .get("response")
                .or_else(|| res.get("result"))
                .and_then(|v| v.as_str())
            {
                let t = resp.trim();
                if !t.is_empty() {
                    state.final_result = Some(t.to_string());
                }
            }
            if let Some(err_msg) = res.get("error").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                state.result_is_error = true;
                if state.final_result.is_none() {
                    state.final_result = Some(err_msg.to_string());
                }
                events.push(AgentStreamEvent {
                    kind: "text".into(),
                    label: clip_str(err_msg, TEXT_MAX),
                    detail: None,
                    tool_name: None,
                    tool_id: None,
                    elapsed_ms,
                    output: None,
                    ok: Some(false),
                    usage: None,
                    resumed: None,
                    batch_done: None,
                });
            }
        }
        "error" => {
            flush_text_buffer(state, elapsed_ms, events);
            let msg = val
                .get("message")
                .or_else(|| val.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("Antigravity CLI error");
            state.result_is_error = true;
            events.push(AgentStreamEvent {
                kind: "text".into(),
                label: clip_str(msg, TEXT_MAX),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms,
                output: None,
                ok: Some(false),
                usage: None,
                resumed: None,
                batch_done: None,
            });
        }
        _ => {}
    }
}

/// Parse one NDJSON event emitted by Codex CLI (`codex exec --json`).
fn parse_codex_stream_event(
    ev_type: &str,
    val: &serde_json::Value,
    elapsed_ms: u64,
    state: &mut StreamParseState,
    events: &mut Vec<AgentStreamEvent>,
) -> bool {
    match ev_type {
        "thread.started" => {
            if let Some(tid) = val
                .get("thread_id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                state.session_id = Some(tid.to_string());
            }
            emit_agy_status(state, elapsed_ms, "Connected · Codex ready".into(), events);
            true
        }
        "turn.started" => {
            emit_agy_status(state, elapsed_ms, "Thinking…".into(), events);
            true
        }
        "turn.completed" => {
            merge_usage_from_value(&mut state.usage, val);
            if state.final_result.is_none() && !state.last_text.is_empty() {
                state.final_result = Some(state.last_text.clone());
            }
            state.last_agy_status = None;
            true
        }
        "turn.failed" => {
            state.result_is_error = true;
            state.last_agy_status = None;
            let msg = val
                .get("error")
                .and_then(|e| e.get("message").or(Some(e)))
                .and_then(|v| v.as_str())
                .or_else(|| val.get("message").and_then(|v| v.as_str()))
                .unwrap_or("Codex turn failed");
            if state.final_result.is_none() {
                state.final_result = Some(msg.to_string());
            }
            events.push(AgentStreamEvent {
                kind: "text".into(),
                label: clip_str(msg, TEXT_MAX),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms,
                output: None,
                ok: Some(false),
                usage: None,
                resumed: None,
                batch_done: None,
            });
            true
        }
        "item.started" | "item.updated" | "item.completed" => {
            let Some(item) = val.get("item") else {
                return true;
            };
            let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let item_id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| format!("codex-{s}"))
                .unwrap_or_else(|| format!("codex-{item_type}-{elapsed_ms}"));
            let is_completed = ev_type == "item.completed";
            let is_failed = item
                .get("status")
                .and_then(|v| v.as_str())
                .map(|s| matches!(s, "failed" | "error" | "cancelled" | "canceled"))
                .unwrap_or(false);

            match item_type {
                "reasoning" => {
                    let txt = item
                        .get("text")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| clip_str(s, TEXT_MAX));
                    if txt.is_some() || !is_completed {
                        events.push(AgentStreamEvent {
                            kind: "thinking".into(),
                            label: "Thinking…".into(),
                            detail: txt,
                            tool_name: None,
                            tool_id: Some("replace".into()),
                            elapsed_ms,
                            output: None,
                            ok: if is_completed { Some(true) } else { None },
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                }
                "agent_message" => {
                    if let Some(txt) = item.get("text").and_then(|v| v.as_str()) {
                        let t = txt.trim();
                        if is_completed {
                            if !t.is_empty() {
                                state.last_text = t.to_string();
                                state.last_agy_status = None;
                                events.push(AgentStreamEvent {
                                    kind: "text".into(),
                                    label: clip_str(t, TEXT_MAX),
                                    detail: None,
                                    tool_name: None,
                                    tool_id: None,
                                    elapsed_ms,
                                    output: None,
                                    ok: None,
                                    usage: None,
                                    resumed: None,
                                    batch_done: None,
                                });
                            }
                        } else if !t.is_empty() {
                            let preview = t
                                .lines()
                                .rev()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .map(|l| truncate_str(l, 110))
                                .unwrap_or_else(|| "Writing response…".to_string());
                            emit_agy_status(state, elapsed_ms, preview, events);
                        }
                    }
                }
                "command_execution" => {
                    let cmd = item
                        .get("command")
                        .and_then(|v| v.as_str())
                        .map(|s| clip_str(s, DETAIL_MAX))
                        .filter(|s| !s.is_empty());
                    if !is_completed {
                        if state.active_codex_items.insert(item_id.clone()) {
                            state.last_tool_name = Some("command_execution".into());
                            state.last_agy_status = None;
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label: "Running command".into(),
                                detail: cmd,
                                tool_name: Some("command_execution".into()),
                                tool_id: Some(item_id),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                    } else {
                        if !state.active_codex_items.remove(&item_id) {
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label: "Running command".into(),
                                detail: cmd,
                                tool_name: Some("command_execution".into()),
                                tool_id: Some(item_id.clone()),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                        let exit_ok = item
                            .get("exit_code")
                            .and_then(|v| v.as_i64())
                            .map(|c| c == 0)
                            .unwrap_or(true);
                        let ok = exit_ok && !is_failed;
                        let out = item
                            .get("aggregated_output")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| clip_str(s, RESULT_MAX));
                        events.push(AgentStreamEvent {
                            kind: "tool_done".into(),
                            label: if ok { "Step completed".into() } else { "Command failed".into() },
                            detail: out,
                            tool_name: Some("command_execution".into()),
                            tool_id: Some(item_id),
                            elapsed_ms,
                            output: None,
                            ok: Some(ok),
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                        events.push(AgentStreamEvent {
                            kind: "refresh".into(),
                            label: "Refreshing studio timeline & preview".into(),
                            detail: None,
                            tool_name: None,
                            tool_id: None,
                            elapsed_ms,
                            output: None,
                            ok: None,
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                }
                "file_change" => {
                    let changes = item.get("changes").and_then(|v| v.as_array());
                    let (label, detail) = match changes.filter(|a| !a.is_empty()) {
                        Some(arr) if arr.len() == 1 => {
                            let p = arr[0].get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let kind = arr[0].get("kind").and_then(|v| v.as_str()).unwrap_or("update");
                            let verb = match kind {
                                "add" | "create" => "Writing",
                                "delete" | "remove" => "Deleting",
                                _ => "Updating",
                            };
                            let base = basename_of(p);
                            (
                                if base.is_empty() {
                                    format!("{verb} file")
                                } else {
                                    format!("{verb} {base}")
                                },
                                if p.is_empty() { None } else { Some(p.to_string()) },
                            )
                        }
                        Some(arr) => {
                            let summary: Vec<String> = arr
                                .iter()
                                .filter_map(|c| {
                                    let p = c.get("path").and_then(|v| v.as_str())?;
                                    let k = c.get("kind").and_then(|v| v.as_str()).unwrap_or("update");
                                    Some(format!("{k}: {p}"))
                                })
                                .collect();
                            (
                                format!("Updating {} files", arr.len()),
                                if summary.is_empty() {
                                    None
                                } else {
                                    Some(clip_str(&summary.join("\n"), DETAIL_MAX))
                                },
                            )
                        }
                        None => ("Updating files".to_string(), None),
                    };
                    if !is_completed {
                        if state.active_codex_items.insert(item_id.clone()) {
                            state.last_agy_status = None;
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label,
                                detail,
                                tool_name: Some("file_change".into()),
                                tool_id: Some(item_id),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                    } else {
                        if !state.active_codex_items.remove(&item_id) {
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label,
                                detail,
                                tool_name: Some("file_change".into()),
                                tool_id: Some(item_id.clone()),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                        events.push(AgentStreamEvent {
                            kind: "tool_done".into(),
                            label: if is_failed { "File update failed".into() } else { "Step completed".into() },
                            detail: None,
                            tool_name: Some("file_change".into()),
                            tool_id: Some(item_id),
                            elapsed_ms,
                            output: None,
                            ok: Some(!is_failed),
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                        events.push(AgentStreamEvent {
                            kind: "refresh".into(),
                            label: "Refreshing studio timeline & preview".into(),
                            detail: None,
                            tool_name: None,
                            tool_id: None,
                            elapsed_ms,
                            output: None,
                            ok: None,
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                }
                "mcp_tool_call" => {
                    let server = item.get("server").and_then(|v| v.as_str()).unwrap_or("");
                    let tool = item.get("tool").and_then(|v| v.as_str()).unwrap_or("tool");
                    let canonical = if server.is_empty() || tool.starts_with("mcp__") {
                        tool.to_string()
                    } else {
                        format!("mcp__{server}__{tool}")
                    };
                    let args = item.get("arguments");
                    if !is_completed {
                        if state.active_codex_items.insert(item_id.clone()) {
                            state.last_tool_name = Some(canonical.clone());
                            state.last_agy_status = None;
                            for (label, detail) in describe_tool_use(&canonical, args) {
                                events.push(AgentStreamEvent {
                                    kind: "tool_start".into(),
                                    label,
                                    detail,
                                    tool_name: Some(canonical.clone()),
                                    tool_id: Some(item_id.clone()),
                                    elapsed_ms,
                                    output: None,
                                    ok: None,
                                    usage: None,
                                    resumed: None,
                                    batch_done: None,
                                });
                            }
                        }
                    } else {
                        if !state.active_codex_items.remove(&item_id) {
                            state.last_tool_name = Some(canonical.clone());
                            for (label, detail) in describe_tool_use(&canonical, args) {
                                events.push(AgentStreamEvent {
                                    kind: "tool_start".into(),
                                    label,
                                    detail,
                                    tool_name: Some(canonical.clone()),
                                    tool_id: Some(item_id.clone()),
                                    elapsed_ms,
                                    output: None,
                                    ok: None,
                                    usage: None,
                                    resumed: None,
                                    batch_done: None,
                                });
                            }
                        }
                        let err_obj = item.get("error").filter(|v| !v.is_null());
                        let is_err = is_failed || err_obj.is_some();
                        let detail = err_obj
                            .and_then(|e| {
                                e.get("message")
                                    .or(Some(e))
                                    .and_then(|m| m.as_str())
                                    .map(|m| clip_str(m, RESULT_MAX))
                            })
                            .or_else(|| {
                                tool_result_text(
                                    item.get("result")
                                        .and_then(|r| r.get("content").or(Some(r))),
                                )
                            });
                        events.push(AgentStreamEvent {
                            kind: "tool_done".into(),
                            label: if is_err {
                                "Tool finished with error".into()
                            } else {
                                "Step completed".into()
                            },
                            detail,
                            tool_name: Some(canonical),
                            tool_id: Some(item_id),
                            elapsed_ms,
                            output: None,
                            ok: Some(!is_err),
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                        events.push(AgentStreamEvent {
                            kind: "refresh".into(),
                            label: "Refreshing studio timeline & preview".into(),
                            detail: None,
                            tool_name: None,
                            tool_id: None,
                            elapsed_ms,
                            output: None,
                            ok: None,
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                }
                "web_search" => {
                    let query = item
                        .get("query")
                        .and_then(|v| v.as_str())
                        .map(|s| clip_str(s, DETAIL_MAX));
                    if !is_completed {
                        if state.active_codex_items.insert(item_id.clone()) {
                            state.last_agy_status = None;
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label: "Searching the web".into(),
                                detail: query,
                                tool_name: Some("web_search".into()),
                                tool_id: Some(item_id),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                    } else {
                        if !state.active_codex_items.remove(&item_id) {
                            events.push(AgentStreamEvent {
                                kind: "tool_start".into(),
                                label: "Searching the web".into(),
                                detail: query,
                                tool_name: Some("web_search".into()),
                                tool_id: Some(item_id.clone()),
                                elapsed_ms,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: None,
                                batch_done: None,
                            });
                        }
                        events.push(AgentStreamEvent {
                            kind: "tool_done".into(),
                            label: "Step completed".into(),
                            detail: None,
                            tool_name: Some("web_search".into()),
                            tool_id: Some(item_id),
                            elapsed_ms,
                            output: None,
                            ok: Some(!is_failed),
                            usage: None,
                            resumed: None,
                            batch_done: None,
                        });
                    }
                }
                "todo_list" => {
                    let next_item = item
                        .get("items")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| {
                            arr.iter()
                                .find(|t| t.get("completed").and_then(|v| v.as_bool()) == Some(false))
                        })
                        .and_then(|t| t.get("text"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let label = match next_item {
                        Some(t) => format!("Plan: {}", truncate_str(t, 100)),
                        None => "Updating plan…".to_string(),
                    };
                    emit_agy_status(state, elapsed_ms, label, events);
                }
                other => {
                    if !is_completed && !other.is_empty() {
                        emit_agy_status(
                            state,
                            elapsed_ms,
                            format!("Working ({})…", other.replace('_', " ")),
                            events,
                        );
                    }
                }
            }
            true
        }
        _ => false,
    }
}

/// Parse one stdout line from Claude/Agy/Codex stream-json (or plain-text CLIs) into zero or more `AgentStreamEvent`s.
fn parse_agent_stdout_line(
    line: &str,
    is_stream_json: bool,
    elapsed_ms: u64,
    state: &mut StreamParseState,
) -> Vec<AgentStreamEvent> {
    let mut events = Vec::new();
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return events;
    }

    if !is_stream_json {
        state.raw_lines.push(trimmed.to_string());
        state.last_text = trimmed.to_string();
        events.push(AgentStreamEvent {
            kind: "text".into(),
            label: clip_str(trimmed, TEXT_MAX),
            detail: None,
            tool_name: None,
            tool_id: None,
            elapsed_ms,
            output: None,
            ok: None,
            usage: None,
            resumed: None,
            batch_done: None,
        });
        return events;
    }

    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        // Non-JSON diagnostic line emitted by CLI
        state.raw_lines.push(trimmed.to_string());
        events.push(AgentStreamEvent {
            kind: "text".into(),
            label: clip_str(trimmed, TEXT_MAX),
            detail: None,
            tool_name: None,
            tool_id: None,
            elapsed_ms,
            output: None,
            ok: None,
            usage: None,
            resumed: None,
            batch_done: None,
        });
        return events;
    };

    if let Some(sid) = val
        .get("session_id")
        .or_else(|| val.get("conversation_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        state.session_id = Some(sid.to_string());
    }

    // Antigravity CLI (`agy --output-format stream-json`) uses `"event": "init" | "step_update" | "result"`.
    if let Some(agy_event) = val.get("event").and_then(|v| v.as_str()) {
        parse_agy_stream_event(agy_event, &val, elapsed_ms, state, &mut events);
        return events;
    }

    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    // Codex CLI (`codex exec --json`) uses dotted event types (`thread.started`, `turn.*`, `item.*`).
    if parse_codex_stream_event(ev_type, &val, elapsed_ms, state, &mut events) {
        return events;
    }

    match ev_type {
        "system" | "init" => {
            let subtype = val.get("subtype").and_then(|v| v.as_str()).unwrap_or("");
            if ev_type == "init" || subtype == "init" {
                events.push(AgentStreamEvent {
                    kind: "status".into(),
                    label: "Connected · Zeiko MCP tools ready".into(),
                    detail: None,
                    tool_name: None,
                    tool_id: None,
                    elapsed_ms,
                    output: None,
                    ok: None,
                    usage: None,
                    resumed: None,
                    batch_done: None,
                });
            } else if subtype == "compact_boundary" {
                emit_agy_status(
                    state,
                    elapsed_ms,
                    "Compacting conversation context…".into(),
                    &mut events,
                );
            } else if subtype == "status" {
                if let Some(st_txt) = val.get("status").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                    emit_agy_status(state, elapsed_ms, truncate_str(st_txt, 110), &mut events);
                }
            }
        }
        // Claude Code `--include-partial-messages`: live thinking, tool preparation, and streaming text preview.
        "stream_event" => {
            if let Some(inner) = val.get("event") {
                let inner_type = inner.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match inner_type {
                    "message_start" => {
                        if let Some(msg) = inner.get("message") {
                            merge_usage_from_value(&mut state.usage, msg);
                        }
                    }
                    "message_delta" => {
                        merge_usage_from_value(&mut state.usage, inner);
                    }
                    "content_block_start" => {
                        if let Some(cb) = inner.get("content_block") {
                            match cb.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                                "thinking" => {
                                    state.claude_streamed_thinking = true;
                                    let initial = cb
                                        .get("thinking")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .map(|s| clip_str(s, TEXT_MAX));
                                    events.push(AgentStreamEvent {
                                        kind: "thinking".into(),
                                        label: "Thinking…".into(),
                                        detail: initial,
                                        tool_name: None,
                                        tool_id: Some("delta".into()),
                                        elapsed_ms,
                                        output: None,
                                        ok: None,
                                        usage: None,
                                        resumed: None,
                                        batch_done: None,
                                    });
                                }
                                "tool_use" => {
                                    let name = cb.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                                    let preview = describe_tool_use(name, None)
                                        .into_iter()
                                        .next()
                                        .map(|(l, _)| l)
                                        .unwrap_or_else(|| humanize_tool_name(name));
                                    emit_agy_status(
                                        state,
                                        elapsed_ms,
                                        format!("Preparing: {preview}…"),
                                        &mut events,
                                    );
                                }
                                "text" => {
                                    state.claude_partial_text.clear();
                                }
                                _ => {}
                            }
                        }
                    }
                    "content_block_delta" => {
                        if let Some(delta) = inner.get("delta") {
                            match delta.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                                "thinking_delta" => {
                                    state.claude_streamed_thinking = true;
                                    let chunk = delta
                                        .get("thinking")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string);
                                    if chunk.is_some() {
                                        events.push(AgentStreamEvent {
                                            kind: "thinking".into(),
                                            label: "Thinking…".into(),
                                            detail: chunk,
                                            tool_name: None,
                                            tool_id: Some("delta".into()),
                                            elapsed_ms,
                                            output: None,
                                            ok: None,
                                            usage: None,
                                            resumed: None,
                                            batch_done: None,
                                        });
                                    }
                                }
                                "text_delta" => {
                                    if let Some(txt) = delta.get("text").and_then(|v| v.as_str()) {
                                        state.claude_partial_text.push_str(txt);
                                        if let Some(line) = state
                                            .claude_partial_text
                                            .lines()
                                            .rev()
                                            .map(str::trim)
                                            .find(|l| !l.is_empty())
                                        {
                                            emit_agy_status(
                                                state,
                                                elapsed_ms,
                                                truncate_str(line, 110),
                                                &mut events,
                                            );
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    "content_block_stop" => {
                        state.claude_partial_text.clear();
                    }
                    _ => {}
                }
            }
        }
        "assistant" => {
            state.claude_partial_text.clear();
            let already_streamed_thinking = state.claude_streamed_thinking;
            state.claude_streamed_thinking = false;
            if let Some(msg) = val.get("message") {
                merge_usage_from_value(&mut state.usage, msg);
            }
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array())
            {
                for block in content {
                    let btype = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match btype {
                        "thinking" => {
                            if !already_streamed_thinking {
                                let txt = block
                                    .get("thinking")
                                    .and_then(|v| v.as_str())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(|s| clip_str(s, TEXT_MAX));
                                events.push(AgentStreamEvent {
                                    kind: "thinking".into(),
                                    label: "Thinking…".into(),
                                    detail: txt,
                                    tool_name: None,
                                    tool_id: Some("replace".into()),
                                    elapsed_ms,
                                    output: None,
                                    ok: Some(true),
                                    usage: None,
                                    resumed: None,
                                    batch_done: None,
                                });
                            }
                        }
                        "tool_use" => {
                            state.last_agy_status = None;
                            let name = block
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool");
                            state.last_tool_name = Some(name.to_string());
                            let input = block.get("input");
                            let tool_id = block.get("id").and_then(|v| v.as_str()).map(str::to_string);
                            for (label, detail) in describe_tool_use(name, input) {
                                events.push(AgentStreamEvent {
                                    kind: "tool_start".into(),
                                    label,
                                    detail,
                                    tool_name: Some(name.to_string()),
                                    tool_id: tool_id.clone(),
                                    elapsed_ms,
                                    output: None,
                                    ok: None,
                                    usage: None,
                                    resumed: None,
                                    batch_done: None,
                                });
                            }
                        }
                        "text" => {
                            if let Some(txt) = block.get("text").and_then(|v| v.as_str()) {
                                let t = txt.trim();
                                if !t.is_empty() {
                                    state.last_agy_status = None;
                                    state.last_text = t.to_string();
                                    events.push(AgentStreamEvent {
                                        kind: "text".into(),
                                        label: clip_str(t, TEXT_MAX),
                                        detail: None,
                                        tool_name: None,
                                        tool_id: None,
                                        elapsed_ms,
                                        output: None,
                                        ok: None,
                                        usage: None,
                                        resumed: None,
                                        batch_done: None,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => {
            let content = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array());
            if let Some(blocks) = content {
                let mut saw_tool_result = false;
                for block in blocks {
                    if block.get("type").and_then(|v| v.as_str()) != Some("tool_result") {
                        continue;
                    }
                    saw_tool_result = true;
                    let is_err = block.get("is_error").and_then(|v| v.as_bool()).unwrap_or(false);
                    let batch = if is_err { batch_failure(block.get("content")) } else { None };
                    events.push(AgentStreamEvent {
                        kind: "tool_done".into(),
                        label: if is_err { "Tool finished with error".into() } else { "Step completed".into() },
                        detail: match &batch {
                            Some((_, summary)) => Some(summary.clone()),
                            None => tool_result_text(block.get("content")),
                        },
                        tool_name: state.last_tool_name.clone(),
                        tool_id: block.get("tool_use_id").and_then(|v| v.as_str()).map(str::to_string),
                        elapsed_ms,
                        output: None,
                        ok: Some(!is_err),
                        usage: None,
                        resumed: None,
                        batch_done: batch.map(|(done, _)| done),
                    });
                }
                if saw_tool_result {
                    events.push(AgentStreamEvent {
                        kind: "refresh".into(),
                        label: "Refreshing studio timeline & preview".into(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms,
                        output: None,
                        ok: None,
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    });
                }
            }
        }
        "result" => {
            flush_text_buffer(state, elapsed_ms, &mut events);
            merge_usage_from_value(&mut state.usage, &val);
            if val
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || val.get("status").and_then(|v| v.as_str()) == Some("error")
            {
                state.result_is_error = true;
            }
            if let Some(res_str) = val.get("result").and_then(|v| v.as_str()) {
                let t = res_str.trim();
                if !t.is_empty() {
                    state.final_result = Some(t.to_string());
                }
            }
        }
        // Gemini CLI stream-json: assistant text arrives as `message` deltas; buffer them into one entry.
        "message" => {
            if val.get("role").and_then(|v| v.as_str()) == Some("assistant") {
                if let Some(txt) = val.get("content").and_then(|v| v.as_str()) {
                    let is_delta = val.get("delta").and_then(|v| v.as_bool()).unwrap_or(false);
                    if is_delta {
                        state.text_buffer.push_str(txt);
                    } else {
                        state.text_buffer = txt.to_string();
                        flush_text_buffer(state, elapsed_ms, &mut events);
                    }
                }
            }
        }
        "error" => {
            let msg = val
                .get("message")
                .or_else(|| val.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("Agent error");
            state.result_is_error = true;
            events.push(AgentStreamEvent {
                kind: "text".into(),
                label: clip_str(msg, TEXT_MAX),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms,
                output: None,
                ok: Some(false),
                usage: None,
                resumed: None,
                batch_done: None,
            });
        }
        // Fallback support for top-level tool_use / tool_result / text events (e.g. Agy variants)
        "tool_use" => {
            flush_text_buffer(state, elapsed_ms, &mut events);
            let name = val
                .get("name")
                .or_else(|| val.get("tool_name"))
                .and_then(|v| v.as_str())
                .unwrap_or("tool");
            state.last_tool_name = Some(name.to_string());
            let input = val.get("input").or_else(|| val.get("parameters"));
            let tool_id = val
                .get("id")
                .or_else(|| val.get("tool_id"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            for (label, detail) in describe_tool_use(name, input) {
                events.push(AgentStreamEvent {
                    kind: "tool_start".into(),
                    label,
                    detail,
                    tool_name: Some(name.to_string()),
                    tool_id: tool_id.clone(),
                    elapsed_ms,
                    output: None,
                    ok: None,
                    usage: None,
                    resumed: None,
                    batch_done: None,
                });
            }
        }
        "tool_result" => {
            let is_err = val.get("is_error").and_then(|v| v.as_bool()).unwrap_or(false)
                || val.get("status").and_then(|v| v.as_str()) == Some("error");
            let result_val = val.get("output").or_else(|| val.get("content"));
            let batch = if is_err { batch_failure(result_val) } else { None };
            let detail = match &batch {
                Some((_, summary)) => Some(summary.clone()),
                None => tool_result_text(result_val),
            }
            .or_else(|| {
                val.get("error")
                    .and_then(|e| e.get("message").or(Some(e)))
                    .and_then(|m| m.as_str())
                    .map(|m| clip_str(m, RESULT_MAX))
            });
            events.push(AgentStreamEvent {
                kind: "tool_done".into(),
                label: if is_err {
                    "Tool finished with error".into()
                } else {
                    "Step completed".into()
                },
                detail,
                tool_name: state.last_tool_name.clone(),
                tool_id: val
                    .get("tool_use_id")
                    .or_else(|| val.get("tool_id"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                elapsed_ms,
                output: None,
                ok: Some(!is_err),
                usage: None,
                resumed: None,
                batch_done: batch.map(|(done, _)| done),
            });
            events.push(AgentStreamEvent {
                kind: "refresh".into(),
                label: "Refreshing studio timeline & preview".into(),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms,
                output: None,
                ok: None,
                usage: None,
                resumed: None,
                batch_done: None,
            });
        }
        "text" => {
            if let Some(txt) = val
                .get("text")
                .or_else(|| val.get("content"))
                .and_then(|v| v.as_str())
            {
                let t = txt.trim();
                if !t.is_empty() {
                    state.last_text = t.to_string();
                    events.push(AgentStreamEvent {
                        kind: "text".into(),
                        label: clip_str(t, TEXT_MAX),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms,
                        output: None,
                        ok: None,
                        usage: None,
                        resumed: None,
                        batch_done: None,
                    });
                }
            }
        }
        _ => {}
    }

    events
}

/// A message typed while a run is working, and where to say whether it reached the agent.
type SteerMsg = (String, tokio::sync::oneshot::Sender<bool>);

/// Live runs that accept mid-run messages, keyed by project folder. Holds a run id so a run that ends
/// never removes the entry of a newer run in the same project.
fn steer_registry(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, (u64, tokio::sync::mpsc::UnboundedSender<SteerMsg>)>> {
    static REG: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, (u64, tokio::sync::mpsc::UnboundedSender<SteerMsg>)>>,
    > = std::sync::OnceLock::new();
    REG.get_or_init(Default::default)
}

fn steer_key(project_dir: &Path) -> String {
    let p = std::fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    p.to_string_lossy().trim_start_matches(r"\\?\").to_ascii_lowercase()
}

/// Removes the run's steering entry when the run ends, however it ends.
struct SteerRegistration {
    key: String,
    id: u64,
}

impl Drop for SteerRegistration {
    fn drop(&mut self) {
        if let Ok(mut reg) = steer_registry().lock() {
            if reg.get(&self.key).map(|(id, _)| *id) == Some(self.id) {
                reg.remove(&self.key);
            }
        }
    }
}

fn register_steering(project_dir: &Path) -> (SteerRegistration, tokio::sync::mpsc::UnboundedReceiver<SteerMsg>) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let key = steer_key(project_dir);
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    if let Ok(mut reg) = steer_registry().lock() {
        reg.insert(key.clone(), (id, tx));
    }
    (SteerRegistration { key, id }, rx)
}

/// Send a message into the project's running director turn. The agent reads it at its next step,
/// without stopping. False when nothing is running, the agent can't take mid-run messages (only Claude
/// Code can), or the turn has already finished; then queue it as the next message instead.
pub async fn steer_agent(project_dir: &Path, text: &str) -> bool {
    let sender = steer_registry()
        .lock()
        .ok()
        .and_then(|reg| reg.get(&steer_key(project_dir)).map(|(_, tx)| tx.clone()));
    let Some(sender) = sender else { return false };
    let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
    if sender.send((text.to_string(), ack_tx)).is_err() {
        return false;
    }
    matches!(
        tokio::time::timeout(std::time::Duration::from_secs(10), ack_rx).await,
        Ok(Ok(true))
    )
}

fn is_result_line(line: &str) -> bool {
    line.contains("\"result\"")
        && serde_json::from_str::<serde_json::Value>(line)
            .map(|v| v.get("type").and_then(|t| t.as_str()) == Some("result"))
            .unwrap_or(false)
}

/// One stream-json user message line for Claude Code's `--input-format stream-json`.
fn claude_user_line(text: &str) -> String {
    let mut line = serde_json::json!({
        "type": "user",
        "message": { "role": "user", "content": text }
    })
    .to_string();
    line.push('\n');
    line
}

/// Stream a local CLI AI Director turn in real time over an `mpsc` channel, supporting instant cancellation.
pub async fn stream_cli_agent_turn(
    driver: &str,
    project_dir: &Path,
    harness_root: &Path,
    user_prompt: &str,
    permission_mode: &str,
    tx: tokio::sync::mpsc::Sender<AgentStreamEvent>,
    cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> VhResult<AgentTurnResult> {
    stream_cli_agent_turn_resumable(
        driver,
        project_dir,
        harness_root,
        user_prompt,
        user_prompt,
        permission_mode,
        AgentRunOptions::default(),
        tx,
        cancel_rx,
    )
    .await
}

/// Stream a local CLI turn with T3-Code-style native session resumption (`--resume` on Claude,
/// `--conversation` on Antigravity, `exec resume` on Codex):
/// when continuing with the same driver, sends ONLY `raw_user_prompt` so prompt caches hit across turns.
/// Automatically falls back to a fresh session with `history_prompt` if a saved session has expired.
#[allow(clippy::too_many_arguments)]
pub async fn stream_cli_agent_turn_resumable(
    driver: &str,
    project_dir: &Path,
    harness_root: &Path,
    raw_user_prompt: &str,
    history_prompt: &str,
    permission_mode: &str,
    options: AgentRunOptions,
    tx: tokio::sync::mpsc::Sender<AgentStreamEvent>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> VhResult<AgentTurnResult> {
    // Pre-flight auth check so an unauthenticated CLI fails fast with clear guidance instead of hanging 60s on OAuth.
    let driver_owned = driver.to_string();
    let preflight_signed_in = tokio::task::spawn_blocking(move || {
        let bin = match driver_owned.as_str() {
            "claude" | "agy" | "codex" => which::which(&driver_owned).ok(),
            _ => None,
        };
        bin.map(|p| probe_cli_auth(&driver_owned, &p).0)
    })
    .await
    .ok()
    .flatten();

    if preflight_signed_in == Some(Some(false)) {
        let (friendly, login_cmd) = match driver {
            "claude" => ("Claude Code", "claude auth login"),
            "agy" => ("Antigravity CLI", "agy login"),
            "codex" => ("Codex CLI", "codex login"),
            other => (other, other),
        };
        let msg = format!(
            "{friendly} isn't signed in yet. Open **Settings → AI director** and click **Sign in** (or run `{login_cmd}` in a terminal), or switch to an agent that's already signed in."
        );
        let turn = AgentTurnResult {
            ok: false,
            driver: driver.to_string(),
            output: msg.clone(),
            stderr: msg,
            duration_ms: 0,
            session_id: None,
            usage: None,
            resumed: false,
        };
        emit_done_event(&tx, &turn).await;
        return Ok(turn);
    }

    let resume_id = if matches!(driver, "claude" | "agy" | "codex") {
        load_resumable_session(project_dir, driver)
    } else {
        None
    };

    if let Some(sid) = resume_id {
        let attempt = run_stream_once(
            driver,
            project_dir,
            harness_root,
            raw_user_prompt,
            Some(&sid),
            permission_mode,
            &options,
            &tx,
            &mut cancel_rx,
            false,
        )
        .await?;
        let mut attempt = attempt;
        if driver == "claude" {
            keep_turn_cost_only(project_dir, Some(&sid), &mut attempt);
        }

        let was_cancelled = !attempt.ok && attempt.stderr == "Cancelled by user";
        if attempt.ok || was_cancelled || !attempt.output.trim().is_empty() {
            if attempt.ok {
                save_driver_session(
                    project_dir,
                    driver,
                    attempt.session_id.as_deref().or(Some(&sid)),
                );
            }
            if !was_cancelled {
                emit_done_event(&tx, &attempt).await;
            }
            return Ok(attempt);
        }

        // Stale or invalid session ID: clear and cleanly retry once as a fresh session with full history.
        clear_driver_sessions(project_dir);
        let _ = tx
            .send(AgentStreamEvent {
                kind: "status".into(),
                label: "Starting a fresh session…".into(),
                detail: None,
                tool_name: None,
                tool_id: None,
                elapsed_ms: attempt.duration_ms,
                output: None,
                ok: None,
                usage: None,
                resumed: Some(false),
                batch_done: None,
            })
            .await;
    }

    let fresh = run_stream_once(
        driver,
        project_dir,
        harness_root,
        history_prompt,
        None,
        permission_mode,
        &options,
        &tx,
        &mut cancel_rx,
        true,
    )
    .await?;
    let mut fresh = fresh;
    if driver == "claude" {
        keep_turn_cost_only(project_dir, None, &mut fresh);
    }

    let was_cancelled = !fresh.ok && fresh.stderr == "Cancelled by user";
    if fresh.ok {
        save_driver_session(project_dir, driver, fresh.session_id.as_deref());
    }
    if !was_cancelled {
        emit_done_event(&tx, &fresh).await;
    }
    Ok(fresh)
}

async fn emit_done_event(tx: &tokio::sync::mpsc::Sender<AgentStreamEvent>, turn: &AgentTurnResult) {
    let _ = tx
        .send(AgentStreamEvent {
            kind: "done".into(),
            label: if turn.ok {
                "Done".into()
            } else {
                "Finished with error".into()
            },
            detail: if !turn.ok && !turn.stderr.is_empty() {
                Some(truncate_str(&turn.stderr, 240))
            } else {
                None
            },
            tool_name: None,
            tool_id: None,
            elapsed_ms: turn.duration_ms,
            output: Some(turn.output.clone()),
            ok: Some(turn.ok),
            usage: turn.usage.clone(),
            resumed: Some(turn.resumed),
            batch_done: None,
        })
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn run_stream_once(
    driver: &str,
    project_dir: &Path,
    harness_root: &Path,
    prompt_body: &str,
    resume_session_id: Option<&str>,
    permission_mode: &str,
    options: &AgentRunOptions,
    tx: &tokio::sync::mpsc::Sender<AgentStreamEvent>,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
    wrap_with_harness_prompt: bool,
) -> VhResult<AgentTurnResult> {
    let started = Instant::now();
    let resumed = resume_session_id.is_some();
    // Media tags can change between turns, so every turn (fresh or resumed) restates them.
    let prompt_body = with_media_roles(project_dir, prompt_body);
    let effective_prompt = if wrap_with_harness_prompt {
        build_harness_prompt(project_dir, harness_root, &prompt_body)
    } else {
        prompt_body
    };
    let is_full_access = permission_mode != "supervised";
    let (clean_dir, clean_root, mcp_cfg_arg) = prepare_mcp_and_paths(project_dir, harness_root);
    let model_opt = sanitize_cli_option(options.model.as_deref());
    let effort_opt = sanitize_cli_option(options.effort.as_deref());
    let (model_opt, effort_opt) = if driver == "agy" {
        crate::agent_catalog::agy_model_and_effort(model_opt, effort_opt)
    } else {
        (model_opt, effort_opt)
    };

    let startup_label = match (driver, resumed) {
        ("claude", true) => "Resuming Claude Code session (prompt cache warm)…".to_string(),
        ("claude", false) => "Starting Claude Code (Zeiko MCP)…".to_string(),
        ("agy", true) => "Resuming Antigravity session…".to_string(),
        ("agy", false) => "Starting Antigravity CLI…".to_string(),
        ("codex", true) => "Resuming Codex session…".to_string(),
        ("codex", false) => "Starting Codex CLI…".to_string(),
        (other, _) => format!("Starting {other}…"),
    };
    let _ = tx
        .send(AgentStreamEvent {
            kind: "status".into(),
            label: startup_label,
            detail: None,
            tool_name: None,
            tool_id: None,
            elapsed_ms: started.elapsed().as_millis() as u64,
            output: None,
            ok: None,
            usage: None,
            resumed: Some(resumed),
            batch_done: None,
        })
        .await;

    let is_stream_json = matches!(driver, "claude" | "agy" | "codex");
    let mut stdin_prompt: Option<&str> = None;
    let mut cmd = match driver {
        "claude" => {
            let mut c = build_cli_command("claude");
            if let Some(sid) = resume_session_id {
                c.args(["--resume", sid]);
            }
            if let Some(m) = &model_opt {
                c.args(["--model", m]);
            }
            if let Some(ef) = &effort_opt {
                c.args(["--effort", ef]);
            }
            c.args(["--mcp-config", &mcp_cfg_arg]);
            c.args(focused_claude_args(project_dir, harness_root));
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--dangerously-skip-permissions"]);
            } else {
                c.args(["--permission-mode", "acceptEdits"]);
            }
            // The prompt goes in on stdin, which stays open so messages typed mid-run reach Claude at its next step.
            c.args([
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--input-format",
                "stream-json",
                "-p",
            ]);
            c
        }
        "agy" => {
            refresh_agy_mcp(harness_root);
            let mut c = build_cli_command("agy");
            if let Some(sid) = resume_session_id {
                c.args(["--conversation", sid]);
            }
            if let Some(m) = &model_opt {
                c.args(["--model", m]);
            }
            if let Some(ef) = &effort_opt {
                c.args(["--effort", ef]);
            }
            for d in workspace_dirs(&clean_root, harness_root) {
                c.args(["--add-dir", &d]);
            }
            if is_full_access {
                c.args(["--mode", "auto", "--dangerously-skip-permissions"]);
            } else {
                c.args(["--mode", "accept-edits"]);
            }
            c.args(["--output-format", "stream-json", "-p", &effective_prompt]);
            c
        }
        "codex" => {
            let mut c = build_cli_command("codex");
            c.arg("exec");
            if let Some(sid) = resume_session_id {
                c.arg("resume");
                c.args(["--json", "--skip-git-repo-check"]);
                if let Some(m) = &model_opt {
                    c.args(["--model", m]);
                }
                if let Some(ef) = &effort_opt {
                    c.args(["-c", &format!("model_reasoning_effort=\"{ef}\"")]);
                }
                if is_full_access {
                    c.arg("--full-auto");
                }
                c.args([sid, "-"]);
            } else {
                c.args(["--json", "--skip-git-repo-check"]);
                if let Some(m) = &model_opt {
                    c.args(["--model", m]);
                }
                if let Some(ef) = &effort_opt {
                    c.args(["-c", &format!("model_reasoning_effort=\"{ef}\"")]);
                }
                if is_full_access {
                    c.arg("--full-auto");
                }
                c.arg("-");
            }
            stdin_prompt = Some(&effective_prompt);
            c
        }
        other => {
            return Err(VhError::Config(format!(
                "Unknown CLI driver '{other}'. Expected one of: claude, agy, codex"
            )));
        }
    };

    configure_cli_env_and_flags(&mut cmd);

    let steerable = driver == "claude";
    let mut child = cmd
        .current_dir(&clean_dir)
        .stdin(if stdin_prompt.is_some() || steerable { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| VhError::Worker {
            provider: driver.to_string(),
            message: format!("Failed to spawn local CLI '{driver}': {e}"),
        })?;

    // Claude: write the prompt and keep stdin open for mid-run messages until the turn's result arrives.
    let mut steer_stdin = None;
    let mut steering = None;
    if steerable {
        if let Some(mut pipe) = child.stdin.take() {
            if pipe.write_all(claude_user_line(&effective_prompt).as_bytes()).await.is_ok() && pipe.flush().await.is_ok() {
                steer_stdin = Some(pipe);
                steering = Some(register_steering(project_dir));
            }
        }
    }

    if let (Some(prompt_txt), Some(mut stdin_pipe)) = (stdin_prompt, child.stdin.take()) {
        let bytes = prompt_txt.as_bytes().to_vec();
        tokio::spawn(async move {
            let _ = stdin_pipe.write_all(&bytes).await;
            let _ = stdin_pipe.shutdown().await;
        });
    }

    let stdout = child.stdout.take().ok_or_else(|| VhError::Worker {
        provider: driver.to_string(),
        message: "Failed to capture CLI stdout".to_string(),
    })?;
    let stderr = child.stderr.take();

    // Drain stderr concurrently, keeping up to 4KB AND forwarding meaningful lines live so auth prompts / errors never hide silently!
    let (stderr_line_tx, mut stderr_line_rx) = tokio::sync::mpsc::channel::<String>(32);
    let stderr_task = tokio::spawn(async move {
        const MAX_STDERR_BYTES: usize = 4096;
        let mut kept = Vec::new();
        if let Some(err_pipe) = stderr {
            let mut err_lines = BufReader::new(err_pipe).lines();
            while let Ok(Some(line)) = err_lines.next_line().await {
                let bytes = line.as_bytes();
                if kept.len() < MAX_STDERR_BYTES {
                    let take = (MAX_STDERR_BYTES - kept.len()).min(bytes.len());
                    kept.extend_from_slice(&bytes[..take]);
                    if kept.len() < MAX_STDERR_BYTES {
                        kept.push(b'\n');
                    }
                }
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    let _ = stderr_line_tx.try_send(trimmed.to_string());
                }
            }
        }
        kept
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut parse_state = StreamParseState::default();
    let mut cancelled = false;
    let mut last_activity = Instant::now();
    let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(7));
    heartbeat.tick().await; // consume immediate first tick
    let driver_label = match driver {
        "claude" => "Claude Code",
        "agy" => "Antigravity",
        "codex" => "Codex CLI",
        other => other,
    };
    let mut stderr_open = true;

    loop {
        tokio::select! {
            biased;
            _ = &mut *cancel_rx => {
                cancelled = true;
                let _ = child.kill().await;
                let _ = child.wait().await;
                let _ = tx
                    .send(AgentStreamEvent {
                        kind: "error".into(),
                        label: "Cancelled by user".into(),
                        detail: None,
                        tool_name: None,
                        tool_id: None,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        output: None,
                        ok: Some(false),
                        usage: None,
                        resumed: Some(resumed),
                        batch_done: None,
                    })
                    .await;
                break;
            }
            err_opt = stderr_line_rx.recv(), if stderr_open => {
                match err_opt {
                    Some(err_line) => {
                        let lower = err_line.to_ascii_lowercase();
                        let is_noisy_debug = lower.starts_with("debugger listening")
                            || lower.starts_with("experimentalwarning")
                            || lower.contains("deprecationwarning");
                        if !is_noisy_debug {
                            last_activity = Instant::now();
                            let _ = tx
                                .send(AgentStreamEvent {
                                    kind: "status".into(),
                                    label: truncate_str(&err_line, 160),
                                    detail: None,
                                    tool_name: None,
                                    tool_id: None,
                                    elapsed_ms: started.elapsed().as_millis() as u64,
                                    output: None,
                                    ok: None,
                                    usage: None,
                                    resumed: Some(resumed),
                                    batch_done: None,
                                })
                                .await;
                        }
                    }
                    None => stderr_open = false,
                }
            }
            msg = async { steering.as_mut().unwrap().1.recv().await }, if steering.is_some() && steer_stdin.is_some() => {
                if let Some((text, ack)) = msg {
                    let written = match steer_stdin.as_mut() {
                        Some(pipe) => {
                            pipe.write_all(claude_user_line(&text).as_bytes()).await.is_ok() && pipe.flush().await.is_ok()
                        }
                        None => false,
                    };
                    let _ = ack.send(written);
                    if written {
                        last_activity = Instant::now();
                        let _ = tx
                            .send(AgentStreamEvent {
                                kind: "steer".into(),
                                label: text,
                                detail: None,
                                tool_name: None,
                                tool_id: None,
                                elapsed_ms: started.elapsed().as_millis() as u64,
                                output: None,
                                ok: None,
                                usage: None,
                                resumed: Some(resumed),
                                batch_done: None,
                            })
                            .await;
                    }
                }
            }
            _ = heartbeat.tick() => {
                if last_activity.elapsed().as_secs() >= 6 {
                    let secs = started.elapsed().as_secs();
                    let _ = tx
                        .send(AgentStreamEvent {
                            kind: "status".into(),
                            label: format!("Waiting for {driver_label}… ({secs}s)"),
                            detail: None,
                            tool_name: None,
                            tool_id: None,
                            elapsed_ms: started.elapsed().as_millis() as u64,
                            output: None,
                            ok: None,
                            usage: None,
                            resumed: Some(resumed),
                            batch_done: None,
                        })
                        .await;
                }
            }
            line_res = lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        let elapsed = started.elapsed().as_millis() as u64;
                        if driver == "claude" {
                            crate::usage::note_claude_line(harness_root, &line);
                        }
                        let events = parse_agent_stdout_line(&line, is_stream_json, elapsed, &mut parse_state);
                        // The turn is over: close stdin so Claude exits; later messages are queued instead.
                        if steer_stdin.is_some() && is_result_line(&line) {
                            steer_stdin = None;
                            if let Some((_, rx)) = steering.as_mut() {
                                rx.close();
                                while let Ok((_, ack)) = rx.try_recv() {
                                    let _ = ack.send(false);
                                }
                            }
                            steering = None;
                        }
                        if !events.is_empty() {
                            last_activity = Instant::now();
                            for ev in events {
                                let _ = tx.send(ev).await;
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        }
    }

    if cancelled {
        stderr_task.abort();
        return Ok(AgentTurnResult {
            ok: false,
            driver: driver.to_string(),
            output: String::new(),
            stderr: "Cancelled by user".to_string(),
            duration_ms: started.elapsed().as_millis() as u64,
            session_id: parse_state.session_id,
            usage: if parse_state.usage.is_empty() {
                None
            } else {
                Some(parse_state.usage)
            },
            resumed,
        });
    }

    let exit_status = child.wait().await.ok();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stderr_str = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    let duration_ms = started.elapsed().as_millis() as u64;
    let ok = exit_status.map(|s| s.success()).unwrap_or(false) && !parse_state.result_is_error;

    let output_text = if let Some(res) = parse_state.final_result {
        res
    } else if !parse_state.last_text.is_empty() {
        parse_state.last_text
    } else if !parse_state.raw_lines.is_empty() {
        parse_state.raw_lines.join("\n").trim().to_string()
    } else if !ok && !stderr_str.is_empty() {
        stderr_str.clone()
    } else {
        String::new()
    };

    Ok(AgentTurnResult {
        ok,
        driver: driver.to_string(),
        output: output_text,
        stderr: stderr_str,
        duration_ms,
        session_id: parse_state.session_id,
        usage: if parse_state.usage.is_empty() {
            None
        } else {
            Some(parse_state.usage)
        },
        resumed,
    })
}

#[cfg(test)]
mod tests {

    /// Live check against the real Claude Code CLI (costs a few Haiku tokens):
    /// `cargo test -p vh-core steers_a_live_claude_run -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn steers_a_live_claude_run() {
        let root = std::env::temp_dir().join(format!("zeiko_steer_{}", std::process::id()));
        let proj = root.join("projects").join("steer");
        std::fs::create_dir_all(proj.join(".vh-cache")).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(512);
        let (_cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        let proj_bg = proj.clone();
        let steer = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(12)).await;
            steer_agent(&proj_bg, "Also end your final reply with the word BANANA.").await
        });
        let run = stream_cli_agent_turn_resumable(
            "claude",
            &proj,
            &root,
            "Use Bash to run `sleep 10 && echo first`, then `sleep 10 && echo second`, one after the other. Then reply in one line.",
            "Use Bash to run `sleep 10 && echo first`, then `sleep 10 && echo second`, one after the other. Then reply in one line.",
            "full-access",
            AgentRunOptions { model: Some("haiku".into()), effort: None },
            tx,
            cancel_rx,
        );
        let turn = run.await.unwrap();
        let delivered = steer.await.unwrap();
        let mut kinds = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            kinds.push(ev.kind.clone());
        }
        println!("delivered={delivered} ok={} output={:?}", turn.ok, turn.output);
        assert!(delivered, "steer was not accepted");
        assert!(kinds.iter().any(|k| k == "steer"));
        assert!(turn.output.contains("BANANA"), "reply ignored the steer: {}", turn.output);
        assert!(!steer_agent(&proj, "after the end").await, "finished runs must refuse steering");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn agy_connection_is_read_from_the_file_agy_mcp_add_writes() {
        let home = std::env::temp_dir().join(format!("vh-agy-mcp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let cfg = home.join(".gemini").join("config").join("mcp_config.json");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        let bin = home.join("zeiko-mcp.exe");
        std::fs::write(&bin, "").unwrap();
        let write = |entry: serde_json::Value| {
            std::fs::write(&cfg, serde_json::json!({ "mcpServers": entry }).to_string()).unwrap();
        };

        assert!(!agy_zeiko_connected(&home));
        write(serde_json::json!({ "cutroom": { "command": bin } }));
        assert!(!agy_zeiko_connected(&home));
        write(serde_json::json!({ "zeiko": { "command": bin, "disabled": false } }));
        assert!(agy_zeiko_connected(&home));
        write(serde_json::json!({ "zeiko": { "command": bin, "disabled": true } }));
        assert!(!agy_zeiko_connected(&home));
        write(serde_json::json!({ "zeiko": { "command": home.join("gone.exe") } }));
        assert!(!agy_zeiko_connected(&home));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn describes_preview_and_draft_ops() {
        let p = serde_json::json!({"op":"preview_frames","args":{"times_ms":[100,200,300]}});
        assert_eq!(describe_zeiko_op(&p).0, "Previewing frames at 3 moments");
        let d = serde_json::json!({"op":"render_composite","args":{"draft":true}});
        assert_eq!(describe_zeiko_op(&d).0, "Rendering quick draft (540p)");
        let f = serde_json::json!({"op":"render_composite","args":{}});
        assert_ne!(describe_zeiko_op(&f).0, "Rendering quick draft (540p)");
    }
    use super::*;

    #[test]
    fn parses_claude_stream_json_events() {
        let mut st = StreamParseState::default();

        let init = r#"{"type":"system","subtype":"init","session_id":"sess_abc123","tools":[]}"#;
        let evs = parse_agent_stdout_line(init, true, 120, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "status");
        assert_eq!(evs[0].label, "Connected · Zeiko MCP tools ready");
        assert_eq!(st.session_id.as_deref(), Some("sess_abc123"));

        let res_line = r#"{"type":"result","session_id":"sess_abc123","result":"All set","total_cost_usd":0.042,"usage":{"input_tokens":1200,"cache_read_input_tokens":9800,"output_tokens":450}}"#;
        let _ = parse_agent_stdout_line(res_line, true, 800, &mut st);
        assert_eq!(st.usage.input_tokens, Some(1200));
        assert_eq!(st.usage.cache_read_tokens, Some(9800));
        assert_eq!(st.usage.output_tokens, Some(450));
        assert_eq!(st.usage.total_cost_usd, Some(0.042));

        // Verify session store resumes same driver and resets on model switch
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = std::env::temp_dir().join(format!("zeiko_sess_{}_{}", std::process::id(), nonce));
        std::fs::create_dir_all(&tmp).unwrap();
        // Claude's cost covers the whole session; each turn keeps only its own share.
        let turn = |sid: &str, total: f64| AgentTurnResult {
            ok: true,
            driver: "claude".into(),
            output: String::new(),
            stderr: String::new(),
            duration_ms: 1,
            session_id: Some(sid.into()),
            usage: Some(AgentUsage { total_cost_usd: Some(total), ..Default::default() }),
            resumed: false,
        };
        let mut first = turn("sess_cost", 3.0);
        keep_turn_cost_only(&tmp, None, &mut first);
        assert_eq!(first.usage.as_ref().unwrap().total_cost_usd, Some(3.0));
        let mut second = turn("sess_cost", 3.75);
        keep_turn_cost_only(&tmp, Some("sess_cost"), &mut second);
        assert!((second.usage.as_ref().unwrap().total_cost_usd.unwrap() - 0.75).abs() < 1e-9);

        save_driver_session(&tmp, "claude", Some("sess_abc123"));
        assert_eq!(
            load_resumable_session(&tmp, "claude").as_deref(),
            Some("sess_abc123")
        );
        assert_eq!(load_resumable_session(&tmp, "codex"), None);
        save_driver_session(&tmp, "codex", Some("thread_1"));
        assert_eq!(load_resumable_session(&tmp, "claude"), None);
        clear_driver_sessions(&tmp);
        assert_eq!(load_resumable_session(&tmp, "codex"), None);
        let _ = std::fs::remove_dir_all(&tmp);

        let tool_call = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Checking project state and rendering."},{"type":"tool_use","name":"mcp__zeiko__zeiko_execute","input":{"project_dir":".","actions":[{"op":"read_skill","args":{"name":"hormozi-viral"}},{"op":"capture_url","args":{"url":"https://example.com"}},{"op":"write_overlay_scene","args":{"scene_id":"hero_card"}},{"op":"render_composite","args":{}}]}}]}}"#;
        let evs = parse_agent_stdout_line(tool_call, true, 450, &mut st);
        assert_eq!(evs.len(), 5);
        assert_eq!(evs[0].kind, "text");
        assert_eq!(evs[1].kind, "tool_start");
        assert_eq!(evs[1].label, "Loading style skill: hormozi-viral");
        assert_eq!(
            evs[2].label,
            "Capturing live website B-roll (https://example.com)"
        );
        assert_eq!(evs[3].label, "Rendering transparent overlay (hero_card)");
        assert_eq!(evs[4].label, "Rendering final MP4 + 6-frame QA sheet");

        let read_qa = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"C:\\proj\\qa\\contact_123.png"}}]}}"#;
        let evs = parse_agent_stdout_line(read_qa, true, 800, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].label, "Inspecting visual QA contact sheet");

        let user_res = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#;
        let evs = parse_agent_stdout_line(user_res, true, 900, &mut st);
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].kind, "tool_done");
        assert_eq!(evs[1].kind, "refresh");

        let final_res = r#"{"type":"result","subtype":"success","is_error":false,"result":"All done! Rendered master.mp4."}"#;
        let evs = parse_agent_stdout_line(final_res, true, 1200, &mut st);
        assert!(evs.is_empty());
        assert_eq!(
            st.final_result.as_deref(),
            Some("All done! Rendered master.mp4.")
        );
    }

    #[test]
    fn maps_remaining_tool_labels() {
        let sfx = describe_tool_use(
            "mcp__zeiko__zeiko_execute",
            Some(&serde_json::json!({
                "actions": [
                    { "op": "list_skills", "args": {} },
                    { "op": "list_project_state", "args": {} },
                    { "op": "fix_subtitles", "args": {} },
                    { "op": "fetch_sfx", "args": { "query": "whoosh swoosh" } },
                    { "op": "set_zooms", "args": {} },
                    { "op": "save_edit_plan", "args": {} },
                    { "op": "qa", "args": {} },
                    { "op": "export_otio", "args": {} }
                ]
            })),
        );
        let labels: Vec<&str> = sfx.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Listing Zeiko creator skills",
                "Inspecting clips, transcript & SFX library",
                "Fixing subtitles & cutting retakes",
                "Downloading royalty-free SFX (whoosh swoosh)",
                "Setting camera pan & zoom keyframes",
                "Saving multi-track edit plan",
                "Running QA checks",
                "Running Zeiko op: export_otio",
            ]
        );

        let search = describe_tool_use("mcp__zeiko__zeiko_search", None);
        assert_eq!(search[0].0, "Searching Zeiko SDK & presets");

        let write = describe_tool_use(
            "Write",
            Some(&serde_json::json!({ "file_path": "/tmp/edit_plan.json" })),
        );
        assert_eq!(write[0].0, "Updating edit_plan.json");

        let bash = describe_tool_use(
            "Bash",
            Some(&serde_json::json!({ "command": "ffmpeg -version" })),
        );
        assert_eq!(bash[0].0, "Running command");
        assert_eq!(bash[0].1.as_deref(), Some("ffmpeg -version"));
    }

    #[test]
    fn streams_full_tool_input_and_results_with_ids() {
        let mut st = StreamParseState::default();
        let long_cmd = format!("ffmpeg -i in.mp4 {} out.mp4", "-vf scale=1080:1920 ".repeat(20));
        let start = serde_json::json!({
            "type": "assistant",
            "message": { "content": [
                { "type": "text", "text": "First I'll check the footage.\nThen render." },
                { "type": "tool_use", "id": "tu_1", "name": "Bash", "input": { "command": long_cmd, "description": "Render vertical cut" } },
                { "type": "tool_use", "id": "tu_2", "name": "mcp__nanobanana__generate_image", "input": { "prompt": "neon barber pole" } }
            ]}
        });
        let evs = parse_agent_stdout_line(&start.to_string(), true, 10, &mut st);
        assert_eq!(evs[0].kind, "text");
        assert!(evs[0].label.contains("\n"), "narration keeps its line breaks");
        assert_eq!(evs[1].label, "Render vertical cut");
        assert_eq!(evs[1].detail.as_deref(), Some(long_cmd.trim()));
        assert_eq!(evs[1].tool_id.as_deref(), Some("tu_1"));
        assert_eq!(evs[2].label, "nanobanana · generate image");
        assert!(evs[2].detail.as_deref().unwrap().contains("neon barber pole"));

        let done = serde_json::json!({
            "type": "user",
            "message": { "content": [
                { "type": "tool_result", "tool_use_id": "tu_2", "content": [{ "type": "text", "text": "saved assets/pole.png" }] },
                { "type": "tool_result", "tool_use_id": "tu_1", "is_error": true, "content": "ffmpeg: no such file" }
            ]}
        });
        let evs = parse_agent_stdout_line(&done.to_string(), true, 20, &mut st);
        assert_eq!(evs[0].tool_id.as_deref(), Some("tu_2"));
        assert_eq!(evs[0].detail.as_deref(), Some("saved assets/pole.png"));
        assert_eq!(evs[1].tool_id.as_deref(), Some("tu_1"));
        assert_eq!(evs[1].ok, Some(false));
        assert_eq!(evs[1].batch_done, None);
        assert_eq!(evs[2].kind, "refresh");

        let batch_err = serde_json::json!({
            "ok": false, "failed": "read_skill", "error": "Invalid skill name: ''",
            "finished": [{ "op": "list_project_state", "result": { "raw": ["a.mov"] } }, { "op": "review_takes", "result": {} }],
            "not_run": ["read_skill"]
        });
        let done = serde_json::json!({
            "type": "user",
            "message": { "content": [
                { "type": "tool_result", "tool_use_id": "tu_3", "is_error": true, "content": [{ "type": "text", "text": batch_err.to_string() }] }
            ]}
        });
        let evs = parse_agent_stdout_line(&done.to_string(), true, 30, &mut st);
        assert_eq!(evs[0].batch_done, Some(2));
        assert_eq!(
            evs[0].detail.as_deref(),
            Some("read_skill failed: Invalid skill name: ''\nFinished before it: list_project_state, review_takes\nNot run: read_skill")
        );
    }

    #[test]
    fn parses_claude_partial_stream_events_and_thinking() {
        let mut st = StreamParseState::default();

        let think_start = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}}"#;
        let evs = parse_agent_stdout_line(think_start, true, 50, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "thinking");
        assert_eq!(evs[0].label, "Thinking…");

        let think_delta = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Planning scenes."}}}"#;
        let evs = parse_agent_stdout_line(think_delta, true, 70, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "thinking");
        assert_eq!(evs[0].detail.as_deref(), Some("Planning scenes."));

        let tool_prep = r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"tu_9","name":"Write"}}}"#;
        let evs = parse_agent_stdout_line(tool_prep, true, 90, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "status");
        assert_eq!(evs[0].label, "Preparing: Updating file…");

        let txt_d1 = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Building your "}}}"#;
        let txt_d2 = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"explainer scenes."}}}"#;
        let e1 = parse_agent_stdout_line(txt_d1, true, 120, &mut st);
        let e2 = parse_agent_stdout_line(txt_d2, true, 140, &mut st);
        assert_eq!(e1[0].kind, "status");
        assert_eq!(e1[0].label, "Building your");
        assert_eq!(e2[0].kind, "status");
        assert_eq!(e2[0].label, "Building your explainer scenes.");

        let compact = r#"{"type":"system","subtype":"compact_boundary"}"#;
        let ec = parse_agent_stdout_line(compact, true, 200, &mut st);
        assert_eq!(ec[0].kind, "status");
        assert_eq!(ec[0].label, "Compacting conversation context…");
    }

    #[test]
    fn parses_codex_stream_json_events() {
        let mut st = StreamParseState::default();

        let started = r#"{"type":"thread.started","thread_id":"thr_codex_42"}"#;
        let evs = parse_agent_stdout_line(started, true, 50, &mut st);
        assert_eq!(st.session_id.as_deref(), Some("thr_codex_42"));
        assert_eq!(evs[0].kind, "status");
        assert_eq!(evs[0].label, "Connected · Codex ready");

        let turn_start = r#"{"type":"turn.started"}"#;
        let evs = parse_agent_stdout_line(turn_start, true, 80, &mut st);
        assert_eq!(evs[0].label, "Thinking…");

        let reasoning = r#"{"type":"item.completed","item":{"id":"r1","type":"reasoning","text":"Checking transcript timings first."}}"#;
        let evs = parse_agent_stdout_line(reasoning, true, 120, &mut st);
        assert_eq!(evs[0].kind, "thinking");
        assert_eq!(evs[0].detail.as_deref(), Some("Checking transcript timings first."));
        assert_eq!(evs[0].ok, Some(true));

        let cmd_start = r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"ffmpeg -version","status":"in_progress"}}"#;
        let cmd_done = r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","command":"ffmpeg -version","aggregated_output":"ffmpeg 7.1","exit_code":0,"status":"completed"}}"#;
        let e_start = parse_agent_stdout_line(cmd_start, true, 200, &mut st);
        let e_done = parse_agent_stdout_line(cmd_done, true, 300, &mut st);
        assert_eq!(e_start.len(), 1);
        assert_eq!(e_start[0].kind, "tool_start");
        assert_eq!(e_start[0].tool_id.as_deref(), Some("codex-c1"));
        assert_eq!(e_start[0].detail.as_deref(), Some("ffmpeg -version"));
        assert_eq!(e_done[0].kind, "tool_done");
        assert_eq!(e_done[0].ok, Some(true));
        assert_eq!(e_done[0].detail.as_deref(), Some("ffmpeg 7.1"));
        assert_eq!(e_done[1].kind, "refresh");

        let fc = r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","changes":[{"path":"scenes/hook/index.html","kind":"add"}],"status":"completed"}}"#;
        let e_fc = parse_agent_stdout_line(fc, true, 400, &mut st);
        assert_eq!(e_fc[0].kind, "tool_start");
        assert_eq!(e_fc[0].label, "Writing index.html");
        assert_eq!(e_fc[1].kind, "tool_done");
        assert_eq!(e_fc[2].kind, "refresh");

        let mcp = serde_json::json!({
            "type": "item.completed",
            "item": {
                "id": "m1",
                "type": "mcp_tool_call",
                "server": "zeiko",
                "tool": "zeiko_execute",
                "arguments": { "actions": [{ "op": "save_edit_plan", "args": {} }] },
                "result": { "content": [{ "type": "text", "text": "saved" }] },
                "status": "completed"
            }
        });
        let e_mcp = parse_agent_stdout_line(&mcp.to_string(), true, 500, &mut st);
        assert_eq!(e_mcp[0].kind, "tool_start");
        assert_eq!(e_mcp[0].label, "Saving multi-track edit plan");
        assert_eq!(e_mcp[1].kind, "tool_done");
        assert_eq!(e_mcp[1].detail.as_deref(), Some("saved"));

        let msg = r#"{"type":"item.completed","item":{"id":"a1","type":"agent_message","text":"Finished rendering the explainer."}}"#;
        let e_msg = parse_agent_stdout_line(msg, true, 600, &mut st);
        assert_eq!(e_msg[0].kind, "text");
        assert_eq!(e_msg[0].label, "Finished rendering the explainer.");

        let done = r#"{"type":"turn.completed","usage":{"input_tokens":4200,"cached_input_tokens":3100,"output_tokens":350}}"#;
        let _ = parse_agent_stdout_line(done, true, 700, &mut st);
        assert_eq!(st.usage.input_tokens, Some(4200));
        assert_eq!(st.usage.cache_read_tokens, Some(3100));
        assert_eq!(st.usage.output_tokens, Some(350));
        assert_eq!(
            st.final_result.as_deref(),
            Some("Finished rendering the explainer.")
        );
    }

    #[test]
    fn maps_multimodal_tool_labels_and_injects_brand_memory() {
        let multimodal = describe_tool_use(
            "mcp__zeiko__zeiko_execute",
            Some(&serde_json::json!({
                "actions": [
                    { "op": "render_slides", "args": { "deck_id": "ig_carousel_01" } },
                    { "op": "tts_kokoro", "args": { "voice": "af_heart" } },
                    { "op": "beat_detect", "args": { "input": "assets/music/gym_phonk.mp3" } },
                    { "op": "shot_sheets", "args": { "input": "raw/vlog.mp4" } },
                    { "op": "subject_matte", "args": { "mode": "video" } },
                    { "op": "fetch_wikimedia", "args": { "queries": ["marble bust"] } },
                    { "op": "qa_guardrails", "args": {} },
                    { "op": "read_brand_memory", "args": {} },
                    { "op": "save_brand_memory", "args": { "append_note": "Keep hooks under 2s" } }
                ]
            })),
        );
        let labels: Vec<&str> = multimodal.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Rendering carousel slides (ig_carousel_01)",
                "Generating local Kokoro voiceover (af_heart)",
                "Detecting music beats & drops (gym_phonk.mp3)",
                "Extracting shot contact sheets (vlog.mp4)",
                "Extracting foreground subject matte (video)",
                "Fetching Wikimedia stock visuals (marble bust)",
                "Running audio & visual QA guardrails",
                "Loading creator brand kit & rules",
                "Saving creator brand kit & rules",
            ]
        );

        let tmp = std::env::temp_dir().join(format!(
            "zeiko_agent_brand_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("brand.json"), r##"{"handle":"@testhandle","accent":"#FF5500"}"##).unwrap();
        std::fs::write(tmp.join("NOTES.md"), "- Always keep intros punchy\n").unwrap();
        std::fs::write(tmp.join("blacklist.md"), "- Never spam rgb-split\n").unwrap();

        std::fs::create_dir_all(tmp.join("skills")).unwrap();
        std::fs::write(
            tmp.join("skills").join("style_catalog.json"),
            r#"{"styles":[{"id":"canvas-minimal","skill":"canvas-minimal","name":"Canvas Minimal","tagline":"Editorial paper","formats":["16:9"]}]}"#,
        )
        .unwrap();

        // Brand kit is opt-in: nothing from it reaches the agent until the user shares it.
        let private = build_harness_prompt(&tmp.join("projects").join("demo"), &tmp, "Make a carousel");
        assert!(!private.contains("CREATOR BRAND KIT & PERMANENT RULES"));
        assert!(!private.contains("@testhandle"));
        assert!(private.contains("`canvas-minimal` (skill `canvas-minimal`) — Canvas Minimal"));
        assert!(private.contains("CHOOSING A STYLE"));

        crate::workspace::set_brand_kit_shared(&tmp, true).unwrap();
        let prompt = build_harness_prompt(&tmp.join("projects").join("demo"), &tmp, "Make a carousel");
        assert!(prompt.contains("CREATOR BRAND KIT & PERMANENT RULES"));
        assert!(prompt.contains("@testhandle"));
        assert!(prompt.contains("Always keep intros punchy"));
        assert!(prompt.contains("Never spam rgb-split"));
        assert!(prompt.contains("render_slides"));
        assert!(prompt.contains("tts_kokoro"));
        assert!(prompt.contains("save_brand_memory"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn director_gets_only_editing_tools_unless_the_user_opts_in() {
        let tmp = std::env::temp_dir().join(format!("vh_focus_{}", std::process::id()));
        let proj = tmp.join("projects").join("demo");
        std::fs::create_dir_all(proj.join(".vh-cache")).unwrap();
        crate::workspace::set_brand_kit_shared(&tmp, true).unwrap();
        let args = focused_claude_args(&proj, &tmp);
        assert_eq!(args[..2], ["--strict-mcp-config", "--tools"]);
        assert!(args[2].contains("Bash") && !args[2].contains("Cron"));
        crate::workspace::set_all_claude_tools(&tmp, true).unwrap();
        assert!(focused_claude_args(&proj, &tmp).is_empty());
        // One switch must not reset the other.
        assert!(crate::workspace::brand_kit_shared(&tmp));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_agy_stream_json_events() {
        let mut st = StreamParseState::default();

        // 1. init captures conversation_id and model/MCP readiness
        let init = r#"{"event":"init","conversation_id":"conv-agy-123","init":{"cwd":"/proj","model":"gemini-4-neon-high","tools":["run_command","read_file","zeiko_execute"]}}"#;
        let evs = parse_agent_stdout_line(init, true, 100, &mut st);
        assert_eq!(st.session_id.as_deref(), Some("conv-agy-123"));
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "status");
        assert!(evs[0].label.contains("gemini-4-neon-high"));

        // 2. user_input transitions off startup banner immediately
        let uin = r#"{"event":"step_update","step_update":{"conversation_id":"conv-agy-123","step_index":0,"state":"DONE","step_type":"user_input"}}"#;
        let evs = parse_agent_stdout_line(uin, true, 150, &mut st);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "status");
        assert_eq!(evs[0].label, "Reading prompt & planning…");

        // 3. streaming agent_response deltas show live status, then flush as markdown note on DONE
        let d1 = r#"{"event":"step_update","step_update":{"step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"Checking your "}}"#;
        let d2 = r#"{"event":"step_update","step_update":{"step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"transcript."}}"#;
        let d3 = r#"{"event":"step_update","step_update":{"step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"\n"}}"#;
        let e1 = parse_agent_stdout_line(d1, true, 200, &mut st);
        let e2 = parse_agent_stdout_line(d2, true, 250, &mut st);
        let e3 = parse_agent_stdout_line(d3, true, 300, &mut st);
        assert_eq!(e1[0].kind, "status");
        assert_eq!(e1[0].label, "Checking your");
        assert_eq!(e2[0].kind, "status");
        assert_eq!(e2[0].label, "Checking your transcript.");
        assert_eq!(e3[0].kind, "text");
        assert_eq!(e3[0].label, "Checking your transcript.");

        // 4. ACTIVE -> DONE tool step deduplicates tool_start and pairs tool_id cleanly
        let t_act1 = r#"{"event":"step_update","step_update":{"step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"ffmpeg -version","toolSummary":"Check FFmpeg version"}}}}"#;
        let t_act2 = r#"{"event":"step_update","step_update":{"step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"ffmpeg -version","toolSummary":"Check FFmpeg version"}}}}"#;
        let t_done = r#"{"event":"step_update","step_update":{"step_index":2,"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"ffmpeg -version"},"output":"ffmpeg version 7.1"}}}"#;
        let ea1 = parse_agent_stdout_line(t_act1, true, 400, &mut st);
        let ea2 = parse_agent_stdout_line(t_act2, true, 420, &mut st);
        let ed = parse_agent_stdout_line(t_done, true, 500, &mut st);
        assert_eq!(ea1.len(), 1);
        assert_eq!(ea1[0].kind, "tool_start");
        assert_eq!(ea1[0].label, "Check FFmpeg version");
        assert_eq!(ea1[0].tool_id.as_deref(), Some("agy-step-2"));
        assert!(ea2.is_empty(), "duplicate ACTIVE ticks should not emit duplicate rows");
        assert_eq!(ed.len(), 2);
        assert_eq!(ed[0].kind, "tool_done");
        assert_eq!(ed[0].tool_id.as_deref(), Some("agy-step-2"));
        assert_eq!(ed[0].ok, Some(true));
        assert_eq!(ed[0].detail.as_deref(), Some("ffmpeg version 7.1"));
        assert_eq!(ed[1].kind, "refresh");

        // 5. Fast single-DONE tool (no prior ACTIVE) backfills tool_start + unwraps call_mcp_tool
        let fast_mcp = serde_json::json!({
            "event": "step_update",
            "step_update": {
                "step_index": 3,
                "state": "DONE",
                "step_type": "tool",
                "tool_name": "call_mcp_tool",
                "tool_info": {
                    "name": "call_mcp_tool",
                    "parameters": {
                        "ServerName": "zeiko",
                        "ToolName": "zeiko_execute",
                        "Arguments": {
                            "actions": [
                                { "op": "render_scene_video", "args": { "scene_id": "scene-01-hook" } },
                                { "op": "render_composite", "args": { "output_name": "youtube-16x9" } }
                            ]
                        }
                    },
                    "output": "rendered ok"
                }
            }
        });
        let em = parse_agent_stdout_line(&fast_mcp.to_string(), true, 700, &mut st);
        assert_eq!(em.len(), 4);
        assert_eq!(em[0].kind, "tool_start");
        assert_eq!(em[0].label, "Rendering motion scene (scene-01-hook)");
        assert_eq!(em[1].kind, "tool_start");
        assert_eq!(em[1].label, "Rendering version: youtube-16x9");
        assert_eq!(em[2].kind, "tool_done");
        assert_eq!(em[2].tool_id.as_deref(), Some("agy-step-3"));
        assert_eq!(em[3].kind, "refresh");

        // 6. Tool error surfaces cleanly
        let err_tool = r#"{"event":"step_update","step_update":{"step_index":4,"state":"DONE","step_type":"tool","tool_name":"read_file","tool_info":{"name":"read_file","parameters":{"Path":"C:\\proj\\missing.json"},"error":{"type":"not_found","message":"File does not exist"}}}}"#;
        let ee = parse_agent_stdout_line(err_tool, true, 800, &mut st);
        assert_eq!(ee[0].kind, "tool_start");
        assert_eq!(ee[0].label, "Reading missing.json");
        assert_eq!(ee[1].kind, "tool_done");
        assert_eq!(ee[1].ok, Some(false));
        assert_eq!(ee[1].detail.as_deref(), Some("File does not exist"));

        // 7. Terminal result captures response + cache_read_tokens usage
        let res = r#"{"event":"result","result":{"conversation_id":"conv-agy-123","status":"SUCCESS","response":"Rendered both 16:9 and 9:16 exports!","duration_seconds":12.4,"num_turns":1,"usage":{"input_tokens":10418,"output_tokens":589,"thinking_tokens":551,"cache_read_tokens":8113,"total_tokens":11007}}}"#;
        let er = parse_agent_stdout_line(res, true, 900, &mut st);
        assert!(er.is_empty());
        assert!(!st.result_is_error);
        assert_eq!(
            st.final_result.as_deref(),
            Some("Rendered both 16:9 and 9:16 exports!")
        );
        assert_eq!(st.usage.input_tokens, Some(10418));
        assert_eq!(st.usage.cache_read_tokens, Some(8113));
        assert_eq!(st.usage.output_tokens, Some(589));

        assert_eq!(sanitize_cli_option(Some("gemini-4-neon-high")).as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(sanitize_cli_option(Some("--inject")), None);
        assert_eq!(sanitize_cli_option(Some("bad value; rm")), None);
        assert!(models_for_agent("claude").iter().all(|m| m.label.ends_with(|c: char| c.is_ascii_digit())));
        assert!(!models_for_agent("agy").is_empty());
        assert!(!models_for_agent("codex").is_empty());
        assert!(models_for_agent("gemini").is_empty());
    }
}
