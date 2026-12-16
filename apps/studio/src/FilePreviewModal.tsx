import React, { useEffect, useState } from "react";
import {
  Check,
  ChevronRight,
  Copy,
  ExternalLink,
  File,
  FileCode2,
  FileText,
  Film,
  Folder,
  FolderOpen,
  Image as ImageIcon,
  Loader2,
  Music,
  Play,
  X,
} from "lucide-react";

interface DirEntry {
  name: string;
  path: string;
  is_dir: boolean;
  kind: string;
  size_bytes: number;
}

interface FilePreviewResponse {
  exists: boolean;
  is_dir: boolean;
  kind: "dir" | "video" | "audio" | "image" | "pdf" | "text" | "other";
  name: string;
  display_path: string;
  abs_path: string;
  project_rel?: string | null;
  size_bytes?: number;
  media_url?: string | null;
  text_content?: string | null;
  truncated?: boolean;
  line_count?: number | null;
  entries?: DirEntry[];
}

export interface FilePreviewModalProps {
  apiBase: string;
  projectName: string;
  path: string;
  line?: number;
  onClose: () => void;
  onNavigatePath: (nextPath: string) => void;
  onRevealPath: (targetPath: string) => void;
  onOpenExternal: (targetPath: string) => void;
  onLoadVideoOnStage?: (projectRelPath: string, filename: string) => void;
}

