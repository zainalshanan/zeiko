import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  formatTimecode,
  type BrollLayout,
  type BrollPlacement,
  type DirectorContextPin,
  type EditPlan,
  type MotionOverlayPlacement,
  type Scene,
  type SfxPlacement,
  type VisualEffectPlacement,
  type WordToken,
  type ZoomKeyframe,
} from "./types";

export type TimelineItemRef = {
  kind: "zoom" | "broll" | "overlay" | "sfx" | "fx";
  index: number;
};

import { getPlayheadMs, usePlayheadMs } from "./playheadStore";

interface TimelineStripProps {
  words: WordToken[];
  zooms: ZoomKeyframe[];
  brollClips: BrollPlacement[];
  motionOverlays: MotionOverlayPlacement[];
  sfxCues: SfxPlacement[];
  effects: VisualEffectPlacement[];
  playheadMs?: number;
  videoDurationMs: number;
  selectedZoomIndex: number | null;
  onSeekMs: (ms: number) => void;
  onSelectZoomIndex: (idx: number) => void;
  onUpdateZoomRange?: (idx: number, startMs: number, endMs: number, commit: boolean) => void;
  selectedItem?: TimelineItemRef | null;
  onSelectItem?: (item: TimelineItemRef | null) => void;
  onAddZoomAtPlayhead?: () => void;
  onDeleteSelectedItem?: (item: TimelineItemRef) => void;
  onUpdateEditPlan?: (patch: Partial<EditPlan>, persist?: boolean) => void;
  onUpdateZoomScale?: (idx: number, scale: number) => void;
  onDropFiles?: (files: File[], dropTimeMs: number) => void;
  sourceFilename?: string;
  waveformBars?: number[];
  liveSyncing?: boolean;
  storyboardScenes?: Scene[];
  musicFile?: string | null;
  musicVolume?: number;
  hasRenderedVideo?: boolean;
  burnSubtitles?: boolean;
  remixingAudio?: boolean;
  onQuickRemixAudio?: (musicVolume: number) => void;
  onDirectItem?: (pin: DirectorContextPin) => void;
  /** Ripple delete an output-time range (remove it and pull everything after it in). */
  onRippleDelete?: (startMs: number, endMs: number) => Promise<boolean>;
}

const MIN_RIPPLE_MS = 100;

function isTypingTarget(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  return el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName);
}

type ZoomDragMode = "move" | "resize-left" | "resize-right";

interface ZoomDragState {
  idx: number;
  mode: ZoomDragMode;
  startClientX: number;
  origStartMs: number;
  origEndMs: number;
  laneWidth: number;
  moved: boolean;
  curStartMs: number;
  curEndMs: number;
}

const MIN_ZOOM_MS = 400;
const ZOOM_SCALE_PRESETS = [1.2, 1.5, 1.8] as const;
const BROLL_LAYOUT_PRESETS: Array<{ id: BrollLayout; label: string }> = [
  { id: "fullscreen", label: "Full" },
  { id: "split-top", label: "Split" },
  { id: "pip-corner", label: "PiP" },
  { id: "card-top", label: "Card" },
  { id: "before-after", label: "Before/After" },
  { id: "wipe-reveal", label: "Wipe" },
];

const WAVEFORM_BARS = Array.from({ length: 84 }, (_, i) => {
  const wave = Math.sin(i * 0.42) * 0.32 + Math.cos(i * 1.13) * 0.24 + Math.sin(i * 2.31) * 0.16;
  return Math.round(Math.max(18, Math.min(92, 52 + wave * 56)));
});

function shortClipName(path: string): string {
  const base = path.split(/[\\/]/).pop() || path;
  return base.replace(/\.(mp4|mov|webm|mkv)$/i, "").replace(/_rendered$/i, "");
}

function layoutShortLabel(layout?: string): string {
  switch (layout) {
    case "split-top":
      return "Split-Top";
    case "pip-corner":
      return "PiP";
    case "card-top":
      return "Card";
    case "before-after":
      return "Before/After";
    case "wipe-reveal":
      return "Wipe";
    default:
      return "Full";
  }
}

function formatSecShort(ms: number): string {
  const safe = Math.max(0, Number.isFinite(ms) ? ms : 0);
  return `${(safe / 1000).toFixed(1)}s`;
}

