export interface ZoomKeyframe {
  start_ms: number;
  end_ms: number;
  cx: number;
  cy: number;
  scale: number;
  easing?: string;
}

export type WorkspaceMode = "record" | "edit";
export type StageMode = "rendered" | "reframe" | "transcript" | "slides";

export type CaptionPreset =
  | "hormozi-pop"
  | "karaoke-read"
  | "box-pill"
  | "viral-bounce"
  | "minimal-clean"
  | "editorial-sub"
  | "editorial-thin";

export type ColorGrade = "none" | "cinematic" | "moody" | "vibrant" | "warm" | "teal-orange" | "film" | "faded" | "noir";

export type FrameFitMode = "fill" | "fit-blur" | "fit-dark";

export type SelectedTimelineItem = {
  kind: "zoom" | "broll" | "overlay" | "sfx" | "fx";
  index: number;
} | null;

export type BrollLayout = "fullscreen" | "split-top" | "pip-corner" | "card-top" | "before-after" | "wipe-reveal";

export type AssetVerdict = "use" | "trim" | "remake" | "skip";

/** One entry of `ads/asset_review.json`: the director's call on an uploaded file, plus the user's override. */
export interface AssetReviewItem {
  file: string;
  verdict: AssetVerdict;
  user_verdict?: AssetVerdict;
  reason?: string;
  remake_plan?: string;
  in_ms?: number;
  out_ms?: number;
}

export interface BrollPlacement {
  file: string;
  start_ms: number;
  end_ms: number;
  layout?: BrollLayout;
  j_cut_ms?: number;
  l_cut_ms?: number;
  transition_in?: "cut" | "fade" | "slide-left" | "slide-right" | "slide-up";
  transition_out?: "cut" | "fade";
  transition_ms?: number;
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
  kind: string;
  at_ms: number;
  duration_ms?: number;
}

export interface EditPlan {
  source_file: string;
  aspect_ratio: "9:16" | "16:9";
  trim_cuts: boolean;
  trim_silences_ms: number;
  /** "natural" (default: only dead air > 1.2s) | "tight" (> 0.45s) | "off". Overrides trim_silences_ms. */
  pacing?: "natural" | "tight" | "off";
  /** How busy the edit is meant to be; scales the director's edit budget and face-zoom limit. */
  energy?: "calm" | "standard" | "high" | "max";
  burn_subtitles: boolean;
  apply_zooms: boolean;
  flip_horizontal: boolean;
  caption_style: CaptionPreset;
  /** Ripple cuts: source-time ranges of the A-roll left out. Everything after each was moved earlier. */
  cuts?: Array<{ start_ms: number; end_ms: number }>;
  /** Set by the director: when captions make way for on-screen text, and how high they sit. */
  caption_suppress_ranges?: Array<{ start_ms: number; end_ms: number }>;
  caption_y?: number;
  broll_clips: BrollPlacement[];
  motion_overlays: MotionOverlayPlacement[];
  sfx_cues: SfxPlacement[];
  effects: VisualEffectPlacement[];
  color_grade: ColorGrade | null;
  lut_file?: string | null;
  music_file: string | null;
  music_volume: number;
  focus_x: number;
  frame_scale: number;
  frame_y: number;
  frame_fit: FrameFitMode;
}

export interface EditPlanVersion {
  version: string;
  saved_at_unix: number;
  note: string;
  broll_clips: number;
  overlays?: number;
  sfx_cues: number;
  zooms?: number;
  cut_words?: number;
  render_file?: string | null;
  music_volume?: number | null;
}

export interface DirectorContextPin {
  id: string;
  kind: "frame" | "broll" | "overlay" | "zoom" | "sfx" | "fx" | "music";
  timeMs: number;
  endMs?: number;
  xPct?: number;
  yPct?: number;
  label: string;
  detail?: string;
  file?: string;
}

export interface AudioLibraryItem {
  name: string;
  file: string;
  url: string;
  category: "sfx" | "music";
  size_bytes?: number;
}

export interface ProviderCap {
  id: string;
  stage: string;
  runtime: string;
  status: string;
  description: string;
}

export interface WordToken {
  id: string;
  text: string;
  start_ms: number;
  end_ms: number;
  is_filler: boolean;
  cut: boolean;
}

export interface Scene {
  id: string;
  title: string;
  kind: string;
  animator?: string;
  animator_reason?: string;
  start_ms: number;
  duration_ms: number;
  prompt: string;
  rendered_clip?: string;
}

/** A look picked in the Styles gallery. It is attached to a project and sent along with the user's next messages. */
export interface StyleRecipe {
  /** Short name for the composer and chat, e.g. "Apple Keynote + Documentary". */
  label: string;
  /** Full instructions for the director, wrapped in one bracketed line block. */
  directive: string;
  /** What was picked, so the gallery can reopen on it. */
  selection: {
    styles: string[];
    format: string;
    motion: string[];
    audio: string[];
    extras: string[];
  };
}

