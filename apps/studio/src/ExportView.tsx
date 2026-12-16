import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Clapperboard,
  Copy,
  FileCode2,
  FolderOpen,
  Loader2,
  Maximize2,
  Palette,
  X,
} from "lucide-react";
import type {
  EditPlan,
  QaReport,
  QaSheetFile,
  RenderFile,
} from "./types";
import { timeAgo } from "./ui";

interface ExportViewProps {
  apiBase: string;
  activeName: string;
  selectedSourceFile: string;
  editPlan: EditPlan;
  onUpdateEditPlan: (patch: Partial<EditPlan>, persist?: boolean) => void;
  busy: boolean;
  planDirty: boolean;
  onRender: () => void;
  masterUrl: string;
  currentRenderUrl: string;
  renderFiles: RenderFile[];
  onPickRender: (r: RenderFile) => void;
  qa: QaReport | null;
  qaSheets: QaSheetFile[];
  qaSheetIndex: number;
  onQaSheetIndex: (i: number) => void;
  qaSheetVersion: number;
  onExpandSheet: (url: string) => void;
  onOpenFolder: () => void;
  onExportOtio: () => void;
  onTranscodeExport?: (format: "prores" | "webm" | "wav" | "mp3") => void;
  transcodingFormat?: string | null;
  onSaveAsStyle: () => void;
  onClose?: () => void;
}

type AdCopy = {
  primary_text?: string;
  headline?: string;
  cta_button?: string;
  caption?: string;
  hashtags?: string[];
};

const CopyField: React.FC<{ label: string; value: string }> = ({ label, value }) => {
  const [copied, setCopied] = useState(false);
  return (
    <div className="copy-field">
      <div className="insp-head">
        <span className="insp-meta">{label}</span>
        <button
          type="button"
          className="icon-btn sm"
          aria-label={`Copy ${label}`}
          onClick={() => {
            void navigator.clipboard?.writeText(value).then(() => {
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1200);
            });
          }}
        >
          {copied ? <Check size={13} /> : <Copy size={13} />}
        </button>
      </div>
      <p>{value}</p>
    </div>
  );
};

function copyForRender(copy: Record<string, AdCopy> | null, renderUrl: string): [string, AdCopy] | null {
  if (!copy || !renderUrl) return null;
  const file = decodeURIComponent(renderUrl.split("?")[0].split("/").pop() ?? "");
  const key = Object.keys(copy)
    .sort((a, b) => b.length - a.length)
    .find((k) => file.endsWith(`_${k}.mp4`));
  return key ? [key, copy[key]] : null;
}

/**
 * Focused Export & Delivery Drawer/Modal:
 * Contains ONLY true delivery tools (rendered outputs, format, QA guardrails & contact sheets,
 * ad copy, folder reveal, .otio export, save-as-style) without duplicating Edit controls.
 */
