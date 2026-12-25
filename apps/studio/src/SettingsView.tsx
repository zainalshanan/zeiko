import React, { useEffect, useState } from "react";
import { AGENT_IDS, AgentSetupButton, AgentUpdateButton, SetupPanel } from "./SetupPanel";
import {
  AlertTriangle,
  Bot,
  Boxes,
  CheckCircle2,
  Cpu,
  ExternalLink,
  Folder,
  FolderPlus,
  Gauge,
  Image as ImageIcon,
  Palette,
  Info,
  Keyboard,
  Plug,
  Plus,
  RefreshCw,
  Trash2,
  Wand2,
} from "lucide-react";
import type {
  CliAgent,
  DetectedMcpServer,
  EnvTool,
  McpIntegrationSummary,
  ProjectSnap,
  ProviderCap,
} from "./types";
import { CommandBox, confirmDialog, Dialog, Switch } from "./ui";
import { UsageSection } from "./UsageSection";

export type SettingsSection = "ai" | "usage" | "integrations" | "brand" | "engines" | "system" | "shortcuts" | "about";
export type PermissionMode = "full-access" | "supervised";

const SECTIONS: Array<{ id: SettingsSection; label: string; icon: React.ReactNode; group: string }> = [
  { id: "ai", label: "AI director", icon: <Bot size={15} />, group: "Workspace" },
  { id: "usage", label: "Usage", icon: <Gauge size={15} />, group: "Workspace" },
  { id: "integrations", label: "Integrations", icon: <Plug size={15} />, group: "Workspace" },
  { id: "brand", label: "Brand kit", icon: <Palette size={15} />, group: "Workspace" },
  { id: "engines", label: "Engines", icon: <Boxes size={15} />, group: "Workspace" },
  { id: "system", label: "System check", icon: <Cpu size={15} />, group: "App" },
  { id: "shortcuts", label: "Keyboard shortcuts", icon: <Keyboard size={15} />, group: "App" },
  { id: "about", label: "About", icon: <Info size={15} />, group: "App" },
];

const AGENT_INSTALL: Record<string, { command?: string; note: string }> = {
  claude: { note: "Uses your Claude subscription." },
  agy: { note: "Uses your Google account." },
  codex: { note: "Uses your ChatGPT plan." },
};

const ENGINE_STAGES: Array<{ stage: string; label: string; help: string }> = [
  { stage: "asr", label: "Transcription", help: "Turns speech into word-timed captions and the editable transcript." },
  { stage: "animator", label: "Motion graphics", help: "Renders titles, callouts and animated scenes." },
  { stage: "visuals", label: "Images & illustrations", help: "Creates still graphics, icons and diagrams." },
  { stage: "audio", label: "Sound", help: "Music, sound effects, ducking and loudness." },
];

const PROVIDER_NAMES: Record<string, string> = {
  "parakeet-onnx": "NVIDIA Parakeet (local)",
  whisperx: "WhisperX (local, 99+ languages)",
  deepgram: "Deepgram Nova-3 (cloud)",
  "srt-import": "Import .srt subtitles",
  auto: "Automatic (AI picks per scene)",
  "html-gsap": "HTML + GSAP",
  hyperframes: "HyperFrames",
  remotion: "Remotion",
  manim: "Manim (math & diagrams)",
  "code-svg": "Code-drawn SVG (free)",
  "recraft-svg": "Recraft vector (cloud)",
  "nano-banana-3": "Nano Banana (Gemini, cloud)",
  "local-sfx": "Built-in sound library",
  "epidemic-mcp": "Epidemic Sound (MCP)",
  "mmaudio-v2": "MMAudio foley (local)",
};

export const SHORTCUTS: Array<[string[], string]> = [
  [["Space"], "Play / pause"],
  [["←", "→"], "Move playhead 1s (hold Shift for 0.1s)"],
  [["J", "L"], "Jump back / forward 2s"],
  [["1"], "Video stage"],
  [["3"], "Transcript"],
  [["F"], "Mirror video"],
  [["C"], "Pin a spot on the frame to direct an AI change"],
  [["Delete"], "Delete selected timeline item"],
  [["Ctrl", "Z"], "Undo (includes AI director edits)"],
  [["Ctrl", "Shift", "Z"], "Redo"],
  [["Ctrl", "S"], "Render video"],
  [["Ctrl", "Shift", "R"], "Start / stop recording (works anywhere)"],
  [["?"], "Show shortcuts"],
];

