import React, { useState } from "react";
import { Copy, ExternalLink, FolderOpen, Image as ImageIcon, Music, Play } from "lucide-react";
import type { RunOutput } from "./types";

const SHOWN = 4;

function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function folderOf(path: string): string {
  return path.split("/").slice(0, -1).join("/");
}

const KIND_ICON = { video: <Play size={14} />, image: <ImageIcon size={14} />, audio: <Music size={14} /> };

/** The files a director run made, each one click from playing, opening, or its folder. */
export const RunOutputs: React.FC<{
  outputs: RunOutput[];
  onPreview: (path: string) => void;
  onOpen: (path: string) => void;
  onReveal: (path: string) => void;
  onCopyPath: (path: string) => void;
}> = ({ outputs, onPreview, onOpen, onReveal, onCopyPath }) => {
  const [all, setAll] = useState(false);
  const shown = all ? outputs : outputs.slice(0, SHOWN);
  const folder = folderOf(outputs[0].path);
  return (
    <section className="run-outputs" aria-label="Files from this run">
      <header className="run-outputs-head">
        <span>{outputs.length === 1 ? "Your file" : `${outputs.length} files`}</span>
        <button type="button" className="btn sm ghost" onClick={() => onReveal(folder)} title={`Open ${folder}`}>
          <FolderOpen size={13} /> Open folder
        </button>
      </header>
      {shown.map((o) => {
        const name = o.path.split("/").pop() || o.path;
        return (
          <div key={o.path} className="run-output">
            <button type="button" className="run-output-main" onClick={() => onPreview(o.path)} title={o.path}>
              <span className="run-output-icon">{KIND_ICON[o.kind]}</span>
              <span className="run-output-text">
                <span className="run-output-name">{name}</span>
                <span className="run-output-sub">
                  {o.draft ? "Draft · " : ""}
                  {formatSize(o.size_bytes)} · {folderOf(o.path)}
                </span>
              </span>
            </button>
            <button type="button" className="run-output-btn" onClick={() => onOpen(o.path)} title="Open in your default app" aria-label={`Open ${name} in your default app`}>
              <ExternalLink size={14} />
            </button>
            <button type="button" className="run-output-btn" onClick={() => onReveal(o.path)} title="Show in folder" aria-label={`Show ${name} in folder`}>
              <FolderOpen size={14} />
            </button>
            <button type="button" className="run-output-btn" onClick={() => onCopyPath(o.path)} title="Copy full path" aria-label={`Copy full path of ${name}`}>
              <Copy size={14} />
            </button>
          </div>
        );
      })}
      {outputs.length > SHOWN && (
        <button type="button" className="run-outputs-more" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show ${outputs.length - SHOWN} more`}
        </button>
      )}
    </section>
  );
};
