# 3D Scenes & Device Mockups (`motion-craft/rules/3d-and-mockups`)

Build deterministic Three.js WebGL scenes and crisp Apple/Linear-style 3D product mockups using **`sdk/cutroom-3d.js`**.

## Rules for Three.js / WebGL Scenes
1. **Never Use `requestAnimationFrame`:** Headless Playwright renders frame-by-frame via `window.__VH_SEEK__(frame)`. Always bind via:
   ```js
   Cutroom3D.mountThreeScene({
     renderer, scene, camera, fps: 30,
     onFrame: (tSec, frame) => { mesh.rotation.y = tSec * 0.8; }
   });
   ```
2. **Lighting Beats Raw Geometry:** Always include a soft studio 3-point setup (ambient fill + warm key directional light + cool rim light) and subtle fog/background gradient so 3D looks cinematic rather than flat WebGL 1.0.

## Rules for SaaS / UGC Device Mockups
- Call `Cutroom3D.injectDeviceStyles()` to get `.cr-phone` and `.cr-browser` bezels, then drive gentle 3D hero tilt with `Cutroom3D.device3dTransform({ rotY, rotX, translateY })`.
- Put **real** captured UI video/screenshots (`capture_url`) inside the device frame instead of faking fake text buttons.
- Zoom *into* the specific feature/button being discussed instead of showing a tiny unreadable full-desktop screenshot for 20 seconds.
