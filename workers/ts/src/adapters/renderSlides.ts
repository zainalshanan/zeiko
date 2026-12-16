import fs from "node:fs";
import path from "node:path";
import { chromium, type Page } from "playwright";
import type { WorkerRequest, WorkerResponse } from "../types.js";

interface SlideInput {
  id?: string;
  html: string;
}

const stripWinPrefix = (p: string): string => p.replace(/^\\\\\?\\/, "");

const sanitizeId = (raw: string, fallback: string): string => {
  const cleaned = raw
    .trim()
    .replace(/[^a-zA-Z0-9_-]+/g, "_")
    .replace(/^_+|_+$/g, "");
  return cleaned || fallback;
};

const toPosixRel = (...parts: string[]): string =>
  parts
    .map((p) => p.replaceAll("\\", "/").replace(/^\/+|\/+$/g, ""))
    .filter(Boolean)
    .join("/");

const toFileUrl = (absPath: string): string => {
  const resolved = path.resolve(absPath).replaceAll("\\", "/");
  return "file:///" + encodeURI(resolved).replaceAll("#", "%23").replaceAll("?", "%3F");
};

const escapeHtml = (str: string): string =>
  str
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");

async function waitForAssets(page: Page): Promise<void> {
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

function wrapSlideFragment(html: string, width: number, height: number): string {
  const trimmed = html.trim();
  if (/^<!doctype\s+html/i.test(trimmed) || /<html[\s>]/i.test(trimmed)) {
    return trimmed;
  }
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<style>
  *, *::before, *::after { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: ${width}px;
    height: ${height}px;
    overflow: hidden;
    background: #0b0d12;
  }
</style>
</head>
<body>${trimmed}</body>
</html>`;
}

/**
 * Playwright Slide / Carousel / Thumbnail Renderer.
 * Renders multi-slide HTML decks, inline HTML, or an array of slide fragments
 * into high-resolution PNG/JPEG frames, an optional dark-studio contact sheet,
 * and an optional print-ready multi-page PDF (for LinkedIn carousels).
 */
export async function runRenderSlides(req: WorkerRequest): Promise<WorkerResponse> {
  const provider = "playwright-slide-renderer";
  const warnings: string[] = [];

  const cleanProjectDir = stripWinPrefix(req.project_dir);
  const deckId = sanitizeId(String(req.payload.deck_id ?? "deck_1"), "deck_1");

  const rawOutDir =
    typeof req.payload.out_dir === "string" && req.payload.out_dir.trim()
      ? req.payload.out_dir.trim()
      : `slides/${deckId}`;
  const outDirRel = toPosixRel(rawOutDir);
  if (outDirRel.split("/").includes("..")) {
    return {
      ok: false,
      job_id: req.job_id,
      provider,
      outputs: {},
      warnings,
      error: `Invalid out_dir (path traversal not allowed): ${rawOutDir}`,
    };
  }

  const width = Math.max(64, Math.min(4096, Math.round(Number(req.payload.width ?? 1080))));
  const height = Math.max(64, Math.min(4096, Math.round(Number(req.payload.height ?? 1350))));
  const deviceScaleFactor = Math.max(
    1,
    Math.min(4, Number(req.payload.device_scale_factor ?? 1)),
  );
  const selector =
    typeof req.payload.selector === "string" && req.payload.selector.trim()
      ? req.payload.selector.trim()
      : ".slide";
  const formatRaw = String(req.payload.format ?? "png").toLowerCase();
  const format: "png" | "jpeg" = formatRaw === "jpeg" || formatRaw === "jpg" ? "jpeg" : "png";
  const ext = format === "jpeg" ? "jpg" : "png";
  const makeContactSheet = req.payload.make_contact_sheet !== false;
  const makePdf = Boolean(req.payload.make_pdf ?? false);

  const htmlPathRaw = typeof req.payload.html_path === "string" ? req.payload.html_path.trim() : "";
  const inlineHtml = typeof req.payload.html === "string" ? req.payload.html : "";
  const slidesArray = Array.isArray(req.payload.slides)
    ? (req.payload.slides as SlideInput[]).filter(
        (s) => s && typeof s === "object" && typeof s.html === "string",
      )
    : [];

  if (!htmlPathRaw && !inlineHtml.trim() && slidesArray.length === 0) {
    return {
      ok: false,
      job_id: req.job_id,
      provider,
      outputs: {},
      warnings,
      error: "Provide one of payload.html_path, payload.html, or payload.slides",
    };
  }

  let resolvedHtmlPath = "";
  if (htmlPathRaw) {
    const cleaned = stripWinPrefix(htmlPathRaw);
    resolvedHtmlPath = path.isAbsolute(cleaned)
      ? cleaned
      : path.resolve(cleanProjectDir, cleaned);
    if (!fs.existsSync(resolvedHtmlPath)) {
      return {
        ok: false,
        job_id: req.job_id,
        provider,
        outputs: {},
        warnings,
        error: `Deck HTML not found: ${resolvedHtmlPath}`,
      };
    }
  }

  const absOutDir = path.resolve(cleanProjectDir, outDirRel);
  fs.mkdirSync(absOutDir, { recursive: true });

  const renderedAbsPaths: string[] = [];
  const renderedRelPaths: string[] = [];
  const slideLabels: string[] = [];

  const browser = await chromium.launch({ headless: true });
  try {
    const context = await browser.newContext({
      viewport: { width, height },
      deviceScaleFactor,
    });
    const page = await context.newPage();

    if (slidesArray.length > 0) {
      for (let i = 0; i < slidesArray.length; i++) {
        const item = slidesArray[i];
        const fileName = `slide_${String(i + 1).padStart(2, "0")}.${ext}`;
        const absFile = path.join(absOutDir, fileName);
        const relFile = toPosixRel(outDirRel, fileName);
        const docHtml = wrapSlideFragment(item.html, width, height);

        await page.setContent(docHtml, { waitUntil: "load", timeout: 30_000 });
        await waitForAssets(page);
        await page.screenshot({
          path: absFile,
          type: format,
          ...(format === "jpeg" ? { quality: 92 } : {}),
        });

        renderedAbsPaths.push(absFile);
        renderedRelPaths.push(relFile);
        slideLabels.push(item.id ? `${String(i + 1).padStart(2, "0")} · ${item.id}` : `Slide ${String(i + 1).padStart(2, "0")}`);
      }
    } else {
      if (resolvedHtmlPath) {
        await page.goto(toFileUrl(resolvedHtmlPath), {
          waitUntil: "load",
          timeout: 30_000,
        });
      } else {
        await page.setContent(wrapSlideFragment(inlineHtml, width, height), {
          waitUntil: "load",
          timeout: 30_000,
        });
      }
      await waitForAssets(page);

      const locator = page.locator(selector);
      const count = await locator.count();

      if (count > 0) {
        for (let i = 0; i < count; i++) {
          const el = locator.nth(i);
          await el.scrollIntoViewIfNeeded();
          const fileName = `slide_${String(i + 1).padStart(2, "0")}.${ext}`;
          const absFile = path.join(absOutDir, fileName);
          const relFile = toPosixRel(outDirRel, fileName);

          await el.screenshot({
            path: absFile,
            type: format,
            ...(format === "jpeg" ? { quality: 92 } : {}),
          });

          const elId = await el.getAttribute("id");
          renderedAbsPaths.push(absFile);
          renderedRelPaths.push(relFile);
          slideLabels.push(
            elId
              ? `${String(i + 1).padStart(2, "0")} · ${elId}`
              : `Slide ${String(i + 1).padStart(2, "0")}`,
          );
        }
      } else {
        warnings.push(
          `No elements matched selector '${selector}'; captured full viewport as slide_01.${ext}`,
        );
        const fileName = `slide_01.${ext}`;
        const absFile = path.join(absOutDir, fileName);
        const relFile = toPosixRel(outDirRel, fileName);

        await page.screenshot({
          path: absFile,
          type: format,
          ...(format === "jpeg" ? { quality: 92 } : {}),
        });

        renderedAbsPaths.push(absFile);
        renderedRelPaths.push(relFile);
        slideLabels.push("Slide 01");
      }
    }

    await context.close();

    // Optional dark-studio contact sheet (sheet.png)
    let contactSheetRel: string | undefined;
    if (makeContactSheet && renderedAbsPaths.length > 0) {
      const cols = Math.min(4, Math.max(1, renderedAbsPaths.length));
      const thumbWidth = cols <= 2 ? 420 : cols === 3 ? 340 : 280;
      const sheetViewportWidth = Math.max(640, cols * thumbWidth + (cols + 1) * 24 + 48);

      const cardsHtml = renderedAbsPaths
        .map((absFile, idx) => {
          const label = escapeHtml(slideLabels[idx] ?? `Slide ${String(idx + 1).padStart(2, "0")}`);
          const src = toFileUrl(absFile);
          return `<div class="card">
            <div class="frame"><img src="${src}" alt="${label}" /></div>
            <div class="meta"><span>${label}</span><span>${width}&times;${height}</span></div>
          </div>`;
        })
        .join("\n");

      const sheetHtml = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<style>
  *, *::before, *::after { box-sizing: border-box; }
  body {
    margin: 0;
    padding: 28px 32px 36px;
    background: #090b10;
    color: #e6ebf5;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, sans-serif;
  }
  .header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    padding-bottom: 18px;
    margin-bottom: 22px;
    border-bottom: 1px solid #1d2230;
  }
  .title {
    font-size: 18px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: #f8fafc;
  }
  .subtitle {
    font-size: 12px;
    color: #8b95a9;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(${cols}, minmax(0, 1fr));
    gap: 20px;
  }
  .card {
    background: #111520;
    border: 1px solid #22293a;
    border-radius: 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .frame {
    background: #06080d;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 8px;
  }
  .frame img {
    width: 100%;
    height: auto;
    display: block;
    border-radius: 4px;
  }
  .meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 10px 12px;
    font-size: 12px;
    color: #b8c2d6;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    border-top: 1px solid #1b2130;
  }
</style>
</head>
<body>
  <div class="header">
    <div class="title">CUTROOM CONTACT SHEET · ${escapeHtml(deckId)}</div>
    <div class="subtitle">${renderedAbsPaths.length} slide${renderedAbsPaths.length === 1 ? "" : "s"} · ${width}&times;${height} @${deviceScaleFactor}x · ${format.toUpperCase()}</div>
  </div>
  <div class="grid">${cardsHtml}</div>
</body>
</html>`;

      const sheetContext = await browser.newContext({
        viewport: { width: sheetViewportWidth, height: 900 },
        deviceScaleFactor: 1,
      });
      const sheetPage = await sheetContext.newPage();
      // Write temp sheet HTML inside outDir briefly so file:// image refs load without cross-origin restrictions
      const tmpSheetHtml = path.join(absOutDir, ".sheet_tmp.html");
      fs.writeFileSync(tmpSheetHtml, sheetHtml, "utf-8");
      try {
        await sheetPage.goto(toFileUrl(tmpSheetHtml), { waitUntil: "load", timeout: 20_000 });
        await waitForAssets(sheetPage);
        const sheetAbs = path.join(absOutDir, "sheet.png");
        await sheetPage.screenshot({ path: sheetAbs, fullPage: true, type: "png" });
        contactSheetRel = toPosixRel(outDirRel, "sheet.png");
      } finally {
        fs.rmSync(tmpSheetHtml, { force: true });
        await sheetContext.close();
      }
    }

    // Optional print-ready multi-page PDF (deck.pdf) for LinkedIn carousels
    let pdfRel: string | undefined;
    if (makePdf && renderedAbsPaths.length > 0) {
      const pagesHtml = renderedAbsPaths
        .map(
          (absFile) =>
            `<section class="pdf-page"><img src="${toFileUrl(absFile)}" alt="" /></section>`,
        )
        .join("\n");

      const pdfHtml = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<style>
  @page { size: ${width}px ${height}px; margin: 0; }
  html, body { margin: 0; padding: 0; background: #000; }
  .pdf-page {
    width: ${width}px;
    height: ${height}px;
    overflow: hidden;
    page-break-after: always;
    break-after: page;
  }
  .pdf-page:last-child {
    page-break-after: auto;
    break-after: auto;
  }
  .pdf-page img {
    width: ${width}px;
    height: ${height}px;
    display: block;
    object-fit: cover;
  }
</style>
</head>
<body>${pagesHtml}</body>
</html>`;

      const pdfContext = await browser.newContext({
        viewport: { width, height },
        deviceScaleFactor: 1,
      });
      const pdfPage = await pdfContext.newPage();
      const tmpPdfHtml = path.join(absOutDir, ".pdf_tmp.html");
      fs.writeFileSync(tmpPdfHtml, pdfHtml, "utf-8");
      try {
        await pdfPage.goto(toFileUrl(tmpPdfHtml), { waitUntil: "load", timeout: 20_000 });
        await waitForAssets(pdfPage);
        const pdfAbs = path.join(absOutDir, "deck.pdf");
        await pdfPage.pdf({
          path: pdfAbs,
          width: `${width}px`,
          height: `${height}px`,
          printBackground: true,
          margin: { top: "0px", right: "0px", bottom: "0px", left: "0px" },
        });
        pdfRel = toPosixRel(outDirRel, "deck.pdf");
      } finally {
        fs.rmSync(tmpPdfHtml, { force: true });
        await pdfContext.close();
      }
    }

    const outputs: Record<string, unknown> = {
      deck_id: deckId,
      out_dir: outDirRel,
      slide_count: renderedRelPaths.length,
      slides: renderedRelPaths,
      width,
      height,
    };
    if (contactSheetRel) {
      outputs.contact_sheet = contactSheetRel;
    }
    if (pdfRel) {
      outputs.pdf = pdfRel;
    }

    return {
      ok: true,
      job_id: req.job_id,
      provider,
      outputs,
      warnings,
    };
  } finally {
    await browser.close();
  }
}
