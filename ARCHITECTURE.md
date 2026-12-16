# VideoHarness — Provider-Swappable AI Video Architecture

VideoHarness is an agent-native, local-first video production harness powered by a **Rust core** (`vh-core`), a **stdio MCP server** (`vh-mcp`), and **swappable TypeScript & Python workers** (`workers/ts`, `workers/py`).

## Design Principles

1. **Model-Router Pattern for Every Video Stage**
   Just like switching AI models in an IDE, every stage (ASR/subtitles, visuals, motion graphics, sound, rendering, publishing) is a swappable adapter configured in `harness.config.yaml` — and motion adapters can be chosen **per scene** by the AI agent!
2. **Contract-Driven Pipeline (Zero Spaghetti)**
   Adapters never call each other directly. Every stage reads and writes deterministic file contracts inside a project directory:
   - `harness.config.yaml` — active providers, fallback order, render presets
   - `brand.json` — typography, color tokens, safe zones, motion easing
   - `words.json` + `subtitles.srt` + `subtitles.ass` — word-level transcript & subtitle tracks for existing recordings
   - `storyboard.json` — visual beats anchored to `word_id`s, with per-scene `animator` selection
   - `timeline.json` — canonical non-destructive multi-track IR (exports to FFmpeg filtergraphs or OTIO/FCPXML)
   - `.vh-cache/` — SHA-256 content-addressed cache so re-runs never re-transcribe or re-burn API credits
3. **Subtitles First, TTS Later**
   v1 focuses on **extracting word-level subtitles & editing existing recordings** (`parakeet-onnx`, `whisperx`, `deepgram`, `srt-import`). The `tts` provider slot is defined in config and worker contracts so voice generation (`kokoro-local`, `qwen3-tts`, `elevenlabs`) drops in cleanly in v2.
4. **Screen Capture Deferred, Interface Reserved**
   `capture` (`playwright-telemetry`, `screenforge`, `cap`) is reserved as an optional ingest adapter for Phase 2 without changing any downstream contracts.
5. **Native App Path (Windows & macOS — T3 Code Style)**
   Because all state, caching, timeline logic, and worker orchestration live in `vh-core` (Rust), the React Studio UI (`apps/studio`) runs today via `vh serve` and wraps cleanly into a **~10MB Tauri v2 native desktop app** on Windows & macOS with zero backend rewrite.

## Directory Layout

```text
VideoHarness/
├── Cargo.toml                  # Rust workspace
├── crates/
│   ├── vh-core/                # Timeline IR, subtitles, cache, config router, worker supervisor, FFmpeg planner, QA
│   ├── vh-cli/                 # `vh` CLI + `vh serve` local API for Studio UI
│   └── vh-mcp/                 # Stdio MCP server (`vh-mcp`) for Claude Code, Antigravity CLI, Codex, Cursor
├── workers/
│   ├── ts/                     # TypeScript workers (html-gsap, hyperframes, remotion, visuals, motion-advisor, publisher)
│   └── py/                     # Python workers (parakeet-onnx / whisperx ASR subtitles, manim, future tts stub)
├── apps/
│   └── studio/                 # T3-Code-inspired React/Vite Studio UI (Tauri v2 ready)
└── skills/
    └── video-harness/SKILL.md  # Agent playbook for Claude Code / Antigravity / Codex
```

## Worker Protocol (Rust Core <-> TS/Python Workers)

Every worker speaks a single JSON request/response protocol over stdio (`stdin` -> 1 JSON object, `stdout` -> 1 JSON object, `stderr` -> structured logs):

```json
{
  "job_id": "uuid",
  "stage": "animator | asr | visuals | sfx | tts | publisher",
  "provider": "html-gsap | hyperframes | remotion | manim | parakeet-onnx | ...",
  "project_dir": "/abs/path/to/project",
  "cache_key": "sha256...",
  "payload": { }
}
```
