import React, { useEffect, useMemo, useRef, useState } from "react";
import type { ZoomKeyframe } from "./ZoomPicker";

interface WordToken {
  id: string;
  text: string;
  start_ms: number;
  end_ms: number;
  is_filler: boolean;
  cut: boolean;
}

interface Scene {
  id: string;
  title: string;
  animator?: string;
  start_ms: number;
  duration_ms: number;
  rendered_clip?: string;
}

export type CaptionPreset =
  | "hormozi-pop"
  | "karaoke-read"
  | "box-pill"
  | "viral-bounce"
  | "minimal-clean";

interface CompositePlayerProps {
  apiBase: string;
  projectName: string;
  videoUrl: string;
  words: WordToken[];
  scenes: Scene[];
  zooms: ZoomKeyframe[];
  playheadMs: number;
  previewKey: number;
  flipHorizontal: boolean;
  captionStyle: CaptionPreset;
  onToggleFlip: () => void;
  onChangeCaptionStyle: (style: CaptionPreset) => void;
  onTimeUpdateMs: (ms: number) => void;
  onDurationMs: (ms: number) => void;
  onPickZoomPoint?: (cx: number, cy: number, currentMs: number) => void;
}

/**
 * Unified Live Composite Preview Player:
 * Plays your actual recorded video with:
 *   1. Live synced viral karaoke captions overlaid directly on the video
 *   2. Live smooth zoom preview at your zoom keyframes
 *   3. Live motion graphic overlay / cutaway synchronized to timeline timestamps
 *   4. Automatic skip over struck-through (`cut: true`) words during playback
 */
