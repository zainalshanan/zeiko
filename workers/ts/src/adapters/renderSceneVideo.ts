import { execFile } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import { chromium, type Page } from "playwright";
import type { WorkerRequest, WorkerResponse } from "../types.js";

const execFileAsync = promisify(execFile);

async function waitForPageAssets(page: Page): Promise<void> {
  await page.evaluate(async () => {
    if (document.fonts?.ready) {
      try {
        await document.fonts.ready;
      } catch {
        // Ignore font readiness errors on offline pages
      }
    }
    const imgs = Array.from(document.images);
    await Promise.all(
      imgs.map((img) => {
        if (img.complete) return Promise.resolve();
        return new Promise<void>((resolve) => {
          const done = () => resolve();
          img.addEventListener("load", done, { once: true });
          img.addEventListener("error", done, { once: true });
          setTimeout(done, 8000);
        });
      }),
    );
  });
}

/**
 * Deterministic Playwright -> FFmpeg Scene Video Renderer (Multi-Worker + Resumable).
 * Steps through `window.__VH_SEEK__(frame)` at exact FPS across parallel Chromium pages
 * inside one shared browser instance, so long single-file scenes render 4–6x faster
 * without requiring the AI to split one animation into repetitive boilerplate files.
 *
 * - `transparent: true`: lossless PNG-in-MOV (`-c:v png -pix_fmt rgba`) with `omitBackground: true`.
 * - `transparent: false`: high-quality JPEG (q=96) frames -> H.264 `.mp4` (`-crf 18 -pix_fmt yuv420p`)
 *   for 3–5x faster Chromium frame capture on opaque full-screen scenes.
 * - Atomic per-frame writes in `.vh-cache/frames_<scene>_<hash>`: if interrupted mid-render,
 *   re-running the same scene automatically skips already-captured frames and resumes cleanly.
 */
