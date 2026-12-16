# Geo-Map Animation Rules (`motion-craft/rules/maps-geo`)

Create Johnny Harris / Vox-grade animated maps & 3D globes with zero After Effects or API keys using **`sdk/cutroom-maps.js`**.

## Quick Pattern
```html
<script src="../../../sdk/cutroom-motion.js"></script>
<script src="../../../sdk/cutroom-maps.js"></script>
<canvas id="c" width="1920" height="1080"></canvas>
<script>
const ctx = c.getContext("2d");
const map = new CutroomMaps.WorldMap(ctx, { width: 1920, height: 1080, theme: "darkIntel", mode: "mercator" }); // or mode: "globe", theme: "parchment" | "editorial"
window.__VH_SEEK__ = (frame) => {
  const t = frame / 30;
  const p = CutroomMotion.easeInOutCubic(CutroomMotion.invLerp(0, 4, t));
  map.setCamera({ lon: CutroomMotion.lerp(-74, -0.1, p), lat: CutroomMotion.lerp(40, 51, p), zoom: CutroomMotion.lerp(1.4, 2.6, p) });
  map.drawBase();
  map.drawRoute([-74.0, 40.7], [-0.1, 51.5], CutroomMotion.easeOutExpo(CutroomMotion.invLerp(0.4, 3.2, t)), { dashOffset: t * 48 });
  map.drawPin([-74.0, 40.7], "New York", CutroomMotion.spring(t - 0.2), { pulse: CutroomMotion.loop(t, 1.8) });
  map.drawPin([-0.1, 51.5], "London", CutroomMotion.spring(t - 2.8), { pulse: CutroomMotion.loop(t, 1.8, 0.5) });
};
</script>
```

## Directing Rules for Maps
- **Maps Are Characters, Not Wallpapers:** Glide smoothly from a wide continental view into the exact corridor/city as the narrator speaks (`setCamera` driven by `easeInOutCubic`).
- **Tactile Contrast:** Keep ocean & landmass muted (`parchment`, `editorial`, or `darkIntel`); reserve bright saturated red/cobalt/cyan strictly for active routes and focal pins.
- **Pin Timing:** Reveal destination callout tags *just* as the animated route tip arrives—pair with a subtle `micro-click` or `data-blip` SFX.
