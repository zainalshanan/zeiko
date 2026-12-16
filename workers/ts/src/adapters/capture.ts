import { execFile } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { promisify } from "node:util";
import { chromium } from "playwright";
import type { WorkerRequest, WorkerResponse } from "../types.js";

const execFileAsync = promisify(execFile);

function slugFromUrl(rawUrl: string): string {
  try {
    const u = new URL(rawUrl);
    return (u.hostname + u.pathname)
      .replace(/^www\./, "")
      .replace(/[^a-zA-Z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 40) || "site";
  } catch {
    return "site";
  }
}

/**
 * Smooth Loom / Screen-Studio-style automated browser proof capturer.
 * Records a live website at silky-smooth eased scroll speed, then frames & encodes via FFmpeg.
 */
export async function runBrowserCapture(req: WorkerRequest): Promise<WorkerResponse> {
  const url = String(req.payload.url ?? "").trim();
  if (!url.startsWith("http://") && !url.startsWith("https://")) {
    return {
      ok: false,
      job_id: req.job_id,
      provider: "playwright-capture",
      outputs: {},
      warnings: [],
      error: "URL must start with http:// or https://",
    };
  }

  const preset = String(req.payload.preset ?? "mobile-9x16"); // "mobile-9x16" | "desktop-16x9"
  const durationSec = Math.max(4, Math.min(30, Number(req.payload.duration_sec ?? 10)));
  const isMobile = preset === "mobile-9x16";

  const viewport = isMobile
    ? { width: 450, height: 800 }
    : { width: 1440, height: 810 };

  const cleanProjectDir = req.project_dir.replace(/^\\\\\?\\/, "");
  const rawDir = path.join(cleanProjectDir, "raw");
  const tmpDir = path.join(cleanProjectDir, ".vh-cache", `cap-${req.job_id.slice(0, 8)}`);
  fs.mkdirSync(rawDir, { recursive: true });
  fs.mkdirSync(tmpDir, { recursive: true });

  const browser = await chromium.launch({ headless: true });
  let webmPath = "";
  let trimLeadSec = 0;

  try {
    const context = await browser.newContext({
      viewport,
      deviceScaleFactor: 1,
      isMobile,
      recordVideo: {
        dir: tmpDir,
        size: viewport,
      },
    });

    const recStartMs = Date.now();
    const page = await context.newPage();
    await page.goto(url, { waitUntil: "networkidle", timeout: 45_000 }).catch(async () => {
      // Fallback if a third-party analytics script keeps network busy
      await page.waitForLoadState("load", { timeout: 15_000 });
    });

    // Hide scrollbars for a clean Loom/Screen-Studio look & wait for fonts
    await page.addStyleTag({
      content: `
        ::-webkit-scrollbar { display: none !important; }
        html, body { scrollbar-width: none !important; }
      `,
    });
    await page.evaluate(async () => {
      if (document.fonts?.ready) await document.fonts.ready;
    });
    await page.waitForTimeout(350);
    // Trim blank white navigation frames so the B-roll opens immediately on the rendered hero!
    trimLeadSec = Math.max(0, (Date.now() - recStartMs) / 1000);

    // Pause briefly on the hero so viewers register the brand immediately
    await page.waitForTimeout(1400);

    // Buttery smooth rAF eased scroll down the page
    const scrollMs = Math.max(2500, (durationSec - 2.4) * 1000);
    await page.evaluate(async (ms: number) => {
      const maxScroll = Math.max(
        0,
        Math.min(document.documentElement.scrollHeight - window.innerHeight, window.innerHeight * 4.5)
      );
      if (maxScroll <= 20) {
        await new Promise((r) => setTimeout(r, ms));
        return;
      }
      const easeInOutSine = (t: number) => -(Math.cos(Math.PI * t) - 1) / 2;
      await new Promise<void>((resolve) => {
        const start = performance.now();
        function step(now: number) {
          const p = Math.min(1, (now - start) / ms);
          window.scrollTo(0, Math.round(maxScroll * easeInOutSine(p)));
          if (p < 1) {
            requestAnimationFrame(step);
          } else {
            resolve();
          }
        }
        requestAnimationFrame(step);
      });
    }, scrollMs);

    // Gentle settle at the end
    await page.waitForTimeout(900);

    const video = page.video();
    await context.close();
    if (!video) {
      throw new Error("Playwright did not produce a video stream.");
    }
    webmPath = await video.path();
  } finally {
    await browser.close();
  }

  const slug = slugFromUrl(url);
  const outName = `proof_${slug}_${isMobile ? "9x16" : "16x9"}.mp4`;
  const outPath = path.join(rawDir, outName);

  // Frame cleanly with FFmpeg (studio dark backdrop + crisp 60fps H.264)
  const vf = isMobile
    ? "scale=980:1742:flags=lanczos,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=#0B0E14,fps=60"
    : "scale=1760:990:flags=lanczos,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=#0B0E14,fps=60";

  await execFileAsync("ffmpeg", [
    "-y",
    "-ss",
    trimLeadSec.toFixed(2),
    "-i",
    webmPath,
    "-vf",
    vf,
    "-c:v",
    "libx264",
    "-preset",
    "medium",
    "-crf",
    "18",
    "-pix_fmt",
    "yuv420p",
    "-movflags",
    "+faststart",
    outPath,
  ]);

  // Clean up temporary webm
  fs.rmSync(tmpDir, { recursive: true, force: true });

  return {
    ok: true,
    job_id: req.job_id,
    provider: "playwright-capture",
    outputs: {
      filename: outName,
      artifact_path: `raw/${outName}`,
      absolute_path: outPath,
      preset,
      duration_sec: durationSec,
    },
    warnings: [],
  };
}
