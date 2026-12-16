// `pnpm start`: build what changed (incremental, fast after the first time) and open the desktop app.
//   --no-build   just launch
import { existsSync } from "node:fs";
import { join } from "node:path";
import { ROOT, EXE, run, say, start } from "./_util.mjs";

const app = join(ROOT, "apps", "desktop", "src-tauri", "target", "release", `cutroom-studio${EXE}`);

if (!process.argv.includes("--no-build")) {
  say("Building the studio UI");
  run("pnpm", ["--filter", "@video-harness/studio", "build"]);
  say("Building the motion-graphics worker");
  run("pnpm", ["--filter", "@video-harness/ts-workers", "build"]);
  say("Building the engine (first build takes a few minutes)");
  run("cargo", ["build", "--release", "--workspace"]);
  say("Building the desktop app");
  run("cargo", ["build", "--release", "--manifest-path", join("apps", "desktop", "src-tauri", "Cargo.toml")]);
}

if (!existsSync(app)) {
  console.error(`Desktop app not found at ${app}. Run \`pnpm start\` without --no-build.`);
  process.exit(1);
}
say("Opening Cutroom Studio");
const child = start(app, [], { detached: true, stdio: "ignore", shell: false });
child.unref();
