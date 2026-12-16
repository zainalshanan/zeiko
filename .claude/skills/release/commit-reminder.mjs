// PostToolUse hook: after the agent runs `git commit`, remind it to run the release skill's checks.
let raw = "";
process.stdin.on("data", (c) => (raw += c)).on("end", () => {
  let cmd = "";
  try { cmd = JSON.parse(raw)?.tool_input?.command ?? ""; } catch { return; }
  if (!/\bgit\b[^\n;&|]*\bcommit\b/.test(cmd)) return;
  console.log(JSON.stringify({
    hookSpecificOutput: {
      hookEventName: "PostToolUse",
      additionalContext:
        "A commit was just made in the Cutroom repo. If you have not already for these changes, follow the 'After every commit' checklist in .claude/skills/release/SKILL.md: check whether the README needs updating and whether a new version/tag/release is due. Do not tag or publish unless the developer asked.",
    },
  }));
});
