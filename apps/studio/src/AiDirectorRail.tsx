import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowUp,
  Bot,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  FileText,
  Loader2,
  MessageSquareText,
  Palette,
  Paperclip,
  Scissors,
  Shield,
  ShieldCheck,
  Sparkles,
  Square,
  Wand2,
  X,
} from "lucide-react";
import type { AgentActivityStep, ChatMsg, CliAgent } from "./types";
import { Menu } from "./ui";

interface AiDirectorRailProps {
  apiBase: string;
  agents: CliAgent[];
  activeAgent: string;
  onChangeAgent: (id: string) => void;
  permissionMode?: "full-access" | "supervised";
  onTogglePermissionMode?: () => void;
  messages: ChatMsg[];
  chatInput: string;
  onChangeChatInput: (val: string) => void;
  chatBusy: boolean;
  liveSteps?: AgentActivityStep[];
  liveStatus?: string;
  liveElapsedSec?: number;
  onCancelAgent?: () => void;
  onSendPrompt: (text: string) => void;
  onUploadFiles?: (files: File[]) => Promise<string[]>;
  onOpenStyles?: () => void;
  onOpenAiSettings?: () => void;
}

function formatElapsedTimer(sec: number): string {
  const safe = Math.max(0, Math.floor(Number.isFinite(sec) ? sec : 0));
  return `${Math.floor(safe / 60)}:${String(safe % 60).padStart(2, "0")}`;
}

function formatStepMs(ms?: number): string | null {
  if (typeof ms !== "number" || !Number.isFinite(ms) || ms <= 0) return null;
  return `${(ms / 1000).toFixed(1)}s`;
}

const PLAN_PROMPT =
  "Load the 'director-storyboard' skill via cutroom_execute read_skill and inspect list_project_state. Do NOT render yet. First audit my footage, retakes, and transcript silently; then propose 2–3 tailored Style Directions (marking your top pick [Recommended]) and ask me at most 3 sharp questions (Goal/CTA, any local repo/URL to pull real UI/brand assets from for motion graphics, and Style choice—or let me reply 'Auto'). Once I answer, show a tight 5–7 beat Storyboard Table and wait for 'Go' before rendering.";

const AUTO_PROMPT =
  "Load the 'director-storyboard' skill via read_skill, inspect list_project_state, and run the Auto fast-lane: pick the best-fitting style for this footage (or mix packs, or invent a look), fix subtitle mishearings, cut fillers and retakes, add restrained motion graphics and matched sound (max 3–5 FX per minute), render_composite, and visually verify qa/contact_*.png before you finish.";

const CLEANUP_PROMPT =
  "Review words.json against project context and script.md: fix any ASR mishearings/brand names/domains using fix_subtitles (or editing words.json), mark fillers, stutters, and duplicate retakes with cut: true keeping only the cleanest take, then render_composite.";

const SCRIPT_PROMPT =
  "Load the 'viral-script-coach' and 'director-storyboard' skills via read_skill, read this project's existing script.md or words.json, and write a 1-line-per-beat cue-card script (6–7 short beats paired with planned motion-graphic cutaways + 3 alternate hooks) into script.md.";

const SUGGESTIONS: Array<{ title: string; sub: string; icon: React.ReactNode; prompt: string }> = [
  { title: "Plan the edit with me", sub: "Asks a few questions and shows a storyboard before rendering.", icon: <MessageSquareText size={15} />, prompt: PLAN_PROMPT },
  { title: "Edit it for me", sub: "Picks a style and produces a finished cut in one go.", icon: <Wand2 size={15} />, prompt: AUTO_PROMPT },
  { title: "Clean up retakes & captions", sub: "Fixes misheard words and cuts fillers and repeated takes.", icon: <Scissors size={15} />, prompt: CLEANUP_PROMPT },
  { title: "Write a script", sub: "A short beat-by-beat script you can read one line at a time.", icon: <FileText size={15} />, prompt: SCRIPT_PROMPT },
];

