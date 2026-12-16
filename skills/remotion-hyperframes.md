---
name: remotion-hyperframes
category: motion-engines
best_for: Choosing and running deterministic HTML/GSAP (HyperFrames-style) vs. Remotion React compositions inside Cutroom
---

# Motion Graphics Engines: HyperFrames (HTML/GSAP) vs. Remotion

Cutroom supports **deterministic frame-accurate code-based motion graphics** (the exact same foundation powering HyperFrames and Remotion) with zero proprietary lock-in.

## Engine 1: Deterministic HTML/CSS/JS + Spring/GSAP (HyperFrames Pattern — Built-In & Instant!)
- **How it works:** Write a self-contained `scenes/<id>/index.html` at exact `1080×1920` (9:16) or `1920×1080` (16:9) exposing `window.__VH_SEEK__(frame)` at `30fps` (or `60fps`).
- **Two modes via `render_scene_video`:**
  1. **`transparent: true` → Lossless RGBA `.mov`** (for floating badges, iOS notification banners, stat cards, and kinetic typography composited OVER talking-head footage).
  2. **`transparent: false` → Crisp H.264 `.mp4`** (for full-screen Apple Keynote 3D iPhone product demos, animated booking walkthroughs, and motion-design B-roll cutaways dropped into `broll_clips`!).
- **Why it shines:** Zero React bundler overhead, supports CSS 3D perspective, `backdrop-filter`, SVG path animations, real brand fonts & images, and Apache-2.0 freedom.
- **Built-In Parallel Rendering, Caching & Resume (No Artificial Splitting Needed):**
  - Cutroom's `render_scene_video` worker automatically parallelizes `window.__VH_SEEK__(frame)` across multiple concurrent Chromium pages inside one browser, uses fast frame capture for opaque `.mp4` scenes, checkpoints frames atomically (so an interrupted render resumes where it left off), and caches completed scenes by content hash in `.vh-cache/`.
  - Keep your scene structure clean and token-efficient: use **one cohesive HTML scene** for a unified multi-beat motion storytime, or **separate overlay scenes** when layering independent callouts on talking-head footage (consecutive scene ops in a `cutroom_execute` batch also render up to 3 in parallel).

## Engine 2: Remotion (`remotion` + `@remotion/renderer` — React Component Videos)
- **When to reach for Remotion:**
  - You want to import **actual React/Tailwind components directly** from a client's React codebase (e.g., `acme-website`) and animate them with Remotion's `<Sequence>`, `spring()`, and `interpolate()`.
  - You want interactive multi-scene Remotion Studio live scrubbing (`npx remotion studio`).
- **How to run inside any Cutroom project (no lock-in!):**
  1. Scaffold or run Remotion right inside `<project_dir>/remotion/` (or install `remotion` + `@remotion/cli` + `@remotion/renderer`).
  2. Render directly to `<project_dir>/raw/<clip>.mp4` (for B-roll cutaways) or `<project_dir>/renders/<output>.mp4` (for full motion-graphic explainers).
  3. Reference the rendered file in `edit_plan.json` (or play it directly in Cutroom Studio!).

## Deterministic Spring Math Helper (Drop Into Any HTML Scene!)
```js
// Critically/lightly damped spring returning 0 -> 1 smoothly like Apple / Remotion spring()
function spring(t, { stiffness = 170, damping = 22, mass = 1 } = {}) {
  if (t <= 0) return 0;
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  if (zeta < 1) {
    const wd = w0 * Math.sqrt(1 - zeta * zeta);
    return 1 - Math.exp(-zeta * w0 * t) * (Math.cos(wd * t) + (zeta * w0 / wd) * Math.sin(wd * t));
  }
  return 1 - (1 + w0 * t) * Math.exp(-w0 * t);
}
```
Always inspect a 6-frame contact sheet of your rendered motion scene before compositing into the final master!