interface SettingsViewProps {
  apiBase: string;
  section: SettingsSection;
  onSection: (s: SettingsSection) => void;
  agents: CliAgent[];
  defaultAgent: string;
  onChangeDefaultAgent: (id: string) => void;
  permissionMode: PermissionMode;
  onChangePermissionMode: (m: PermissionMode) => void;
  doctor: Record<string, EnvTool>;
  onRecheck: () => Promise<void>;
  /** Ask the agents again for their version and models, and look for updates. */
  onRefreshAgents: () => Promise<void>;
  providers: ProviderCap[];
  project: ProjectSnap | null;
  activeName: string;
  onSwitchProvider: (stage: string, provider: string) => Promise<void>;
  onNotify: (msg: string) => void;
  onShowOnboarding: () => void;
  onOpenBrandKit: () => void;
}

type WorkspaceSettings = { share_brand_kit: boolean; all_claude_tools: boolean; folders: string[] };

/** Workspace-wide settings stored next to the Zeiko folder (`cutroom_settings.json`, `workspace_folders.json`). */
function useWorkspaceSettings(apiBase: string, onNotify: (m: string) => void) {
  const [settings, setSettings] = useState<WorkspaceSettings | null>(null);
  useEffect(() => {
    fetch(`${apiBase}/api/workspace/settings`)
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => d && setSettings(d))
      .catch(() => {});
  }, [apiBase]);
  const save = async (patch: Partial<WorkspaceSettings>): Promise<boolean> => {
    try {
      const res = await fetch(`${apiBase}/api/workspace/settings`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patch),
      });
      if (!res.ok) throw new Error(await res.text());
      setSettings(await res.json());
      return true;
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e));
      return false;
    }
  };
  return { settings, save };
}

export const SettingsView: React.FC<SettingsViewProps> = (props) => {
  const { section, onSection } = props;
  const groups = Array.from(new Set(SECTIONS.map((s) => s.group)));
  return (
    <div className="settings">
      <nav className="settings-nav" aria-label="Settings">
        {groups.map((g) => (
          <React.Fragment key={g}>
            <div className="nav-group-label">{g}</div>
            {SECTIONS.filter((s) => s.group === g).map((s) => (
              <button
                key={s.id}
                type="button"
                className={`nav-item ${section === s.id ? "active" : ""}`}
                onClick={() => onSection(s.id)}
              >
                <span className="nav-icon">{s.icon}</span>
                <span className="nav-text"><span className="nav-title">{s.label}</span></span>
              </button>
            ))}
          </React.Fragment>
        ))}
      </nav>
      <div className="settings-content">
        <div className="settings-page">
          {section === "ai" && <AiSection {...props} />}
          {section === "usage" && (
            <UsageSection
              apiBase={props.apiBase}
              claudeInstalled={props.agents.some((a) => a.id === "claude" && a.available)}
            />
          )}
          {section === "integrations" && <IntegrationsSection apiBase={props.apiBase} onNotify={props.onNotify} />}
          {section === "brand" && <BrandSection {...props} />}
          {section === "engines" && <EnginesSection {...props} />}
          {section === "system" && <SystemSection {...props} />}
          {section === "shortcuts" && <ShortcutsSection />}
          {section === "about" && <AboutSection onShowOnboarding={props.onShowOnboarding} />}
        </div>
      </div>
    </div>
  );
};

