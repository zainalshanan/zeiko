//! Cutroom-managed MCP integrations (`integrations.json` at the harness root) plus read-only
//! detection of MCP servers the user already configured in Claude Code / Antigravity CLI.
//!
//! Managed servers are merged into the per-project `mcp-config.json` handed to every agent run,
//! so connecting an image/video generator once makes it available to the AI Director everywhere.

use crate::{VhError, VhResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpIntegration {
    pub name: String,
    /// `"stdio"` (local command) or `"http"` (remote URL).
    #[serde(default = "default_transport")]
    pub transport: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_transport() -> String {
    "stdio".into()
}

fn default_enabled() -> bool {
    true
}

/// Secret-free view of a managed integration for the UI (env/header values never leave the machine).
#[derive(Debug, Clone, Serialize)]
pub struct McpIntegrationSummary {
    pub name: String,
    pub transport: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub env_keys: Vec<String>,
    pub header_keys: Vec<String>,
    pub enabled: bool,
}

impl From<&McpIntegration> for McpIntegrationSummary {
    fn from(i: &McpIntegration) -> Self {
        Self {
            name: i.name.clone(),
            transport: i.transport.clone(),
            command: i.command.clone(),
            args: i.args.clone(),
            url: i.url.clone(),
            env_keys: i.env.keys().cloned().collect(),
            header_keys: i.headers.keys().cloned().collect(),
            enabled: i.enabled,
        }
    }
}

/// An MCP server found in another tool's config (read-only, names and transport only).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DetectedMcpServer {
    pub name: String,
    pub source: String,
    pub transport: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct IntegrationsFile {
    #[serde(default)]
    servers: Vec<McpIntegration>,
}

pub fn integrations_path(harness_root: &Path) -> PathBuf {
    harness_root.join("integrations.json")
}

pub fn read_integrations(harness_root: &Path) -> Vec<McpIntegration> {
    fs::read_to_string(integrations_path(harness_root))
        .ok()
        .and_then(|s| serde_json::from_str::<IntegrationsFile>(&s).ok())
        .map(|f| f.servers)
        .unwrap_or_default()
}

fn write_integrations(harness_root: &Path, servers: &[McpIntegration]) -> VhResult<()> {
    let file = IntegrationsFile {
        servers: servers.to_vec(),
    };
    let pretty = serde_json::to_string_pretty(&file)?;
    fs::write(integrations_path(harness_root), format!("{pretty}\n"))?;
    Ok(())
}

pub fn is_valid_integration_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && name != "cutroom"
}

/// Insert or replace a managed integration. Empty env/header values keep the stored secret,
/// so the UI can edit a server without asking for its API key again.
pub fn upsert_integration(harness_root: &Path, mut incoming: McpIntegration) -> VhResult<McpIntegration> {
    if !is_valid_integration_name(&incoming.name) {
        return Err(VhError::Validation(format!(
            "Invalid integration name '{}': use letters, numbers, '-' or '_'",
            incoming.name
        )));
    }
    match incoming.transport.as_str() {
        "stdio" if incoming.command.as_deref().map(str::trim).unwrap_or("").is_empty() => {
            return Err(VhError::Validation("A local (stdio) integration needs a command".into()));
        }
        "http" if incoming.url.as_deref().map(str::trim).unwrap_or("").is_empty() => {
            return Err(VhError::Validation("A remote (http) integration needs a URL".into()));
        }
        "stdio" | "http" => {}
        other => return Err(VhError::Validation(format!("Unknown transport '{other}'"))),
    }

    let mut servers = read_integrations(harness_root);
    if let Some(existing) = servers.iter().find(|s| s.name == incoming.name) {
        for (k, v) in incoming.env.iter_mut() {
            if v.is_empty() {
                if let Some(old) = existing.env.get(k) {
                    *v = old.clone();
                }
            }
        }
        for (k, v) in incoming.headers.iter_mut() {
            if v.is_empty() {
                if let Some(old) = existing.headers.get(k) {
                    *v = old.clone();
                }
            }
        }
    }
    servers.retain(|s| s.name != incoming.name);
    servers.push(incoming.clone());
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    write_integrations(harness_root, &servers)?;
    Ok(incoming)
}

pub fn remove_integration(harness_root: &Path, name: &str) -> VhResult<bool> {
    let mut servers = read_integrations(harness_root);
    let before = servers.len();
    servers.retain(|s| s.name != name);
    if servers.len() == before {
        return Ok(false);
    }
    write_integrations(harness_root, &servers)?;
    Ok(true)
}

/// Enabled managed integrations in the `mcpServers` shape Claude Code's `--mcp-config` expects.
pub fn managed_mcp_servers(harness_root: &Path) -> Map<String, Value> {
    let mut out = Map::new();
    for s in read_integrations(harness_root).into_iter().filter(|s| s.enabled) {
        let entry = if s.transport == "http" {
            let mut v = json!({ "type": "http", "url": s.url.unwrap_or_default() });
            if !s.headers.is_empty() {
                v["headers"] = json!(s.headers);
            }
            v
        } else {
            let mut v = json!({ "command": s.command.unwrap_or_default(), "args": s.args });
            if !s.env.is_empty() {
                v["env"] = json!(s.env);
            }
            v
        };
        out.insert(s.name, entry);
    }
    out
}

fn transport_of(v: &Value) -> String {
    match v.get("type").and_then(Value::as_str) {
        Some("http") | Some("sse") | Some("streamable-http") => "http".into(),
        _ if v.get("url").is_some() || v.get("httpUrl").is_some() => "http".into(),
        _ => "stdio".into(),
    }
}

fn push_servers(out: &mut Vec<DetectedMcpServer>, servers: Option<&Value>, source: &str) {
    if let Some(Value::Object(map)) = servers {
        for (name, cfg) in map {
            out.push(DetectedMcpServer {
                name: name.clone(),
                source: source.to_string(),
                transport: transport_of(cfg),
            });
        }
    }
}

fn read_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
}

