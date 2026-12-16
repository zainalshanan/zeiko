use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::{VhError, VhResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub job_id: String,
    pub stage: String,
    pub provider: String,
    pub project_dir: String,
    pub cache_key: String,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerResponse {
    pub ok: bool,
    pub job_id: String,
    pub provider: String,
    #[serde(default)]
    pub outputs: serde_json::Value,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

pub struct WorkerSupervisor {
    harness_root: PathBuf,
}

impl WorkerSupervisor {
    pub fn new(harness_root: PathBuf) -> Self {
        Self { harness_root }
    }

    /// Auto-locate the VideoHarness root (contains `workers/ts` and `workers/py`).
    pub fn discover(start: &Path) -> Self {
        let mut cur = Some(start.to_path_buf());
        while let Some(dir) = cur {
            if dir.join("workers").join("ts").exists() {
                return Self::new(dir);
            }
            cur = dir.parent().map(Path::to_path_buf);
        }
        Self::new(start.to_path_buf())
    }

    pub fn workers_dir(&self) -> PathBuf {
        self.harness_root.join("workers")
    }

    pub async fn invoke_ts(&self, req: &WorkerRequest) -> VhResult<WorkerResponse> {
        let script = self.harness_root.join("workers").join("ts").join("dist").join("index.js");
        let fallback_src = self.harness_root.join("workers").join("ts").join("src").join("index.mjs");
        let entry = if script.exists() {
            script
        } else if fallback_src.exists() {
            fallback_src
        } else {
            return Err(VhError::Worker {
                provider: req.provider.clone(),
                message: format!(
                    "TypeScript worker entrypoint not found at {} or {}",
                    script.display(),
                    fallback_src.display()
                ),
            });
        };

        self.spawn_json_worker("node", &[entry.to_string_lossy().as_ref()], req)
            .await
    }

    pub async fn invoke_py(&self, script_name: &str, req: &WorkerRequest) -> VhResult<WorkerResponse> {
        let script = self.harness_root.join("workers").join("py").join(script_name);
        if !script.exists() {
            return Err(VhError::Worker {
                provider: req.provider.clone(),
                message: format!("Python worker not found at {}", script.display()),
            });
        }

        let py_bin_owned = crate::workspace::resolve_python_bin(&self.harness_root);

        self.spawn_json_worker(&py_bin_owned, &[script.to_string_lossy().as_ref()], req)
            .await
    }

    async fn spawn_json_worker(
        &self,
        bin: &str,
        args: &[&str],
        req: &WorkerRequest,
    ) -> VhResult<WorkerResponse> {
        let mut cmd = Command::new(bin);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::workspace::configure_subprocess_env(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| VhError::Worker {
                provider: req.provider.clone(),
                message: format!("Failed to spawn '{bin}': {e}"),
            })?;

        if let Some(mut stdin) = child.stdin.take() {
            let bytes = serde_json::to_vec(req)?;
            stdin.write_all(&bytes).await?;
            stdin.shutdown().await?;
        }

        let output = child.wait_with_output().await?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if !output.status.success() {
            return Err(VhError::Worker {
                provider: req.provider.clone(),
                message: if stderr.is_empty() {
                    format!("Worker exited with status {}: {}", output.status, stdout)
                } else {
                    format!("Worker exited with status {}: {}", output.status, stderr)
                },
            });
        }

        let last_line = stdout.lines().last().unwrap_or("");
        serde_json::from_str::<WorkerResponse>(last_line).map_err(|e| VhError::Worker {
            provider: req.provider.clone(),
            message: format!("Invalid JSON response from worker: {e}. Raw stdout: {stdout}"),
        })
    }
}
