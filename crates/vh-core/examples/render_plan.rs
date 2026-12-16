//! Render a project's saved edit_plan.json via `render_master_mp4`.
//! Usage: cargo run -p vh-core --example render_plan -- <project_dir>
use std::path::PathBuf;
use vh_core::compositor::{render_master_mp4, MasterRenderRequest};
use vh_core::project::load_project;

#[tokio::main]
async fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("project_dir"));
    let snap = load_project(&dir).expect("load project");
    let plan = MasterRenderRequest::load_edit_plan(&dir).expect("edit_plan.json");
    let res = render_master_mp4(&dir, &snap.config, &snap.brand, snap.transcript.as_ref(), &plan)
        .await
        .expect("render");
    println!("{}", serde_json::to_string_pretty(&res).unwrap());
}
