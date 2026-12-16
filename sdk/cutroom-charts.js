/**
 * Cutroom Data-Viz Primitives (sdk/cutroom-charts.js)
 * Deterministic, spring-animated Vox / financial chart renderers for 2D Canvas scenes.
 * Zero external dependencies. Pair with `sdk/cutroom-motion.js`.
 */
(function (global) {
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (clamp(x) >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));

  /**
   * Draw an animated horizontal or vertical bar chart with staggered reveals & crisp value labels.
   * items: [{ label, value, color?, highlight? }]
   */
  function drawBarChart(ctx, rect, items, tSec, opts = {}) {
    const startSec = opts.startSec ?? 0;
    const staggerSec = opts.staggerSec ?? 0.09;
    const growSec = opts.growSec ?? 0.65;
    const maxVal = opts.maxVal || Math.max(...items.map((d) => d.value), 1) * 1.12;
    const textColor = opts.textColor || "#0F172A";
    const mutedColor = opts.mutedColor || "#64748B";
    const defaultColor = opts.color || "#1D4ED8";
    const unit = opts.unit || "";

    ctx.save();
    const gap = opts.gap ?? 18;
    const n = items.length;
    const horizontal = opts.horizontal !== false;

    if (horizontal) {
      const labelW = opts.labelWidth ?? 180;
      const barMaxW = Math.max(60, rect.w - labelW - 95);
      const rowH = Math.min(opts.maxBarSize ?? 52, (rect.h - gap * (n - 1)) / Math.max(1, n));
      items.forEach((item, i) => {
        const p = easeOutExpo(clamp((tSec - (startSec + i * staggerSec)) / growSec));
        const y = rect.y + i * (rowH + gap);
        const bw = (item.value / maxVal) * barMaxW * p;

        // Label
        ctx.font = opts.labelFont || '600 20px "Inter", system-ui, sans-serif';
        ctx.fillStyle = item.highlight ? textColor : mutedColor;
        ctx.textAlign = "right";
        ctx.textBaseline = "middle";
        ctx.fillText(item.label, rect.x + labelW - 18, y + rowH / 2);

        // Track
        ctx.fillStyle = opts.trackColor || "rgba(148,163,184,0.16)";
        ctx.beginPath();
        ctx.roundRect(rect.x + labelW, y, barMaxW, rowH, 8);
        ctx.fill();

        // Active bar
        if (bw > 2) {
          ctx.fillStyle = item.color || defaultColor;
          ctx.beginPath();
          ctx.roundRect(rect.x + labelW, y, bw, rowH, 8);
          ctx.fill();
        }

        // Value readout
        if (p > 0.05) {
          ctx.textAlign = "left";
          ctx.font = opts.valueFont || '700 20px "JetBrains Mono", monospace';
          ctx.fillStyle = textColor;
          const shown = Math.round(item.value * p).toLocaleString();
          ctx.fillText(`${shown}${unit}`, rect.x + labelW + bw + 14, y + rowH / 2);
        }
      });
    } else {
      const colW = Math.min(opts.maxBarSize ?? 84, (rect.w - gap * (n - 1)) / Math.max(1, n));
      const totalW = n * colW + (n - 1) * gap;
      const ox = rect.x + (rect.w - totalW) / 2;
      const usableH = rect.h - 56;
      items.forEach((item, i) => {
        const p = easeOutExpo(clamp((tSec - (startSec + i * staggerSec)) / growSec));
        const x = ox + i * (colW + gap);
        const bh = (item.value / maxVal) * usableH * p;
        const y = rect.y + usableH - bh;

        if (bh > 2) {
          ctx.fillStyle = item.color || defaultColor;
          ctx.beginPath();
          ctx.roundRect(x, y, colW, bh, [8, 8, 2, 2]);
          ctx.fill();
        }
        ctx.textAlign = "center";
        ctx.fillStyle = mutedColor;
        ctx.font = opts.labelFont || '600 18px "Inter", system-ui, sans-serif';
        ctx.fillText(item.label, x + colW / 2, rect.y + usableH + 28);
        if (p > 0.1) {
          ctx.fillStyle = textColor;
          ctx.font = opts.valueFont || '700 19px "JetBrains Mono", monospace';
          ctx.fillText(`${Math.round(item.value * p).toLocaleString()}${unit}`, x + colW / 2, y - 14);
        }
      });
    }
    ctx.restore();
  }

  /**
   * Draw an animated editorial line/area chart that reveals smoothly from left to right.
   * points: [{ xLabel, value }]
   */
  function drawLineChart(ctx, rect, points, progress = 1, opts = {}) {
    if (!points || points.length < 2) return;
    const p = clamp(progress);
    const minV = opts.minVal ?? 0;
    const maxV = opts.maxVal ?? Math.max(...points.map((d) => d.value), 1) * 1.12;
    const color = opts.color || "#1D4ED8";
    const gridColor = opts.gridColor || "rgba(148,163,184,0.22)";
    const textColor = opts.textColor || "#475569";

    const coords = points.map((pt, i) => ({
      x: rect.x + (i / (points.length - 1)) * rect.w,
      y: rect.y + rect.h - ((pt.value - minV) / Math.max(1e-6, maxV - minV)) * rect.h,
      label: pt.xLabel,
      value: pt.value,
    }));

    ctx.save();
    // Subtle horizontal guide lines
    ctx.strokeStyle = gridColor;
    ctx.lineWidth = 1;
    for (let g = 0; g <= 3; g++) {
      const gy = rect.y + (g / 3) * rect.h;
      ctx.beginPath();
      ctx.moveTo(rect.x, gy);
      ctx.lineTo(rect.x + rect.w, gy);
      ctx.stroke();
    }

    // Reveal clip
    const clipW = rect.w * p;
    ctx.save();
    ctx.beginPath();
    ctx.rect(rect.x - 10, rect.y - 30, clipW + 20, rect.h + 60);
    ctx.clip();

    // Area gradient fill
    if (opts.fillArea !== false) {
      const grad = ctx.createLinearGradient(0, rect.y, 0, rect.y + rect.h);
      grad.addColorStop(0, opts.areaTop || "rgba(29, 78, 216, 0.24)");
      grad.addColorStop(1, "rgba(29, 78, 216, 0.0)");
      ctx.beginPath();
      ctx.moveTo(coords[0].x, rect.y + rect.h);
      coords.forEach((c) => ctx.lineTo(c.x, c.y));
      ctx.lineTo(coords[coords.length - 1].x, rect.y + rect.h);
      ctx.closePath();
      ctx.fillStyle = grad;
      ctx.fill();
    }

    // Crisp curve
    ctx.beginPath();
    coords.forEach((c, i) => (i === 0 ? ctx.moveTo(c.x, c.y) : ctx.lineTo(c.x, c.y)));
    ctx.strokeStyle = color;
    ctx.lineWidth = opts.lineWidth || 4;
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    ctx.stroke();
    ctx.restore();

    // Animated leading marker dot
    const exactIdx = p * (coords.length - 1);
    const i0 = Math.floor(exactIdx);
    const i1 = Math.min(coords.length - 1, i0 + 1);
    const f = exactIdx - i0;
    const hx = coords[i0].x + (coords[i1].x - coords[i0].x) * f;
    const hy = coords[i0].y + (coords[i1].y - coords[i0].y) * f;
    if (p > 0.01) {
      ctx.beginPath();
      ctx.arc(hx, hy, 7, 0, Math.PI * 2);
      ctx.fillStyle = "#FFFFFF";
      ctx.fill();
      ctx.lineWidth = 3.5;
      ctx.strokeStyle = color;
      ctx.stroke();
    }

    // Sparse x-axis labels (avoid overlap)
    const step = Math.max(1, Math.ceil(coords.length / 6));
    ctx.fillStyle = textColor;
    ctx.font = opts.axisFont || '600 16px "Inter", system-ui, sans-serif';
    ctx.textAlign = "center";
    for (let i = 0; i < coords.length; i += step) {
      if (coords[i].label) ctx.fillText(coords[i].label, coords[i].x, rect.y + rect.h + 28);
    }
    ctx.restore();
  }

  global.CutroomCharts = { drawBarChart, drawLineChart };
})(window);
