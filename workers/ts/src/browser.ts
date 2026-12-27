import { chromium, type Browser, type CDPSession, type Page } from "playwright";

/**
 * Headless Chromium draws on the processor unless told otherwise, which makes a 3D or blurred scene
 * 5x slower. Ask for the graphics card through the system's own API; `ZEIKO_NO_GPU=1` turns it off.
 */
const ANGLE = process.env.ZEIKO_NO_GPU ? undefined : { win32: "d3d11", darwin: "metal" }[process.platform as string];
const GPU_ARGS = ANGLE ? [`--use-angle=${ANGLE}`, "--ignore-gpu-blocklist", "--enable-gpu-rasterization"] : [];

export async function launchBrowser(): Promise<Browser> {
  if (GPU_ARGS.length > 0) {
    try {
      return await chromium.launch({ headless: true, args: GPU_ARGS });
    } catch {
      // Fall through to the plain browser.
    }
  }
  return chromium.launch({ headless: true });
}

/** Captures many frames of one page: `page.screenshot` without its per-call setup and slow PNG packing. */
export class FrameGrabber {
  private constructor(private readonly cdp: CDPSession) {}

  static async open(page: Page, transparent: boolean): Promise<FrameGrabber> {
    const cdp = await page.context().newCDPSession(page);
    if (transparent) {
      await cdp.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
    }
    return new FrameGrabber(cdp);
  }

  async grab(format: "png" | "jpeg"): Promise<Buffer> {
    const shot = await this.cdp.send("Page.captureScreenshot", {
      format,
      ...(format === "jpeg" ? { quality: 96 } : {}),
      optimizeForSpeed: format === "png",
    });
    return Buffer.from(shot.data, "base64");
  }
}
