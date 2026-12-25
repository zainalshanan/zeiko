import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Bot,
  Brain,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Download,
  Clapperboard,
  Clock,
  Crosshair,
  FileText,
  Loader2,
  MessageSquareText,
  Palette,
  Paperclip,
  RefreshCw,
  RotateCcw,
  Scissors,
  Shield,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Square,
  Wand2,
  X,
  Zap,
} from "lucide-react";
import { ChatMarkdown } from "./ChatMarkdown";
import { RunOutputs } from "./RunOutputs";
import type { AgentActivityStep, AgentUsage, ChatMsg, RunMetrics, CliAgent, DirectorContextPin, MediaRole, ProjectStyle } from "./types";
import { formatTimecode, MEDIA_ROLES, mediaRoleLabel } from "./types";
import { referencePrompt } from "./MediaBin";
import { Menu } from "./ui";

interface AiDirectorRailProps {
  apiBase: string;
  projectName?: string;
  agents: CliAgent[];
  activeAgent: string;
  onChangeAgent: (id: string) => void;
  selectedModel?: string;
  onChangeModel?: (model: string) => void;
  selectedEffort?: string;
  onChangeEffort?: (effort: string) => void;
  permissionMode?: "full-access" | "supervised";
  onTogglePermissionMode?: () => void;
  messages: ChatMsg[];
  chatInput: string;
  onChangeChatInput: (val: string) => void;
  chatBusy: boolean;
  liveDriver?: string;
  liveSteps?: AgentActivityStep[];
  liveStatus?: string;
  liveElapsedSec?: number;
  queuedPrompts?: string[];
  onQueuePrompt?: (text: string) => void;
  onRemoveQueuedPrompt?: (idx: number) => void;
  onRestoreCheckpoint?: (checkpointId: string) => void;
  onCancelAgent?: () => void;
  onSendPrompt: (text: string) => void;
  /** Style attached to this project; sent along with each message. */
  projectStyle: ProjectStyle;
  onChangeProjectStyle: (style: ProjectStyle) => void;
  /** The project has something to edit: footage, audio, images or a transcript (references don't count). */
  hasMaterial: boolean;
  /** Files are still uploading, from any panel. */
  mediaUploading?: boolean;
  onNotify: (msg: string) => void;
  onOpenMedia: () => void;
  onUploadFiles?: (files: File[], role?: MediaRole) => Promise<string[]>;
  /** Re-tag a file already in raw/ (A-roll, B-roll, reference or auto). */
  onSetMediaRole?: (file: string, role: MediaRole) => Promise<void> | void;
  onOpenStyles?: () => void;
  onOpenAiSettings?: () => void;
  /** Look for new models and updates now. */
  onRefreshAgents?: () => Promise<void>;
  onPreviewFile?: (path: string, line?: number) => void;
  onRevealPath?: (path: string) => void;
  /** Open in the computer's own app for that file type. */
  onOpenPath?: (path: string) => void;
  onCopyPath?: (path: string) => void;
  directorPin?: DirectorContextPin | null;
  onClearDirectorPin?: () => void;
  focusComposerSeq?: number;
}

function formatCompactTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function formatUsageSummary(usage?: AgentUsage): { label: string; title: string } | null {
  if (!usage) return null;
  const input = usage.input_tokens ?? 0;
  const cacheRead = usage.cache_read_tokens ?? 0;
  const cacheWrite = usage.cache_write_tokens ?? 0;
  const output = usage.output_tokens ?? 0;
  const totalInput = input + cacheRead + cacheWrite;
  const totalTok = totalInput + output;

  const parts: string[] = [];
  if (totalTok > 0) parts.push(`${formatCompactTokens(totalTok)} tok`);
  if (cacheRead > 0 && totalInput > 0) {
    const pct = Math.round((cacheRead / totalInput) * 100);
    if (pct > 0) parts.push(`${pct}% cached`);
  }
  if (typeof usage.total_cost_usd === "number" && usage.total_cost_usd > 0) {
    parts.push(`$${usage.total_cost_usd < 0.01 ? usage.total_cost_usd.toFixed(3) : usage.total_cost_usd.toFixed(2)}`);
  }
  if (parts.length === 0) return null;

  const title = [
    input ? `Input: ${input.toLocaleString()}` : null,
    cacheRead ? `Cache read: ${cacheRead.toLocaleString()}` : null,
    cacheWrite ? `Cache write: ${cacheWrite.toLocaleString()}` : null,
    output ? `Output: ${output.toLocaleString()}` : null,
    typeof usage.total_cost_usd === "number" ? `Cost: $${usage.total_cost_usd.toFixed(4)}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
  return { label: parts.join(" · "), title };
}

function formatRunDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  if (total < 60) return `${total}s`;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  return `${m}m ${String(s).padStart(2, "0")}s`;
}

/** "1 full render · 1 draft · 4 previews · rendering 3m 12s of 6m 40s" (zero parts omitted). */
function formatRunMetrics(m?: RunMetrics): { label: string; title: string } | null {
  if (!m?.renders) return null;
  const r = m.renders;
  const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  const parts: string[] = [];
  if (r.full.count) parts.push(plural(r.full.count, "full render", "full renders"));
  if (r.draft.count) parts.push(plural(r.draft.count, "draft", "drafts"));
  if (r.preview.count) parts.push(plural(r.preview.count, "preview", "previews"));
  if (r.matte_base.count) parts.push(plural(r.matte_base.count, "matte", "mattes"));
  if (r.scene.count) parts.push(plural(r.scene.count, "scene", "scenes"));
  if (m.render_ms_total > 0) {
    parts.push(`rendering ${formatRunDuration(m.render_ms_total)} of ${formatRunDuration(m.duration_ms)}`);
  } else if (m.duration_ms > 0 && parts.length > 0) {
    parts.push(`${formatRunDuration(m.duration_ms)} total`);
  }
  if (parts.length === 0) return null;
  const title = [
    `Full: ${r.full.count} (${formatRunDuration(r.full.ms)})`,
    `Draft: ${r.draft.count} (${formatRunDuration(r.draft.ms)})`,
    `Preview: ${r.preview.count} (${formatRunDuration(r.preview.ms)})`,
    `Matte: ${r.matte_base.count} (${formatRunDuration(r.matte_base.ms)})`,
    `Scene: ${r.scene.count} (${formatRunDuration(r.scene.ms)})`,
    m.model ? `Model: ${m.model}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
  return { label: parts.join(" · "), title };
}

function formatElapsedTimer(sec: number): string {
  const safe = Math.max(0, Math.floor(Number.isFinite(sec) ? sec : 0));
  return `${Math.floor(safe / 60)}:${String(safe % 60).padStart(2, "0")}`;
}

function formatStepMs(ms?: number): string | null {
  if (typeof ms !== "number" || !Number.isFinite(ms) || ms <= 0) return null;
  return `${(ms / 1000).toFixed(1)}s`;
}

export const PLAN_PROMPT =
  "Load the 'director-storyboard' skill via cutroom_execute read_skill and inspect list_project_state. Do NOT render yet. First audit my footage, retakes, and transcript silently; then propose 2–3 tailored Style Directions (marking your top pick [Recommended]) and ask me at most 3 sharp questions (Goal/CTA, any local repo/URL to pull real UI/brand assets from for motion graphics, and Style choice—or let me reply 'Auto'). Once I answer, show a tight 5–7 beat Storyboard Table and wait for 'Go' before rendering.";

const AUTO_PROMPT =
  "Load the 'director-storyboard' skill via read_skill, inspect list_project_state, and run the Auto fast-lane: pick the best-fitting style for this footage (or mix packs, or invent a look), fix subtitle mishearings, cut fillers and retakes, add restrained motion graphics and matched sound (max 3–5 FX per minute), render_composite, and visually verify qa/contact_*.png before you finish.";

const CLEANUP_PROMPT =
  "Review words.json against project context and script.md: fix any ASR mishearings/brand names/domains using fix_subtitles (or editing words.json), mark fillers, stutters, and duplicate retakes with cut: true keeping only the cleanest take, then render_composite.";

const SCRIPT_PROMPT =
  "Load the 'viral-script-coach' and 'director-storyboard' skills via read_skill, read this project's existing script.md or words.json, and write a 1-line-per-beat cue-card script (6–7 short beats paired with planned motion-graphic cutaways + 3 alternate hooks) into script.md.";

interface PresetRules {
  /** Edits existing material, so it must not start in a project that has none. */
  needsMedia?: boolean;
  /** Names its own look, so the project's chosen style is left out. */
  ownStyle?: boolean;
}

/** Message put in the composer when a style is picked, for the user to edit and send. */
export const STYLE_START_TEXT = "Make this project in the selected style.";

/** Fill-in-the-blank parts of a starter message, e.g. "<topic>". */
const PLACEHOLDER_RE = /<(?:topic|what you sell)[^>]*>/i;

const SUGGESTIONS: Array<PresetRules & { title: string; sub: string; icon: React.ReactNode; prompt: string }> = [
  { title: "Plan the edit with me", sub: "Asks a few questions and shows a storyboard before rendering.", icon: <MessageSquareText size={15} />, prompt: PLAN_PROMPT },
  { title: "Edit it for me", sub: "Picks a style and produces a finished cut in one go.", icon: <Wand2 size={15} />, prompt: AUTO_PROMPT, needsMedia: true },
  { title: "Clean up retakes & captions", sub: "Fixes misheard words and cuts fillers and repeated takes.", icon: <Scissors size={15} />, prompt: CLEANUP_PROMPT, needsMedia: true },
  { title: "Write a script", sub: "A short beat-by-beat script you can read one line at a time.", icon: <FileText size={15} />, prompt: SCRIPT_PROMPT },
];

const PRESETS: Array<PresetRules & { label: string; prompt: string }> = [
  { label: "Plan with me first", prompt: PLAN_PROMPT },
  {
    label: "Make ads from my files",
    needsMedia: true,
    prompt:
      "Load the 'ad-maker' skill via read_skill and follow it: review every file in this project (write ads/asset_review.json), pick the best ad structures for what I sell, and make 3 vertical 15s versions with different openings, an end card and ads/copy.json. Ask me first only if you can't tell what I'm selling or what the offer is.",
  },
  { label: "Auto edit", prompt: AUTO_PROMPT, needsMedia: true },
  {
    label: "Apple-style product demo",
    needsMedia: true,
    ownStyle: true,
    prompt:
      "Load the 'apple-product-demo', 'remotion-hyperframes', and 'director-storyboard' skills via read_skill, inspect list_project_state, and execute end-to-end in Auto fast-lane: fix subtitle brand/domain spellings and cut fillers/retakes in words.json, extract real brand colors/assets from any project assets or repo to build HyperFrames 3D device/UI product motion graphics (transparent: false for full-screen hero demo + 2–4 clean glass overlays), enforce strict FX/SFX restraint (max 3–5 FX/min, foley-matched SFX, ducked BGM 0.11), render_composite, and visually verify qa/contact_*.png.",
  },
  {
    label: "High-retention short (Hormozi)",
    needsMedia: true,
    ownStyle: true,
    prompt:
      "Load the 'hormozi-viral' and 'director-storyboard' skills via cutroom_execute read_skill, inspect list_project_state, fix subtitle mishearings & cut duplicate retakes in words.json, and apply a clean high-retention edit (hormozi-pop captions, tight silence trim, intentional punch-ins without FX clutter, crisp HyperFrames stat callouts, matched SFX), render_composite, and visually verify qa/contact_*.png.",
  },
  {
    label: "Cinematic documentary",
    needsMedia: true,
    ownStyle: true,
    prompt:
      "Load the 'iman-gadzhi-cinematic' and 'director-storyboard' skills via read_skill, inspect list_project_state, fix subtitle mishearings & retakes, and apply a restrained dark documentary aesthetic (moody grade, subtle vignette/grain, deliberate pacing, clean dark-glass HyperFrames callouts, foley-matched SFX + tech_minimal_bed.mp3 at 0.11), render_composite, and verify qa/contact_*.png.",
  },
  {
    label: "Carousel deck",
    prompt:
      "Load the 'carousel-deck' and 'director-storyboard' skills via read_skill, inspect list_project_state, and build a crisp 7-slide 4:5 Instagram/LinkedIn carousel deck (hook cover, 5 punchy value slides, and clean CTA end slide) saved to slides/<deck_id>/slide_01.png..slide_07.png plus a contact sheet & PDF preview.",
  },
  {
    label: "Smooth screen zooms",
    needsMedia: true,
    prompt:
      "Inspect the active source recording and create smooth Screen-Studio-style multi-point camera pan & zoom keyframes in zoom_keyframes.json (connected ease-in-out moves at 1.65x following what I'm explaining), then render_composite and verify qa/contact_*.png.",
  },
  { label: "Clean up retakes & captions", prompt: CLEANUP_PROMPT, needsMedia: true },
  { label: "Write a script", prompt: SCRIPT_PROMPT },
];

const UPLOAD_PROMPT =
  "I just uploaded new footage. Load the 'director-storyboard' skill, inspect list_project_state (and transcribe if needed), then run the short Director check-in before rendering: give me a 1-line clip/retake audit, recommend 2–3 tailored styles, and ask up to 3 sharp questions (Goal/CTA, any repo/URL for motion graphics, and style pick—or let me reply 'Auto').";

/** One-line preview of a step's input: JSON arguments are flattened, commands show their first line. */
function firstLine(text: string): string {
  const t = text.trim();
  if (t.startsWith("{") || t.startsWith("[")) {
    try {
      return JSON.stringify(JSON.parse(t))
        .replace(/^\{|\}$/g, "")
        .replace(/","/g, '", "')
        .replace(/":/g, '": ');
    } catch {
      return t.replace(/\s+/g, " ");
    }
  }
  return (t.split(/\r?\n/).find((l) => l.trim()) ?? "").trim();
}

/** Steps running longer than this get a "still working" reassurance and a guarded Stop. */
const LONG_STEP_MS = 20_000;

/** "Rendering type card (3 of 10)" -> 0.3, for a slim progress bar. */
function progressFraction(text?: string): number | null {
  const m = text?.match(/\((\d+) of (\d+)\)\s*$/);
  if (!m) return null;
  const step = Number(m[1]);
  const total = Number(m[2]);
  if (!total || step < 1) return null;
  // The current item is in flight, so show it half done.
  return Math.min(1, (step - 0.5) / total);
}

const StepRow: React.FC<{
  step: AgentActivityStep;
  live?: boolean;
  /** Run-elapsed ms right now, so a running step can show its own live timer. */
  nowMs?: number;
  apiBase?: string;
  projectName?: string;
  onPreviewFile?: (path: string, line?: number) => void;
  onRevealPath?: (path: string) => void;
  directorPin?: DirectorContextPin | null;
  onClearDirectorPin?: () => void;
  focusComposerSeq?: number;
}> = ({ step, live, nowMs, apiBase, projectName, onPreviewFile, onRevealPath }) => {
  const [open, setOpen] = useState(false);
  if (step.kind === "note") {
    return (
      <div className={`step-note ${step.status === "error" ? "is-error" : ""}`}>
        <ChatMarkdown
          text={step.label}
          apiBase={apiBase}
          projectName={projectName}
          onPreviewFile={onPreviewFile}
          onRevealPath={onRevealPath}
          className="is-compact"
        />
      </div>
    );
  }
  if (step.kind === "thought") {
    const hasThoughtText = Boolean(step.detail?.trim());
    return (
      <div className={`step-row step-thought status-${step.status}`}>
        <span className="step-icon">
          {step.status === "running" ? <Loader2 size={13} className="spin" /> : <Brain size={13} />}
        </span>
        <span className="step-text">
          <button
            type="button"
            className="step-head"
            disabled={!hasThoughtText}
            aria-expanded={hasThoughtText ? open : undefined}
            onClick={() => setOpen((v) => !v)}
            title={hasThoughtText ? (open ? "Hide thinking" : "Show model reasoning") : undefined}
          >
            <span className="step-label">{step.label}</span>
            {hasThoughtText && (open ? <ChevronDown size={12} /> : <ChevronRight size={12} />)}
          </button>
          {open && step.detail && <pre className="step-pre step-thought-body">{step.detail}</pre>}
        </span>
      </div>
    );
  }
  const timeTag = formatStepMs(step.elapsed_ms);
  const hasMore = Boolean(step.detail || step.output);
  const isLiveRunning = Boolean(live && step.status === "running");
  const runningMs =
    isLiveRunning && nowMs !== undefined && step.elapsed_ms !== undefined
      ? Math.max(0, nowMs - step.elapsed_ms)
      : 0;
  const fraction = isLiveRunning ? progressFraction(step.progress) : null;
  return (
    <div className={`step-row status-${step.status}`}>
      <span className="step-icon">
        {step.status === "running" ? (
          <Loader2 size={13} className="spin" />
        ) : step.status === "error" ? (
          <CircleAlert size={13} />
        ) : (
          <Check size={13} />
        )}
      </span>
      <span className="step-text">
        <button
          type="button"
          className="step-head"
          disabled={!hasMore}
          aria-expanded={hasMore ? open : undefined}
          onClick={() => setOpen((v) => !v)}
          title={hasMore ? (open ? "Hide details" : "Show the full command and result") : undefined}
        >
          <span className="step-label">{step.label}</span>
          {hasMore && (open ? <ChevronDown size={12} /> : <ChevronRight size={12} />)}
        </button>
        {isLiveRunning && step.progress && (
          <span className="step-progress">
            <span className="step-progress-text">{step.progress}</span>
            {fraction !== null && (
              <span className="step-progress-bar" aria-hidden="true">
                <span style={{ width: `${Math.round(fraction * 100)}%` }} />
              </span>
            )}
          </span>
        )}
        {isLiveRunning && runningMs >= LONG_STEP_MS && (
          <span className="step-still-working">
            Still working. Renders like this can take a few minutes; stopping now throws away this step's progress.
          </span>
        )}
        {!open && step.detail && <span className="step-detail">{firstLine(step.detail)}</span>}
        {open && step.detail && <pre className="step-pre">{step.detail}</pre>}
        {open && step.output && (
          <>
            <span className="step-sub">{step.status === "error" ? "Error" : "Result"}</span>
            <pre className={`step-pre ${step.status === "error" ? "is-error" : ""}`}>{step.output}</pre>
          </>
        )}
      </span>
      {timeTag && !isLiveRunning && <span className="step-time">{timeTag}</span>}
      {isLiveRunning && runningMs >= 1000 && (
        <span className="step-time is-live">{formatElapsedTimer(Math.floor(runningMs / 1000))}</span>
      )}
    </div>
  );
};

type StyleOption = { id: string; name: string; skill: string };

/** Skills that steer the workflow rather than define a look; not offered as styles. */
const WORKFLOW_SKILLS = new Set([
  "ad-maker",
  "cutroom",
  "video-harness",
  "director-storyboard",
  "remotion-hyperframes",
  "viral-script-coach",
  "content-machine",
]);

/** Split a leading "[Style pack(s) selected: ...]" directive off a user message for display. */
function splitStyleDirective(text: string): { styles: string | null; body: string } {
  const recipe = text.match(/^\[Style recipe: ([^|\]]*)\|[^\]]*\]\s*/);
  if (recipe) return { styles: recipe[1].trim(), body: text.slice(recipe[0].length) };
  const m = text.match(/^\[Style packs? selected: ([^\]]*)\]\s*/);
  if (!m) return { styles: null, body: text };
  const names = m[1]
    .split(";")
    .map((part) => part.replace(/\(id:[^)]*\)/, "").replace(/\..*$/, "").trim())
    .filter(Boolean);
  return { styles: names.join(", "), body: text.slice(m[0].length) };
}

