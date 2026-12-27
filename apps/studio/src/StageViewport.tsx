import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronLeft, ChevronRight, Columns2, Crosshair, History, Pause, Play, Plus, Sparkles, Volume2, VolumeX } from "lucide-react";
import { ComparePlayer, type CompareSource } from "./ComparePlayer";
import { Menu } from "./ui";
import { usePlayheadMs } from "./playheadStore";
import {
  formatTimecode,
  isAudioFilename,
  type BrollPlacement,
  type ColorGrade,
  type DirectorContextPin,
  type EditPlan,
  type EditPlanVersion,
  type RenderFile,
  type SlideAsset,
  type StageMode,
  type VisualEffectPlacement,
  type WordToken,
  type ZoomKeyframe,
} from "./types";

export type SelectedStageItem = {
  kind: "zoom" | "broll" | "overlay" | "sfx" | "fx";
  index: number;
};

type FrameFitMode = "fill" | "fit-blur" | "fit-dark";

type ExtendedEditPlan = EditPlan & {
  frame_scale?: number;
  frame_y?: number;
  frame_fit?: FrameFitMode;
};

interface StageViewportProps {
  stageMode: StageMode;
  onChangeStageMode: (mode: StageMode) => void;
  masterUrl: string;
  rawVideoUrl: string;
  sourceFilename: string;
  editPlan: EditPlan;
  zooms: ZoomKeyframe[];
  words: WordToken[];
  playheadMs?: number;
  videoDurationMs: number;
  planDirty: boolean;
  busy: boolean;
  busyLabel?: string;
  selectedZoomIndex: number | null;
  onSelectZoomIndex: (idx: number | null) => void;
  onTimeUpdateMs: (ms: number) => void;
  onDurationMs: (ms: number) => void;
  onRenderMaster: () => void;
  onUpdateFocusX: (focusX: number, commit?: boolean) => void;
  onAddZoomAtPoint: (cx: number, cy: number, startMs: number, scale: number) => void;
  onMoveZoomPoint: (idx: number, cx: number, cy: number, commit: boolean) => void;
  onUpdateZoomScale: (idx: number, scale: number) => void;
  onDeleteZoom: (idx: number) => void;
  onToggleWordCut: (wordId: string, cut: boolean) => void;
  onCutAllFillers: () => void;
  onTranscribe: () => void;
  seekTarget?: { ms: number; seq: number } | null;
  onSeekMs?: (ms: number) => void;
  onUpdateEditPlan?: (patch: Partial<EditPlan>, persist?: boolean) => void;
  selectedItem?: SelectedStageItem | null;
  onSelectItem?: (item: SelectedStageItem | null) => void;
  slides?: SlideAsset[];
  apiBase?: string;
  onOpenStyles?: () => void;
  versions?: EditPlanVersion[];
  renderFiles?: RenderFile[];
  onRestoreVersion?: (version: string) => void;
  onPinFrame?: (pin: DirectorContextPin) => void;
  activePin?: DirectorContextPin | null;
}

const PLAYBACK_RATES = [1, 1.25, 1.5, 2] as const;
const AUDIO_WAVE_BARS = 28;

interface SlideDeckGroup {
  key: string;
  deckId: string;
  kind: "slides" | "covers";
  images: SlideAsset[];
  contactSheets: SlideAsset[];
  pdfs: SlideAsset[];
  allCount: number;
}

function isWebcamClip(filename: string): boolean {
  const lower = filename.toLowerCase();
  return (
    lower.includes("webcam") ||
    lower.includes("camera") ||
    lower.includes("selfie") ||
    lower.includes("cam_")
  );
}

