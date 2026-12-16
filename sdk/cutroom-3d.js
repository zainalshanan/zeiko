/**
 * Cutroom 3D & Device Mockup Helper (sdk/cutroom-3d.js)
 * 1. Deterministic `mountThreeScene` bridge so Three.js WebGL scenes NEVER rely on `requestAnimationFrame`
 *    and render identically on every `window.__VH_SEEK__(frame)` capture.
 * 2. Clean 3D-perspective CSS device mockup helpers (iPhone, MacBook, Browser Window) for SaaS & UGC demos.
 */
(function (global) {
  /**
   * Bind a Three.js renderer + scene + camera to Cutroom's deterministic Playwright frame clock.
   * `onFrame(tSec, frame, fps)` updates meshes/cameras; renderer draws synchronously on every seek.
   */
  function mountThreeScene({ renderer, scene, camera, fps = 30, onFrame }) {
    const renderAt = (frame) => {
      const f = Number(frame) || 0;
      const tSec = f / fps;
      if (typeof onFrame === "function") onFrame(tSec, f, fps);
      renderer.render(scene, camera);
    };
    global.__VH_SEEK__ = renderAt;
    renderAt(0);
    return renderAt;
  }

  /**
   * Compute a sleek 3D CSS perspective transform for a floating phone/laptop/browser mockup.
   * Combine with `CutroomMotion.wave()` for subtle alive floating without nausea.
   */
  function device3dTransform({ rotY = -12, rotX = 6, rotZ = 0, scale = 1, translateY = 0, perspective = 1400 } = {}) {
    return `perspective(${perspective}px) translate3d(0, ${translateY.toFixed(2)}px, 0) rotateX(${rotX.toFixed(2)}deg) rotateY(${rotY.toFixed(2)}deg) rotateZ(${rotZ.toFixed(2)}deg) scale(${scale.toFixed(4)})`;
  }

  /**
   * Inject minimal CSS styles for `.cr-phone`, `.cr-browser`, and `.cr-macbook` crisp device bezels.
   */
  function injectDeviceStyles() {
    if (document.getElementById("cutroom-3d-styles")) return;
    const style = document.createElement("style");
    style.id = "cutroom-3d-styles";
    style.textContent = `
      .cr-browser {
        background: #0F172A;
        border: 1.5px solid rgba(255,255,255,0.14);
        border-radius: 18px;
        overflow: hidden;
        box-shadow: 0 36px 90px rgba(0,0,0,0.45), 0 0 0 1px rgba(255,255,255,0.06) inset;
      }
      .cr-browser-bar {
        height: 38px;
        background: rgba(255,255,255,0.04);
        border-bottom: 1px solid rgba(255,255,255,0.08);
        display: flex;
        align-items: center;
        padding: 0 16px;
        gap: 8px;
      }
      .cr-dot { width: 11px; height: 11px; border-radius: 50%; display: inline-block; }
      .cr-phone {
        background: #09090B;
        border: 10px solid #1F242D;
        border-radius: 46px;
        overflow: hidden;
        position: relative;
        box-shadow: 0 40px 95px rgba(0,0,0,0.52), 0 0 0 1.5px rgba(255,255,255,0.12);
      }
      .cr-phone::before {
        content: "";
        position: absolute;
        top: 12px;
        left: 50%;
        transform: translateX(-50%);
        width: 96px;
        height: 24px;
        background: #09090B;
        border-radius: 999px;
        z-index: 20;
      }
    `;
    document.head.appendChild(style);
  }

  global.Cutroom3D = { mountThreeScene, device3dTransform, injectDeviceStyles };
})(window);
