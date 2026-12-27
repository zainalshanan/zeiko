/**
 * Zeiko Code Mode SDK (Cloudflare-style token-saving agent interface).
 * Instead of loading 20+ verbose MCP tool schemas on every turn, the agent sees
 * this compact typed API and runs multi-step edits in ONE `zeiko_execute` call.
 */
export type CaptionStyle =
  | "hormozi-pop"
  | "karaoke-read"
  | "box-pill"
  | "viral-bounce"
  | "minimal-clean"
  | "editorial-sub"
  | "editorial-thin";

export type VisualEffectKind =
  | "flash"
  | "bw-punch"
  | "shake"
  | "whip-zoom"
  | "vignette"
  | "film-grain"
  | "rgb-split"
  | "blur-focus"
  | "letterbox"
  | "punch-cut"
  | "glitch"
  | "vhs"
  | "glow"
  | "light-leak"; // lasts at least 700ms
export type ColorGrade = "none" | "cinematic" | "moody" | "vibrant" | "warm" | "teal-orange" | "film" | "faded" | "noir";
export type BrollLayout = "fullscreen" | "split-top" | "pip-corner" | "card-top";
export type BrollTransitionIn = "fade" | "slide-left" | "slide-right" | "slide-up";
export type BrollTransitionOut = "fade";

export interface ZoomKeyframe {
  start_ms: number;
  end_ms: number;
  /** Normalized focal point 0.0..1.0 (0.5 = center). Adjacent keyframes smoothly pan! */
  cx: number;
  cy: number;
  /** Target zoom multiplier (e.g. 1.6 = 160%) */
  scale: number;
  easing?: "ease-in-out" | "linear";
  /** Optional label for the camera move (e.g. "Follow booking button", "Punch in on face") */
  label?: string;
}

export interface BrollPlacement {
  file: string;
  start_ms: number;
  end_ms: number;
  layout?: BrollLayout;
  j_cut_ms?: number;
  l_cut_ms?: number;
  /** Optional smooth entrance transition ("fade" | "slide-left" | "slide-right" | "slide-up"). */
  transition_in?: BrollTransitionIn;
  /** Optional smooth exit transition ("fade"). */
  transition_out?: BrollTransitionOut;
  /** Transition duration in milliseconds (default 350ms). */
  transition_ms?: number;
  /** Optional per-clip color match adjustments (-0.5..0.5 brightness, 0.5..1.8 contrast, 0..2 saturation). */
  brightness?: number;
  contrast?: number;
  saturation?: number;
}

export interface MotionOverlayPlacement {
  clip_path: string;
  start_ms: number;
  end_ms: number;
}

export interface SfxPlacement {
  kind: string;
  at_ms: number;
  volume?: number;
}

export interface VisualEffectPlacement {
  kind: VisualEffectKind;
  at_ms: number;
  duration_ms?: number;
}

export interface EditPlan {
  source_file: string;
  aspect_ratio?: "9:16" | "16:9" | "1:1";
  trim_cuts?: boolean;
  /** Auto-cut pauses longer than this (default 1200 = only dead air). Ignored when `pacing` is set. */
  trim_silences_ms?: number;
  /** "natural" (default: keep breaths and beats, cut dead air > 1.2s) | "tight" (> 0.45s) | "off". */
  pacing?: "natural" | "tight" | "off";
  /** How busy the edit is meant to be: scales the edit budget and face-zoom limit. "max" = meme/chaos, no warnings. */
  energy?: "calm" | "standard" | "high" | "max";
  burn_subtitles?: boolean;
  apply_zooms?: boolean;
  flip_horizontal?: boolean;
  focus_x?: number;
  caption_style?: CaptionStyle;
  /** Source-time ranges of the A-roll left out (written by `ripple_cut`; times in the A-roll file, not the output). Cleared when the A-roll changes. */
  cuts?: Array<{ start_ms: number; end_ms: number }>;
  /** Optional `[start_ms, end_ms]` windows where burned captions are suppressed to prevent double-text over kinetic type or title cards. */
  caption_suppress_ranges?: Array<{ start_ms: number; end_ms: number }>;
  /** Caption height, 0 (top) to 1 (bottom). Default: the style's own. Keep captions off the mouth and chin (`check_eyeline` reports `chin_y`). */
  caption_y?: number;
  /** Default ungraded. Add a look only if asked, or if it beats the original in a `preview_frames` comparison. */
  color_grade?: ColorGrade;
  /** Optional custom `.cube` 3D LUT path (relative to project dir or `assets/luts/`). */
  lut_file?: string;
  music_file?: string;
  music_volume?: number;
  broll_clips?: BrollPlacement[];
  motion_overlays?: MotionOverlayPlacement[];
  sfx_cues?: SfxPlacement[];
  effects?: VisualEffectPlacement[];
}

/**
 * `preview_frames`: renders stills of the REAL composite (cuts, zooms, B-roll, overlays, captions,
 * FX, grade) at output-timeline times into one tiled PNG `qa/preview_<unix_ms>.png` (3 columns).
 * No audio, no MP4, never touches renders/. Far cheaper than a render: check before rendering.
 * Result: `{ sheet, times_ms, width, elapsed_ms, note, warnings? }`.
 */