const PRESETS: Array<{ label: string; prompt: string }> = [
  { label: "Plan with me first", prompt: PLAN_PROMPT },
  {
    label: "Make ads from my files",
    prompt:
      "Load the 'ad-maker' skill via read_skill and follow it: review every file in this project (write ads/asset_review.json), pick the best ad structures for what I sell, and make 3 vertical 15s versions with different openings, an end card and ads/copy.json. Ask me first only if you can't tell what I'm selling or what the offer is.",
  },
  { label: "Auto edit", prompt: AUTO_PROMPT },
  {
    label: "Apple-style product demo",
    prompt:
      "Load the 'apple-product-demo', 'remotion-hyperframes', and 'director-storyboard' skills via read_skill, inspect list_project_state, and execute end-to-end in Auto fast-lane: fix subtitle brand/domain spellings and cut fillers/retakes in words.json, extract real brand colors/assets from any project assets or repo to build HyperFrames 3D device/UI product motion graphics (transparent: false for full-screen hero demo + 2–4 clean glass overlays), enforce strict FX/SFX restraint (max 3–5 FX/min, foley-matched SFX, ducked BGM 0.11), render_composite, and visually verify qa/contact_*.png.",
  },
  {
    label: "High-retention short (Hormozi)",
    prompt:
      "Load the 'hormozi-viral' and 'director-storyboard' skills via cutroom_execute read_skill, inspect list_project_state, fix subtitle mishearings & cut duplicate retakes in words.json, and apply a clean high-retention edit (hormozi-pop captions, tight silence trim, intentional punch-ins without FX clutter, crisp HyperFrames stat callouts, matched SFX), render_composite, and visually verify qa/contact_*.png.",
  },
  {
    label: "Cinematic documentary",
    prompt:
      "Load the 'iman-gadzhi-cinematic' and 'director-storyboard' skills via read_skill, inspect list_project_state, fix subtitle mishearings & retakes, and apply a restrained dark documentary aesthetic (moody grade, subtle vignette/grain, deliberate pacing, clean dark-glass HyperFrames callouts, foley-matched SFX + tech_minimal_bed.mp3 at 0.11), render_composite, and verify qa/contact_*.png.",
  },
  {
    label: "Carousel deck",
    prompt:
      "Load the 'carousel-deck' and 'director-storyboard' skills via read_skill, inspect list_project_state, and build a crisp 7-slide 4:5 Instagram/LinkedIn carousel deck (hook cover, 5 punchy value slides, and clean CTA end slide) saved to slides/<deck_id>/slide_01.png..slide_07.png plus a contact sheet & PDF preview.",
  },
  {
    label: "Smooth screen zooms",
    prompt:
      "Inspect the active source recording and create smooth Screen-Studio-style multi-point camera pan & zoom keyframes in zoom_keyframes.json (connected ease-in-out moves at 1.65x following what I'm explaining), then render_composite and verify qa/contact_*.png.",
  },
  { label: "Clean up retakes & captions", prompt: CLEANUP_PROMPT },
  { label: "Write a script", prompt: SCRIPT_PROMPT },
];

const UPLOAD_PROMPT =
  "I just uploaded new footage. Load the 'director-storyboard' skill, inspect list_project_state (and transcribe if needed), then run the short Director check-in before rendering: give me a 1-line clip/retake audit, recommend 2–3 tailored styles, and ask up to 3 sharp questions (Goal/CTA, any repo/URL for motion graphics, and style pick—or let me reply 'Auto').";

