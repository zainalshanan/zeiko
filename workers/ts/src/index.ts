import { runBrowserCapture } from "./adapters/capture.js";
import { runDeepgramAsr } from "./adapters/deepgram.js";
import { runHtmlGsap } from "./adapters/htmlGsap.js";
import { runHyperframes } from "./adapters/hyperframes.js";
import { runRemotion } from "./adapters/remotion.js";
import { runRenderSceneVideo } from "./adapters/renderSceneVideo.js";
import { runRenderSlides } from "./adapters/renderSlides.js";
import { runVisuals } from "./adapters/visuals.js";
import type { WorkerRequest, WorkerResponse } from "./types.js";

async function readStdin(): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of process.stdin) {
    chunks.push(Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk));
  }
  return Buffer.concat(chunks).toString("utf-8").trim();
}

async function main(): Promise<void> {
  const raw = await readStdin();
  const req = JSON.parse(raw) as WorkerRequest;
  let resp: WorkerResponse;

  try {
    if (req.stage === "animator") {
      switch (req.provider) {
        case "html-gsap":
          resp = await runHtmlGsap(req);
          break;
        case "hyperframes":
          resp = await runHyperframes(req);
          break;
        case "remotion":
          resp = await runRemotion(req);
          break;
        default:
          resp = {
            ok: false,
            job_id: req.job_id,
            provider: req.provider,
            outputs: {},
            warnings: [],
            error: `Unknown TS animator provider '${req.provider}'`,
          };
      }
    } else if (req.stage === "visuals") {
      resp = await runVisuals(req);
    } else if (req.stage === "capture") {
      resp = await runBrowserCapture(req);
    } else if (req.stage === "render_scene_video") {
      resp = await runRenderSceneVideo(req);
    } else if (req.stage === "render_slides") {
      resp = await runRenderSlides(req);
    } else if (req.stage === "asr" && req.provider === "deepgram") {
      resp = await runDeepgramAsr(req);
    } else {
      resp = {
        ok: false,
        job_id: req.job_id,
        provider: req.provider,
        outputs: {},
        warnings: [],
        error: `Unsupported TS worker route: stage='${req.stage}', provider='${req.provider}'`,
      };
    }
  } catch (err) {
    resp = {
      ok: false,
      job_id: req.job_id,
      provider: req.provider,
      outputs: {},
      warnings: [],
      error: err instanceof Error ? err.message : String(err),
    };
  }

  process.stdout.write(JSON.stringify(resp) + "\n");
}

main();
