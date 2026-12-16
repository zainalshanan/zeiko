import React, { useRef, useState } from "react";

export interface ZoomKeyframe {
  start_ms: number;
  end_ms: number;
  cx: number;
  cy: number;
  scale: number;
  easing?: string;
}

interface ZoomPickerProps {
  videoUrl: string;
  sourceFilename: string;
  keyframes: ZoomKeyframe[];
  busy: boolean;
  onAddZoom: (kf: ZoomKeyframe) => Promise<void>;
  onDeleteZoom: (idx: number) => Promise<void>;
  onApplyZooms: () => Promise<void>;
}

/**
 * Screen-Studio-style Click-on-Video Zoom Picker:
 * Click anywhere on the video frame to place the focal crosshair (cx, cy),
 * set start/end seconds & scale, then render smooth FFmpeg zoom-ins.
 */
export const ZoomPicker: React.FC<ZoomPickerProps> = ({
  videoUrl,
  sourceFilename,
  keyframes,
  busy,
  onAddZoom,
  onDeleteZoom,
  onApplyZooms,
}) => {
  const [cx, setCx] = useState(0.5);
  const [cy, setCy] = useState(0.4);
  const [startSec, setStartSec] = useState(1.2);
  const [endSec, setEndSec] = useState(4.2);
  const [scale, setScale] = useState(1.65);
  const overlayRef = useRef<HTMLDivElement>(null);

  const handleFrameClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = overlayRef.current?.getBoundingClientRect();
    if (!rect) return;
    const nx = Math.max(0.1, Math.min(0.9, (e.clientX - rect.left) / rect.width));
    const ny = Math.max(0.1, Math.min(0.9, (e.clientY - rect.top) / rect.height));
    setCx(Number(nx.toFixed(2)));
    setCy(Number(ny.toFixed(2)));
  };

  return (
    <div className="card stack">
      <div className="row">
        <div>
          <strong>Recording Preview &amp; Click-to-Zoom Picker</strong>
          <div className="muted" style={{ fontSize: 12 }}>
            Click anywhere on the video frame to set the zoom target crosshair (<code>{Math.round(cx * 100)}%</code>, <code>{Math.round(cy * 100)}%</code>).
          </div>
        </div>
        {sourceFilename && (
          <button className="primary" disabled={busy} onClick={onApplyZooms}>
            {busy ? "Rendering..." : "Apply Smooth Zooms"}
          </button>
        )}
      </div>

      {videoUrl ? (
        <div
          ref={overlayRef}
          onClick={handleFrameClick}
          style={{
            position: "relative",
            width: "100%",
            borderRadius: 10,
            overflow: "hidden",
            background: "#000",
            cursor: "crosshair",
            border: "1px solid var(--border)",
          }}
        >
          <video
            key={videoUrl}
            src={videoUrl}
            controls
            onClick={(e) => e.stopPropagation()}
            style={{ width: "100%", maxHeight: 380, display: "block" }}
          />
          {/* Crosshair Target Overlay */}
          <div
            style={{
              position: "absolute",
              left: `${cx * 100}%`,
              top: `${cy * 100}%`,
              transform: "translate(-50%, -50%)",
              width: 34,
              height: 34,
              borderRadius: "50%",
              border: "2px solid var(--accent)",
              background: "rgba(110, 231, 183, 0.2)",
              boxShadow: "0 0 14px rgba(110, 231, 183, 0.7)",
              pointerEvents: "none",
              display: "grid",
              placeItems: "center",
              fontSize: 10,
              color: "#fff",
              fontWeight: 700,
            }}
          >
            {scale}x
          </div>
        </div>
      ) : (
        <div className="muted" style={{ padding: "24px 0" }}>
          Record in-app, drop a video, or auto-capture a website to preview and click-to-zoom here.
        </div>
      )}

      {sourceFilename && (
        <div className="row" style={{ flexWrap: "wrap", gap: 8 }}>
          <label className="gap-sm muted" style={{ fontSize: 12 }}>
            Start(s)
            <input
              type="number"
              step={0.2}
              min={0}
              value={startSec}
              onChange={(e) => setStartSec(Number(e.target.value))}
              style={{ width: 68 }}
            />
          </label>
          <label className="gap-sm muted" style={{ fontSize: 12 }}>
            End(s)
            <input
              type="number"
              step={0.2}
              min={0.5}
              value={endSec}
              onChange={(e) => setEndSec(Number(e.target.value))}
              style={{ width: 68 }}
            />
          </label>
          <label className="gap-sm muted" style={{ fontSize: 12 }}>
            Zoom
            <select value={scale} onChange={(e) => setScale(Number(e.target.value))}>
              <option value={1.35}>1.35x</option>
              <option value={1.65}>1.65x</option>
              <option value={1.9}>1.9x</option>
              <option value={2.2}>2.2x</option>
            </select>
          </label>
          <button
            disabled={busy}
            onClick={() =>
              onAddZoom({
                start_ms: Math.round(startSec * 1000),
                end_ms: Math.round(Math.max(startSec + 0.5, endSec) * 1000),
                cx,
                cy,
                scale,
              })
            }
          >
            + Add Zoom Keyframe
          </button>
        </div>
      )}

      {keyframes.length > 0 && (
        <div className="stack" style={{ gap: 6 }}>
          <div className="muted" style={{ fontSize: 11 }}>
            Saved Zoom Keyframes ({keyframes.length})
          </div>
          {keyframes.map((kf, i) => (
            <div
              key={i}
              className="row"
              style={{
                padding: "6px 10px",
                borderRadius: 7,
                background: "var(--bg)",
                border: "1px solid var(--border)",
                fontSize: 12,
              }}
            >
              <span>
                <strong>{kf.scale}x</strong> &middot; {(kf.start_ms / 1000).toFixed(1)}s–{(kf.end_ms / 1000).toFixed(1)}s
                &nbsp;@ ({Math.round(kf.cx * 100)}%, {Math.round(kf.cy * 100)}%)
              </span>
              <button
                style={{ padding: "2px 8px", fontSize: 11, color: "var(--danger)" }}
                onClick={() => onDeleteZoom(i)}
              >
                Remove
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
