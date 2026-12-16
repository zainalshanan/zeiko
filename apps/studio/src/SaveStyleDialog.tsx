import React, { useState } from "react";
import { AlertTriangle } from "lucide-react";
import { Dialog } from "./ui";

interface SaveStyleDialogProps {
  apiBase: string;
  project: string;
  onClose: () => void;
  /** Called after the pack is created; `writeGuide` asks the director to write the creative direction. */
  onSaved: (styleId: string, styleName: string, writeGuide: boolean) => void;
}

/** Name a project's look and save it as a reusable style pack (skills/<id>/). */
export const SaveStyleDialog: React.FC<SaveStyleDialogProps> = ({ apiBase, project, onClose, onSaved }) => {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [writeGuide, setWriteGuide] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  const save = async () => {
    setSaving(true);
    setError("");
    try {
      const res = await fetch(`${apiBase}/api/projects/${encodeURIComponent(project)}/save-style`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: name.trim(), description: description.trim() }),
      });
      if (!res.ok) throw new Error(await res.text());
      const data = (await res.json()) as { id: string };
      onSaved(data.id, name.trim(), writeGuide);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      title="Save as a style"
      subtitle={`Turn the look of "${project}" into a style you can reuse on any project.`}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn ghost" onClick={onClose}>Cancel</button>
          <button type="button" className="btn primary" disabled={!name.trim() || saving} onClick={() => void save()}>
            {saving ? "Saving…" : "Save style"}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="style-name">Name</label>
        <input
          id="style-name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="e.g. Warm minimal ad"
          autoFocus
          onKeyDown={(e) => e.key === "Enter" && name.trim() && void save()}
        />
      </div>
      <div className="field">
        <label htmlFor="style-desc">What makes it this style (optional)</label>
        <textarea
          id="style-desc"
          rows={2}
          value={description}
          onChange={(e) => setDescription(e.target.value)}
          placeholder="e.g. Calm, warm color, minimal captions, slow push-ins, soft music"
        />
      </div>
      <label className="check-row" htmlFor="style-guide">
        <input id="style-guide" type="checkbox" checked={writeGuide} onChange={(e) => setWriteGuide(e.target.checked)} />
        <span>
          <strong>Have the director write the style guide</strong>
          <span className="field-hint" style={{ display: "block" }}>
            It studies this project and writes how to reproduce the look (pacing, captions, motion, sound, what to avoid),
            and copies any extra files it needs. Your project isn't changed.
          </span>
        </span>
      </label>
      <span className="field-hint">
        Saved to <code>skills/&lt;name&gt;/</code> with the music, sound effects, scene templates and settings this project uses. It
        appears in Styles and in the director's style picker.
      </span>
      {error && <div className="callout warn"><AlertTriangle size={14} /> {error}</div>}
    </Dialog>
  );
};