/* ---------------- AI director ---------------- */
const AiSection: React.FC<SettingsViewProps> = (props) => {
  const { agents, defaultAgent, onChangeDefaultAgent, permissionMode, onChangePermissionMode, onRecheck, onRefreshAgents, onNotify } = props;
  const [checking, setChecking] = useState(false);
  const [connectingMcp, setConnectingMcp] = useState<string | null>(null);

  const connectZeikoMcp = async (agentId: string) => {
    setConnectingMcp(agentId);
    try {
      const r = await fetch(`${props.apiBase}/api/agents/register-mcp`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ agent: agentId }),
      });
      const data = await r.json().catch(() => ({}));
      if (!r.ok) {
        onNotify(typeof data === "string" ? data : data?.message || `Failed to register Zeiko MCP (HTTP ${r.status})`);
      } else {
        onNotify(data?.message || "Connected Zeiko MCP");
        await onRecheck();
      }
    } catch (e) {
      onNotify(e instanceof Error ? e.message : "Failed to connect Zeiko MCP");
    } finally {
      setConnectingMcp(null);
    }
  };
  return (
    <>
      <div>
        <h2>AI director</h2>
        <p className="page-sub">
          Zeiko uses the AI coding agent you already pay for. It runs on your computer, edits your project files and renders
          with Zeiko's tools. No extra API keys needed.
        </p>
      </div>

      <div className="settings-group">
        <div className="insp-head">
          <div className="settings-group-title">Agents on this computer</div>
          <button
            type="button"
            className="btn sm ghost"
            disabled={checking}
            onClick={async () => {
              setChecking(true);
              try {
                await onRefreshAgents();
              } finally {
                setChecking(false);
              }
            }}
          >
            <RefreshCw size={14} className={checking ? "spin" : ""} /> Check again
          </button>
        </div>
        <div className="list-card">
          {agents.map((a) => {
            const install = AGENT_INSTALL[a.id];
            const isDefault = defaultAgent === a.id;
            return (
              <div key={a.id} className="list-row" style={{ alignItems: a.available ? "center" : "flex-start" }}>
                <span className="row-icon"><Bot size={16} /></span>
                <div className="row-main">
                  <div className="row-title">
                    {a.label}
                    {!a.available ? (
                      <span className="badge">Not installed</span>
                    ) : a.signed_in === true ? (
                      <span className="badge ok"><span className="status-dot ok" /> Signed in</span>
                    ) : a.signed_in === false ? (
                      <span className="badge warn"><span className="status-dot warn" /> Sign in needed</span>
                    ) : (
                      <span className="badge ok"><span className="status-dot ok" /> Installed</span>
                    )}
                    {isDefault && a.available && <span className="badge accent">Default</span>}
                    {a.available && a.mcp_registered === true && (
                      <span className="badge ok" title="Zeiko MCP tools are connected">
                        <Plug size={11} /> Zeiko MCP
                      </span>
                    )}
                  </div>
                  <div className="row-sub">
                    {a.available && a.signed_in === true && a.account_label
                      ? `Signed in as ${a.account_label}.`
                      : a.auth_model
                        ? `Uses your ${a.auth_model.replace(/ subscription$/i, "")} plan.`
                        : install?.note}
                    {a.available && a.version && (
                      <> Version {a.version}{a.latest_version && !a.update_available ? " (latest)" : ""}.</>
                    )}
                  </div>
                  {!a.available && install && !AGENT_IDS.includes(a.id) && (
                    <div style={{ marginTop: 8, display: "flex", flexDirection: "column", gap: 6 }}>
                      {install.command && <CommandBox command={install.command} />}
                      <span className="row-sub">{install.note}</span>
                    </div>
                  )}
                </div>
                <div className="row-actions">
                  {a.available && a.update_available && a.latest_version && (
                    <AgentUpdateButton
                      apiBase={props.apiBase}
                      agentId={a.id}
                      latest={a.latest_version}
                      onDone={async (error) => {
                        await onRefreshAgents();
                        onNotify(error ?? `${a.label} is up to date.`);
                      }}
                    />
                  )}
                  {(AGENT_IDS.includes(a.id) || (a.available && a.signed_in === false)) && (
                    <AgentSetupButton
                      apiBase={props.apiBase}
                      agentId={a.id}
                      installed={a.available}
                      signedIn={a.signed_in}
                      onChanged={onRecheck}
                    />
                  )}
                  {a.available && a.mcp_registered === false && (
                    <button
                      type="button"
                      className="btn sm"
                      disabled={connectingMcp === a.id}
                      onClick={() => void connectZeikoMcp(a.id)}
                      title="Register Zeiko's local MCP server for this CLI"
                    >
                      <Plug size={13} /> {connectingMcp === a.id ? "Connecting…" : "Connect Zeiko MCP"}
                    </button>
                  )}
                  {a.available && !isDefault && (
                    <button type="button" className="btn sm" onClick={() => onChangeDefaultAgent(a.id)}>
                      Make default
                    </button>
                  )}
                </div>
              </div>
            );
          })}
          {agents.length === 0 && (
            <div className="list-row"><span className="row-sub">Looking for agents… is the Zeiko engine running?</span></div>
          )}
        </div>
      </div>

      <FoldersGroup {...props} />

      <div className="settings-group">
        <div className="settings-group-title">How much the director can do on its own</div>
        <button
          type="button"
          className={`radio-card ${permissionMode === "full-access" ? "selected" : ""}`}
          onClick={() => onChangePermissionMode("full-access")}
        >
          <span className="radio-dot" />
          <span>
            <span className="radio-title">Full access</span>
            <span className="radio-sub" style={{ display: "block" }}>
              Edits, renders and runs tools without stopping to ask. Fastest. Every change can still be undone with Ctrl+Z.
            </span>
          </span>
        </button>
        <button
          type="button"
          className={`radio-card ${permissionMode === "supervised" ? "selected" : ""}`}
          onClick={() => onChangePermissionMode("supervised")}
        >
          <span className="radio-dot" />
          <span>
            <span className="radio-title">Ask first</span>
            <span className="radio-sub" style={{ display: "block" }}>
              Can change project files but asks before running other commands. Best while you're learning what it does.
            </span>
          </span>
        </button>
      </div>
    </>
  );
};