/** One-line preview of a step's input: JSON arguments are flattened, commands show their first line. */
function firstLine(text: string): string {
  const t = text.trim();
  if (t.startsWith("{") || t.startsWith("[")) {
    try {
      return JSON.stringify(JSON.parse(t))
        .replace(/^\{|\}$/g, "")
        .replace(/","/g, '", "')
        .replace(/":/g, '": ');
    } catch {
      return t.replace(/\s+/g, " ");
    }
  }
  return (t.split(/\r?\n/).find((l) => l.trim()) ?? "").trim();
}

const StepRow: React.FC<{ step: AgentActivityStep; live?: boolean }> = ({ step, live }) => {
  const [open, setOpen] = useState(false);
  if (step.kind === "note") {
    return <div className={`step-note ${step.status === "error" ? "is-error" : ""}`}>{step.label}</div>;
  }
  const timeTag = formatStepMs(step.elapsed_ms);
  const hasMore = Boolean(step.detail || step.output);
  return (
    <div className={`step-row status-${step.status}`}>
      <span className="step-icon">
        {step.status === "running" ? (
          <Loader2 size={13} className="spin" />
        ) : step.status === "error" ? (
          <CircleAlert size={13} />
        ) : (
          <Check size={13} />
        )}
      </span>
      <span className="step-text">
        <button
          type="button"
          className="step-head"
          disabled={!hasMore}
          aria-expanded={hasMore ? open : undefined}
          onClick={() => setOpen((v) => !v)}
          title={hasMore ? (open ? "Hide details" : "Show the full command and result") : undefined}
        >
          <span className="step-label">{step.label}</span>
          {hasMore && (open ? <ChevronDown size={12} /> : <ChevronRight size={12} />)}
        </button>
        {!open && step.detail && <span className="step-detail">{firstLine(step.detail)}</span>}
        {open && step.detail && <pre className="step-pre">{step.detail}</pre>}
        {open && step.output && (
          <>
            <span className="step-sub">{step.status === "error" ? "Error" : "Result"}</span>
            <pre className={`step-pre ${step.status === "error" ? "is-error" : ""}`}>{step.output}</pre>
          </>
        )}
      </span>
      {timeTag && !(live && step.status === "running") && <span className="step-time">{timeTag}</span>}
    </div>
  );
};

type StyleOption = { id: string; name: string; skill: string };

/** Skills that steer the workflow rather than define a look; not offered as styles. */
const WORKFLOW_SKILLS = new Set([
  "ad-maker",
  "cutroom",
  "video-harness",
  "director-storyboard",
  "remotion-hyperframes",
  "viral-script-coach",
  "content-machine",
]);

/** Split a leading "[Style pack(s) selected: ...]" directive off a user message for display. */
function splitStyleDirective(text: string): { styles: string | null; body: string } {
  const m = text.match(/^\[Style packs? selected: ([^\]]*)\]\s*/);
  if (!m) return { styles: null, body: text };
  const names = m[1]
    .split(";")
    .map((part) => part.replace(/\(id:[^)]*\)/, "").replace(/\..*$/, "").trim())
    .filter(Boolean);
  return { styles: names.join(", "), body: text.slice(m[0].length) };
}

function stylePrefix(selected: StyleOption[]): string {
  if (selected.length === 0) return "";
  const list = selected.map((st) => `${st.name} (id: ${st.id}, skill: ${st.skill})`).join("; ");
  if (selected.length === 1) return `[Style pack selected: ${list}. Use only this style pack.]\n\n`;
  return `[Style packs selected: ${list}. Make one separate version per style, rendering each with output_name set to its style id.]\n\n`;
}

