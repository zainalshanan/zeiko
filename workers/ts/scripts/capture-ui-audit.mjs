// Screenshots every Studio surface (first-run → home → project steps → panels → settings → overlays)
// and writes a per-state inventory of visible controls to inventory.json.
// Usage: node workers/ts/scripts/capture-ui-audit.mjs <outDir> [baseUrl] [project]
import { chromium } from "playwright";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const outDir = resolve(process.argv[2] ?? "ui-audit");
const baseUrl = process.argv[3] ?? "http://localhost:5173/";
const projectName = process.argv[4] ?? "demo";
mkdirSync(outDir, { recursive: true });

const browser = await chromium.launch({
  args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", "--autoplay-policy=no-user-gesture-required"],
});
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
await ctx.grantPermissions(["camera", "microphone"]);
const page = await ctx.newPage();
const pageErrors = [];
page.on("pageerror", (e) => pageErrors.push(String(e)));

const inventory = {};
let n = 0;
const settle = (ms = 700) => page.waitForTimeout(ms);

async function shot(name) {
  n += 1;
  const file = `${String(n).padStart(2, "0")}-${name}.png`;
  await page.screenshot({ path: resolve(outDir, file) });
  inventory[file] = await page.evaluate(() => {
    const visible = (el) => {
      const r = el.getBoundingClientRect();
      const s = getComputedStyle(el);
      return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && r.bottom > 0 && r.top < innerHeight;
    };
    const label = (el) =>
      (el.innerText || el.value || el.getAttribute("aria-label") || el.getAttribute("placeholder") || "").replace(/\s+/g, " ").trim().slice(0, 80);
    return [...document.querySelectorAll("button, select, input, textarea, [role=button], a[href]")]
      .filter(visible)
      .map((el) => ({ tag: el.tagName.toLowerCase(), text: label(el), title: el.getAttribute("title") || undefined }));
  });
  console.log(`shot ${file}`);
}

const btn = (re, scope = "body") => page.locator(`${scope} button, ${scope} [role=button]`).filter({ hasText: re }).first();
async function click(re, scope) {
  const el = btn(re, scope);
  if ((await el.count()) === 0) return false;
  await el.click({ timeout: 3000 }).catch(() => {});
  await settle();
  return true;
}

await page.goto(baseUrl, { waitUntil: "networkidle" });
await settle(1500);

// ---------- FIRST RUN ----------
if (await page.locator(".onboarding").count()) {
  await shot("onboarding-1-welcome");
  await click(/Get started/);
  await shot("onboarding-2-ai");
  await click(/Continue/);
  await shot("onboarding-3-system");
  await click(/Create your first project/);
}
await shot("home");
await click(/Voiceover video/, ".kind-grid");
await shot("home-create-voiceover");

// ---------- PROJECT ----------
await page.locator(".sidebar .nav-item").filter({ hasText: projectName }).first().click();
await settle(2500);
await click(/^\s*2\s*Edit/, "nav.steps");
await settle(1200);
await shot("edit-director");

const composerMenus = page.locator(".composer-bar .composer-pill");
if (await composerMenus.count()) {
  await composerMenus.first().click();
  await settle(400);
  await shot("edit-director-agent-menu");
  await page.keyboard.press("Escape");
}
await page.locator(".composer-bar button[aria-label=Presets]").click().catch(() => {});
await settle(400);
await shot("edit-director-presets");
await page.keyboard.press("Escape");

await click(/Properties/, ".right-panel-tabs");
for (const section of ["Media", "Frame", "Zooms", "Captions", "Audio"]) {
  await page.locator(".inspector-sections button").filter({ hasText: section }).first().click();
  await settle(600);
  await shot(`edit-properties-${section.toLowerCase()}`);
}
await click(/Director/, ".right-panel-tabs");

for (const [re, name] of [
  [/Transcript/, "edit-stage-transcript"],
  [/Slides/, "edit-stage-slides"],
  [/Preview/, "edit-stage-preview"],
]) {
  await click(re, ".stage-mode-switcher");
  await settle(800);
  await shot(name);
}
if (await click(/Show render/, ".stage-topbar")) {
  await settle(1000);
  await shot("edit-stage-show-render");
  await click(/Back to preview/, ".stage-topbar");
}

// ---------- CAPTURE ----------
await click(/Capture/, "nav.steps");
await settle(1800);
await shot("capture");
for (const label of ["Screen + camera", "Voice only"]) {
  const b = page.locator(".record-workspace .obs-mode-tab").filter({ hasText: label }).first();
  if (await b.count()) {
    await b.click().catch(() => {});
    await settle(1200);
    await shot(`capture-${label.toLowerCase().replace(/[^a-z]+/g, "-")}`);
  }
}
const camTab = page.locator(".record-workspace .obs-mode-tab").filter({ hasText: /^Camera$/ }).first();
if (await camTab.count()) await camTab.click().catch(() => {});

// ---------- EXPORT ----------
await click(/Export/, "nav.steps");
await settle(1500);
await shot("export");

// ---------- OVERLAYS ----------
await page.locator(".sidebar-foot .nav-item").filter({ hasText: "Styles" }).click();
await settle(1200);
await shot("overlay-styles");
await page.locator(".sg-body").evaluate((el) => (el.scrollTop = el.scrollHeight)).catch(() => {});
await settle(500);
await shot("overlay-styles-customize");
await page.keyboard.press("Escape");
await settle(400);

await page.locator(".sidebar-foot .nav-item").filter({ hasText: "Brand kit" }).click();
await settle(900);
await shot("overlay-brand");
await page.keyboard.press("Escape");
await settle(400);

await page.locator(".topbar button[aria-label='Keyboard shortcuts']").click().catch(() => {});
await settle(500);
await shot("overlay-shortcuts");
await page.keyboard.press("Escape");
await settle(300);

// ---------- SETTINGS ----------
await page.locator(".sidebar-foot .nav-item").filter({ hasText: "Settings" }).click();
await settle(800);
for (const section of ["AI director", "Integrations", "Engines", "System check", "Keyboard shortcuts", "About"]) {
  await page.locator(".settings-nav .nav-item").filter({ hasText: section }).first().click();
  await settle(900);
  await shot(`settings-${section.toLowerCase().replace(/[^a-z]+/g, "-")}`);
}
await page.locator(".settings-nav .nav-item").filter({ hasText: "Integrations" }).first().click();
await settle(600);
const connect = page.locator(".settings-page .list-row").filter({ hasText: "Higgsfield" }).locator("button").first();
if (await connect.count()) {
  await connect.click();
  await settle(500);
  await shot("settings-integrations-higgsfield");
  await page.keyboard.press("Escape");
}
await page.locator(".settings-page button").filter({ hasText: /^Add$/ }).first().click().catch(() => {});
await settle(500);
await shot("settings-integrations-custom");
await page.keyboard.press("Escape");

// ---------- COLLAPSED SIDEBAR ----------
await page.locator(".sidebar-head button").click();
await settle(500);
await page.locator(".sidebar .nav-item").nth(1).click().catch(() => {});
await settle(1500);
await shot("collapsed-sidebar");

writeFileSync(resolve(outDir, "inventory.json"), JSON.stringify({ pageErrors, inventory }, null, 2));
await browser.close();
console.log(`done: ${n} screenshots -> ${outDir}`);
