import { execFile } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { promisify } from "node:util";
import { chromium } from "playwright";
import type { WorkerRequest, WorkerResponse } from "../types.js";

const execFileAsync = promisify(execFile);

/**
 * Deterministic Playwright -> FFmpeg Alpha-Transparent Scene Video Renderer.
 * Steps through `window.__VH_SEEK__(frame)` at exact FPS with `omitBackground: true`
 * (when `transparent: true`) so motion graphics float cleanly OVER talking-head video
 * in the final FFmpeg multi-track composite!
 *
 * Uses lossless PNG-in-MOV (`-c:v png -pix_fmt rgba`) so alpha transparency is 100% crisp
 * and supported natively by FFmpeg's `overlay` filter with zero WebM VP9 alpha issues.
 */
export async function runRenderSceneVideo(req: WorkerRequest): Promise<WorkerResponse> {
  const htmlPath = String(req.payload.html_path ?? "");
  const sceneId = String(req.payload.scene_id ?? "scene");
  const width = Number(req.payload.width ?? 1080);
  const height = Number(req.payload.height ?? 1920);
  const fps = Math.max(15, Math.min(60, Number(req.payload.fps ?? 30)));
  const durationMs = Math.max(400, Number(req.payload.duration_ms ?? 3000));
  const transparent = Boolean(req.payload.transparent ?? true);

  const stripWinPrefix = (p: string) => p.replace(/^\\\\\?\\/, "");
  const cleanHtmlPath = stripWinPrefix(htmlPath);
  const cleanProjectDir = stripWinPrefix(req.project_dir);

  if (!cleanHtmlPath || !fs.existsSync(cleanHtmlPath)) {
    return {
      ok: false,
      job_id: req.job_id,
      provider: "playwright-scene-renderer",
      outputs: {},
      warnings: [],
      error: `Scene HTML not found: ${cleanHtmlPath}`,
    };
  }

  const totalFrames = Math.max(1, Math.round((durationMs / 1000) * fps));
  const scenesDir = path.join(cleanProjectDir, "scenes");
  const framesDir = path.join(cleanProjectDir, ".vh-cache", `frames_${sceneId}_${req.cache_key.slice(0, 8)}`);
  fs.mkdirSync(scenesDir, { recursive: true });
  fs.mkdirSync(framesDir, { recursive: true });

  const outExt = transparent ? "mov" : "mp4";
  const outName = `${sceneId}_rendered.${outExt}`;
  const outPath = path.join(scenesDir, outName);

  const browser = await chromium.launch({ headless: true });
  try {
    const context = await browser.newContext({
      viewport: { width, height },
      deviceScaleFactor: 1,
    });
    const page = await context.newPage();
    await page.addInitScript(() => {
      // Tell scene script we are driving frames deterministically
      (window as unknown as { __VH_HEADLESS__: boolean }).__VH_HEADLESS__ = true;
    });

    const fileUrl = "file:///" + path.resolve(cleanHtmlPath).replaceAll("\\", "/");
    await page.goto(fileUrl, { waitUntil: "load", timeout: 20_000 });
    await page.evaluate(async () => {
      if (document.fonts?.ready) await document.fonts.ready;
    });

    // Capture exact frames deterministically via window.__VH_SEEK__(frame)
    for (let f = 0; f < totalFrames; f++) {
      await page.evaluate((frameIdx: number) => {
        const w = window as unknown as { __VH_SEEK__?: (n: number) => void };
        if (typeof w.__VH_SEEK__ === "function") {
          w.__VH_SEEK__(frameIdx);
        }
      }, f);
      const frameFile = path.join(framesDir, `f_${String(f).padStart(5, "0")}.png`);
      await page.screenshot({
        path: frameFile,
        omitBackground: transparent,
      });
    }
    await context.close();
  } finally {
    await browser.close();
  }

  const framePattern = path.join(framesDir, "f_%05d.png");
  const ffmpegArgs = transparent
    ? [
        "-y",
        "-framerate",
        String(fps),
        "-i",
        framePattern,
        "-c:v",
        "png",
        "-pix_fmt",
        "rgba",
        outPath,
      ]
    : [
        "-y",
        "-framerate",
        String(fps),
        "-i",
        framePattern,
        "-c:v",
        "libx264",
        "-preset",
        "fast",
        "-crf",
        "18",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        outPath,
      ];

  await execFileAsync("ffmpeg", ffmpegArgs);
  fs.rmSync(framesDir, { recursive: true, force: true });

  return {
    ok: true,
    job_id: req.job_id,
    provider: "playwright-scene-renderer",
    outputs: {
      scene_id: sceneId,
      artifact_path: `scenes/${outName}`,
      absolute_path: outPath,
      transparent,
      width,
      height,
      fps,
      total_frames: totalFrames,
    },
    warnings: [],
  };
}