/** A project's chosen style: either packs ticked in the composer, or one gallery recipe. */
export interface ProjectStyle {
  packs: string[];
  recipe: StyleRecipe | null;
}

export const NO_STYLE: ProjectStyle = { packs: [], recipe: null };

/** What a file in raw/ is for. "auto" lets the director decide. */
export type MediaRole = "auto" | "a-roll" | "b-roll" | "reference";

export const MEDIA_ROLES: { id: MediaRole; label: string; hint: string }[] = [
  { id: "auto", label: "Auto", hint: "The director decides what this is for" },
  { id: "a-roll", label: "A-roll", hint: "Main footage the edit is built on" },
  { id: "b-roll", label: "B-roll", hint: "Cutaways and inserts over the A-roll" },
  { id: "reference", label: "Reference", hint: "An edit to study and match. Never cut into the video" },
];

export function mediaRoleLabel(role?: MediaRole | string): string {
  return MEDIA_ROLES.find((r) => r.id === role)?.label ?? "Auto";
}

export interface RawFile {
  name: string;
  size_bytes: number;
  url: string;
  modified_ms?: number;
  role?: MediaRole;
}

export interface RenderFile {
  name: string;
  size_bytes?: number;
  url: string;
  modified_ms?: number;
}

export interface QaSheetFile {
  name: string;
  url: string;
  size_bytes?: number;
  modified_ms?: number;
}

export interface SlideAsset {
  /** Project-relative path, e.g. "slides/my-deck/slide_01.png" or "covers/thumb/sheet.png" */
  path: string;
  /** Served URL path, e.g. "/media/<project>/slides/my-deck/slide_01.png" */
  url: string;
  /** Grouping folder name, e.g. "my-deck" or "thumb" */
  deckId: string;
  /** Top-level category */
  kind: "slides" | "covers";
  /** Filename basename */
  name: string;
  isPdf: boolean;
  isContactSheet: boolean;
  size_bytes?: number;
  modified_ms?: number;
}

export interface ProjectFiles {
  raw_files?: RawFile[];
  renders?: RenderFile[];
  qa_sheets?: QaSheetFile[];
  slides?: Array<string | { path?: string; name?: string; url?: string; size_bytes?: number; modified_ms?: number }>;
  audio_files?: Array<string | RawFile>;
}

export interface StyleCatalogItem {
  id: string;
  name: string;
  tagline: string;
  preview_image: string;
  palette: string[];
  formats: string[];
  skill_id?: string;
  motif?: "keynote" | "papercut" | "hormozi" | "cinematic" | "saas" | "vox" | "clean" | "noir" | "bento" | "carousel" | "thumbs";
}

export interface MixOptionItem {
  id: string;
  label: string;
  detail?: string;
  badge?: string;
}

export interface ExtraSkillItem {
  id: string;
  name: string;
  description?: string;
  path?: string;
}

export interface SkillsCatalog {
  styles: StyleCatalogItem[];
  output_formats: MixOptionItem[];
  motion_devices: MixOptionItem[];
  audio_modes: MixOptionItem[];
  extra_skills: ExtraSkillItem[];
}

export interface BrandKitData {
  name: string;
  handle: string;
  website: string;
  niche: string;
  default_cta: string;
  primary_color: string;
  accent_color: string;
  background_color: string;
  heading_font: string;
  body_font: string;
}

export interface BrandMemoryData {
  brand: BrandKitData;
  notes: string;
  blacklist: string;
}

export interface SeekTarget {
  ms: number;
  seq: number;
}

export interface ProjectSnap {
  dir: string;
  config: {
    project: { name: string; fps: number; aspect_ratios: string[] };
    providers: {
      asr: { active: string };
      animator: { active: string; allowed: string[] };
      visuals: { active: string };
      audio: { active: string; target_lufs: number };
      renderer: { active: string };
    };
  };
  transcript?: { words: WordToken[]; provider: string };
  storyboard?: { summary: string; scenes: Scene[] };
  renders?: RenderFile[];
  slides?: string[];
  audio_files?: string[];
}

export interface QaReport {
  passed: boolean;
  summary: string;
  issues: Array<{ code: string; severity: string; message: string; suggestion: string }>;
}

export interface EnvTool {
  name: string;
  available: boolean;
  detail: string;
}

export interface AgentModelOption {
  id: string;
  label: string;
  /** Short name that currently means this model, e.g. "opus". */
  alias?: string;
  /** Effort levels this model accepts, when known. Empty = none. */
  effort_levels?: string[];
  /** Still works, but a newer version exists. */
  older?: boolean;
}

