/**
 * Cutroom Geo-Map Engine (sdk/cutroom-maps.js)
 * Zero-dependency, deterministic Johnny Harris / Vox style animated world map & 3D globe renderer.
 * Supports smooth Mercator pan/zoom OR 3D Orthographic globe spin, animated great-circle routes
 * (flight paths, submarine fiber cables, trade corridors), pulsing pins, and parchment/intel/editorial themes.
 * Drop into any HTML scene: `<script src="../../../sdk/cutroom-maps.js"></script>`
 */
(function (global) {
  const DEG = Math.PI / 180;

  // Compact real-coordinate stylized continental polygons ([lon, lat] rings) — zero external network needed.
  const CONTINENTS = {
    northAmerica: [
      [-168, 65], [-162, 70], [-140, 70], [-125, 70], [-110, 68], [-95, 62], [-80, 62], [-64, 60],
      [-55, 52], [-60, 45], [-70, 42], [-76, 35], [-81, 25], [-83, 30], [-90, 29], [-97, 26],
      [-96, 19], [-87, 21], [-83, 15], [-79, 9], [-84, 10], [-92, 15], [-105, 20], [-112, 31],
      [-117, 33], [-124, 41], [-125, 49], [-135, 57], [-152, 60], [-165, 60], [-168, 65]
    ],
    greenland: [
      [-52, 60], [-42, 61], [-32, 68], [-20, 76], [-26, 82], [-50, 82], [-68, 76], [-56, 68], [-52, 60]
    ],
    southAmerica: [
      [-79, 9], [-72, 12], [-61, 10], [-50, 2], [-35, -6], [-38, -14], [-41, -23], [-48, -28],
      [-54, -35], [-63, -41], [-68, -54], [-74, -52], [-73, -40], [-71, -18], [-81, -5], [-79, 9]
    ],
    europe: [
      [-9, 37], [-9, 43], [-2, 44], [-5, 48], [2, 51], [8, 54], [10, 58], [5, 61], [14, 68],
      [28, 71], [42, 67], [58, 68], [60, 56], [46, 48], [38, 45], [29, 41], [23, 37], [16, 39],
      [12, 45], [5, 43], [-5, 36], [-9, 37]
    ],
    uk: [
      [-6, 50], [2, 51], [1, 55], [-3, 58], [-6, 57], [-5, 53], [-6, 50]
    ],
    africa: [
      [-17, 15], [-13, 28], [-6, 36], [10, 37], [25, 32], [33, 31], [43, 12], [51, 11], [42, -2],
      [40, -15], [33, -26], [28, -33], [18, -34], [14, -22], [11, -6], [8, 4], [-8, 5], [-17, 15]
    ],
    madagascar: [
      [44, -25], [47, -25], [50, -13], [47, -15], [44, -21], [44, -25]
    ],
    asia: [
      [29, 41], [36, 36], [35, 30], [43, 13], [56, 22], [59, 25], [68, 23], [77, 8], [86, 21],
      [98, 16], [103, 2], [108, 12], [108, 21], [121, 24], [122, 32], [120, 40], [129, 36],
      [135, 44], [142, 53], [162, 60], [178, 66], [140, 73], [104, 77], [70, 72], [58, 68],
      [60, 56], [46, 48], [38, 45], [29, 41]
    ],
    japan: [
      [130, 32], [136, 34], [141, 38], [145, 44], [141, 45], [136, 37], [130, 32]
    ],
    indonesia: [
      [96, 5], [106, -6], [118, -8], [128, -6], [140, -5], [138, -2], [124, 1], [105, -2], [96, 5]
    ],
    australia: [
      [114, -22], [122, -17], [131, -12], [142, -11], [149, -20], [153, -28], [149, -38],
      [138, -35], [129, -32], [115, -34], [113, -26], [114, -22]
    ],
    newZealand: [
      [167, -46], [173, -41], [178, -37], [175, -35], [170, -43], [167, -46]
    ],
  };

  const THEMES = {
    parchment: {
      ocean: "#E8E2D4",
      grid: "rgba(92, 78, 58, 0.14)",
      land: "#F7F3E9",
      landStroke: "#8C7D65",
      route: "#D13B2E",
      routeGlow: "rgba(209, 59, 46, 0.28)",
      pin: "#1D4ED8",
      labelBg: "rgba(255, 252, 245, 0.94)",
      labelText: "#1C1917",
      labelBorder: "#C6B89E",
    },
    editorial: {
      ocean: "#EDF1F5",
      grid: "rgba(30, 58, 138, 0.08)",
      land: "#F7F5EF",
      landStroke: "#94A3B8",
      route: "#1D4ED8",
      routeGlow: "rgba(29, 78, 216, 0.24)",
      pin: "#E11D48",
      labelBg: "rgba(255, 255, 255, 0.95)",
      labelText: "#0F172A",
      labelBorder: "#CBD5E1",
    },
    darkIntel: {
      ocean: "#090D16",
      grid: "rgba(56, 189, 248, 0.10)",
      land: "#151D2E",
      landStroke: "#2E405F",
      route: "#38BDF8",
      routeGlow: "rgba(56, 189, 248, 0.42)",
      pin: "#F59E0B",
      labelBg: "rgba(15, 23, 42, 0.92)",
      labelText: "#F8FAFC",
      labelBorder: "#334155",
    },
  };

  /** Spherical linear interpolation along a great circle between [lon1, lat1] and [lon2, lat2]. */
  function greatCirclePoints(from, to, steps = 48) {
    const toVec = ([lon, lat]) => {
      const la = lat * DEG;
      const lo = lon * DEG;
      return [Math.cos(la) * Math.cos(lo), Math.cos(la) * Math.sin(lo), Math.sin(la)];
    };
    const a = toVec(from);
    const b = toVec(to);
    const dot = Math.max(-1, Math.min(1, a[0] * b[0] + a[1] * b[1] + a[2] * b[2]));
    const omega = Math.acos(dot);
    const pts = [];
    for (let i = 0; i <= steps; i++) {
      const f = i / steps;
      let v;
      if (omega < 1e-4) {
        v = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
      } else {
        const s = Math.sin(omega);
        const sa = Math.sin((1 - f) * omega) / s;
        const sb = Math.sin(f * omega) / s;
        v = [a[0] * sa + b[0] * sb, a[1] * sa + b[1] * sb, a[2] * sa + b[2] * sb];
      }
      const lat = Math.atan2(v[2], Math.hypot(v[0], v[1])) / DEG;
      const lon = Math.atan2(v[1], v[0]) / DEG;
      pts.push([lon, lat]);
    }
    return pts;
  }

  class WorldMap {
    /**
     * @param {CanvasRenderingContext2D} ctx
     * @param {{ width: number, height: number, theme?: 'parchment'|'editorial'|'darkIntel', mode?: 'mercator'|'globe' }} opts
     */
    constructor(ctx, opts = {}) {
      this.ctx = ctx;
      this.w = opts.width || ctx.canvas.width;
      this.h = opts.height || ctx.canvas.height;
      this.theme = { ...(THEMES[opts.theme || "darkIntel"] || THEMES.darkIntel), ...(opts.colors || {}) };
      this.mode = opts.mode || "mercator";
      this.centerLon = opts.centerLon ?? 0;
      this.centerLat = opts.centerLat ?? 20;
      this.zoom = opts.zoom ?? 1;
    }

    setCamera({ lon = 0, lat = 20, zoom = 1 } = {}) {
      this.centerLon = lon;
      this.centerLat = lat;
      this.zoom = zoom;
    }

    project(lon, lat) {
      if (this.mode === "globe") {
        const R = Math.min(this.w, this.h) * 0.40 * this.zoom;
        const la = lat * DEG;
        const la0 = this.centerLat * DEG;
        const dLo = (lon - this.centerLon) * DEG;
        const cosC = Math.sin(la0) * Math.sin(la) + Math.cos(la0) * Math.cos(la) * Math.cos(dLo);
        const x = this.w / 2 + R * Math.cos(la) * Math.sin(dLo);
        const y = this.h / 2 - R * (Math.cos(la0) * Math.sin(la) - Math.sin(la0) * Math.cos(la) * Math.cos(dLo));
        return { x, y, visible: cosC >= -0.02 };
      }
      // Smooth web Mercator centered on (centerLon, centerLat)
      const mercY = (degLat) => {
        const clamped = Math.max(-80, Math.min(80, degLat));
        return Math.log(Math.tan(Math.PI / 4 + (clamped * DEG) / 2));
      };
      const scale = (this.w / 360) * this.zoom;
      let dLon = lon - this.centerLon;
      while (dLon > 180) dLon -= 360;
      while (dLon < -180) dLon += 360;
      const x = this.w / 2 + dLon * scale;
      const y = this.h / 2 - (mercY(lat) - mercY(this.centerLat)) * (scale * (180 / Math.PI));
      return { x, y, visible: true };
    }

    drawBase() {
      const { ctx, w, h, theme } = this;
      ctx.save();
      ctx.fillStyle = theme.ocean;
      ctx.fillRect(0, 0, w, h);

      if (this.mode === "globe") {
        const R = Math.min(w, h) * 0.40 * this.zoom;
        const grad = ctx.createRadialGradient(w / 2 - R * 0.28, h / 2 - R * 0.25, R * 0.1, w / 2, h / 2, R);
        grad.addColorStop(0, theme.ocean === "#090D16" ? "#10203B" : theme.ocean);
        grad.addColorStop(1, theme.ocean);
        ctx.beginPath();
        ctx.arc(w / 2, h / 2, R, 0, Math.PI * 2);
        ctx.fillStyle = grad;
        ctx.fill();
        ctx.strokeStyle = theme.landStroke;
        ctx.lineWidth = 1.5;
        ctx.stroke();
        ctx.clip();
      }

      // Graticule lines
      ctx.strokeStyle = theme.grid;
      ctx.lineWidth = 1;
      for (let lon = -150; lon <= 180; lon += 30) {
        ctx.beginPath();
        let started = false;
        for (let lat = -75; lat <= 75; lat += 5) {
          const p = this.project(lon, lat);
          if (!p.visible) { started = false; continue; }
          if (!started) { ctx.moveTo(p.x, p.y); started = true; } else ctx.lineTo(p.x, p.y);
        }
        ctx.stroke();
      }
      for (let lat = -60; lat <= 60; lat += 30) {
        ctx.beginPath();
        let started = false;
        for (let lon = -180; lon <= 180; lon += 6) {
          const p = this.project(lon, lat);
          if (!p.visible) { started = false; continue; }
          if (!started) { ctx.moveTo(p.x, p.y); started = true; } else ctx.lineTo(p.x, p.y);
        }
        ctx.stroke();
      }

      // Landmasses
      ctx.fillStyle = theme.land;
      ctx.strokeStyle = theme.landStroke;
      ctx.lineWidth = 1.4;
      ctx.lineJoin = "round";
      for (const ring of Object.values(CONTINENTS)) {
        ctx.beginPath();
        let anyVisible = false;
        let prevX = null;
        ring.forEach(([lon, lat], idx) => {
          const p = this.project(lon, lat);
          if (!p.visible) return;
          if (!anyVisible || (prevX !== null && Math.abs(p.x - prevX) > this.w * 0.45)) {
            ctx.moveTo(p.x, p.y);
            anyVisible = true;
          } else {
            ctx.lineTo(p.x, p.y);
          }
          prevX = p.x;
        });
        if (anyVisible) {
          ctx.closePath();
          ctx.fill();
          ctx.stroke();
        }
      }
      ctx.restore();
    }

    /** Draw an animated great-circle route (progress 0..1) with optional glow & dashed trail. */
    drawRoute(fromLonLat, toLonLat, progress = 1, opts = {}) {
      const p = Math.max(0, Math.min(1, progress));
      if (p <= 0.001) return null;
      const pts = greatCirclePoints(fromLonLat, toLonLat, opts.steps || 56);
      const maxIdx = Math.max(1, Math.floor(pts.length * p));
      const { ctx, theme } = this;
      const color = opts.color || theme.route;

      ctx.save();
      ctx.lineCap = "round";
      ctx.lineJoin = "round";

      const trace = () => {
        ctx.beginPath();
        let started = false;
        let prevX = null;
        for (let i = 0; i < maxIdx; i++) {
          const pt = this.project(pts[i][0], pts[i][1]);
          if (!pt.visible) { started = false; continue; }
          if (!started || (prevX !== null && Math.abs(pt.x - prevX) > this.w * 0.45)) {
            ctx.moveTo(pt.x, pt.y);
            started = true;
          } else {
            ctx.lineTo(pt.x, pt.y);
          }
          prevX = pt.x;
        }
      };

      // Glow pass
      trace();
      ctx.strokeStyle = opts.glow || theme.routeGlow;
      ctx.lineWidth = (opts.width || 3.5) * 3.2;
      ctx.stroke();

      // Core dashed/solid pass
      trace();
      ctx.strokeStyle = color;
      ctx.lineWidth = opts.width || 3.5;
      if (opts.dashed !== false) {
        ctx.setLineDash(opts.dash || [10, 7]);
        ctx.lineDashOffset = -(opts.dashOffset || 0);
      }
      ctx.stroke();

      // Leading photon/pulse tip
      const headCoord = pts[Math.min(pts.length - 1, maxIdx - 1)];
      const head = this.project(headCoord[0], headCoord[1]);
      if (head.visible && p < 0.995) {
        ctx.setLineDash([]);
        ctx.beginPath();
        ctx.arc(head.x, head.y, (opts.width || 3.5) * 1.9, 0, Math.PI * 2);
        ctx.fillStyle = "#FFFFFF";
        ctx.fill();
        ctx.strokeStyle = color;
        ctx.lineWidth = 2.5;
        ctx.stroke();
      }
      ctx.restore();
      return head;
    }

    /** Draw a documentary location pin + crisp callout tag at [lon, lat]. */
    drawPin(lonLat, label, progress = 1, opts = {}) {
      const p = Math.max(0, Math.min(1, progress));
      if (p <= 0.01) return;
      const pt = this.project(lonLat[0], lonLat[1]);
      if (!pt.visible) return;
      const { ctx, theme } = this;
      const color = opts.color || theme.pin;

      ctx.save();
      ctx.globalAlpha = p;
      // Pulse ring
      const pulse = opts.pulse ?? 0;
      if (pulse > 0) {
        ctx.beginPath();
        ctx.arc(pt.x, pt.y, 7 + pulse * 18, 0, Math.PI * 2);
        ctx.strokeStyle = color;
        ctx.globalAlpha = p * (1 - pulse) * 0.55;
        ctx.lineWidth = 2;
        ctx.stroke();
        ctx.globalAlpha = p;
      }

      // Pin dot
      ctx.beginPath();
      ctx.arc(pt.x, pt.y, 6.5 * Math.min(1, p * 1.2), 0, Math.PI * 2);
      ctx.fillStyle = color;
      ctx.fill();
      ctx.lineWidth = 2.5;
      ctx.strokeStyle = "#FFFFFF";
      ctx.stroke();

      // Callout pill
      if (label) {
        ctx.font = opts.font || '700 18px "Inter", system-ui, sans-serif';
        const tw = ctx.measureText(label).width;
        const padX = 12;
        const boxW = tw + padX * 2;
        const boxH = 34;
        const bx = pt.x + (opts.dx ?? 14);
        const by = pt.y + (opts.dy ?? -boxH / 2);

        ctx.fillStyle = theme.labelBg;
        ctx.strokeStyle = theme.labelBorder;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.roundRect(bx, by, boxW, boxH, 7);
        ctx.fill();
        ctx.stroke();

        ctx.fillStyle = theme.labelText;
        ctx.textBaseline = "middle";
        ctx.fillText(label, bx + padX, by + boxH / 2 + 1);
      }
      ctx.restore();
    }
  }

  global.CutroomMaps = { WorldMap, greatCirclePoints, THEMES, CONTINENTS };
})(window);