const FoldersGroup: React.FC<SettingsViewProps> = ({ apiBase, onNotify, activeName }) => {
  const { settings, save } = useWorkspaceSettings(apiBase, onNotify);
  const [draft, setDraft] = useState("");
  const folders = settings?.folders ?? [];
  const add = async () => {
    const path = draft.trim().replace(/^"|"$/g, "");
    if (!path) return;
    if (await save({ folders: [...folders, path] })) setDraft("");
  };
  return (
    <div className="settings-group">
      <div className="settings-group-title">Folders the director can use</div>
      <div className="settings-group-sub">
        Each project is a plain folder the director works in. Add other folders it may read and write, such as a client's
        website code or a folder of brand assets, and mention them in chat.
      </div>
      <div className="list-card">
        <div className="list-row">
          <span className="row-icon"><Folder size={16} /></span>
          <div className="row-main">
            <div className="row-title">This project{activeName ? `: ${activeName}` : ""}</div>
            <div className="row-sub">Always available. Footage, edits, renders and scripts live here.</div>
          </div>
          <span className="badge">Always</span>
        </div>
        {folders.map((f) => (
          <div key={f} className="list-row">
            <span className="row-icon"><Folder size={16} /></span>
            <div className="row-main">
              <div className="row-title" style={{ overflowWrap: "anywhere" }}>{f}</div>
            </div>
            <div className="row-actions">
              <button
                type="button"
                className="icon-btn sm"
                aria-label={`Remove ${f}`}
                title="Remove"
                onClick={() => void save({ folders: folders.filter((x) => x !== f) })}
              >
                <Trash2 size={14} />
              </button>
            </div>
          </div>
        ))}
        <form
          className="list-row"
          onSubmit={(e) => {
            e.preventDefault();
            void add();
          }}
        >
          <span className="row-icon"><FolderPlus size={16} /></span>
          <input
            id="add-folder"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="Paste a folder path, e.g. C:\Users\you\Desktop\client-site"
            style={{ flex: 1, minWidth: 0 }}
            aria-label="Folder path"
          />
          <button type="submit" className="btn sm" disabled={!draft.trim()}>
            Add folder
          </button>
        </form>
      </div>
    </div>
  );
};

/* ---------------- Brand kit ---------------- */
const BrandSection: React.FC<SettingsViewProps> = ({ apiBase, onNotify, onOpenBrandKit }) => {
  const { settings, save } = useWorkspaceSettings(apiBase, onNotify);
  const shared = settings?.share_brand_kit ?? false;
  return (
    <>
      <div>
        <h2>Brand kit</h2>
        <p className="page-sub">
          Optional. Your name, colors, fonts, call to action and rules. Nothing here is sent to the AI unless you turn sharing on.
        </p>
      </div>
      <div className="list-card">
        <div className="list-row">
          <div className="row-main">
            <div className="row-title">Share my brand kit with the AI director</div>
            <div className="row-sub">
              {shared
                ? "On. The director follows your brand kit and rules in every project, and can add rules you ask it to remember."
                : "Off. The director works without any brand context and can't read or change your brand kit."}
            </div>
          </div>
          <div className="row-actions">
            <Switch
              checked={shared}
              label="Share my brand kit with the AI director"
              disabled={!settings}
              onChange={(next) => void save({ share_brand_kit: next })}
            />
          </div>
        </div>
        <div className="list-row">
          <div className="row-main">
            <div className="row-title">Brand details and rules</div>
            <div className="row-sub">Edit them any time, whether or not they're shared.</div>
          </div>
          <div className="row-actions">
            <button type="button" className="btn sm" onClick={onOpenBrandKit}>Edit brand kit</button>
          </div>
        </div>
      </div>
    </>
  );
};