function formatBytes(bytes?: number): string {
  if (typeof bytes !== "number" || !Number.isFinite(bytes) || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function entryIcon(kind: string, isDir: boolean) {
  if (isDir || kind === "dir") return <Folder size={15} className="fp-icon-folder" />;
  switch (kind) {
    case "video":
      return <Film size={15} className="fp-icon-video" />;
    case "audio":
      return <Music size={15} className="fp-icon-audio" />;
    case "image":
      return <ImageIcon size={15} className="fp-icon-image" />;
    case "text":
      return <FileCode2 size={15} className="fp-icon-text" />;
    case "pdf":
      return <FileText size={15} className="fp-icon-pdf" />;
    default:
      return <File size={15} />;
  }
}

export const FilePreviewModal: React.FC<FilePreviewModalProps> = ({
  apiBase,
  projectName,
  path,
  line,
  onClose,
  onNavigatePath,
  onRevealPath,
  onOpenExternal,
  onLoadVideoOnStage,
}) => {
  const [data, setData] = useState<FilePreviewResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    setData(null);

    fetch(
      `${apiBase}/api/projects/${encodeURIComponent(projectName)}/file-preview?path=${encodeURIComponent(path)}`
    )
      .then(async (res) => {
        if (!res.ok) {
          const msg = await res.text().catch(() => `HTTP ${res.status}`);
          throw new Error(msg || `HTTP ${res.status}`);
        }
        return (await res.json()) as FilePreviewResponse;
      })
      .then((json) => {
        if (!active) return;
        setData(json);
        setLoading(false);
      })
      .catch((err) => {
        if (!active) return;
        setError(err instanceof Error ? err.message : String(err));
        setLoading(false);
      });

    return () => {
      active = false;
    };
  }, [apiBase, projectName, path]);

  const copyAbsPath = () => {
    const val = data?.abs_path || path;
    navigator.clipboard?.writeText(val).catch(() => {});
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1600);
  };

  const canLoadOnStage =
    Boolean(onLoadVideoOnStage) &&
    data?.kind === "video" &&
    Boolean(data?.project_rel) &&
    /^renders\//i.test(data?.project_rel ?? "");

  const textLines = data?.text_content != null ? data.text_content.split(/\r?\n/) : [];

  return (
    <div className="fp-backdrop" role="dialog" aria-modal="true" aria-label={`Preview ${path}`} onClick={onClose}>
      <div className="fp-modal" onClick={(e) => e.stopPropagation()}>
        <div className="fp-header">
          <div className="fp-title-wrap">
            {entryIcon(data?.kind ?? "file", Boolean(data?.is_dir))}
            <div className="fp-title-text">
              <strong title={data?.abs_path || path}>{data?.name || path}</strong>
              <span className="fp-sub" title={data?.abs_path || path}>
                {data?.display_path || path}
                {data?.size_bytes ? ` · ${formatBytes(data.size_bytes)}` : ""}
                {data?.line_count ? ` · ${data.line_count} lines` : ""}
              </span>
            </div>
          </div>

          <div className="fp-actions">
            {canLoadOnStage && data?.project_rel && (
              <button
                type="button"
                className="btn sm primary"
                onClick={() => {
                  onLoadVideoOnStage?.(data.project_rel!, data.name);
                  onClose();
                }}
              >
                <Play size={13} /> Load in Stage
              </button>
            )}
            <button type="button" className="btn sm ghost" onClick={copyAbsPath} title="Copy full local path">
              {copied ? <Check size={13} /> : <Copy size={13} />}
              {copied ? "Copied" : "Copy path"}
            </button>
            <button
              type="button"
              className="btn sm ghost"
              onClick={() => onRevealPath(data?.abs_path || path)}
              title="Reveal in File Explorer / Finder"
            >
              <FolderOpen size={13} /> Show in folder
            </button>
            <button
              type="button"
              className="btn sm ghost"
              onClick={() => onOpenExternal(data?.abs_path || path)}
              title="Open with default app"
            >
              <ExternalLink size={13} /> Open
            </button>
            <button type="button" className="icon-btn sm" onClick={onClose} aria-label="Close preview">
              <X size={15} />
            </button>
          </div>
        </div>

        <div className="fp-body">
          {loading && (
            <div className="fp-state">
              <Loader2 size={18} className="spin" />
              <span>Loading preview…</span>
            </div>
          )}

          {!loading && error && (
            <div className="fp-state is-error">
              <p>{error}</p>
              <div className="fp-state-actions">
                <button type="button" className="btn sm" onClick={() => onRevealPath("root")}>
                  <FolderOpen size={13} /> Open project folder
                </button>
              </div>
            </div>
          )}

          {!loading && !error && data && (
            <>
              {data.kind === "video" && data.media_url && (
                <div className="fp-media-wrap">
                  <video
                    key={data.media_url}
                    className="fp-video"
                    src={`${apiBase}${data.media_url}`}
                    controls
                    autoPlay
                    playsInline
                  />
                </div>
              )}

              {data.kind === "image" && data.media_url && (
                <div className="fp-media-wrap">
                  <img className="fp-image" src={`${apiBase}${data.media_url}`} alt={data.name} />
                </div>
              )}

              {data.kind === "audio" && data.media_url && (
                <div className="fp-audio-wrap">
                  <Music size={28} className="fp-icon-audio" />
                  <strong>{data.name}</strong>
                  <audio key={data.media_url} src={`${apiBase}${data.media_url}`} controls autoPlay />
                </div>
              )}

              {data.kind === "pdf" && data.media_url && (
                <iframe className="fp-pdf" src={`${apiBase}${data.media_url}`} title={data.name} />
              )}

              {data.kind === "text" && (
                <div className="fp-code-wrap">
                  {data.truncated && (
                    <div className="fp-banner">Showing the first 256 KB. Click Open to view the full file.</div>
                  )}
                  <pre className="fp-code">
                    {textLines.map((ln, idx) => {
                      const lineNo = idx + 1;
                      const isTarget = line !== undefined && lineNo === line;
                      return (
                        <div key={lineNo} className={`fp-code-line ${isTarget ? "is-highlight" : ""}`}>
                          <span className="fp-line-no">{lineNo}</span>
                          <span className="fp-line-txt">{ln || " "}</span>
                        </div>
                      );
                    })}
                  </pre>
                </div>
              )}

              {data.kind === "dir" && (
                <div className="fp-dir-list">
                  {(!data.entries || data.entries.length === 0) && (
                    <div className="fp-state">This folder is empty.</div>
                  )}
                  {data.entries?.map((entry) => (
                    <button
                      key={entry.path}
                      type="button"
                      className="fp-dir-row"
                      onClick={() => onNavigatePath(entry.path)}
                    >
                      {entryIcon(entry.kind, entry.is_dir)}
                      <span className="fp-dir-name">{entry.name}</span>
                      <span className="fp-dir-meta">
                        {entry.is_dir ? "Folder" : formatBytes(entry.size_bytes)}
                      </span>
                      <ChevronRight size={13} className="fp-dir-arrow" />
                    </button>
                  ))}
                </div>
              )}

              {data.kind === "other" && (
                <div className="fp-state">
                  <p>No inline preview for this file type.</p>
                  <div className="fp-state-actions">
                    <button type="button" className="btn sm primary" onClick={() => onOpenExternal(data.abs_path)}>
                      <ExternalLink size={13} /> Open with default app
                    </button>
                    <button type="button" className="btn sm" onClick={() => onRevealPath(data.abs_path)}>
                      <FolderOpen size={13} /> Show in folder
                    </button>
                  </div>
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
};
