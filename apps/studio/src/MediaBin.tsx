import { useRef, useState } from "react";
import { Clapperboard, FileAudio, FileImage, FileText, Loader2, Sparkles, Star, Upload } from "lucide-react";
import { MEDIA_ROLES, type MediaRole, type RawFile } from "./types";
import "./media-bin.css";

const VIDEO_RE = /\.(mp4|mov|webm|mkv|m4v)$/i;
const AUDIO_RE = /\.(wav|mp3|m4a|ogg|flac)$/i;
const IMAGE_RE = /\.(png|jpe?g|webp|gif)$/i;

function formatSize(bytes: number): string {
  if (!bytes) return "";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

/** `hasFootage` false: study only, since there is nothing to edit yet. */
export function referencePrompt(names: string[], hasFootage: boolean): string {
  const list = names.map((n) => `raw/${n}`).join(", ");
  return `Study the reference ${names.length === 1 ? "video" : "videos"} ${list}: pull frames and measure the pacing, then tell me in a few lines what makes it work (cuts, captions, framing, colour, motion, sound). ${
    hasFootage
      ? "Then edit my A-roll to match that style."
      : "I haven't added my own footage yet, so stop there and tell me what to add. Don't build or render anything."
  }`;
}

interface MediaBinProps {
  apiBase: string;
  files: RawFile[];
  selectedSource: string;
  onSetRole: (file: string, role: MediaRole) => Promise<void> | void;
  onUseAsMain: (file: RawFile) => void;
  onUpload: (files: File[], role: MediaRole) => Promise<unknown>;
  onAskDirector: (prompt: string) => void;
}

/** Every file in raw/, each tagged as A-roll, B-roll, reference or auto so the director knows what it's for. */
export function MediaBin({ apiBase, files, selectedSource, onSetRole, onUseAsMain, onUpload, onAskDirector }: MediaBinProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [uploadRole, setUploadRole] = useState<MediaRole>("auto");
  const [uploading, setUploading] = useState(false);
  const [dragOver, setDragOver] = useState(false);

  const media = files.filter((f) => VIDEO_RE.test(f.name) || AUDIO_RE.test(f.name) || IMAGE_RE.test(f.name));
  const other = files.filter((f) => !media.includes(f));
  const references = media.filter((f) => f.role === "reference");
  const hasFootage = media.some((f) => f.role !== "reference");

  const upload = async (list: FileList | File[], role: MediaRole) => {
    const arr = Array.from(list);
    if (!arr.length) return;
    setUploading(true);
    try {
      await onUpload(arr, role);
    } finally {
      setUploading(false);
    }
  };

  const pick = (role: MediaRole) => {
    setUploadRole(role);
    inputRef.current?.click();
  };

  return (
    <div
      className={`media-bin ${dragOver ? "is-drag" : ""}`}
      onDragOver={(e) => {
        if (e.dataTransfer?.types?.includes("Files")) {
          e.preventDefault();
          setDragOver(true);
        }
      }}
      onDragLeave={() => setDragOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setDragOver(false);
        if (e.dataTransfer?.files?.length) void upload(e.dataTransfer.files, "auto");
      }}
    >
      <div className="media-bin-actions">
        <button type="button" className="btn sm" disabled={uploading} onClick={() => pick("auto")}>
          {uploading ? <Loader2 size={14} className="spin" /> : <Upload size={14} />} Add media
        </button>
        <button
          type="button"
          className="btn sm"
          disabled={uploading}
          onClick={() => pick("reference")}
          title="Add an edit you like. The director studies it and matches the style, but never cuts it into your video"
        >
          <Clapperboard size={14} /> Add reference
        </button>
        <input
          ref={inputRef}
          type="file"
          multiple
          hidden
          accept="video/*,audio/*,image/*,.srt"
          onChange={(e) => {
            if (e.target.files?.length) void upload(e.target.files, uploadRole);
            e.target.value = "";
          }}
        />
      </div>

      {references.length > 0 && (
        <button
          type="button"
          className="media-bin-ref-cta"
          onClick={() => onAskDirector(referencePrompt(references.map((r) => r.name), hasFootage))}
        >
          <Sparkles size={14} />
          <span>Match {references.length === 1 ? "the reference" : `${references.length} references`}</span>
        </button>
      )}

      {media.length === 0 ? (
        <div className="media-bin-empty">
          <p>No media yet.</p>
          <p className="muted">
            Drop footage here, then tag each file. <strong>A-roll</strong> is your main take, <strong>B-roll</strong> is
            cutaways, and a <strong>reference</strong> is an edit you want this to look like.
          </p>
        </div>
      ) : (
        <ul className="media-bin-list">
          {media.map((f) => {
            const role = (f.role ?? "auto") as MediaRole;
            const isMain = f.name === selectedSource;
            const isVideo = VIDEO_RE.test(f.name);
            return (
              <li key={f.name} className={`media-row role-${role} ${isMain ? "is-main" : ""}`}>
                <button
                  type="button"
                  className="media-thumb"
                  onClick={() => onUseAsMain(f)}
                  disabled={role === "reference" || role === "b-roll"}
                  title={
                    role === "reference" || role === "b-roll"
                      ? `${f.name}`
                      : isMain
                        ? "Main clip on the timeline"
                        : "Use as the main clip"
                  }
                >
                  {isVideo ? (
                    <video src={`${apiBase}${f.url}#t=0.5`} preload="metadata" muted playsInline />
                  ) : IMAGE_RE.test(f.name) ? (
                    <img src={`${apiBase}${f.url}`} alt="" loading="lazy" />
                  ) : (
                    <FileAudio size={18} />
                  )}
                  {isMain && (
                    <span className="media-main-badge" aria-label="Main clip">
                      <Star size={10} />
                    </span>
                  )}
                </button>
                <div className="media-meta">
                  <span className="media-name" title={f.name}>
                    {f.name}
                  </span>
                  <span className="media-size">{formatSize(f.size_bytes)}</span>
                  <div className="media-roles" role="radiogroup" aria-label={`What ${f.name} is for`}>
                    {MEDIA_ROLES.map((r) => (
                      <button
                        key={r.id}
                        type="button"
                        role="radio"
                        aria-checked={role === r.id}
                        className={`media-role-btn ${role === r.id ? "active" : ""} r-${r.id}`}
                        title={r.hint}
                        onClick={() => {
                          if (role !== r.id) void onSetRole(f.name, r.id);
                        }}
                      >
                        {r.label}
                      </button>
                    ))}
                  </div>
                </div>
              </li>
            );
          })}
        </ul>
      )}

      {other.length > 0 && (
        <div className="media-bin-other">
          {other.map((f) => (
            <span key={f.name} className="media-other-chip" title={f.name}>
              {IMAGE_RE.test(f.name) ? <FileImage size={12} /> : <FileText size={12} />} {f.name}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