/* ---------------- Integrations ---------------- */
type IntegrationsData = { managed: McpIntegrationSummary[]; detected: DetectedMcpServer[] };

const IntegrationsSection: React.FC<{ apiBase: string; onNotify: (m: string) => void }> = ({ apiBase, onNotify }) => {
  const [data, setData] = useState<IntegrationsData>({ managed: [], detected: [] });
  const [loading, setLoading] = useState(true);
  const { settings, save: saveSettings } = useWorkspaceSettings(apiBase, onNotify);
  const allTools = settings?.all_claude_tools ?? false;
  const [dialog, setDialog] = useState<null | "nanobanana" | "higgsfield" | "custom">(null);

  const load = async () => {
    setLoading(true);
    try {
      const res = await fetch(`${apiBase}/api/integrations`);
      if (res.ok) setData(await res.json());
    } catch {
      onNotify("Couldn't load integrations. Is the Zeiko engine running?");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const save = async (body: Record<string, unknown>) => {
    const res = await fetch(`${apiBase}/api/integrations`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) throw new Error(await res.text());
    await load();
  };

  const remove = async (name: string) => {
    const ok = await confirmDialog({
      title: `Remove ${name}?`,
      body: "The director will no longer be able to use it. You can add it again later.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    await fetch(`${apiBase}/api/integrations/${encodeURIComponent(name)}`, { method: "DELETE" });
    await load();
    onNotify(`Removed ${name}`);
  };

  const toggle = async (item: McpIntegrationSummary) => {
    await save({
      name: item.name,
      transport: item.transport,
      command: item.command ?? undefined,
      args: item.args,
      url: item.url ?? undefined,
      env: Object.fromEntries(item.env_keys.map((k) => [k, ""])),
      headers: Object.fromEntries(item.header_keys.map((k) => [k, ""])),
      enabled: !item.enabled,
    });
  };

  const has = (needle: string) =>
    data.managed.some((m) => m.name.toLowerCase().includes(needle)) ||
    data.detected.some((d) => d.name.toLowerCase().includes(needle));

  const catalog = [
    {
      id: "nanobanana" as const,
      name: "Nano Banana",
      desc: "Image generation and editing with Google Gemini. Needs a Google AI Studio API key.",
      icon: <ImageIcon size={16} />,
      connected: has("banana"),
    },
    {
      id: "higgsfield" as const,
      name: "Higgsfield",
      desc: "AI video and image generation. Needs a paid Higgsfield plan; you sign in through Claude Code.",
      icon: <Wand2 size={16} />,
      connected: has("higgsfield"),
    },
  ];

  return (
    <>
      <div>
        <h2>Integrations</h2>
        <p className="page-sub">
          Give the director extra tools through MCP servers: image and video generators, stock libraries, design apps. Connected
          tools are passed to Claude Code on every run. Antigravity and Codex use the MCP servers in their own settings.
        </p>
      </div>

      <div className="list-card">
        <div className="list-row">
          <div className="row-main">
            <div className="row-title">Use all my Claude Code tools</div>
            <div className="row-sub">
              {allTools
                ? "On. The director also gets every connector, plugin and tool from your Claude Code setup. Runs use more tokens."
                : "Off. The director gets Zeiko, the integrations below and the tools it needs for editing. Runs use fewer tokens."}
            </div>
          </div>
          <div className="row-actions">
            <Switch
              checked={allTools}
              label="Use all my Claude Code tools"
              disabled={!settings}
              onChange={(next) => void saveSettings({ all_claude_tools: next })}
            />
          </div>
        </div>
      </div>

      <div className="settings-group">
        <div className="insp-head">
          <div className="settings-group-title">Connected</div>
          <button type="button" className="btn sm ghost" onClick={() => void load()} disabled={loading}>
            <RefreshCw size={14} className={loading ? "spin" : ""} /> Refresh
          </button>
        </div>
        <div className="list-card">
          {data.managed.map((m) => (
            <div key={`m-${m.name}`} className="list-row">
              <span className="row-icon"><Plug size={16} /></span>
              <div className="row-main">
                <div className="row-title">
                  {m.name}
                  <span className="badge">{m.transport === "http" ? "Remote" : "Local"}</span>
                </div>
                <div className="row-sub">
                  Added in Zeiko
                  {m.env_keys.length > 0 && <> · key stored: <code>{m.env_keys.join(", ")}</code></>}
                </div>
              </div>
              <div className="row-actions">
                <Switch checked={m.enabled} label={`Enable ${m.name}`} onChange={() => void toggle(m)} />
                <button type="button" className="icon-btn sm" title="Remove" aria-label={`Remove ${m.name}`} onClick={() => void remove(m.name)}>
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
          ))}
          {data.detected.map((d) => (
            <div key={`d-${d.source}-${d.name}`} className="list-row">
              <span className="row-icon"><Plug size={16} /></span>
              <div className="row-main">
                <div className="row-title">
                  {d.name}
                  <span className="badge">{d.transport === "http" ? "Remote" : "Local"}</span>
                </div>
                <div className="row-sub">From {d.source}. Manage it there.</div>
              </div>
              {allTools || d.source === "Antigravity CLI" || /higgsfield|banana/i.test(d.name) ? (
                <span className="badge ok"><CheckCircle2 size={12} /> Available</span>
              ) : (
                <span className="badge">Not used</span>
              )}
            </div>
          ))}
          {!loading && data.managed.length === 0 && data.detected.length === 0 && (
            <div className="list-row"><span className="row-sub">Nothing connected yet. Add one below.</span></div>
          )}
        </div>
      </div>

      <div className="settings-group">
        <div className="settings-group-title">Add an integration</div>
        <div className="list-card">
          {catalog.map((c) => (
            <div key={c.id} className="list-row">
              <span className="row-icon">{c.icon}</span>
              <div className="row-main">
                <div className="row-title">{c.name}</div>
                <div className="row-sub">{c.desc}</div>
              </div>
              <div className="row-actions">
                {c.connected ? (
                  <span className="badge ok"><CheckCircle2 size={12} /> Connected</span>
                ) : (
                  <button type="button" className="btn sm" onClick={() => setDialog(c.id)}>Connect</button>
                )}
              </div>
            </div>
          ))}
          <div className="list-row">
            <span className="row-icon"><Plus size={16} /></span>
            <div className="row-main">
              <div className="row-title">Custom MCP server</div>
              <div className="row-sub">Any MCP server: a local command (npx, uvx, an .exe) or a remote URL.</div>
            </div>
            <div className="row-actions">
              <button type="button" className="btn sm" onClick={() => setDialog("custom")}>Add</button>
            </div>
          </div>
        </div>
      </div>

      {dialog === "nanobanana" && (
        <NanoBananaDialog
          onClose={() => setDialog(null)}
          onSave={async (key) => {
            await save({
              name: "nanobanana",
              transport: "stdio",
              command: "npx",
              args: ["-y", "@ycse/nanobanana-mcp@1.1.1"],
              env: { GOOGLE_AI_API_KEY: key },
              enabled: true,
            });
            onNotify("Nano Banana connected. The director can now generate images.");
            setDialog(null);
          }}
        />
      )}
      {dialog === "higgsfield" && <HiggsfieldDialog onClose={() => { setDialog(null); void load(); }} />}
      {dialog === "custom" && (
        <CustomMcpDialog
          onClose={() => setDialog(null)}
          onSave={async (body) => {
            await save(body);
            onNotify(`${String(body.name)} added`);
            setDialog(null);
          }}
        />
      )}
    </>
  );
};

const NanoBananaDialog: React.FC<{ onClose: () => void; onSave: (key: string) => Promise<void> }> = ({ onClose, onSave }) => {
  const [key, setKey] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  return (
    <Dialog
      title="Connect Nano Banana"
      subtitle="Lets the director generate and edit images with Google Gemini."
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn ghost" onClick={onClose}>Cancel</button>
          <button
            type="button"
            className="btn primary"
            disabled={!key.trim() || saving}
            onClick={async () => {
              setSaving(true);
              setError("");
              try {
                await onSave(key.trim());
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e));
              } finally {
                setSaving(false);
              }
            }}
          >
            {saving ? "Connecting…" : "Connect"}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="nb-key">Google AI Studio API key</label>
        <input id="nb-key" type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder="AIza…" autoFocus />
        <span className="field-hint">
          Create one at aistudio.google.com/apikey. It's stored on this computer in <code>integrations.json</code> and only sent
          to the Nano Banana server.
        </span>
      </div>
      <div className="callout"><Info size={14} /> Requires Node.js. The server is downloaded with npx the first time the director uses it.</div>
      {error && <div className="callout warn"><AlertTriangle size={14} /> {error}</div>}
    </Dialog>
  );
};

const HiggsfieldDialog: React.FC<{ onClose: () => void }> = ({ onClose }) => (
  <Dialog
    title="Connect Higgsfield"
    subtitle="Higgsfield signs in through your browser, so it's added to Claude Code once and Zeiko picks it up automatically."
    onClose={onClose}
    footer={<button type="button" className="btn primary" onClick={onClose}>Done, refresh</button>}
  >
    <div className="field">
      <span className="field-label">1. Add the server to Claude Code</span>
      <CommandBox command="claude mcp add --transport http --scope user higgsfield https://mcp.higgsfield.ai/mcp" />
    </div>
    <div className="field">
      <span className="field-label">2. Sign in</span>
      <span className="field-hint">
        Open a terminal, run <code>claude</code>, type <code>/mcp</code>, pick <strong>higgsfield</strong> and finish the browser
        sign-in. A paid Higgsfield plan is required.
      </span>
    </div>
    <div className="field">
      <span className="field-label">3. Come back here</span>
      <span className="field-hint">Close this dialog. Higgsfield appears under Connected, and the director can use it.</span>
    </div>
    <a className="btn sm ghost" style={{ alignSelf: "flex-start" }} href="https://higgsfield.ai/mcp" target="_blank" rel="noreferrer">
      Higgsfield MCP docs <ExternalLink size={13} />
    </a>
  </Dialog>
);

const CustomMcpDialog: React.FC<{ onClose: () => void; onSave: (body: Record<string, unknown>) => Promise<void> }> = ({
  onClose,
  onSave,
}) => {
  const [name, setName] = useState("");
  const [transport, setTransport] = useState<"stdio" | "http">("stdio");
  const [command, setCommand] = useState("");
  const [args, setArgs] = useState("");
  const [url, setUrl] = useState("");
  const [env, setEnv] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  const parseKv = (text: string) =>
    Object.fromEntries(
      text
        .split(/\r?\n/)
        .map((l) => l.trim())
        .filter((l) => l && l.includes("="))
        .map((l) => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()])
    );

  return (
    <Dialog
      title="Add a custom MCP server"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn ghost" onClick={onClose}>Cancel</button>
          <button
            type="button"
            className="btn primary"
            disabled={saving || !name.trim() || (transport === "stdio" ? !command.trim() : !url.trim())}
            onClick={async () => {
              setSaving(true);
              setError("");
              try {
                await onSave(
                  transport === "stdio"
                    ? {
                        name: name.trim(),
                        transport,
                        command: command.trim(),
                        args: args.trim() ? args.trim().split(/\s+/) : [],
                        env: parseKv(env),
                        enabled: true,
                      }
                    : { name: name.trim(), transport, url: url.trim(), headers: parseKv(env), enabled: true }
                );
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e));
              } finally {
                setSaving(false);
              }
            }}
          >
            {saving ? "Adding…" : "Add server"}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="mcp-name">Name</label>
        <input id="mcp-name" value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. elevenlabs" autoFocus />
        <span className="field-hint">Letters, numbers, dashes and underscores.</span>
      </div>
      <div className="field">
        <span className="field-label">Type</span>
        <div className="insp-seg">
          <button type="button" className={transport === "stdio" ? "active" : ""} onClick={() => setTransport("stdio")}>
            Local command
          </button>
          <button type="button" className={transport === "http" ? "active" : ""} onClick={() => setTransport("http")}>
            Remote URL
          </button>
        </div>
      </div>
      {transport === "stdio" ? (
        <div className="field-row">
          <div className="field">
            <label htmlFor="mcp-cmd">Command</label>
            <input id="mcp-cmd" value={command} onChange={(e) => setCommand(e.target.value)} placeholder="npx" />
          </div>
          <div className="field">
            <label htmlFor="mcp-args">Arguments</label>
            <input id="mcp-args" value={args} onChange={(e) => setArgs(e.target.value)} placeholder="-y some-mcp-server" />
          </div>
        </div>
      ) : (
        <div className="field">
          <label htmlFor="mcp-url">Server URL</label>
          <input id="mcp-url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://example.com/mcp" />
        </div>
      )}
      <div className="field">
        <label htmlFor="mcp-env">{transport === "stdio" ? "Environment variables" : "Headers"} (optional)</label>
        <textarea
          id="mcp-env"
          rows={3}
          value={env}
          onChange={(e) => setEnv(e.target.value)}
          placeholder={transport === "stdio" ? "API_KEY=…" : "Authorization=Bearer …"}
          style={{ fontFamily: "var(--font-mono)", fontSize: 12 }}
        />
        <span className="field-hint">One per line as KEY=value. Stored only on this computer.</span>
      </div>
      {error && <div className="callout warn"><AlertTriangle size={14} /> {error}</div>}
    </Dialog>
  );
};

