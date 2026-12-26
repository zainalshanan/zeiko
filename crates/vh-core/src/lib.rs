pub mod agent;
pub mod agent_catalog;
pub mod cache;
pub mod caption_check;
pub mod compositor;
pub mod config;
pub mod doctor;
pub mod ffmpeg;
pub mod integrations;
pub mod media_roles;
pub mod progress;
pub mod project;
pub mod qa;
pub mod recorder;
pub mod ripple;
pub mod router;
pub mod setup;
pub mod style_pack;
pub mod timeline;
pub mod transcript;
pub mod usage;
pub mod worker;
pub mod workspace;
pub mod zoom;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum VhError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("YAML serialization error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("Invalid configuration: {0}")]
    Config(String),
    #[error("Worker execution failed ({provider}): {message}")]
    Worker { provider: String, message: String },
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Validation error: {0}")]
    Validation(String),
}

pub type VhResult<T> = Result<T, VhError>;