/// MCP servers configured in the user's Claude Code and Antigravity CLI settings (names only).
/// The image and video generators Cutroom's Integrations page has people add to Claude Code itself.
/// The director always gets these, even without the rest of the user's Claude tools.
pub fn is_media_generator(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("higgsfield") || name.contains("banana")
}

fn pick_media_generators(claude_config: &Value) -> serde_json::Map<String, Value> {
    let servers = claude_config.get("mcpServers").and_then(Value::as_object).cloned().unwrap_or_default();
    servers.into_iter().filter(|(name, _)| is_media_generator(name)).collect()
}

/// Every server for the director's run besides Cutroom's own: the ones added in Settings, plus
/// media generators signed in through Claude Code.
pub fn director_mcp_servers(harness_root: &Path) -> serde_json::Map<String, Value> {
    let mut servers = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .and_then(|h| read_json(&PathBuf::from(h).join(".claude.json")))
        .map(|cfg| pick_media_generators(&cfg))
        .unwrap_or_default();
    servers.extend(managed_mcp_servers(harness_root));
    servers
}

pub fn detect_external_mcp_servers(harness_root: &Path) -> Vec<DetectedMcpServer> {
    let mut out = Vec::new();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);

    if let Some(home) = &home {
        if let Some(cfg) = read_json(&home.join(".claude.json")) {
            push_servers(&mut out, cfg.get("mcpServers"), "Claude Code");
            // Project-scoped servers registered for the harness folder also reach the agent.
            if let Some(Value::Object(projects)) = cfg.get("projects") {
                let root_norm = normalize_path(harness_root);
                for (path, proj) in projects {
                    if normalize_path(Path::new(path)) == root_norm {
                        push_servers(&mut out, proj.get("mcpServers"), "Claude Code (this folder)");
                    }
                }
            }
        }
        for rel in [
            home.join(".gemini").join("antigravity-cli").join("settings.json"),
            home.join(".gemini").join("antigravity").join("mcp_config.json"),
        ] {
            if let Some(cfg) = read_json(&rel) {
                push_servers(&mut out, cfg.get("mcpServers"), "Antigravity CLI");
            }
        }
    }
    if let Some(cfg) = read_json(&harness_root.join(".mcp.json")) {
        push_servers(&mut out, cfg.get("mcpServers"), "Workspace .mcp.json");
    }
    out
}

fn normalize_path(p: &Path) -> String {
    p.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_media_generators_come_along_from_claude_code() {
        let cfg = serde_json::json!({ "mcpServers": {
            "higgsfield": { "type": "http", "url": "https://mcp.higgsfield.ai/mcp" },
            "rea": { "command": "rea" }
        }});
        let picked = pick_media_generators(&cfg);
        assert_eq!(picked.keys().collect::<Vec<_>>(), ["higgsfield"]);
    }

    fn tmp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vh-integrations-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn upsert_keeps_secret_when_value_blank_and_merges_into_mcp_config() {
        let root = tmp_root("upsert");
        let mut env = BTreeMap::new();
        env.insert("GOOGLE_AI_API_KEY".to_string(), "secret-1".to_string());
        upsert_integration(
            &root,
            McpIntegration {
                name: "nanobanana".into(),
                transport: "stdio".into(),
                command: Some("npx".into()),
                args: vec!["-y".into(), "@ycse/nanobanana-mcp@1.1.1".into()],
                url: None,
                env,
                headers: BTreeMap::new(),
                enabled: true,
            },
        )
        .unwrap();

        let mut blank = BTreeMap::new();
        blank.insert("GOOGLE_AI_API_KEY".to_string(), String::new());
        upsert_integration(
            &root,
            McpIntegration {
                name: "nanobanana".into(),
                transport: "stdio".into(),
                command: Some("npx".into()),
                args: vec!["-y".into(), "@ycse/nanobanana-mcp@1.1.1".into()],
                url: None,
                env: blank,
                headers: BTreeMap::new(),
                enabled: true,
            },
        )
        .unwrap();

        let servers = managed_mcp_servers(&root);
        assert_eq!(servers["nanobanana"]["env"]["GOOGLE_AI_API_KEY"], "secret-1");
        assert!(remove_integration(&root, "nanobanana").unwrap());
        assert!(managed_mcp_servers(&root).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_reserved_and_invalid_names() {
        assert!(!is_valid_integration_name("cutroom"));
        assert!(!is_valid_integration_name("bad name"));
        assert!(!is_valid_integration_name("../x"));
        assert!(is_valid_integration_name("higgs-field_2"));
    }
}
