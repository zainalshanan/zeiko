// Renders assets/style-previews/_src/previews.html into one 1280x800 PNG per style card.
// Usage: node workers/ts/scripts/render-style-previews.mjs
import { chromium } from "playwright";
import { fileURLToPath, pathToFileURL } from "node:url";
import { dirname, resolve } from "node:path";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const outDir = resolve(root, "assets/style-previews");
const src = pathToFileURL(resolve(outDir, "_src/previews.html")).href;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
await page.goto(src, { waitUntil: "networkidle" });
await page.evaluate(() => document.fonts.ready);

const ids = await page.$$eval("section.card", (els) => els.map((e) => e.id));
for (const id of ids) {
  await page.locator(`#${id}`).screenshot({ path: resolve(outDir, `${id}.png`) });
  console.log(`rendered ${id}.png`);
}
await browser.close();