export interface CliAgent {
  id: string;
  label: string;
  binary: string;
  available: boolean;
  auth_model?: string;
  path?: string | null;
  signed_in?: boolean | null;
  account_label?: string | null;
  mcp_registered?: boolean | null;
  version?: string | null;
  /** Newest version the maker has released, when it could be checked. */
  latest_version?: string | null;
  update_available?: boolean;
  models?: AgentModelOption[];
  effort_levels?: string[];
}

export interface AgentActivityStep {
  id: string;
  /** "note" = narration between tool calls; "thought" = collapsible reasoning block; default is a tool call. */
  kind?: "tool" | "note" | "thought";
  /** A note that is a message the user sent while the run was working. */
  steer?: boolean;
  label: string;
  /** Tool input (command, arguments, path) or reasoning text for "thought" steps. */
  detail?: string;
  /** Tool result text. */
  output?: string;
  tool_id?: string;
  /** "skipped": a later op in a batch that stopped at an earlier op's error, so it never ran. */
  status: "running" | "done" | "error" | "skipped";
  started_ms?: number;
  elapsed_ms?: number;
  /** Live sub-step of a long op, e.g. "Rendering type card (3 of 10)". */
  progress?: string;
  /** Run-elapsed ms when `progress` last changed (for "updated Ns ago"). */
  progress_ms?: number;
}

export interface AgentUsage {
  input_tokens?: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
  output_tokens?: number;
  total_cost_usd?: number;
}

export interface RunOpStat {
  count: number;
  ms: number;
}

export interface RunMetrics {
  started_ms: number;
  finished_ms: number;
  duration_ms: number;
  driver: string;
  model?: string;
  ok: boolean;
  cancelled: boolean;
  tokens?: { input?: number; output?: number; cache_read?: number; cache_write?: number };
  cost_usd?: number;
  renders: { full: RunOpStat; draft: RunOpStat; preview: RunOpStat; matte_base: RunOpStat; scene: RunOpStat };
  render_ms_total: number;
  /** Finished files the run left in renders/. */
  outputs?: RunOutput[];
}

export interface RunOutput {
  /** Relative to the project folder. */
  path: string;
  kind: "video" | "image" | "audio";
  size_bytes: number;
  draft?: boolean;
}

export interface AgentStreamEvent {
  kind: "status" | "thinking" | "tool_start" | "tool_done" | "text" | "steer" | "refresh" | "progress" | "metrics" | "done" | "error";
  label: string;
  detail?: string;
  tool_name?: string;
  tool_id?: string;
  elapsed_ms: number;
  output?: string;
  ok?: boolean;
  usage?: AgentUsage;
  resumed?: boolean;
  /** Failed batched tool call: how many of its ops finished before the one that failed. */
  batch_done?: number;
}

export interface ChatMsg {
  role: "user" | "assistant";
  driver?: string;
  text: string;
  duration_ms?: number;
  steps?: AgentActivityStep[];
  usage?: AgentUsage;
  metrics?: RunMetrics;
  resumed?: boolean;
  checkpoint_id?: string;
}

export const DEFAULT_EDIT_PLAN: EditPlan = {
  source_file: "",
  aspect_ratio: "9:16",
  trim_cuts: true,
  trim_silences_ms: 1200,
  burn_subtitles: true,
  apply_zooms: true,
  flip_horizontal: true,
  caption_style: "hormozi-pop",
  broll_clips: [],
  motion_overlays: [],
  sfx_cues: [],
  effects: [],
  color_grade: null,
  music_file: null,
  music_volume: 0.16,
  focus_x: 0.5,
  frame_scale: 1.0,
  frame_y: 0.5,
  frame_fit: "fill",
};

