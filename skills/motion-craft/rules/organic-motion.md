# Organic Living Motion Rules (`motion-craft/rules/organic-motion`)

Distilled from *rossark-motion-skill* and traditional animation principles. Making shapes move is easy; making them feel **alive** requires continuous, subtle, unified-clock physics.

## Core Principles
1. **One Unified Clock:** Drive every motion from `tSec = frame / fps`. Never use `Math.random()` (use `CutroomMotion.seeded(i)` so renders are 100% deterministic).
2. **Flow Through Poses (Never Stop Dead):** When an object moves through multiple waypoints, use `CutroomMotion.flow(tSec, [{t, v}, ...])` (Catmull-Rom spline) instead of separate eased tweens that brake to 0 velocity at every keyframe.
3. **Trailing / Secondary Action:** Secondary parts (tails, cables, badges, callout lines, glow rings) lag `0.08–0.18s` behind the primary hero's motion.
4. **Small Amplitudes, Subtle Idle Life:** Living motion is understated—`1.5–4°` sway, `2–4%` breathing pulse, `1.00x → 1.04x` slow drift. Never shake the whole frame or bounce UI chrome endlessly.

## Subject Physics Recipes (`sdk/cutroom-motion.js`)
- **Floating Object / Device / Card:** Rise smoothly from below, drift `±6–12px` with `wave(tSec, 4.0)`, and breathe its drop-shadow inversely with height.
- **Signals / Packets / Photons:** Travel along paths using `loop(tSec, period, seeded(i))` with `bell(p)` fade-in/fade-out at endpoints.
- **Ripples / Radio Waves / Sonar:** Rings expand `0 → 1` using `loop()` while opacity fades cleanly via `bell(p)`.
- **Gears / Turbines / Clocks:** Rotate linearly at ratios matching size/teeth; clock hands step once/sec with `easeOutBack`.
- **Lights / Screens / Stars:** Gentle `2–5%` glow pulse on `wave(tSec, 3.0)` or seeded twinkle—never harsh strobing.
- **Fast Camera Whips:** Apply `camera.motionBlurCss(tSec)` so fast pans/zooms get subtle shutter-angle blur and settle razor-sharp.
