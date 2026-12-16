use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolStatus {
    pub name: String,
    pub available: bool,
    pub path: Option<String>,
    pub detail: String,
}

impl ToolStatus {
    pub fn ready(name: &str) -> Self {
        Self {
            name: name.to_string(),
            available: true,
            path: Some(name.to_string()),
            detail: "available".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentReport {
    pub node: ToolStatus,
    pub pnpm: ToolStatus,
    pub python: ToolStatus,
    pub ffmpeg: ToolStatus,
    pub ffprobe: ToolStatus,
}

fn probe_tool(bin: &str, version_arg: &str) -> ToolStatus {
    match which::which(bin) {
        Ok(path) => {
            let output = Command::new(&path).arg(version_arg).output();
            match output {
                Ok(out) if out.status.success() => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let first = stdout
                        .lines()
                        .next()
                        .or_else(|| stderr.lines().next())
                        .unwrap_or("ok")
                        .trim()
                        .to_string();
                    // Windows Microsoft Store python stub returns empty/error or prints "Python was not found"
                    if first.to_lowercase().contains("python was not found") {
                        ToolStatus {
                            name: bin.into(),
                            available: false,
                            path: None,
                            detail: "Windows Store stub detected (Python not installed)".into(),
                        }
                    } else {
                        ToolStatus {
                            name: bin.into(),
                            available: true,
                            path: Some(path.to_string_lossy().into_owned()),
                            detail: first,
                        }
                    }
                }
                _ => ToolStatus {
                    name: bin.into(),
                    available: false,
                    path: Some(path.to_string_lossy().into_owned()),
                    detail: "Binary found but returned non-zero on version check".into(),
                },
            }
        }
        Err(_) => ToolStatus {
            name: bin.into(),
            available: false,
            path: None,
            detail: "Not found on PATH".into(),
        },
    }
}

pub fn inspect_environment() -> EnvironmentReport {
    let py = {
        let p3 = probe_tool("python3", "--version");
        if p3.available {
            p3
        } else {
            probe_tool("python", "--version")
        }
    };

    EnvironmentReport {
        node: probe_tool("node", "--version"),
        pnpm: probe_tool("pnpm", "--version"),
        python: py,
        ffmpeg: probe_tool("ffmpeg", "-version"),
        ffprobe: probe_tool("ffprobe", "-version"),
    }
}
