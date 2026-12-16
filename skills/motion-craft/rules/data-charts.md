# Animated Data & Chart Rules (`motion-craft/rules/data-charts`)

Turn numbers and comparisons into Vox-grade animated visual stories using **`sdk/cutroom-charts.js`** + **`sdk/cutroom-motion.js`**.

## Quick Pattern
```html
<script src="../../../sdk/cutroom-motion.js"></script>
<script src="../../../sdk/cutroom-charts.js"></script>
```
- **Bar Comparisons:** `CutroomCharts.drawBarChart(ctx, { x: 180, y: 260, w: 1520, h: 560 }, items, tSec, { unit: " ms", highlight: true })`
- **Trends / Growth Curves:** `CutroomCharts.drawLineChart(ctx, { x: 200, y: 240, w: 1500, h: 540 }, points, CutroomMotion.easeOutExpo(CutroomMotion.invLerp(0.3, 3.0, tSec)))`
- **Hero KPI Counters:** `CutroomMotion.animateCount(tSec, 0.2, 1.8, 0, 1400000)`

## Directing Rules for Data Visuals
1. **One Insight Per Chart:** Highlight the 1 hero bar/spike in your accent color and mute all comparison bars (`#94A3B8` or `rgba(255,255,255,0.22)`).
2. **Never Crowd Axes:** Show at most 5–7 labels. Round numbers cleanly (`$4.2B`, `99.4%`, `12ms`) so viewers absorb the point in `<2 seconds`.
3. **Final Frame = The Story:** End every chart animation cleanly settled with the key takeaway clearly legible for at least `1.5–2.5s` while a gentle `1.00x → 1.03x` camera drift keeps the frame alive.