function formatRulerTick(ms: number): string {
  const totalSec = Math.round(ms / 1000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${mins}:${String(secs).padStart(2, "0")}`;
}

/**
 * CapCut / Camtasia / Premiere Pro Selectable 4-Lane Multi-Track Timeline:
 *  - Header: Timecode + Contextual Selection Micro-Bar (quick presets + Delete)
 *  - Ruler: Dynamic timecode ticks + live hover pill + 60fps pointer-capture scrub
 *  - Lane 1: Video & Cuts (teal/slate clip bar + waveform + crimson cut slices; click deselects)
 *  - Lane 2: Zoom (+ add button + draggable/resizable violet Camtasia pills)
 *  - Lane 3: B-Roll & Motion (selectable cyan B-Roll + indigo Motion Overlay blocks)
 *  - Lane 4: Audio & FX (selectable emerald SFX + amber Visual FX chips)
 */
const TimelineTimecode: React.FC<{ scrubMs: number | null; totalMs: number }> = React.memo(
  ({ scrubMs, totalMs }) => {
    const storeMs = usePlayheadMs();
    return (
      <span className="tl-time-badge">
        {formatTimecode(scrubMs ?? storeMs)}
        <span className="tl-time-sep">/</span>
        {formatTimecode(totalMs)}
      </span>
    );
  }
);

const TimelinePlayheadNeedle: React.FC<{ scrubMs: number | null; totalMs: number }> = React.memo(
  ({ scrubMs, totalMs }) => {
    const storeMs = usePlayheadMs();
    const ms = scrubMs ?? storeMs;
    const left = `${Math.max(0, Math.min(100, (ms / Math.max(totalMs, 1)) * 100)).toFixed(3)}%`;
    return (
      <div className="tl-playhead-line" style={{ left }}>
        <span className="tl-playhead-cap" />
      </div>
    );
  }
);

export const TimelineStrip: React.FC<TimelineStripProps> = ({
  words,
  zooms,
  brollClips,
  motionOverlays,
  sfxCues,
  effects,
  playheadMs,
  videoDurationMs,
  selectedZoomIndex,
  onSeekMs,
  onSelectZoomIndex,
  onUpdateZoomRange,
  selectedItem,
  onSelectItem,
  onAddZoomAtPlayhead,
  onDeleteSelectedItem,
  onUpdateEditPlan,
  onUpdateZoomScale,
  onDropFiles,
  sourceFilename,
  waveformBars,
  liveSyncing,
  storyboardScenes,
  musicFile,
  musicVolume,
  hasRenderedVideo,
  burnSubtitles,
  remixingAudio,
  onQuickRemixAudio,
  onDirectItem,
  onRippleDelete,
}) => {
  const tracksRef = useRef<HTMLDivElement>(null);
  const cameraLaneRef = useRef<HTMLDivElement>(null);
  const scrubbingRef = useRef(false);
  const zoomDragRef = useRef<ZoomDragState | null>(null);
  const fileDragDepthRef = useRef(0);
  const [fileDragOver, setFileDragOver] = useState(false);

  const [isScrubbing, setIsScrubbing] = useState(false);
  const [scrubMs, setScrubMs] = useState<number | null>(null);
  const [hoverPos, setHoverPos] = useState<{ pct: number; ms: number } | null>(null);
  const [localSelected, setLocalSelected] = useState<TimelineItemRef | null>(null);
  // In / out marks for a ripple delete (output time).
  const [markIn, setMarkIn] = useState<number | null>(null);
  const [markOut, setMarkOut] = useState<number | null>(null);
  const [rippling, setRippling] = useState(false);
  const [activeZoomDrag, setActiveZoomDrag] = useState<{
    idx: number;
    mode: ZoomDragMode;
    startMs: number;
    endMs: number;
  } | null>(null);

  // Unified selection state (works both controlled via `selectedItem` and uncontrolled fallback)
  const rawSelection: TimelineItemRef | null =
    selectedItem !== undefined
      ? selectedItem
      : localSelected ??
        (selectedZoomIndex !== null ? { kind: "zoom", index: selectedZoomIndex } : null);

  // Validate that the selected index still exists in its array
  const activeSelection = useMemo<TimelineItemRef | null>(() => {
    if (!rawSelection) return null;
    const { kind, index } = rawSelection;
    if (index < 0) return null;
    if (kind === "zoom" && index < zooms.length) return rawSelection;
    if (kind === "broll" && index < brollClips.length) return rawSelection;
    if (kind === "overlay" && index < motionOverlays.length) return rawSelection;
    if (kind === "sfx" && index < sfxCues.length) return rawSelection;
    if (kind === "fx" && index < effects.length) return rawSelection;
    return null;
  }, [rawSelection, zooms.length, brollClips.length, motionOverlays.length, sfxCues.length, effects.length]);

  const isSelected = (kind: TimelineItemRef["kind"], index: number) =>
    activeSelection?.kind === kind && activeSelection.index === index;

  const selectItem = (item: TimelineItemRef | null) => {
    if (selectedItem === undefined) {
      setLocalSelected(item);
    }
    onSelectItem?.(item);
    if (item?.kind === "zoom") {
      onSelectZoomIndex(item.index);
    }
  };

  const maxWord = useMemo(() => words.reduce((m, w) => Math.max(m, w.end_ms), 0), [words]);
  const maxZoom = useMemo(() => zooms.reduce((m, z) => Math.max(m, z.end_ms), 0), [zooms]);
  const maxBroll = useMemo(() => brollClips.reduce((m, b) => Math.max(m, b.end_ms), 0), [brollClips]);
  const maxMotion = useMemo(
    () => motionOverlays.reduce((m, o) => Math.max(m, o.end_ms), 0),
    [motionOverlays]
  );
  const maxSfx = useMemo(() => sfxCues.reduce((m, s) => Math.max(m, s.at_ms + 800), 0), [sfxCues]);
  const maxFx = useMemo(
    () => effects.reduce((m, f) => Math.max(m, f.at_ms + (f.duration_ms ?? 300)), 0),
    [effects]
  );

  const totalMs = Math.max(
    10_000,
    videoDurationMs,
    maxWord,
    maxZoom,
    maxBroll,
    maxMotion,
    maxSfx,
    maxFx
  );
  const aRollSpanMs = Math.max(videoDurationMs, maxWord);
  const getCurrentPlayheadMs = () => scrubMs ?? playheadMs ?? getPlayheadMs();

  const pct = (ms: number) => `${Math.max(0, Math.min(100, (ms / totalMs) * 100)).toFixed(3)}%`;
  const widthPct = (durMs: number, minPct = 0.8) =>
    `${Math.max(minPct, Math.min(100, (durMs / totalMs) * 100)).toFixed(3)}%`;

  const cutWords = useMemo(() => words.filter((w) => w.cut), [words]);

  const rulerTicks = useMemo(() => {
    const candidates = [1000, 2000, 5000, 10000, 15000, 30000, 60000, 120000];
    const step = candidates.find((s) => totalMs / s <= 10) ?? 120000;
    const ticks: Array<{ ms: number; pctVal: number; label: string }> = [];
    for (let ms = 0; ms <= totalMs; ms += step) {
      ticks.push({
        ms,
        pctVal: (ms / totalMs) * 100,
        label: formatRulerTick(ms),
      });
    }
    return ticks;
  }, [totalMs]);

  const computePosFromClientX = (clientX: number, trackEl: HTMLElement | null) => {
    if (!trackEl) return null;
    const rect = trackEl.getBoundingClientRect();
    if (rect.width <= 0) return null;
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    return {
      pct: ratio * 100,
      ms: Math.round(ratio * totalMs),
    };
  };

  // Pointer Capture scrubbing for ruler and all 4 lanes
  const handleTrackPointerDown = (
    e: React.PointerEvent<HTMLDivElement>,
    deselectOnClick = false
  ) => {
    if (zoomDragRef.current) return;
    e.preventDefault();
    if (deselectOnClick && activeSelection !== null) {
      selectItem(null);
    }
    const pos = computePosFromClientX(e.clientX, e.currentTarget);
    if (!pos) return;
    scrubbingRef.current = true;
    setIsScrubbing(true);
    e.currentTarget.setPointerCapture(e.pointerId);
    setHoverPos(pos);
    setScrubMs(pos.ms);
    onSeekMs(pos.ms);
  };

  const handleTrackPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const pos = computePosFromClientX(e.clientX, e.currentTarget);
    if (pos) setHoverPos(pos);
    if (!scrubbingRef.current || !pos) return;
    e.preventDefault();
    setScrubMs(pos.ms);
    onSeekMs(pos.ms);
  };

  const finishTrackScrub = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!scrubbingRef.current) return;
    scrubbingRef.current = false;
    setIsScrubbing(false);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    const pos = computePosFromClientX(e.clientX, e.currentTarget);
    if (pos) {
      onSeekMs(pos.ms);
    }
    setScrubMs(null);
  };

  // Draggable & Resizable Zoom Block Pointer Handlers (Lane 2)
  const startZoomDrag = (
    idx: number,
    kf: ZoomKeyframe,
    mode: ZoomDragMode,
    e: React.PointerEvent<HTMLElement>
  ) => {
    e.stopPropagation();
    e.preventDefault();
    const laneRect = cameraLaneRef.current?.getBoundingClientRect();
    const laneWidth = laneRect && laneRect.width > 0 ? laneRect.width : 1;

    e.currentTarget.setPointerCapture(e.pointerId);
    zoomDragRef.current = {
      idx,
      mode,
      startClientX: e.clientX,
      origStartMs: kf.start_ms,
      origEndMs: Math.max(kf.start_ms + MIN_ZOOM_MS, kf.end_ms),
      laneWidth,
      moved: false,
      curStartMs: kf.start_ms,
      curEndMs: Math.max(kf.start_ms + MIN_ZOOM_MS, kf.end_ms),
    };
    setActiveZoomDrag({
      idx,
      mode,
      startMs: kf.start_ms,
      endMs: Math.max(kf.start_ms + MIN_ZOOM_MS, kf.end_ms),
    });
  };

  const moveZoomDrag = (e: React.PointerEvent<HTMLElement>) => {
    const drag = zoomDragRef.current;
    if (!drag) return;
    e.stopPropagation();
    e.preventDefault();

    const dx = e.clientX - drag.startClientX;
    if (Math.abs(dx) > 3) drag.moved = true;
    if (!drag.moved) return;

    const deltaMs = Math.round((dx / drag.laneWidth) * totalMs);
    let newStart = drag.origStartMs;
    let newEnd = drag.origEndMs;

    if (drag.mode === "move") {
      const dur = Math.max(MIN_ZOOM_MS, drag.origEndMs - drag.origStartMs);
      newStart = Math.max(0, Math.min(Math.max(0, totalMs - dur), drag.origStartMs + deltaMs));
      newEnd = newStart + dur;
    } else if (drag.mode === "resize-left") {
      newStart = Math.max(0, Math.min(drag.origEndMs - MIN_ZOOM_MS, drag.origStartMs + deltaMs));
      newEnd = drag.origEndMs;
    } else {
      newStart = drag.origStartMs;
      newEnd = Math.max(
        drag.origStartMs + MIN_ZOOM_MS,
        Math.min(totalMs, drag.origEndMs + deltaMs)
      );
    }

    drag.curStartMs = newStart;
    drag.curEndMs = newEnd;
    setActiveZoomDrag({ idx: drag.idx, mode: drag.mode, startMs: newStart, endMs: newEnd });
    onUpdateZoomRange?.(drag.idx, newStart, newEnd, false);
  };

  const finishZoomDrag = (e: React.PointerEvent<HTMLElement>) => {
    const drag = zoomDragRef.current;
    if (!drag) return;
    e.stopPropagation();
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    zoomDragRef.current = null;
    setActiveZoomDrag(null);

    if (drag.moved) {
      onUpdateZoomRange?.(drag.idx, drag.curStartMs, drag.curEndMs, true);
      selectItem({ kind: "zoom", index: drag.idx });
    } else {
      // Jump into the hold portion of the zoom so the Live Canvas immediately renders it at full scale!
      const holdMs = Math.round(
        drag.origStartMs + Math.min(480, Math.max(120, (drag.origEndMs - drag.origStartMs) * 0.4))
      );
      selectItem({ kind: "zoom", index: drag.idx });
      onSeekMs(holdMs);
    }
  };

  const orderedZooms = useMemo(
    () => zooms.map((kf, idx) => ({ kf, idx })).sort((a, b) => a.kf.start_ms - b.kf.start_ms),
    [zooms]
  );

  // Contextual metadata & actions for whichever block is selected
  const selectedMeta = useMemo(() => {
    if (!activeSelection) return null;
    const { kind, index } = activeSelection;
    if (kind === "zoom") {
      const kf = zooms[index];
      const orderNum = orderedZooms.findIndex((z) => z.idx === index) + 1;
      return {
        tone: "violet",
        label: `Zoom #${orderNum || index + 1} (${kf.scale.toFixed(2)}×)`,
        range: `${formatSecShort(kf.start_ms)}–${formatSecShort(kf.end_ms)}`,
        zoom: kf,
      };
    }
    if (kind === "broll") {
      const b = brollClips[index];
      return {
        tone: "cyan",
        label: `B-Roll (${shortClipName(b.file)})`,
        range: `${formatSecShort(b.start_ms)}–${formatSecShort(b.end_ms)}`,
        broll: b,
      };
    }
    if (kind === "overlay") {
      const o = motionOverlays[index];
      return {
        tone: "indigo",
        label: `Motion (${shortClipName(o.clip_path)})`,
        range: `${formatSecShort(o.start_ms)}–${formatSecShort(o.end_ms)}`,
      };
    }
    if (kind === "sfx") {
      const s = sfxCues[index];
      return {
        tone: "emerald",
        label: `SFX (${s.kind.replace(/_real$/i, "")})`,
        range: formatSecShort(s.at_ms),
      };
    }
    const fx = effects[index];
    return {
      tone: "amber",
      label: `FX (${fx.kind})`,
      range: formatSecShort(fx.at_ms),
    };
  }, [activeSelection, zooms, orderedZooms, brollClips, motionOverlays, sfxCues, effects]);

  const handleSetSelectedBrollLayout = (layout: BrollLayout) => {
    if (!activeSelection || activeSelection.kind !== "broll" || !onUpdateEditPlan) return;
    const next = brollClips.map((b, i) =>
      i === activeSelection.index ? { ...b, layout } : b
    );
    onUpdateEditPlan({ broll_clips: next }, true);
  };

  const handleDeleteSelected = () => {
    if (!activeSelection) return;
    if (onDeleteSelectedItem) {
      onDeleteSelectedItem(activeSelection);
      selectItem(null);
      return;
    }
    // Graceful fallback when only onUpdateEditPlan is passed
    if (onUpdateEditPlan) {
      const { kind, index } = activeSelection;
      if (kind === "broll") {
        onUpdateEditPlan({ broll_clips: brollClips.filter((_, i) => i !== index) }, true);
        selectItem(null);
      } else if (kind === "overlay") {
        onUpdateEditPlan(
          { motion_overlays: motionOverlays.filter((_, i) => i !== index) },
          true
        );
        selectItem(null);
      } else if (kind === "sfx") {
        onUpdateEditPlan({ sfx_cues: sfxCues.filter((_, i) => i !== index) }, true);
        selectItem(null);
      } else if (kind === "fx") {
        onUpdateEditPlan({ effects: effects.filter((_, i) => i !== index) }, true);
        selectItem(null);
      }
    }
  };

  const canDeleteSelected =
    Boolean(onDeleteSelectedItem) ||
    (Boolean(onUpdateEditPlan) && activeSelection !== null && activeSelection.kind !== "zoom");

  const markedRange =
    markIn !== null && markOut !== null && Math.abs(markOut - markIn) >= MIN_RIPPLE_MS
      ? { start: Math.min(markIn, markOut), end: Math.max(markIn, markOut) }
      : null;
  const clearMarks = () => {
    setMarkIn(null);
    setMarkOut(null);
  };
  const runRipple = async () => {
    if (!markedRange || !onRippleDelete || rippling) return;
    setRippling(true);
    try {
      const ok = await onRippleDelete(markedRange.start, markedRange.end);
      if (ok) clearMarks();
    } finally {
      setRippling(false);
    }
  };
  const markSelectedRange = () => {
    if (!activeSelection) return;
    const { kind, index } = activeSelection;
    const span =
      kind === "zoom"
        ? zooms[index]
        : kind === "broll"
          ? brollClips[index]
          : kind === "overlay"
            ? motionOverlays[index]
            : null;
    if (!span) return;
    setMarkIn(span.start_ms);
    setMarkOut(span.end_ms);
  };

  // NLE keys: I / O mark in and out at the playhead, Shift+Delete ripple deletes, Esc clears.
  const keyStateRef = useRef({ getPlayhead: getCurrentPlayheadMs, runRipple, clearMarks, hasMarks: false });
  keyStateRef.current = {
    getPlayhead: getCurrentPlayheadMs,
    runRipple,
    clearMarks,
    hasMarks: markIn !== null || markOut !== null,
  };
  useEffect(() => {
    if (!onRippleDelete) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || isTypingTarget(e.target)) return;
      const k = keyStateRef.current;
      const key = e.key.toLowerCase();
      if (key === "i" && !e.shiftKey) {
        setMarkIn(Math.round(k.getPlayhead()));
      } else if (key === "o" && !e.shiftKey) {
        setMarkOut(Math.round(k.getPlayhead()));
      } else if ((key === "delete" || key === "backspace") && e.shiftKey) {
        void k.runRipple();
      } else if (key === "escape" && k.hasMarks) {
        k.clearMarks();
      } else {
        return;
      }
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onRippleDelete]);

  const activeDragMidPct = activeZoomDrag
    ? Math.max(
        8,
        Math.min(92, ((activeZoomDrag.startMs + activeZoomDrag.endMs) / 2 / totalMs) * 100)
      )
    : null;

  const clipDisplayName = sourceFilename ? shortClipName(sourceFilename) : "Main Video";
  const sourceIsAudio = Boolean(sourceFilename && /\.(wav|mp3|m4a|ogg|aac|flac)$/i.test(sourceFilename));
  const effectiveWaveBars = waveformBars && waveformBars.length > 0 ? waveformBars : WAVEFORM_BARS;
  const hasRealWave = Boolean(waveformBars && waveformBars.length > 0);
  const draftStoryboardScenes = useMemo(() => {
    if (!storyboardScenes || storyboardScenes.length === 0) return [];
    // Show planned storyboard beats when brollClips hasn't populated those slots yet
    if (brollClips.length >= storyboardScenes.length) return [];
    return storyboardScenes;
  }, [storyboardScenes, brollClips.length]);
  const hasVisualScenes = brollClips.length > 0 || motionOverlays.length > 0 || draftStoryboardScenes.length > 0;
  const showSecondaryAudioLane = Boolean(musicFile) || sfxCues.length > 0 || effects.length > 0;

  const handleDirectSelected = () => {
    if (!activeSelection || !onDirectItem) return;
    if (activeSelection.kind === "broll") {
      const b = brollClips[activeSelection.index];
      if (!b) return;
      onDirectItem({
        id: `broll-${activeSelection.index}-${Date.now()}`,
        kind: "broll",
        timeMs: b.start_ms,
        endMs: b.end_ms,
        label: `B-Roll: ${shortClipName(b.file)}`,
        file: b.file,
        detail: `layout ${b.layout || "fullscreen"}`,
      });
    } else if (activeSelection.kind === "overlay") {
      const o = motionOverlays[activeSelection.index];
      if (!o) return;
      onDirectItem({
        id: `overlay-${activeSelection.index}-${Date.now()}`,
        kind: "overlay",
        timeMs: o.start_ms,
        endMs: o.end_ms,
        label: `Overlay: ${shortClipName(o.clip_path)}`,
        file: o.clip_path,
      });
    } else if (activeSelection.kind === "zoom") {
      const z = zooms[activeSelection.index];
      if (!z) return;
      onDirectItem({
        id: `zoom-${activeSelection.index}-${Date.now()}`,
        kind: "zoom",
        timeMs: z.start_ms,
        endMs: z.end_ms,
        label: `Zoom ${z.scale.toFixed(1)}×`,
        detail: `cx=${z.cx.toFixed(2)}, cy=${z.cy.toFixed(2)}`,
      });
    } else if (activeSelection.kind === "sfx") {
      const s = sfxCues[activeSelection.index];
      if (!s) return;
      onDirectItem({
        id: `sfx-${activeSelection.index}-${Date.now()}`,
        kind: "sfx",
        timeMs: s.at_ms,
        label: `SFX: ${s.kind}`,
        detail: typeof s.volume === "number" ? `vol=${s.volume.toFixed(2)}` : undefined,
      });
    } else if (activeSelection.kind === "fx") {
      const f = effects[activeSelection.index];
      if (!f) return;
      onDirectItem({
        id: `fx-${activeSelection.index}-${Date.now()}`,
        kind: "fx",
        timeMs: f.at_ms,
        label: `FX: ${f.kind}`,
      });
    }
  };

  return (
    <div
      className={`timeline-dock ${isScrubbing ? "is-scrubbing" : ""} ${fileDragOver ? "is-drag-over" : ""}`}
      onPointerLeave={() => {
        if (!scrubbingRef.current && !zoomDragRef.current) {
          setHoverPos(null);
        }
      }}
      onDragEnter={(e) => {
        if (!onDropFiles || !e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        fileDragDepthRef.current += 1;
        setFileDragOver(true);
      }}
      onDragOver={(e) => {
        if (!onDropFiles || !e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
      }}
      onDragLeave={(e) => {
        if (!onDropFiles || !e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        fileDragDepthRef.current = Math.max(0, fileDragDepthRef.current - 1);
        if (fileDragDepthRef.current === 0) setFileDragOver(false);
      }}
      onDrop={(e) => {
        if (!onDropFiles) return;
        e.preventDefault();
        fileDragDepthRef.current = 0;
        setFileDragOver(false);
        const files = Array.from(e.dataTransfer?.files ?? []);
        if (!files.length) return;
        let dropMs = getCurrentPlayheadMs();
        if (tracksRef.current) {
          const rect = tracksRef.current.getBoundingClientRect();
          const labelW = 78;
          const trackW = Math.max(1, rect.width - labelW);
          const relX = Math.max(0, Math.min(1, (e.clientX - rect.left - labelW) / trackW));
          dropMs = Math.round(relX * totalMs);
        }
        onDropFiles(files, dropMs);
      }}
    >
      {fileDragOver && (
        <div className="drop-overlay-shield">
          <div className="drop-overlay-card">
            <strong>Drop media onto Timeline</strong>
            <span className="muted">Video adds as A-Roll or Split-Top B-Roll · Audio adds as SFX at drop position</span>
          </div>
        </div>
      )}
      {/* TIMELINE HEADER + CONTEXTUAL SELECTION MICRO-BAR */}
      <div className={`tl-header ${activeSelection ? "has-selection" : ""}`}>
        <div className="tl-header-left">
          <TimelineTimecode scrubMs={scrubMs} totalMs={totalMs} />

          {onRippleDelete && (markIn !== null || markOut !== null) && (
            <div className="tl-range-bar" role="group" aria-label="Marked range">
              <span className="tl-range-readout">
                {markIn !== null ? formatTimecode(Math.min(markIn, markOut ?? markIn)) : "In ?"}
                <span className="tl-time-sep">–</span>
                {markOut !== null ? formatTimecode(Math.max(markOut, markIn ?? markOut)) : "Out ?"}
                {markedRange && (
                  <span className="tl-range-len">{formatSecShort(markedRange.end - markedRange.start)}</span>
                )}
              </span>
              <button
                type="button"
                className="tl-ripple-btn"
                disabled={!markedRange || rippling}
                onClick={() => void runRipple()}
                title="Remove this part of the video and move everything after it earlier (Shift+Delete)"
              >
                {rippling ? "Cutting…" : "Ripple delete"}
              </button>
              <button
                type="button"
                className="tl-sel-close"
                onClick={clearMarks}
                title="Clear in and out (Esc)"
                aria-label="Clear in and out"
              >
                ×
              </button>
            </div>
          )}

          {activeZoomDrag ? (
            <span className="tl-drag-readout">
              Zoom {formatTimecode(activeZoomDrag.startMs)}–{formatTimecode(activeZoomDrag.endMs)}
            </span>
          ) : (
            activeSelection &&
            selectedMeta && (
              <div className="tl-selection-bar">
                <span className={`tl-sel-badge tone-${selectedMeta.tone}`}>
                  <span className="tl-sel-dot" />
                  <span className="tl-sel-name">{selectedMeta.label}</span>
                  <span className="tl-sel-range">&middot; {selectedMeta.range}</span>
                </span>

                {/* Quick Contextual Layout Presets for Selected B-Roll */}
                {activeSelection.kind === "broll" && onUpdateEditPlan && (
                  <div className="tl-sel-pills" role="group" aria-label="B-Roll layout">
                    {BROLL_LAYOUT_PRESETS.map((opt) => {
                      const curLayout = selectedMeta.broll?.layout || "fullscreen";
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          className={`tl-sel-pill ${curLayout === opt.id ? "active" : ""}`}
                          onClick={() => handleSetSelectedBrollLayout(opt.id)}
                        >
                          {opt.label}
                        </button>
                      );
                    })}
                  </div>
                )}

                {/* Quick Contextual Scale Presets for Selected Zoom */}
                {activeSelection.kind === "zoom" && onUpdateZoomScale && (
                  <div className="tl-sel-pills" role="group" aria-label="Zoom scale presets">
                    {ZOOM_SCALE_PRESETS.map((s) => {
                      const isCur = Math.abs((selectedMeta.zoom?.scale ?? 0) - s) < 0.04;
                      return (
                        <button
                          key={s}
                          type="button"
                          className={`tl-sel-pill violet ${isCur ? "active" : ""}`}
                          onClick={() => onUpdateZoomScale(activeSelection.index, s)}
                        >
                          {s.toFixed(1)}×
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            )
          )}
        </div>

        <div className="tl-header-right">
          {liveSyncing && (
            <span className="tl-live-sync-pill" title="Timeline updates live as the AI Director writes beats, scenes, and edits">
              <span className="tl-live-dot" />
              Live syncing
            </span>
          )}
          {activeSelection && selectedMeta ? (
            <div className="tl-sel-actions">
              {onDirectItem && (
                <button
                  type="button"
                  className="tl-sel-direct"
                  onClick={handleDirectSelected}
                  title="Attach this exact clip & timestamp to Director Chat"
                >
                  Ask Director
                </button>
              )}
              {onRippleDelete &&
                (activeSelection.kind === "broll" ||
                  activeSelection.kind === "overlay" ||
                  activeSelection.kind === "zoom") && (
                  <button
                    type="button"
                    className="tl-sel-direct"
                    onClick={markSelectedRange}
                    title="Mark this item's time as the in and out, to ripple delete that part of the video"
                  >
                    Mark range
                  </button>
                )}
              {canDeleteSelected && (
                <button
                  type="button"
                  className="tl-sel-delete"
                  onClick={handleDeleteSelected}
                  title="Delete selected timeline item"
                >
                  Delete
                </button>
              )}
              <button
                type="button"
                className="tl-sel-close"
                onClick={() => selectItem(null)}
                title="Deselect (return to base video)"
              >
                ×
              </button>
            </div>
          ) : (
            <div className="tl-stats">
              {onRippleDelete && (
                <div className="tl-mark-btns" role="group" aria-label="Mark a range to cut">
                  <button
                    type="button"
                    className={`tl-cap-toggle ${markIn !== null ? "is-on" : ""}`}
                    onClick={() => setMarkIn(Math.round(getCurrentPlayheadMs()))}
                    title="Mark in at the playhead (I)"
                  >
                    In
                  </button>
                  <button
                    type="button"
                    className={`tl-cap-toggle ${markOut !== null ? "is-on" : ""}`}
                    onClick={() => setMarkOut(Math.round(getCurrentPlayheadMs()))}
                    title="Mark out at the playhead (O)"
                  >
                    Out
                  </button>
                </div>
              )}
              {onUpdateEditPlan && typeof burnSubtitles === "boolean" && (
                <button
                  type="button"
                  className={`tl-cap-toggle ${burnSubtitles ? "is-on" : ""}`}
                  onClick={() => onUpdateEditPlan({ burn_subtitles: !burnSubtitles }, true)}
                  title={
                    burnSubtitles
                      ? "Burned-in captions ON (click to turn off — sidecar .srt is always exported)"
                      : "Burned-in captions OFF (sidecar .srt still exported; click to burn captions into video)"
                  }
                >
                  CC {burnSubtitles ? "On" : "Off"}
                </button>
              )}
              {musicFile && onUpdateEditPlan && (
                <div className="tl-music-quick" title={`Music bed: ${shortClipName(musicFile)} — adjust volume & remix audio in ~2s without re-rendering video`}>
                  <span className="tl-music-lbl">Music {Math.round((musicVolume ?? 0.16) * 100)}%</span>
                  <input
                    type="range"
                    min={0}
                    max={0.5}
                    step={0.02}
                    value={musicVolume ?? 0.16}
                    onChange={(e) => onUpdateEditPlan({ music_volume: Number(e.target.value) }, true)}
                    className="tl-music-slider"
                    aria-label="Background music volume"
                  />
                  {hasRenderedVideo && onQuickRemixAudio && (
                    <button
                      type="button"
                      className="tl-remix-btn"
                      disabled={remixingAudio}
                      onClick={() => onQuickRemixAudio(musicVolume ?? 0.16)}
                      title="Fast 2-second audio-only remix onto the rendered video (zero AI tokens)"
                    >
                      {remixingAudio ? "Remixing…" : "Remix 2s"}
                    </button>
                  )}
                </div>
              )}
              {cutWords.length > 0 && <span>{cutWords.length} cuts</span>}
              {zooms.length > 0 && <span className="stat-violet">{zooms.length} zooms</span>}
              {brollClips.length > 0 && <span className="stat-cyan">{brollClips.length} b-roll</span>}
              {motionOverlays.length > 0 && (
                <span className="stat-indigo">{motionOverlays.length} motion</span>
              )}
              {(sfxCues.length > 0 || effects.length > 0) && (
                <span className="stat-emerald">{sfxCues.length + effects.length} cues</span>
              )}
            </div>
          )}
        </div>
      </div>

      <div ref={tracksRef} className="tl-body">
        {markedRange && (
          <div
            className="tl-range-shade"
            aria-hidden
            style={
              {
                "--p0": Math.max(0, Math.min(1, markedRange.start / totalMs)),
                "--p1": Math.max(0, Math.min(1, markedRange.end / totalMs)),
              } as React.CSSProperties
            }
          />
        )}
        {/* Interactive Timecode Ruler */}
        <div className="tl-row tl-ruler-row">
          <div className="tl-label tl-ruler-label">Time</div>
          <div
            className="tl-ruler"
            onPointerDown={(e) => handleTrackPointerDown(e, false)}
            onPointerMove={handleTrackPointerMove}
            onPointerUp={finishTrackScrub}
            onPointerCancel={finishTrackScrub}
          >
            {rulerTicks.map((t) => (
              <span
                key={t.ms}
                className="tl-ruler-tick"
                style={{ left: `${t.pctVal.toFixed(3)}%` }}
              >
                <span className="tl-ruler-mark" />
                {t.pctVal < 95 && <span className="tl-ruler-text">{t.label}</span>}
              </span>
            ))}

            {markIn !== null && <span className="tl-mark in" style={{ left: pct(markIn) }} />}
            {markOut !== null && <span className="tl-mark out" style={{ left: pct(markOut) }} />}

            {hoverPos && !activeZoomDrag && (
              <div
                className="tl-hover-pill"
                style={{ left: `${Math.max(4, Math.min(96, hoverPos.pct))}%` }}
              >
                {formatTimecode(hoverPos.ms)}
              </div>
            )}

            {activeZoomDrag && activeDragMidPct !== null && (
              <div className="tl-hover-pill violet" style={{ left: `${activeDragMidPct}%` }}>
                {formatTimecode(activeZoomDrag.startMs)}–{formatTimecode(activeZoomDrag.endMs)}
              </div>
            )}
          </div>
        </div>

        {/* Row 1 (TOP): Scenes / Video — NEVER puts a .wav audio file under Video! */}
        <div className="tl-row">
          <div className="tl-label">{sourceIsAudio ? "Scenes" : "Video"}</div>
          <div
            className="tl-lane"
            onPointerDown={(e) => handleTrackPointerDown(e, true)}
            onPointerMove={handleTrackPointerMove}
            onPointerUp={finishTrackScrub}
            onPointerCancel={finishTrackScrub}
          >
            {!sourceIsAudio && aRollSpanMs > 0 && !hasVisualScenes && (
              <div
                className={`tl-aroll-bar ${activeSelection === null ? "is-base-active" : ""}`}
                style={{ left: "0%", width: pct(aRollSpanMs) }}
              >
                <span className="tl-aroll-name">{clipDisplayName}</span>
              </div>
            )}
            {sourceIsAudio && !hasVisualScenes && (
              <div className="tl-empty-hint">
                {hasRenderedVideo
                  ? "Rendered video ready · Press C on the frame to direct any edit"
                  : "Scenes appear here live as the Director builds your video"}
              </div>
            )}
            {draftStoryboardScenes.map((sc, i) => (
              <button
                key={`sb-${sc.id || i}`}
                type="button"
                className="tl-block storyboard-draft"
                style={{
                  left: pct(sc.start_ms),
                  width: widthPct(Math.max(500, sc.duration_ms), 3.0),
                }}
                title={`Planned Beat: ${sc.title} (${formatSecShort(sc.start_ms)}–${formatSecShort(
                  sc.start_ms + sc.duration_ms
                )}) · Click to direct this beat`}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={(e) => {
                  e.stopPropagation();
                  onSeekMs(sc.start_ms);
                  onDirectItem?.({
                    id: `sb-${sc.id || i}-${Date.now()}`,
                    kind: "broll",
                    timeMs: sc.start_ms,
                    endMs: sc.start_ms + sc.duration_ms,
                    label: `Beat: ${sc.title}`,
                    detail: sc.kind,
                  });
                }}
              >
                <span className="tl-broll-tag">Beat</span>
                <span className="tl-block-txt">{sc.title}</span>
              </button>
            ))}
            {brollClips.map((b, i) => {
              const selected = isSelected("broll", i);
              return (
                <button
                  key={`broll-${i}`}
                  type="button"
                  className={`tl-block broll ${selected ? "is-selected" : ""}`}
                  style={{
                    left: pct(b.start_ms),
                    width: widthPct(Math.max(500, b.end_ms - b.start_ms), 3.4),
                  }}
                  title={`Scene / B-Roll (${layoutShortLabel(b.layout)}): ${shortClipName(
                    b.file
                  )} · ${formatSecShort(b.start_ms)}–${formatSecShort(b.end_ms)}`}
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation();
                    selectItem({ kind: "broll", index: i });
                    const targetMs = Math.min(b.end_ms, b.start_ms + 120);
                    onSeekMs(targetMs);
                  }}
                >
                  <span className="tl-broll-tag">{layoutShortLabel(b.layout)}</span>
                  <span className="tl-block-txt">{shortClipName(b.file)}</span>
                </button>
              );
            })}
            {motionOverlays.map((o, i) => {
              const selected = isSelected("overlay", i);
              return (
                <button
                  key={`motion-${i}`}
                  type="button"
                  className={`tl-block motion ${selected ? "is-selected" : ""}`}
                  style={{
                    left: pct(o.start_ms),
                    width: widthPct(Math.max(500, o.end_ms - o.start_ms), 2.8),
                  }}
                  title={`Motion Overlay: ${shortClipName(o.clip_path)} · ${formatSecShort(
                    o.start_ms
                  )}–${formatSecShort(o.end_ms)}`}
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation();
                    selectItem({ kind: "overlay", index: i });
                    onSeekMs(o.start_ms);
                  }}
                >
                  <span className="tl-block-txt">{shortClipName(o.clip_path)}</span>
                </button>
              );
            })}
          </div>
        </div>

        {/* Conditional Zoom Lane — only rendered when the project actually uses zooms (no dead empty rows!) */}
        {zooms.length > 0 && (
          <div className="tl-row">
            <div className="tl-label tl-label-with-btn">
              <span>Zoom</span>
              {onAddZoomAtPlayhead && (
                <button
                  type="button"
                  className="tl-lane-add-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    onAddZoomAtPlayhead();
                  }}
                  title="Add smooth camera zoom at playhead"
                  aria-label="Add zoom at playhead"
                >
                  +
                </button>
              )}
            </div>
            <div
              ref={cameraLaneRef}
              className="tl-lane"
              onPointerDown={(e) => handleTrackPointerDown(e, true)}
              onPointerMove={handleTrackPointerMove}
              onPointerUp={finishTrackScrub}
              onPointerCancel={finishTrackScrub}
            >
              {orderedZooms.map(({ kf, idx }, orderIdx) => {
                const isDraggingThis = activeZoomDrag?.idx === idx;
                const startMs = isDraggingThis ? activeZoomDrag.startMs : kf.start_ms;
                const endMs = isDraggingThis ? activeZoomDrag.endMs : kf.end_ms;
                const selected = isSelected("zoom", idx);
                return (
                  <div
                    key={idx}
                    role="button"
                    tabIndex={0}
                    className={`tl-block zoom ${selected ? "selected is-selected" : ""} ${
                      isDraggingThis ? "dragging" : ""
                    }`}
                    style={{
                      left: pct(startMs),
                      width: widthPct(Math.max(MIN_ZOOM_MS, endMs - startMs), 3.2),
                    }}
                    title={`Zoom #${orderIdx + 1}: ${kf.scale.toFixed(2)}× (${formatSecShort(
                      startMs
                    )}–${formatSecShort(endMs)}) · Click to edit, drag to slide, drag edges to resize`}
                    onPointerDown={(e) => startZoomDrag(idx, kf, "move", e)}
                    onPointerMove={moveZoomDrag}
                    onPointerUp={finishZoomDrag}
                    onPointerCancel={finishZoomDrag}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        const holdMs = Math.round(
                          startMs + Math.min(480, Math.max(120, (endMs - startMs) * 0.4))
                        );
                        selectItem({ kind: "zoom", index: idx });
                        onSeekMs(holdMs);
                      }
                    }}
                  >
                    <span
                      className="tl-zoom-handle left"
                      title="Drag to adjust zoom start"
                      onPointerDown={(e) => startZoomDrag(idx, kf, "resize-left", e)}
                      onPointerMove={moveZoomDrag}
                      onPointerUp={finishZoomDrag}
                      onPointerCancel={finishZoomDrag}
                    />
                    <span className="tl-zoom-label">{kf.scale.toFixed(2)}×</span>
                    <span
                      className="tl-zoom-handle right"
                      title="Drag to adjust zoom end"
                      onPointerDown={(e) => startZoomDrag(idx, kf, "resize-right", e)}
                      onPointerMove={moveZoomDrag}
                      onPointerUp={finishZoomDrag}
                      onPointerCancel={finishZoomDrag}
                    />
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Row 2 (BOTTOM): Voice / Audio Waveform + Word Cuts (standard NLE audio position!) */}
        <div className="tl-row">
          <div className="tl-label">{sourceIsAudio ? "Voice" : "Audio"}</div>
          <div
            className="tl-lane"
            onPointerDown={(e) => handleTrackPointerDown(e, true)}
            onPointerMove={handleTrackPointerMove}
            onPointerUp={finishTrackScrub}
            onPointerCancel={finishTrackScrub}
          >
            {aRollSpanMs > 0 && (
              <div
                className={`tl-aroll-bar is-audio-wave ${activeSelection === null ? "is-base-active" : ""}`}
                style={{ left: "0%", width: pct(aRollSpanMs) }}
              >
                <div className={`tl-waveform ${hasRealWave ? "is-real" : ""}`} aria-hidden="true">
                  {effectiveWaveBars.map((h, idx) => (
                    <span key={idx} className="tl-wave-bar" style={{ height: `${h}%` }} />
                  ))}
                </div>
                <span className="tl-aroll-name">{clipDisplayName}</span>
              </div>
            )}
            {cutWords.map((w) => (
              <div
                key={w.id}
                className="tl-cut-mark"
                style={{
                  left: pct(w.start_ms),
                  width: widthPct(Math.max(160, w.end_ms - w.start_ms), 0.45),
                }}
                title={`Cut: "${w.text}" (${formatTimecode(w.start_ms)})`}
              />
            ))}
          </div>
        </div>

        {/* Conditional Music & SFX Row — only shown when music, SFX, or FX exist */}
        {showSecondaryAudioLane && (
          <div className="tl-row">
            <div className="tl-label">Music &amp; FX</div>
            <div
              className="tl-lane"
              onPointerDown={(e) => handleTrackPointerDown(e, true)}
              onPointerMove={handleTrackPointerMove}
              onPointerUp={finishTrackScrub}
              onPointerCancel={finishTrackScrub}
            >
              {musicFile && (
                <div
                  className="tl-music-bed"
                  style={{ left: "0%", width: "100%" }}
                  title={`Background music: ${shortClipName(musicFile)} (${Math.round((musicVolume ?? 0.16) * 100)}%) — Click to ask Director to adjust or swap`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onDirectItem?.({
                      id: `music-${Date.now()}`,
                      kind: "music",
                      timeMs: getCurrentPlayheadMs(),
                      label: `Music: ${shortClipName(musicFile)}`,
                      file: musicFile,
                      detail: `volume=${(musicVolume ?? 0.16).toFixed(2)}`,
                    });
                  }}
                >
                  <span className="tl-music-bed-label">♪ {shortClipName(musicFile)} ({Math.round((musicVolume ?? 0.16) * 100)}%)</span>
                </div>
              )}
              {sfxCues.map((s, i) => {
                const selected = isSelected("sfx", i);
                const label = s.kind.replace(/_real$/i, "");
                return (
                  <button
                    key={`sfx-${i}`}
                    type="button"
                    className={`tl-chip sfx ${selected ? "is-selected" : ""}`}
                    style={{ left: pct(s.at_ms) }}
                    title={`SFX: ${label} @ ${formatSecShort(s.at_ms)}`}
                    onPointerDown={(e) => e.stopPropagation()}
                    onClick={(e) => {
                      e.stopPropagation();
                      selectItem({ kind: "sfx", index: i });
                      onSeekMs(s.at_ms);
                    }}
                  >
                    <span className="tl-chip-text">{label.replace(/_/g, " ")}</span>
                  </button>
                );
              })}
              {effects.map((fx, i) => {
                const selected = isSelected("fx", i);
                return (
                  <button
                    key={`fx-${i}`}
                    type="button"
                    className={`tl-chip fx ${selected ? "is-selected" : ""}`}
                    style={{ left: pct(fx.at_ms) }}
                    title={`FX: ${fx.kind} @ ${formatSecShort(fx.at_ms)}${
                      fx.duration_ms ? ` (${fx.duration_ms}ms)` : ""
                    }`}
                    onPointerDown={(e) => e.stopPropagation()}
                    onClick={(e) => {
                      e.stopPropagation();
                      selectItem({ kind: "fx", index: i });
                      onSeekMs(fx.at_ms);
                    }}
                  >
                    <span className="tl-chip-text">{fx.kind}</span>
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {/* Hover hairline + Unified Single Crisp White Vertical Playhead spanning ruler + all 4 lanes */}
        <div className="tl-playhead-overlay" aria-hidden="true">
          {hoverPos && !isScrubbing && !activeZoomDrag && (
            <div className="tl-hover-line" style={{ left: `${hoverPos.pct.toFixed(3)}%` }} />
          )}
          <TimelinePlayheadNeedle scrubMs={scrubMs} totalMs={totalMs} />
        </div>
      </div>
    </div>
  );
};