function stylePrefix(selected: StyleOption[]): string {
  if (selected.length === 0) return "";
  const list = selected.map((st) => `${st.name} (id: ${st.id}, skill: ${st.skill})`).join("; ");
  if (selected.length === 1) return `[Style pack selected: ${list}. Use only this style pack.]\n\n`;
  return `[Style packs selected: ${list}. Make one separate version per style, rendering each with output_name set to its style id.]\n\n`;
}

export const AiDirectorRail: React.FC<AiDirectorRailProps> = ({
  apiBase,
  projectName = "",
  agents,
  activeAgent,
  onChangeAgent,
  selectedModel = "",
  onChangeModel,
  selectedEffort = "",
  onChangeEffort,
  permissionMode = "full-access",
  onTogglePermissionMode,
  messages,
  chatInput,
  onChangeChatInput,
  chatBusy,
  liveDriver,
  liveSteps = [],
  liveStatus = "",
  liveElapsedSec = 0,
  queuedPrompts = [],
  onQueuePrompt,
  onRemoveQueuedPrompt,
  onRestoreCheckpoint,
  onCancelAgent,
  onSendPrompt,
  projectStyle,
  onChangeProjectStyle,
  hasMaterial,
  mediaUploading = false,
  onNotify,
  onOpenMedia,
  onUploadFiles,
  onSetMediaRole,
  onOpenStyles,
  onOpenAiSettings,
  onRefreshAgents,
  onPreviewFile,
  onRevealPath,
  onOpenPath,
  onCopyPath,
  directorPin,
  onClearDirectorPin,
  focusComposerSeq,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const attachInputRef = useRef<HTMLInputElement>(null);
  const referenceInputRef = useRef<HTMLInputElement>(null);
  const dragDepthRef = useRef(0);
  const [dragOver, setDragOver] = useState(false);
  // Guard Stop while a long step (render, matte, transcription) is mid-flight: first click asks, second stops.
  const [confirmStop, setConfirmStop] = useState(false);
  const nowRunMs = liveElapsedSec * 1000;
  const longStepRunning = liveSteps.some(
    (s) =>
      s.status === "running" &&
      (s.kind ?? "tool") === "tool" &&
      s.elapsed_ms !== undefined &&
      nowRunMs - s.elapsed_ms >= LONG_STEP_MS
  );
  useEffect(() => {
    if (!confirmStop) return;
    const t = window.setTimeout(() => setConfirmStop(false), 4000);
    return () => window.clearTimeout(t);
  }, [confirmStop]);
  useEffect(() => {
    if (!chatBusy) setConfirmStop(false);
  }, [chatBusy]);
  const handleStopClick = () => {
    if (!onCancelAgent) return;
    if (longStepRunning && !confirmStop) {
      setConfirmStop(true);
      return;
    }
    setConfirmStop(false);
    onCancelAgent();
  };
  const [attachUploading, setUploading] = useState(false);
  const uploading = attachUploading || mediaUploading;
  const [attachedFiles, setAttachedFiles] = useState<{ name: string; role: MediaRole }[]>([]);
  const [expandedSteps, setExpandedSteps] = useState<Record<number, boolean>>({});
  const [styleOptions, setStyleOptions] = useState<StyleOption[]>([]);
  const selectedStyles = projectStyle.packs;
  const styleRecipe = projectStyle.recipe;
  // Ticking packs replaces a gallery recipe, and the other way round.
  const setSelectedStyles = (packs: string[]) => onChangeProjectStyle({ packs, recipe: null });

  useEffect(() => {
    let active = true;
    fetch(`${apiBase}/api/skills/catalog`)
      .then((r) => (r.ok ? r.json() : null))
      .then((data) => {
        if (!active || !Array.isArray(data?.styles)) return;
        const opts: StyleOption[] = (data.styles as Array<Record<string, unknown>>)
          .map((st) => ({
            id: String(st.id ?? ""),
            name: String(st.name ?? st.id ?? ""),
            skill: String(st.skill ?? st.id ?? ""),
          }))
          .filter((st) => st.id && !WORKFLOW_SKILLS.has(st.skill) && !WORKFLOW_SKILLS.has(st.id));
        setStyleOptions(opts);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [apiBase]);

  const chosenStyles = styleOptions.filter((st) => selectedStyles.includes(st.id));
  const styleLabel = styleRecipe
    ? styleRecipe.label
    : chosenStyles.length === 0 ? "Auto style" : chosenStyles.length === 1 ? chosenStyles[0].name : `${chosenStyles.length} styles`;

  // Follow new activity only while the reader is at the end. Scrolling up, or opening something that
  // pushes the end out of view, leaves them where they are until they come back down.
  const followRef = useRef(true);
  const lastTopRef = useRef(0);
  const [following, setFollowingState] = useState(true);
  const setFollowing = (on: boolean) => {
    followRef.current = on;
    setFollowingState(on);
  };
  const toEnd = () => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    lastTopRef.current = el.scrollTop;
  };
  const distanceToEnd = (el: HTMLElement) => el.scrollHeight - el.clientHeight - el.scrollTop;
  const handleThreadScroll = () => {
    const el = scrollRef.current;
    if (!el || el.clientHeight === 0) return; // hidden behind another tab
    const up = el.scrollTop < lastTopRef.current - 1;
    lastTopRef.current = el.scrollTop;
    const dist = distanceToEnd(el);
    if (up && dist > 4) {
      if (followRef.current) setFollowing(false);
    } else if (dist < 24 && !followRef.current) setFollowing(true);
  };
  const handleThreadClick = () => {
    window.requestAnimationFrame(() => {
      const el = scrollRef.current;
      if (el && el.clientHeight > 0 && followRef.current && distanceToEnd(el) > 24) setFollowing(false);
    });
  };

  // A finished run folds its steps away. Keep them open for someone who is reading them.
  const wasBusyRef = useRef(chatBusy);
  useLayoutEffect(() => {
    const finished = wasBusyRef.current && !chatBusy;
    wasBusyRef.current = chatBusy;
    const last = messages.length - 1;
    if (finished && !followRef.current && messages[last]?.role === "assistant") {
      setExpandedSteps((prev) => ({ ...prev, [last]: true }));
    }
  }, [chatBusy, messages]);

  useLayoutEffect(() => {
    if (followRef.current) toEnd();
  }, [messages, chatBusy, liveSteps, liveStatus]);

  // The composer growing or the tab reopening changes the room there is.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => followRef.current && toEnd());
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Grow the composer with its content (up to the CSS max-height).
  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [chatInput]);

  const active = agents.find((a) => a.id === activeAgent);
  const runningAgentId = liveDriver || activeAgent;
  const runningAgent = agents.find((a) => a.id === runningAgentId);
  const activeLabel = runningAgent?.label.replace(/\s+CLI$/i, "") ?? runningAgentId;
  const availableModels = active?.models ?? [];
  const [showOlderModels, setShowOlderModels] = useState(false);
  const [refreshingModels, setRefreshingModels] = useState(false);
  // Saved picks may be a short name ("opus"), so match the alias too.
  const activeModelObj = availableModels.find((m) => m.id === selectedModel || (m.alias && m.alias === selectedModel));
  const olderModels = availableModels.filter((m) => m.older && m !== activeModelObj);
  const listedModels = showOlderModels ? availableModels : availableModels.filter((m) => !olderModels.includes(m));
  const availableEfforts = activeModelObj?.effort_levels ?? active?.effort_levels ?? [];
  const modelPillLabel = [
    activeModelObj ? activeModelObj.label : selectedModel,
    selectedEffort ? `${selectedEffort[0].toUpperCase()}${selectedEffort.slice(1)}` : "",
  ]
    .filter(Boolean)
    .join(" · ");
  const isEmpty = messages.length === 0 && !chatBusy;

  const handleFilesAdded = async (fileList: FileList | File[], role: MediaRole = "auto") => {
    const arr = Array.from(fileList);
    if (!arr.length || !onUploadFiles) return;
    setUploading(true);
    try {
      const saved = await onUploadFiles(arr, role);
      if (saved.length)
        setAttachedFiles((prev) => [
          ...prev.filter((p) => !saved.includes(p.name)),
          ...saved.map((name) => ({ name, role })),
        ]);
    } finally {
      setUploading(false);
    }
  };

  const changeAttachedRole = (name: string, role: MediaRole) => {
    setAttachedFiles((prev) => prev.map((p) => (p.name === name ? { ...p, role } : p)));
    void onSetMediaRole?.(name, role);
  };

  useEffect(() => {
    if (!focusComposerSeq) return;
    textareaRef.current?.focus();
  }, [focusComposerSeq]);

  const submit = (rawText: string, opts: PresetRules & { fromComposer?: boolean } = {}) => {
    const trimmed = rawText.trim();
    if (!trimmed && attachedFiles.length === 0) return;
    if (uploading) {
      onNotify("Your files are still uploading. Send this once they're in.");
      return;
    }
    if (opts.fromComposer && PLACEHOLDER_RE.test(trimmed)) {
      onNotify("Fill in the part in <angle brackets> first.");
      textareaRef.current?.focus();
      return;
    }
    if (opts.needsMedia && !hasMaterial) {
      onNotify("Add your footage first. References only show the look you want.");
      onOpenMedia();
      return;
    }
    const attachNote =
      attachedFiles.length > 0
        ? `[Attached files in raw/: ${attachedFiles
            .map((f) =>
              f.role === "reference"
                ? `${f.name} (REFERENCE: study and match its style, never cut it in)`
                : f.role === "auto"
                  ? f.name
                  : `${f.name} (${mediaRoleLabel(f.role)})`
            )
            .join(", ")}]\n\n`
        : "";
    const onlyReferences = attachedFiles.length > 0 && attachedFiles.every((f) => f.role === "reference");
    const fallbackPrompt = onlyReferences ? referencePrompt(attachedFiles.map((f) => f.name), hasMaterial) : UPLOAD_PROMPT;
    let pinNote = "";
    if (directorPin) {
      const tc = formatTimecode(directorPin.timeMs);
      const range =
        typeof directorPin.endMs === "number" && directorPin.endMs > directorPin.timeMs
          ? `–${formatTimecode(directorPin.endMs)}`
          : "";
      const coords =
        typeof directorPin.xPct === "number" && typeof directorPin.yPct === "number"
          ? ` · pos (${Math.round(directorPin.xPct)}%, ${Math.round(directorPin.yPct)}%)`
          : "";
      const fileBit = directorPin.file ? ` · file ${directorPin.file}` : "";
      const detailBit = directorPin.detail ? ` · ${directorPin.detail}` : "";
      pinNote = `[Pinned ${directorPin.kind} @ ${tc}${range}${coords}${fileBit}${detailBit}]\n`;
    }
    const styleNote = opts.ownStyle ? "" : styleRecipe ? styleRecipe.directive : stylePrefix(chosenStyles);
    const composed = `${styleNote}${pinNote}${attachNote}${trimmed || fallbackPrompt}`;
    setAttachedFiles([]);
    onClearDirectorPin?.();
    // Presets leave whatever is being typed alone.
    if (opts.fromComposer) onChangeChatInput("");
    if (chatBusy) {
      onQueuePrompt?.(composed);
      return;
    }
    setFollowing(true);
    onSendPrompt(composed);
  };

  const submitComposer = () => {
    // The untouched style message says nothing about the content, so there must be files to work from.
    if (!uploading && !hasMaterial && chatInput.trim() === STYLE_START_TEXT) {
      onNotify("Add your files first, or say what this should be about.");
      textareaRef.current?.focus();
      return;
    }
    submit(chatInput, { fromComposer: true });
  };

  return (
    <div
      className="director"
      onDragEnter={(e) => {
        if (!e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        dragDepthRef.current += 1;
        setDragOver(true);
      }}
      onDragOver={(e) => {
        if (!e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
      }}
      onDragLeave={(e) => {
        if (!e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
        if (dragDepthRef.current === 0) setDragOver(false);
      }}
      onDrop={(e) => {
        e.preventDefault();
        dragDepthRef.current = 0;
        setDragOver(false);
        if (e.dataTransfer?.files?.length) void handleFilesAdded(e.dataTransfer.files);
      }}
    >
      {dragOver && (
        <div className="drop-overlay-shield">
          <div className="drop-overlay-card">
            <strong>Drop to add to this project</strong>
            <span className="muted">Video, audio, images or text. They're attached to your next message.</span>
          </div>
        </div>
      )}

      <div ref={scrollRef} className="director-thread" onScroll={handleThreadScroll} onClick={handleThreadClick}>
        {isEmpty ? (
          <div className="director-empty">
            <div>
              <h3>What should we make?</h3>
              <p>
                Describe the edit in your own words, drop in clips, or start from one of these. The director works on this
                project and every change can be undone.
              </p>
            </div>
            <div className="suggestion-list">
              {SUGGESTIONS.map((s) => (
                <button key={s.title} type="button" className="suggestion" onClick={() => submit(s.prompt, s)}>
                  <span className="sugg-icon">{s.icon}</span>
                  <span>
                    <span className="sugg-title">{s.title}</span>
                    <span className="sugg-sub" style={{ display: "block" }}>{s.sub}</span>
                  </span>
                </button>
              ))}
              {onOpenStyles && (
                <button type="button" className="suggestion" onClick={onOpenStyles}>
                  <span className="sugg-icon"><Sparkles size={15} /></span>
                  <span>
                    <span className="sugg-title">Browse styles</span>
                    <span className="sugg-sub" style={{ display: "block" }}>Pick a look for this project. Nothing starts until you send.</span>
                  </span>
                </button>
              )}
            </div>
          </div>
        ) : (
          messages.map((m, i) => {
            const steps = m.role === "assistant" && Array.isArray(m.steps) ? m.steps : [];
            const errorCount = steps.filter((s) => s.status === "error").length;
            const isExpanded = Boolean(expandedSteps[i]);
            return (
              <div key={i} className={`msg ${m.role}`}>
                {m.role === "assistant" && (m.driver || m.duration_ms || m.usage || m.metrics || m.checkpoint_id) && (() => {
                  const usageInfo = formatUsageSummary(m.usage);
                  const metricsInfo = formatRunMetrics(m.metrics);
                  return (
                    <div className="msg-meta">
                      <Bot size={12} />
                      <span>{m.driver || activeLabel}</span>
                      {m.duration_ms ? <span>· {(m.duration_ms / 1000).toFixed(1)}s</span> : null}
                      {m.resumed && (
                        <span className="msg-resumed" title="Resumed native CLI session (warm prompt cache)">
                          <Zap size={10} />
                        </span>
                      )}
                      {usageInfo && (
                        <span className="msg-usage" title={usageInfo.title}>
                          · {usageInfo.label}
                        </span>
                      )}
                      {metricsInfo && (
                        <span className="msg-usage msg-metrics" title={metricsInfo.title}>
                          · {metricsInfo.label}
                        </span>
                      )}
                      <span className="spacer" />
                      {m.checkpoint_id && onRestoreCheckpoint && (
                        <button
                          type="button"
                          className="msg-revert-btn"
                          disabled={chatBusy}
                          title="Revert project plan, zooms, and word cuts to right before this turn"
                          onClick={() => onRestoreCheckpoint(m.checkpoint_id!)}
                        >
                          <RotateCcw size={11} /> Revert
                        </button>
                      )}
                    </div>
                  );
                })()}
                {steps.length > 0 && (
                  <>
                    <button
                      type="button"
                      className="msg-steps-toggle"
                      aria-expanded={isExpanded}
                      onClick={() => setExpandedSteps((prev) => ({ ...prev, [i]: !prev[i] }))}
                    >
                      {isExpanded ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                      {errorCount > 0 ? <CircleAlert size={13} color="var(--danger)" /> : <CheckCircle2 size={13} color="var(--success)" />}
                      {steps.length} {steps.length === 1 ? "action" : "actions"}
                      {errorCount > 0 ? ` · ${errorCount} failed` : ""}
                    </button>
                    {isExpanded && (
                      <div className="step-list">
                        {steps.map((step) => (
                          <StepRow
                            key={step.id}
                            step={step}
                            apiBase={apiBase}
                            projectName={projectName}
                            onPreviewFile={onPreviewFile}
                            onRevealPath={onRevealPath}
                          />
                        ))}
                      </div>
                    )}
                  </>
                )}
                {m.role === "user"
                  ? (() => {
                      const { styles, body } = splitStyleDirective(m.text);
                      return (
                        <>
                          {styles && (
                            <span className="msg-style-badge">
                              <Palette size={12} /> {styles.includes(",") ? "One version per style:" : "Style:"} {styles}
                            </span>
                          )}
                          {body && <div className="msg-body">{body}</div>}
                        </>
                      );
                    })()
                  : m.text && (
                      <div className="msg-body">
                        <ChatMarkdown
                          text={m.text}
                          apiBase={apiBase}
                          projectName={projectName}
                          onPreviewFile={onPreviewFile}
                          onRevealPath={onRevealPath}
                        />
                      </div>
                    )}
                {m.role === "assistant" && m.metrics?.outputs?.length ? (
                  <RunOutputs
                    outputs={m.metrics.outputs}
                    onPreview={(path) => onPreviewFile?.(path)}
                    onOpen={(path) => onOpenPath?.(path)}
                    onReveal={(path) => onRevealPath?.(path)}
                    onCopyPath={(path) => onCopyPath?.(path)}
                  />
                ) : null}
              </div>
            );
          })
        )}

        {chatBusy && (() => {
          const toolStepCount = liveSteps.filter((s) => s.kind !== "note").length;
          return (
          <div className="run-card" role="status" aria-live="polite">
            <div className="run-head">
              <Loader2 size={14} className="spin" color="var(--accent)" />
              <strong>{activeLabel}</strong>
              <span>
                is working
                {toolStepCount > 0 ? ` · ${toolStepCount} ${toolStepCount === 1 ? "step" : "steps"}` : ""}
                {` · ${formatElapsedTimer(liveElapsedSec)}`}
              </span>
              <span className="spacer" />
              {onCancelAgent && (
                <button
                  type="button"
                  className={`btn sm ghost ${confirmStop ? "is-danger" : ""}`}
                  onClick={handleStopClick}
                  title={longStepRunning ? "A long step is still working. Click twice to stop it." : "Stop the director"}
                >
                  <Square size={11} fill="currentColor" /> {confirmStop ? "Stop anyway?" : "Stop"}
                </button>
              )}
            </div>
            <div className="step-list">
              {liveSteps.length === 0 ? (
                <StepRow live step={{ id: "connecting", label: liveStatus || "Starting up…", status: "running" }} />
              ) : (
                <>
                  {liveSteps.map((step) => (
                    <StepRow
                      key={step.id}
                      step={step}
                      live
                      nowMs={liveElapsedSec * 1000}
                      apiBase={apiBase}
                      projectName={projectName}
                      onPreviewFile={onPreviewFile}
                      onRevealPath={onRevealPath}
                    />
                  ))}
                  {!liveSteps.some((s) => s.status === "running") && liveStatus && (
                    <StepRow live step={{ id: "live-status", label: liveStatus, status: "running" }} />
                  )}
                </>
              )}
            </div>
          </div>
          );
        })()}
      </div>

      {!following && !isEmpty && (
        <div className="jump-latest">
          <button
            type="button"
            onClick={() => {
              setFollowing(true);
              toEnd();
            }}
          >
            <ArrowDown size={13} /> Jump to latest
          </button>
        </div>
      )}

      <form
        className="composer"
        onSubmit={(e) => {
          e.preventDefault();
          submitComposer();
        }}
      >
        <div className="composer-box">
          {queuedPrompts.length > 0 && (
            <div className="composer-queue">
              {queuedPrompts.map((q, idx) => (
                <div key={`${idx}-${q.slice(0, 16)}`} className="queue-item">
                  <Clock size={11} className="queue-icon" />
                  <span className="queue-tag">Queued</span>
                  <span className="queue-text" title={q}>{q}</span>
                  {onRemoveQueuedPrompt && (
                    <button
                      type="button"
                      className="chip-x"
                      aria-label="Remove queued message"
                      onClick={() => onRemoveQueuedPrompt(idx)}
                    >
                      <X size={11} />
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}
          {(directorPin || styleRecipe || attachedFiles.length > 0 || uploading) && (
            <div className="composer-attachments">
              {directorPin && (
                <span className="pin-context-chip" title="Attached stage/timeline target for your next instruction">
                  <Crosshair size={12} />
                  <span>
                    {directorPin.label} · {formatTimecode(directorPin.timeMs)}
                    {typeof directorPin.xPct === "number" && typeof directorPin.yPct === "number"
                      ? ` (${Math.round(directorPin.xPct)}%, ${Math.round(directorPin.yPct)}%)`
                      : ""}
                  </span>
                  {onClearDirectorPin && (
                    <button
                      type="button"
                      className="chip-x"
                      aria-label="Remove pinned target"
                      onClick={onClearDirectorPin}
                    >
                      <X size={11} />
                    </button>
                  )}
                </span>
              )}
              {styleRecipe && (
                <span className="insp-chip" style={{ height: 24 }} title="Used for every message in this project until you remove it">
                  <Palette size={12} />
                  Style: {styleRecipe.label}
                  <button
                    type="button"
                    className="chip-x"
                    aria-label={`Remove style ${styleRecipe.label}`}
                    onClick={() => setSelectedStyles([])}
                  >
                    <X size={11} />
                  </button>
                </span>
              )}
              {styleRecipe && !hasMaterial && !uploading && (
                <span className="field-hint" style={{ alignSelf: "center" }}>
                  Next: add your files (and a reference if you have one) or say what it's about, then send.
                </span>
              )}
              {uploading && <span className="badge"><Loader2 size={11} className="spin" /> Uploading…</span>}
              {attachedFiles.map(({ name: fname, role }) => (
                <span key={fname} className="insp-chip" style={{ height: 24 }}>
                  {role === "reference" ? <Clapperboard size={12} /> : <Paperclip size={12} />}
                  {fname}
                  <select
                    className="attach-role-select"
                    value={role}
                    aria-label={`What ${fname} is for`}
                    title="What this file is for"
                    onChange={(e) => changeAttachedRole(fname, e.target.value as MediaRole)}
                  >
                    {MEDIA_ROLES.map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.label}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="chip-x"
                    aria-label={`Remove ${fname}`}
                    onClick={() => setAttachedFiles((prev) => prev.filter((x) => x.name !== fname))}
                  >
                    <X size={11} />
                  </button>
                </span>
              ))}
            </div>
          )}
          <textarea
            ref={textareaRef}
            rows={1}
            placeholder={
              chatBusy
                ? "Working… press Enter to queue your next message"
                : "Ask for an edit, or drop files here"
            }
            value={chatInput}
            onChange={(e) => onChangeChatInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                submitComposer();
              }
            }}
          />
          <input
            ref={attachInputRef}
            type="file"
            multiple
            hidden
            accept="video/*,audio/*,image/*,.srt,.csv,.txt,.md"
            onChange={(e) => {
              if (e.target.files?.length) void handleFilesAdded(e.target.files);
              e.target.value = "";
            }}
          />
          <input
            ref={referenceInputRef}
            type="file"
            multiple
            hidden
            accept="video/*,image/*"
            onChange={(e) => {
              if (e.target.files?.length) void handleFilesAdded(e.target.files, "reference");
              e.target.value = "";
            }}
          />
          <div className="composer-bar">
            {onUploadFiles && (
              <button
                type="button"
                className="icon-btn sm"
                disabled={uploading}
                title="Attach files"
                aria-label="Attach files"
                onClick={() => attachInputRef.current?.click()}
              >
                <Paperclip size={15} />
              </button>
            )}
            {onUploadFiles && (
              <button
                type="button"
                className="icon-btn sm"
                disabled={uploading}
                title="Attach a reference: an edit you want this to look like. It's studied, never cut in"
                aria-label="Attach reference video"
                onClick={() => referenceInputRef.current?.click()}
              >
                <Clapperboard size={15} />
              </button>
            )}
            <Menu
              placement="up-left"
              width={250}
              trigger={({ toggle }) => (
                <button type="button" className="composer-pill" onClick={toggle} title="Choose the AI agent">
                  <span className={`status-dot ${active?.available && active?.signed_in !== false ? "ok" : "warn"}`} />
                  {activeLabel || "Choose agent"}
                  <ChevronDown size={13} />
                </button>
              )}
            >
              {(close) => (
                <>
                  <div className="menu-label">AI agent</div>
                  {agents.map((a) => (
                    <button
                      key={a.id}
                      type="button"
                      className="menu-item"
                      disabled={!a.available}
                      onClick={() => {
                        onChangeAgent(a.id);
                        close();
                      }}
                    >
                      <span
                        className={`status-dot ${
                          !a.available ? "off" : a.signed_in === false ? "warn" : "ok"
                        }`}
                      />
                      <span>
                        {a.label}
                        <span className="menu-sub">
                          {!a.available
                            ? "Not installed"
                            : a.signed_in === true
                              ? a.account_label
                                ? `Signed in · ${a.account_label}`
                                : "Signed in"
                              : a.signed_in === false
                                ? "Sign in needed (Settings → AI director)"
                                : a.auth_model ?? "Installed"}
                        </span>
                      </span>
                      {a.id === activeAgent && <Check size={14} className="menu-check" />}
                    </button>
                  ))}
                  {onOpenAiSettings && (
                    <>
                      <div className="menu-sep" />
                      <button
                        type="button"
                        className="menu-item"
                        onClick={() => {
                          close();
                          onOpenAiSettings();
                        }}
                      >
                        Manage agents…
                      </button>
                    </>
                  )}
                </>
              )}
            </Menu>
            {(availableModels.length > 0 || availableEfforts.length > 0) && (onChangeModel || onChangeEffort) && (
              <Menu
                placement="up-left"
                width={240}
                trigger={({ toggle }) => (
                  <button
                    type="button"
                    className={`composer-pill ${modelPillLabel ? "is-set" : ""}`}
                    onClick={toggle}
                    title="Choose model and reasoning effort"
                  >
                    <SlidersHorizontal size={13} />
                    {modelPillLabel || "Model"}
                    <ChevronDown size={13} />
                  </button>
                )}
              >
                {(close) => (
                  <>
                    {availableModels.length > 0 && onChangeModel && (
                      <>
                        <div className="menu-label menu-label-row">
                          Model
                          {onRefreshAgents && (
                            <button
                              type="button"
                              className="icon-btn sm"
                              aria-label="Check for new models"
                              title="Check for new models"
                              disabled={refreshingModels}
                              onClick={() => {
                                setRefreshingModels(true);
                                void onRefreshAgents().finally(() => setRefreshingModels(false));
                              }}
                            >
                              <RefreshCw size={12} className={refreshingModels ? "spin" : ""} />
                            </button>
                          )}
                        </div>
                        {active?.update_available && active.latest_version && onOpenAiSettings && (
                          <button
                            type="button"
                            className="menu-item"
                            onClick={() => {
                              close();
                              onOpenAiSettings();
                            }}
                          >
                            <Download size={14} color="var(--accent)" />
                            <span>
                              Update {active.label.replace(/\s+CLI$/i, "")}
                              <span className="menu-sub">Version {active.latest_version} may add newer models</span>
                            </span>
                          </button>
                        )}
                        <button
                          type="button"
                          className="menu-item"
                          onClick={() => {
                            onChangeModel("");
                            close();
                          }}
                        >
                          <span>Default</span>
                          {!selectedModel && <Check size={14} className="menu-check" />}
                        </button>
                        <div className="menu-scroll">
                        {listedModels.map((m) => (
                          <button
                            key={m.id}
                            type="button"
                            className="menu-item"
                            onClick={() => {
                              onChangeModel(m.id);
                              // Not every model takes every effort level.
                              if (selectedEffort && m.effort_levels && !m.effort_levels.includes(selectedEffort)) onChangeEffort?.("");
                              close();
                            }}
                          >
                            <span>
                              {m.label}
                              <span className="menu-sub">{m.id}</span>
                            </span>
                            {activeModelObj?.id === m.id && <Check size={14} className="menu-check" />}
                          </button>
                        ))}
                        {olderModels.length > 0 && !showOlderModels && (
                          <button type="button" className="menu-item" onClick={() => setShowOlderModels(true)}>
                            <span style={{ color: "var(--text-3)" }}>Older models ({olderModels.length})</span>
                            <ChevronDown size={13} className="menu-check" style={{ color: "var(--text-3)" }} />
                          </button>
                        )}
                        </div>
                      </>
                    )}
                    {availableEfforts.length > 0 && onChangeEffort && (
                      <>
                        <div className="menu-sep" />
                        <div className="menu-label">Reasoning effort</div>
                        <button
                          type="button"
                          className="menu-item"
                          onClick={() => {
                            onChangeEffort("");
                            close();
                          }}
                        >
                          <span>Default</span>
                          {!selectedEffort && <Check size={14} className="menu-check" />}
                        </button>
                        {availableEfforts.map((ef) => (
                          <button
                            key={ef}
                            type="button"
                            className="menu-item"
                            onClick={() => {
                              onChangeEffort(ef);
                              close();
                            }}
                          >
                            <span>{ef[0].toUpperCase() + ef.slice(1)}</span>
                            {selectedEffort === ef && <Check size={14} className="menu-check" />}
                          </button>
                        ))}
                      </>
                    )}
                  </>
                )}
              </Menu>
            )}
            {onTogglePermissionMode && (
              <button
                type="button"
                className="composer-pill"
                onClick={onTogglePermissionMode}
                title={
                  permissionMode === "full-access"
                    ? "Full access: edits and renders without asking. Click to require approval."
                    : "Ask first: asks before running commands. Click for full access."
                }
              >
                {permissionMode === "full-access" ? <ShieldCheck size={14} /> : <Shield size={14} />}
                {permissionMode === "full-access" ? "Full access" : "Ask first"}
              </button>
            )}
            <Menu
              placement="up-right"
              width={280}
              trigger={({ toggle }) => (
                <button
                  type="button"
                  className={`composer-pill ${styleRecipe || chosenStyles.length ? "is-set" : ""}`}
                  onClick={toggle}
                  title="Which style the director should use"
                >
                  <Palette size={14} />
                  {styleLabel}
                  <ChevronDown size={13} />
                </button>
              )}
            >
              {() => (
                <>
                  <div className="menu-label">Style</div>
                  <button type="button" className="menu-item" onClick={() => setSelectedStyles([])}>
                    <span>
                      Auto
                      <span className="menu-sub">The director picks, mixes or invents a look</span>
                    </span>
                    {!styleRecipe && chosenStyles.length === 0 && <Check size={14} className="menu-check" />}
                  </button>
                  <div className="menu-sep" />
                  <div className="menu-label">Pick one to use only that style, or several for one version each</div>
                  <div className="menu-scroll">
                    {styleOptions.map((st) => {
                      const on = selectedStyles.includes(st.id);
                      return (
                        <button
                          key={st.id}
                          type="button"
                          className="menu-item"
                          role="menuitemcheckbox"
                          aria-checked={on}
                          onClick={() =>
                            setSelectedStyles(on ? selectedStyles.filter((x) => x !== st.id) : [...selectedStyles, st.id])
                          }
                        >
                          <span className={`menu-checkbox ${on ? "on" : ""}`}>{on && <Check size={11} />}</span>
                          {st.name}
                        </button>
                      );
                    })}
                    {styleOptions.length === 0 && <div className="menu-label">Loading styles…</div>}
                  </div>
                </>
              )}
            </Menu>
            <span className="spacer" />
            <Menu
              placement="up-right"
              width={250}
              trigger={({ toggle }) => (
                <button type="button" className="icon-btn sm" onClick={toggle} title="Presets" aria-label="Presets" disabled={chatBusy}>
                  <Sparkles size={15} />
                </button>
              )}
            >
              {(close) => (
                <>
                  <div className="menu-label">Presets</div>
                  {PRESETS.map((p) => (
                    <button
                      key={p.label}
                      type="button"
                      className="menu-item"
                      onClick={() => {
                        close();
                        submit(p.prompt, p);
                      }}
                    >
                      {p.label}
                    </button>
                  ))}
                  {onOpenStyles && (
                    <>
                      <div className="menu-sep" />
                      <button
                        type="button"
                        className="menu-item"
                        onClick={() => {
                          close();
                          onOpenStyles();
                        }}
                      >
                        Browse all styles…
                      </button>
                    </>
                  )}
                </>
              )}
            </Menu>
            {chatBusy && onCancelAgent ? (
              <>
                {(chatInput.trim() || attachedFiles.length > 0) && onQueuePrompt && (
                  <button
                    type="submit"
                    className="send-btn queue"
                    title="Queue next message (Enter)"
                    aria-label="Queue next message"
                  >
                    <ArrowUp size={15} />
                  </button>
                )}
                <button type="button" className={`send-btn stop ${confirmStop ? "is-confirm" : ""}`} onClick={handleStopClick} title={confirmStop ? "Click again to stop" : "Stop"} aria-label={confirmStop ? "Click again to stop" : "Stop"}>
                  <Square size={12} fill="currentColor" />
                </button>
              </>
            ) : (
              <button
                type="submit"
                className="send-btn"
                disabled={!chatInput.trim() && attachedFiles.length === 0}
                title="Send (Enter)"
                aria-label="Send"
              >
                <ArrowUp size={16} />
              </button>
            )}
          </div>
        </div>
      </form>
    </div>
  );
};
