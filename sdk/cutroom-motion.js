/**
 * Cutroom Motion SDK (sdk/cutroom-motion.js)
 * Deterministic, frame-accurate motion primitives for HTML/SVG/Canvas scenes driven by `window.__VH_SEEK__(frame)`.
 * Includes spring physics, organic idle loops (inspired by rossark-motion), Catmull-Rom continuous flow,
 * virtual camera with velocity-based motion blur, seamless transitions, and audio-reactive envelope sampling.
 * Zero external dependencies. Drop into any scene with `<script src="../../../sdk/cutroom-motion.js"></script>`.
 */
(function (global) {
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const invLerp = (a, b, v) => clamp((v - a) / Math.max(1e-6, b - a));
  const remap = (v, inA, inB, outA, outB, easeFn = (x) => x) => lerp(outA, outB, easeFn(invLerp(inA, inB, v)));

  // Graph-editor curves (fast-out / smooth-settle — avoid robotic linear motion)
  const easeOutExpo = (x) => {
    const t = clamp(x);
    return t >= 1 ? 1 : 1 - Math.pow(2, -10 * t);
  };
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOutCubic = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutBack = (x, s = 1.45) => {
    const t = clamp(x);
    const c3 = s + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + s * Math.pow(t - 1, 2);
  };

  /** Critically / lightly damped spring (Apple / Remotion feel). `tSec` = elapsed seconds since trigger. */
  function spring(tSec, opts = {}) {
    if (tSec <= 0) return 0;
    const stiffness = opts.stiffness ?? 180;
    const damping = opts.damping ?? 20;
    const mass = opts.mass ?? 1;
    const w0 = Math.sqrt(stiffness / mass);
    const zeta = damping / (2 * Math.sqrt(stiffness * mass));
    if (zeta < 1) {
      const wd = w0 * Math.sqrt(1 - zeta * zeta);
      return 1 - Math.exp(-zeta * w0 * tSec) * (Math.cos(wd * tSec) + ((zeta * w0) / wd) * Math.sin(wd * tSec));
    }
    return 1 - (1 + w0 * tSec) * Math.exp(-w0 * tSec);
  }

  /** Overlapping action helper: spring progress 0..1 for item `index` starting at `startSec + index * staggerSec`. */
  function stagger(tSec, index, startSec = 0, staggerSec = 0.085, springOpts = {}) {
    return spring(tSec - (startSec + index * staggerSec), springOpts);
  }

  // --- Organic Living Motion Primitives (unified clock, zero dead stops) ---

  /** Deterministic pseudo-random 0..1 from integer seed `i` (never use Math.random() in deterministic renders). */
  function seeded(i) {
    const x = Math.sin((i + 1) * 12.9898 + 78.233) * 43758.5453123;
    return x - Math.floor(x);
  }

  /** Smooth sine wave in [-1, 1] with period in seconds and normalized phase offset 0..1. */
  function wave(tSec, periodSec = 3.0, phase = 0) {
    return Math.sin(((tSec / Math.max(1e-4, periodSec)) + phase) * Math.PI * 2);
  }

  /** Bell envelope 0 -> 1 -> 0 over normalized progress `p` in [0, 1] (ideal for smoke wisps, ripples, glints). */
  function bell(p) {
    const t = clamp(p);
    return Math.sin(t * Math.PI);
  }

  /** Repeating normalized sawtooth 0..1 over `periodSec` with optional phase `offset` (0..1). */
  function loop(tSec, periodSec = 4.0, offset = 0) {
    const raw = (tSec / Math.max(1e-4, periodSec)) + offset;
    return raw - Math.floor(raw);
  }

  /**
   * Continuous Catmull-Rom spline through key poses `[{ t, v }]` so motion glides through poses
   * instead of stopping dead at every keyframe.
   */
  function flow(tSec, keys) {
    if (!keys || !keys.length) return 0;
    if (keys.length === 1 || tSec <= keys[0].t) return keys[0].v;
    const last = keys[keys.length - 1];
    if (tSec >= last.t) return last.v;
    let i = 0;
    while (i < keys.length - 2 && tSec > keys[i + 1].t) i++;
    const p0 = keys[Math.max(0, i - 1)].v;
    const p1 = keys[i].v;
    const p2 = keys[i + 1].v;
    const p3 = keys[Math.min(keys.length - 1, i + 2)].v;
    const u = invLerp(keys[i].t, keys[i + 1].t, tSec);
    const u2 = u * u;
    const u3 = u2 * u;
    return 0.5 * (
      (2 * p1) +
      (-p0 + p2) * u +
      (2 * p0 - 5 * p1 + 4 * p2 - p3) * u2 +
      (-p0 + 3 * p1 - 3 * p2 + p3) * u3
    );
  }

  /**
   * Keyframed Virtual Camera for continuous pan, zoom-into-detail, smooth drift, and velocity sampling.
   * Keyframes: [{ t: seconds, x: 0..1 focusX, y: 0..1 focusY, zoom: 1.0, rot: deg, ease?: fn }]
   */
  class Camera {
    constructor(keyframes) {
      this.keyframes = [...keyframes].sort((a, b) => a.t - b.t);
    }

    sample(tSec) {
      const kfs = this.keyframes;
      if (!kfs.length) return { x: 0.5, y: 0.5, zoom: 1, rot: 0 };
      if (tSec <= kfs[0].t) return { x: 0.5, y: 0.5, zoom: 1, rot: 0, ...kfs[0] };
      const last = kfs[kfs.length - 1];
      if (tSec >= last.t) return { x: 0.5, y: 0.5, zoom: 1, rot: 0, ...last };
      for (let i = 0; i < kfs.length - 1; i++) {
        const a = kfs[i];
        const b = kfs[i + 1];
        if (tSec >= a.t && tSec <= b.t) {
          const ease = b.ease || easeInOutCubic;
          const p = ease(invLerp(a.t, b.t, tSec));
          return {
            x: lerp(a.x ?? 0.5, b.x ?? 0.5, p),
            y: lerp(a.y ?? 0.5, b.y ?? 0.5, p),
            zoom: lerp(a.zoom ?? 1, b.zoom ?? 1, p),
            rot: lerp(a.rot ?? 0, b.rot ?? 0, p),
          };
        }
      }
      return { x: 0.5, y: 0.5, zoom: 1, rot: 0, ...last };
    }

    /** Instantaneous camera velocity (useful for subtle shutter-angle motion blur during whip pans/zooms). */
    velocity(tSec, dt = 1 / 60) {
      const a = this.sample(Math.max(0, tSec - dt));
      const b = this.sample(tSec + dt);
      const span = Math.max(1e-4, 2 * dt);
      return {
        vx: (b.x - a.x) / span,
        vy: (b.y - a.y) / span,
        vZoom: (b.zoom - a.zoom) / span,
        speed: Math.hypot((b.x - a.x) / span, (b.y - a.y) / span, ((b.zoom - a.zoom) / span) * 0.6),
      };
    }

    /** Apply virtual camera transform to a 2D CanvasRenderingContext2D of dimensions (w, h). */
    applyCanvas(ctx, w, h, tSec) {
      const s = this.sample(tSec);
      ctx.translate(w / 2, h / 2);
      if (s.rot) ctx.rotate((s.rot * Math.PI) / 180);
      ctx.scale(s.zoom, s.zoom);
      ctx.translate(-s.x * w, -s.y * h);
      return s;
    }

    /** Return a GPU-accelerated CSS transform string for an HTML/SVG stage container. */
    cssTransform(w, h, tSec) {
      const s = this.sample(tSec);
      const tx = (0.5 - s.x) * w;
      const ty = (0.5 - s.y) * h;
      return `translate3d(${tx.toFixed(2)}px, ${ty.toFixed(2)}px, 0) scale(${s.zoom.toFixed(4)}) rotate(${s.rot.toFixed(3)}deg)`;
    }

    /** Subtle shutter-angle CSS blur (`blur(Xpx)`) that activates only during fast camera whips. */
    motionBlurCss(tSec, strength = 2.6, maxPx = 4.5) {
      const v = this.velocity(tSec);
      const px = clamp((v.speed - 0.18) * strength, 0, maxPx);
      return px > 0.15 ? `blur(${px.toFixed(2)}px)` : "none";
    }
  }

  /**
   * Smooth End->Start transition bridge centered on `cutSec` over `durSec` (default 0.42s).
   * Returns `{ p, outAlpha, inAlpha, outX, inX, outScale, inScale }` for seamless scene handoffs.
   */
  function transitionBridge(tSec, cutSec, durSec = 0.42, kind = "pushLeft", spanPx = 180) {
    const start = cutSec - durSec / 2;
    const p = easeInOutCubic(invLerp(start, start + durSec, tSec));
    if (kind === "crossfade") {
      return { p, outAlpha: 1 - p, inAlpha: p, outX: 0, inX: 0, outScale: lerp(1, 0.985, p), inScale: lerp(1.015, 1, p) };
    }
    if (kind === "zoomThrough") {
      return { p, outAlpha: 1 - p, inAlpha: p, outX: 0, inX: 0, outScale: lerp(1, 1.24, p), inScale: lerp(0.84, 1, p) };
    }
    if (kind === "pushRight") {
      return { p, outAlpha: 1 - p, inAlpha: p, outX: lerp(0, spanPx, p), inX: lerp(-spanPx, 0, p), outScale: 1, inScale: 1 };
    }
    return { p, outAlpha: 1 - p, inAlpha: p, outX: lerp(0, -spanPx, p), inX: lerp(spanPx, 0, p), outScale: 1, inScale: 1 };
  }

  /** Hex color interpolation (`#F7F5EF` -> `#0E1117`) for smooth light/dark background bridges. */
  function lerpHex(hexA, hexB, p) {
    const t = clamp(p);
    const parse = (h) => {
      const c = h.replace("#", "");
      return [parseInt(c.slice(0, 2), 16), parseInt(c.slice(2, 4), 16), parseInt(c.slice(4, 6), 16)];
    };
    const a = parse(hexA);
    const b = parse(hexB);
    return `rgb(${Math.round(lerp(a[0], b[0], t))}, ${Math.round(lerp(a[1], b[1], t))}, ${Math.round(lerp(a[2], b[2], t))})`;
  }

  /** Smoothly animate an SVG path's stroke reveal (`p` in 0..1). */
  function drawPathProgress(pathEl, p) {
    if (!pathEl || typeof pathEl.getTotalLength !== "function") return;
    const len = pathEl.getTotalLength();
    pathEl.style.strokeDasharray = `${len}`;
    pathEl.style.strokeDashoffset = `${len * (1 - clamp(p))}`;
  }

  /** Smooth numeric counter between `from` and `to` over `[t0, t1]`. */
  function animateCount(tSec, t0, t1, from, to, decimals = 0) {
    const val = lerp(from, to, easeOutExpo(invLerp(t0, t1, tSec)));
    return decimals > 0 ? val.toFixed(decimals) : Math.round(val).toLocaleString();
  }

  /**
   * Sample a Cutroom `audio_envelope.json` array (produced by `audio_envelope` MCP op) at a given frame.
   * Returns `{ rms, bass, peak }` in 0..1 for beat-reactive scale, glow, or waveform bars.
   */
  function sampleEnvelope(envData, frame) {
    if (!envData || !Array.isArray(envData.frames) || !envData.frames.length) {
      return { rms: 0, bass: 0, peak: 0 };
    }
    const idx = clamp(Math.round(frame), 0, envData.frames.length - 1);
    const row = envData.frames[idx];
    if (Array.isArray(row)) {
      return { rms: row[0] || 0, bass: row[1] || 0, peak: row[2] || 0 };
    }
    return { rms: row.rms || 0, bass: row.bass || 0, peak: row.peak || 0 };
  }

  global.CutroomMotion = {
    clamp,
    lerp,
    invLerp,
    remap,
    easeOutExpo,
    easeOutCubic,
    easeInOutCubic,
    easeOutBack,
    spring,
    stagger,
    seeded,
    wave,
    bell,
    loop,
    flow,
    Camera,
    transitionBridge,
    lerpHex,
    drawPathProgress,
    animateCount,
    sampleEnvelope,
  };
})(window);