/* ---------------- Engines ---------------- */
const EnginesSection: React.FC<SettingsViewProps> = ({ providers, project, activeName, onSwitchProvider }) => (
  <>
    <div>
      <h2>Engines</h2>
      <p className="page-sub">
        The local and cloud tools behind each step. The defaults work well; change them only if you need something specific.
        {activeName ? <> These settings apply to <strong>{activeName}</strong>.</> : null}
      </p>
    </div>
    {!project ? (
      <div className="callout"><Info size={14} /> Open a project to change its engines.</div>
    ) : (
      <div className="list-card">
        {ENGINE_STAGES.map(({ stage, label, help }) => {
          const options = providers.filter((p) => p.stage === stage);
          const active = project.config.providers[stage as keyof ProjectSnap["config"]["providers"]]?.active ?? "";
          const activeCap = options.find((o) => o.id === active);
          return (
            <div key={stage} className="list-row">
              <div className="row-main">
                <div className="row-title">{label}</div>
                <div className="row-sub">{activeCap?.description || help}</div>
              </div>
              <div className="row-actions">
                <select
                  value={active}
                  onChange={(e) => void onSwitchProvider(stage, e.target.value)}
                  style={{ minWidth: 230 }}
                  aria-label={label}
                >
                  {stage === "animator" && <option value="auto">{PROVIDER_NAMES.auto}</option>}
                  {options.map((o) => (
                    <option key={o.id} value={o.id}>
                      {PROVIDER_NAMES[o.id] ?? o.id}
                      {o.status !== "ready" ? " (needs setup)" : ""}
                    </option>
                  ))}
                </select>
              </div>
            </div>
          );
        })}
      </div>
    )}
  </>
);

