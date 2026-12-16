use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

use crate::VhResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEntry {
    pub key: String,
    pub stage: String,
    pub provider: String,
    pub output_path: String,
    pub created_at: String,
}

pub struct ContentCache {
    root: PathBuf,
}

impl ContentCache {
    pub fn open(project_dir: &Path) -> VhResult<Self> {
        let root = project_dir.join(".vh-cache");
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn compute_key(stage: &str, provider: &str, payload: &serde_json::Value) -> String {
        let mut hasher = Sha256::new();
        hasher.update(stage.as_bytes());
        hasher.update(b"::");
        hasher.update(provider.as_bytes());
        hasher.update(b"::");
        let canonical = serde_json::to_string(payload).unwrap_or_default();
        hasher.update(canonical.as_bytes());
        hex::encode(hasher.finalize())
    }

    pub fn get(&self, key: &str) -> Option<CacheEntry> {
        let meta = self.root.join(format!("{key}.json"));
        let raw = fs::read_to_string(meta).ok()?;
        let entry: CacheEntry = serde_json::from_str(&raw).ok()?;
        if Path::new(&entry.output_path).exists() {
            Some(entry)
        } else {
            None
        }
    }

    pub fn put(&self, entry: &CacheEntry) -> VhResult<()> {
        let meta = self.root.join(format!("{}.json", entry.key));
        fs::write(meta, serde_json::to_string_pretty(entry)?)?;
        Ok(())
    }
}