export const CompositePlayer: React.FC<CompositePlayerProps> = ({
  apiBase,
  projectName,
  videoUrl,
  words,
  scenes,
  zooms,
  playheadMs,
  previewKey,
  flipHorizontal,
  captionStyle,
  onToggleFlip,
  onChangeCaptionStyle,
  onTimeUpdateMs,
  onDurationMs,
  onPickZoomPoint,
}) => {
  const [showCaptions, setShowCaptions] = useState(true);
  const [showMotionOverlay, setShowMotionOverlay] = useState(true);
  const [motionOpacity, setMotionOpacity] = useState(0.88);
  const [playing, setPlaying] = useState(false);

  const videoRef = useRef<HTMLVideoElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const [iframeScale, setIframeScale] = useState(0.35);

  useEffect(() => {
    const syncScale = () => {
      if (wrapRef.current) setIframeScale(wrapRef.current.clientWidth / 1920);
    };
    syncScale();
    window.addEventListener("resize", syncScale);
    return () => window.removeEventListener("resize", syncScale);
  }, []);

  // Seek video when user clicks on the bottom Multi-Track Timeline
  useEffect(() => {
    const v = videoRef.current;
    if (!v || !Number.isFinite(playheadMs)) return;
    const diff = Math.abs(v.currentTime * 1000 - playheadMs);
    if (diff > 220) {
      v.currentTime = playheadMs / 1000;
    }
  }, [playheadMs]);

  // Group uncut words according to selected CapCut caption preset (with micro-gap bridging!)
  const captionChunks = useMemo(() => {
    const uncut = words.filter((w) => !w.cut);
    const chunkSize =
      captionStyle === "viral-bounce" ? 2 : captionStyle === "hormozi-pop" ? 3 : captionStyle === "minimal-clean" ? 5 : 4;
    const chunks: Array<{ start_ms: number; end_ms: number; words: WordToken[] }> = [];
    for (let i = 0; i < uncut.length; i += chunkSize) {
      const slice = uncut.slice(i, i + chunkSize);
      if (slice.length) {
        chunks.push({
          start_ms: slice[0].start_ms,
          end_ms: Math.max(slice[slice.length - 1].end_ms, slice[0].start_ms + 260),
          words: slice,
        });
      }
    }
    for (let i = 0; i + 1 < chunks.length; i++) {
      const gap = chunks[i + 1].start_ms - chunks[i].end_ms;
      if (gap > 0 && gap <= 450) chunks[i].end_ms = chunks[i + 1].start_ms;
    }
    return chunks;
  }, [words, captionStyle]);

  const activeCaption = useMemo(
    () => captionChunks.find((c) => playheadMs >= c.start_ms - 80 && playheadMs <= c.end_ms + 180),
    [captionChunks, playheadMs]
  );

  const activeScene = useMemo(
    () =>
      scenes.find(
        (s) =>
          s.rendered_clip?.endsWith(".html") &&
          playheadMs >= s.start_ms &&
          playheadMs <= s.start_ms + s.duration_ms
      ),
    [scenes, playheadMs]
  );

  const activeZoom = useMemo(
    () => zooms.find((z) => playheadMs >= z.start_ms && playheadMs <= z.end_ms),
    [zooms, playheadMs]
  );

  const baseZoom = activeZoom ? `scale(${activeZoom.scale})` : "scale(1)";
  const zoomTransform = flipHorizontal ? `${baseZoom} scaleX(-1)` : baseZoom;
  const zoomOrigin = activeZoom
    ? `${Math.round(activeZoom.cx * 100)}% ${Math.round(activeZoom.cy * 100)}%`
    : "50% 50%";

  const handleTimeUpdate = () => {
    const v = videoRef.current;
    if (!v) return;
    const ms = Math.round(v.currentTime * 1000);
    // Auto-skip struck-through cut words during playback!
    const cutHit = words.find((w) => w.cut && ms >= w.start_ms && ms < w.end_ms - 40);
    if (cutHit) {
      v.currentTime = (cutHit.end_ms + 20) / 1000;
      onTimeUpdateMs(cutHit.end_ms + 20);
      return;
    }
    onTimeUpdateMs(ms);
  };

  return (
    <div className="stack" style={{ gap: 8 }}>
      {/* Live Composite Controls */}
      <div className="row" style={{ fontSize: 12 }}>
        <div className="gap-sm">
          <button
            className="primary"
            style={{ padding: "4px 12px" }}
            disabled={!videoUrl}
            onClick={() => {
              const v = videoRef.current;
              if (!v) return;
              if (v.paused) v.play();
              else v.pause();
            }}
          >
            {playing ? "❚❚ Pause" : "▶ Play Preview"}
          </button>
          <span className="pill">{(playheadMs / 1000).toFixed(2)}s</span>
          {activeScene && <span className="pill ok">Scene: {activeScene.title}</span>}
          {activeZoom && <span className="pill warn">Zoom {activeZoom.scale}x</span>}
        </div>
        <div className="gap-sm">
          <button
            style={{ padding: "3px 8px", fontSize: 11 }}
            className={flipHorizontal ? "primary" : ""}
            title="Mirror / flip camera horizontally (applied to both preview and final export)"
            onClick={onToggleFlip}
          >
            ⇄ Flip Cam{flipHorizontal ? ": On" : ""}
          </button>
          <select
            value={captionStyle}
            onChange={(e) => onChangeCaptionStyle(e.target.value as CaptionPreset)}
            style={{ padding: "3px 7px", fontSize: 11 }}
            title="CapCut-style Caption Preset"
          >
            <option value="hormozi-pop">Popping (Hormozi)</option>
            <option value="karaoke-read">Reading (Karaoke)</option>
            <option value="box-pill">Pill Box (CapCut)</option>
            <option value="viral-bounce">Viral Bounce</option>
            <option value="minimal-clean">Minimal Clean</option>
          </select>
          <button
            style={{ padding: "3px 8px", fontSize: 11 }}
            className={showCaptions ? "primary" : ""}
            onClick={() => setShowCaptions((v) => !v)}
          >
            Captions: {showCaptions ? "On" : "Off"}
          </button>
          <button
            style={{ padding: "3px 8px", fontSize: 11 }}
            className={showMotionOverlay ? "primary" : ""}
            onClick={() => setShowMotionOverlay((v) => !v)}
          >
            Motion: {showMotionOverlay ? "On" : "Off"}
          </button>
          {showMotionOverlay && (
            <input
              type="range"
              min={0.25}
              max={1}
              step={0.05}
              value={motionOpacity}
              title="Motion overlay opacity"
              onChange={(e) => setMotionOpacity(Number(e.target.value))}
              style={{ width: 55, padding: 0 }}
            />
          )}
        </div>
      </div>

      {/* Unified 16:9 Live Stage (Video + Smooth Zoom + Motion Overlay + Live Karaoke Captions) */}
      <div
        ref={wrapRef}
        className="monitor-wrap"
        style={{ cursor: onPickZoomPoint ? "crosshair" : "default" }}
        onClick={(e) => {
          if (!onPickZoomPoint || !wrapRef.current) return;
          const r = wrapRef.current.getBoundingClientRect();
          const cx = Number(Math.max(0.1, Math.min(0.9, (e.clientX - r.left) / r.width)).toFixed(2));
          const cy = Number(Math.max(0.1, Math.min(0.9, (e.clientY - r.top) / r.height)).toFixed(2));
          onPickZoomPoint(cx, cy, playheadMs);
        }}
      >
        {videoUrl ? (
          <video
            ref={videoRef}
            key={videoUrl}
            src={videoUrl}
            playsInline
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
            onTimeUpdate={handleTimeUpdate}
            onLoadedMetadata={(e) => {
              const dur = (e.currentTarget.duration || 0) * 1000;
              if (dur > 0) onDurationMs(Math.round(dur));
            }}
            style={{
              width: "100%",
              height: "100%",
              objectFit: "contain",
              background: "#000",
              transform: zoomTransform,
              transformOrigin: zoomOrigin,
              transition: "transform 350ms cubic-bezier(0.4, 0, 0.2, 1)",
            }}
          />
        ) : (
          <div style={{ height: "100%", display: "grid", placeItems: "center" }} className="muted">
            Select a recorded video from the Media Bin on the left to preview it live with captions &amp; motion overlays.
          </div>
        )}

        {/* Synced Motion Scene Overlay */}
        {showMotionOverlay && activeScene?.rendered_clip && (
          <iframe
            key={`${activeScene.id}-${previewKey}`}
            src={`${apiBase}/media/${projectName}/${activeScene.rendered_clip}`}
            title={activeScene.title}
            className="iframe-scaler"
            style={{
              transform: `scale(${iframeScale})`,
              opacity: motionOpacity,
              pointerEvents: "none",
            }}
          />
        )}

        {/* Live CapCut-Style Auto-Fit Captions Overlay */}
        {showCaptions && activeCaption && (
          <div
            style={{
              position: "absolute",
              left: "7%",
              right: "7%",
              bottom: "9%",
              textAlign: "center",
              pointerEvents: "none",
              zIndex: 10,
            }}
          >
            <div
              style={{
                display: "inline-flex",
                flexWrap: "wrap",
                justifyContent: "center",
                maxWidth: "100%",
                gap: "4px 9px",
                padding: captionStyle === "box-pill" ? "7px 16px" : "4px 10px",
                borderRadius: 10,
                background: captionStyle === "box-pill" ? "rgba(9, 11, 16, 0.86)" : "transparent",
              }}
            >
              {activeCaption.words.map((w) => {
                const isSpeaking = playheadMs >= w.start_ms && playheadMs <= w.end_ms + 90;
                const upper = captionStyle === "hormozi-pop" || captionStyle === "viral-bounce";
                const accent = captionStyle === "hormozi-pop" ? "#FACC15" : "#6EE7B7";
                return (
                  <span
                    key={w.id}
                    style={{
                      fontSize: captionStyle === "minimal-clean" ? 17 : captionStyle === "viral-bounce" ? 24 : 21,
                      fontWeight: captionStyle === "minimal-clean" ? 600 : 900,
                      textTransform: upper ? "uppercase" : "none",
                      letterSpacing: "-0.01em",
                      color: captionStyle === "minimal-clean" ? "#F8FAFC" : isSpeaking ? accent : "#FFFFFF",
                      textShadow: "0 2px 10px rgba(0,0,0,0.98), 0 0 3px rgba(0,0,0,0.95)",
                      transform: isSpeaking && upper ? "scale(1.14)" : isSpeaking ? "scale(1.05)" : "scale(1)",
                      transition: "transform 75ms ease, color 75ms ease",
                    }}
                  >
                    {w.text}
                  </span>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
