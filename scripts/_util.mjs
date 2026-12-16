// Shared helpers for the repo scripts (plain Node, no dependencies).
import { spawn, spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
export const IS_WIN = process.platform === "win32";
export const EXE = IS_WIN ? ".exe" : "";

export function say(msg) {
  console.log(`\n\x1b[1;35m==>\x1b[0m ${msg}`);
}

/** Run a command, streaming output; exit the script if it fails. */
export function run(cmd, args, opts = {}) {
  const res = spawnSync(cmd, args, { stdio: "inherit", cwd: ROOT, shell: IS_WIN, ...opts });
  if (res.status !== 0) {
    console.error(`\n✗ ${cmd} ${args.join(" ")} failed`);
    process.exit(res.status ?? 1);
  }
}

/** Start a long-running child; returns it. */
export function start(cmd, args, opts = {}) {
  return spawn(cmd, args, { stdio: "inherit", cwd: ROOT, shell: IS_WIN, ...opts });
}

export function killTree(child) {
  if (!child || child.exitCode !== null) return;
  if (IS_WIN) spawnSync("taskkill", ["/pid", String(child.pid), "/T", "/F"], { stdio: "ignore" });
  else child.kill("SIGTERM");
}

export function hostTriple() {
  const out = spawnSync("rustc", ["-vV"], { encoding: "utf8", shell: IS_WIN }).stdout ?? "";
  const m = out.match(/^host:\s*(\S+)/m);
  if (!m) throw new Error("Couldn't read the Rust host target (is Rust installed?)");
  return m[1];
}