export interface PreviewFramesArgs {
  /** 1..=9 output-timeline timestamps in ms. */
  times_ms: number[];
  /** Frame width in px (default 540). */
  width?: number;
  /** Optional inline plan fields merged over the saved edit_plan.json (same merge as render_composite). */
  edit_plan?: Partial<EditPlan>;
}

/**
 * `render_composite` args are an inline edit-plan override (merged over edit_plan.json) plus:
 * `draft: true` renders a fast 540-wide preview (veryfast x264, crf 28) to
 * `renders/final_<clip>_<aspect>_draft.mp4` (+ `qa/contact_*_draft.png`) without touching the final.
 * Result includes `draft` and, when overlays/B-roll are stale after cut changes, `warnings`.
 */
export interface RenderCompositeArgs extends Partial<EditPlan> {
  draft?: boolean;
  /** Finals are checked by default (`caption_check` in the result); drafts only when true. */
  check_captions?: boolean;
}

/**
 * One ready-made animated part for the `graphic` op. For things that are meant to look ordinary
 * (a chat, a name tag, a terminal). Its HTML is saved to scenes/gfx_<id>/index.html: edit it and
 * call `render_scene_video` to restyle it.
 */
export type Graphic = {
  /** Same id = replaces the earlier one. */
  id?: string;
  start_ms: number;
  end_ms: number;
  theme?: "clean" | "dark" | "glass" | "paper" | "neon" | "brutal" | "minimal" | "editorial" | "gradient";
  /** "#rrggbb" */
  accent?: string;
  accent2?: string;
  font?: "sans" | "poppins" | "serif" | "mono" | "editorial-mix";
  /** How it enters. */
  motion?: "rise" | "pop" | "slide-left" | "slide-right" | "drop" | "blur-in" | "flip" | "none";
  /** Override any part of the theme (CSS values; `shadow` also takes a name). */
  style?: { bg?: string; ink?: string; soft?: string; border?: string; radius?: number; padding?: number; blur?: number; shadow?: "none" | "soft" | "hard" | "glow" | string };
  /** Centre of the graphic, 0..1 of the frame. Always kept inside the frame. */
  x?: number;
  y?: number;
  /** 0.4..2 */
  scale?: number;
  /** Hide captions while it is up. */
  mute_captions?: boolean;
} & (
  | { kind: "counter"; to: number; from?: number; decimals?: number; prefix?: string; suffix?: string; label?: string }
  | { kind: "chat"; title?: string; messages: Array<{ from: "me" | "them"; text: string }> }
  | { kind: "notification"; app?: string; icon?: string; title: string; text?: string }
  | { kind: "checklist"; title?: string; items: Array<string | { text: string; ok?: boolean }> }
  | { kind: "steps"; title?: string; items: string[] }
  | { kind: "compare"; left: { title: string; items: string[] }; right: { title: string; items: string[] } }
  | { kind: "bars"; title?: string; prefix?: string; suffix?: string; items: Array<{ label: string; value: number; highlight?: boolean }> }
  | { kind: "quote"; text: string; by?: string }
  | { kind: "lower-third"; name: string; role?: string }
  | { kind: "terminal"; title?: string; lines: string[] }
  | { kind: "end-card"; title: string; text?: string; button?: string }
  | { kind: "comment-reply"; handle: string; text: string; label?: string; avatar?: string }
  | { kind: "tweet-card"; name: string; handle?: string; text: string; verified?: boolean; likes?: string; reposts?: string; time?: string }
  | { kind: "reddit-post"; subreddit: string; title: string; body?: string; author?: string; flair?: string; upvotes?: string; comments?: string }
  | { kind: "search-bar"; query: string; results?: string[] }
  | { kind: "stat-pill"; value: string; label?: string; delta?: string; trend?: "up" | "down" }
  | { kind: "poll-card"; question?: string; options: Array<{ label: string; pct: number; win?: boolean }> }
  | { kind: "chapter-tag"; title: string; part?: string }
  | { kind: "callout-badge"; text: string; kicker?: string; sub?: string }
);

export interface MakeClipsArgs {
  /** Times in the long recording. Each clip becomes the project `<this project>-<name>`. */
  clips: Array<{ name: string; start_ms: number; end_ms: number }>;
  file?: string;
  aspect_ratio?: "9:16" | "16:9" | "1:1";
}

/** Runs on this computer. Start with `{ task: "check" }`. The original file is never changed. */
export interface EnhanceVideoArgs {
  task: "check" | "upscale" | "smooth" | "stabilize" | "denoise" | "clean_audio";
  file?: string;
  /** upscale */
  to?: "1080p" | "1440p" | "4k";
  /** upscale: "natural" (default, keeps skin real) | "detail" (much slower) | "animation" (drawn or flat) */
  look?: "natural" | "detail" | "animation";
  /** smooth: slow motion instead of 60 fps (no sound) */
  slow?: 2 | 4;
  /** stabilize, denoise, clean_audio */
  strength?: "light" | "medium" | "strong";
  /** Stops with an estimate if the job would take longer (default 15). */
  max_minutes?: number;
  accept_slow?: boolean;
}

