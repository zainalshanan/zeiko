import fs from "node:fs";
import path from "node:path";
import type { BrandConfig, StoryboardScene, WorkerRequest, WorkerResponse } from "../types.js";

/**
 * Remotion (React/TypeScript) scene adapter.
 * Emits a self-contained React scene component with `useCurrentFrame()` and `spring()` driven by brand tokens.
 */
export async function runRemotion(req: WorkerRequest): Promise<WorkerResponse> {
  const scene = req.payload.scene as StoryboardScene;
  const brand = req.payload.brand as BrandConfig;
  const fps = Number(req.payload.fps ?? 30);
  const frames = Math.ceil((scene.duration_ms / 1000) * fps);

  const sceneDir = path.join(req.project_dir, "scenes", scene.id);
  fs.mkdirSync(sceneDir, { recursive: true });
  const tsxPath = path.join(sceneDir, "Scene.tsx");

  const componentName =
    "Scene_" + scene.id.replace(/[^a-zA-Z0-9]/g, "_");

  const code = `import React from "react";
import { AbsoluteFill, interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";

export const DURATION_IN_FRAMES = ${frames};

export const ${componentName}: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = spring({ frame, fps, config: { damping: 16, stiffness: 120 } });
  const translateY = interpolate(enter, [0, 1], [40, 0]);

  return (
    <AbsoluteFill
      style={{
        backgroundColor: ${JSON.stringify(brand.palette.background)},
        color: ${JSON.stringify(brand.palette.text)},
        fontFamily: ${JSON.stringify(brand.typography.display_font)},
        padding: 120,
        justifyContent: "center",
      }}
    >
      <div
        style={{
          opacity: enter,
          transform: \`translateY(\${translateY}px)\`,
          backgroundColor: ${JSON.stringify(brand.palette.surface)},
          borderRadius: 28,
          padding: 72,
          border: "1px solid ${brand.palette.accent}44",
        }}
      >
        <div
          style={{
            color: ${JSON.stringify(brand.palette.primary)},
            fontFamily: ${JSON.stringify(brand.typography.mono_font)},
            fontSize: 22,
            letterSpacing: "0.08em",
            textTransform: "uppercase",
            marginBottom: 20,
          }}
        >
          ${scene.kind} · remotion
        </div>
        <h1 style={{ fontSize: 82, lineHeight: 1.08, margin: 0 }}>${scene.title}</h1>
        <p style={{ fontSize: 34, color: ${JSON.stringify(brand.palette.muted)}, marginTop: 24 }}>
          ${scene.prompt}
        </p>
      </div>
    </AbsoluteFill>
  );
};
`;
  fs.writeFileSync(tsxPath, code, "utf-8");

  return {
    ok: true,
    job_id: req.job_id,
    provider: "remotion",
    outputs: {
      artifact_path: path.relative(req.project_dir, tsxPath).replaceAll("\\", "/"),
      component_tsx: tsxPath,
      duration_frames: frames,
      fps,
    },
    warnings: ["Emitted Remotion TSX component; wire into Remotion root and run `npx remotion render` to encode."],
  };
}