export function normalizeEditPlan(raw: unknown, fallbackSource = ""): EditPlan {
  if (!raw || typeof raw !== "object") {
    return { ...DEFAULT_EDIT_PLAN, source_file: fallbackSource };
  }
  const obj = raw as Record<string, unknown>;
  const aspect = obj.aspect_ratio === "16:9" ? "16:9" : "9:16";
  const validCaptions: CaptionPreset[] = [
    "hormozi-pop",
    "karaoke-read",
    "box-pill",
    "viral-bounce",
    "minimal-clean",
    "editorial-sub",
    "editorial-thin",
  ];
  const rawCap = typeof obj.caption_style === "string" ? (obj.caption_style as CaptionPreset) : "hormozi-pop";
  const caption_style = validCaptions.includes(rawCap) ? rawCap : "hormozi-pop";

  const validGrades: ColorGrade[] = ["none", "cinematic", "moody", "vibrant", "warm", "teal-orange", "film", "faded", "noir"];
  const rawGrade = typeof obj.color_grade === "string" ? (obj.color_grade.toLowerCase() as ColorGrade) : null;
  const color_grade = rawGrade && validGrades.includes(rawGrade) && rawGrade !== "none" ? rawGrade : null;

  const focusRaw = typeof obj.focus_x === "number" && Number.isFinite(obj.focus_x) ? obj.focus_x : 0.5;
  const focus_x = Math.max(0, Math.min(1, focusRaw));

  const frameScaleRaw =
    typeof obj.frame_scale === "number" && Number.isFinite(obj.frame_scale) ? obj.frame_scale : 1.0;
  const frame_scale = Math.max(0.5, Math.min(2.0, frameScaleRaw));

  const frameYRaw =
    typeof obj.frame_y === "number" && Number.isFinite(obj.frame_y) ? obj.frame_y : 0.5;
  const frame_y = Math.max(0, Math.min(1, frameYRaw));

  const validFits: FrameFitMode[] = ["fill", "fit-blur", "fit-dark"];
  const rawFit = typeof obj.frame_fit === "string" ? (obj.frame_fit as FrameFitMode) : "fill";
  const frame_fit: FrameFitMode = validFits.includes(rawFit) ? rawFit : "fill";

  return {
    source_file: typeof obj.source_file === "string" && obj.source_file ? obj.source_file : fallbackSource,
    aspect_ratio: aspect,
    trim_cuts: typeof obj.trim_cuts === "boolean" ? obj.trim_cuts : true,
    trim_silences_ms: typeof obj.trim_silences_ms === "number" ? obj.trim_silences_ms : 1200,
    pacing:
      obj.pacing === "natural" || obj.pacing === "tight" || obj.pacing === "off" ? obj.pacing : undefined,
    energy:
      obj.energy === "calm" || obj.energy === "standard" || obj.energy === "high" || obj.energy === "max"
        ? obj.energy
        : undefined,
    burn_subtitles: typeof obj.burn_subtitles === "boolean" ? obj.burn_subtitles : true,
    apply_zooms: typeof obj.apply_zooms === "boolean" ? obj.apply_zooms : true,
    flip_horizontal: typeof obj.flip_horizontal === "boolean" ? obj.flip_horizontal : true,
    caption_style,
    cuts: Array.isArray(obj.cuts) ? (obj.cuts as EditPlan["cuts"]) : undefined,
    caption_suppress_ranges: Array.isArray(obj.caption_suppress_ranges)
      ? (obj.caption_suppress_ranges as EditPlan["caption_suppress_ranges"])
      : undefined,
    caption_y: typeof obj.caption_y === "number" ? obj.caption_y : undefined,
    lut_file: typeof obj.lut_file === "string" ? obj.lut_file : undefined,
    broll_clips: Array.isArray(obj.broll_clips) ? (obj.broll_clips as BrollPlacement[]) : [],
    motion_overlays: Array.isArray(obj.motion_overlays) ? (obj.motion_overlays as MotionOverlayPlacement[]) : [],
    sfx_cues: Array.isArray(obj.sfx_cues) ? (obj.sfx_cues as SfxPlacement[]) : [],
    effects: Array.isArray(obj.effects) ? (obj.effects as VisualEffectPlacement[]) : [],
    color_grade,
    music_file: typeof obj.music_file === "string" && obj.music_file.trim() ? obj.music_file : null,
    music_volume: typeof obj.music_volume === "number" && Number.isFinite(obj.music_volume) ? obj.music_volume : 0.16,
    focus_x,
    frame_scale,
    frame_y,
    frame_fit,
  };
}

export function isAudioFilename(name: string): boolean {
  return /\.(wav|mp3|m4a|ogg|flac|aac)(\?.*)?$/i.test((name || "").trim());
}

export function formatTimecode(ms: number): string {
  const safe = Math.max(0, Number.isFinite(ms) ? ms : 0);
  const totalSec = Math.floor(safe / 1000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  const tenths = Math.floor((safe % 1000) / 100);
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}.${tenths}`;
}

export type { WordToken as TranscriptWord };

/** Card data for a project in the sidebar and home grid (`GET /api/projects` → `details`). */
export interface ProjectSummary {
  name: string;
  kind?: string | null;
  updated_ms?: number;
  clip_count?: number;
  render_count?: number;
  thumb_url?: string | null;
}

export interface McpIntegrationSummary {
  name: string;
  transport: "stdio" | "http";
  command?: string | null;
  args: string[];
  url?: string | null;
  env_keys: string[];
  header_keys: string[];
  enabled: boolean;
}

export interface DetectedMcpServer {
  name: string;
  source: string;
  transport: string;
}