function formatSecShort(ms: number): string {
  const safe = Math.max(0, Number.isFinite(ms) ? ms : 0);
  return `${(safe / 1000).toFixed(1)}s`;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

interface PreparedZoomSegment {
  kf: ZoomKeyframe;
  s: number;
  e: number;
  ri: number;
  ro: number;
  sr: number;
  er: number;
  delta: number;
  cx: number;
  cy: number;
  linear: boolean;
}

interface EvaluatedCamera {
  cx: number;
  cy: number;
  scale: number;
  active: boolean;
}

/**
 * Mirrors Rust `crates/vh-core/src/zoom.rs` (`build_smooth_zoom_filter`) 1-to-1:
 * - Cosine S-curve ramp-in / hold / ramp-out per keyframe
 * - Adjacent keyframes (gap <= 250ms) symmetrically crossfade across their boundary
 * - Overlapping keyframes blend cleanly via normalized weights
 */
function prepareZoomSegments(zooms: ZoomKeyframe[]): PreparedZoomSegment[] {
  const sorted = zooms
    .filter((kf) => kf.end_ms > kf.start_ms)
    .slice()
    .sort((a, b) => a.start_ms - b.start_ms || a.end_ms - b.end_ms);

  const n = sorted.length;
  if (n === 0) return [];

  const sEff: number[] = new Array(n);
  const eEff: number[] = new Array(n);
  const rampIn: number[] = new Array(n);
  const rampOut: number[] = new Array(n);

  for (let i = 0; i < n; i++) {
    const s = sorted[i].start_ms / 1000;
    const e = sorted[i].end_ms / 1000;
    const defaultRamp = Math.max(0.08, Math.min(0.45, (e - s) / 3.0));
    sEff[i] = s;
    eEff[i] = e;
    rampIn[i] = defaultRamp;
    rampOut[i] = defaultRamp;
  }

  for (let i = 0; i < n - 1; i++) {
    const curEndMs = sorted[i].end_ms;
    const nextStartMs = sorted[i + 1].start_ms;
    if (nextStartMs <= curEndMs + 250 && nextStartMs + 50 >= curEndMs) {
      const s0 = sorted[i].start_ms / 1000;
      const e0 = curEndMs / 1000;
      const s1 = nextStartMs / 1000;
      const e1 = sorted[i + 1].end_ms / 1000;
      const mid = (e0 + s1) * 0.5;
      const dur0 = Math.max(0.2, e0 - s0);
      const dur1 = Math.max(0.2, e1 - s1);
      const halfBlend = Math.max(0.08, Math.min(0.35, dur0 * 0.3, dur1 * 0.3, mid));
      const fullBlend = 2.0 * halfBlend;

      eEff[i] = mid + halfBlend;
      rampOut[i] = fullBlend;
      sEff[i + 1] = Math.max(0.0, mid - halfBlend);
      rampIn[i + 1] = fullBlend;
    }
  }

  return sorted.map((kf, i) => {
    const s = sEff[i];
    const e = eEff[i];
    const ri = Math.max(0.05, rampIn[i]);
    const ro = Math.max(0.05, rampOut[i]);
    const sr = Math.min(e, s + ri);
    const er = Math.max(sr, e - ro);
    return {
      kf,
      s,
      e,
      ri,
      ro,
      sr,
      er,
      delta: Math.max(0.0, Math.min(2.5, kf.scale - 1.0)),
      cx: clamp(kf.cx, 0, 1),
      cy: clamp(kf.cy, 0, 1),
      linear: (kf.easing ?? "").toLowerCase() === "linear",
    };
  });
}

function evaluateZoomSegmentsAtMs(segments: PreparedZoomSegment[], ms: number): EvaluatedCamera {
  if (segments.length === 0) {
    return { cx: 0.5, cy: 0.5, scale: 1, active: false };
  }
  const t = Math.max(0, ms) / 1000;
  let zSum = 0;
  let cxNum = 0;
  let cyNum = 0;
  let wSum = 0;

  for (let i = 0; i < segments.length; i++) {
    const seg = segments[i];
    if (t < seg.s || t >= seg.e) continue;
    let pulse = 0;
    if (t < seg.sr) {
      pulse = seg.linear
        ? (t - seg.s) / seg.ri
        : 0.5 - 0.5 * Math.cos((Math.PI * (t - seg.s)) / seg.ri);
    } else if (t < seg.er) {
      pulse = 1;
    } else {
      pulse = seg.linear
        ? 1 - (t - seg.er) / seg.ro
        : 0.5 + 0.5 * Math.cos((Math.PI * (t - seg.er)) / seg.ro);
    }
    if (pulse <= 0) continue;
    zSum += seg.delta * pulse;
    cxNum += seg.cx * pulse;
    cyNum += seg.cy * pulse;
    wSum += pulse;
  }

  if (wSum <= 0.001) {
    return { cx: 0.5, cy: 0.5, scale: 1, active: false };
  }

  return {
    scale: 1 + zSum / Math.max(wSum, 1),
    cx: cxNum / wSum,
    cy: cyNum / wSum,
    active: true,
  };
}

function colorGradeToCssFilter(grade: ColorGrade | null): string {
  switch (grade) {
    case "cinematic":
      return "contrast(1.06) saturate(1.03)";
    case "moody":
      return "contrast(1.18) saturate(0.78) brightness(0.9) hue-rotate(-6deg)";
    case "vibrant":
      return "contrast(1.08) saturate(1.38) brightness(1.03)";
    case "warm":
      return "contrast(1.05) saturate(1.18) sepia(0.18) brightness(1.02)";
    case "teal-orange":
      return "contrast(1.1) saturate(1.15)";
    case "film":
      return "contrast(0.95) saturate(0.92) sepia(0.12) brightness(1.02)";
    case "faded":
      return "contrast(0.84) saturate(0.76) brightness(1.06)";
    case "noir":
      return "grayscale(1) contrast(1.2)";
    default:
      return "";
  }
}

interface EvaluatedFx {
  extraFilter: string;
  shakeX: number;
  shakeY: number;
  popScale: number;
  flashOpacity: number;
  vignetteOpacity: number;
  letterbox: boolean;
  filmGrain: boolean;
}

function evaluateVisualEffectsAtMs(effects: VisualEffectPlacement[], ms: number): EvaluatedFx {
  const filters: string[] = [];
  let shakeX = 0;
  let shakeY = 0;
  let popScale = 1;
  let flashOpacity = 0;
  let vignetteOpacity = 0;
  let letterbox = false;
  let filmGrain = false;

  for (let i = 0; i < effects.length; i++) {
    const fx = effects[i];
    const kind = (fx.kind || "").toLowerCase();
    const isAmbient =
      kind === "vignette" || kind === "letterbox" || kind === "film-grain" || kind === "grain";

    let dur = fx.duration_ms ?? 0;
    if (dur <= 0) {
      if (isAmbient) {
        dur = Number.POSITIVE_INFINITY;
      } else if (kind === "flash") {
        dur = 240;
      } else if (kind === "bw-punch" || kind === "bw" || kind === "grayscale") {
        dur = 650;
      } else if (kind === "shake" || kind === "camera-shake") {
        dur = 450;
      } else if (kind === "whip-zoom" || kind === "punch-cut" || kind === "zoom-punch") {
        dur = 320;
      } else if (kind === "light-leak") {
        dur = 700;
      } else if (kind === "blur-focus" || kind === "blur") {
        dur = 520;
      } else {
        dur = 400;
      }
    }

    if (ms < fx.at_ms || ms > fx.at_ms + dur) continue;
    const p = Number.isFinite(dur) ? clamp((ms - fx.at_ms) / Math.max(1, dur), 0, 1) : 0.5;

    if (kind === "flash") {
      const f = Math.pow(1 - p, 1.8);
      flashOpacity = Math.max(flashOpacity, f * 0.88);
      filters.push(`brightness(${(1 + f * 0.55).toFixed(3)})`);
    } else if (kind === "bw-punch" || kind === "bw" || kind === "grayscale") {
      filters.push("grayscale(1) contrast(1.18)");
    } else if (kind === "shake" || kind === "camera-shake") {
      const decay = 1 - p;
      shakeX += Math.sin(p * Math.PI * 10) * 7.5 * decay;
      shakeY += Math.cos(p * Math.PI * 8) * 5.0 * decay;
    } else if (kind === "whip-zoom" || kind === "zoom-punch") {
      popScale *= 1 + Math.sin(p * Math.PI) * 0.16;
    } else if (kind === "punch-cut") {
      popScale *= 1 + (1 - p) * 0.13;
    } else if (kind === "blur-focus" || kind === "blur") {
      const blurPx = Math.sin(p * Math.PI) * 5.2;
      if (blurPx > 0.15) filters.push(`blur(${blurPx.toFixed(2)}px)`);
    } else if (kind === "glitch") {
      // Jumps ten times a second, like the render; close enough to judge timing.
      const n = Math.abs(Math.sin(Math.floor(ms / 100) * 12.9898) * 4375.85) % 1;
      shakeX += (n - 0.5) * 16;
      filters.push("saturate(1.5) contrast(1.12) hue-rotate(12deg)");
    } else if (kind === "vhs") {
      filters.push("saturate(0.8) contrast(1.06) brightness(1.03) blur(0.6px)");
      filmGrain = true;
    } else if (kind === "glow") {
      filters.push("brightness(1.12) contrast(1.04)");
    } else if (kind === "light-leak") {
      filters.push(`sepia(${(Math.sin(p * Math.PI) * 0.45).toFixed(3)}) brightness(${(1 + Math.sin(p * Math.PI) * 0.2).toFixed(3)})`);
    } else if (kind === "vignette") {
      vignetteOpacity = Math.max(vignetteOpacity, 0.72);
    } else if (kind === "letterbox") {
      letterbox = true;
    } else if (kind === "film-grain" || kind === "grain") {
      filmGrain = true;
    }
  }

  return {
    extraFilter: filters.join(" "),
    shakeX,
    shakeY,
    popScale,
    flashOpacity,
    vignetteOpacity,
    letterbox,
    filmGrain,
  };
}

function resolveBrollUrl(file: string, rawVideoUrl: string): string {
  if (!file) return "";
  if (/^https?:\/\//i.test(file)) return file;
  let origin = "http://127.0.0.1:4747";
  let projectMediaBase = "";
  let rawDirBase = "";
  try {
    const parsed = new URL(rawVideoUrl);
    origin = parsed.origin;
    const rawIdx = parsed.pathname.indexOf("/raw/");
    if (rawIdx !== -1) {
      projectMediaBase = `${origin}${parsed.pathname.slice(0, rawIdx)}`;
      rawDirBase = `${origin}${parsed.pathname.slice(0, rawIdx + 4)}`;
    } else {
      const lastSlash = parsed.pathname.lastIndexOf("/");
      rawDirBase = `${origin}${parsed.pathname.slice(0, Math.max(0, lastSlash))}`;
      projectMediaBase = rawDirBase;
    }
  } catch {
    // Fallback to local engine origin
  }
  if (file.startsWith("/")) return `${origin}${file}`;
  if (file.includes("/") && projectMediaBase) {
    return `${projectMediaBase}/${file.replace(/^\/+/, "")}`;
  }
  return rawDirBase ? `${rawDirBase}/${encodeURIComponent(file)}` : file;
}

interface CaptionChunk {
  words: WordToken[];
  startMs: number;
  endMs: number;
}

function buildCaptionChunks(words: WordToken[], maxWordsPerChunk: number): CaptionChunk[] {
  const kept = words.filter((w) => !w.cut);
  const chunks: CaptionChunk[] = [];
  let cur: WordToken[] = [];

  for (let i = 0; i < kept.length; i++) {
    const w = kept[i];
    const prev = cur.length > 0 ? cur[cur.length - 1] : null;
    const bigGap = prev !== null && w.start_ms - prev.end_ms > 620;
    const prevEndsSentence = prev !== null && /[.!?]$/.test(prev.text.trim());

    if (cur.length > 0 && (cur.length >= maxWordsPerChunk || bigGap || prevEndsSentence)) {
      chunks.push({
        words: cur,
        startMs: cur[0].start_ms,
        endMs: cur[cur.length - 1].end_ms,
      });
      cur = [];
    }
    cur.push(w);
  }

  if (cur.length > 0) {
    chunks.push({
      words: cur,
      startMs: cur[0].start_ms,
      endMs: cur[cur.length - 1].end_ms,
    });
  }
  return chunks;
}

interface CanvasDragState {
  mode: "base" | "zoom";
  zoomIdx: number;
  zoomScale: number;
  startClientX: number;
  startClientY: number;
  bezelWidth: number;
  bezelHeight: number;
  startFocusX: number;
  startFrameY: number;
  startCx: number;
  startCy: number;
  scaledW: number;
  scaledH: number;
  moved: boolean;
  lastFocusX: number;
  lastFrameY: number;
  lastCx: number;
  lastCy: number;
}

export const StageViewport: React.FC<StageViewportProps> = ({
  stageMode,
  onChangeStageMode,
  masterUrl,
  rawVideoUrl,
  sourceFilename,
  editPlan,
  zooms,
  words,
  playheadMs: playheadMsProp,
  videoDurationMs,
  planDirty,
  busy,
  busyLabel,
  selectedZoomIndex,
  onSelectZoomIndex,
  onTimeUpdateMs,
  onDurationMs,
  onRenderMaster,
  onUpdateFocusX,
  onAddZoomAtPoint,
  onMoveZoomPoint,
  onUpdateZoomScale,
  onDeleteZoom,
  onToggleWordCut,
  onCutAllFillers,
  onTranscribe,
  seekTarget,
  onSeekMs,
  onUpdateEditPlan,
  selectedItem,
  onSelectItem,
  slides = [],
  apiBase = "http://127.0.0.1:4747",
  onOpenStyles,
  versions = [],
  renderFiles = [],
  onRestoreVersion,
  onPinFrame,
  activePin,
}) => {
  const videoRef = useRef<HTMLVideoElement>(null);
  const audioRef = useRef<HTMLAudioElement>(null);
  const blurVideoRef = useRef<HTMLVideoElement>(null);
  const brollVideoRef = useRef<HTMLVideoElement>(null);
  const bezelRef = useRef<HTMLDivElement>(null);
  const scrubTrackRef = useRef<HTMLDivElement>(null);

  // Slides & Covers Viewer state
  const [selectedDeckKey, setSelectedDeckKey] = useState<string>("");
  const [slideIndex, setSlideIndex] = useState<number>(0);
  const [deckViewMode, setDeckViewMode] = useState<"slides" | "sheet" | "pdf">("slides");
  const [slideVersion] = useState<number>(() => Date.now());

  // Seek / scrub synchronization guards (prevents stale timeupdate snap-back loops)
  const seekingUntilRef = useRef<number>(0);
  const isScrubbingRef = useRef<boolean>(false);
  const lastSeekSeqRef = useRef<number | null>(null);
  const pendingSeekMsRef = useRef<number | null>(null);
  const wasPlayingBeforeScrubRef = useRef<boolean>(false);
  const canvasDragRef = useRef<CanvasDragState | null>(null);

  const [playing, setPlaying] = useState(false);
  const [muted, setMuted] = useState(false);
  const [playbackRate, setPlaybackRate] = useState<number>(1);
  const [naturalAspect, setNaturalAspect] = useState<number>(16 / 9);
  const [localDurationMs, setLocalDurationMs] = useState<number>(0);
  const [bezelHovered, setBezelHovered] = useState(false);
  const [isDraggingCanvas, setIsDraggingCanvas] = useState(false);
  const [pinMode, setPinMode] = useState(false);
  const [compareOpen, setCompareOpen] = useState(false);

  const compareSources: CompareSource[] = useMemo(() => {
    const out: CompareSource[] = [];
    const seen = new Set<string>();
    const addSrc = (id: string, label: string, url: string) => {
      if (!url || seen.has(url)) return;
      seen.add(url);
      out.push({ id, label, url });
    };
    for (const rf of renderFiles) {
      if (!/\.(mp4|mov|webm)$/i.test(rf.name)) continue;
      const fullUrl = rf.url.startsWith("http") ? rf.url : `${apiBase}${rf.url}`;
      addSrc(`render:${rf.name}`, rf.name, fullUrl);
    }
    if (masterUrl && !seen.has(masterUrl)) {
      addSrc("master", "Latest render", masterUrl);
    }
    if (rawVideoUrl && !isAudioFilename(sourceFilename)) {
      addSrc("raw", `Raw (${sourceFilename || "source"})`, rawVideoUrl);
    }
    return out;
  }, [renderFiles, apiBase, masterUrl, rawVideoUrl, sourceFilename]);
  const canCompare = compareSources.length >= 2 && !isAudioFilename(sourceFilename);

  // Press 'C' (like huashu-motion) to toggle Point-at-Frame Pin mode without touching the mouse
  useEffect(() => {
    if (!onPinFrame) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || (e.target as HTMLElement | null)?.isContentEditable) {
        return;
      }
      if (e.key === "c" || e.key === "C") {
        e.preventDefault();
        setPinMode((v) => !v);
      } else if (e.key === "Escape") {
        setPinMode(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onPinFrame]);

  // Local fallback values for optional EditPlan frame fields if parent hasn't wired onUpdateEditPlan
  const [localFrameScale, setLocalFrameScale] = useState<number>(1.0);
  const [localFrameY, setLocalFrameY] = useState<number>(0.5);
  const [localFrameFit, setLocalFrameFit] = useState<FrameFitMode>("fill");

  // Default to playing the finished rendered video whenever a fresh render exists (no confusing empty audio orb!)
  const [preferBakedMp4, setPreferBakedMp4] = useState(true);

  // High-frequency 60fps local clock for buttery live compositor transforms/FX/captions
  const storePlayheadMs = usePlayheadMs();
  const playheadMs = playheadMsProp ?? storePlayheadMs;
  const [liveClockMs, setLiveClockMs] = useState<number>(playheadMs);

  // Transport scrubber UI state
  const [scrubMs, setScrubMs] = useState<number | null>(null);
  const [scrubHover, setScrubHover] = useState<{ pct: number; ms: number } | null>(null);
  const [busyElapsedSec, setBusyElapsedSec] = useState<number>(0);

  useEffect(() => {
    if (!busy) {
      setBusyElapsedSec(0);
      return;
    }
    const startedAt = Date.now();
    setBusyElapsedSec(0);
    const id = window.setInterval(() => {
      setBusyElapsedSec(Math.floor((Date.now() - startedAt) / 1000));
    }, 1000);
    return () => window.clearInterval(id);
  }, [busy, busyLabel]);

  const extPlan = editPlan as ExtendedEditPlan;
  const frameScale = clamp(extPlan.frame_scale ?? localFrameScale, 0.45, 2.2);
  const frameY = clamp(extPlan.frame_y ?? localFrameY, 0, 1);
  const rawFit = extPlan.frame_fit ?? localFrameFit;
  const frameFit: FrameFitMode =
    rawFit === "fit-blur" || rawFit === "fit-dark" ? rawFit : "fill";

  const patchPlan = useCallback(
    (patch: Partial<ExtendedEditPlan>, persist = true) => {
      if (patch.frame_scale !== undefined) setLocalFrameScale(patch.frame_scale);
      if (patch.frame_y !== undefined) setLocalFrameY(patch.frame_y);
      if (patch.frame_fit !== undefined) setLocalFrameFit(patch.frame_fit);
      if (onUpdateEditPlan) {
        onUpdateEditPlan(patch as Partial<EditPlan>, persist);
      } else if (patch.focus_x !== undefined) {
        onUpdateFocusX(patch.focus_x, persist);
      }
    },
    [onUpdateEditPlan, onUpdateFocusX]
  );


  // Unified selection: prefer `selectedItem` when passed, else fall back to `selectedZoomIndex`
  const effectiveSelectedZoomIdx =
    selectedItem !== undefined
      ? selectedItem?.kind === "zoom"
        ? selectedItem.index
        : null
      : selectedZoomIndex;

  const selectedZoom =
    effectiveSelectedZoomIdx !== null &&
    effectiveSelectedZoomIdx >= 0 &&
    effectiveSelectedZoomIdx < zooms.length
      ? zooms[effectiveSelectedZoomIdx]
      : null;

  const orderedZooms = useMemo(
    () =>
      zooms
        .map((kf, idx) => ({ kf, idx }))
        .sort((a, b) => a.kf.start_ms - b.kf.start_ms),
    [zooms]
  );

  const selectedZoomOrderNum = useMemo(() => {
    if (effectiveSelectedZoomIdx === null) return 0;
    const pos = orderedZooms.findIndex((z) => z.idx === effectiveSelectedZoomIdx);
    return pos >= 0 ? pos + 1 : effectiveSelectedZoomIdx + 1;
  }, [orderedZooms, effectiveSelectedZoomIdx]);

  const clearSelection = useCallback(() => {
    onSelectZoomIndex(null);
    onSelectItem?.(null);
  }, [onSelectZoomIndex, onSelectItem]);

  // Treat "reframe" cleanly as Live Canvas with transform frame highlighted!
  const isReframeHighlight = stageMode === "reframe";
  // Keep the last render on screen after an edit. The live canvas can't draw rendered scenes or
  // overlays (and is only an audio orb for voiceover projects), so switching to it looked like the
  // video vanished. Stale renders get a "Render changes" pill instead.
  const canViewBaked = Boolean(masterUrl);
  const showingBakedMp4 = canViewBaked && preferBakedMp4 && !isReframeHighlight;
  const isLiveComposite = !showingBakedMp4;
  const activeVideoSrc = showingBakedMp4 ? masterUrl : rawVideoUrl || masterUrl;
  const isAudioOnly =
    !showingBakedMp4 &&
    Boolean(activeVideoSrc) &&
    (isAudioFilename(activeVideoSrc) || isAudioFilename(sourceFilename));

  const getMediaEl = useCallback((): HTMLMediaElement | null => {
    return isAudioOnly ? audioRef.current : videoRef.current;
  }, [isAudioOnly]);

  // Group slide & cover assets by deck folder (slides/<deck_id>/... or covers/<deck_id>/...)
  const slideDecks = useMemo<SlideDeckGroup[]>(() => {
    const byKey = new Map<string, SlideAsset[]>();
    for (const item of slides) {
      const key = `${item.kind}/${item.deckId}`;
      const list = byKey.get(key) ?? [];
      list.push(item);
      byKey.set(key, list);
    }
    const groups: SlideDeckGroup[] = [];
    for (const [key, items] of byKey.entries()) {
      const sorted = items.slice().sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
      const pdfs = sorted.filter((x) => x.isPdf);
      const contactSheets = sorted.filter((x) => !x.isPdf && x.isContactSheet);
      const nonSheetImages = sorted.filter((x) => !x.isPdf && !x.isContactSheet);
      const images = nonSheetImages.length > 0 ? nonSheetImages : contactSheets;
      const first = sorted[0];
      groups.push({
        key,
        deckId: first.deckId,
        kind: first.kind,
        images,
        contactSheets,
        pdfs,
        allCount: images.length || sorted.length,
      });
    }
    groups.sort((a, b) => a.key.localeCompare(b.key));
    return groups;
  }, [slides]);

  const activeDeck = useMemo<SlideDeckGroup | null>(() => {
    if (slideDecks.length === 0) return null;
    return slideDecks.find((d) => d.key === selectedDeckKey) ?? slideDecks[0];
  }, [slideDecks, selectedDeckKey]);

  useEffect(() => {
    if (!activeDeck) {
      if (slideIndex !== 0) setSlideIndex(0);
      return;
    }
    if (selectedDeckKey !== activeDeck.key) {
      setSelectedDeckKey(activeDeck.key);
      setSlideIndex(0);
      setDeckViewMode("slides");
    } else if (slideIndex >= activeDeck.images.length && activeDeck.images.length > 0) {
      setSlideIndex(activeDeck.images.length - 1);
    }
  }, [activeDeck, selectedDeckKey, slideIndex]);

  const resolveAssetFullUrl = useCallback(
    (u: string) => {
      if (!u) return "";
      if (/^https?:\/\//i.test(u)) return u;
      return `${apiBase}${u.startsWith("/") ? u : `/${u}`}`;
    },
    [apiBase]
  );

  // Keyboard Left/Right navigation inside Slides & Covers view
  useEffect(() => {
    if (stageMode !== "slides" || !activeDeck || deckViewMode !== "slides") return;
    const total = activeDeck.images.length;
    if (total <= 1) return;
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        e.stopPropagation();
        setSlideIndex((i) => (i > 0 ? i - 1 : total - 1));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        e.stopPropagation();
        setSlideIndex((i) => (i + 1 < total ? i + 1 : 0));
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [stageMode, activeDeck, deckViewMode]);

  const effectiveDurationMs = Math.max(videoDurationMs, localDurationMs, 0);
  const effectivePlayheadMs = scrubMs ?? (playing ? liveClockMs : playheadMs);

  // Keep liveClockMs synchronized when paused or externally updated
  useEffect(() => {
    if (!playing && scrubMs === null) {
      setLiveClockMs(playheadMs);
    }
  }, [playheadMs, playing, scrubMs]);

  const clampMs = useCallback(
    (ms: number) => {
      const safe = Number.isFinite(ms) ? ms : 0;
      if (effectiveDurationMs > 0) {
        return Math.max(0, Math.min(effectiveDurationMs, Math.round(safe)));
      }
      return Math.max(0, Math.round(safe));
    },
    [effectiveDurationMs]
  );

  const syncBlurVideoToMs = useCallback(
    (targetSec: number, shouldPlay: boolean) => {
      const bv = blurVideoRef.current;
      if (!bv) return;
      if (bv.readyState >= 1) {
        const drift = Math.abs(bv.currentTime - targetSec);
        if (!shouldPlay || isScrubbingRef.current || drift > 0.14) {
          try {
            bv.currentTime = targetSec;
          } catch {
            // Ignore seek before ready
          }
        }
      }
      bv.playbackRate = playbackRate;
      if (shouldPlay && !isScrubbingRef.current) {
        if (bv.paused) bv.play().catch(() => {});
      } else if (!bv.paused) {
        bv.pause();
      }
    },
    [playbackRate]
  );

  // Apply seek to video element with 250ms stale-timeupdate suppression window
  const applyVideoSeek = useCallback(
    (targetMs: number, notifyParent: boolean) => {
      const clamped = clampMs(targetMs);
      seekingUntilRef.current = performance.now() + 250;
      pendingSeekMsRef.current = clamped;
      setLiveClockMs(clamped);

      const v = getMediaEl();
      if (v && v.readyState >= 1) {
        const diff = Math.abs(v.currentTime * 1000 - clamped);
        if (diff > 12) {
          try {
            v.currentTime = clamped / 1000;
          } catch {
            // Retain pendingSeekMsRef for loadedmetadata
          }
        }
        pendingSeekMsRef.current = null;
      }

      if (!isAudioOnly) {
        syncBlurVideoToMs(clamped / 1000, Boolean(v && !v.paused));
      }

      if (notifyParent) {
        if (onSeekMs) {
          onSeekMs(clamped);
        } else {
          onTimeUpdateMs(clamped);
        }
      }
    },
    [clampMs, getMediaEl, isAudioOnly, onSeekMs, onTimeUpdateMs, syncBlurVideoToMs]
  );

  // Preserve current timestamp when switching between Live Canvas and Baked MP4
  useEffect(() => {
    setPlaying(false);
    setLocalDurationMs(0);
    if (effectivePlayheadMs > 0) {
      pendingSeekMsRef.current = effectivePlayheadMs;
      seekingUntilRef.current = performance.now() + 300;
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeVideoSrc]);

  // Keep playbackRate synced across main, audio, blur backdrop, and B-roll media
  useEffect(() => {
    const v = getMediaEl();
    if (v) v.playbackRate = playbackRate;
    const bl = blurVideoRef.current;
    if (bl) bl.playbackRate = playbackRate;
    const bv = brollVideoRef.current;
    if (bv) bv.playbackRate = playbackRate;
  }, [playbackRate, activeVideoSrc, getMediaEl]);

  // Sync blurred backdrop video when toggling fit-blur or play state
  useEffect(() => {
    if (!isLiveComposite || isAudioOnly || frameFit !== "fit-blur" || !activeVideoSrc) return;
    syncBlurVideoToMs(effectivePlayheadMs / 1000, playing);
  }, [isLiveComposite, isAudioOnly, frameFit, activeVideoSrc, effectivePlayheadMs, playing, syncBlurVideoToMs]);

  // Primary external seek path: seq-tracked seekTarget
  useEffect(() => {
    if (!seekTarget) return;
    if (lastSeekSeqRef.current === seekTarget.seq) return;
    lastSeekSeqRef.current = seekTarget.seq;
    applyVideoSeek(seekTarget.ms, false);
  }, [seekTarget, applyVideoSeek]);

  // Safe fallback for callers that do not pass seekTarget
  useEffect(() => {
    if (seekTarget !== undefined) return;
    if (isScrubbingRef.current) return;
    if (performance.now() <= seekingUntilRef.current) return;
    const v = getMediaEl();
    if (!v || !Number.isFinite(playheadMs)) return;
    const diff = Math.abs(v.currentTime * 1000 - playheadMs);
    if (diff > 200) {
      applyVideoSeek(playheadMs, false);
    }
  }, [playheadMs, seekTarget, applyVideoSeek, getMediaEl]);

  // Skip cut words during live playback
  const findCutSkipTarget = useCallback(
    (ms: number): number | null => {
      if (!isLiveComposite) return null;
      if (!editPlan.trim_cuts && stageMode !== "transcript") return null;
      const hitIdx = words.findIndex((w) => w.cut && ms >= w.start_ms && ms < w.end_ms - 35);
      if (hitIdx === -1) return null;
      let jumpEnd = words[hitIdx].end_ms;
      for (let i = hitIdx + 1; i < words.length; i++) {
        if (words[i].cut && words[i].start_ms <= jumpEnd + 140) {
          jumpEnd = Math.max(jumpEnd, words[i].end_ms);
        } else {
          break;
        }
      }
      return jumpEnd + 20;
    },
    [isLiveComposite, editPlan.trim_cuts, stageMode, words]
  );

  // TRUE 60fps requestAnimationFrame compositor loop while playing
  useEffect(() => {
    if (!playing) return;
    let rafId = 0;
    let lastParentEmit = 0;

    const tick = (now: number) => {
      const v = getMediaEl();
      if (
        v &&
        !v.paused &&
        !v.seeking &&
        !isScrubbingRef.current &&
        performance.now() > seekingUntilRef.current
      ) {
        const ms = v.currentTime * 1000;
        const skipTarget = findCutSkipTarget(ms);
        if (skipTarget !== null) {
          seekingUntilRef.current = performance.now() + 220;
          try {
            v.currentTime = skipTarget / 1000;
          } catch {
            // Ignore seek failure
          }
          if (!isAudioOnly) syncBlurVideoToMs(skipTarget / 1000, true);
          setLiveClockMs(skipTarget);
          onTimeUpdateMs(skipTarget);
          lastParentEmit = now;
        } else {
          setLiveClockMs(ms);
          if (now - lastParentEmit >= 48) {
            lastParentEmit = now;
            onTimeUpdateMs(Math.round(ms));
          }
        }
      }
      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [playing, findCutSkipTarget, getMediaEl, isAudioOnly, onTimeUpdateMs, syncBlurVideoToMs]);

  // Keyboard Space / K to play/pause, Escape to deselect
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (stageMode === "slides") return;
      if (e.code === "Space" || e.key.toLowerCase() === "k") {
        const v = getMediaEl();
        if (!v || !activeVideoSrc) return;
        e.preventDefault();
        if (v.paused) v.play().catch(() => {});
        else v.pause();
      } else if (e.key === "Escape" && effectiveSelectedZoomIdx !== null) {
        clearSelection();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeVideoSrc, effectiveSelectedZoomIdx, clearSelection, getMediaEl, stageMode]);

  const togglePlay = useCallback(() => {
    const v = getMediaEl();
    if (!v || !activeVideoSrc) return;
    if (v.paused) {
      v.playbackRate = playbackRate;
      v.play().catch(() => {});
    } else {
      v.pause();
    }
  }, [activeVideoSrc, getMediaEl, playbackRate]);

  const stepByMs = (deltaMs: number) => {
    if (!activeVideoSrc) return;
    applyVideoSeek(effectivePlayheadMs + deltaMs, true);
  };

  const cyclePlaybackRate = () => {
    const idx = PLAYBACK_RATES.indexOf(playbackRate as (typeof PLAYBACK_RATES)[number]);
    const next = PLAYBACK_RATES[(idx + 1) % PLAYBACK_RATES.length];
    setPlaybackRate(next);
  };

  const handleTimeUpdate = () => {
    const v = getMediaEl();
    if (!v) return;
    if (isScrubbingRef.current || performance.now() <= seekingUntilRef.current || v.seeking) {
      return;
    }
    const ms = Math.round(v.currentTime * 1000);
    if (!v.paused) {
      const skipTarget = findCutSkipTarget(ms);
      if (skipTarget !== null) {
        seekingUntilRef.current = performance.now() + 220;
        v.currentTime = skipTarget / 1000;
        if (!isAudioOnly) syncBlurVideoToMs(skipTarget / 1000, true);
        setLiveClockMs(skipTarget);
        onTimeUpdateMs(skipTarget);
        return;
      }
    }
    setLiveClockMs(ms);
    onTimeUpdateMs(ms);
  };

  const handleLoadedMetadata = (e: React.SyntheticEvent<HTMLMediaElement>) => {
    const v = e.currentTarget;
    if (
      v instanceof HTMLVideoElement &&
      v.videoWidth > 0 &&
      v.videoHeight > 0 &&
      isLiveComposite
    ) {
      setNaturalAspect(v.videoWidth / v.videoHeight);
    }
    if (v.duration > 0 && Number.isFinite(v.duration)) {
      const durMs = Math.round(v.duration * 1000);
      setLocalDurationMs(durMs);
      onDurationMs(durMs);
    }
    v.playbackRate = playbackRate;
    const pending = pendingSeekMsRef.current;
    if (pending !== null && pending > 0) {
      const maxMs = v.duration > 0 && Number.isFinite(v.duration) ? v.duration * 1000 : pending;
      const clamped = Math.max(0, Math.min(maxMs, pending));
      seekingUntilRef.current = performance.now() + 250;
      try {
        v.currentTime = clamped / 1000;
      } catch {
        // Ignore if not yet seekable
      }
      if (!isAudioOnly) syncBlurVideoToMs(clamped / 1000, false);
      pendingSeekMsRef.current = null;
    }
  };

  // Transport Scrub Bar Pointer Handlers
  const computeScrubAtClientX = (clientX: number): { pct: number; ms: number } | null => {
    const track = scrubTrackRef.current;
    if (!track) return null;
    const rect = track.getBoundingClientRect();
    if (rect.width <= 0) return null;
    const ratio = clamp((clientX - rect.left) / rect.width, 0, 1);
    const dur = effectiveDurationMs > 0 ? effectiveDurationMs : 0;
    return {
      pct: ratio * 100,
      ms: Math.round(ratio * dur),
    };
  };

  const handleScrubPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!activeVideoSrc || effectiveDurationMs <= 0) return;
    e.preventDefault();
    e.stopPropagation();
    const hit = computeScrubAtClientX(e.clientX);
    if (!hit) return;

    const v = getMediaEl();
    wasPlayingBeforeScrubRef.current = Boolean(v && !v.paused);
    if (v && !v.paused) v.pause();

    isScrubbingRef.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
    setScrubMs(hit.ms);
    setScrubHover(hit);
    applyVideoSeek(hit.ms, true);
  };

  const handleScrubPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!activeVideoSrc || effectiveDurationMs <= 0) return;
    const hit = computeScrubAtClientX(e.clientX);
    if (!hit) return;
    setScrubHover(hit);
    if (!isScrubbingRef.current) return;
    e.preventDefault();
    setScrubMs(hit.ms);
    applyVideoSeek(hit.ms, true);
  };

  const finishScrub = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!isScrubbingRef.current) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    const hit = computeScrubAtClientX(e.clientX);
    const finalMs = hit ? hit.ms : scrubMs ?? effectivePlayheadMs;
    applyVideoSeek(finalMs, true);
    isScrubbingRef.current = false;
    setScrubMs(null);

    const media = getMediaEl();
    if (wasPlayingBeforeScrubRef.current && media) {
      wasPlayingBeforeScrubRef.current = false;
      media.play().catch(() => {});
    }
  };

  // Precompute Rust-matching zoom segments once whenever keyframes change
  const zoomSegments = useMemo(() => prepareZoomSegments(zooms), [zooms]);

  const rawCamera = useMemo(
    () => evaluateZoomSegmentsAtMs(zoomSegments, effectivePlayheadMs),
    [zoomSegments, effectivePlayheadMs]
  );

  // If user is actively dragging a selected zoom block while paused right at its edge,
  // preview that zoom block at its full target scale so dragging feels immediate & 1:1.
  const liveCamera: EvaluatedCamera = useMemo(() => {
    if (!isLiveComposite) {
      return { cx: 0.5, cy: 0.5, scale: 1, active: false };
    }
    if (
      selectedZoom &&
      !playing &&
      effectivePlayheadMs >= selectedZoom.start_ms - 80 &&
      effectivePlayheadMs <= selectedZoom.end_ms + 80
    ) {
      return {
        cx: clamp(selectedZoom.cx, 0, 1),
        cy: clamp(selectedZoom.cy, 0, 1),
        scale: clamp(selectedZoom.scale, 1, 2.5),
        active: selectedZoom.scale > 1.005,
      };
    }
    if (!editPlan.apply_zooms) {
      return { cx: 0.5, cy: 0.5, scale: 1, active: false };
    }
    return rawCamera;
  }, [isLiveComposite, selectedZoom, playing, effectivePlayheadMs, editPlan.apply_zooms, rawCamera]);

  // Evaluate real-time Color Grade & Timed Visual FX
  const baseGradeFilter = useMemo(
    () => colorGradeToCssFilter(editPlan.color_grade),
    [editPlan.color_grade]
  );

  const liveFx = useMemo(
    () => (isLiveComposite ? evaluateVisualEffectsAtMs(editPlan.effects, effectivePlayheadMs) : null),
    [isLiveComposite, editPlan.effects, effectivePlayheadMs]
  );

  const combinedVideoFilter = useMemo(() => {
    if (!isLiveComposite) return undefined;
    const parts = [baseGradeFilter, liveFx?.extraFilter ?? ""].filter(Boolean);
    return parts.length > 0 ? parts.join(" ") : undefined;
  }, [isLiveComposite, baseGradeFilter, liveFx]);

  // Real-time B-Roll lookup & secondary video synchronization
  const activeBroll: BrollPlacement | null = useMemo(() => {
    if (!isLiveComposite || editPlan.broll_clips.length === 0) return null;
    return (
      editPlan.broll_clips.find(
        (b) => effectivePlayheadMs >= b.start_ms && effectivePlayheadMs <= b.end_ms
      ) ?? null
    );
  }, [isLiveComposite, editPlan.broll_clips, effectivePlayheadMs]);

  const activeBrollUrl = useMemo(
    () => (activeBroll ? resolveBrollUrl(activeBroll.file, rawVideoUrl) : ""),
    [activeBroll, rawVideoUrl]
  );

  useEffect(() => {
    const bv = brollVideoRef.current;
    if (!bv || !activeBroll || !activeBrollUrl) return;
    const targetSec = Math.max(0, (effectivePlayheadMs - activeBroll.start_ms) / 1000);
    const wrappedTarget =
      bv.duration > 0 && Number.isFinite(bv.duration) ? targetSec % bv.duration : targetSec;

    if (bv.readyState >= 1) {
      const drift = Math.abs(bv.currentTime - wrappedTarget);
      if (!playing || isScrubbingRef.current || drift > 0.22) {
        try {
          bv.currentTime = wrappedTarget;
        } catch {
          // Ignore seek before ready
        }
      }
    }
    bv.playbackRate = playbackRate;
    if (playing && !isScrubbingRef.current) {
      if (bv.paused) bv.play().catch(() => {});
    } else if (!bv.paused) {
      bv.pause();
    }
  }, [activeBroll, activeBrollUrl, effectivePlayheadMs, playing, playbackRate]);

  // Real-time CapCut Captions chunking & active word lookup
  const isPortrait = editPlan.aspect_ratio === "9:16";
  const brollLayout = activeBroll ? activeBroll.layout || "fullscreen" : null;

  const captionChunks = useMemo(
    () => buildCaptionChunks(words, isPortrait ? 4 : 6),
    [words, isPortrait]
  );

  const activeCaptionChunk = useMemo(() => {
    if (!isLiveComposite || !editPlan.burn_subtitles || captionChunks.length === 0) return null;
    return (
      captionChunks.find(
        (c) => effectivePlayheadMs >= c.startMs - 40 && effectivePlayheadMs <= c.endMs + 140
      ) ?? null
    );
  }, [isLiveComposite, editPlan.burn_subtitles, captionChunks, effectivePlayheadMs]);

  // Exact screen-space geometry for foreground video inside the bezel (supports Fill, Blur, Dark + Zoom Out!)
  // Putting scaleX(-1) strictly on the inner <video> means left/top positioning & mouse drag are NEVER inverted!
  const frameGeom = useMemo(() => {
    const canvasAspect = isPortrait ? 9 / 16 : 16 / 9;
    const vidAspect = Math.max(0.25, Math.min(4, naturalAspect || 16 / 9));

    // When A-roll is shrunk into Split-Bottom or PiP Corner, keep it cleanly filled for that sub-box aspect
    const isSubLayout = brollLayout === "split-top" || brollLayout === "pip-corner" || brollLayout === "before-after";
    const boxAspect =
      brollLayout === "before-after"
        ? isPortrait
          ? canvasAspect / 0.5
          : canvasAspect * 0.5
        : brollLayout === "split-top"
        ? canvasAspect / 0.46
        : brollLayout === "pip-corner"
          ? isPortrait
            ? (canvasAspect * 0.34) / 0.29
            : (canvasAspect * 0.24) / 0.36
          : canvasAspect;

    const ratio = vidAspect / boxAspect;
    const effectiveFit: FrameFitMode = isSubLayout ? "fill" : frameFit;
    const effectiveScale = isSubLayout ? 1.0 : frameScale;

    let baseW: number;
    let baseH: number;
    if (effectiveFit === "fill") {
      if (ratio >= 1) {
        baseW = ratio * 100;
        baseH = 100;
      } else {
        baseW = 100;
        baseH = (1 / ratio) * 100;
      }
    } else {
      // "fit-blur" or "fit-dark": 100% scale fits the ENTIRE raw video inside the bezel with zero crop!
      if (ratio >= 1) {
        baseW = 100;
        baseH = (1 / ratio) * 100;
      } else {
        baseW = ratio * 100;
        baseH = 100;
      }
    }

    const scaledW = baseW * effectiveScale;
    const scaledH = baseH * effectiveScale;
    const leftPct = (100 - scaledW) * clamp(editPlan.focus_x, 0, 1);
    const topPct = (100 - scaledH) * frameY;

    return {
      scaledW,
      scaledH,
      leftPct,
      topPct,
      isLetterboxed: !isSubLayout && (scaledW < 99.6 || scaledH < 99.6),
    };
  }, [isPortrait, naturalAspect, brollLayout, frameFit, frameScale, editPlan.focus_x, frameY]);

  // Live Edit 60fps camera pan/zoom + FX shake/punch transform
  const liveEditCameraStyle = useMemo<React.CSSProperties>(() => {
    if (!isLiveComposite) {
      return { width: "100%", height: "100%" };
    }
    const totalScale = liveCamera.scale * (liveFx?.popScale ?? 1);
    const sx = liveFx?.shakeX ?? 0;
    const sy = liveFx?.shakeY ?? 0;
    const hasTransform = totalScale > 1.0005 || Math.abs(sx) > 0.05 || Math.abs(sy) > 0.05;
    return {
      width: "100%",
      height: "100%",
      transformOrigin: `${(liveCamera.cx * 100).toFixed(3)}% ${(liveCamera.cy * 100).toFixed(3)}%`,
      transform: hasTransform
        ? `translate3d(${sx.toFixed(2)}px, ${sy.toFixed(2)}px, 0) scale(${totalScale.toFixed(4)})`
        : "none",
      filter: combinedVideoFilter,
      willChange: "transform, filter",
    };
  }, [isLiveComposite, liveCamera, liveFx, combinedVideoFilter]);

  // Direct Manipulation on the Live Canvas:
  // - Drag moves base video (focus_x, frame_y) OR aims the selected Zoom block's (cx, cy)
  // - Click (< 4px move) toggles Play/Pause
  const handleCanvasPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!activeVideoSrc) return;
    if ((e.target as HTMLElement).closest("button, input, a")) return;

    // Point-at-the-Frame ("C") mode: works on BOTH Live Preview and Rendered MP4!
    if (pinMode && onPinFrame) {
      const bezel = bezelRef.current;
      if (bezel) {
        const rect = bezel.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0) {
          e.preventDefault();
          const xPct = clamp(((e.clientX - rect.left) / rect.width) * 100, 0, 100);
          const yPct = clamp(((e.clientY - rect.top) / rect.height) * 100, 0, 100);
          const media = getMediaEl();
          if (media && !media.paused) media.pause();
          const activeOverlay = editPlan.motion_overlays.find(
            (o) => effectivePlayheadMs >= o.start_ms && effectivePlayheadMs <= o.end_ms
          );
          const hitFile = activeBroll?.file || activeOverlay?.clip_path || (showingBakedMp4 ? "rendered_video" : sourceFilename);
          const shortName = hitFile ? hitFile.split(/[\\/]/).pop() || hitFile : "Frame";
          onPinFrame({
            id: `frame-${Date.now()}`,
            kind: "frame",
            timeMs: Math.round(effectivePlayheadMs),
            xPct,
            yPct,
            label: `Frame (${shortName.replace(/\.(mp4|mov|wav|mp3)$/i, "")})`,
            file: hitFile,
            detail: showingBakedMp4 ? "rendered master" : "live preview",
          });
          setPinMode(false);
          return;
        }
      }
    }

    if (!isLiveComposite || isAudioOnly) {
      togglePlay();
      return;
    }

    const bezel = bezelRef.current;
    if (!bezel) return;
    const rect = bezel.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;

    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);

    const editingZoom = selectedZoom !== null && effectiveSelectedZoomIdx !== null;
    if (editingZoom && selectedZoom) {
      // If playhead isn't inside this zoom block yet, jump to its hold midpoint so user sees what they're aiming
      if (effectivePlayheadMs < selectedZoom.start_ms || effectivePlayheadMs > selectedZoom.end_ms) {
        const midMs = Math.round(
          selectedZoom.start_ms + Math.min(480, Math.max(120, (selectedZoom.end_ms - selectedZoom.start_ms) * 0.45))
        );
        applyVideoSeek(midMs, true);
      }
    }

    canvasDragRef.current = {
      mode: editingZoom ? "zoom" : "base",
      zoomIdx: effectiveSelectedZoomIdx ?? -1,
      zoomScale: selectedZoom?.scale ?? 1.35,
      startClientX: e.clientX,
      startClientY: e.clientY,
      bezelWidth: rect.width,
      bezelHeight: rect.height,
      startFocusX: clamp(editPlan.focus_x, 0, 1),
      startFrameY: frameY,
      startCx: selectedZoom ? clamp(selectedZoom.cx, 0, 1) : 0.5,
      startCy: selectedZoom ? clamp(selectedZoom.cy, 0, 1) : 0.5,
      scaledW: frameGeom.scaledW,
      scaledH: frameGeom.scaledH,
      moved: false,
      lastFocusX: clamp(editPlan.focus_x, 0, 1),
      lastFrameY: frameY,
      lastCx: selectedZoom ? clamp(selectedZoom.cx, 0, 1) : 0.5,
      lastCy: selectedZoom ? clamp(selectedZoom.cy, 0, 1) : 0.5,
    };
  };

  const handleCanvasPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = canvasDragRef.current;
    if (!drag) return;
    const dx = e.clientX - drag.startClientX;
    const dy = e.clientY - drag.startClientY;
    if (!drag.moved && Math.hypot(dx, dy) > 4) {
      drag.moved = true;
      setIsDraggingCanvas(true);
    }
    if (!drag.moved) return;
    e.preventDefault();

    if (drag.mode === "zoom" && drag.zoomIdx >= 0) {
      // Under scale(S) at transform-origin(cx, cy), moving the image RIGHT (+dx) decreases cx!
      const sensitivity = Math.max(0.32, drag.zoomScale - 1.0);
      const nextCx = Number(
        clamp(drag.startCx - dx / (drag.bezelWidth * sensitivity), 0.05, 0.95).toFixed(3)
      );
      const nextCy = Number(
        clamp(drag.startCy - dy / (drag.bezelHeight * sensitivity), 0.05, 0.95).toFixed(3)
      );
      drag.lastCx = nextCx;
      drag.lastCy = nextCy;
      onMoveZoomPoint(drag.zoomIdx, nextCx, nextCy, false);
      return;
    }

    // Base video pan in screen space (dragging right ALWAYS moves video right, even when hflip is on!)
    const dxPct = (dx / drag.bezelWidth) * 100;
    const dyPct = (dy / drag.bezelHeight) * 100;
    const slackX = 100 - drag.scaledW;
    const slackY = 100 - drag.scaledH;

    let nextFocusX = drag.startFocusX;
    if (Math.abs(slackX) > 1.0) {
      nextFocusX = Number(clamp(drag.startFocusX + dxPct / slackX, 0, 1).toFixed(3));
    }

    let nextFrameY = drag.startFrameY;
    if (Math.abs(slackY) > 1.0) {
      nextFrameY = Number(clamp(drag.startFrameY + dyPct / slackY, 0, 1).toFixed(3));
    }

    drag.lastFocusX = nextFocusX;
    drag.lastFrameY = nextFrameY;

    if (onUpdateEditPlan) {
      patchPlan({ focus_x: nextFocusX, frame_y: nextFrameY }, false);
    } else {
      onUpdateFocusX(nextFocusX, false);
    }
  };

  const finishCanvasDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = canvasDragRef.current;
    if (!drag) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    canvasDragRef.current = null;
    setIsDraggingCanvas(false);

    if (!drag.moved) {
      togglePlay();
      return;
    }

    if (drag.mode === "zoom" && drag.zoomIdx >= 0) {
      onMoveZoomPoint(drag.zoomIdx, drag.lastCx, drag.lastCy, true);
    } else if (onUpdateEditPlan) {
      patchPlan({ focus_x: drag.lastFocusX, frame_y: drag.lastFrameY }, true);
    } else {
      onUpdateFocusX(drag.lastFocusX, true);
    }
  };

  const handleQuickAddZoom = () => {
    if (!activeVideoSrc) return;
    const defaultScale = isWebcamClip(sourceFilename) ? 1.3 : 1.5;
    onAddZoomAtPoint(0.5, 0.44, effectivePlayheadMs, defaultScale);
  };

  const handleResetBaseFrame = () => {
    patchPlan({ frame_scale: 1.0, focus_x: 0.5, frame_y: 0.5 }, true);
  };

  const cutCount = useMemo(() => words.filter((w) => w.cut).length, [words]);
  const fillerCount = useMemo(() => words.filter((w) => w.is_filler && !w.cut).length, [words]);

  const progressPct =
    effectiveDurationMs > 0
      ? clamp((effectivePlayheadMs / effectiveDurationMs) * 100, 0, 100)
      : 0;

  // Visible transform box bounds for CapCut corner handles
  const showTransformFrame =
    isLiveComposite &&
    !isAudioOnly &&
    Boolean(activeVideoSrc) &&
    (bezelHovered || isDraggingCanvas || selectedZoom !== null || isReframeHighlight);

  const transformBoxStyle = useMemo<React.CSSProperties>(() => {
    if (selectedZoom) {
      return { inset: "3px" };
    }
    const left = clamp(frameGeom.leftPct, 0, 96);
    const top = clamp(frameGeom.topPct, 0, 96);
    const rightEdge = clamp(frameGeom.leftPct + frameGeom.scaledW, 4, 100);
    const bottomEdge = clamp(frameGeom.topPct + frameGeom.scaledH, 4, 100);
    return {
      left: `${left.toFixed(2)}%`,
      top: `${top.toFixed(2)}%`,
      width: `${Math.max(4, rightEdge - left).toFixed(2)}%`,
      height: `${Math.max(4, bottomEdge - top).toFixed(2)}%`,
    };
  }, [selectedZoom, frameGeom]);

  const isLiveTabActive = stageMode === "rendered" || stageMode === "reframe";
  const activeSlideItem =
    activeDeck && activeDeck.images.length > 0
      ? activeDeck.images[Math.min(slideIndex, activeDeck.images.length - 1)]
      : null;
  const activeSheetItem = activeDeck?.contactSheets[0] ?? null;
  const activePdfItem = activeDeck?.pdfs[0] ?? null;

  return (
    <div className="stage-shell">
      {/* CLEAN STAGE HEADER ABOVE VIEWPORT */}
      <div className="stage-topbar">
        <div className="stage-mode-switcher" role="tablist" aria-label="Stage view mode">
          <button
            role="tab"
            aria-selected={isLiveTabActive}
            className={`stage-seg-btn ${isLiveTabActive ? "active" : ""}`}
            onClick={() => {
              onChangeStageMode("rendered");
              if (canViewBaked) setPreferBakedMp4(true);
            }}
          >
            <span
              className={`stage-seg-dot ${
                activeVideoSrc ? (showingBakedMp4 ? "ok" : planDirty ? "warn" : "live") : ""
              }`}
            />
            Video
          </button>
          <button
            role="tab"
            aria-selected={stageMode === "transcript"}
            className={`stage-seg-btn ${stageMode === "transcript" ? "active" : ""}`}
            onClick={() => onChangeStageMode("transcript")}
          >
            Transcript
            {cutCount > 0 && <span className="stage-seg-badge danger">{cutCount}</span>}
          </button>
        </div>

        <div className="stage-topbar-actions">
          {showingBakedMp4 && planDirty && (
            <button
              type="button"
              className="stage-stale-pill"
              onClick={onRenderMaster}
              title="You've changed the edit since this video was rendered. Render to see it."
            >
              <span className="stage-seg-dot warn" />
              Changes not rendered · Render
            </button>
          )}
          {onPinFrame && stageMode !== "slides" && Boolean(activeVideoSrc) && (
            <button
              type="button"
              className={`stage-pin-btn ${pinMode ? "active" : ""}`}
              onClick={() => setPinMode((v) => !v)}
              title="Point at any spot on the frame to direct an exact AI change (Shortcut: C)"
            >
              <Crosshair size={13} />
              {pinMode ? "Click frame…" : "Pin frame"}
            </button>
          )}
          {versions.length > 0 && onRestoreVersion && (
            <Menu
              placement="down-right"
              width={240}
              trigger={({ toggle }) => (
                <button
                  type="button"
                  className="stage-ver-btn"
                  onClick={toggle}
                  title="Switch or restore earlier edit plan versions"
                >
                  <History size={13} />
                  {versions[0]?.version || "v1"}
                  <ChevronDown size={12} />
                </button>
              )}
            >
              {(close) => (
                <>
                  <div className="menu-label">Edit versions ({versions.length})</div>
                  {versions.slice(0, 12).map((v) => (
                    <button
                      key={v.version}
                      type="button"
                      className="menu-item"
                      onClick={() => {
                        onRestoreVersion(v.version);
                        close();
                      }}
                    >
                      <span>
                        <strong>{v.version}</strong>
                        {v.note ? ` · ${v.note}` : ""}
                        <span className="menu-sub">
                          {v.broll_clips} clips · {v.sfx_cues} SFX
                          {typeof v.zooms === "number" && v.zooms > 0 ? ` · ${v.zooms} zooms` : ""}
                          {typeof v.overlays === "number" && v.overlays > 0 ? ` · ${v.overlays} overlays` : ""}
                          {typeof v.music_volume === "number" ? ` · music ${Math.round(v.music_volume * 100)}%` : ""}
                        </span>
                      </span>
                    </button>
                  ))}
                </>
              )}
            </Menu>
          )}
          {canCompare && stageMode !== "slides" && (
            <button
              type="button"
              className={`stage-pin-btn ${compareOpen ? "active" : ""}`}
              onClick={() => setCompareOpen((v) => !v)}
              title="Before / After A/B comparison across renders or raw footage"
            >
              <Columns2 size={13} />
              Compare A/B
            </button>
          )}
          {canViewBaked && !isAudioFilename(sourceFilename) && stageMode !== "slides" && (
            <button
              type="button"
              className={`stage-baked-pill ${showingBakedMp4 ? "active" : ""}`}
              onClick={() => {
                if (stageMode === "reframe") onChangeStageMode("rendered");
                setPreferBakedMp4((v) => !v);
              }}
              title={
                showingBakedMp4
                  ? "Switch to live editable framing canvas"
                  : "Back to the latest rendered video"
              }
            >
              <span className="stage-baked-dot" />
              {showingBakedMp4 ? "Reframe live" : "Rendered"}
            </button>
          )}
        </div>
      </div>

      {/* MAIN STAGE BODY: COMPARE A/B, SLIDES & COVERS, OR VIDEO/AUDIO STAGE */}
      <div className="stage-body">
        {compareOpen && canCompare ? (
          <ComparePlayer
            sources={compareSources}
            aspectRatio={editPlan.aspect_ratio || "9:16"}
            onClose={() => setCompareOpen(false)}
          />
        ) : stageMode === "slides" ? (
          <div className="slides-stage">
            {slideDecks.length === 0 || !activeDeck ? (
              <div className="slides-empty-card">
                <div className="slides-empty-icon" aria-hidden="true">
                  ▤
                </div>
                <div className="stage-empty-title">No slides yet</div>
                <p className="muted" style={{ margin: 0, maxWidth: 420, fontSize: 13 }}>
                  Ask the director for a carousel, a TikTok slideshow or thumbnail options. Finished
                  slides show up here to flip through.
                </p>
                {onOpenStyles && (
                  <button
                    type="button"
                    className="primary"
                    style={{ marginTop: 6 }}
                    onClick={onOpenStyles}
                  >
                    <Sparkles size={14} /> Browse styles
                  </button>
                )}
              </div>
            ) : (
              <>
                {/* Deck Selector + Contact Sheet / PDF Quick Switcher */}
                <div className="slides-toolbar">
                  <div className="slides-deck-pills">
                    {slideDecks.map((dk) => {
                      const isCur = dk.key === activeDeck.key;
                      return (
                        <button
                          key={dk.key}
                          type="button"
                          className={`slides-deck-pill ${isCur ? "active" : ""}`}
                          onClick={() => {
                            setSelectedDeckKey(dk.key);
                            setSlideIndex(0);
                            setDeckViewMode("slides");
                          }}
                        >
                          <span className={`slides-kind-tag ${dk.kind}`}>
                            {dk.kind === "covers" ? "Covers" : "Deck"}
                          </span>
                          <span>{dk.deckId}</span>
                          <span className="slides-deck-count">{dk.allCount}</span>
                        </button>
                      );
                    })}
                  </div>

                  <div className="slides-quick-actions">
                    <button
                      type="button"
                      className={`slides-view-btn ${deckViewMode === "slides" ? "active" : ""}`}
                      onClick={() => setDeckViewMode("slides")}
                    >
                      Slides ({activeDeck.images.length})
                    </button>
                    {activeSheetItem && (
                      <button
                        type="button"
                        className={`slides-view-btn ${deckViewMode === "sheet" ? "active" : ""}`}
                        onClick={() => setDeckViewMode("sheet")}
                      >
                        Contact Sheet
                      </button>
                    )}
                    {activePdfItem && (
                      <button
                        type="button"
                        className={`slides-view-btn ${deckViewMode === "pdf" ? "active" : ""}`}
                        onClick={() => setDeckViewMode("pdf")}
                      >
                        PDF Preview
                      </button>
                    )}
                  </div>
                </div>

                {/* Large Crisp Slide / Contact Sheet / PDF Stage */}
                <div className="slides-viewer-main">
                  {deckViewMode === "pdf" && activePdfItem ? (
                    <div className="slides-pdf-wrap">
                      <iframe
                        title={activePdfItem.name}
                        src={`${resolveAssetFullUrl(activePdfItem.url)}#toolbar=1`}
                        className="slides-pdf-frame"
                      />
                    </div>
                  ) : deckViewMode === "sheet" && activeSheetItem ? (
                    <div className="slides-image-frame">
                      <img
                        src={`${resolveAssetFullUrl(activeSheetItem.url)}?v=${slideVersion}`}
                        alt={activeSheetItem.name}
                        className="slides-main-img"
                      />
                      <div className="slides-caption-pill">{activeSheetItem.name}</div>
                    </div>
                  ) : activeSlideItem ? (
                    <div className="slides-image-frame">
                      {activeDeck.images.length > 1 && (
                        <button
                          type="button"
                          className="slides-nav-btn prev"
                          onClick={() =>
                            setSlideIndex((i) =>
                              i > 0 ? i - 1 : activeDeck.images.length - 1
                            )
                          }
                          title="Previous slide (←)"
                          aria-label="Previous slide"
                        >
                          ←
                        </button>
                      )}

                      <img
                        key={activeSlideItem.path}
                        src={`${resolveAssetFullUrl(activeSlideItem.url)}?v=${slideVersion}`}
                        alt={`${activeDeck.deckId} — ${activeSlideItem.name}`}
                        className="slides-main-img"
                      />

                      {activeDeck.images.length > 1 && (
                        <button
                          type="button"
                          className="slides-nav-btn next"
                          onClick={() =>
                            setSlideIndex((i) =>
                              i + 1 < activeDeck.images.length ? i + 1 : 0
                            )
                          }
                          title="Next slide (→)"
                          aria-label="Next slide"
                        >
                          →
                        </button>
                      )}

                      <div className="slides-caption-pill">
                        <span className="slides-index-num">
                          {Math.min(slideIndex + 1, activeDeck.images.length)} /{" "}
                          {activeDeck.images.length}
                        </span>
                        <span className="slides-file-sep">·</span>
                        <span>{activeSlideItem.name}</span>
                      </div>
                    </div>
                  ) : (
                    <div className="muted">No image slides found in this folder.</div>
                  )}
                </div>

                {/* Bottom Controls + Thumbnail Filmstrip */}
                {activeDeck.images.length > 0 && (
                  <div className="slides-filmstrip-bar">
                    <div className="slides-controls-mini">
                      <button
                        type="button"
                        className="slides-step-btn"
                        disabled={activeDeck.images.length <= 1}
                        onClick={() => {
                          setDeckViewMode("slides");
                          setSlideIndex((i) =>
                            i > 0 ? i - 1 : activeDeck.images.length - 1
                          );
                        }}
                      >
                        ← Prev
                      </button>
                      <span className="slides-counter">
                        {Math.min(slideIndex + 1, activeDeck.images.length)} /{" "}
                        {activeDeck.images.length}
                      </span>
                      <button
                        type="button"
                        className="slides-step-btn"
                        disabled={activeDeck.images.length <= 1}
                        onClick={() => {
                          setDeckViewMode("slides");
                          setSlideIndex((i) =>
                            i + 1 < activeDeck.images.length ? i + 1 : 0
                          );
                        }}
                      >
                        Next →
                      </button>
                    </div>

                    <div className="slides-filmstrip" role="listbox" aria-label="Deck slides">
                      {activeDeck.images.map((img, idx) => {
                        const active = deckViewMode === "slides" && idx === slideIndex;
                        return (
                          <button
                            key={img.path}
                            type="button"
                            role="option"
                            aria-selected={active}
                            className={`slides-thumb-btn ${active ? "active" : ""}`}
                            onClick={() => {
                              setDeckViewMode("slides");
                              setSlideIndex(idx);
                            }}
                            title={img.name}
                          >
                            <img
                              src={`${resolveAssetFullUrl(img.url)}?v=${slideVersion}`}
                              alt={img.name}
                              loading="lazy"
                            />
                            <span className="slides-thumb-num">{idx + 1}</span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </>
            )}
          </div>
        ) : (
          <>
            {stageMode === "transcript" && (
          <aside className="transcript-drawer">
            <div className="td-header">
              <div>
                <div className="td-title">Transcript Cuts</div>
                <div className="td-sub">
                  {words.length} words &middot; {cutCount} cut
                </div>
              </div>
              <div className="gap-sm">
                {fillerCount > 0 && (
                  <button className="td-mini-btn warn" onClick={onCutAllFillers}>
                    Cut {fillerCount} Fillers
                  </button>
                )}
                <button
                  className="td-mini-btn"
                  disabled={busy || !sourceFilename}
                  onClick={onTranscribe}
                >
                  {words.length ? "Re-scan" : "Transcribe"}
                </button>
              </div>
            </div>

            <div className="td-hint">
              Click a word to cut or restore. Shift+click to seek. Amber marks fillers.
            </div>

            <div className="td-words">
              {words.length === 0 ? (
                <div className="td-empty">
                  <p className="muted">No word transcript yet for this clip.</p>
                  <button
                    className="primary"
                    disabled={busy || !sourceFilename}
                    onClick={onTranscribe}
                  >
                    {busy ? "Transcribing..." : "Transcribe (Parakeet)"}
                  </button>
                </div>
              ) : (
                <div className="td-word-flow">
                  {words.map((w) => {
                    const speaking =
                      effectivePlayheadMs >= w.start_ms && effectivePlayheadMs <= w.end_ms + 60;
                    return (
                      <button
                        key={w.id}
                        type="button"
                        className={`td-word ${w.is_filler ? "filler" : ""} ${w.cut ? "cut" : ""} ${
                          speaking ? "speaking" : ""
                        }`}
                        title={`${formatTimecode(w.start_ms)} — Click to ${
                          w.cut ? "restore" : "cut"
                        } (Shift+click to seek)`}
                        onClick={(e) => {
                          if (e.shiftKey) {
                            applyVideoSeek(w.start_ms, true);
                            return;
                          }
                          onToggleWordCut(w.id, !w.cut);
                        }}
                      >
                        {w.text}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </aside>
        )}

        {/* SINGLE UNIFIED 60FPS CAPCUT / CAMTASIA WYSIWYG CANVAS */}
        <div className="stage-canvas-area">
          <div className="bezel-stage-wrap">
            <div
              ref={bezelRef}
              className={`video-bezel ${isPortrait ? "portrait" : "landscape"} ${
                brollLayout ? `broll-layout-${brollLayout}` : ""
              } ${isDraggingCanvas ? "is-dragging" : ""} ${
                selectedZoom ? "zoom-selected-ring" : ""
              } ${pinMode ? "pin-mode-active" : ""}`}
              onPointerEnter={() => setBezelHovered(true)}
              onPointerLeave={() => {
                if (!canvasDragRef.current) setBezelHovered(false);
              }}
              onPointerDown={handleCanvasPointerDown}
              onPointerMove={handleCanvasPointerMove}
              onPointerUp={finishCanvasDrag}
              onPointerCancel={finishCanvasDrag}
            >
              {activeVideoSrc ? (
                isAudioOnly ? (
                  <>
                    <audio
                      ref={audioRef}
                      key={`stage-audio-${activeVideoSrc}`}
                      src={activeVideoSrc}
                      muted={muted}
                      onPlay={() => setPlaying(true)}
                      onPause={() => setPlaying(false)}
                      onTimeUpdate={handleTimeUpdate}
                      onLoadedMetadata={handleLoadedMetadata}
                    />

                    {/* SLEEK FACELESS STUDIO WAVEFORM & LIVE CAPTION PREVIEW STAGE */}
                    <div className={`faceless-audio-stage ${playing ? "is-playing" : ""}`}>
                      <div className="faceless-audio-orb" aria-hidden="true">
                        <span className="faceless-audio-ring" />
                        <span className="faceless-audio-mic">🎙</span>
                      </div>

                      <div className="faceless-audio-wave" aria-hidden="true">
                        {Array.from({ length: AUDIO_WAVE_BARS }).map((_, idx) => {
                          const phase = (effectivePlayheadMs / 160 + idx * 0.65) % (Math.PI * 2);
                          const centerEnv =
                            1 - Math.abs(idx - (AUDIO_WAVE_BARS - 1) / 2) / (AUDIO_WAVE_BARS * 0.56);
                          const h = playing
                            ? Math.round(18 + centerEnv * (36 + Math.abs(Math.sin(phase)) * 44))
                            : Math.round(14 + centerEnv * 26);
                          return (
                            <span
                              key={idx}
                              className="faceless-wave-bar"
                              style={{ height: `${h}%` }}
                            />
                          );
                        })}
                      </div>

                      <div className="faceless-audio-meta">
                        <div className="faceless-audio-title">Faceless Audio Studio</div>
                        <div className="faceless-audio-file" title={sourceFilename}>
                          {sourceFilename || "Voice Track"}
                        </div>
                        <div className="faceless-audio-hint">
                          Click to {playing ? "pause" : "play"} · Mix a visual style to generate
                          motion graphics over your voice
                        </div>
                      </div>
                    </div>

                    {/* LIVE CAPTION PREVIEW OVER AUDIO STAGE */}
                    {activeCaptionChunk && (
                      <div
                        className={`live-caption-stage preset-${editPlan.caption_style}`}
                        aria-live="off"
                      >
                        <div className={`live-caption-line preset-${editPlan.caption_style}`}>
                          {activeCaptionChunk.words.map((w) => {
                            const isCurrent =
                              effectivePlayheadMs >= w.start_ms - 25 &&
                              effectivePlayheadMs <= w.end_ms + 75;
                            const isSpoken = effectivePlayheadMs > w.end_ms + 75;
                            return (
                              <span
                                key={w.id}
                                className={`live-cap-word ${isCurrent ? "active" : ""} ${
                                  isSpoken ? "spoken" : ""
                                }`}
                              >
                                {w.text}
                              </span>
                            );
                          })}
                        </div>
                      </div>
                    )}

                    <div className="bezel-hud-bar">
                      <span className="bezel-live-badge live">
                        <span className="bezel-live-dot" />
                        Faceless Audio · {editPlan.aspect_ratio}
                      </span>
                    </div>
                  </>
                ) : (
                <>
                  {/* B-ROLL FULLSCREEN / PIP-BACKGROUND / SPLIT-TOP LAYER */}
                  {isLiveComposite && activeBroll && activeBrollUrl && brollLayout !== "card-top" && (
                    <div className={`live-broll-layer layout-${brollLayout} ${isPortrait ? "stacked" : "side"}`}>
                      <video
                        ref={brollVideoRef}
                        key={`broll-${activeBrollUrl}`}
                        src={activeBrollUrl}
                        muted
                        playsInline
                        loop
                        style={{
                          width: "100%",
                          height: "100%",
                          display: "block",
                          objectFit: "cover",
                          filter: combinedVideoFilter,
                        }}
                      />
                      {brollLayout === "split-top" && <div className="live-split-divider" />}
                    </div>
                  )}

                  {/* PRIMARY A-ROLL LAYER (supports Fill, Blur Backdrop, Dark Studio & 60fps Zoom/Pan!) */}
                  <div
                    className={`live-aroll-layer fit-${frameFit} ${
                      isLiveComposite && brollLayout === "split-top"
                        ? "in-split-bottom"
                        : isLiveComposite && brollLayout === "before-after"
                          ? `in-before-half ${isPortrait ? "stacked" : "side"}`
                        : isLiveComposite && brollLayout === "pip-corner"
                          ? "in-pip-corner"
                          : isLiveComposite && brollLayout === "fullscreen"
                            ? "behind-broll"
                            : "full"
                    }`}
                  >
                    {/* BLURRED STUDIO BACKDROP LAYER (CapCut Blur Fit) */}
                    {isLiveComposite && frameFit === "fit-blur" && brollLayout !== "split-top" && brollLayout !== "pip-corner" && (
                      <div className="live-blur-backdrop" aria-hidden="true">
                        <video
                          ref={blurVideoRef}
                          key={`blur-${activeVideoSrc}`}
                          src={activeVideoSrc}
                          muted
                          playsInline
                          onLoadedMetadata={() =>
                            syncBlurVideoToMs(effectivePlayheadMs / 1000, playing)
                          }
                          className="live-blur-video"
                          style={{
                            transform: `scale(1.14)${editPlan.flip_horizontal ? " scaleX(-1)" : ""}`,
                            filter: combinedVideoFilter
                              ? `blur(24px) brightness(0.46) saturate(1.18) ${combinedVideoFilter}`
                              : "blur(24px) brightness(0.46) saturate(1.18)",
                          }}
                        />
                        <div className="live-blur-scrim" />
                      </div>
                    )}

                    {/* CAMERA ZOOM / SHAKE / COLOR-GRADE COMPOSITOR STAGE */}
                    <div className="live-camera-stage" style={liveEditCameraStyle}>
                      {showingBakedMp4 ? (
                        <video
                          ref={videoRef}
                          key={`stage-baked-${activeVideoSrc}`}
                          src={activeVideoSrc}
                          muted={muted}
                          playsInline
                          onPlay={() => setPlaying(true)}
                          onPause={() => setPlaying(false)}
                          onTimeUpdate={handleTimeUpdate}
                          onLoadedMetadata={handleLoadedMetadata}
                          style={{
                            width: "100%",
                            height: "100%",
                            display: "block",
                            objectFit: "contain",
                            background: "#000",
                          }}
                        />
                      ) : (
                        <div
                          className={`live-frame-box ${
                            frameGeom.isLetterboxed && frameFit === "fit-blur"
                              ? "has-backdrop-shadow"
                              : ""
                          }`}
                          style={{
                            left: `${frameGeom.leftPct.toFixed(3)}%`,
                            top: `${frameGeom.topPct.toFixed(3)}%`,
                            width: `${frameGeom.scaledW.toFixed(3)}%`,
                            height: `${frameGeom.scaledH.toFixed(3)}%`,
                          }}
                        >
                          <video
                            ref={videoRef}
                            key={`stage-live-${activeVideoSrc}`}
                            src={activeVideoSrc}
                            muted={muted}
                            playsInline
                            onPlay={() => setPlaying(true)}
                            onPause={() => setPlaying(false)}
                            onTimeUpdate={handleTimeUpdate}
                            onLoadedMetadata={handleLoadedMetadata}
                            style={{
                              width: "100%",
                              height: "100%",
                              display: "block",
                              objectFit: "cover",
                              transform: editPlan.flip_horizontal ? "scaleX(-1)" : undefined,
                            }}
                          />
                        </div>
                      )}
                    </div>
                  </div>

                  {/* B-ROLL FLOATING CARD-TOP OVERLAY */}
                  {isLiveComposite && activeBroll && activeBrollUrl && brollLayout === "card-top" && (
                    <div className="live-broll-card-top">
                      <video
                        ref={brollVideoRef}
                        key={`broll-card-${activeBrollUrl}`}
                        src={activeBrollUrl}
                        muted
                        playsInline
                        loop
                        style={{
                          width: "100%",
                          height: "100%",
                          display: "block",
                          objectFit: "cover",
                          filter: combinedVideoFilter,
                        }}
                      />
                    </div>
                  )}

                  {/* TIMED VISUAL FX OVERLAYS (Flash, Vignette, Letterbox, Film Grain) */}
                  {isLiveComposite && liveFx && liveFx.flashOpacity > 0.01 && (
                    <div
                      className="live-fx-flash"
                      style={{ opacity: liveFx.flashOpacity }}
                      aria-hidden="true"
                    />
                  )}
                  {isLiveComposite && liveFx && liveFx.vignetteOpacity > 0.01 && (
                    <div
                      className="live-fx-vignette"
                      style={{ opacity: liveFx.vignetteOpacity }}
                      aria-hidden="true"
                    />
                  )}
                  {isLiveComposite && liveFx?.letterbox && (
                    <div className="live-fx-letterbox" aria-hidden="true">
                      <span className="live-letterbox-bar top" />
                      <span className="live-letterbox-bar bottom" />
                    </div>
                  )}
                  {isLiveComposite && liveFx?.filmGrain && (
                    <div className="live-fx-grain" aria-hidden="true" />
                  )}

                  {/* REAL-TIME AUTO-FIT CAPCUT CAPTIONS OVERLAY (all 5 presets) */}
                  {isLiveComposite && activeCaptionChunk && (
                    <div
                      className={`live-caption-stage preset-${editPlan.caption_style} ${
                        brollLayout === "split-top" ? "split-safe" : ""
                      }`}
                      aria-live="off"
                    >
                      <div className={`live-caption-line preset-${editPlan.caption_style}`}>
                        {activeCaptionChunk.words.map((w) => {
                          const isCurrent =
                            effectivePlayheadMs >= w.start_ms - 25 &&
                            effectivePlayheadMs <= w.end_ms + 75;
                          const isSpoken = effectivePlayheadMs > w.end_ms + 75;
                          return (
                            <span
                              key={w.id}
                              className={`live-cap-word ${isCurrent ? "active" : ""} ${
                                isSpoken ? "spoken" : ""
                              }`}
                            >
                              {w.text}
                            </span>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  {/* CLEAN CAPCUT WHITE TRANSFORM FRAME & CORNER HANDLES (NO PINS / NO ARROWS) */}
                  {showTransformFrame && (
                    <div
                      className={`canvas-transform-frame ${
                        selectedZoom ? "is-zoom-target" : ""
                      } ${isDraggingCanvas ? "is-dragging" : ""}`}
                      style={transformBoxStyle}
                      aria-hidden="true"
                    >
                      <span className="ctf-handle tl" />
                      <span className="ctf-handle tr" />
                      <span className="ctf-handle bl" />
                      <span className="ctf-handle br" />
                      {isDraggingCanvas && (
                        <div className="reframe-thirds">
                          <span className="third-v v1" />
                          <span className="third-v v2" />
                          <span className="third-h h1" />
                          <span className="third-h h2" />
                        </div>
                      )}
                    </div>
                  )}

                  {/* POINT-AT-FRAME DIRECTOR PIN MARKER */}
                  {activePin &&
                    activePin.kind === "frame" &&
                    typeof activePin.xPct === "number" &&
                    typeof activePin.yPct === "number" &&
                    Math.abs(effectivePlayheadMs - activePin.timeMs) < 1200 && (
                      <div
                        className="stage-pin-marker"
                        style={{
                          left: `${activePin.xPct.toFixed(2)}%`,
                          top: `${activePin.yPct.toFixed(2)}%`,
                        }}
                        aria-hidden="true"
                      >
                        <span className="stage-pin-ring" />
                        <span className="stage-pin-core" />
                      </div>
                    )}

                  {/* SUBTLE LIVE HUD PILL (TOP-LEFT) & DRAG COORDINATE READOUT */}
                  <div className="bezel-hud-bar">
                    <span
                      className={`bezel-live-badge ${
                        showingBakedMp4 ? "baked" : selectedZoom ? "zoom-mode" : "live"
                      }`}
                    >
                      <span className="bezel-live-dot" />
                      {showingBakedMp4
                        ? "Rendered video"
                        : selectedZoom
                          ? `Zoom ${selectedZoomOrderNum} · ${selectedZoom.scale.toFixed(2)}×`
                          : liveCamera.active && liveCamera.scale > 1.01
                            ? `Zoom ${liveCamera.scale.toFixed(2)}×`
                            : "Preview"}
                    </span>

                    {isDraggingCanvas && (
                      <span className="bezel-drag-badge">
                        {selectedZoom
                          ? `Aim ${Math.round(selectedZoom.cx * 100)}% · ${Math.round(
                              selectedZoom.cy * 100
                            )}%`
                          : `Pos ${Math.round(editPlan.focus_x * 100)}% · ${Math.round(
                              frameY * 100
                            )}%`}
                      </span>
                    )}
                  </div>
                </>
                )
              ) : (
                <div className="bezel-empty">
                  <div className="stage-empty-title">No clip yet</div>
                  <div className="muted">Record one in Capture, drop files on the timeline, or attach them in the Director chat.</div>
                </div>
              )}
            </div>

            {busy && (
              <div className="stage-busy-pill" role="status" aria-live="polite">
                <span className="stage-busy-spinner" aria-hidden="true" />
                <span className="stage-busy-text">{busyLabel || "Processing…"}</span>
                <span className="stage-busy-timer">
                  {Math.floor(busyElapsedSec / 60)}:
                  {String(busyElapsedSec % 60).padStart(2, "0")}
                </span>
              </div>
            )}
          </div>

          {/* ULTRA-COMPACT CAPCUT / CAMTASIA CANVAS TRANSFORM STRIP (OR FACELESS AUDIO STRIP) */}
          {activeVideoSrc && (
            <div className={`canvas-transform-strip ${selectedZoom ? "is-zoom-edit" : ""}`}>
              {isAudioOnly ? (
                <>
                  <div className="cts-group">
                    <span className="cts-label">Format</span>
                    <div className="cts-seg" role="group" aria-label="Target aspect ratio">
                      {(["9:16", "16:9"] as const).map((ar) => (
                        <button
                          key={ar}
                          type="button"
                          className={`cts-seg-btn ${editPlan.aspect_ratio === ar ? "active" : ""}`}
                          onClick={() => patchPlan({ aspect_ratio: ar }, true)}
                        >
                          {ar}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="cts-divider" />
                  <span className="cts-hint" style={{ color: "var(--muted)" }}>
                    Voice only · {words.length > 0 ? `${words.length} words transcribed` : "Transcribe to see captions"}
                  </span>
                  <div className="cts-actions">
                    {words.length === 0 && (
                      <button
                        type="button"
                        className="cts-btn"
                        disabled={busy || !sourceFilename}
                        onClick={onTranscribe}
                      >
                        Transcribe
                      </button>
                    )}
                    {onOpenStyles && (
                      <button
                        type="button"
                        className="cts-btn accent"
                        onClick={onOpenStyles}
                      >
                        <Sparkles size={13} /> Choose a style
                      </button>
                    )}
                  </div>
                </>
              ) : selectedZoom && effectiveSelectedZoomIdx !== null ? (
                <>
                  <div className="cts-group">
                    <span className="cts-zoom-badge">
                      Zoom {selectedZoomOrderNum}
                      <span className="cts-time-range">
                        ({formatSecShort(selectedZoom.start_ms)}–{formatSecShort(selectedZoom.end_ms)})
                      </span>
                    </span>
                  </div>

                  <div className="cts-divider" />

                  <label className="cts-slider-wrap">
                    <span className="cts-label">Scale</span>
                    <input
                      type="range"
                      min={1.0}
                      max={2.5}
                      step={0.05}
                      value={selectedZoom.scale}
                      onChange={(e) =>
                        onUpdateZoomScale(effectiveSelectedZoomIdx, Number(e.target.value))
                      }
                    />
                    <span className="cts-readout">{selectedZoom.scale.toFixed(2)}×</span>
                  </label>

                  <span className="cts-hint">Drag the video to aim</span>

                  <div className="cts-actions">
                    <button
                      type="button"
                      className="cts-btn danger"
                      onClick={() => {
                        onDeleteZoom(effectiveSelectedZoomIdx);
                        clearSelection();
                      }}
                      title="Delete this zoom block"
                    >
                      Delete
                    </button>
                    <button
                      type="button"
                      className="cts-btn done"
                      onClick={clearSelection}
                      title="Return to base video framing"
                    >
                      Done
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <label className="cts-slider-wrap">
                    <span className="cts-label">Scale</span>
                    <input
                      type="range"
                      min={0.45}
                      max={2.2}
                      step={0.01}
                      value={frameScale}
                      onChange={(e) =>
                        patchPlan({ frame_scale: Number(e.target.value) }, false)
                      }
                      onPointerUp={(e) =>
                        patchPlan(
                          { frame_scale: Number((e.target as HTMLInputElement).value) },
                          true
                        )
                      }
                      onKeyUp={(e) =>
                        patchPlan(
                          { frame_scale: Number((e.target as HTMLInputElement).value) },
                          true
                        )
                      }
                    />
                    <button
                      type="button"
                      className="cts-readout-btn"
                      onClick={handleResetBaseFrame}
                      title="Reset to 100% and center"
                    >
                      {Math.round(frameScale * 100)}%
                    </button>
                  </label>

                  <div className="cts-divider" />

                  <div className="cts-actions">
                    <button
                      type="button"
                      className="cts-btn accent"
                      onClick={handleQuickAddZoom}
                      title="Add a smooth camera zoom at the current playhead"
                    >
                      <Plus size={13} /> Add zoom
                    </button>
                  </div>
                </>
              )}
            </div>
          )}

          {/* CAPCUT-STYLE TRANSPORT BAR WITH DRAGGABLE SCRUBBER + CONTROLS + SYNC STATUS */}
          <div className="stage-transport">
            <div
              ref={scrubTrackRef}
              className={`transport-scrub-wrap ${scrubMs !== null ? "scrubbing" : ""} ${
                !activeVideoSrc || effectiveDurationMs <= 0 ? "disabled" : ""
              }`}
              onPointerDown={handleScrubPointerDown}
              onPointerMove={handleScrubPointerMove}
              onPointerUp={finishScrub}
              onPointerCancel={finishScrub}
              onPointerLeave={() => {
                if (!isScrubbingRef.current) setScrubHover(null);
              }}
              role="slider"
              aria-label="Video playback position"
              aria-valuemin={0}
              aria-valuemax={effectiveDurationMs}
              aria-valuenow={Math.round(effectivePlayheadMs)}
              tabIndex={0}
            >
              {scrubHover && effectiveDurationMs > 0 && (
                <div
                  className="transport-scrub-tooltip"
                  style={{ left: `${Math.max(4, Math.min(96, scrubHover.pct))}%` }}
                >
                  {formatTimecode(scrubHover.ms)}
                </div>
              )}
              <div className="transport-scrub-rail">
                <div
                  className={`transport-scrub-fill ${selectedZoom ? "violet" : ""}`}
                  style={{ width: `${progressPct}%` }}
                />
                {scrubHover && (
                  <div
                    className="transport-scrub-hover-tick"
                    style={{ left: `${scrubHover.pct}%` }}
                  />
                )}
                <div
                  className="transport-scrub-thumb"
                  style={{ left: `${progressPct}%` }}
                />
              </div>
            </div>

            <div className="transport-controls-row">
              <div className="gap-sm">
                <button
                  type="button"
                  className="transport-step-btn"
                  disabled={!activeVideoSrc}
                  onClick={() => stepByMs(-500)}
                  title="Step back 0.5s"
                >
                  <ChevronLeft size={16} />
                </button>
                <button
                  type="button"
                  className="transport-play-btn"
                  disabled={!activeVideoSrc}
                  onClick={togglePlay}
                  title="Play / Pause (Space)"
                >
                  {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" />}
                </button>
                <button
                  type="button"
                  className="transport-step-btn"
                  disabled={!activeVideoSrc}
                  onClick={() => stepByMs(500)}
                  title="Step forward 0.5s"
                >
                  <ChevronRight size={16} />
                </button>
                <span className="transport-time">
                  {formatTimecode(effectivePlayheadMs)}
                  <span className="transport-time-sep">/</span>
                  {formatTimecode(effectiveDurationMs)}
                </span>
              </div>

              <div className="gap-sm">
                <button
                  type="button"
                  className={`transport-rate-btn ${playbackRate !== 1 ? "active" : ""}`}
                  disabled={!activeVideoSrc}
                  onClick={cyclePlaybackRate}
                  title="Cycle playback speed (1x → 1.25x → 1.5x → 2x)"
                >
                  {playbackRate}x
                </button>
                <button
                  type="button"
                  className={`transport-icon-btn ${muted ? "muted-on" : ""}`}
                  onClick={() => setMuted((m) => !m)}
                  title={muted ? "Unmute" : "Mute"}
                >
                  {muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
                </button>
              </div>
            </div>
          </div>
        </div>
          </>
        )}
      </div>
    </div>
  );
};
