import React from "react";
import {
  FolderOpen,
  Loader2,
  MoreHorizontal,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Scissors,
  Settings,
  Sparkles,
  Trash2,
} from "lucide-react";
import { KindIcon } from "./projectKinds";
import type { CliAgent, ProjectSummary } from "./types";
import { Menu, timeAgo } from "./ui";

export type AppView = "home" | "project" | "settings";

interface SidebarProps {
  projects: ProjectSummary[];
  activeName: string;
  view: AppView;
  collapsed: boolean;
  agent?: CliAgent;
  agentBusy: boolean;
  /** Projects where the director is working right now (possibly in the background). */
  runningProjects: string[];
  onToggleCollapse: () => void;
  onNewProject: () => void;
  onOpenProject: (name: string) => void;
  onOpenFolder: (name: string) => void;
  onDeleteProject: (name: string) => void;
  onSaveAsStyle: (name: string) => void;
  onOpenStyles: () => void;
  onOpenSettings: (section?: string) => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  projects,
  activeName,
  view,
  collapsed,
  agent,
  agentBusy,
  runningProjects,
  onToggleCollapse,
  onNewProject,
  onOpenProject,
  onOpenFolder,
  onDeleteProject,
  onSaveAsStyle,
  onOpenStyles,
  onOpenSettings,
}) => {
  const sorted = [...projects].sort((a, b) => (b.updated_ms ?? 0) - (a.updated_ms ?? 0));
  const agentState = agentBusy
    ? "busy"
    : agent?.available && agent?.signed_in !== false
      ? "ok"
      : "warn";

  return (
    <aside className="sidebar">
      <div className="sidebar-head" data-tauri-drag-region>
        <div className="wordmark" data-tauri-drag-region>
          <span className="logo-mark" aria-hidden="true">
            <Scissors size={13} strokeWidth={2.4} />
          </span>
          <span className="wordmark-text" data-tauri-drag-region>Cutroom</span>
        </div>
        <button
          type="button"
          className="icon-btn sm"
          onClick={onToggleCollapse}
          title={collapsed ? "Expand sidebar" : "Collapse sidebar"}
          aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
        >
          {collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
        </button>
      </div>

      <div className="sidebar-new">
        <button
          type="button"
          className={`btn block ${view === "home" ? "primary" : ""}`}
          onClick={onNewProject}
          title="New project"
        >
          <Plus size={15} />
          <span className="btn-label">New project</span>
        </button>
      </div>

      <div className="sidebar-section-label">Projects</div>
      <nav className="sidebar-list" aria-label="Projects">
        {sorted.length === 0 && !collapsed && (
          <div className="nav-sub" style={{ padding: "6px 8px", color: "var(--text-3)", fontSize: 12.5 }}>
            No projects yet.
          </div>
        )}
        {sorted.map((p) => {
          const active = view === "project" && p.name === activeName;
          const working = runningProjects.includes(p.name);
          return (
            <div
              key={p.name}
              className={`nav-item ${active ? "active" : ""}`}
              role="button"
              tabIndex={0}
              title={p.name}
              onClick={() => onOpenProject(p.name)}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  onOpenProject(p.name);
                }
              }}
            >
              <span className="nav-icon">
                {working ? <Loader2 size={15} className="spin" color="var(--accent)" /> : <KindIcon kind={p.kind} size={15} />}
              </span>
              <span className="nav-text">
                <span className="nav-title">{p.name}</span>
                <span className="nav-sub">
                  {working ? <span style={{ color: "var(--accent)" }}>Director working…</span> : timeAgo(p.updated_ms ?? 0)}
                  {working ? null : p.render_count ? " · Rendered" : p.clip_count ? ` · ${p.clip_count} clip${p.clip_count === 1 ? "" : "s"}` : " · Empty"}
                </span>
              </span>
              {!collapsed && (
                <span onClick={(e) => e.stopPropagation()}>
                  <Menu
                    placement="down-right"
                    trigger={({ open, toggle }) => (
                      <button
                        type="button"
                        className={`icon-btn sm nav-more ${open ? "open" : ""}`}
                        aria-label={`More actions for ${p.name}`}
                        onClick={toggle}
                      >
                        <MoreHorizontal size={15} />
                      </button>
                    )}
                  >
                    {(close) => (
                      <>
                        <button
                          type="button"
                          className="menu-item"
                          onClick={() => {
                            close();
                            onOpenFolder(p.name);
                          }}
                        >
                          <FolderOpen size={15} /> Show in folder
                        </button>
                        <button
                          type="button"
                          className="menu-item"
                          onClick={() => {
                            close();
                            onSaveAsStyle(p.name);
                          }}
                        >
                          <Palette size={15} /> Save as a style…
                        </button>
                        <div className="menu-sep" />
                        <button
                          type="button"
                          className="menu-item danger"
                          onClick={() => {
                            close();
                            onDeleteProject(p.name);
                          }}
                        >
                          <Trash2 size={15} /> Delete project…
                        </button>
                      </>
                    )}
                  </Menu>
                </span>
              )}
            </div>
          );
        })}
      </nav>

      <div className="sidebar-foot">
        <button type="button" className="nav-item" onClick={onOpenStyles} title="Styles">
          <span className="nav-icon"><Sparkles size={15} /></span>
          <span className="nav-text"><span className="nav-title">Styles</span></span>
        </button>
        <button
          type="button"
          className={`nav-item ${view === "settings" ? "active" : ""}`}
          onClick={() => onOpenSettings()}
          title="Settings"
        >
          <span className="nav-icon"><Settings size={15} /></span>
          <span className="nav-text"><span className="nav-title">Settings</span></span>
        </button>
        <button
          type="button"
          className="sidebar-agent"
          onClick={() => onOpenSettings("ai")}
          title={agent ? `AI director: ${agent.label}` : "Set up an AI director"}
        >
          <span className={`status-dot ${agentState}`} />
          <span className="agent-name">{agent ? agent.label : "No AI connected"}</span>
          <span className="agent-sub" style={{ color: "var(--text-3)", fontSize: 12 }}>
            {agentBusy
              ? "Working"
              : !agent?.available
                ? "Set up"
                : agent.signed_in === false
                  ? "Sign in"
                  : "Ready"}
          </span>
        </button>
      </div>
    </aside>
  );
};
