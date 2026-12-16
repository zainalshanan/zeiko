// End-to-end check of background director runs: while a run is working on <runProject>, open another project,
// confirm the sidebar shows it working, switch over mid-run to reconnect, wait for it to finish, then capture
// the file verdicts (Properties → Media) and the ad copy (Export).
// Usage: node workers/ts/scripts/capture-background-run-check.mjs <outDir> <apiPort> <runProject> <otherProject>
import { chromium } from "playwright";
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";

const outDir = resolve(process.argv[2] ?? "bg-run-check");
const apiPort = process.argv[3] ?? "4747";
const runProject = process.argv[4];
const otherProject = process.argv[5];
mkdirSync(outDir, { recursive: true });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.addInitScript(([other]) => {
  localStorage.setItem("cutroom.onboarded", "1");
  localStorage.setItem("cutroom.lastProject", other);
}, [otherProject]);
await page.route("http://127.0.0.1:4747/**", (route) => route.continue({ url: route.request().url().replace(":4747", `:${apiPort}`) }));

let n = 0;
const shot = async (name) => {
  n += 1;
  await page.screenshot({ path: resolve(outDir, `${String(n).padStart(2, "0")}-${name}.png`) });
  console.log("shot", name, new Date().toISOString());
};

await page.goto("http://localhost:5173/", { waitUntil: "networkidle" });
await page.locator("nav.steps button").filter({ hasText: "Edit" }).click();
await page.waitForTimeout(4000);
await shot("other-project-sidebar-shows-working");

await page.locator(".sidebar .nav-item").filter({ hasText: runProject }).first().click();
await page.waitForTimeout(6000);
await shot("reconnected-mid-run");

// Wait for the run to finish (run card disappears), up to 8 minutes.
await page.locator(".run-card").waitFor({ state: "detached", timeout: 480000 }).catch(() => console.log("run still going"));
await page.waitForTimeout(2500);
await shot("run-finished");
const toggle = page.locator(".msg-steps-toggle").last();
if (await toggle.count()) {
  await toggle.click();
  await page.waitForTimeout(400);
  await shot("run-steps-expanded");
}

await page.locator(".right-panel-tabs button").filter({ hasText: "Properties" }).click();
await page.locator(".inspector-sections button").filter({ hasText: "Media" }).click();
await page.waitForTimeout(800);
await shot("media-verdicts");

await page.locator("nav.steps button").filter({ hasText: "Export" }).click();
await page.waitForTimeout(1500);
const chip = page.locator(".version-chip").filter({ hasText: "before-after" }).first();
if (await chip.count()) await chip.click();
await page.waitForTimeout(1200);
await shot("export-ad-copy");

await browser.close();