export const ExportView: React.FC<ExportViewProps> = ({
  apiBase,
  activeName,
  selectedSourceFile,
  editPlan,
  onUpdateEditPlan,
  busy,
  planDirty,
  onRender,
  masterUrl,
  currentRenderUrl,
  renderFiles,
  onPickRender,
  qa,
  qaSheets,
  qaSheetIndex,
  onQaSheetIndex,
  qaSheetVersion,
  onExpandSheet,
  onOpenFolder,
  onExportOtio,
  onTranscodeExport,
  transcodingFormat,
  onSaveAsStyle,
  onClose,
}) => {
  const [adCopy, setAdCopy] = useState<Record<string, AdCopy> | null>(null);
  useEffect(() => {
    if (!activeName) return;
    let active = true;
    fetch(`${apiBase}/media/${encodeURIComponent(activeName)}/ads/copy.json?t=${renderFiles.length}`)
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => active && setAdCopy(d && typeof d === "object" ? d : null))
      .catch(() => active && setAdCopy(null));
    return () => {
      active = false;
    };
  }, [apiBase, activeName, renderFiles.length]);

  useEffect(() => {
    if (!onClose) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const currentCopy = copyForRender(adCopy, currentRenderUrl);
  const finals = [...renderFiles]
    .filter((r) => /\.mp4$/i.test(r.name))
    .sort((a, b) => (b.modified_ms ?? 0) - (a.modified_ms ?? 0));
  const sheet = qaSheets[qaSheetIndex];
  const sheetUrl = sheet ? `${apiBase}${sheet.url}?t=${qaSheetVersion}` : "";

  const content = (
    <div className="export-modal-shell" role="dialog" aria-label="Export and delivery">
      <div className="export-modal-head">
        <div>
          <strong>Export &amp; Deliver</strong>
          <span className="insp-meta" style={{ marginLeft: 10 }}>
            {finals.length} render{finals.length === 1 ? "" : "s"} · sidecar .srt always exported
          </span>
        </div>
        {onClose && (
          <button type="button" className="icon-btn sm" onClick={onClose} aria-label="Close export modal">
            <X size={16} />
          </button>
        )}
      </div>

      <div className="export-layout">
        <div className="export-preview">
          <div className="export-player">
            {masterUrl ? (
              <video key={masterUrl} src={masterUrl} controls />
            ) : (
              <div className="empty-state">
                <span className="empty-icon"><Clapperboard size={20} /></span>
                <h3>Nothing rendered yet</h3>
                <p>Choose an aspect ratio and press Render. Your finished video appears here.</p>
              </div>
            )}
          </div>
          {finals.length > 0 && (
            <div>
              <h2 className="section-title">Rendered outputs</h2>
              <div className="version-strip">
                {finals.map((r) => (
                  <button
                    key={r.name}
                    type="button"
                    className={`version-chip ${currentRenderUrl === r.url ? "active" : ""}`}
                    onClick={() => onPickRender(r)}
                    title={r.name}
                  >
                    <strong>{r.name.replace(/^final_/, "").replace(/\.mp4$/i, "")}</strong>
                    <span>
                      {r.modified_ms ? timeAgo(r.modified_ms) : ""}
                      {r.size_bytes ? ` · ${(r.size_bytes / (1024 * 1024)).toFixed(1)} MB` : ""}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>

        <aside className="export-side">
          <div className="insp-group">
            <span className="insp-title">Format</span>
            <div className="format-cards">
              <button
                type="button"
                className={`format-card ${editPlan.aspect_ratio === "9:16" ? "active" : ""}`}
                onClick={() => onUpdateEditPlan({ aspect_ratio: "9:16" }, true)}
              >
                <span className="format-shape" style={{ width: 14, height: 24 }} />
                <strong>Vertical</strong>
                <span>TikTok, Reels, Shorts · 1080×1920</span>
              </button>
              <button
                type="button"
                className={`format-card ${editPlan.aspect_ratio === "16:9" ? "active" : ""}`}
                onClick={() => onUpdateEditPlan({ aspect_ratio: "16:9" }, true)}
              >
                <span className="format-shape" style={{ width: 28, height: 16, marginTop: 4, marginBottom: 4 }} />
                <strong>Landscape</strong>
                <span>YouTube, LinkedIn · 1920×1080</span>
              </button>
            </div>
          </div>

          <div className="insp-group">
            <button type="button" className="btn primary lg block" disabled={busy || !selectedSourceFile} onClick={onRender}>
              {busy ? <><Loader2 size={15} className="spin" /> Rendering…</> : masterUrl && !planDirty ? "Render again" : "Render video"}
            </button>
            <span className="insp-hint">
              {masterUrl && !planDirty
                ? "The latest render matches your edit."
                : "Renders video + audio mix and writes a clean sidecar .srt subtitle file."}
            </span>
          </div>

          {currentCopy && (
            <>
              <div className="insp-divider" />
              <div className="insp-group">
                <div className="insp-head">
                  <span className="insp-title">Ad copy</span>
                  <span className="insp-meta">{currentCopy[0]}</span>
                </div>
                {currentCopy[1].headline && <CopyField label="Headline" value={currentCopy[1].headline} />}
                {currentCopy[1].primary_text && <CopyField label="Primary text" value={currentCopy[1].primary_text} />}
                {currentCopy[1].cta_button && <CopyField label="Button" value={currentCopy[1].cta_button} />}
                {currentCopy[1].caption && (
                  <CopyField
                    label="Post caption"
                    value={[currentCopy[1].caption, (currentCopy[1].hashtags ?? []).map((h) => `#${h.replace(/^#/, "")}`).join(" ")]
                      .filter(Boolean)
                      .join("\n\n")}
                  />
                )}
              </div>
            </>
          )}

          <div className="insp-divider" />

          <div className="insp-group">
            <div className="insp-head">
              <span className="insp-title">Quality check</span>
              {qa && (
                qa.passed ? (
                  <span className="badge ok"><CheckCircle2 size={12} /> Passed</span>
                ) : (
                  <span className="badge warn"><AlertTriangle size={12} /> Review</span>
                )
              )}
            </div>
            {qa?.summary && <span className="insp-hint">{qa.summary}</span>}
            {(qa?.issues ?? []).slice(0, 4).map((iss, idx) => (
              <div key={idx} className="qa-issue">
                <AlertTriangle size={13} color="var(--amber)" style={{ flex: "none", marginTop: 2 }} />
                <span>{iss.message}</span>
              </div>
            ))}
            {sheet ? (
              <>
                {qaSheets.length > 1 && (
                  <select value={qaSheetIndex} onChange={(e) => onQaSheetIndex(Number(e.target.value))} aria-label="Frame check sheet">
                    {qaSheets.map((s, i) => <option key={s.name} value={i}>{s.name}</option>)}
                  </select>
                )}
                <img src={sheetUrl} alt="Frames sampled from the render" className="qa-thumb" onClick={() => onExpandSheet(sheetUrl)} />
                <button type="button" className="btn sm ghost" style={{ alignSelf: "flex-start" }} onClick={() => onExpandSheet(sheetUrl)}>
                  <Maximize2 size={13} /> View frames full size
                </button>
              </>
            ) : (
              <span className="insp-hint">After a render, 6-frame contact sheets appear here for fast visual QA.</span>
            )}
          </div>

          <div className="insp-divider" />

          <div className="insp-group">
            <span className="insp-title">Export Formats &amp; NLE Handoff</span>
            {onTranscodeExport && (
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6 }}>
                {(
                  [
                    { id: "prores", label: "ProRes 422 (.mov)", title: "Lossless editing master for Premiere Pro, DaVinci Resolve & Final Cut" },
                    { id: "webm", label: "WebM (VP9)", title: "Lightweight web & Discord embed format" },
                    { id: "wav", label: "Audio WAV", title: "Uncompressed 48 kHz stereo audio master" },
                    { id: "mp3", label: "Audio MP3", title: "Shareable 192 kbps podcast/audio export" },
                  ] as const
                ).map((fmt) => (
                  <button
                    key={fmt.id}
                    type="button"
                    className="btn sm"
                    disabled={!activeName || !masterUrl || Boolean(transcodingFormat)}
                    onClick={() => onTranscodeExport(fmt.id)}
                    title={fmt.title}
                  >
                    {transcodingFormat === fmt.id ? <><Loader2 size={12} className="spin" /> Exporting…</> : fmt.label}
                  </button>
                ))}
              </div>
            )}
            <button type="button" className="btn" disabled={!activeName} onClick={onExportOtio} style={{ justifyContent: "flex-start" }}>
              <FileCode2 size={14} /> Export multi-track timeline (.otio for DaVinci / Premiere)
            </button>
            <button type="button" className="btn" disabled={!activeName} onClick={onOpenFolder} style={{ justifyContent: "flex-start" }}>
              <FolderOpen size={14} /> Show renders &amp; .srt in folder
            </button>
            <button type="button" className="btn" disabled={!activeName} onClick={onSaveAsStyle} style={{ justifyContent: "flex-start" }}>
              <Palette size={14} /> Save this look as a reusable style
            </button>
          </div>
        </aside>
      </div>
    </div>
  );

  if (!onClose) return content;
  return (
    <div
      className="export-modal-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      {content}
    </div>
  );
};