export const AiDirectorRail: React.FC<AiDirectorRailProps> = ({
  apiBase,
  agents,
  activeAgent,
  onChangeAgent,
  permissionMode = "full-access",
  onTogglePermissionMode,
  messages,
  chatInput,
  onChangeChatInput,
  chatBusy,
  liveSteps = [],
  liveStatus = "",
  liveElapsedSec = 0,
  onCancelAgent,
  onSendPrompt,
  onUploadFiles,
  onOpenStyles,
  onOpenAiSettings,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const attachInputRef = useRef<HTMLInputElement>(null);
  const dragDepthRef = useRef(0);
  const [dragOver, setDragOver] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [attachedFiles, setAttachedFiles] = useState<string[]>([]);
  const [expandedSteps, setExpandedSteps] = useState<Record<number, boolean>>({});
  const [styleOptions, setStyleOptions] = useState<StyleOption[]>([]);
  const [selectedStyles, setSelectedStyles] = useState<string[]>([]);

  useEffect(() => {
    let active = true;
    fetch(`${apiBase}/api/skills/catalog`)
      .then((r) => (r.ok ? r.json() : null))
      .then((data) => {
        if (!active || !Array.isArray(data?.styles)) return;
        const opts: StyleOption[] = (data.styles as Array<Record<string, unknown>>)
          .map((st) => ({
            id: String(st.id ?? ""),
            name: String(st.name ?? st.id ?? ""),
            skill: String(st.skill ?? st.id ?? ""),
          }))
          .filter((st) => st.id && !WORKFLOW_SKILLS.has(st.skill) && !WORKFLOW_SKILLS.has(st.id));
        setStyleOptions(opts);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [apiBase]);

  const chosenStyles = styleOptions.filter((st) => selectedStyles.includes(st.id));
  const styleLabel =
    chosenStyles.length === 0 ? "Auto style" : chosenStyles.length === 1 ? chosenStyles[0].name : `${chosenStyles.length} styles`;

  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [messages, chatBusy, liveSteps, liveStatus]);

  // Grow the composer with its content (up to the CSS max-height).
  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [chatInput]);

  const active = agents.find((a) => a.id === activeAgent);
  const activeLabel = active?.label.replace(/\s+CLI$/i, "") ?? activeAgent;
  const isEmpty = messages.length === 0 && !chatBusy;

  const handleFilesAdded = async (fileList: FileList | File[]) => {
    const arr = Array.from(fileList);
    if (!arr.length || !onUploadFiles) return;
    setUploading(true);
    try {
      const saved = await onUploadFiles(arr);
      if (saved.length) setAttachedFiles((prev) => Array.from(new Set([...prev, ...saved])));
    } finally {
      setUploading(false);
    }
  };

  const submit = (rawText: string) => {
    const trimmed = rawText.trim();
    if ((!trimmed && attachedFiles.length === 0) || chatBusy) return;
    const attachNote = attachedFiles.length > 0 ? `[Uploaded files in project raw/: ${attachedFiles.join(", ")}]\n\n` : "";
    setAttachedFiles([]);
    onSendPrompt(`${stylePrefix(chosenStyles)}${attachNote}${trimmed || UPLOAD_PROMPT}`);
  };

  return (
    <div
      className="director"
      onDragEnter={(e) => {
        if (!e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        dragDepthRef.current += 1;
        setDragOver(true);
      }}
      onDragOver={(e) => {
        if (!e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
      }}
      onDragLeave={(e) => {
        if (!e.dataTransfer?.types?.includes("Files")) return;
        e.preventDefault();
        dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
        if (dragDepthRef.current === 0) setDragOver(false);
      }}
      onDrop={(e) => {
        e.preventDefault();
        dragDepthRef.current = 0;
        setDragOver(false);
        if (e.dataTransfer?.files?.length) void handleFilesAdded(e.dataTransfer.files);
      }}
    >
      {dragOver && (
        <div className="drop-overlay-shield">
          <div className="drop-overlay-card">
            <strong>Drop to add to this project</strong>
            <span className="muted">Video, audio, images or text. They're attached to your next message.</span>
          </div>
        </div>
      )}

      <div ref={scrollRef} className="director-thread">
        {isEmpty ? (
          <div className="director-empty">
            <div>
              <h3>What should we make?</h3>
              <p>
                Describe the edit in your own words, drop in clips, or start from one of these. The director works on this
                project and every change can be undone.
              </p>
            </div>
            <div className="suggestion-list">
              {SUGGESTIONS.map((s) => (
                <button key={s.title} type="button" className="suggestion" onClick={() => submit(s.prompt)}>
                  <span className="sugg-icon">{s.icon}</span>
                  <span>
                    <span className="sugg-title">{s.title}</span>
                    <span className="sugg-sub" style={{ display: "block" }}>{s.sub}</span>
                  </span>
                </button>
              ))}
              {onOpenStyles && (
                <button type="button" className="suggestion" onClick={onOpenStyles}>
                  <span className="sugg-icon"><Sparkles size={15} /></span>
                  <span>
                    <span className="sugg-title">Browse styles</span>
                    <span className="sugg-sub" style={{ display: "block" }}>See finished looks and apply one to this project.</span>
                  </span>
                </button>
              )}
            </div>
          </div>
        ) : (
          messages.map((m, i) => {
            const steps = m.role === "assistant" && Array.isArray(m.steps) ? m.steps : [];
            const errorCount = steps.filter((s) => s.status === "error").length;
            const isExpanded = Boolean(expandedSteps[i]);
            return (
              <div key={i} className={`msg ${m.role}`}>
                {m.role === "assistant" && (m.driver || m.duration_ms) && (
                  <div className="msg-meta">
                    <Bot size={12} />
                    <span>{m.driver || activeLabel}</span>
                    {m.duration_ms ? <span>· {(m.duration_ms / 1000).toFixed(1)}s</span> : null}
                  </div>
                )}
                {steps.length > 0 && (
                  <>
                    <button
                      type="button"
                      className="msg-steps-toggle"
                      aria-expanded={isExpanded}
                      onClick={() => setExpandedSteps((prev) => ({ ...prev, [i]: !prev[i] }))}
                    >
                      {isExpanded ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                      {errorCount > 0 ? <CircleAlert size={13} color="var(--danger)" /> : <CheckCircle2 size={13} color="var(--success)" />}
                      {steps.length} {steps.length === 1 ? "action" : "actions"}
                      {errorCount > 0 ? ` · ${errorCount} failed` : ""}
                    </button>
                    {isExpanded && (
                      <div className="step-list">
                        {steps.map((step) => <StepRow key={step.id} step={step} />)}
                      </div>
                    )}
                  </>
                )}
                {m.role === "user"
                  ? (() => {
                      const { styles, body } = splitStyleDirective(m.text);
                      return (
                        <>
                          {styles && (
                            <span className="msg-style-badge">
                              <Palette size={12} /> {styles.includes(",") ? "One version per style:" : "Style:"} {styles}
                            </span>
                          )}
                          {body && <div className="msg-body">{body}</div>}
                        </>
                      );
                    })()
                  : m.text && <div className="msg-body">{m.text}</div>}
              </div>
            );
          })
        )}

        {chatBusy && (
          <div className="run-card" role="status" aria-live="polite">
            <div className="run-head">
              <Loader2 size={14} className="spin" color="var(--accent)" />
              <strong>{activeLabel}</strong>
              <span>is working · {formatElapsedTimer(liveElapsedSec)}</span>
              <span className="spacer" />
              {onCancelAgent && (
                <button type="button" className="btn sm ghost" onClick={onCancelAgent}>
                  <Square size={11} fill="currentColor" /> Stop
                </button>
              )}
            </div>
            <div className="step-list">
              {liveSteps.length === 0 ? (
                <StepRow live step={{ id: "connecting", label: liveStatus || "Starting up…", status: "running" }} />
              ) : (
                liveSteps.map((step) => <StepRow key={step.id} step={step} live />)
              )}
            </div>
          </div>
        )}
      </div>

      <form
        className="composer"
        onSubmit={(e) => {
          e.preventDefault();
          submit(chatInput);
        }}
      >
        <div className="composer-box">
          {(attachedFiles.length > 0 || uploading) && (
            <div className="composer-attachments">
              {uploading && <span className="badge"><Loader2 size={11} className="spin" /> Uploading…</span>}
              {attachedFiles.map((fname) => (
                <span key={fname} className="insp-chip" style={{ height: 24 }}>
                  <Paperclip size={12} />
                  {fname}
                  <button
                    type="button"
                    className="chip-x"
                    aria-label={`Remove ${fname}`}
                    onClick={() => setAttachedFiles((prev) => prev.filter((x) => x !== fname))}
                  >
                    <X size={11} />
                  </button>
                </span>
              ))}
            </div>
          )}
          <textarea
            ref={textareaRef}
            rows={1}
            placeholder={chatBusy ? "Working… you can type your next message" : "Ask for an edit, or drop files here"}
            value={chatInput}
            onChange={(e) => onChangeChatInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                submit(chatInput);
              }
            }}
          />
          <input
            ref={attachInputRef}
            type="file"
            multiple
            hidden
            accept="video/*,audio/*,image/*,.srt,.csv,.txt,.md"
            onChange={(e) => {
              if (e.target.files?.length) void handleFilesAdded(e.target.files);
              e.target.value = "";
            }}
          />
          <div className="composer-bar">
            {onUploadFiles && (
              <button
                type="button"
                className="icon-btn sm"
                disabled={uploading}
                title="Attach files"
                aria-label="Attach files"
                onClick={() => attachInputRef.current?.click()}
              >
                <Paperclip size={15} />
              </button>
            )}
            <Menu
              placement="up-left"
              width={250}
              trigger={({ toggle }) => (
                <button type="button" className="composer-pill" onClick={toggle} title="Choose the AI agent">
                  <span className={`status-dot ${active?.available ? "ok" : "warn"}`} />
                  {activeLabel || "Choose agent"}
                  <ChevronDown size={13} />
                </button>
              )}
            >
              {(close) => (
                <>
                  <div className="menu-label">AI agent</div>
                  {agents.map((a) => (
                    <button
                      key={a.id}
                      type="button"
                      className="menu-item"
                      disabled={!a.available}
                      onClick={() => {
                        onChangeAgent(a.id);
                        close();
                      }}
                    >
                      <span className={`status-dot ${a.available ? "ok" : "off"}`} />
                      <span>
                        {a.label}
                        <span className="menu-sub">{a.available ? a.auth_model ?? "Installed" : "Not installed"}</span>
                      </span>
                      {a.id === activeAgent && <Check size={14} className="menu-check" />}
                    </button>
                  ))}
                  {onOpenAiSettings && (
                    <>
                      <div className="menu-sep" />
                      <button
                        type="button"
                        className="menu-item"
                        onClick={() => {
                          close();
                          onOpenAiSettings();
                        }}
                      >
                        Manage agents…
                      </button>
                    </>
                  )}
                </>
              )}
            </Menu>
            {onTogglePermissionMode && (
              <button
                type="button"
                className="composer-pill"
                onClick={onTogglePermissionMode}
                title={
                  permissionMode === "full-access"
                    ? "Full access: edits and renders without asking. Click to require approval."
                    : "Ask first: asks before running commands. Click for full access."
                }
              >
                {permissionMode === "full-access" ? <ShieldCheck size={14} /> : <Shield size={14} />}
                {permissionMode === "full-access" ? "Full access" : "Ask first"}
              </button>
            )}
            <Menu
              placement="up-right"
              width={280}
              trigger={({ toggle }) => (
                <button
                  type="button"
                  className={`composer-pill ${chosenStyles.length ? "is-set" : ""}`}
                  onClick={toggle}
                  title="Which style the director should use"
                >
                  <Palette size={14} />
                  {styleLabel}
                  <ChevronDown size={13} />
                </button>
              )}
            >
              {() => (
                <>
                  <div className="menu-label">Style</div>
                  <button type="button" className="menu-item" onClick={() => setSelectedStyles([])}>
                    <span>
                      Auto
                      <span className="menu-sub">The director picks, mixes or invents a look</span>
                    </span>
                    {chosenStyles.length === 0 && <Check size={14} className="menu-check" />}
                  </button>
                  <div className="menu-sep" />
                  <div className="menu-label">Pick one to use only that style, or several for one version each</div>
                  <div className="menu-scroll">
                    {styleOptions.map((st) => {
                      const on = selectedStyles.includes(st.id);
                      return (
                        <button
                          key={st.id}
                          type="button"
                          className="menu-item"
                          role="menuitemcheckbox"
                          aria-checked={on}
                          onClick={() =>
                            setSelectedStyles((cur) => (on ? cur.filter((x) => x !== st.id) : [...cur, st.id]))
                          }
                        >
                          <span className={`menu-checkbox ${on ? "on" : ""}`}>{on && <Check size={11} />}</span>
                          {st.name}
                        </button>
                      );
                    })}
                    {styleOptions.length === 0 && <div className="menu-label">Loading styles…</div>}
                  </div>
                </>
              )}
            </Menu>
            <span className="spacer" />
            <Menu
              placement="up-right"
              width={250}
              trigger={({ toggle }) => (
                <button type="button" className="icon-btn sm" onClick={toggle} title="Presets" aria-label="Presets" disabled={chatBusy}>
                  <Sparkles size={15} />
                </button>
              )}
            >
              {(close) => (
                <>
                  <div className="menu-label">Presets</div>
                  {PRESETS.map((p) => (
                    <button
                      key={p.label}
                      type="button"
                      className="menu-item"
                      onClick={() => {
                        close();
                        submit(p.prompt);
                      }}
                    >
                      {p.label}
                    </button>
                  ))}
                  {onOpenStyles && (
                    <>
                      <div className="menu-sep" />
                      <button
                        type="button"
                        className="menu-item"
                        onClick={() => {
                          close();
                          onOpenStyles();
                        }}
                      >
                        Browse all styles…
                      </button>
                    </>
                  )}
                </>
              )}
            </Menu>
            {chatBusy && onCancelAgent ? (
              <button type="button" className="send-btn stop" onClick={onCancelAgent} title="Stop" aria-label="Stop">
                <Square size={12} fill="currentColor" />
              </button>
            ) : (
              <button
                type="submit"
                className="send-btn"
                disabled={!chatInput.trim() && attachedFiles.length === 0}
                title="Send (Enter)"
                aria-label="Send"
              >
                <ArrowUp size={16} />
              </button>
            )}
          </div>
        </div>
      </form>
    </div>
  );
};
