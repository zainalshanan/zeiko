import React, { useEffect, useRef, useState } from "react";
import {
  Captions,
  Download,
  FileAudio,
  FileVideo,
  Globe,
  Loader2,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Search,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import {
  formatTimecode,
  isAudioFilename,
  type AssetReviewItem,
  type AssetVerdict,
  type AudioLibraryItem,
  type BrollLayout,
  type CaptionPreset,
  type ColorGrade,
  type EditPlan,
  type FrameFitMode,
  type RawFile,
  type ZoomKeyframe,
} from "./types";
import { confirmDialog } from "./ui";

export type InspectorSection = "media" | "frame" | "zooms" | "captions" | "audio";

interface EditInspectorProps {
  apiBase: string;
  section: InspectorSection;
  onSectionChange: (s: InspectorSection) => void;
  rawFiles: RawFile[];
  selectedSourceFile: string;
  editPlan: EditPlan;
  zooms: ZoomKeyframe[];
  playheadMs: number;
  audioLibrary: AudioLibraryItem[];
  busy: boolean;
  onSelectClip: (filename: string, url: string) => void;
  onDeleteClip: (filename: string) => void;
  onTranscribeClip: (filename: string) => void;
  onUploadFile: (file: File) => void;
  onCaptureWebsite: (url: string, preset: string, durationSec: number) => void;
  onUpdateEditPlan: (patch: Partial<EditPlan>, persist?: boolean) => void;
  onAddZoomHere: () => void;
  onUpdateZoomScale: (idx: number, scale: number) => void;
  onDeleteZoom: (idx: number) => void;
  onSeekZoom: (idx: number) => void;
  onBakeSmoothZooms: () => void;
  onFetchSfx: (query: string) => Promise<void>;
  /** The director's review of each uploaded file (ad maker), if one exists. */
  assetReview?: AssetReviewItem[];
  onOverrideVerdict?: (file: string, verdict: AssetVerdict | "") => void;
  hasRenderedVideo?: boolean;
  remixingAudio?: boolean;
  onQuickRemixAudio?: (musicVolume: number) => void;
}

const VERDICTS: Array<{ id: AssetVerdict; label: string; tone: string }> = [
  { id: "use", label: "Use", tone: "ok" },
  { id: "trim", label: "Trim", tone: "accent" },
  { id: "remake", label: "Remake", tone: "warn" },
  { id: "skip", label: "Skip", tone: "err" },
];

function reviewFor(review: AssetReviewItem[] | undefined, filename: string): AssetReviewItem | undefined {
  return review?.find((r) => (r.file.split(/[\\/]/).pop() ?? r.file) === filename);
}

const SECTIONS: Array<{ id: InspectorSection; label: string }> = [
  { id: "media", label: "Media" },
  { id: "frame", label: "Frame" },
  { id: "zooms", label: "Zooms" },
  { id: "captions", label: "Captions" },
  { id: "audio", label: "Audio" },
];

const COLOR_GRADES: Array<{ id: ColorGrade; label: string; swatch: string }> = [
  { id: "none", label: "None", swatch: "linear-gradient(135deg, #52525b, #27272a)" },
  { id: "cinematic", label: "Cinematic", swatch: "linear-gradient(135deg, #0ea5e9, #f59e0b)" },
  { id: "moody", label: "Moody", swatch: "linear-gradient(135deg, #1e1b4b, #334155)" },
  { id: "vibrant", label: "Vibrant", swatch: "linear-gradient(135deg, #10b981, #f43f5e)" },
  { id: "warm", label: "Warm", swatch: "linear-gradient(135deg, #f97316, #fbbf24)" },
];

const FRAME_FIT_MODES: Array<{ id: FrameFitMode; label: string; title: string }> = [
  { id: "fill", label: "Fill", title: "Crop to fill the frame edge to edge" },
  { id: "fit-blur", label: "Blur", title: "Fit inside a blurred copy of the video" },
  { id: "fit-dark", label: "Dark", title: "Fit inside a dark backdrop" },
];

const CAPTION_CARDS: Array<{ id: CaptionPreset; label: string; desc: string }> = [
  { id: "hormozi-pop", label: "Pop", desc: "Bold, highlighted punch words" },
  { id: "karaoke-read", label: "Karaoke", desc: "Active word lights up" },
  { id: "box-pill", label: "Pill", desc: "Words on a frosted pill" },
  { id: "viral-bounce", label: "Bounce", desc: "Two words at a time" },
  { id: "minimal-clean", label: "Minimal", desc: "Understated lower line" },
  { id: "editorial-sub", label: "Editorial", desc: "Subtle cinema lower bar" },
];

const BROLL_LAYOUTS: Array<{ id: BrollLayout; label: string; glyph: React.CSSProperties[] }> = [
  { id: "fullscreen", label: "Full", glyph: [{ inset: 0 }] },
  { id: "split-top", label: "Split", glyph: [{ left: 0, right: 0, top: 0, height: "50%" }] },
  { id: "pip-corner", label: "Corner", glyph: [{ right: 2, bottom: 2, width: "45%", height: "28%" }] },
  { id: "card-top", label: "Card", glyph: [{ left: 2, right: 2, top: 3, height: "36%", borderRadius: 2 }] },
  { id: "before-after", label: "Before / after", glyph: [{ left: 0, right: 0, bottom: 0, height: "50%" }] },
  { id: "wipe-reveal", label: "Wipe", glyph: [{ left: 0, top: 0, bottom: 0, width: "55%" }] },
];

const VISUAL_FX_PRESETS: Array<{ kind: string; label: string; durationMs: number }> = [
  { kind: "flash", label: "Flash", durationMs: 250 },
  { kind: "bw-punch", label: "B&W punch", durationMs: 700 },
  { kind: "shake", label: "Shake", durationMs: 400 },
  { kind: "whip-zoom", label: "Whip zoom", durationMs: 450 },
  { kind: "film-grain", label: "Film grain", durationMs: 3000 },
  { kind: "rgb-split", label: "RGB split", durationMs: 450 },
];

const CaptionSample: React.FC<{ id: CaptionPreset }> = ({ id }) => (
  <div className={`caption-preview-stage preset-${id}`} style={{ height: "100%", width: "100%" }}>
    {id === "hormozi-pop" && (
      <div className="cap-prev-hormozi"><span>GO</span><span className="hl">VIRAL</span><span>NOW</span></div>
    )}
    {id === "karaoke-read" && (
      <div className="cap-prev-karaoke"><span>Watch</span><span className="hl">this</span><span>work</span></div>
    )}
    {id === "box-pill" && (
      <div className="cap-prev-pill"><span>Booked</span><span className="hl">12</span><span>clients</span></div>
    )}
    {id === "viral-bounce" && (
      <div className="cap-prev-bounce"><span className="hl">BOOM</span><span>DONE</span></div>
    )}
    {id === "minimal-clean" && <div className="cap-prev-minimal">Clean modern editorial line</div>}
  </div>
);

export const EditInspector: React.FC<EditInspectorProps> = ({
  apiBase,
  section,
  onSectionChange,
  rawFiles,
  selectedSourceFile,
  editPlan,
  zooms,
  playheadMs,
  audioLibrary,
  busy,
  onSelectClip,
  onDeleteClip,
  onTranscribeClip,
  onUploadFile,
  onCaptureWebsite,
  onUpdateEditPlan,
  onAddZoomHere,
  onUpdateZoomScale,
  onDeleteZoom,
  onSeekZoom,
  onBakeSmoothZooms,
  onFetchSfx,
  assetReview,
  onOverrideVerdict,
  hasRenderedVideo,
  remixingAudio,
  onQuickRemixAudio,
}) => {
  const [captureUrl, setCaptureUrl] = useState("");
  const [capturePreset, setCapturePreset] = useState("mobile-9x16");
  const [captureDuration, setCaptureDuration] = useState(8);
  const [sfxQuery, setSfxQuery] = useState("");
  const [sfxFilter, setSfxFilter] = useState("");
  const [sfxFetching, setSfxFetching] = useState(false);
  const [playingAudioId, setPlayingAudioId] = useState<string | null>(null);
  const [brollPickFile, setBrollPickFile] = useState("");
  const [dropOver, setDropOver] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);

  const stopAudition = () => {
    const cur = audioRef.current;
    if (cur) {
      cur.onended = null;
      cur.onerror = null;
      cur.pause();
      audioRef.current = null;
    }
    setPlayingAudioId(null);
  };

  useEffect(() => {
    if (section !== "audio") stopAudition();
  }, [section]);

  useEffect(() => () => stopAudition(), []);

  const auditionAudio = (item: AudioLibraryItem) => {
    const wasSame = playingAudioId === item.file;
    stopAudition();
    if (wasSame) return;
    const audio = new Audio(item.url.startsWith("http") ? item.url : `${apiBase}${item.url}`);
    audioRef.current = audio;
    setPlayingAudioId(item.file);
    const clear = () => {
      if (audioRef.current === audio) {
        audioRef.current = null;
        setPlayingAudioId(null);
      }
    };
    audio.onended = clear;
    audio.onerror = clear;
    audio.play().catch(clear);
  };

  const sfxItems = audioLibrary.filter((a) => a.category === "sfx");
  const musicItems = audioLibrary.filter((a) => a.category === "music");
  const filteredSfx = sfxFilter.trim()
    ? sfxItems.filter((s) => s.name.toLowerCase().includes(sfxFilter.trim().toLowerCase()))
    : sfxItems;
  const videoRawFiles = rawFiles.filter((f) => /\.(mp4|mov|webm)$/i.test(f.name));
  const candidateBrollFiles = videoRawFiles.filter((f) => f.name !== selectedSourceFile);
  const activeGrade: ColorGrade = editPlan.color_grade ?? "none";
  const playheadLabel = formatTimecode(playheadMs);

  const setBrollLayout = (index: number, layout: BrollLayout) =>
    onUpdateEditPlan({ broll_clips: editPlan.broll_clips.map((b, i) => (i === index ? { ...b, layout } : b)) }, true);
  const setBrollTransition = (index: number, tr: string) =>
    onUpdateEditPlan(
      {
        broll_clips: editPlan.broll_clips.map((b, i) =>
          i === index
            ? {
                ...b,
                transition_in: tr === "cut" ? undefined : (tr as "fade" | "slide-left" | "slide-right" | "slide-up"),
                transition_out: tr === "fade" ? "fade" : undefined,
              }
            : b
        ),
      },
      true
    );
  const removeBroll = (index: number) =>
    onUpdateEditPlan({ broll_clips: editPlan.broll_clips.filter((_, i) => i !== index) }, true);
  const addBrollAtPlayhead = () => {
    const pick = brollPickFile || candidateBrollFiles[0]?.name || videoRawFiles[0]?.name;
    if (!pick) return;
    const rel = pick.startsWith("raw/") ? pick : `raw/${pick}`;
    onUpdateEditPlan(
      {
        broll_clips: [
          ...editPlan.broll_clips,
          { file: rel, start_ms: playheadMs, end_ms: playheadMs + 4000, layout: "split-top" as BrollLayout },
        ],
      },
      true
    );
  };
  const dropSfx = (name: string) => {
    const stem = name.replace(/\.(mp3|wav|ogg)$/i, "");
    onUpdateEditPlan(
      { sfx_cues: [...editPlan.sfx_cues, { kind: stem, at_ms: playheadMs, volume: 0.28 }].sort((a, b) => a.at_ms - b.at_ms) },
      true
    );
  };
  const removeSfx = (index: number) => onUpdateEditPlan({ sfx_cues: editPlan.sfx_cues.filter((_, i) => i !== index) }, true);
  const dropFx = (kind: string, durationMs: number) =>
    onUpdateEditPlan(
      {
        effects: [...editPlan.effects, { kind, at_ms: Math.max(0, Math.round(playheadMs)), duration_ms: durationMs }].sort(
          (a, b) => a.at_ms - b.at_ms
        ),
      },
      true
    );
  const removeFx = (index: number) => onUpdateEditPlan({ effects: editPlan.effects.filter((_, i) => i !== index) }, true);

  const counts: Partial<Record<InspectorSection, number>> = {
    media: rawFiles.length,
    zooms: zooms.length,
    audio: editPlan.sfx_cues.length + (editPlan.music_file ? 1 : 0),
  };

  return (
    <div className="inspector">
      <div className="inspector-sections" role="tablist" aria-label="Properties">
        {SECTIONS.map((s) => (
          <button
            key={s.id}
            type="button"
            role="tab"
            aria-selected={section === s.id}
            className={`seg-btn ${section === s.id ? "active" : ""}`}
            onClick={() => onSectionChange(s.id)}
          >
            {s.label}
            {counts[s.id] ? <span className="seg-count">{counts[s.id]}</span> : null}
          </button>
        ))}
      </div>

      <div className="inspector-body">
        {/* ---------------- MEDIA ---------------- */}
        {section === "media" && (
          <>
            <div
              className={`dropzone ${dropOver ? "over" : ""}`}
              role="button"
              tabIndex={0}
              onClick={() => fileInputRef.current?.click()}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && fileInputRef.current?.click()}
              onDragOver={(e) => {
                if (!e.dataTransfer?.types?.includes("Files")) return;
                e.preventDefault();
                setDropOver(true);
              }}
              onDragLeave={() => setDropOver(false)}
              onDrop={(e) => {
                e.preventDefault();
                setDropOver(false);
                Array.from(e.dataTransfer.files ?? []).forEach((f) => onUploadFile(f));
              }}
            >
              <Upload size={18} />
              <span><strong>Add media</strong> — drop files or click to browse</span>
              <span style={{ fontSize: 12, color: "var(--text-3)" }}>Video, audio or .srt subtitles</span>
              <input
                ref={fileInputRef}
                type="file"
                multiple
                accept=".mp4,.mov,.webm,.mkv,.wav,.mp3,.m4a,.srt"
                hidden
                onChange={(e) => {
                  Array.from(e.target.files ?? []).forEach((f) => onUploadFile(f));
                  e.target.value = "";
                }}
              />
            </div>

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">In this project</span>
                <span className="insp-meta">{rawFiles.length} file{rawFiles.length === 1 ? "" : "s"}</span>
              </div>
              {rawFiles.length === 0 ? (
                <span className="insp-hint">Nothing yet. Record in Capture, or add files above.</span>
              ) : (
                <div className="insp-list">
                  {rawFiles.map((f) => {
                    const active = f.name === selectedSourceFile;
                    const audio = isAudioFilename(f.name);
                    const rv = reviewFor(assetReview, f.name);
                    const shown = rv ? rv.user_verdict ?? rv.verdict : undefined;
                    const tone = VERDICTS.find((v) => v.id === shown)?.tone ?? "";
                    return (
                      <div key={f.name} className={`insp-item ${active ? "active" : ""}`}>
                        <span className="insp-item-icon">{audio ? <FileAudio size={15} /> : <FileVideo size={15} />}</span>
                        <button
                          type="button"
                          className="insp-item-main"
                          onClick={() => onSelectClip(f.name, f.url)}
                          title={active ? "Main clip being edited" : "Edit this clip"}
                        >
                          <span className="insp-item-title">{f.name}</span>
                          <span className="insp-item-sub">
                            {active ? "Main clip" : "Click to edit"}
                            {f.size_bytes ? ` · ${(f.size_bytes / (1024 * 1024)).toFixed(1)} MB` : ""}
                          </span>
                          {rv?.reason && (
                            <span className="insp-item-sub verdict-reason">
                              {rv.user_verdict ? "Your call. Director said: " : ""}
                              {rv.reason}
                            </span>
                          )}
                        </button>
                        {rv && onOverrideVerdict && (
                          <select
                            className={`verdict-select tone-${tone}`}
                            value={shown}
                            title="The director's verdict on this file. Change it and the director follows yours."
                            aria-label={`Verdict for ${f.name}`}
                            onChange={(e) =>
                              onOverrideVerdict(f.name, e.target.value === rv.verdict ? "" : (e.target.value as AssetVerdict))
                            }
                          >
                            {VERDICTS.map((v) => (
                              <option key={v.id} value={v.id}>{v.label}</option>
                            ))}
                          </select>
                        )}
                        <button
                          type="button"
                          className="icon-btn sm"
                          disabled={busy}
                          title="Transcribe (creates captions and the transcript)"
                          aria-label={`Transcribe ${f.name}`}
                          onClick={() => onTranscribeClip(f.name)}
                        >
                          <Captions size={14} />
                        </button>
                        <button
                          type="button"
                          className="icon-btn sm"
                          title="Delete file"
                          aria-label={`Delete ${f.name}`}
                          onClick={async () => {
                            const ok = await confirmDialog({
                              title: `Delete ${f.name}?`,
                              body: "The file is removed from this project's folder. This can't be undone.",
                              confirmLabel: "Delete",
                              danger: true,
                            });
                            if (ok) onDeleteClip(f.name);
                          }}
                        >
                          <Trash2 size={14} />
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            <div className="insp-divider" />

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">B-roll on top</span>
                <span className="insp-meta">at {playheadLabel}</span>
              </div>
              {videoRawFiles.length === 0 ? (
                <span className="insp-hint">Add a second video (a screen capture, product shot…) to place it over your main clip.</span>
              ) : (
                <div style={{ display: "flex", gap: 6 }}>
                  <select
                    value={brollPickFile || candidateBrollFiles[0]?.name || videoRawFiles[0]?.name || ""}
                    onChange={(e) => setBrollPickFile(e.target.value)}
                    style={{ flex: 1, minWidth: 0 }}
                    aria-label="Clip to place as b-roll"
                  >
                    {(candidateBrollFiles.length ? candidateBrollFiles : videoRawFiles).map((f) => (
                      <option key={f.name} value={f.name}>{f.name}</option>
                    ))}
                  </select>
                  <button type="button" className="btn" onClick={addBrollAtPlayhead}>
                    <Plus size={14} /> Place
                  </button>
                </div>
              )}
              {editPlan.broll_clips.map((b, i) => {
                const activeLayout: BrollLayout = (b.layout as BrollLayout) || "fullscreen";
                return (
                  <div key={`${b.file}-${i}`} className="insp-item" style={{ flexDirection: "column", alignItems: "stretch", gap: 8, padding: 10 }}>
                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <span className="insp-item-title" style={{ flex: 1 }} title={b.file}>{b.file.split("/").pop()}</span>
                      <span className="insp-meta">{formatTimecode(b.start_ms)}–{formatTimecode(b.end_ms)}</span>
                      <button type="button" className="icon-btn sm" aria-label="Remove b-roll" onClick={() => removeBroll(i)}>
                        <X size={14} />
                      </button>
                    </div>
                    <div className="layout-grid">
                      {BROLL_LAYOUTS.map((lay) => (
                        <button
                          key={lay.id}
                          type="button"
                          className={`layout-btn ${activeLayout === lay.id ? "active" : ""}`}
                          onClick={() => setBrollLayout(i, lay.id)}
                        >
                          <span className="layout-glyph">
                            {lay.glyph.map((g, gi) => <i key={gi} style={g} />)}
                          </span>
                          {lay.label}
                        </button>
                      ))}
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      <span className="insp-meta" style={{ fontSize: 11 }}>Transition</span>
                      <select
                        value={b.transition_in || "cut"}
                        onChange={(e) => setBrollTransition(i, e.target.value)}
                        style={{ flex: 1, height: 26, fontSize: 11.5 }}
                        aria-label="Clip transition"
                      >
                        <option value="cut">Hard cut</option>
                        <option value="fade">Crossfade</option>
                        <option value="slide-left">Slide left</option>
                        <option value="slide-right">Slide right</option>
                        <option value="slide-up">Slide up</option>
                      </select>
                    </div>
                  </div>
                );
              })}
            </div>

            <div className="insp-divider" />

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Record a website</span>
              </div>
              <span className="insp-hint">Captures a smooth scrolling video of any page to use as b-roll.</span>
              <div style={{ display: "flex", gap: 6 }}>
                <div style={{ position: "relative", flex: 1, minWidth: 0 }}>
                  <Globe size={14} style={{ position: "absolute", left: 9, top: 10, color: "var(--text-3)" }} />
                  <input
                    value={captureUrl}
                    onChange={(e) => setCaptureUrl(e.target.value)}
                    placeholder="https://yoursite.com"
                    style={{ width: "100%", paddingLeft: 28 }}
                    aria-label="Website URL"
                  />
                </div>
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <select value={capturePreset} onChange={(e) => setCapturePreset(e.target.value)} style={{ flex: 1 }} aria-label="Capture shape">
                  <option value="mobile-9x16">Phone (vertical)</option>
                  <option value="desktop-16x9">Desktop (landscape)</option>
                </select>
                <select value={captureDuration} onChange={(e) => setCaptureDuration(Number(e.target.value))} aria-label="Capture length">
                  <option value={6}>6 sec</option>
                  <option value={8}>8 sec</option>
                  <option value={12}>12 sec</option>
                </select>
                <button
                  type="button"
                  className="btn"
                  disabled={busy || !/^https?:\/\/\S+\.\S+/.test(captureUrl.trim())}
                  onClick={() => onCaptureWebsite(captureUrl.trim(), capturePreset, captureDuration)}
                >
                  Record
                </button>
              </div>
            </div>
          </>
        )}

        {/* ---------------- FRAME ---------------- */}
        {section === "frame" && (
          <>
            <div className="insp-group">
              <span className="insp-title">Format</span>
              <div className="insp-seg">
                <button
                  type="button"
                  className={editPlan.aspect_ratio === "9:16" ? "active" : ""}
                  onClick={() => onUpdateEditPlan({ aspect_ratio: "9:16" }, true)}
                >
                  Vertical 9:16
                </button>
                <button
                  type="button"
                  className={editPlan.aspect_ratio === "16:9" ? "active" : ""}
                  onClick={() => onUpdateEditPlan({ aspect_ratio: "16:9" }, true)}
                >
                  Landscape 16:9
                </button>
              </div>
            </div>

            <div className="insp-group">
              <span className="insp-title">Fit</span>
              <div className="insp-seg">
                {FRAME_FIT_MODES.map((m) => (
                  <button
                    key={m.id}
                    type="button"
                    title={m.title}
                    className={(editPlan.frame_fit ?? "fill") === m.id ? "active" : ""}
                    onClick={() => onUpdateEditPlan({ frame_fit: m.id }, true)}
                  >
                    {m.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Scale</span>
                <button type="button" className="btn sm ghost" onClick={() => onUpdateEditPlan({ frame_scale: 1.0 }, true)}>
                  <RotateCcw size={12} /> Reset
                </button>
              </div>
              <div className="insp-slider">
                <input
                  type="range"
                  min={0.5}
                  max={2.0}
                  step={0.02}
                  value={editPlan.frame_scale ?? 1.0}
                  aria-label="Scale"
                  onChange={(e) => onUpdateEditPlan({ frame_scale: Number(e.target.value) }, false)}
                  onPointerUp={(e) => onUpdateEditPlan({ frame_scale: Number(e.currentTarget.value) }, true)}
                />
                <span className="insp-readout">{Math.round((editPlan.frame_scale ?? 1.0) * 100)}%</span>
              </div>
            </div>

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Horizontal position</span>
                <button type="button" className="btn sm ghost" onClick={() => onUpdateEditPlan({ focus_x: 0.5 }, true)}>
                  Center
                </button>
              </div>
              <div className="insp-slider">
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.01}
                  value={editPlan.focus_x}
                  aria-label="Horizontal position"
                  onChange={(e) => onUpdateEditPlan({ focus_x: Number(e.target.value) }, false)}
                  onPointerUp={(e) => onUpdateEditPlan({ focus_x: Number(e.currentTarget.value) }, true)}
                />
                <span className="insp-readout">{Math.round(editPlan.focus_x * 100)}%</span>
              </div>
              <span className="insp-hint">Tip: you can also drag the video in the preview.</span>
            </div>

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Mirror video</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={editPlan.flip_horizontal}
                  aria-label="Mirror video"
                  className={`switch ${editPlan.flip_horizontal ? "on" : ""}`}
                  onClick={() => onUpdateEditPlan({ flip_horizontal: !editPlan.flip_horizontal }, true)}
                />
              </div>
            </div>

            <div className="insp-divider" />

            <div className="insp-group">
              <span className="insp-title">Color</span>
              <div className="insp-chips">
                {COLOR_GRADES.map((g) => (
                  <button
                    key={g.id}
                    type="button"
                    className={`insp-chip ${activeGrade === g.id ? "active" : ""}`}
                    onClick={() => onUpdateEditPlan({ color_grade: g.id === "none" ? null : g.id }, true)}
                  >
                    <span style={{ width: 12, height: 12, borderRadius: "50%", background: g.swatch }} />
                    {g.label}
                  </button>
                ))}
              </div>
              <input
                value={editPlan.lut_file || ""}
                onChange={(e) => onUpdateEditPlan({ lut_file: e.target.value.trim() || null }, true)}
                placeholder="Optional .cube 3D LUT (e.g. assets/luts/film.cube)"
                style={{ width: "100%", marginTop: 6, fontSize: 12 }}
                aria-label="Custom 3D LUT file path"
              />
            </div>

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Effects</span>
                <span className="insp-meta">add at {playheadLabel}</span>
              </div>
              <div className="insp-chips">
                {VISUAL_FX_PRESETS.map((fx) => (
                  <button key={fx.kind} type="button" className="insp-chip" onClick={() => dropFx(fx.kind, fx.durationMs)}>
                    <Plus size={12} /> {fx.label}
                  </button>
                ))}
              </div>
              {editPlan.effects.length > 0 && (
                <>
                  <span className="insp-hint">On the timeline ({editPlan.effects.length}). Use sparingly: 3–5 per minute reads as intentional.</span>
                  <div className="insp-chips">
                    {editPlan.effects.map((fx, idx) => (
                      <span key={`${fx.kind}-${fx.at_ms}-${idx}`} className="insp-chip" style={{ cursor: "default" }}>
                        {fx.kind} <span style={{ color: "var(--text-3)" }}>{(fx.at_ms / 1000).toFixed(1)}s</span>
                        <button type="button" className="chip-x" aria-label={`Remove ${fx.kind}`} onClick={() => removeFx(idx)}>
                          <X size={11} />
                        </button>
                      </span>
                    ))}
                  </div>
                </>
              )}
            </div>
          </>
        )}

        {/* ---------------- ZOOMS ---------------- */}
        {section === "zooms" && (
          <>
            <div className="insp-group">
              <span className="insp-hint">
                Zooms push in on what matters. Click the video while a zoom is selected to aim it, or drag its edges on the timeline.
              </span>
              <div style={{ display: "flex", gap: 6 }}>
                <button type="button" className="btn" style={{ flex: 1 }} onClick={onAddZoomHere}>
                  <Plus size={14} /> Add zoom at {playheadLabel}
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={busy || !selectedSourceFile || zooms.length === 0}
                  onClick={onBakeSmoothZooms}
                  title="Pre-render smooth zoom motion so playback matches the final video"
                >
                  Smooth all
                </button>
              </div>
            </div>
            {zooms.length === 0 ? (
              <span className="insp-hint">No zooms yet.</span>
            ) : (
              <div className="insp-list">
                {zooms.map((kf, i) => (
                  <div key={i} className="insp-item">
                    <button type="button" className="insp-item-main" onClick={() => onSeekZoom(i)} title="Jump to this zoom and edit it">
                      <span className="insp-item-title">Zoom {i + 1}</span>
                      <span className="insp-item-sub">{formatTimecode(kf.start_ms)}–{formatTimecode(kf.end_ms)}</span>
                    </button>
                    <input
                      type="range"
                      min={1.1}
                      max={2.5}
                      step={0.05}
                      value={kf.scale}
                      aria-label={`Zoom ${i + 1} amount`}
                      onChange={(e) => onUpdateZoomScale(i, Number(e.target.value))}
                      style={{ width: 84, padding: 0, accentColor: "var(--accent)", background: "transparent", border: 0, boxShadow: "none" }}
                    />
                    <span className="insp-readout" style={{ minWidth: 38, fontSize: 12, textAlign: "right", color: "var(--text-2)" }}>
                      {kf.scale.toFixed(2)}×
                    </span>
                    <button type="button" className="icon-btn sm" aria-label={`Delete zoom ${i + 1}`} onClick={() => onDeleteZoom(i)}>
                      <Trash2 size={14} />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </>
        )}

        {/* ---------------- CAPTIONS ---------------- */}
        {section === "captions" && (
          <>
            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Show captions on video</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={editPlan.burn_subtitles}
                  aria-label="Show captions on video"
                  className={`switch ${editPlan.burn_subtitles ? "on" : ""}`}
                  onClick={() => onUpdateEditPlan({ burn_subtitles: !editPlan.burn_subtitles }, true)}
                />
              </div>
              <span className="insp-hint">Captions come from the transcript. Fix a word in the Transcript view and it updates here.</span>
            </div>
            <div className="insp-grid-2" style={editPlan.burn_subtitles ? undefined : { opacity: 0.5 }}>
              {CAPTION_CARDS.map((card) => (
                <button
                  key={card.id}
                  type="button"
                  className={`caption-card ${editPlan.caption_style === card.id ? "active" : ""}`}
                  onClick={() => onUpdateEditPlan({ caption_style: card.id, burn_subtitles: true }, true)}
                >
                  <span className="caption-sample"><CaptionSample id={card.id} /></span>
                  <span className="caption-name">{card.label}</span>
                  <span className="caption-desc">{card.desc}</span>
                </button>
              ))}
            </div>
          </>
        )}

        {/* ---------------- AUDIO ---------------- */}
        {section === "audio" && (
          <>
            <div className="insp-group">
              <span className="insp-title">Background music</span>
              <div style={{ display: "flex", gap: 6 }}>
                <select
                  value={editPlan.music_file ?? ""}
                  onChange={(e) => onUpdateEditPlan({ music_file: e.target.value || null }, true)}
                  style={{ flex: 1, minWidth: 0 }}
                  aria-label="Background music"
                >
                  <option value="">No music</option>
                  {musicItems.map((m) => (
                    <option key={m.file} value={m.file}>{m.name}</option>
                  ))}
                </select>
                {(() => {
                  const hit = musicItems.find((m) => m.file === editPlan.music_file || m.name === editPlan.music_file);
                  if (!hit) return null;
                  return (
                    <button type="button" className="btn" aria-label="Preview music" onClick={() => auditionAudio(hit)}>
                      {playingAudioId === hit.file ? <Pause size={14} /> : <Play size={14} />}
                    </button>
                  );
                })()}
              </div>
              {editPlan.music_file && (
                <>
                  <div className="insp-slider">
                    <span className="insp-meta" style={{ width: 52 }}>Volume</span>
                    <input
                      type="range"
                      min={0}
                      max={0.5}
                      step={0.02}
                      value={editPlan.music_volume}
                      aria-label="Music volume"
                      onChange={(e) => onUpdateEditPlan({ music_volume: Number(e.target.value) }, false)}
                      onPointerUp={(e) => onUpdateEditPlan({ music_volume: Number(e.currentTarget.value) }, true)}
                    />
                    <span className="insp-readout">{Math.round(editPlan.music_volume * 100)}%</span>
                  </div>
                  {hasRenderedVideo && onQuickRemixAudio && (
                    <button
                      type="button"
                      className="btn sm"
                      disabled={remixingAudio}
                      onClick={() => onQuickRemixAudio(editPlan.music_volume)}
                      title="Applies this music volume to the rendered MP4 in ~2 seconds without re-rendering video"
                    >
                      {remixingAudio ? "Remixing audio…" : "Apply audio mix (2s remix)"}
                    </button>
                  )}
                </>
              )}
              <span className="insp-hint">Music automatically gets quieter while you speak.</span>
            </div>

            <div className="insp-divider" />

            <div className="insp-group">
              <div className="insp-head">
                <span className="insp-title">Sound effects</span>
                <span className="insp-meta">add at {playheadLabel}</span>
              </div>
              {editPlan.sfx_cues.length > 0 && (
                <div className="insp-chips">
                  {editPlan.sfx_cues.map((cue, idx) => (
                    <span key={`${cue.kind}-${cue.at_ms}-${idx}`} className="insp-chip" style={{ cursor: "default" }}>
                      {cue.kind} <span style={{ color: "var(--text-3)" }}>{(cue.at_ms / 1000).toFixed(1)}s</span>
                      <button type="button" className="chip-x" aria-label={`Remove ${cue.kind}`} onClick={() => removeSfx(idx)}>
                        <X size={11} />
                      </button>
                    </span>
                  ))}
                </div>
              )}
              <div style={{ position: "relative" }}>
                <Search size={14} style={{ position: "absolute", left: 9, top: 10, color: "var(--text-3)" }} />
                <input
                  value={sfxFilter}
                  onChange={(e) => setSfxFilter(e.target.value)}
                  placeholder={`Filter ${sfxItems.length} sounds`}
                  style={{ width: "100%", paddingLeft: 28 }}
                  aria-label="Filter sound effects"
                />
              </div>
              <div className="insp-list" style={{ gap: 0 }}>
                {filteredSfx.map((item) => (
                  <div key={item.file} className="audio-row">
                    <button
                      type="button"
                      className="icon-btn sm"
                      aria-label={`Preview ${item.name}`}
                      onClick={() => auditionAudio(item)}
                    >
                      {playingAudioId === item.file ? <Pause size={13} /> : <Play size={13} />}
                    </button>
                    <span className="audio-name">{item.name.replace(/_/g, " ")}</span>
                    <button type="button" className="btn sm ghost" onClick={() => dropSfx(item.name)}>
                      <Plus size={13} /> Add
                    </button>
                  </div>
                ))}
                {filteredSfx.length === 0 && <span className="insp-hint" style={{ padding: "6px 4px" }}>No matches.</span>}
              </div>
            </div>

            <form
              className="insp-group"
              onSubmit={async (e) => {
                e.preventDefault();
                if (!sfxQuery.trim() || sfxFetching) return;
                setSfxFetching(true);
                try {
                  await onFetchSfx(sfxQuery.trim());
                  setSfxQuery("");
                } finally {
                  setSfxFetching(false);
                }
              }}
            >
              <span className="insp-title">Find more free sounds</span>
              <div style={{ display: "flex", gap: 6 }}>
                <input
                  value={sfxQuery}
                  onChange={(e) => setSfxQuery(e.target.value)}
                  placeholder="e.g. whoosh, click, riser"
                  style={{ flex: 1, minWidth: 0 }}
                  aria-label="Search free sound effects"
                />
                <button type="submit" className="btn" disabled={sfxFetching || !sfxQuery.trim()}>
                  {sfxFetching ? <Loader2 size={14} className="spin" /> : <Download size={14} />}
                  Download
                </button>
              </div>
            </form>
          </>
        )}
      </div>
    </div>
  );
};