export async function runRenderSceneVideo(req: WorkerRequest): Promise<WorkerResponse> {
  const htmlPath = String(req.payload.html_path ?? "");
  const sceneId = String(req.payload.scene_id ?? "scene");
  const width = Number(req.payload.width ?? 1080);
  const height = Number(req.payload.height ?? 1920);
  const fps = Math.max(15, Math.min(60, Number(req.payload.fps ?? 30)));
  const durationMs = Math.max(400, Number(req.payload.duration_ms ?? 3000));
  const transparent = Boolean(req.payload.transparent ?? true);
  const losslessFrames = transparent || Boolean(req.payload.lossless_frames ?? false);
  const previewOnly = Boolean(req.payload.preview_only ?? false);
  const videoEncoder = String(req.payload.video_encoder ?? "libx264").trim() || "libx264";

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

  // Fast ~1.5s pre-flight 6-frame contact sheet preview (verify layout/contrast before full 30fps render!)
  if (previewOnly) {
    const qaDir = path.join(cleanProjectDir, "qa");
    const tmpPreviewDir = path.join(
      cleanProjectDir,
      ".vh-cache",
      `preview_${sceneId}_${Date.now()}`,
    );
    fs.mkdirSync(qaDir, { recursive: true });
    fs.mkdirSync(tmpPreviewDir, { recursive: true });

    const fracs = [0.05, 0.2, 0.4, 0.6, 0.8, 0.95];
    const sampledFrames = fracs.map((r) =>
      Math.max(0, Math.min(totalFrames - 1, Math.round(r * (totalFrames - 1)))),
    );
    const fileUrl =
      "file:///" +
      encodeURI(path.resolve(cleanHtmlPath).replaceAll("\\", "/"))
        .replaceAll("#", "%23")
        .replaceAll("?", "%3F");

    const layoutWarnings: string[] = [];
    const seenWarnings = new Set<string>();
    const pushWarn = (msg: string) => {
      if (!seenWarnings.has(msg) && layoutWarnings.length < 16) {
        seenWarnings.add(msg);
        layoutWarnings.push(msg);
      }
    };

    const browser = await chromium.launch({ headless: true });
    try {
      const context = await browser.newContext({
        viewport: { width, height },
        deviceScaleFactor: 1,
      });
      const page = await context.newPage();
      await page.addInitScript(() => {
        (window as unknown as { __VH_HEADLESS__: boolean }).__VH_HEADLESS__ = true;
      });
      await page.goto(fileUrl, { waitUntil: "load", timeout: 25_000 });
      await waitForPageAssets(page);

      for (let i = 0; i < sampledFrames.length; i++) {
        const frameIdx = sampledFrames[i];
        await page.evaluate((n: number) => {
          const w = window as unknown as { __VH_SEEK__?: (frame: number) => void };
          if (typeof w.__VH_SEEK__ === "function") w.__VH_SEEK__(n);
        }, frameIdx);

        // Automated DOM layout QA: catches text overflowing boxes, viewport clipping, broken images & 9:16 safe-zone collisions!
        const frameIssues = await page.evaluate(
          ({ vw, vh, fIdx }: { vw: number; vh: number; fIdx: number }) => {
            const issues: string[] = [];
            const isVertical = vh > vw;
            const safeBottom = isVertical ? Math.round(vh * 0.74) : vh;
            const safeRight = isVertical ? Math.round(vw * 0.87) : vw;

            for (const img of Array.from(document.images)) {
              if (img.complete && img.naturalWidth === 0) {
                issues.push(`Frame ${fIdx}: broken image (${img.getAttribute("src") || "unknown"})`);
              }
            }

            let visibleVisuals = document.querySelectorAll("canvas, svg, img, video").length;
            for (const el of Array.from(document.querySelectorAll("*"))) {
              const style = window.getComputedStyle(el);
              if (style.display === "none" || style.visibility === "hidden" || parseFloat(style.opacity || "1") < 0.05) {
                continue;
              }
              const rect = el.getBoundingClientRect();
              if (rect.width < 2 || rect.height < 2) continue;

              const directText = Array.from(el.childNodes)
                .filter((n) => n.nodeType === Node.TEXT_NODE)
                .map((n) => (n.textContent || "").trim())
                .join(" ")
                .trim();
              if (!directText) continue;
              visibleVisuals++;

              const snippet = directText.length > 36 ? directText.slice(0, 33) + "…" : directText;
              if (el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 4) {
                issues.push(`Frame ${fIdx}: text overflows container ("${snippet}") — widen box or reduce font-size`);
              }
              if (rect.left < -4 || rect.right > vw + 4 || rect.top < -4 || rect.bottom > vh + 4) {
                issues.push(`Frame ${fIdx}: text clipped outside viewport ("${snippet}")`);
              } else if (isVertical && (rect.bottom > safeBottom || rect.right > safeRight)) {
                if (rect.bottom > vh - 360) {
                  issues.push(`Frame ${fIdx}: text enters 9:16 bottom UI safe-zone ("${snippet}")`);
                }
              }
            }

            if (visibleVisuals === 0) {
              issues.push(`Frame ${fIdx}: appears blank (no visible text, SVG, canvas, or image)`);
            }
            return issues.slice(0, 6);
          },
          { vw: width, vh: height, fIdx: frameIdx },
        );
        for (const w of frameIssues) pushWarn(w);

        await page.screenshot({
          path: path.join(tmpPreviewDir, `p_${i}.png`),
          type: "png",
          omitBackground: false,
        });
      }
      await context.close();
    } finally {
      await browser.close();
    }

    const previewName = `scene_${sceneId}_preview.png`;
    const previewAbs = path.join(qaDir, previewName);
    const tilePattern = path.join(tmpPreviewDir, "p_%d.png");
    await execFileAsync(
      "ffmpeg",
      [
        "-y",
        "-i",
        tilePattern,
        "-vf",
        "scale=360:-1,tile=3x2:padding=6:margin=6:color=0x111116",
        "-frames:v",
        "1",
        previewAbs,
      ],
      { maxBuffer: 8 * 1024 * 1024 },
    );
    fs.rmSync(tmpPreviewDir, { recursive: true, force: true });

    return {
      ok: true,
      job_id: req.job_id,
      provider: "playwright-scene-renderer",
      outputs: {
        scene_id: sceneId,
        preview_path: `qa/${previewName}`,
        absolute_path: previewAbs,
        sampled_frames: sampledFrames,
        total_frames: totalFrames,
        width,
        height,
        fps,
        layout_warnings: layoutWarnings,
      },
      warnings: layoutWarnings,
    };
  }
  const scenesDir = path.join(cleanProjectDir, "scenes");
  const cacheTag = (req.cache_key || "nocache").slice(0, 12);
  const framesDir = path.join(cleanProjectDir, ".vh-cache", `frames_${sceneId}_${cacheTag}`);
  fs.mkdirSync(scenesDir, { recursive: true });
  fs.mkdirSync(framesDir, { recursive: true });

  const frameExt = losslessFrames ? "png" : "jpg";
  const framePathFor = (f: number) =>
    path.join(framesDir, `f_${String(f).padStart(5, "0")}.${frameExt}`);

  // Resume support: collect only frames not already cleanly written on disk.
  const pendingFrames: number[] = [];
  for (let f = 0; f < totalFrames; f++) {
    const fp = framePathFor(f);
    try {
      if (fs.existsSync(fp) && fs.statSync(fp).size > 0) continue;
    } catch {
      // Re-capture if stat fails
    }
    pendingFrames.push(f);
  }
  const resumedFrames = totalFrames - pendingFrames.length;

  const cpuCount = Math.max(1, os.cpus()?.length ?? 4);
  const defaultWorkers =
    pendingFrames.length < 45
      ? 1
      : Math.min(6, Math.max(2, Math.floor(cpuCount / 2)), Math.ceil(pendingFrames.length / 30));
  const requestedWorkers = Number(req.payload.concurrency ?? 0);
  const workerCount =
    pendingFrames.length === 0
      ? 0
      : Math.max(1, Math.min(8, requestedWorkers > 0 ? Math.floor(requestedWorkers) : defaultWorkers));

  if (pendingFrames.length > 0) {
    const fileUrl =
      "file:///" +
      encodeURI(path.resolve(cleanHtmlPath).replaceAll("\\", "/"))
        .replaceAll("#", "%23")
        .replaceAll("?", "%3F");

    const browser = await chromium.launch({ headless: true });
    try {
      let nextPos = 0;
      const runWorker = async () => {
        const context = await browser.newContext({
          viewport: { width, height },
          deviceScaleFactor: 1,
        });
        try {
          const page = await context.newPage();
          await page.addInitScript(() => {
            (window as unknown as { __VH_HEADLESS__: boolean }).__VH_HEADLESS__ = true;
          });
          await page.goto(fileUrl, { waitUntil: "load", timeout: 25_000 });
          await waitForPageAssets(page);

          while (true) {
            const idx = nextPos++;
            if (idx >= pendingFrames.length) break;
            const frameIdx = pendingFrames[idx];

            await page.evaluate((n: number) => {
              const w = window as unknown as { __VH_SEEK__?: (frame: number) => void };
              if (typeof w.__VH_SEEK__ === "function") {
                w.__VH_SEEK__(n);
              }
            }, frameIdx);

            const finalPath = framePathFor(frameIdx);
            const tmpPath = `${finalPath}.tmp`;
            if (losslessFrames) {
              await page.screenshot({
                path: tmpPath,
                type: "png",
                omitBackground: transparent,
              });
            } else {
              await page.screenshot({
                path: tmpPath,
                type: "jpeg",
                quality: 96,
              });
            }
            fs.renameSync(tmpPath, finalPath);
          }
        } finally {
          await context.close();
        }
      };

      await Promise.all(Array.from({ length: workerCount }, () => runWorker()));
    } finally {
      await browser.close();
    }
  }

  const outExt = transparent ? "mov" : "mp4";
  const outName = `${sceneId}_rendered.${outExt}`;
  const outPath = path.join(scenesDir, outName);
  const tmpOutPath = path.join(scenesDir, `.rendering_${outName}`);
  try {
    if (fs.existsSync(tmpOutPath)) fs.unlinkSync(tmpOutPath);
  } catch {
    // Ignore stale temp cleanup failure
  }

  const framePattern = path.join(framesDir, `f_%05d.${frameExt}`);
  const buildOpaqueArgs = (enc: string): string[] => {
    const codecArgs: Record<string, string[]> = {
      h264_nvenc: ["-c:v", "h264_nvenc", "-preset", "p4", "-cq", "19"],
      h264_amf: ["-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "19", "-qp_p", "19"],
      h264_qsv: ["-c:v", "h264_qsv", "-preset", "medium", "-global_quality", "19"],
      h264_videotoolbox: ["-c:v", "h264_videotoolbox", "-q:v", "72"],
      libx264: ["-c:v", "libx264", "-preset", "fast", "-crf", "18"],
    };
    return [
      "-y",
      "-framerate",
      String(fps),
      "-i",
      framePattern,
      ...(codecArgs[enc] ?? codecArgs.libx264),
      "-pix_fmt",
      "yuv420p",
      "-movflags",
      "+faststart",
      tmpOutPath,
    ];
  };

  let usedEncoder = transparent ? "png" : videoEncoder;
  if (transparent) {
    await execFileAsync(
      "ffmpeg",
      ["-y", "-framerate", String(fps), "-i", framePattern, "-c:v", "png", "-pix_fmt", "rgba", tmpOutPath],
      { maxBuffer: 16 * 1024 * 1024 },
    );
  } else {
    try {
      await execFileAsync("ffmpeg", buildOpaqueArgs(usedEncoder), { maxBuffer: 16 * 1024 * 1024 });
    } catch (err) {
      if (usedEncoder !== "libx264") {
        usedEncoder = "libx264";
        try {
          if (fs.existsSync(tmpOutPath)) fs.unlinkSync(tmpOutPath);
        } catch {
          // ignore
        }
        await execFileAsync("ffmpeg", buildOpaqueArgs("libx264"), { maxBuffer: 16 * 1024 * 1024 });
      } else {
        throw err;
      }
    }
  }

  if (fs.existsSync(outPath)) {
    fs.unlinkSync(outPath);
  }
  fs.renameSync(tmpOutPath, outPath);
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
      workers_used: workerCount,
      resumed_frames: resumedFrames,
      encoder: usedEncoder,
    },
    warnings: [],
  };
}
