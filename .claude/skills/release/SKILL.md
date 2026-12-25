---
name: release
description: Use after committing changes to Zeiko, before pushing, or when asked to release, tag, bump the version or "ship" it. Checks whether the README needs updating and whether a new version, tag and GitHub release are due, and walks through cutting the release.
---

# Commit and release check

## After every commit (about 1 minute)

1. **Does the README need updating?** Read the diff. It does if the change touches anything the README states: install steps, screens or buttons, export formats, caption or style counts, commands, requirements, supported platforms. Verify counts and labels against the code. Fix it in the same push.
2. **Is a release due?** Run `git log --oneline $(git describe --tags --abbrev=0)..HEAD`.
   - User-facing fixes or new features: patch (`0.3.0` -> `0.3.1`). Keep version steps small; this is the default even for big feature batches.
   - Minor (`0.3.x` -> `0.4.0`) only when the developer asks for it.
   - Docs, CI, tests or refactors only: no release.
3. **Report in one or two lines:** what you updated, and whether you recommend a release and which version. **Do not tag or publish unless the developer asked for a release.** A published release is what every user's installer downloads.

## Cutting a release (only when asked)

1. Start from a clean `master` that is up to date with `origin/master`.
2. Set the version in all six files:
   - `Cargo.toml` (workspace version)
   - `package.json` (the bundler reads this one)
   - `apps/studio/package.json`
   - `workers/ts/package.json`
   - `apps/desktop/src-tauri/Cargo.toml`
   - `apps/desktop/src-tauri/tauri.conf.json` (names the installer files)
3. Refresh both lockfiles: `cargo update --workspace` and `cargo update --workspace --manifest-path apps/desktop/src-tauri/Cargo.toml`.
4. Run `cargo test --workspace` and `pnpm --filter @video-harness/studio build`.
5. Commit as `Release vX.Y.Z`, push, and wait for **CI** to pass on that commit.
6. `git tag -a vX.Y.Z -m "Zeiko Studio X.Y.Z" && git push origin vX.Y.Z`
7. Wait for the **Release** workflow. It creates a **draft** with three assets: `aarch64.dmg`, `x64.dmg`, `x64-setup.exe`. If any is missing, fix that first; never publish a partial release.
8. Write notes for users (what they'll notice, not commit subjects), then publish:
   `gh release edit vX.Y.Z --draft=false --latest --title "Zeiko Studio X.Y.Z" --notes-file <file>`
9. Confirm with `gh release view vX.Y.Z` that it is published, marked latest and has all three assets.

## Notes

- Never move or reuse a published tag. Ship a new patch version instead.
- `scripts/bundle.mjs` copies `.claude/CLAUDE.md` and `GEMINI.md` into the installer for the end user's AI director. Keep developer-only instructions (like this skill) out of both files.
