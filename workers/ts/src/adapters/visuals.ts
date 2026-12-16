import fs from "node:fs";
import path from "node:path";
import type { BrandConfig, WorkerRequest, WorkerResponse } from "../types.js";

/**
 * Swappable visual asset worker:
 * - code-svg: zero-API deterministic SVG generator
 * - nano-banana-3: Google Gemini Nano Banana 3 (native alpha transparency & layer support)
 * - recraft-svg: Recraft V4 native editable SVG vector generator
 */
export async function runVisuals(req: WorkerRequest): Promise<WorkerResponse> {
  const provider = req.provider;
  const prompt = String(req.payload.prompt ?? "Untitled visual");
  const assetId = String(req.payload.asset_id ?? `asset-${req.cache_key.slice(0, 8)}`);
  const brand = (req.payload.brand as BrandConfig | undefined) ?? {
    name: "Default",
    palette: {
      background: "#0B0E14",
      surface: "#141923",
      primary: "#6EE7B7",
      accent: "#60A5FA",
      text: "#F8FAFC",
      muted: "#94A3B8",
      danger: "#F87171",
    },
    typography: { display_font: "Inter, sans-serif", body_font: "Inter, sans-serif", mono_font: "monospace" },
    motion: { default_easing: "power3.out", transition_ms: 350 },
  };

  const assetsDir = path.join(req.project_dir, "assets");
  fs.mkdirSync(assetsDir, { recursive: true });

  if (provider === "nano-banana-3") {
    const apiKey = process.env.GEMINI_API_KEY;
    if (!apiKey) {
      return {
        ok: false,
        job_id: req.job_id,
        provider,
        outputs: {},
        warnings: [],
        error: "GEMINI_API_KEY is not set. Set GEMINI_API_KEY or switch visuals provider to `code-svg`.",
      };
    }
    const model = String(req.payload.model ?? "gemini-nano-banana-3");
    const url = `https://generativelanguage.googleapis.com/v1beta/models/${encodeURIComponent(model)}:generateContent?key=${encodeURIComponent(apiKey)}`;
    const res = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        contents: [{ parts: [{ text: `${prompt}. Transparent alpha background, crisp vector-friendly edges.` }] }],
      }),
    });
    if (!res.ok) {
      return {
        ok: false,
        job_id: req.job_id,
        provider,
        outputs: {},
        warnings: [],
        error: `Gemini API returned ${res.status}: ${await res.text()}`,
      };
    }
    const data = (await res.json()) as Record<string, unknown>;
    const outMeta = path.join(assetsDir, `${assetId}.nano-banana.json`);
    fs.writeFileSync(outMeta, JSON.stringify(data, null, 2), "utf-8");
    return {
      ok: true,
      job_id: req.job_id,
      provider,
      outputs: { artifact_path: path.relative(req.project_dir, outMeta).replaceAll("\\", "/") },
      warnings: [],
    };
  }

  if (provider === "recraft-svg") {
    const apiKey = process.env.RECRAFT_API_KEY;
    if (!apiKey) {
      return {
        ok: false,
        job_id: req.job_id,
        provider,
        outputs: {},
        warnings: [],
        error: "RECRAFT_API_KEY is not set. Set RECRAFT_API_KEY or switch visuals provider to `code-svg`.",
      };
    }
    const res = await fetch("https://external.api.recraft.ai/v1/images/generations", {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${apiKey}`,
      },
      body: JSON.stringify({ prompt, style: "vector_illustration", response_format: "url" }),
    });
    if (!res.ok) {
      return {
        ok: false,
        job_id: req.job_id,
        provider,
        outputs: {},
        warnings: [],
        error: `Recraft API returned ${res.status}: ${await res.text()}`,
      };
    }
    const data = await res.json();
    const outMeta = path.join(assetsDir, `${assetId}.recraft.json`);
    fs.writeFileSync(outMeta, JSON.stringify(data, null, 2), "utf-8");
    return {
      ok: true,
      job_id: req.job_id,
      provider,
      outputs: { artifact_path: path.relative(req.project_dir, outMeta).replaceAll("\\", "/") },
      warnings: [],
    };
  }

  // Default: zero-cost brand-aligned SVG badge/diagram
  const svgPath = path.join(assetsDir, `${assetId}.svg`);
  const safeLabel = prompt.slice(0, 56).replaceAll("&", "&amp;").replaceAll("<", "&lt;");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540" width="960" height="540">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="${brand.palette.primary}" />
      <stop offset="100%" stop-color="${brand.palette.accent}" />
    </linearGradient>
  </defs>
  <rect width="960" height="540" rx="28" fill="${brand.palette.surface}" stroke="url(#g)" stroke-width="3" />
  <circle cx="120" cy="120" r="36" fill="url(#g)" opacity="0.9" />
  <text x="180" y="132" fill="${brand.palette.text}" font-family="${brand.typography.display_font}" font-size="32" font-weight="700">${safeLabel}</text>
  <rect x="84" y="210" width="792" height="12" rx="6" fill="${brand.palette.primary}" opacity="0.35" />
  <rect x="84" y="250" width="620" height="12" rx="6" fill="${brand.palette.accent}" opacity="0.28" />
</svg>
`;
  fs.writeFileSync(svgPath, svg, "utf-8");

  return {
    ok: true,
    job_id: req.job_id,
    provider: "code-svg",
    outputs: {
      artifact_path: path.relative(req.project_dir, svgPath).replaceAll("\\", "/"),
      svg_path: svgPath,
    },
    warnings: [],
  };
}
