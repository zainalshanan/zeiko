import React, { useCallback, useEffect, useRef, useState } from "react";
import { Columns2, Pause, Play, SlidersHorizontal, Volume2, X } from "lucide-react";
import { formatTimecode } from "./types";

export interface CompareSource {
  id: string;
  label: string;
  url: string;
}

interface ComparePlayerProps {
  sources: CompareSource[];
  aspectRatio: string;
  onClose: () => void;
}

export const ComparePlayer: React.FC<ComparePlayerProps> = ({
  sources,
  aspectRatio,
  onClose,
}) => {
  // Default: B = newest render (index 0), A = previous render or raw (index 1)
  const [afterId, setAfterId] = useState<string>(() => sources[0]?.id ?? "");
  const [beforeId, setBeforeId] = useState<string>(() => sources[1]?.id ?? sources[0]?.id ?? "");
  const [layout, setLayout] = useState<"wipe" | "side">("wipe");
  const [splitPct, setSplitPct] = useState<number>(50);
  const [audioSide, setAudioSide] = useState<"before" | "after">("after");
  const [playing, setPlaying] = useState<boolean>(false);
  const [currentMs, setCurrentMs] = useState<number>(0);
  const [durationMs, setDurationMs] = useState<number>(0);

  const beforeRef = useRef<HTMLVideoElement>(null);
  const afterRef = useRef<HTMLVideoElement>(null);
  const frameRef = useRef<HTMLDivElement>(null);
  const draggingSplitRef = useRef(false);

  const beforeSrc = sources.find((s) => s.id === beforeId) ?? sources[1] ?? sources[0];
  const afterSrc = sources.find((s) => s.id === afterId) ?? sources[0];

  useEffect(() => {
    if (!sources.some((s) => s.id === afterId) && sources[0]) setAfterId(sources[0].id);
    if (!sources.some((s) => s.id === beforeId) && (sources[1] || sources[0])) {
      setBeforeId((sources[1] ?? sources[0]).id);
    }
  }, [sources, afterId, beforeId]);

  const syncPlayState = useCallback((wantPlay: boolean) => {
    const a = beforeRef.current;
    const b = afterRef.current;
    if (!a || !b) return;
    if (wantPlay) {
      const t = b.currentTime || 0;
      if (Math.abs(a.currentTime - t) > 0.06) {
        try { a.currentTime = Math.min(t, a.duration || t); } catch { /* ignore */ }
      }
      void b.play().catch(() => {});
      void a.play().catch(() => {});
      setPlaying(true);
    } else {
      a.pause();
      b.pause();
      setPlaying(false);
    }
  }, []);

  const seekBoth = useCallback((ms: number) => {
    const sec = Math.max(0, ms / 1000);
    const a = beforeRef.current;
    const b = afterRef.current;
    if (b) {
      try { b.currentTime = b.duration ? Math.min(sec, b.duration) : sec; } catch { /* ignore */ }
    }
    if (a) {
      try { a.currentTime = a.duration ? Math.min(sec, a.duration) : sec; } catch { /* ignore */ }
    }
    setCurrentMs(ms);
  }, []);

  useEffect(() => {
    const a = beforeRef.current;
    const b = afterRef.current;
    if (a) a.muted = audioSide !== "before";
    if (b) b.muted = audioSide !== "after";
  }, [audioSide, beforeSrc?.url, afterSrc?.url]);

  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const a = beforeRef.current;
      const b = afterRef.current;
      if (b && !b.paused) {
        const ms = b.currentTime * 1000;
        setCurrentMs(ms);
        if (a && !a.seeking && Math.abs(a.currentTime - b.currentTime) > 0.1) {
          try {
            a.currentTime = a.duration ? Math.min(b.currentTime, a.duration) : b.currentTime;
          } catch { /* ignore */ }
        }
      }
      raf = requestAnimationFrame(tick);
    };
    if (playing) raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (e.code === "Space") {
        e.preventDefault();
        syncPlayState(!playing);
      } else if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [playing, syncPlayState, onClose]);

  const updateSplitFromClientX = (clientX: number) => {
    const rect = frameRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return;
    const pct = Math.max(4, Math.min(96, ((clientX - rect.left) / rect.width) * 100));
    setSplitPct(pct);
  };

  const ratioClass =
    aspectRatio === "16:9" ? "ratio-16x9" : aspectRatio === "1:1" ? "ratio-1x1" : aspectRatio === "4:5" ? "ratio-4x5" : "ratio-9x16";

  return (
    <div className="compare-stage">
      <div className="compare-toolbar">
        <div className="compare-pickers">
          <label className="compare-pick">
            <span className="compare-tag before">Before</span>
            <select
              value={beforeSrc?.id ?? ""}
              onChange={(e) => {
                syncPlayState(false);
                setBeforeId(e.target.value);
              }}
            >
              {sources.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.label}
                </option>
              ))}
            </select>
          </label>
          <span className="compare-vs">vs</span>
          <label className="compare-pick">
            <span className="compare-tag after">After</span>
            <select
              value={afterSrc?.id ?? ""}
              onChange={(e) => {
                syncPlayState(false);
                setAfterId(e.target.value);
              }}
            >
              {sources.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.label}
                </option>
              ))}
            </select>
          </label>
        </div>

        <div className="compare-actions">
          <button
            type="button"
            className={`compare-chip ${layout === "wipe" ? "active" : ""}`}
            onClick={() => setLayout("wipe")}
            title="Split-screen wipe slider"
          >
            <SlidersHorizontal size={12} /> Wipe
          </button>
          <button
            type="button"
            className={`compare-chip ${layout === "side" ? "active" : ""}`}
            onClick={() => setLayout("side")}
            title="Side-by-side view"
          >
            <Columns2 size={12} /> Side
          </button>
          <button
            type="button"
            className="compare-chip"
            onClick={() => setAudioSide((s) => (s === "after" ? "before" : "after"))}
            title="Switch which video plays audio"
          >
            <Volume2 size={12} /> Audio: {audioSide === "after" ? "After" : "Before"}
          </button>
          <button type="button" className="compare-close" onClick={onClose} title="Exit Compare (Esc)">
            <X size={14} />
          </button>
        </div>
      </div>

      <div className={`compare-canvas ${layout}`}>
        {layout === "wipe" ? (
          <div
            ref={frameRef}
            className={`compare-wipe-frame ${ratioClass}`}
            onPointerDown={(e) => {
              draggingSplitRef.current = true;
              (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
              updateSplitFromClientX(e.clientX);
            }}
            onPointerMove={(e) => {
              if (draggingSplitRef.current) updateSplitFromClientX(e.clientX);
            }}
            onPointerUp={() => {
              draggingSplitRef.current = false;
            }}
          >
            <video
              ref={afterRef}
              src={afterSrc?.url}
              className="compare-vid"
              playsInline
              onLoadedMetadata={(e) => {
                const dur = Math.round((e.currentTarget.duration || 0) * 1000);
                if (dur > 0) setDurationMs(dur);
              }}
              onEnded={() => setPlaying(false)}
            />
            <video
              ref={beforeRef}
              src={beforeSrc?.url}
              className="compare-vid compare-vid-top"
              style={{ clipPath: `inset(0 ${100 - splitPct}% 0 0)` }}
              playsInline
              muted={audioSide !== "before"}
            />
            <div className="compare-divider" style={{ left: `${splitPct}%` }}>
              <div className="compare-handle" aria-hidden="true">
                ‹ ›
              </div>
            </div>
            <span className="compare-corner left">Before</span>
            <span className="compare-corner right">After</span>
          </div>
        ) : (
          <div className="compare-side-grid">
            <div className={`compare-side-cell ${ratioClass}`}>
              <video
                ref={beforeRef}
                src={beforeSrc?.url}
                className="compare-vid"
                playsInline
                muted={audioSide !== "before"}
              />
              <span className="compare-corner left">Before</span>
            </div>
            <div className={`compare-side-cell ${ratioClass}`}>
              <video
                ref={afterRef}
                src={afterSrc?.url}
                className="compare-vid"
                playsInline
                onLoadedMetadata={(e) => {
                  const dur = Math.round((e.currentTarget.duration || 0) * 1000);
                  if (dur > 0) setDurationMs(dur);
                }}
                onEnded={() => setPlaying(false)}
              />
              <span className="compare-corner right">After</span>
            </div>
          </div>
        )}
      </div>

      <div className="compare-transport">
        <button
          type="button"
          className="compare-play"
          onClick={() => syncPlayState(!playing)}
          aria-label={playing ? "Pause" : "Play"}
        >
          {playing ? <Pause size={14} /> : <Play size={14} />}
        </button>
        <input
          type="range"
          min={0}
          max={Math.max(durationMs, 100)}
          value={Math.min(currentMs, Math.max(durationMs, 100))}
          onChange={(e) => seekBoth(Number(e.target.value))}
          className="compare-scrubber"
        />
        <span className="compare-time">
          {formatTimecode(currentMs)} / {formatTimecode(durationMs)}
        </span>
      </div>
    </div>
  );
};
