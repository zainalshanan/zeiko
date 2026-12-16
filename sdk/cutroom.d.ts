/**
 * Cutroom Code Mode SDK (Cloudflare-style token-saving agent interface).
 * Instead of loading 20+ verbose MCP tool schemas on every turn, the agent sees
 * this compact typed API and runs multi-step edits in ONE `cutroom_execute` call.
 */
export type CaptionStyle =
  | "hormozi-pop"
  | "karaoke-read"
  | "box-pill"
  | "viral-bounce"
  | "minimal-clean";

export type VisualEffectKind = "flash" | "bw-punch" | "shake" | "whip-zoom" | "vignette";
export type ColorGrade = "cinematic" | "moody" | "vibrant" | "warm";
export type BrollLayout = "fullscreen" | "split-top" | "pip-corner" | "card-top";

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
  trim_silences_ms?: number;
  burn_subtitles?: boolean;
  apply_zooms?: boolean;
  flip_horizontal?: boolean;
  focus_x?: number;
  caption_style?: CaptionStyle;
  color_grade?: ColorGrade;
  music_file?: string;
  music_volume?: number;
  broll_clips?: BrollPlacement[];
  motion_overlays?: MotionOverlayPlacement[];
  sfx_cues?: SfxPlacement[];
  effects?: VisualEffectPlacement[];
}

export interface CutroomAction {
  op:
    | "doctor"
    | "list_project_state"
    | "switch_provider"
    | "cut_fillers"
    | "add_scene"
    | "set_scene_animator"
    | "write_overlay_scene"
    | "render_scene_video"
    | "capture_url"
    | "fetch_sfx"
    | "add_zoom"
    | "set_zooms"
    | "apply_zooms"
    | "save_edit_plan"
    | "render_composite"
    | "qa"
    | "export_otio";
  args?: Record<string, unknown>;
}

/**
 * Call `cutroom_execute` with `{ project_dir, actions: CutroomAction[] }`
 * to execute an entire multi-step editing plan in a single round-trip with
 * minimal token usage and one compact JSON summary returned.
 */
export interface CutroomExecuteRequest {
  project_dir: string;
  actions: CutroomAction[];
}
