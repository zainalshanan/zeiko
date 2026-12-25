import React, { useEffect, useRef, useState } from "react";
import { ArrowRight, Clapperboard, Palette, X } from "lucide-react";
import { KindIcon, PROJECT_KINDS, type ProjectKind } from "./projectKinds";
import type { ProjectSummary } from "./types";
import { timeAgo } from "./ui";

interface HomeViewProps {
  apiBase: string;
  projects: ProjectSummary[];
  onCreate: (name: string, kind: ProjectKind) => Promise<boolean>;
  onOpenProject: (name: string) => void;
  /** Style picked before any project was open; the next project created gets it. */
  pendingStyleLabel?: string;
  onClearPendingStyle: () => void;
}

function suggestName(kind: ProjectKind, taken: Set<string>): string {
  const base = kind.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  if (!taken.has(base)) return base;
  let i = 2;
  while (taken.has(`${base}-${i}`)) i += 1;
  return `${base}-${i}`;
}

export const HomeView: React.FC<HomeViewProps> = ({ apiBase, projects, onCreate, onOpenProject, pendingStyleLabel, onClearPendingStyle }) => {
  const [selected, setSelected] = useState<ProjectKind | null>(null);
  const [name, setName] = useState("");
  const [creating, setCreating] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const taken = new Set(projects.map((p) => p.name));
  const recent = [...projects].sort((a, b) => (b.updated_ms ?? 0) - (a.updated_ms ?? 0)).slice(0, 8);
  const nameTaken = taken.has(name.trim());
  const nameInvalid = /[\\/:*?"<>|]|\.\./.test(name);

  useEffect(() => {
    if (selected) {
      setName(suggestName(selected, taken));
      window.requestAnimationFrame(() => inputRef.current?.select());
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);

  const submit = async () => {
    if (!selected || !name.trim() || nameTaken || nameInvalid || creating) return;
    setCreating(true);
    try {
      await onCreate(name.trim(), selected);
    } finally {
      setCreating(false);
    }
  };

  return (
    <div className="view-scroll">
      <div className="view-container">
        <h1 className="view-heading">What are you making?</h1>
        <p className="view-sub">
          Pick a starting point. You can mix formats later: every project can hold video, voice, slides and thumbnails.
        </p>

        {pendingStyleLabel && (
          <div className="callout" style={{ marginBottom: 16, alignItems: "center" }}>
            <Palette size={14} />
            <span style={{ flex: 1 }}>
              Your new project will use <strong>{pendingStyleLabel}</strong>. Choose what you're making.
            </span>
            <button type="button" className="icon-btn sm" onClick={onClearPendingStyle} aria-label="Don't use this style">
              <X size={14} />
            </button>
          </div>
        )}

        <div className="kind-grid" role="radiogroup" aria-label="Project type">
          {PROJECT_KINDS.map((k) => (
            <button
              key={k.id}
              type="button"
              role="radio"
              aria-checked={selected?.id === k.id}
              className={`kind-card ${selected?.id === k.id ? "selected" : ""}`}
              onClick={() => setSelected(k)}
            >
              <span className="kind-icon">{k.icon}</span>
              <span className="kind-title">{k.title}</span>
              <span className="kind-desc">{k.description}</span>
            </button>
          ))}
        </div>

        {selected && (
          <form
            className="create-bar"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
          >
            <div className="field">
              <label htmlFor="new-project-name">Project name</label>
              <input
                id="new-project-name"
                ref={inputRef}
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="e.g. barbershop-launch"
                autoComplete="off"
                spellCheck={false}
              />
              <span className="field-hint" style={nameTaken || nameInvalid ? { color: "var(--danger)" } : undefined}>
                {nameTaken
                  ? "A project with this name already exists."
                  : nameInvalid
                    ? "Names can't contain \\ / : * ? \" < > | or .."
                    : "Saved as a folder in your projects directory."}
              </span>
            </div>
            <button
              type="submit"
              className="btn primary lg"
              disabled={!name.trim() || nameTaken || nameInvalid || creating}
              style={{ marginBottom: 22 }}
            >
              {creating ? "Creating…" : "Create project"}
              <ArrowRight size={16} />
            </button>
          </form>
        )}

        <div style={{ marginTop: 44 }}>
          <h2 className="section-title">Recent projects</h2>
          {recent.length === 0 ? (
            <div className="empty-state card">
              <span className="empty-icon"><Clapperboard size={20} /></span>
              <h3>No projects yet</h3>
              <p>Choose what you're making above to create your first project.</p>
            </div>
          ) : (
            <div className="project-grid">
              {recent.map((p) => (
                <button key={p.name} type="button" className="project-card" onClick={() => onOpenProject(p.name)}>
                  <div className="project-thumb">
                    {p.thumb_url ? (
                      <img src={`${apiBase}${p.thumb_url}`} alt="" loading="lazy" />
                    ) : (
                      <KindIcon kind={p.kind} size={22} />
                    )}
                  </div>
                  <div className="project-meta">
                    <strong>{p.name}</strong>
                    <span>
                      {timeAgo(p.updated_ms ?? 0)}
                      {" · "}
                      {p.render_count
                        ? `${p.render_count} render${p.render_count === 1 ? "" : "s"}`
                        : `${p.clip_count ?? 0} clip${p.clip_count === 1 ? "" : "s"}`}
                    </span>
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
