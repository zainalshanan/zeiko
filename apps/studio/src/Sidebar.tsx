import React, { useState } from "react";
import {
  Download,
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
  X,
} from "lucide-react";
import { KindIcon } from "./projectKinds";
import type { CliAgent, ProjectSummary } from "./types";
import { fmtUntil, limitSeverity, type PlanLimits } from "./UsageSection";
import { Menu, readPref, timeAgo, writePref } from "./ui";

export type AppView = "home" | "project" | "settings";

interface SidebarProps {
  projects: ProjectSummary[];
  activeName: string;
  view: AppView;
  collapsed: boolean;
  agent?: CliAgent;
  /** Every detected AI agent, to point out updates. */
  agents: CliAgent[];
  agentBusy: boolean;
  /** Claude Code plan limits, when Claude is the director. */
  planLimits?: PlanLimits | null;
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
  agents,
  agentBusy,
  planLimits,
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

  // The plan window closest to running out is the one worth showing.
  const limitWindow =
    agent?.id === "claude" && planLimits?.windows.length
      ? planLimits.windows.reduce((a, b) => (b.used_percent > a.used_percent ? b : a))
      : null;
  const limitSev = limitWindow ? limitSeverity(limitWindow.used_percent, planLimits?.warn_percent) : "ok";
  const limitResets = limitWindow ? fmtUntil(limitWindow.resets_at, Date.now()) : null;

  // Hidden per version, so the next release shows up again.
  const [hiddenUpdates, setHiddenUpdates] = useState<Record<string, string>>({});
  const update = agents.find(
    (a) =>
      a.available &&
      a.update_available &&
      a.latest_version &&
      (hiddenUpdates[a.id] ?? readPref(`cutroom.updateHidden.${a.id}`, "")) !== a.latest_version
  );
  const hideUpdate = (a: CliAgent) => {
    writePref(`cutroom.updateHidden.${a.id}`, a.latest_version ?? "");
    setHiddenUpdates((prev) => ({ ...prev, [a.id]: a.latest_version ?? "" }));
  };

  return (
    <aside className="sidebar">
      <div className="sidebar-head" data-tauri-drag-region>
        <div className="wordmark" data-tauri-drag-region>
          <span className="logo-mark" aria-hidden="true">
            <Scissors size={13} strokeWidth={2.4} />
          </span>
          <span className="wordmark-text" data-tauri-drag-region>Zeiko</span>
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
        {update && (
          <div className="sidebar-update">
            <button
              type="button"
              className="sidebar-update-main"
              onClick={() => onOpenSettings("ai")}
              title={`${update.label} ${update.latest_version} is out (you have ${update.version ?? "an older version"})`}
            >
              <Download size={14} />
              <span className="nav-text">Update {update.label.replace(/\s+CLI$/i, "")}</span>
            </button>
            {!collapsed && (
              <button type="button" className="icon-btn sm" aria-label="Hide this update" title="Hide until the next version" onClick={() => hideUpdate(update)}>
                <X size={13} />
              </button>
            )}
          </div>
        )}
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
        {limitWindow && (
          <button
            type="button"
            className="sidebar-limit"
            onClick={() => onOpenSettings("usage")}
            title={`${limitWindow.label}: ${Math.round(limitWindow.used_percent)}% used${limitResets ? `, resets ${limitResets}` : ""}. Open usage`}
          >
            <span className="sidebar-limit-text">
              <span>{limitWindow.label}</span>
              <span className={`usage-limit-pct sev-${limitSev}`}>{Math.round(limitWindow.used_percent)}%</span>
            </span>
            <span className="usage-meter" aria-hidden>
              <span className={`usage-meter-fill sev-${limitSev}`} style={{ width: `${Math.min(100, limitWindow.used_percent)}%` }} />
            </span>
          </button>
        )}
      </div>
    </aside>
  );
};
