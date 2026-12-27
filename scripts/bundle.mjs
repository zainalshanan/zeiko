// `pnpm bundle`: build a double-click installer for this machine (.dmg on macOS, setup .exe on Windows).
// CI runs the same script per platform.
//   --target <rust triple>   cross-build (e.g. x86_64-apple-darwin on an Apple Silicon Mac)
//   --bundles <list>         tauri bundle formats (default: app,dmg on macOS, nsis on Windows)
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { ROOT, hostTriple, run, say } from "./_util.mjs";

const arg = (name) => {
  const i = process.argv.indexOf(name);
  return i > -1 ? process.argv[i + 1] : undefined;
};
const target = arg("--target") ?? hostTriple();
const isWinTarget = target.includes("windows");
const exe = isWinTarget ? ".exe" : "";
const bundles = arg("--bundles") ?? (target.includes("apple") ? "app,dmg" : isWinTarget ? "nsis" : "appimage,deb");
const tauriDir = join(ROOT, "apps", "desktop", "src-tauri");

say(`Building the engine for ${target}`);
run("cargo", ["build", "--release", "-p", "vh-cli", "-p", "vh-mcp", "--target", target]);

say("Building the studio UI and workers");
run("pnpm", ["--filter", "@video-harness/studio", "build"]);
run("pnpm", ["--filter", "@video-harness/ts-workers", "build"]);

say("Staging the engine binaries as Tauri sidecars");
const binDir = join(tauriDir, "binaries");
rmSync(binDir, { recursive: true, force: true });
mkdirSync(binDir, { recursive: true });
for (const name of ["zeiko", "zeiko-mcp"]) {
  cpSync(join(ROOT, "target", target, "release", name + exe), join(binDir, `${name}-${target}${exe}`));
}

say("Staging skills, assets and workers (copied to ~/Zeiko on first launch)");
const payload = join(tauriDir, "payload");
rmSync(payload, { recursive: true, force: true });
mkdirSync(payload, { recursive: true });
const copy = (from, to = from, filter) =>
  cpSync(join(ROOT, from), join(payload, to), { recursive: true, filter });
copy("skills");
copy("assets", "assets", (src) => !src.includes(`${join("style-previews", "_src")}`));
copy("sdk");
copy(join("workers", "ts", "dist"));
copy(join("workers", "ts", "package.json"));
mkdirSync(join(payload, "workers", "py"), { recursive: true });
for (const f of readdirSync(join(ROOT, "workers", "py"))) {
  if (f.endsWith(".py") || f === "requirements.txt" || f === "overrides.txt") copy(join("workers", "py", f));
}
copy(join("workers", "py", "models")); // face landmarks for check_eyeline / review_takes
if (existsSync(join(ROOT, ".claude", "CLAUDE.md"))) copy(join(".claude", "CLAUDE.md"), "CLAUDE.md");
if (existsSync(join(ROOT, "GEMINI.md"))) copy("GEMINI.md");
const version = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8")).version;
const sha = spawnSync("git", ["rev-parse", "--short", "HEAD"], { cwd: ROOT, encoding: "utf8" }).stdout?.trim() || "local";
writeFileSync(join(payload, "BUNDLE_ID"), `${version}+${sha}.${Date.now()}`);

say(`Packaging (${bundles})`);
run("pnpm", ["tauri", "build", "--config", join(tauriDir, "tauri.bundle.json"), "--target", target, "--bundles", bundles]);

const out = join(tauriDir, "target", target, "release", "bundle");
say(`Done. Installers are in ${out}`);
