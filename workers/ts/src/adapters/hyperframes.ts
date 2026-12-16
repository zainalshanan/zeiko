import fs from "node:fs";
import path from "node:path";
import type { BrandConfig, StoryboardScene, WorkerRequest, WorkerResponse } from "../types.js";

/**
 * HeyGen HyperFrames (Apache 2.0) adapter.
 * Emits a seekable HyperFrames HTML composition (`data-start`, `data-duration`) ready for `npx hyperframes preview` / `render`.
 */
export async function runHyperframes(req: WorkerRequest): Promise<WorkerResponse> {
  const scene = req.payload.scene as StoryboardScene;
  const brand = req.payload.brand as BrandConfig;
  const durationSec = Math.max(0.5, scene.duration_ms / 1000);

  const sceneDir = path.join(req.project_dir, "scenes", scene.id);
  fs.mkdirSync(sceneDir, { recursive: true });
  const compPath = path.join(sceneDir, "hyperframes.html");

  const doc = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>${scene.title} — HyperFrames</title>
  <style>
    body { margin: 0; width: 1920px; height: 1080px; background: ${brand.palette.background}; color: ${brand.palette.text}; font-family: ${brand.typography.display_font}; display: grid; place-items: center; }
    .card { width: 1480px; padding: 96px; border-radius: 32px; background: ${brand.palette.surface}; border: 1px solid ${brand.palette.accent}44; }
    .kicker { color: ${brand.palette.primary}; font-family: ${brand.typography.mono_font}; font-size: 24px; letter-spacing: 0.1em; text-transform: uppercase; }
    h1 { font-size: 88px; margin: 20px 0 24px; }
    p { font-size: 34px; color: ${brand.palette.muted}; line-height: 1.45; }
  </style>
</head>
<body>
  <div id="composition" data-composition-id="${scene.id}" data-width="1920" data-height="1080" data-duration="${durationSec.toFixed(2)}">
    <div class="card" data-start="0" data-duration="${durationSec.toFixed(2)}">
      <div class="kicker">${scene.kind} &middot; hyperframes</div>
      <h1>${scene.title}</h1>
      <p>${scene.prompt}</p>
    </div>
  </div>
</body>
</html>
`;
  fs.writeFileSync(compPath, doc, "utf-8");

  return {
    ok: true,
    job_id: req.job_id,
    provider: "hyperframes",
    outputs: {
      artifact_path: path.relative(req.project_dir, compPath).replaceAll("\\", "/"),
      composition_html: compPath,
      next_command: `npx hyperframes render "${compPath}"`,
    },
    warnings: ["Emitted HyperFrames composition; run `npx hyperframes preview` or `npx hyperframes render` to encode."],
  };
}
