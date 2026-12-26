mod server;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

use vh_core::cache::{CacheEntry, ContentCache};
use vh_core::config::HarnessConfig;
use vh_core::doctor::inspect_environment;
use vh_core::ffmpeg::plan_master_render;
use vh_core::project::{init_project, load_project};
use vh_core::qa::audit_project;
use vh_core::router::{choose_animator, provider_catalog};
use vh_core::transcript::Transcript;
use vh_core::worker::{WorkerRequest, WorkerSupervisor};

#[derive(Parser)]
#[command(
    name = "vh",
    version,
    about = "VideoHarness — Rust-core AI video harness with swappable TS/Python workers"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Check installed local runtimes (node, python, ffmpeg, etc.)
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// List all swappable providers across stages (like an AI model registry)
    Providers {
        #[arg(long)]
        stage: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Initialize a new VideoHarness project directory
    Init {
        name: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Switch the active provider for any stage (asr, animator, visuals, audio, renderer, tts, publisher)
    Switch {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        stage: String,
        #[arg(long)]
        provider: String,
    },
    /// Extract word-level subtitles (words.json, subtitles.srt, subtitles.ass) for an existing recording
    Subtitles {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        provider: Option<String>,
    },
    /// Route storyboard scenes to the best motion adapter (respecting explicit AI choices)
    RouteScenes {
        #[arg(long)]
        project: PathBuf,
    },
    /// Compile/render storyboard scenes through their assigned TS/Python motion workers
    RenderScenes {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        scene: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Run deterministic pre-render QA audit (subtitles, pacing, anchors, clips)
    Qa {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Export timeline.json as OpenTimelineIO (.otio) for DaVinci Resolve / Premiere
    ExportOtio {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Inspect or run the FFmpeg mastering plan
    RenderPlan {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "16:9")]
        aspect: String,
        #[arg(long)]
        proxy: bool,
    },
    /// Start the local Studio API server (used by apps/studio & Tauri desktop shell)
    Serve {
        #[arg(long, default_value = "projects")]
        projects_dir: PathBuf,
        #[arg(long, default_value_t = 4747)]
        port: u16,
    },
    /// Check (and install) the programs Zeiko renders with: FFmpeg, Node, headless browser, Python ASR
    Setup {
        /// Only report what's installed
        #[arg(long)]
        check: bool,
        /// Components to install (ffmpeg, node, browser, python, voice, claude, agy, codex). Default: every missing required one.
        components: Vec<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "vh_cli=info".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Doctor { json } => {
            let report = inspect_environment();
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("VideoHarness Environment Doctor\n-------------------------------");
                for t in [
                    &report.node,
                    &report.pnpm,
                    &report.python,
                    &report.ffmpeg,
                    &report.ffprobe,
                ] {
                    let mark = if t.available { "[OK]  " } else { "[MISS]" };
                    println!("{mark} {:<8} -> {}", t.name, t.detail);
                }
            }
        }
        Commands::Providers { stage, json } => {
            let list: Vec<_> = provider_catalog()
                .into_iter()
                .filter(|p| stage.as_ref().map(|s| &p.stage == s).unwrap_or(true))
                .collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                println!("{:<10} {:<20} {:<13} {:<16} {}", "STAGE", "PROVIDER", "RUNTIME", "STATUS", "DESCRIPTION");
                println!("{}", "-".repeat(100));
                for p in list {
                    println!(
                        "{:<10} {:<20} {:<13} {:<16} {}",
                        p.stage, p.id, p.runtime, p.status, p.description
                    );
                }
            }
        }
        Commands::Init { name, dir } => {
            let target = dir.unwrap_or_else(|| PathBuf::from("projects").join(&name));
            let snap = init_project(&target, &name)?;
            println!("Initialized VideoHarness project '{}' at {}", name, snap.dir);
        }
        Commands::Switch {
            project,
            stage,
            provider,
        } => {
            let cfg_path = project.join("harness.config.yaml");
            let mut cfg = HarnessConfig::load(&cfg_path)?;
            cfg.set_provider(&stage, &provider)?;
            cfg.save(&cfg_path)?;
            println!("Switched stage '{stage}' -> '{provider}' in {}", cfg_path.display());
        }
        Commands::Subtitles {
            project,
            input,
            provider,
        } => {
            let snap = load_project(&project)?;
            let active = provider.unwrap_or_else(|| snap.config.providers.asr.active.clone());
            let is_srt = input
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("srt"))
                .unwrap_or(false);

            let transcript = if is_srt || active == "srt-import" {
                let raw = fs::read_to_string(&input)?;
                Transcript::from_srt(&raw, input.to_string_lossy().as_ref())?
            } else {
                let cache = ContentCache::open(&project)?;
                let payload = serde_json::json!({
                    "input": fs::canonicalize(&input).unwrap_or_else(|_| input.clone()).to_string_lossy(),
                    "options": snap.config.providers.asr.options,
                });
                let key = ContentCache::compute_key("asr", &active, &payload);
                if let Some(hit) = cache.get(&key) {
                    println!("Cache hit for ASR ({active}): {}", hit.output_path);
                    Transcript::load(std::path::Path::new(&hit.output_path))?
                } else {
                    let cwd = std::env::current_dir()?;
                    let sup = WorkerSupervisor::discover(&cwd);
                    let req = WorkerRequest {
                        job_id: Uuid::new_v4().to_string(),
                        stage: "asr".into(),
                        provider: active.clone(),
                        project_dir: fs::canonicalize(&project)
                            .unwrap_or_else(|_| project.clone())
                            .to_string_lossy()
                            .into_owned(),
                        cache_key: key.clone(),
                        payload,
                    };
                    let resp = if active == "deepgram" {
                        sup.invoke_ts(&req).await?
                    } else {
                        sup.invoke_py("asr_worker.py", &req).await?
                    };
                    if !resp.ok {
                        anyhow::bail!(
                            "ASR worker failed: {}",
                            resp.error.unwrap_or_else(|| "unknown error".into())
                        );
                    }
                    let words_path = project.join("words.json");
                    let t = Transcript::load(&words_path)?;
                    let _ = cache.put(&CacheEntry {
                        key,
                        stage: "asr".into(),
                        provider: active.clone(),
                        output_path: words_path.to_string_lossy().into_owned(),
                        created_at: chrono::Utc::now().to_rfc3339(),
                    });
                    t
                }
            };

            let words_path = project.join("words.json");
            transcript.save(&words_path)?;

            let max_words = snap.config.providers.asr.options.max_words_per_caption;
            let srt_path = project.join("subtitles.srt");
            fs::write(&srt_path, transcript.to_srt(max_words))?;

            let ass_path = project.join("subtitles.ass");
            fs::write(&ass_path, transcript.to_ass(&snap.brand, 1920, 1080, max_words))?;

            println!(
                "Generated subtitles ({} words, {} silences):\n  - {}\n  - {}\n  - {}",
                transcript.words.len(),
                transcript.silences.len(),
                words_path.display(),
                srt_path.display(),
                ass_path.display()
            );
        }
        Commands::RouteScenes { project } => {
            let mut snap = load_project(&project)?;
            let env = inspect_environment();
            let Some(mut sb) = snap.storyboard.take() else {
                anyhow::bail!("No storyboard.json found in {}", project.display());
            };
            if let Some(t) = &snap.transcript {
                sb.sync_anchors_from_transcript(t);
            }
            for scene in &mut sb.scenes {
                let decision = choose_animator(
                    &scene.kind,
                    scene.animator.as_deref(),
                    &snap.config.providers.animator,
                    &env,
                );
                scene.animator = Some(decision.provider.clone());
                scene.animator_reason = Some(decision.reason.clone());
                println!(
                    "Scene {:<22} ({:?}) -> {:<12} | {}",
                    scene.id, scene.kind, decision.provider, decision.reason
                );
            }
            sb.save(&project.join("storyboard.json"))?;
        }
        Commands::RenderScenes {
            project,
            scene,
            dry_run,
        } => {
            let mut snap = load_project(&project)?;
            let env = inspect_environment();
            let cwd = std::env::current_dir()?;
            let sup = WorkerSupervisor::discover(&cwd);
            let Some(mut sb) = snap.storyboard.take() else {
                anyhow::bail!("No storyboard.json found in {}", project.display());
            };
            let proj_abs = fs::canonicalize(&project).unwrap_or_else(|_| project.clone());

            for sc in &mut sb.scenes {
                if let Some(filter) = &scene {
                    if &sc.id != filter {
                        continue;
                    }
                }
                let decision = choose_animator(
                    &sc.kind,
                    sc.animator.as_deref(),
                    &snap.config.providers.animator,
                    &env,
                );
                let provider = decision.provider.clone();
                sc.animator = Some(provider.clone());
                sc.animator_reason = Some(decision.reason);

                let payload = serde_json::json!({
                    "scene": sc,
                    "brand": snap.brand,
                    "fps": snap.config.project.fps,
                    "dry_run": dry_run,
                });
                let key = ContentCache::compute_key("animator", &provider, &payload);
                let req = WorkerRequest {
                    job_id: Uuid::new_v4().to_string(),
                    stage: "animator".into(),
                    provider: provider.clone(),
                    project_dir: proj_abs.to_string_lossy().into_owned(),
                    cache_key: key,
                    payload,
                };

                let resp = if provider == "manim" {
                    sup.invoke_py("manim_worker.py", &req).await?
                } else {
                    sup.invoke_ts(&req).await?
                };

                if !resp.ok {
                    anyhow::bail!(
                        "Scene '{}' failed on '{}': {}",
                        sc.id,
                        provider,
                        resp.error.unwrap_or_else(|| "unknown error".into())
                    );
                }

                if let Some(clip) = resp.outputs.get("artifact_path").and_then(|v| v.as_str()) {
                    sc.rendered_clip = Some(clip.to_string());
                }
                println!(
                    "Compiled scene '{}' via '{}' -> {}",
                    sc.id,
                    provider,
                    serde_json::to_string(&resp.outputs)?
                );
            }
            sb.save(&project.join("storyboard.json"))?;
        }
        Commands::Qa { project, json } => {
            let snap = load_project(&project)?;
            let report = audit_project(
                &project,
                &snap.config,
                snap.transcript.as_ref(),
                snap.storyboard.as_ref(),
                Some(&snap.timeline),
            );
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("QA Result: {} ({})", if report.passed { "PASS" } else { "FAIL" }, report.summary);
                for issue in report.issues {
                    println!("  [{:?}] {}: {} -> {}", issue.severity, issue.code, issue.message, issue.suggestion);
                }
            }
        }
        Commands::ExportOtio { project, out } => {
            let snap = load_project(&project)?;
            let target = out.unwrap_or_else(|| project.join("timeline.otio"));
            let otio = snap.timeline.to_otio_json();
            fs::write(&target, serde_json::to_string_pretty(&otio)?)?;
            println!("Exported OpenTimelineIO timeline to {}", target.display());
        }
        Commands::RenderPlan {
            project,
            aspect,
            proxy,
        } => {
            let snap = load_project(&project)?;
            let base = project.join("raw").join("source.mp4");
            let ass_path = project.join("subtitles.ass");
            let ass = if ass_path.exists() {
                Some(ass_path.as_path())
            } else {
                None
            };
            let out_name = format!(
                "{}_{}.mp4",
                if proxy { "proxy" } else { "master" },
                aspect.replace(':', "x")
            );
            let out_path = project
                .join(if proxy { "proxy" } else { "renders" })
                .join(out_name);
            let plan = plan_master_render(&base, ass, &out_path, &aspect, proxy, &snap.config, &snap.timeline);
            println!("{}", serde_json::to_string_pretty(&plan)?);
        }
        Commands::Setup { check, components } => {
            let root = std::env::current_dir()?;
            vh_core::setup::augment_process_path(&root);
            let print_status = || {
                let comps = vh_core::setup::status(&root);
                for c in &comps {
                    let mark = if c.ok { "✓" } else if c.required { "✗" } else { "·" };
                    println!("  {mark} {:<22} {}", c.label, c.detail);
                }
                comps
            };
            let comps = print_status();
            let missing = comps.iter().any(|c| c.required && !c.ok);
            if check || (!missing && components.is_empty()) {
                if missing {
                    anyhow::bail!("Some required programs are missing. Run `zeiko setup` to install them.");
                }
                return Ok(());
            }
            println!();
            let mut log = |line: String| println!("    {line}");
            let result = vh_core::setup::install(&root, &components, &mut log);
            println!();
            print_status();
            result.map_err(|e| anyhow::anyhow!(e))?;
        }
        Commands::Serve { projects_dir, port } => {
            server::run_server(projects_dir, port).await?;
        }
    }

    Ok(())
}
