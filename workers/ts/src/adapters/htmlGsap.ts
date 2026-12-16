import fs from "node:fs";
import path from "node:path";
import type { BrandConfig, StoryboardScene, WorkerRequest, WorkerResponse } from "../types.js";

function escapeHtml(input: string): string {
  return input
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/**
 * Zero-lock-in Claude-Motion-style standalone HTML/CSS/SVG + GSAP deterministic scene compiler.
 * Exposes `window.__VH_SEEK__(frame)` so headless Playwright captures exact, jitter-free frames,
 * while also rendering a live preview scrubber when opened directly in any browser.
 */
export async function runHtmlGsap(req: WorkerRequest): Promise<WorkerResponse> {
  const scene = req.payload.scene as StoryboardScene;
  const brand = req.payload.brand as BrandConfig;
  const fps = Number(req.payload.fps ?? 30);
  const durationSec = Math.max(0.5, scene.duration_ms / 1000);
  const totalFrames = Math.ceil(durationSec * fps);

  const sceneDir = path.join(req.project_dir, "scenes", scene.id);
  fs.mkdirSync(sceneDir, { recursive: true });

  const htmlPath = path.join(sceneDir, "index.html");
  const html = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=1920, height=1080, initial-scale=1" />
  <title>${escapeHtml(scene.title)} — VideoHarness (html-gsap)</title>
  <style>
    * { box-sizing: border-box; margin: 0; padding: 0; }
    html, body {
      width: 1920px;
      height: 1080px;
      overflow: hidden;
      background: ${brand.palette.background};
      color: ${brand.palette.text};
      font-family: ${brand.typography.display_font};
    }
    .stage {
      position: relative;
      width: 1920px;
      height: 1080px;
      display: flex;
      flex-direction: column;
      justify-content: center;
      padding: 120px 140px;
      background:
        radial-gradient(900px 500px at 80% 20%, ${brand.palette.accent}22, transparent 70%),
        radial-gradient(700px 500px at 18% 82%, ${brand.palette.primary}1a, transparent 70%),
        ${brand.palette.background};
    }
    .grid {
      position: absolute;
      inset: 0;
      background-image: linear-gradient(${brand.palette.muted}14 1px, transparent 1px),
        linear-gradient(90deg, ${brand.palette.muted}14 1px, transparent 1px);
      background-size: 64px 64px;
      mask-image: radial-gradient(circle at 50% 50%, black 40%, transparent 90%);
    }
    .badge {
      position: relative;
      display: inline-flex;
      align-items: center;
      gap: 10px;
      width: fit-content;
      padding: 10px 20px;
      border-radius: 999px;
      background: ${brand.palette.surface};
      border: 1px solid ${brand.palette.primary}55;
      color: ${brand.palette.primary};
      font-family: ${brand.typography.mono_font};
      font-size: 22px;
      letter-spacing: 0.08em;
      text-transform: uppercase;
      margin-bottom: 34px;
      opacity: 0;
      transform: translateY(24px);
    }
    h1 {
      position: relative;
      font-size: 108px;
      line-height: 1.04;
      letter-spacing: -0.03em;
      max-width: 1450px;
      opacity: 0;
      transform: translateY(42px);
    }
    p.prompt {
      position: relative;
      margin-top: 32px;
      font-size: 38px;
      line-height: 1.4;
      color: ${brand.palette.muted};
      max-width: 1280px;
      opacity: 0;
      transform: translateY(28px);
    }
    .bar {
      position: relative;
      margin-top: 52px;
      width: 420px;
      height: 8px;
      border-radius: 999px;
      background: ${brand.palette.surface};
      overflow: hidden;
    }
    .bar-fill {
      width: 0%;
      height: 100%;
      background: linear-gradient(90deg, ${brand.palette.primary}, ${brand.palette.accent});
    }
  </style>
</head>
<body>
  <div class="stage" data-scene-id="${escapeHtml(scene.id)}" data-fps="${fps}" data-frames="${totalFrames}">
    <div class="grid"></div>
    <div class="badge" id="badge">${escapeHtml(scene.kind)} &middot; html-gsap</div>
    <h1 id="title">${escapeHtml(scene.title)}</h1>
    <p class="prompt" id="prompt">${escapeHtml(scene.prompt)}</p>
    <div class="bar"><div class="bar-fill" id="barFill"></div></div>
  </div>
  <script>
    // Deterministic seek function (works offline even without external GSAP CDN)
    const FPS = ${fps};
    const DURATION = ${durationSec.toFixed(3)};
    const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
    const easeOutCubic = (t) => 1 - Math.pow(1 - clamp(t, 0, 1), 3);

    window.__VH_SEEK__ = function(frame) {
      const t = frame / FPS;
      const pBadge = easeOutCubic((t - 0.05) / 0.45);
      const pTitle = easeOutCubic((t - 0.18) / 0.55);
      const pPrompt = easeOutCubic((t - 0.35) / 0.55);
      const pBar = clamp(t / DURATION, 0, 1);

      const badge = document.getElementById("badge");
      const title = document.getElementById("title");
      const prompt = document.getElementById("prompt");
      const bar = document.getElementById("barFill");

      badge.style.opacity = String(pBadge);
      badge.style.transform = "translateY(" + (24 * (1 - pBadge)).toFixed(2) + "px)";
      title.style.opacity = String(pTitle);
      title.style.transform = "translateY(" + (42 * (1 - pTitle)).toFixed(2) + "px)";
      prompt.style.opacity = String(pPrompt);
      prompt.style.transform = "translateY(" + (28 * (1 - pPrompt)).toFixed(2) + "px)";
      bar.style.width = (pBar * 100).toFixed(2) + "%";
    };

    // Auto-play preview when opened interactively in a browser
    if (!window.__VH_HEADLESS__) {
      let start = performance.now();
      function loop(now) {
        const elapsed = ((now - start) / 1000) % DURATION;
        window.__VH_SEEK__(elapsed * FPS);
        requestAnimationFrame(loop);
      }
      requestAnimationFrame(loop);
    }
  </script>
</body>
</html>
`;
  fs.writeFileSync(htmlPath, html, "utf-8");

  return {
    ok: true,
    job_id: req.job_id,
    provider: "html-gsap",
    outputs: {
      artifact_path: path.relative(req.project_dir, htmlPath).replaceAll("\\", "/"),
      entry_html: htmlPath,
      fps,
      total_frames: totalFrames,
      seek_api: "window.__VH_SEEK__(frame)",
    },
    warnings: req.payload.dry_run
      ? ["Dry run: generated deterministic HTML scene (open in browser to preview; install Playwright + FFmpeg to capture MP4)."]
      : ["Generated deterministic HTML scene; run Playwright frame capture + FFmpeg to encode MP4."],
  };
}
