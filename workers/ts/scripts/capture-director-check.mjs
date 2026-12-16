// Visual check for the director panel: replays a recorded agent event stream into the UI and screenshots
// the activity feed, the style picker and the related Settings pages.
// Usage: node workers/ts/scripts/capture-director-check.mjs <outDir> <recordedStream.ndjson> [apiPort] [project]
import { chromium } from "playwright";
import { mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

const outDir = resolve(process.argv[2] ?? "director-check");
const recorded = readFileSync(resolve(process.argv[3]), "utf8");
const apiPort = process.argv[4] ?? "4747";
const projectName = process.argv[5] ?? "test";
mkdirSync(outDir, { recursive: true });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.addInitScript(([proj]) => {
  localStorage.setItem("cutroom.onboarded", "1");
  localStorage.setItem("cutroom.lastProject", proj);
}, [projectName]);
// Point the UI at the engine under test and replay the recorded director turn.
await page.route("http://127.0.0.1:4747/**", (route) => {
  const url = route.request().url().replace(":4747", `:${apiPort}`);
  if (url.endsWith("/agent/stream")) {
    return route.fulfill({ status: 200, contentType: "application/x-ndjson", body: recorded });
  }
  return route.continue({ url });
});

const settle = (ms = 800) => page.waitForTimeout(ms);
let n = 0;
const shot = async (name) => {
  n += 1;
  await page.screenshot({ path: resolve(outDir, `${String(n).padStart(2, "0")}-${name}.png`) });
  console.log("shot", name);
};

await page.goto("http://localhost:5173/", { waitUntil: "networkidle" });
await settle(1500);
await page.locator("nav.steps button").filter({ hasText: "Edit" }).click();
await settle(1000);

// Style picker: choose two styles
await page.locator(".composer-bar .composer-pill").filter({ hasText: /style/i }).click();
await settle(400);
await page.locator(".menu .menu-item").filter({ hasText: "Canvas Minimal" }).first().click();
await page.locator(".menu .menu-item").filter({ hasText: "Hormozi" }).first().click();
await settle(300);
await shot("style-picker-two-selected");
await page.keyboard.press("Escape");

await page.locator(".composer-box textarea").fill("Make this in both styles.");
await page.locator(".composer-bar button[aria-label=Send]").click();
await settle(2500);
await shot("director-finished-turn");
await page.locator(".msg-steps-toggle").last().click();
await settle(400);
await shot("director-actions-expanded");
await page.locator(".step-head:not([disabled])").first().click();
await settle(400);
await shot("director-step-command-and-result");

await page.locator(".sidebar-foot .nav-item").filter({ hasText: "Settings" }).click();
await settle(800);
await page.locator(".settings-page").evaluate((el) => el.scrollIntoView());
await shot("settings-ai-folders");
await page.locator(".settings-nav .nav-item").filter({ hasText: "Brand kit" }).click();
await settle(800);
await shot("settings-brand-kit");

await browser.close();