/** One line of a `stack_type` card (sizes are px at 1080 wide). */
export interface StackTypeLine {
  text: string;
  font?: "thin" | "light" | "light-italic" | "medium" | "semibold" | "black" | "black-italic" | "serif" | "serif-italic" | "geo" | "geo-semibold";
  size?: number;
  color?: string;
  gradient?: string[];
  gradient_angle?: number;
  tracking?: number;
  upper?: boolean;
  dx?: number;
  dy?: number;
  /** Overlap with the previous line as a fraction of this line's size (default -0.1). */
  gap?: number;
  enter?: "blur" | "rise" | "drop" | "scale" | "track" | "letters" | "slide-left" | "slide-right" | "none";
  delay_ms?: number;
  enter_ms?: number;
  opacity?: number;
  shadow?: boolean;
  /** Allow the word to run past the frame edges on purpose. */
  bleed?: boolean;
}

/** A stacked editorial type card for the `stack_type` op. */
export interface StackTypeCard {
  start_ms: number;
  end_ms: number;
  x?: number;
  y?: number;
  align?: "center" | "left" | "right";
  /** Cut a subject matte so the card sits behind the speaker. */
  behind_subject?: boolean;
  exit?: "blur" | "fade" | "none";
  exit_ms?: number;
  lines: StackTypeLine[];
}

export interface ZeikoAction {
  op:
    | "doctor"
    | "list_project_state"
    | "set_media_role" // { file: "raw/x.mp4", role: "auto" | "a-roll" | "b-roll" | "reference" }
    | "list_skills"
    | "read_skill"
    | "read_brand_memory"
    | "save_brand_memory"
    | "switch_provider"
    | "cut_fillers"
    | "fix_subtitles"
    | "add_scene"
    | "set_scene_animator"
    | "preview_scene"
    | "write_overlay_scene"
    | "render_scene_video"
    | "graphic" // { graphics: Graphic[], apply?, force? }: ready-made parts; design hero moments with write_overlay_scene
    | "stack_type"
    | "join_takes"
    | "render_slides"
    | "tts_kokoro"
    | "beat_detect"
    | "audio_envelope"
    | "shot_sheets"
    | "review_takes" // { files? }: every take's words with times, marked where the speaker looks away
    | "transcribe" // { input }: make this clip the project's words.json
    | "check_eyeline" // { input } or { files: [...] }: where a speaker looks away from camera (reports only)
    | "check_captions" // { file? }: captions on faces, buttons or graphics, hard to read, or out of time (runs by itself on finals)
    | "make_clips" // MakeClipsArgs: moments of a long recording become their own projects
    | "enhance_video" // EnhanceVideoArgs: upscale, smooth, stabilize, denoise, clean audio on this computer
    | "subject_matte"
    | "fetch_wikimedia"
    | "fetch_stock"
    | "fetch_icon"
    | "analyze_reference"
    | "fetch_reference" // { url, name?, max_sec? }: download a linked video to study its style
    | "check_timeline"
    | "qa_guardrails"
    | "capture_url"
    | "fetch_sfx"
    | "synth_sfx"
    | "add_zoom"
    | "set_zooms"
    | "apply_zooms"
    | "save_storyboard"
    | "save_edit_plan"
    | "list_edit_versions"
    | "restore_edit_version" // also restores the zooms a ripple_cut changed
    | "ripple_cut" // RippleCutArgs: remove output-time range(s), pull everything after them earlier
    | "preview_frames" // PreviewFramesArgs: cheap stills of the real composite, no audio/MP4
    | "render_composite" // RenderCompositeArgs: { draft: true } = fast 540p preview render
    | "qa"
    | "export_otio";
  args?: Record<string, unknown>;
}

/**
 * Ripple delete, as in an NLE. Times are OUTPUT time (the edit as it plays now). The picture there
 * is left out via `edit_plan.cuts` (source time, so later filler/pacing changes keep it right) and
 * every later B-roll, overlay/type card, caption mute, SFX, FX and zoom moves earlier by the same
 * amount; items across the range are trimmed, items inside it dropped. Works on any A-roll
 * (talking head, screen recording, a generated motion-graphics video), with or without words.
 * No re-render of overlays is needed. Returns what moved/trimmed/dropped, `joins_ms`, `check`
 * (items worth a look), `next` (a preview_frames call around each join) and `undo`.
 */
export interface RippleCutArgs {
  start_ms?: number;
  end_ms?: number;
  /** Several ranges at once, all in the current output time (merged if they overlap). */
  ranges?: Array<{ start_ms: number; end_ms: number }>;
  /** Report only; save nothing. */
  dry_run?: boolean;
}

/**
 * Call `zeiko_execute` with `{ project_dir, actions: ZeikoAction[] }`
 * to execute an entire multi-step editing plan in a single round-trip with
 * minimal token usage and one compact JSON summary returned.
 */
export interface ZeikoExecuteRequest {
  project_dir: string;
  actions: ZeikoAction[];
}