/* ---------------- System check ---------------- */
const SystemSection: React.FC<SettingsViewProps> = ({ apiBase, onRecheck }) => (
  <>
    <div>
      <h2>System check</h2>
      <p className="page-sub">Zeiko renders on your computer. These are the programs it relies on; install any that are missing with one click.</p>
    </div>
    <SetupPanel apiBase={apiBase} group="tools" onChanged={onRecheck} />
  </>
);

/* ---------------- Shortcuts ---------------- */
export const ShortcutsTable: React.FC = () => (
  <table className="shortcut-table">
    <tbody>
      {SHORTCUTS.map(([keys, desc]) => (
        <tr key={desc}>
          <td>{desc}</td>
          <td>{keys.map((k) => <kbd key={k}>{k}</kbd>)}</td>
        </tr>
      ))}
    </tbody>
  </table>
);

const ShortcutsSection: React.FC = () => (
  <>
    <div>
      <h2>Keyboard shortcuts</h2>
      <p className="page-sub">Editing shortcuts work while the preview or timeline is focused, not while typing.</p>
    </div>
    <ShortcutsTable />
  </>
);

/* ---------------- About ---------------- */
const AboutSection: React.FC<{ onShowOnboarding: () => void }> = ({ onShowOnboarding }) => (
  <>
    <div>
      <h2>About Zeiko</h2>
      <p className="page-sub">Version 0.1.0. Everything (footage, edits, renders) stays in plain folders on your computer.</p>
    </div>
    <div className="settings-group">
      <div className="settings-group-title">Use Zeiko from any agent</div>
      <div className="settings-group-sub">
        Zeiko's editing tools are also an MCP server, so you can drive projects from Claude Code, Antigravity or Codex in your own
        terminal. Add it to your agent's MCP config:
      </div>
      <CommandBox command="claude mcp add zeiko -- <Zeiko folder>\target\debug\zeiko-mcp.exe" />
      <span className="field-hint">Use target\release instead if you built Zeiko in release mode.</span>
    </div>
    <div className="settings-group">
      <div className="settings-group-title">Setup guide</div>
      <button type="button" className="btn" style={{ alignSelf: "flex-start" }} onClick={onShowOnboarding}>
        Show the welcome guide again
      </button>
    </div>
  </>
);
