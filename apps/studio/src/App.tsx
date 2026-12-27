import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowRight,
  Bot,
  Check,
  Download,
  FolderOpen,
  Keyboard,
  Loader2,
  Maximize2,
  Minimize2,
  Minus,
  PanelLeft,
  PanelRight,
  Redo2,
  Sparkles,
  Square,
  SquarePen,
  Undo2,
  Upload,
  X,
} from "lucide-react";
import { AiDirectorRail, PLAN_PROMPT, STYLE_START_TEXT } from "./AiDirectorRail";
import { BrandMemoryModal } from "./BrandMemoryModal";
import { ExportView } from "./ExportView";
import { FilePreviewModal } from "./FilePreviewModal";
import { setPlayheadMs as setStorePlayheadMs } from "./playheadStore";
import { HomeView } from "./HomeView";
import { LoomRecorder, type RecMode } from "./LoomRecorder";
import { MediaBin } from "./MediaBin";
import { Onboarding } from "./Onboarding";
import { SaveStyleDialog } from "./SaveStyleDialog";
import { kindById, type ProjectKind } from "./projectKinds";
import { SettingsView, ShortcutsTable, type PermissionMode, type SettingsSection } from "./SettingsView";
import { Sidebar, type AppView } from "./Sidebar";
import { StageViewport } from "./StageViewport";
import { StyleGalleryDrawer } from "./StyleGalleryDrawer";
import { usePlanLimits } from "./UsageSection";
import { TimelineStrip } from "./TimelineStrip";
import { ConfirmHost, confirmDialog, Dialog, readPref, writePref } from "./ui";
import {
  DEFAULT_EDIT_PLAN,
  NO_STYLE,
  isAudioFilename,
  normalizeEditPlan,
  type AgentActivityStep,
  type AgentStreamEvent,
  type ChatMsg,
  type RunMetrics,
  type CliAgent,
  type DirectorContextPin,
  type EditPlan,
  type EditPlanVersion,
  type EnvTool,
  type MediaRole,
  type ProjectFiles,
  type ProjectSnap,
  type ProjectSummary,
  type ProviderCap,
  type QaReport,
  type QaSheetFile,
  type RawFile,
  type RenderFile,
  type SeekTarget,
  type SelectedTimelineItem,
  type SlideAsset,
  type ProjectStyle,
  type StageMode,
  type StyleRecipe,
  type WorkspaceMode,
  type ZoomKeyframe,
} from "./types";

const API = "http://127.0.0.1:4747";

// Helper for native Tauri window controls
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const getTauriWindow = () => (window as any).__TAURI__?.window?.getCurrentWindow?.();

function stripExt(filename: string): string {
  return filename.replace(/\.[^.]+$/, "");
}

const stylePrefKey = (project: string) => `cutroom.style.${project}`;

function readProjectStyle(project: string): ProjectStyle {
  try {
    const v = JSON.parse(readPref(stylePrefKey(project), "null")) as ProjectStyle | null;
    if (v && Array.isArray(v.packs)) return { packs: v.packs, recipe: v.recipe ?? null };
  } catch {
    // Unreadable preference: treat as no style.
  }
  return NO_STYLE;
}

function isWebcamClip(filename: string): boolean {
  const lower = filename.toLowerCase();
  return (
    lower.includes("webcam") ||
    lower.includes("camera") ||
    lower.includes("selfie") ||
    lower.includes("cam_")
  );
}

function normalizeSlideAssets(
  projectName: string,
  rawSlides: ProjectFiles["slides"]
): SlideAsset[] {
  if (!Array.isArray(rawSlides)) return [];
  const out: SlideAsset[] = [];
  const seen = new Set<string>();
  const encProj = encodeURIComponent(projectName);

  for (const entry of rawSlides) {
    let relPath = "";
    let explicitUrl = "";
    let sizeBytes: number | undefined;
    let modifiedMs: number | undefined;

    if (typeof entry === "string") {
      relPath = entry.replace(/\\/g, "/").replace(/^\/+/, "");
    } else if (entry && typeof entry === "object") {
      relPath = String(entry.path ?? entry.name ?? "")
        .replace(/\\/g, "/")
        .replace(/^\/+/, "");
      explicitUrl = typeof entry.url === "string" ? entry.url : "";
      sizeBytes = typeof entry.size_bytes === "number" ? entry.size_bytes : undefined;
      modifiedMs = typeof entry.modified_ms === "number" ? entry.modified_ms : undefined;
      if (!relPath && explicitUrl) {
        const marker = `/media/${projectName}/`;
        const idx = explicitUrl.indexOf(marker);
        relPath = idx >= 0 ? explicitUrl.slice(idx + marker.length) : explicitUrl.replace(/^\/+/, "");
      }
    }

    if (!relPath || seen.has(relPath)) continue;
    seen.add(relPath);

    const segs = relPath.split("/").filter(Boolean);
    const kind: "slides" | "covers" = segs[0] === "covers" ? "covers" : "slides";
    const name = segs[segs.length - 1] || relPath;
    const deckId =
      segs.length >= 3
        ? segs[1]
        : segs.length === 2 && (segs[0] === "slides" || segs[0] === "covers")
          ? "default"
          : segs[0] || "default";

    const lower = name.toLowerCase();
    const isPdf = lower.endsWith(".pdf");
    const isContactSheet =
      !isPdf && (lower.includes("sheet") || lower.includes("contact") || lower.includes("grid"));

    const encodedRel = segs.map((s) => encodeURIComponent(s)).join("/");
    const url = explicitUrl || `/media/${encProj}/${encodedRel}`;

    out.push({
      path: relPath,
      url,
      deckId,
      kind,
      name,
      isPdf,
      isContactSheet,
      size_bytes: sizeBytes,
      modified_ms: modifiedMs,
    });
  }

  return out;
}

function mergeRawWithAudioFiles(
  projectName: string,
  rawFiles: RawFile[],
  audioFiles: ProjectFiles["audio_files"]
): RawFile[] {
  if (!Array.isArray(audioFiles) || audioFiles.length === 0) return rawFiles;
  const out = [...rawFiles];
  const seen = new Set(rawFiles.map((f) => f.name));
  const encProj = encodeURIComponent(projectName);

  for (const entry of audioFiles) {
    if (typeof entry === "string") {
      const clean = entry.replace(/\\/g, "/").replace(/^\/+/, "");
      const basename = clean.split("/").pop() || clean;
      if (!basename || seen.has(basename)) continue;
      seen.add(basename);
      const url = clean.includes("/")
        ? `/media/${encProj}/${clean.split("/").map(encodeURIComponent).join("/")}`
        : `/media/${encProj}/raw/${encodeURIComponent(basename)}`;
      out.push({ name: basename, size_bytes: 0, url });
    } else if (entry && typeof entry === "object" && entry.name && !seen.has(entry.name)) {
      seen.add(entry.name);
      out.push(entry);
    }
  }
  return out;
}


const DIRECTOR_MIN_W = 340;
const DIRECTOR_MAX_W = 760;
const DIRECTOR_DEFAULT_W = 440;
/** Keep the director column wide enough to read and the stage wide enough to watch. */
const clampDirectorWidth = (w: number) =>
  Math.round(Math.min(Math.min(DIRECTOR_MAX_W, window.innerWidth * 0.5), Math.max(DIRECTOR_MIN_W, w)));

export const App: React.FC = () => {
  const [workspace, setWorkspace] = useState<WorkspaceMode>("edit");
  const [stageMode, setStageMode] = useState<StageMode>("rendered");

  const [projects, setProjects] = useState<string[]>([]);
  const [activeName, setActiveName] = useState<string>("");
  const [project, setProject] = useState<ProjectSnap | null>(null);
  const [rawFiles, setRawFiles] = useState<RawFile[]>([]);
  const [providers, setProviders] = useState<ProviderCap[]>([]);
  const [doctor, setDoctor] = useState<Record<string, EnvTool>>({});
  const [agents, setAgents] = useState<CliAgent[]>([]);
  const [activeAgent, setActiveAgent] = useState<string>("claude");
  const [agentModels, setAgentModels] = useState<Record<string, string>>(() => ({
    claude: readPref("cutroom.agentModel.claude", ""),
    agy: readPref("cutroom.agentModel.agy", ""),
    codex: readPref("cutroom.agentModel.codex", ""),
  }));
  const [agentEfforts, setAgentEfforts] = useState<Record<string, string>>(() => ({
    claude: readPref("cutroom.agentEffort.claude", ""),
    agy: readPref("cutroom.agentEffort.agy", ""),
    codex: readPref("cutroom.agentEffort.codex", ""),
  }));
  const [agentPermissionMode, setAgentPermissionMode] = useState<PermissionMode>(() =>
    readPref<PermissionMode>("cutroom.permissionMode", "full-access")
  );
  const [defaultAgent, setDefaultAgent] = useState<string>(() => readPref("cutroom.defaultAgent", ""));
  const [view, setView] = useState<AppView>("project");
  const [waveformBars, setWaveformBars] = useState<number[]>([]);
  const [editVersions, setEditVersions] = useState<EditPlanVersion[]>([]);
  const [directorPin, setDirectorPin] = useState<DirectorContextPin | null>(null);
  const [focusComposerSeq, setFocusComposerSeq] = useState<number>(0);
  const [remixingAudio, setRemixingAudio] = useState<boolean>(false);
  const [showExportModal, setShowExportModal] = useState<boolean>(false);
  const [autoTranscribeOnRecord, setAutoTranscribeOnRecord] = useState<boolean>(
    () => readPref("cutroom.autoTranscribeOnRecord", "1") !== "0"
  );
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("ai");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() => readPref("cutroom.sidebar", "open") === "collapsed");
  // Layout: the Director is its own column; Media is a panel on the right that can be hidden.
  const [mediaOpen, setMediaOpen] = useState(() =>
    readPref("cutroom.mediaPanel", window.innerWidth >= 1500 ? "open" : "closed") === "open"
  );
  const [directorWidth, setDirectorWidth] = useState(() =>
    clampDirectorWidth(Number(readPref("cutroom.directorWidth", String(DIRECTOR_DEFAULT_W))) || DIRECTOR_DEFAULT_W)
  );
  const directorWidthRef = useRef(directorWidth);
  const [directorDragging, setDirectorDragging] = useState(false);
  /** Which side of the stage the Director sits on; Media takes the other side. */
  const [directorSide, setDirectorSide] = useState<"left" | "right">(() =>
    readPref<"left" | "right">("cutroom.directorSide", "left") === "right" ? "right" : "left"
  );
  /** null = automatic: the conversation fills the screen until the project has something to edit. */
  const [directorFocus, setDirectorFocus] = useState<boolean | null>(null);
  /** Project whose chat history has arrived; until then an open project isn't judged blank (no layout flash). */
  const [historyLoadedFor, setHistoryLoadedFor] = useState("");
  const [projectDetails, setProjectDetails] = useState<ProjectSummary[]>([]);
  const [requestedRecMode, setRequestedRecMode] = useState<RecMode | null>(null);
  const [runningProjects, setRunningProjects] = useState<string[]>([]);
  const [saveStyleFor, setSaveStyleFor] = useState<string | null>(null);
  /** A director prompt to send once a given project is open (e.g. writing a saved style's guide). */
  const [pendingPrompt, setPendingPrompt] = useState<{ project: string; text: string } | null>(null);
  const [showOnboarding, setShowOnboarding] = useState(() => readPref("cutroom.onboarded", "") !== "1");
  const [qa, setQa] = useState<QaReport | null>(null);

  const [editPlan, setEditPlan] = useState<EditPlan>(DEFAULT_EDIT_PLAN);
  const [planDirty, setPlanDirty] = useState(false);

  const [selectedVideoUrl, setSelectedVideoUrl] = useState<string>("");
  const [selectedSourceFile, setSelectedSourceFile] = useState<string>("");
  const [zoomKeyframes, setZoomKeyframes] = useState<ZoomKeyframe[]>([]);
  const [selectedZoomIndex, setSelectedZoomIndex] = useState<number | null>(null);
  const [selectedItem, setSelectedItem] = useState<SelectedTimelineItem>(null);
  const [seekTarget, setSeekTarget] = useState<SeekTarget | null>(null);
  const [videoDurationMs, setVideoDurationMs] = useState<number>(0);

  const [masterUrl, setMasterUrl] = useState("");
  const [masterMeta, setMasterMeta] = useState("");
  const [renderFiles, setRenderFiles] = useState<RenderFile[]>([]);
  const [qaSheets, setQaSheets] = useState<QaSheetFile[]>([]);
  const [qaSheetIndex, setQaSheetIndex] = useState<number>(0);
  const [qaSheetVersion, setQaSheetVersion] = useState<number>(() => Date.now());
  const [expandedQaSheet, setExpandedQaSheet] = useState<string | null>(null);
  const [previewFile, setPreviewFile] = useState<{ path: string; line?: number } | null>(null);
  const [slideAssets, setSlideAssets] = useState<SlideAsset[]>([]);

  const [showShortcuts, setShowShortcuts] = useState(false);
  const [showStyleGallery, setShowStyleGallery] = useState(false);
  const [showBrandMemory, setShowBrandMemory] = useState(false);
  const [busy, setBusy] = useState(false);
  const [busyLabel, setBusyLabel] = useState("");
  const [toast, setToast] = useState("");

  // Undo / Redo History Stack (tracks editPlan, zooms, word cuts, AND AI Director turns!)
  interface HistorySnap {
    label: string;
    editPlan: EditPlan;
    zooms: ZoomKeyframe[];
    cutWordIds: string[];
  }
  const [undoStack, setUndoStack] = useState<HistorySnap[]>([]);
  const [redoStack, setRedoStack] = useState<HistorySnap[]>([]);
  const zoomKeyframesRef = useRef<ZoomKeyframe[]>([]);
  const projectRef = useRef<ProjectSnap | null>(null);
  const undoStackRef = useRef<HistorySnap[]>([]);
  const redoStackRef = useRef<HistorySnap[]>([]);
  const selectedZoomIdxRef = useRef<number | null>(null);
  const selectedItemRef = useRef<SelectedTimelineItem>(null);
  const playheadRef = useRef<number>(0);
  const videoDurationRef = useRef<number>(0);
  const stageModeRef = useRef<StageMode>("rendered");
  const workspaceRef = useRef<WorkspaceMode>("edit");
  const activeNameRef = useRef<string>("");
  const viewRef = useRef<AppView>("project");
  const uploadInputRef = useRef<HTMLInputElement>(null);
  const zoomRangeDragStartRef = useRef<ZoomKeyframe[] | null>(null);
  const zoomPointDragStartRef = useRef<ZoomKeyframe[] | null>(null);

  // AI Director
  const [chatInput, setChatInputState] = useState("");
  /** Unsent message per project, so a draft never follows you into another project. */
  const draftsRef = useRef<Record<string, string>>({});
  const setChatInput = (text: string) => {
    draftsRef.current[activeNameRef.current] = text;
    setChatInputState(text);
  };
  /** Suggest a message without throwing away one the user is already writing. */
  const suggestMessage = (text: string) => {
    const cur = (draftsRef.current[activeNameRef.current] ?? "").trim();
    if (!cur) setChatInput(text);
    else if (!cur.includes(text)) setChatInput(`${cur}\n\n${text}`);
    setFocusComposerSeq((s) => s + 1);
  };
  const [projectStyle, setProjectStyleState] = useState<ProjectStyle>(NO_STYLE);
  /** Style picked with no project open; given to the next project created. */
  const [pendingStyle, setPendingStyle] = useState<StyleRecipe | null>(null);
  const [mediaUploading, setMediaUploading] = useState(false);
  const [chatBusy, setChatBusy] = useState(false);
  const [liveSteps, setLiveSteps] = useState<AgentActivityStep[]>([]);
  const [liveStatus, setLiveStatus] = useState("");
  const [liveDriver, setLiveDriver] = useState<string | undefined>(undefined);
  const [liveElapsedSec, setLiveElapsedSec] = useState(0);
  const [messages, setMessages] = useState<ChatMsg[]>([]);
  const [queuedPrompts, setQueuedPrompts] = useState<string[]>([]);

  const editPlanRef = useRef<EditPlan>(DEFAULT_EDIT_PLAN);
  const masterBaseUrlRef = useRef<string>("");
  const scaleSaveTimerRef = useRef<number | null>(null);
  const agentAbortRef = useRef<AbortController | null>(null);
  const liveStepsRef = useRef<AgentActivityStep[]>([]);
  const liveStartedAtRef = useRef<number>(0);

  const notify = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 3600);
  };

  const loadMeta = async () => {
    // Checking agent versions and models can take a few seconds; projects shouldn't wait for it.
    const agentsReq: Promise<CliAgent[] | null> = fetch(`${API}/api/agents`)
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null);
    try {
      const [pRes, provRes, docRes] = await Promise.all([
        fetch(`${API}/api/projects`).then((r) => r.json()),
        fetch(`${API}/api/providers`).then((r) => r.json()),
        fetch(`${API}/api/doctor`).then((r) => r.json()),
      ]);
      const list = (pRes.projects ?? []) as string[];
      setProjects(list);
      setProjectDetails(
        Array.isArray(pRes.details) ? (pRes.details as ProjectSummary[]) : list.map((name) => ({ name }))
      );
      setProviders(provRes ?? []);
      setDoctor(docRes ?? {});
      if (!activeNameRef.current) {
        const last = readPref("cutroom.lastProject", "");
        if (list.includes(last)) setActiveName(last);
        else setView("home");
      }
    } catch {
      notify("Can't reach the Zeiko engine. Starting it can take a few seconds…");
    }
    const ags = await agentsReq;
    if (!ags) return;
    setAgents(ags);
    const preferred = readPref("cutroom.defaultAgent", "");
    const pick =
      ags.find((a) => a.id === preferred && a.available && a.signed_in !== false) ??
      ags.find((a) => a.available && a.signed_in === true) ??
      ags.find((a) => a.id === preferred && a.available) ??
      ags.find((a) => a.available);
    if (pick) {
      setActiveAgent(pick.id);
      setDefaultAgent((cur) => {
        const valid = cur && ags.some((a) => a.id === cur);
        if (valid) return cur;
        writePref("cutroom.defaultAgent", pick.id);
        return pick.id;
      });
    }
  };

  /** Versions, updates and models of the AI agents, without touching which one is picked. */
  const refreshAgents = async (force = false) => {
    try {
      const res = await fetch(`${API}/api/agents${force ? "?refresh=true" : ""}`);
      if (res.ok) setAgents((await res.json()) as CliAgent[]);
    } catch {
      // Engine is away; the next check will catch up.
    }
  };
  useEffect(() => {
    const t = window.setInterval(() => void refreshAgents(), 30 * 60_000);
    return () => window.clearInterval(t);
  }, []);

  const detectLatestRender = async (
    name: string,
    snap: ProjectSnap,
    filesRes: { raw_files?: RawFile[]; renders?: RenderFile[]; qa_sheets?: QaSheetFile[] },
    plan: EditPlan,
    rf: RawFile[]
  ): Promise<{ url: string; filename: string } | null> => {
    const hasExplicitRendersField = Array.isArray(filesRes.renders) || Array.isArray(snap.renders);

    // 1. Prefer explicit renders list on files endpoint or snapshot when available (zero 404 probes!)
    const seenExplicit = new Set<string>();
    const explicitAll: RenderFile[] = [];
    for (const r of [
      ...(Array.isArray(filesRes.renders) ? filesRes.renders : []),
      ...(Array.isArray(snap.renders) ? snap.renders : []),
    ]) {
      if (!r?.name || seenExplicit.has(r.name)) continue;
      seenExplicit.add(r.name);
      explicitAll.push(r);
    }

    const explicitFinals = explicitAll.filter((r) => /^final_.*\.mp4$/i.test(r.name));
    const explicitPool =
      explicitFinals.length > 0
        ? explicitFinals
        : explicitAll.filter((r) => /\.mp4$/i.test(r.name));

    if (explicitPool.length > 0) {
      const hasTimestamps = explicitPool.some((r) => typeof r.modified_ms === "number");
      if (hasTimestamps) {
        explicitPool.sort((a, b) => (b.modified_ms ?? 0) - (a.modified_ms ?? 0));
      }
      const best = explicitPool[0];
      return { url: best.url, filename: best.name };
    }

    // If the backend explicitly returned a renders list (even empty []), skip fallback HEAD probes
    if (hasExplicitRendersField) {
      return null;
    }

    // 2. Legacy fallback: probe deterministic compositor output path(s) via lightweight HEAD request
    const aspectSlug = plan.aspect_ratio === "16:9" ? "16x9" : "9x16";
    const altSlug = aspectSlug === "9x16" ? "16x9" : "9x16";
    const candidates: string[] = [];

    const pushSourceCandidates = (src: string) => {
      if (!src) return;
      const stem = stripExt(src);
      candidates.push(`final_${stem}_${aspectSlug}.mp4`);
      candidates.push(`final_${stem}_${altSlug}.mp4`);
    };

    pushSourceCandidates(plan.source_file);
    for (const f of rf) {
      if (/\.(mp4|mov|webm|mkv)$/i.test(f.name) && f.name !== plan.source_file) {
        pushSourceCandidates(f.name);
      }
    }

    const seen = new Set<string>();
    for (const fname of candidates) {
      if (seen.has(fname)) continue;
      seen.add(fname);
      const relUrl = `/media/${encodeURIComponent(name)}/renders/${encodeURIComponent(fname)}`;
      try {
        const res = await fetch(`${API}${relUrl}`, { method: "HEAD" });
        if (res.ok) {
          return { url: relUrl, filename: fname };
        }
      } catch {
        // Ignore individual probe failure
      }
    }
    return null;
  };

  const loadProject = async (
    name: string,
    opts?: { forceRefreshMaster?: boolean; resetDirty?: boolean }
  ) => {
    if (!name) return;
    const [snap, qaRes, filesRes, zoomRes, planRes] = await Promise.all([
      fetch(`${API}/api/projects/${encodeURIComponent(name)}`).then((r) => r.json()),
      fetch(`${API}/api/projects/${encodeURIComponent(name)}/qa`).then((r) => r.json()),
      fetch(`${API}/api/projects/${encodeURIComponent(name)}/files`).then((r) => r.json()),
      fetch(`${API}/api/projects/${encodeURIComponent(name)}/zoom`)
        .then((r) => r.json())
        .catch(() => ({ keyframes: [] })),
      fetch(`${API}/api/projects/${encodeURIComponent(name)}/edit-plan`)
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null),
    ]);
    // The user moved to another project while this was loading.
    if (activeNameRef.current && activeNameRef.current !== name) return;

    setProject(snap);
    setQa(qaRes);
    const filesTyped = (filesRes ?? {}) as ProjectFiles;
    const rf = mergeRawWithAudioFiles(
      name,
      (filesTyped.raw_files ?? []) as RawFile[],
      filesTyped.audio_files ?? snap.audio_files
    );
    setRawFiles(rf);
    const nextRenders = Array.isArray(filesTyped.renders) ? (filesTyped.renders as RenderFile[]) : [];
    setRenderFiles(nextRenders);
    const nextQaSheets = Array.isArray(filesTyped.qa_sheets)
      ? ([...(filesTyped.qa_sheets as QaSheetFile[])].sort(
          (a, b) => (b.modified_ms ?? 0) - (a.modified_ms ?? 0)
        ))
      : [];
    setQaSheets(nextQaSheets);
    setQaSheetIndex((cur) => (cur < nextQaSheets.length ? cur : 0));
    setQaSheetVersion(Date.now());
    setSlideAssets(normalizeSlideAssets(name, filesTyped.slides ?? snap.slides));
    fetch(`${API}/api/projects/${encodeURIComponent(name)}/versions`)
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => {
        if (activeNameRef.current === name) {
          setEditVersions(Array.isArray(d?.versions) ? (d.versions as EditPlanVersion[]) : []);
        }
      })
      .catch(() => {});
    const nextZooms = (zoomRes.keyframes ?? []) as ZoomKeyframe[];
    zoomKeyframesRef.current = nextZooms;
    setZoomKeyframes(nextZooms);

    // Pick the main clip: an A-roll take first, never a reference or B-roll file.
    const mainCandidates = rf.filter((f) => f.role !== "reference" && f.role !== "b-roll");
    const firstVid =
      mainCandidates.find((f) => f.role === "a-roll" && /\.(mp4|mov|webm|mkv)$/i.test(f.name)) ??
      mainCandidates.find((f) => f.role === "a-roll" && isAudioFilename(f.name)) ??
      mainCandidates.find((f) => /\.(mp4|mov|webm|mkv)$/i.test(f.name)) ??
      mainCandidates.find((f) => isAudioFilename(f.name));
    const normalizedPlan = normalizeEditPlan(planRes, firstVid?.name ?? "");
    setEditPlan(normalizedPlan);
    editPlanRef.current = normalizedPlan;

    // Resolve active raw clip matching editPlan.source_file (fallback to first video or audio take)
    const matchedRaw =
      rf.find((f) => f.name === normalizedPlan.source_file) ??
      rf.find((f) => f.name === selectedSourceFile) ??
      firstVid;

    if (matchedRaw) {
      setSelectedSourceFile(matchedRaw.name);
      setSelectedVideoUrl(matchedRaw.url);
    } else {
      setSelectedSourceFile(normalizedPlan.source_file || "");
      setSelectedVideoUrl("");
    }

    // Auto-detect latest rendered final_*.mp4
    const detected = await detectLatestRender(name, snap, filesRes, normalizedPlan, rf);
    if (detected) {
      const changed = detected.url !== masterBaseUrlRef.current;
      if (changed || opts?.forceRefreshMaster) {
        masterBaseUrlRef.current = detected.url;
        setMasterUrl(`${API}${detected.url}?t=${Date.now()}`);
        setMasterMeta(`${detected.filename} · ${normalizedPlan.aspect_ratio}`);
      }
    } else if (opts?.forceRefreshMaster) {
      masterBaseUrlRef.current = "";
      setMasterUrl("");
      setMasterMeta("");
    }

    if (opts?.resetDirty) {
      setPlanDirty(false);
    }
  };

  // Load real audio waveform for the active source file (0 AI tokens, computed locally via FFmpeg)
  useEffect(() => {
    if (!activeName || !selectedSourceFile) {
      setWaveformBars([]);
      return;
    }
    let cancelled = false;
    fetch(
      `${API}/api/projects/${encodeURIComponent(activeName)}/waveform?file=${encodeURIComponent(selectedSourceFile)}&bars=112`
    )
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => {
        if (!cancelled && Array.isArray(d?.bars)) {
          setWaveformBars(d.bars as number[]);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [activeName, selectedSourceFile]);

  // Passive Live Timeline Sync while AI Director is working (0 AI tokens — stats mtimes in <1ms,
  // only reloads project files when something on disk actually changed)
  useEffect(() => {
    if (!chatBusy || !activeName) return;
    const proj = activeName;
    let lastToken: string | null = null;
    const id = window.setInterval(() => {
      if (activeNameRef.current !== proj) return;
      void fetch(`${API}/api/projects/${encodeURIComponent(proj)}/mtime`)
        .then((r) => (r.ok ? r.json() : null))
        .then((d: { token?: string } | null) => {
          const tok = d?.token ?? null;
          if (!tok) return;
          if (lastToken !== null && tok === lastToken) return;
          const isInitial = lastToken === null;
          lastToken = tok;
          if (!isInitial && activeNameRef.current === proj) {
            void loadProject(proj, { forceRefreshMaster: false, resetDirty: false }).catch(() => {});
          }
        })
        .catch(() => {});
    }, 2500);
    return () => window.clearInterval(id);
  }, [chatBusy, activeName]);

  const handlePinToDirector = (pin: DirectorContextPin) => {
    setDirectorPin(pin);
    setFocusComposerSeq((s) => s + 1);
  };

  const handleRestoreEditVersion = async (version: string) => {
    if (!activeName) return;
    try {
      const r = await fetch(
        `${API}/api/projects/${encodeURIComponent(activeName)}/versions/${encodeURIComponent(version)}/restore`,
        { method: "POST" }
      );
      const d = await r.json();
      if (!r.ok || !d?.ok) {
        throw new Error(typeof d === "string" ? d : d?.error || `Failed to restore ${version}`);
      }
      await loadProject(activeName, { resetDirty: true });
      notify(`Restored edit plan ${version}`);
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e));
    }
  };

  const handleQuickRemixAudio = async (musicVol: number) => {
    if (!activeName || remixingAudio) return;
    setRemixingAudio(true);
    try {
      const r = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/remix-audio`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ music_volume: musicVol }),
      });
      const d = await r.json();
      if (!r.ok || !d?.ok) {
        throw new Error(typeof d === "string" ? d : d?.error || "Quick audio remix failed");
      }
      await loadProject(activeName, { forceRefreshMaster: true, resetDirty: true });
      notify(`Remixed audio in ~2s (music ${Math.round(musicVol * 100)}%)`);
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e));
    } finally {
      setRemixingAudio(false);
    }
  };

  useEffect(() => {
    // The desktop app starts the engine alongside the window; wait for it before loading.
    let cancelled = false;
    void (async () => {
      for (let i = 0; i < 60 && !cancelled; i++) {
        try {
          const r = await fetch(`${API}/api/health`);
          if (r.ok) break;
        } catch {
          // not up yet
        }
        await new Promise((res) => window.setTimeout(res, 500));
      }
      if (!cancelled) await loadMeta();
    })();
    return () => {
      cancelled = true;
      if (scaleSaveTimerRef.current !== null) {
        window.clearTimeout(scaleSaveTimerRef.current);
      }
      if (agentAbortRef.current) {
        agentAbortRef.current.abort();
        agentAbortRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (!chatBusy) {
      setLiveElapsedSec(0);
      return;
    }
    const startedAt = liveStartedAtRef.current > 0 ? liveStartedAtRef.current : Date.now();
    const tick = () => setLiveElapsedSec(Math.max(0, Math.floor((Date.now() - startedAt) / 1000)));
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [chatBusy]);

  useEffect(() => {
    zoomKeyframesRef.current = zoomKeyframes;
  }, [zoomKeyframes]);
  useEffect(() => {
    projectRef.current = project;
  }, [project]);
  useEffect(() => {
    undoStackRef.current = undoStack;
  }, [undoStack]);
  useEffect(() => {
    redoStackRef.current = redoStack;
  }, [redoStack]);
  useEffect(() => {
    selectedZoomIdxRef.current = selectedZoomIndex;
  }, [selectedZoomIndex]);
  useEffect(() => {
    selectedItemRef.current = selectedItem;
  }, [selectedItem]);
  const updatePlayheadMs = useCallback((ms: number) => {
    playheadRef.current = ms;
    setStorePlayheadMs(ms);
  }, []);
  useEffect(() => {
    videoDurationRef.current = videoDurationMs;
  }, [videoDurationMs]);
  useEffect(() => {
    stageModeRef.current = stageMode;
  }, [stageMode]);
  useEffect(() => {
    workspaceRef.current = workspace;
  }, [workspace]);
  useEffect(() => {
    activeNameRef.current = activeName;
  }, [activeName]);

  const handleSelectItem = (item: SelectedTimelineItem) => {
    selectedItemRef.current = item;
    setSelectedItem(item);
    const nextZoomIdx = item?.kind === "zoom" ? item.index : null;
    selectedZoomIdxRef.current = nextZoomIdx;
    setSelectedZoomIndex(nextZoomIdx);
  };

  const handleSelectZoomIndex = (idx: number | null) => {
    selectedZoomIdxRef.current = idx;
    setSelectedZoomIndex(idx);
    const nextItem: SelectedTimelineItem = idx === null ? null : { kind: "zoom", index: idx };
    selectedItemRef.current = nextItem;
    setSelectedItem(nextItem);
  };

  const handleSeekMs = (ms: number) => {
    const dur = videoDurationRef.current;
    const clamped =
      dur > 0 ? Math.max(0, Math.min(dur, Math.round(ms))) : Math.max(0, Math.round(ms));
    playheadRef.current = clamped;
    setStorePlayheadMs(clamped);
    setSeekTarget((prev) => ({ ms: clamped, seq: (prev?.seq ?? 0) + 1 }));
  };

  const captureSnapshot = (label: string, overrideZooms?: ZoomKeyframe[]): HistorySnap => ({
    label,
    editPlan: JSON.parse(JSON.stringify(editPlanRef.current)) as EditPlan,
    zooms: JSON.parse(JSON.stringify(overrideZooms ?? zoomKeyframesRef.current)) as ZoomKeyframe[],
    cutWordIds: (projectRef.current?.transcript?.words ?? [])
      .filter((w) => w.cut)
      .map((w) => w.id),
  });

  const pushHistory = (label: string, overrideZooms?: ZoomKeyframe[]) => {
    const snap = captureSnapshot(label, overrideZooms);
    setUndoStack((prev) => {
      const next = [...prev.slice(-49), snap];
      undoStackRef.current = next;
      return next;
    });
    setRedoStack([]);
    redoStackRef.current = [];
  };

  const applySnapshot = async (snap: HistorySnap, toastMsg: string) => {
    const projName = activeNameRef.current || activeName;
    if (!projName) return;

    // 1. Restore EditPlan locally & persist
    editPlanRef.current = snap.editPlan;
    setEditPlan(snap.editPlan);

    // 2. Restore Zoom Keyframes locally & persist
    zoomKeyframesRef.current = snap.zooms;
    setZoomKeyframes(snap.zooms);
    handleSelectItem(null);

    // 3. Restore Transcript word cuts locally
    const cutSet = new Set(snap.cutWordIds);
    setProject((prev) =>
      prev && prev.transcript
        ? {
            ...prev,
            transcript: {
              ...prev.transcript,
              words: prev.transcript.words.map((w) => ({ ...w, cut: cutSet.has(w.id) })),
            },
          }
        : prev
    );

    setPlanDirty(true);
    notify(toastMsg);

    // Persist all 3 atomically in parallel
    const src = snap.editPlan.source_file || selectedSourceFile;
    await Promise.allSettled([
      persistEditPlan(snap.editPlan, projName),
      fetch(`${API}/api/projects/${encodeURIComponent(projName)}/zooms-replace`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ source_file: src, keyframes: snap.zooms }),
      }),
      fetch(`${API}/api/projects/${encodeURIComponent(projName)}/word-cuts-restore`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ cut_word_ids: snap.cutWordIds }),
      }),
    ]);
  };

  const handleUndo = async () => {
    const stack = undoStackRef.current;
    if (!stack.length) {
      notify("Nothing to undo");
      return;
    }
    const target = stack[stack.length - 1];
    const current = captureSnapshot(target.label);
    const nextUndo = stack.slice(0, -1);
    const nextRedo = [...redoStackRef.current.slice(-49), current];
    undoStackRef.current = nextUndo;
    redoStackRef.current = nextRedo;
    setUndoStack(nextUndo);
    setRedoStack(nextRedo);
    await applySnapshot(target, `Undo: ${target.label}`);
  };

  const handleRedo = async () => {
    const stack = redoStackRef.current;
    if (!stack.length) {
      notify("Nothing to redo");
      return;
    }
    const target = stack[stack.length - 1];
    const current = captureSnapshot(target.label);
    const nextRedo = stack.slice(0, -1);
    const nextUndo = [...undoStackRef.current.slice(-49), current];
    redoStackRef.current = nextRedo;
    undoStackRef.current = nextUndo;
    setRedoStack(nextRedo);
    setUndoStack(nextUndo);
    await applySnapshot(target, `Redo: ${target.label}`);
  };

  const shortcutsRef = useRef<{
    handleUndo: () => Promise<void>;
    handleRedo: () => Promise<void>;
    handleRenderMaster: () => Promise<void>;
    handleDeleteZoom: (idx: number) => Promise<void>;
    handleDeleteSelectedItem: (item: NonNullable<SelectedTimelineItem>) => void;
    handleSeekMs: (ms: number) => void;
    handleUpdateEditPlan: (patch: Partial<EditPlan>, persist?: boolean) => void;
    notify: (msg: string) => void;
  }>({
    handleUndo: async () => {},
    handleRedo: async () => {},
    handleRenderMaster: async () => {},
    handleDeleteZoom: async () => {},
    handleDeleteSelectedItem: () => {},
    handleSeekMs: () => {},
    handleUpdateEditPlan: () => {},
    notify: () => {},
  });

  // Global Native Editor Keyboard Shortcuts (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z, Ctrl+S, Arrows, J/K/L, Delete, 1/2/3, F, ?)
  // Reads all handlers through shortcutsRef so callbacks never close over stale state.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const isTyping =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.tagName === "SELECT" ||
        Boolean(target?.isContentEditable);

      const mod = e.ctrlKey || e.metaKey;
      if (mod && !e.altKey) {
        const k = e.key.toLowerCase();
        if (k === "z" && !isTyping) {
          e.preventDefault();
          if (e.shiftKey) void shortcutsRef.current.handleRedo();
          else void shortcutsRef.current.handleUndo();
          return;
        }
        if (k === "y" && !isTyping) {
          e.preventDefault();
          void shortcutsRef.current.handleRedo();
          return;
        }
        if (k === "s") {
          e.preventDefault();
          if (workspaceRef.current === "edit") {
            void shortcutsRef.current.handleRenderMaster();
          }
          return;
        }
      }

      if (isTyping) return;
      if (e.key === "Escape") {
        setShowShortcuts(false);
        setShowStyleGallery(false);
        setShowBrandMemory(false);
        setExpandedQaSheet(null);
        return;
      }
      if (e.key === "?") {
        setShowShortcuts((v) => !v);
        return;
      }
      if (viewRef.current !== "project" || workspaceRef.current !== "edit") return;

      const dur = videoDurationRef.current || 60_000;
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        const step = e.shiftKey ? 100 : 1000;
        shortcutsRef.current.handleSeekMs(Math.max(0, playheadRef.current - step));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        const step = e.shiftKey ? 100 : 1000;
        shortcutsRef.current.handleSeekMs(Math.min(dur, playheadRef.current + step));
      } else if (e.key.toLowerCase() === "j") {
        e.preventDefault();
        shortcutsRef.current.handleSeekMs(Math.max(0, playheadRef.current - 2000));
      } else if (e.key.toLowerCase() === "l") {
        e.preventDefault();
        shortcutsRef.current.handleSeekMs(Math.min(dur, playheadRef.current + 2000));
      } else if (e.key === "Delete" || e.key === "Backspace") {
        const item =
          selectedItemRef.current ??
          (selectedZoomIdxRef.current !== null
            ? { kind: "zoom" as const, index: selectedZoomIdxRef.current }
            : null);
        if (item) {
          e.preventDefault();
          shortcutsRef.current.handleDeleteSelectedItem(item);
        }
      } else if (e.key === "1") {
        setStageMode("rendered");
      } else if (e.key === "2") {
        setStageMode("reframe");
      } else if (e.key === "3") {
        setStageMode("transcript");
      } else if (e.key === "4") {
        setStageMode("slides");
      } else if (e.key.toLowerCase() === "f") {
        const nextFlip = !editPlanRef.current.flip_horizontal;
        shortcutsRef.current.handleUpdateEditPlan({ flip_horizontal: nextFlip }, true);
        shortcutsRef.current.notify(`Camera flip: ${nextFlip ? "On" : "Off"}`);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (activeName) {
      if (agentAbortRef.current) {
        agentAbortRef.current.abort();
        agentAbortRef.current = null;
      }
      setChatBusy(false);
      setQueuedPrompts([]);
      setChatInputState(draftsRef.current[activeName] ?? "");
      setProjectStyleState(readProjectStyle(activeName));
      setDirectorPin(null);
      setMessages([]);
      setHistoryLoadedFor("");
      setDirectorFocus(null);
      setRawFiles([]);
      setProject(null);
      setLiveSteps([]);
      liveStepsRef.current = [];
      setLiveStatus("");
      setUndoStack([]);
      setRedoStack([]);
      undoStackRef.current = [];
      redoStackRef.current = [];
      zoomRangeDragStartRef.current = null;
      zoomPointDragStartRef.current = null;
      setSelectedSourceFile("");
      setSelectedVideoUrl("");
      handleSelectItem(null);
      updatePlayheadMs(0);
      setSeekTarget(null);
      setVideoDurationMs(0);
      masterBaseUrlRef.current = "";
      setMasterUrl("");
      setMasterMeta("");
      setRenderFiles([]);
      setQaSheets([]);
      setQaSheetIndex(0);
      setExpandedQaSheet(null);
      setSlideAssets([]);
      setPlanDirty(false);
      setStageMode("rendered");
      loadProject(activeName, { forceRefreshMaster: true, resetDirty: true });
      // Restore shared cross-model AI Director chat history for this project
      fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/agent/history`)
        .then((r) => (r.ok ? r.json() : null))
        .then((data) => {
          if (activeNameRef.current !== activeName) return;
          const hist = Array.isArray(data?.messages) ? (data.messages as ChatMsg[]) : [];
          setMessages(hist);
          setHistoryLoadedFor(activeName);
          void attachToRun(activeName);
        })
        .catch(() => setHistoryLoadedFor(activeName));
    }
  }, [activeName]);

  const persistEditPlan = async (plan: EditPlan, projectName = activeName) => {
    if (!projectName) return;
    const safePlan: EditPlan = {
      ...plan,
      frame_scale:
        typeof plan.frame_scale === "number" && Number.isFinite(plan.frame_scale)
          ? Math.max(0.5, Math.min(2.0, plan.frame_scale))
          : 1.0,
      frame_y:
        typeof plan.frame_y === "number" && Number.isFinite(plan.frame_y)
          ? Math.max(0, Math.min(1, plan.frame_y))
          : 0.5,
      frame_fit:
        plan.frame_fit === "fit-blur" || plan.frame_fit === "fit-dark" ? plan.frame_fit : "fill",
    };
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(projectName)}/edit-plan`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(safePlan),
      });
      if (!res.ok) {
        notify("Failed to save edit_plan.json");
      }
    } catch {
      notify("Failed to save edit_plan.json");
    }
  };

  const handleUpdateEditPlan = (patch: Partial<EditPlan>, persist = true) => {
    if (persist) {
      const key = Object.keys(patch)[0] ?? "edit";
      pushHistory(`Change ${key.replace(/_/g, " ")}`);
    }
    setEditPlan((prev) => {
      const next: EditPlan = { ...prev, ...patch };
      editPlanRef.current = next;
      if (persist) {
        void persistEditPlan(next);
      }
      return next;
    });
    setPlanDirty(true);
  };

  /** Pop out the true native OS Floating Eye-Line Teleprompter window outside Zeiko */
  const handlePopOutPrompter = async () => {
    if (!activeName) {
      notify("Open a project first. The teleprompter reads that project's script.");
      return;
    }
    const proj = activeName;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const invoke = (window as any).__TAURI__?.core?.invoke;
    if (invoke) {
      try {
        const opened = await invoke("toggle_floating_prompter", { project: proj });
        notify(
          opened
            ? "Floating Eye-Line Teleprompter opened at top-center!"
            : "Floating Teleprompter closed."
        );
      } catch (e) {
        notify(`Floating Prompter error: ${e instanceof Error ? e.message : String(e)}`);
      }
    } else {
      window.open(
        `/?window=prompter&project=${encodeURIComponent(proj)}`,
        "zeiko-prompter",
        "width=460,height=205,top=8,left=500"
      );
    }
  };

  const handleUploadFile = async (file: File, makeMain: boolean) => {
    if (!activeName) return;
    setBusy(true);
    setBusyLabel(`Uploading ${file.name}…`);
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/upload`, {
        method: "POST",
        headers: { "x-filename": file.name },
        body: file,
      });
      const data = await res.json();
      if (!res.ok) throw new Error(String(data));
      await loadProject(activeName);
      if (makeMain) {
        setSelectedSourceFile(data.filename);
        setSelectedVideoUrl(data.url);
        handleUpdateEditPlan({ source_file: data.filename }, true);
      }
      setWorkspace("edit");
      setStageMode(data.auto_subtitled ? "transcript" : "rendered");
      notify(`Imported ${data.filename}`);
    } catch (e) {
      notify(`Upload failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
      setBusyLabel("");
    }
  };

  const handleExtractSubtitles = async (filename: string) => {
    if (!activeName || !filename) return;
    setBusy(true);
    setBusyLabel("Transcribing audio with NVIDIA Parakeet…");
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/subtitles`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ filename }),
      });
      if (!res.ok) throw new Error(await res.text());
      await loadProject(activeName);
      setStageMode("transcript");
      setPlanDirty(true);
      notify("Subtitles extracted via Parakeet!");
    } catch (e) {
      notify(`Subtitles: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
      setBusyLabel("");
    }
  };

  const handleToggleWordCut = async (wordId: string, cut: boolean) => {
    if (!activeName) return;
    pushHistory(cut ? "Cut word" : "Restore word");
    // Optimistic UI update
    setProject((prev) =>
      prev && prev.transcript
        ? {
            ...prev,
            transcript: {
              ...prev.transcript,
              words: prev.transcript.words.map((w) => (w.id === wordId ? { ...w, cut } : w)),
            },
          }
        : prev
    );
    setPlanDirty(true);
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/word-cut`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ word_id: wordId, cut }),
      });
      if (res.ok) {
        const updatedTranscript = await res.json();
        setProject((prev) => (prev ? { ...prev, transcript: updatedTranscript } : prev));
      }
    } catch {
      notify("Failed to update word cut");
    }
  };

  const handleCutAllFillers = async () => {
    if (!activeName) return;
    pushHistory("Cut all fillers");
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/cut-fillers`, {
        method: "POST",
      });
      if (res.ok) {
        await loadProject(activeName);
        setPlanDirty(true);
        notify("Cut all filler words!");
      }
    } catch {
      notify("Failed to cut fillers");
    }
  };

  const persistZoomsReplace = async (
    keyframes: ZoomKeyframe[],
    projectName = activeNameRef.current || activeName
  ) => {
    const src = selectedSourceFile || editPlanRef.current.source_file;
    if (!projectName || !src) return;
    try {
      const res = await fetch(
        `${API}/api/projects/${encodeURIComponent(projectName)}/zooms-replace`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ source_file: src, keyframes }),
        }
      );
      if (res.ok) {
        const plan = await res.json();
        if (Array.isArray(plan?.keyframes)) {
          const nextList = plan.keyframes as ZoomKeyframe[];
          zoomKeyframesRef.current = nextList;
          setZoomKeyframes(nextList);
        }
      } else {
        notify("Failed to save zoom keyframes");
      }
    } catch {
      notify("Failed to save zoom keyframes");
    }
  };

  const handleAddZoomAtPoint = async (
    cx: number,
    cy: number,
    startMs: number,
    scale: number
  ) => {
    const src = selectedSourceFile || editPlanRef.current.source_file;
    if (!activeName || !src) return;
    pushHistory("Add camera zoom");
    const endMs = Math.max(startMs + 2800, startMs + 500);
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/zoom`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          source_file: src,
          start_ms: startMs,
          end_ms: endMs,
          cx,
          cy,
          scale,
        }),
      });
      if (res.ok) {
        const plan = await res.json();
        const nextList = (plan.keyframes ?? []) as ZoomKeyframe[];
        zoomKeyframesRef.current = nextList;
        setZoomKeyframes(nextList);
        handleSelectZoomIndex(Math.max(0, nextList.length - 1));
        setPlanDirty(true);
        notify(`Added ${scale.toFixed(2)}x zoom at ${(startMs / 1000).toFixed(1)}s`);
      }
    } catch {
      notify("Failed to add zoom keyframe");
    }
  };

  const handleAddZoomAtPlayhead = () =>
    handleAddZoomAtPoint(
      0.5,
      0.45,
      playheadRef.current,
      isWebcamClip(selectedSourceFile || editPlanRef.current.source_file) ? 1.25 : 1.65
    );

  const handleMoveZoomPoint = (idx: number, cx: number, cy: number, commit: boolean) => {
    const current = zoomKeyframesRef.current;
    if (idx < 0 || idx >= current.length) return;
    if (!commit && zoomPointDragStartRef.current === null) {
      zoomPointDragStartRef.current = JSON.parse(JSON.stringify(current)) as ZoomKeyframe[];
    }
    const nextZooms = current.map((kf, i) => (i === idx ? { ...kf, cx, cy } : kf));
    if (commit) {
      const preDrag = zoomPointDragStartRef.current ?? current;
      zoomPointDragStartRef.current = null;
      pushHistory("Move camera pin", preDrag);
    }
    zoomKeyframesRef.current = nextZooms;
    setZoomKeyframes(nextZooms);
    setPlanDirty(true);
    if (commit) {
      void persistZoomsReplace(nextZooms);
    }
  };

  const handleUpdateZoomRange = (
    idx: number,
    startMs: number,
    endMs: number,
    commit: boolean
  ) => {
    const current = zoomKeyframesRef.current;
    if (idx < 0 || idx >= current.length) return;
    if (!commit && zoomRangeDragStartRef.current === null) {
      zoomRangeDragStartRef.current = JSON.parse(JSON.stringify(current)) as ZoomKeyframe[];
    }
    const safeStart = Math.max(0, Math.round(startMs));
    const safeEnd = Math.max(safeStart + 250, Math.round(endMs));
    const nextZooms = current.map((kf, i) =>
      i === idx ? { ...kf, start_ms: safeStart, end_ms: safeEnd } : kf
    );
    if (commit) {
      const preDrag = zoomRangeDragStartRef.current ?? current;
      zoomRangeDragStartRef.current = null;
      pushHistory("Adjust zoom timing", preDrag);
    }
    zoomKeyframesRef.current = nextZooms;
    setZoomKeyframes(nextZooms);
    setPlanDirty(true);
    if (commit) {
      void persistZoomsReplace(nextZooms);
    }
  };

  const handleUpdateZoomScale = (idx: number, scale: number) => {
    const current = zoomKeyframesRef.current;
    if (idx < 0 || idx >= current.length) return;
    const preScale =
      scaleSaveTimerRef.current === null
        ? (JSON.parse(JSON.stringify(current)) as ZoomKeyframe[])
        : null;
    const nextZooms = current.map((kf, i) => (i === idx ? { ...kf, scale } : kf));
    if (preScale) {
      pushHistory("Adjust zoom scale", preScale);
    }
    zoomKeyframesRef.current = nextZooms;
    setZoomKeyframes(nextZooms);
    setPlanDirty(true);
    if (scaleSaveTimerRef.current !== null) {
      window.clearTimeout(scaleSaveTimerRef.current);
    }
    scaleSaveTimerRef.current = window.setTimeout(() => {
      scaleSaveTimerRef.current = null;
      void persistZoomsReplace(zoomKeyframesRef.current);
    }, 260);
  };

  const handleDeleteZoom = async (idx: number) => {
    if (!activeName) return;
    pushHistory("Delete camera zoom");
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/zoom/${idx}`, {
        method: "DELETE",
      });
      if (res.ok) {
        const plan = await res.json();
        const nextList = (plan.keyframes ?? []) as ZoomKeyframe[];
        zoomKeyframesRef.current = nextList;
        setZoomKeyframes(nextList);
        setSelectedZoomIndex((cur) => {
          if (cur === null) return null;
          if (cur === idx) return null;
          return cur > idx ? cur - 1 : cur;
        });
        setSelectedItem((cur) => {
          if (!cur || cur.kind !== "zoom") return cur;
          if (cur.index === idx) return null;
          return cur.index > idx ? { kind: "zoom", index: cur.index - 1 } : cur;
        });
        setPlanDirty(true);
      }
    } catch {
      notify("Failed to delete zoom keyframe");
    }
  };

  /** Ripple delete: remove a stretch of the video and pull everything after it in. */
  const handleRippleDelete = async (startMs: number, endMs: number): Promise<boolean> => {
    if (!activeName) return false;
    if (chatBusy || runningProjects.includes(activeName)) {
      notify("The director is working on this video. You can cut it when it's finished.");
      return false;
    }
    try {
      await persistEditPlan(editPlanRef.current);
      const r = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/ripple`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ranges: [{ start_ms: Math.round(startMs), end_ms: Math.round(endMs) }] }),
      });
      const text = await r.text();
      let d: { ok?: boolean; result?: Record<string, unknown> } | null = null;
      try {
        d = JSON.parse(text);
      } catch {
        d = null;
      }
      if (!r.ok || !d?.ok || !d.result) throw new Error(text || "Couldn't cut that section");
      const res = d.result as {
        edits?: Array<{ removed?: { ms: number }; moved_items?: number; removed_items?: string[]; skipped?: string }>;
        undo?: { args?: { version?: string } };
      };
      const edit = res.edits?.[0];
      if (!edit?.removed) {
        notify(edit?.skipped ? `Nothing to cut: ${edit.skipped}` : "Nothing to cut there");
        return false;
      }
      await loadProject(activeName, { resetDirty: true });
      updatePlayheadMs(Math.round(startMs));
      const secs = (edit.removed.ms / 1000).toFixed(1);
      const moved = edit.moved_items ?? 0;
      const dropped = edit.removed_items?.length ?? 0;
      const undo = res.undo?.args?.version;
      notify(
        `Cut ${secs}s and closed the gap` +
          (moved ? `, ${moved} item${moved === 1 ? "" : "s"} moved` : "") +
          (dropped ? `, ${dropped} removed` : "") +
          `. Render to see it${undo ? `; undo with version ${undo}` : ""}.`
      );
      return true;
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e));
      return false;
    }
  };

  const handleDeleteSelectedItem = (item: NonNullable<SelectedTimelineItem>) => {
    const plan = editPlanRef.current;
    if (item.kind === "zoom") {
      void handleDeleteZoom(item.index);
    } else if (item.kind === "broll") {
      if (item.index < 0 || item.index >= plan.broll_clips.length) return;
      const next = plan.broll_clips.filter((_, i) => i !== item.index);
      handleUpdateEditPlan({ broll_clips: next }, true);
      notify("Removed B-roll clip");
    } else if (item.kind === "overlay") {
      if (item.index < 0 || item.index >= plan.motion_overlays.length) return;
      const next = plan.motion_overlays.filter((_, i) => i !== item.index);
      handleUpdateEditPlan({ motion_overlays: next }, true);
      notify("Removed motion overlay");
    } else if (item.kind === "sfx") {
      if (item.index < 0 || item.index >= plan.sfx_cues.length) return;
      const next = plan.sfx_cues.filter((_, i) => i !== item.index);
      handleUpdateEditPlan({ sfx_cues: next }, true);
      notify("Removed SFX cue");
    } else if (item.kind === "fx") {
      if (item.index < 0 || item.index >= plan.effects.length) return;
      const next = plan.effects.filter((_, i) => i !== item.index);
      handleUpdateEditPlan({ effects: next }, true);
      notify("Removed visual FX");
    }
    handleSelectItem(null);
  };

  const handleRenderMaster = async () => {
    const currentPlan = editPlanRef.current;
    const src =
      selectedSourceFile ||
      currentPlan.source_file ||
      rawFiles.find((f) => /\.(mp4|mov|webm|mkv)$/i.test(f.name))?.name ||
      rawFiles.find((f) => isAudioFilename(f.name))?.name;
    if (!activeName || !src || busy) {
      notify("Record or import a video first.");
      return;
    }
    // Saving our copy of the plan now would overwrite the director's, and the render would lock its files.
    if (chatBusy || runningProjects.includes(activeName)) {
      notify("The director is still working on this video. You can render when it's finished.");
      return;
    }
    // Ripple cuts are times in one A-roll file; they don't carry over to another.
    const keptCuts = currentPlan.source_file === src ? currentPlan.cuts : undefined;
    const planToRender: EditPlan = normalizeEditPlan({ ...currentPlan, source_file: src, cuts: keptCuts }, src);
    setBusy(true);
    setBusyLabel(`Rendering Final ${planToRender.aspect_ratio} MP4…`);
    notify(`Rendering Final ${planToRender.aspect_ratio} MP4...`);
    try {
      await persistEditPlan(planToRender);
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/render-master`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(planToRender),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(typeof data === "string" ? data : JSON.stringify(data));
      masterBaseUrlRef.current = data.url;
      setMasterUrl(`${API}${data.url}?t=${Date.now()}`);
      setMasterMeta(
        `${data.filename} · ${data.width}×${data.height} · ${data.applied_zooms} zoom(s) · ${data.normalized_lufs} LUFS`
      );
      setPlanDirty(false);
      setStageMode("rendered");
      // Refresh project files so Export workspace shows updated renders & 6-frame QA contact sheet
      fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/files`)
        .then((r) => (r.ok ? r.json() : null))
        .then((filesRes) => {
          if (!filesRes) return;
          if (Array.isArray(filesRes.renders)) setRenderFiles(filesRes.renders);
          if (Array.isArray(filesRes.slides)) {
            setSlideAssets(normalizeSlideAssets(activeName, filesRes.slides));
          }
          if (Array.isArray(filesRes.qa_sheets)) {
            const sorted = [...(filesRes.qa_sheets as QaSheetFile[])].sort(
              (a, b) => (b.modified_ms ?? 0) - (a.modified_ms ?? 0)
            );
            setQaSheets(sorted);
            setQaSheetIndex(0);
            setQaSheetVersion(Date.now());
          }
        })
        .catch(() => {});
      notify(`Final master rendered: ${data.filename}`);
    } catch (e) {
      notify(`Render failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
      setBusyLabel("");
    }
  };

  const handleOpenRendersFolder = async () => {
    if (!activeName) return;
    try {
      const res = await fetch(
        `${API}/api/projects/${encodeURIComponent(activeName)}/open-folder`,
        { method: "POST" }
      );
      if (!res.ok) {
        const txt = await res.text().catch(() => "");
        throw new Error(txt || `HTTP ${res.status}`);
      }
      notify("Opened renders folder in Explorer");
    } catch (e) {
      notify(`Open folder failed: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  // Keep keyboard shortcut handlers fresh every render (no stale closures!)
  shortcutsRef.current = {
    handleUndo,
    handleRedo,
    handleRenderMaster,
    handleDeleteZoom,
    handleDeleteSelectedItem,
    handleSeekMs,
    handleUpdateEditPlan,
    notify,
  };

  const handleUploadFilesForChat = async (files: File[], role: MediaRole = "auto"): Promise<string[]> => {
    if (!activeName || !files.length) return [];
    const saved: string[] = [];
    let hasMain = Boolean(selectedSourceFile);
    setMediaUploading(true);
    setBusy(true);
    setBusyLabel(files.length === 1 ? `Uploading ${files[0].name}…` : "Uploading media…");
    try {
      for (const file of files) {
        const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/upload`, {
          method: "POST",
          headers: { "x-filename": file.name, "x-media-role": role },
          body: file,
        });
        const data = await res.json();
        if (!res.ok) throw new Error(typeof data === "string" ? data : JSON.stringify(data));
        saved.push(data.filename);
        if (activeNameRef.current !== activeName) continue;
        // If no main clip selected yet and this is a video or voice audio file, select it automatically
        // (never a reference or B-roll file).
        if (
          !hasMain &&
          (role === "auto" || role === "a-roll") &&
          (/\.(mp4|mov|webm|mkv|m4v)$/i.test(data.filename) || isAudioFilename(data.filename))
        ) {
          hasMain = true;
          setSelectedSourceFile(data.filename);
          setSelectedVideoUrl(data.url);
          handleUpdateEditPlan({ source_file: data.filename }, true);
        }
      }
      await loadProject(activeName);
      if (saved.length) {
        notify(`Uploaded ${saved.length === 1 ? saved[0] : `${saved.length} files`} to project`);
      }
    } catch (e) {
      notify(`Upload failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setMediaUploading(false);
      setBusy(false);
      setBusyLabel("");
    }
    return saved;
  };

  /** Send a message into the running turn. Agents that can't take one mid-run get it queued instead. */
  const handleSteerPrompt = async (text: string): Promise<boolean> => {
    if (!activeName) return false;
    let delivered = false;
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/agent/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ text }),
      });
      delivered = res.ok && Boolean((await res.json()).delivered);
    } catch {
      delivered = false;
    }
    if (!delivered) {
      setQueuedPrompts((prev) => [...prev, text]);
      notify("This agent can't read messages mid-run, so it's queued and sent when this run finishes.");
    }
    return delivered;
  };

  const handleSetMediaRole = async (file: string, role: MediaRole) => {
    if (!activeName) return;
    setRawFiles((prev) => prev.map((f) => (f.name === file ? { ...f, role } : f)));
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/media-role`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ file, role }),
      });
      if (!res.ok) throw new Error(await res.text());
      // A clip tagged as reference or B-roll can't stay the main clip.
      if ((role === "reference" || role === "b-roll") && file === selectedSourceFile) {
        const next = rawFiles.find(
          (f) =>
            f.name !== file &&
            f.role !== "reference" &&
            f.role !== "b-roll" &&
            (/\.(mp4|mov|webm|mkv)$/i.test(f.name) || isAudioFilename(f.name))
        );
        if (next) {
          setSelectedSourceFile(next.name);
          setSelectedVideoUrl(next.url);
          handleUpdateEditPlan({ source_file: next.name }, true);
        }
      }
      if (role === "a-roll" && !selectedSourceFile) {
        const f = rawFiles.find((x) => x.name === file);
        if (f) {
          setSelectedSourceFile(f.name);
          setSelectedVideoUrl(f.url);
          handleUpdateEditPlan({ source_file: f.name }, true);
        }
      }
    } catch (e) {
      notify(`Couldn't tag ${file}: ${e instanceof Error ? e.message : String(e)}`);
      await loadProject(activeName);
    }
  };

  const handleDropOnTimeline = async (files: File[], dropTimeMs: number) => {
    if (!activeName || !files.length) return;
    setBusy(true);
    setBusyLabel(files.length === 1 ? `Uploading ${files[0].name}…` : "Uploading media…");
    try {
      let curPlan = editPlanRef.current;
      let addedDesc: string[] = [];
      for (const file of files) {
        const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/upload`, {
          method: "POST",
          headers: { "x-filename": file.name },
          body: file,
        });
        const data = await res.json();
        if (!res.ok) throw new Error(typeof data === "string" ? data : JSON.stringify(data));
        const fname: string = data.filename;
        if (/\.(mp4|mov|webm|mkv|m4v)$/i.test(fname)) {
          if (!selectedSourceFile && !curPlan.source_file) {
            setSelectedSourceFile(fname);
            setSelectedVideoUrl(data.url);
            curPlan = { ...curPlan, source_file: fname };
            handleUpdateEditPlan({ source_file: fname }, true);
            addedDesc.push(`Main clip: ${fname}`);
          } else {
            const nextBrolls = [
              ...curPlan.broll_clips,
              {
                file: `raw/${fname}`,
                start_ms: Math.max(0, dropTimeMs),
                end_ms: Math.max(0, dropTimeMs) + 4000,
                layout: "split-top" as const,
                j_cut_ms: 150,
                l_cut_ms: 100,
              },
            ];
            curPlan = { ...curPlan, broll_clips: nextBrolls };
            handleUpdateEditPlan({ broll_clips: nextBrolls }, true);
            addedDesc.push(`B-Roll: ${fname} @ ${(dropTimeMs / 1000).toFixed(1)}s`);
          }
        } else if (/\.(mp3|wav|m4a|ogg)$/i.test(fname)) {
          const stem = stripExt(fname);
          const nextSfx = [
            ...curPlan.sfx_cues,
            { kind: stem, at_ms: Math.max(0, dropTimeMs), volume: 0.6 },
          ].sort((a, b) => a.at_ms - b.at_ms);
          curPlan = { ...curPlan, sfx_cues: nextSfx };
          handleUpdateEditPlan({ sfx_cues: nextSfx }, true);
          addedDesc.push(`SFX: ${stem} @ ${(dropTimeMs / 1000).toFixed(1)}s`);
        } else {
          addedDesc.push(`Uploaded: ${fname}`);
        }
      }
      await loadProject(activeName);
      if (addedDesc.length) notify(addedDesc.join(" · "));
    } catch (e) {
      notify(`Drop upload failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
      setBusyLabel("");
    }
  };

  const handleCancelAgent = async () => {
    const proj = activeNameRef.current || activeName;
    const partialSteps = liveStepsRef.current.map((s) =>
      s.status === "running" ? { ...s, status: "done" as const } : s
    );
    if (agentAbortRef.current) {
      agentAbortRef.current.abort();
      agentAbortRef.current = null;
    }
    setChatBusy(false);
    const cancelledDriver = liveDriver || activeAgent;
    setLiveDriver(undefined);
    liveStartedAtRef.current = 0;
    setQueuedPrompts([]);
    setLiveSteps([]);
    liveStepsRef.current = [];
    setLiveStatus("");
    if (partialSteps.length > 0) {
      setMessages((prev) => [
        ...prev,
        {
          role: "assistant",
          driver: cancelledDriver,
          text: "Stopped by user.",
          steps: partialSteps,
        },
      ]);
    }
    notify("Stopped AI Director");
    if (proj) {
      try {
        await fetch(`${API}/api/projects/${encodeURIComponent(proj)}/agent/cancel`, {
          method: "POST",
        });
      } catch {
        // Ignore network error on cancel
      }
      if (partialSteps.length > 0) {
        void loadProject(proj, { forceRefreshMaster: true });
      }
    }
  };

  /** Shared reducer for a director run's events, used for live runs and for reconnecting to background runs. */
  const createRunHandler = (targetProject: string, targetDriver: string) => {
    const updateSteps = (updater: (prev: AgentActivityStep[]) => AgentActivityStep[]) => {
      const next = updater(liveStepsRef.current);
      liveStepsRef.current = next;
      setLiveSteps(next);
      return next;
    };
    const st = { finished: false, stepCounter: 0, lastRefreshMs: 0, lastSnippet: "", lastFullText: "", metrics: undefined as RunMetrics | undefined };

    const closeOpenThought = (prev: AgentActivityStep[], endMs?: number): AgentActivityStep[] => {
      const last = prev[prev.length - 1];
      if (!last || last.kind !== "thought" || last.status !== "running") return prev;
      const startMs = last.started_ms ?? endMs ?? 0;
      const durMs = Math.max(0, (endMs ?? startMs) - startMs);
      const doneLabel = durMs >= 200 ? `Thought for ${(durMs / 1000).toFixed(1)}s` : "Thought";
      return [
        ...prev.slice(0, -1),
        { ...last, status: "done" as const, label: doneLabel, elapsed_ms: endMs ?? last.elapsed_ms },
      ];
    };

    const handleEvent = async (ev: AgentStreamEvent) => {
      // The user may have switched projects; never paint this run into another project's chat.
      if (activeNameRef.current !== targetProject) return;
      switch (ev.kind) {
        case "status": {
          const nextStatus = (ev.label || ev.detail || "").trim();
          if (nextStatus) setLiveStatus(nextStatus);
          break;
        }
        case "thinking": {
          const isReplace = ev.tool_id === "replace";
          const chunk = ev.detail || "";
          updateSteps((prev) => {
            const last = prev[prev.length - 1];
            let next: AgentActivityStep[];
            if (last && last.kind === "thought" && last.status === "running") {
              const merged = isReplace ? chunk : `${last.detail || ""}${chunk}`;
              next = [
                ...prev.slice(0, -1),
                { ...last, detail: merged || last.detail, elapsed_ms: ev.elapsed_ms },
              ];
            } else {
              next = [
                ...prev,
                {
                  id: `thought-${++st.stepCounter}-${Date.now()}`,
                  kind: "thought" as const,
                  label: "Thinking…",
                  detail: chunk || undefined,
                  status: "running" as const,
                  started_ms: ev.elapsed_ms,
                  elapsed_ms: ev.elapsed_ms,
                },
              ];
            }
            return ev.ok === true ? closeOpenThought(next, ev.elapsed_ms) : next;
          });
          setLiveStatus("Thinking…");
          break;
        }
        case "tool_start": {
          const stepId = `step-${++st.stepCounter}-${Date.now()}`;
          const label = (ev.label || ev.tool_name || "Running tool…").trim();
          updateSteps((prev) => {
            const closed = closeOpenThought(prev, ev.elapsed_ms);
            return [
              // Agents that report tool ids can run tools in parallel; only legacy streams imply the previous step ended.
              ...(ev.tool_id ? closed : closed.map((s) => (s.status === "running" ? { ...s, status: "done" as const } : s))),
              {
                id: stepId,
                kind: "tool" as const,
                label,
                detail: ev.detail,
                tool_id: ev.tool_id,
                status: "running" as const,
                elapsed_ms: ev.elapsed_ms,
              },
            ];
          });
          setLiveStatus(label);
          break;
        }
        case "tool_done": {
          const nextSteps = updateSteps((prev) => {
            let target = -1;
            for (let idx = prev.length - 1; idx >= 0; idx--) {
              const s = prev[idx];
              if (s.status !== "running" || s.kind === "note") continue;
              if (ev.tool_id ? s.tool_id === ev.tool_id : true) {
                target = idx;
                break;
              }
            }
            if (target === -1) return prev;
            // One tool_use can expand into several labelled steps (batched Zeiko ops); close them all.
            const targetToolId = prev[target].tool_id;
            const batchIdx = targetToolId
              ? prev.flatMap((s, idx) => (s.tool_id === targetToolId && s.status === "running" ? [idx] : []))
              : [];
            if (ev.ok === false && ev.batch_done !== undefined && batchIdx.length > 1) {
              // The batch stopped part way: ops before the failure finished, ops after it never ran.
              const failedAt = Math.min(ev.batch_done, batchIdx.length - 1);
              return prev.map((s, idx) => {
                const k = batchIdx.indexOf(idx);
                if (k === -1) return s;
                return {
                  ...s,
                  status: k < failedAt ? ("done" as const) : k === failedAt ? ("error" as const) : ("skipped" as const),
                  elapsed_ms: ev.elapsed_ms ?? s.elapsed_ms,
                  output: k === failedAt ? ev.detail ?? s.output : s.output,
                };
              });
            }
            return prev.map((s, idx) =>
              idx === target || (targetToolId && s.tool_id === targetToolId && s.status === "running")
                ? {
                    ...s,
                    status: ev.ok === false ? ("error" as const) : ("done" as const),
                    elapsed_ms: ev.elapsed_ms ?? s.elapsed_ms,
                    output: idx === target ? ev.detail ?? s.output : s.output,
                  }
                : s
            );
          });
          if (!nextSteps.some((s) => s.status === "running")) {
            setLiveStatus("Thinking…");
          }
          break;
        }
        case "text": {
          const fullText = (ev.output || ev.label || ev.detail || "").trim();
          if (fullText) {
            const nextSteps = updateSteps((prev) => [
              ...closeOpenThought(prev, ev.elapsed_ms),
              {
                id: `note-${++st.stepCounter}-${Date.now()}`,
                kind: "note" as const,
                label: fullText,
                status: ev.ok === false ? ("error" as const) : ("done" as const),
                elapsed_ms: ev.elapsed_ms,
              },
            ]);
            const oneLine = fullText.replace(/\s+/g, " ");
            st.lastFullText = fullText;
            st.lastSnippet = oneLine.length > 140 ? `${oneLine.slice(0, 137)}…` : oneLine;
            if (!nextSteps.some((s) => s.status === "running")) {
              setLiveStatus("Thinking…");
            }
          }
          break;
        }
        case "steer": {
          // A message the user sent mid-run reached the agent; show it where it was picked up.
          const text = (ev.label || "").trim();
          if (text) {
            updateSteps((prev) => [
              ...closeOpenThought(prev, ev.elapsed_ms),
              {
                id: `steer-${++st.stepCounter}-${Date.now()}`,
                kind: "note" as const,
                steer: true,
                label: text,
                status: "done" as const,
                elapsed_ms: ev.elapsed_ms,
              },
            ]);
          }
          break;
        }
        case "progress": {
          // Live sub-step from a long Zeiko op; pin it to the newest running tool step.
          const text = (ev.label || "").trim();
          updateSteps((prev) => {
            let target = -1;
            for (let idx = prev.length - 1; idx >= 0; idx--) {
              if (prev[idx].status === "running" && (prev[idx].kind ?? "tool") === "tool") {
                target = idx;
                break;
              }
            }
            if (target === -1) return prev;
            return prev.map((s, idx) =>
              idx === target ? { ...s, progress: text || undefined, progress_ms: ev.elapsed_ms } : s
            );
          });
          if (text) setLiveStatus(text);
          break;
        }
        case "refresh": {
          const now = Date.now();
          if (now - st.lastRefreshMs >= 2500) {
            st.lastRefreshMs = now;
            void loadProject(targetProject);
          }
          break;
        }
        case "metrics": {
          // Arrives right after `done` (or before it); attach to the finished message or stash for it.
          try {
            const m = JSON.parse(ev.output || "") as RunMetrics;
            st.metrics = m;
            if (st.finished) {
              setMessages((prev) => {
                for (let i = prev.length - 1; i >= 0; i--) {
                  if (prev[i].role !== "assistant") continue;
                  if (prev[i].metrics) return prev;
                  return prev.map((x, j) => (j === i ? { ...x, metrics: m } : x));
                }
                return prev;
              });
            }
          } catch {
            // Malformed metrics are non-fatal.
          }
          break;
        }
        case "done": {
          st.finished = true;
          const finalSteps = updateSteps((prev) =>
            closeOpenThought(prev, ev.elapsed_ms).map((s) =>
              s.status === "running" ? { ...s, status: "done" as const } : s
            )
          );
          setMessages((prev) => [
            ...prev,
            {
              role: "assistant",
              driver: targetDriver,
              text: (ev.output || ev.label || "Done.").trim(),
              duration_ms: ev.elapsed_ms,
              steps: finalSteps.length > 0 ? finalSteps : undefined,
              usage: ev.usage,
              metrics: st.metrics,
              resumed: ev.resumed,
            },
          ]);
          await loadProject(targetProject, { forceRefreshMaster: true, resetDirty: true });
          // Sync persisted history to pick up the turn's revert checkpoint_id without ever wiping newer local messages
          try {
            const hRes = await fetch(`${API}/api/projects/${encodeURIComponent(targetProject)}/agent/history`);
            if (hRes.ok) {
              const hJson = await hRes.json();
              if (Array.isArray(hJson?.messages) && hJson.messages.length > 0 && activeNameRef.current === targetProject) {
                setMessages((cur) => {
                  if (hJson.messages.length < cur.length) return cur;
                  const merged = hJson.messages as ChatMsg[];
                  const lastIdx = merged.length - 1;
                  if (st.metrics && lastIdx >= 0 && merged[lastIdx].role === "assistant" && !merged[lastIdx].metrics) {
                    return merged.map((m, i) => (i === lastIdx ? { ...m, metrics: st.metrics } : m));
                  }
                  return merged;
                });
              }
            }
          } catch {
            // Optional sync
          }
          break;
        }
        case "error": {
          st.finished = true;
          const errSteps = updateSteps((prev) => {
            if (prev.some((s) => s.status === "running")) {
              return prev.map((s) =>
                s.status === "running" ? { ...s, status: "error" as const } : s
              );
            }
            return [
              ...prev,
              {
                id: `err-${++st.stepCounter}-${Date.now()}`,
                label: ev.label || "Error",
                detail: ev.detail,
                status: "error" as const,
                elapsed_ms: ev.elapsed_ms,
              },
            ];
          });
          setMessages((prev) => [
            ...prev,
            {
              role: "assistant",
              driver: targetDriver,
              text: `Error: ${ev.output || ev.detail || ev.label || "AI Director failed"}`,
              duration_ms: ev.elapsed_ms,
              steps: errSteps.length > 0 ? errSteps : undefined,
            },
          ]);
          break;
        }
      }
    };

    return { handleEvent, updateSteps, st };
  };

  /** Reconnect to a director run that is still working in the background for this project. */
  const attachToRun = async (project: string) => {
    let info: { running?: boolean; prompt?: string; driver?: string; started_ms?: number } | null = null;
    try {
      const r = await fetch(`${API}/api/projects/${encodeURIComponent(project)}/agent/run`);
      info = r.ok ? await r.json() : null;
    } catch {
      return;
    }
    if (!info?.running || activeNameRef.current !== project || agentAbortRef.current) return;

    const controller = new AbortController();
    agentAbortRef.current = controller;
    liveStartedAtRef.current = typeof info.started_ms === "number" && info.started_ms > 0 ? info.started_ms : Date.now();
    setLiveDriver(info.driver || activeAgent);
    setChatBusy(true);
    setLiveSteps([]);
    liveStepsRef.current = [];
    setLiveStatus("Reconnecting to the director…");
    if (info.prompt) setMessages((prev) => [...prev, { role: "user", text: info!.prompt! }]);

    const run = createRunHandler(project, info.driver || activeAgent);
    let from = 0;
    try {
      while (!controller.signal.aborted && !run.st.finished) {
        const r = await fetch(`${API}/api/projects/${encodeURIComponent(project)}/agent/run?from=${from}`, {
          signal: controller.signal,
        });
        const d = (await r.json()) as { running: boolean; events: AgentStreamEvent[]; next: number };
        for (const ev of d.events) await run.handleEvent(ev);
        from = d.next;
        if (!d.running) {
          if (!run.st.finished) {
            // Finished between polls without a final event we saw; the saved history has the result.
            const hist = await fetch(`${API}/api/projects/${encodeURIComponent(project)}/agent/history`)
              .then((h) => (h.ok ? h.json() : null))
              .catch(() => null);
            if (Array.isArray(hist?.messages) && activeNameRef.current === project) setMessages(hist.messages);
          }
          break;
        }
        await new Promise((res) => window.setTimeout(res, 1000));
      }
    } catch {
      // Aborted on project switch, or the engine restarted.
    } finally {
      if (agentAbortRef.current === controller) {
        agentAbortRef.current = null;
        setChatBusy(false);
        setLiveDriver(undefined);
        liveStartedAtRef.current = 0;
        setLiveSteps([]);
        liveStepsRef.current = [];
        setLiveStatus("");
      }
    }
  };

  const handleSendAgent = async (text: string) => {
    const clean = text.trim();
    if (!clean || !activeName || chatBusy) return;
    const targetProject = activeName;
    const targetDriver = activeAgent;
    pushHistory("AI Director edit");
    const recentHistory = messages.slice(-8).map((m) => ({ role: m.role, text: m.text }));
    liveStartedAtRef.current = Date.now();
    setLiveDriver(targetDriver);
    setChatBusy(true);
    setLiveSteps([]);
    liveStepsRef.current = [];
    setLiveStatus("Connecting to CLI & Zeiko MCP…");
    setLiveElapsedSec(0);
    setMessages((prev) => [...prev, { role: "user", text: clean }]);

    const controller = new AbortController();
    agentAbortRef.current = controller;

    const payload = JSON.stringify({
      driver: targetDriver,
      prompt: clean,
      history: recentHistory,
      permission_mode: agentPermissionMode,
      model: agentModels[targetDriver] || undefined,
      effort: agentEfforts[targetDriver] || undefined,
    });

    const run = createRunHandler(targetProject, targetDriver);

    try {
      const res = await fetch(
        `${API}/api/projects/${encodeURIComponent(targetProject)}/agent/stream`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: payload,
          signal: controller.signal,
        }
      );

      // Graceful backwards compatibility fallback to synchronous /agent/prompt on 404
      if (res.status === 404) {
        setLiveStatus("Directing edit plan & timeline…");
        const fallbackRes = await fetch(
          `${API}/api/projects/${encodeURIComponent(targetProject)}/agent/prompt`,
          {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: payload,
            signal: controller.signal,
          }
        );
        const data = await fallbackRes.json();
        if (!fallbackRes.ok) {
          throw new Error(typeof data === "string" ? data : JSON.stringify(data));
        }
        setMessages((prev) => [
          ...prev,
          {
            role: "assistant",
            driver: data.driver || targetDriver,
            text: data.output || "Done.",
            duration_ms: data.duration_ms,
          },
        ]);
        await loadProject(targetProject, { forceRefreshMaster: true, resetDirty: true });
        return;
      }

      if (!res.ok) {
        const errText = await res.text().catch(() => `HTTP ${res.status}`);
        throw new Error(errText || `HTTP ${res.status}`);
      }

      const reader = res.body?.getReader();
      if (!reader) {
        throw new Error("Streaming response body unavailable");
      }

      const decoder = new TextDecoder();
      let buffer = "";
      const processLine = async (rawLine: string) => {
        const trimmed = rawLine.trim();
        if (!trimmed) return;
        try {
          const parsed = JSON.parse(trimmed) as AgentStreamEvent;
          if (parsed && typeof parsed.kind === "string") {
            await run.handleEvent(parsed);
          }
        } catch {
          // Ignore malformed or partial non-JSON lines
        }
      };

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const lines = buffer.split("\n");
        buffer = lines.pop() ?? "";
        for (const line of lines) {
          await processLine(line);
        }
      }

      buffer += decoder.decode();
      if (buffer.trim()) {
        await processLine(buffer);
      }

      if (!run.st.finished && !controller.signal.aborted) {
        const finalSteps = run.updateSteps((prev) =>
          prev.map((s) => (s.status === "running" ? { ...s, status: "done" as const } : s))
        );
        setMessages((prev) => [
          ...prev,
          {
            role: "assistant",
            driver: targetDriver,
            text: run.st.lastFullText || "Done.",
            steps: finalSteps.length > 0 ? finalSteps : undefined,
          },
        ]);
        await loadProject(targetProject, { forceRefreshMaster: true, resetDirty: true });
      }
    } catch (e) {
      if (controller.signal.aborted || (e instanceof DOMException && e.name === "AbortError")) {
        return;
      }
      const errSteps = run.updateSteps((prev) =>
        prev.map((s) => (s.status === "running" ? { ...s, status: "error" as const } : s))
      );
      setMessages((prev) => [
        ...prev,
        {
          role: "assistant",
          driver: targetDriver,
          text: `Error: ${e instanceof Error ? e.message : String(e)}`,
          steps: errSteps.length > 0 ? errSteps : undefined,
        },
      ]);
    } finally {
      if (agentAbortRef.current === controller) {
        agentAbortRef.current = null;
        setChatBusy(false);
        setLiveDriver(undefined);
        liveStartedAtRef.current = 0;
        setLiveSteps([]);
        liveStepsRef.current = [];
        setLiveStatus("");
      }
    }
  };

  viewRef.current = view;

  // Poll which projects have the director working, and say when a background job finishes.
  const runningRef = useRef<string[]>([]);
  useEffect(() => {
    let stop = false;
    const tick = async () => {
      try {
        const r = await fetch(`${API}/api/agent/runs`);
        const d = r.ok ? await r.json() : null;
        const runs = (Array.isArray(d?.runs) ? d.runs : []) as Array<{ project: string; running: boolean; ok?: boolean }>;
        const now = runs.filter((x) => x.running).map((x) => x.project);
        for (const prev of runningRef.current) {
          if (!now.includes(prev) && prev !== activeNameRef.current) {
            const done = runs.find((x) => x.project === prev);
            notify(done?.ok === false ? `The director hit a problem in ${prev}.` : `The director finished working on ${prev}.`);
            void loadMeta();
          }
        }
        runningRef.current = now;
        if (!stop) setRunningProjects(now);
      } catch {
        // Engine not reachable yet
      }
    };
    void tick();
    const id = window.setInterval(() => void tick(), 3000);
    return () => {
      stop = true;
      window.clearInterval(id);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (activeName) writePref("cutroom.lastProject", activeName);
  }, [activeName]);

  const openProject = (name: string) => {
    setActiveName(name);
    setView("project");
  };

  const openSettings = (section?: string) => {
    if (section) setSettingsSection(section as SettingsSection);
    setView("settings");
  };

  const handleCreateProject = async (name: string, kind: ProjectKind): Promise<boolean> => {
    try {
      const res = await fetch(`${API}/api/projects`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name, kind: kind.id }),
      });
      if (!res.ok) throw new Error(await res.text());
      await loadMeta();
      // Set before opening it: the project loads its own draft and style.
      draftsRef.current[name] = kind.starterPrompt ?? (pendingStyle ? STYLE_START_TEXT : "");
      writePref(stylePrefKey(name), pendingStyle ? JSON.stringify({ packs: [], recipe: pendingStyle }) : "");
      const hadStyle = Boolean(pendingStyle);
      setPendingStyle(null);
      setActiveName(name);
      setView("project");
      setWorkspace(kind.startStep);
      setRequestedRecMode(kind.recorderMode ?? null);
        if (kind.stageMode) window.setTimeout(() => setStageMode(kind.stageMode!), 50);
      if (kind.id === "style" && !hadStyle) setShowStyleGallery(true);
      notify(`Created ${name}`);
      return true;
    } catch (e) {
      notify(`Couldn't create the project: ${e instanceof Error ? e.message : String(e)}`);
      return false;
    }
  };

  const changeProjectStyle = (style: ProjectStyle) => {
    if (!activeName) return;
    setProjectStyleState(style);
    writePref(stylePrefKey(activeName), JSON.stringify(style));
  };

  /** Attach a gallery look to the project. The user adds media and sends when ready; this never runs the director. */
  const handleUseStyle = (recipe: StyleRecipe, planFirst: boolean) => {
    if (!inProject) {
      setPendingStyle(recipe);
      setView("home");
      notify(`${recipe.label} is ready for your next project.`);
      return;
    }
    changeProjectStyle({ packs: [], recipe });
    // Someone about to record stays on Capture; the style is waiting in Studio.
    if (planFirst) setWorkspace("edit");
    if (planFirst) suggestMessage(PLAN_PROMPT);
    else if (!chatInput.trim()) suggestMessage(STYLE_START_TEXT);
    // In Studio the composer shows the style; on Capture nothing else would confirm it.
    if (!planFirst && workspace !== "edit") notify(`Style set to ${recipe.label}. It's ready in Studio when you've recorded.`);
  };

  const handleDeleteProject = async (name: string) => {
    const ok = await confirmDialog({
      title: `Delete "${name}"?`,
      body: "This permanently deletes the project folder, including its recordings, edits and renders.",
      confirmLabel: "Delete project",
      danger: true,
    });
    if (!ok) return;
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(name)}`, { method: "DELETE" });
      if (!res.ok) throw new Error(await res.text());
      const remaining = projects.filter((p) => p !== name);
      delete draftsRef.current[name];
      writePref(stylePrefKey(name), "");
      setProjects(remaining);
      setProjectDetails((cur) => cur.filter((p) => p.name !== name));
      if (name === activeName) {
        setActiveName("");
        setProject(null);
        setRawFiles([]);
        setMasterUrl("");
        setView("home");
      }
      notify(`Deleted ${name}`);
    } catch (e) {
      notify(`Delete failed: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const handleRestoreCheckpoint = async (checkpointId: string) => {
    if (!activeName || chatBusy) return;
    const ok = await confirmDialog({
      title: "Revert to before this turn?",
      body: "Restores edit_plan.json, zoom keyframes, and word cuts to the exact state right before this AI turn ran.",
      confirmLabel: "Revert",
    });
    if (!ok) return;
    try {
      const res = await fetch(
        `${API}/api/projects/${encodeURIComponent(activeName)}/checkpoints/${encodeURIComponent(checkpointId)}/restore`,
        { method: "POST" }
      );
      if (!res.ok) throw new Error((await res.text().catch(() => "")) || `HTTP ${res.status}`);
      await loadProject(activeName, { resetDirty: true });
      notify("Reverted project to checkpoint");
    } catch (e) {
      notify(`Revert failed: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  // Auto-dispatch queued follow-up prompts as soon as the active director turn finishes.
  useEffect(() => {
    if (chatBusy || !activeName || queuedPrompts.length === 0) return;
    const [nextPrompt, ...rest] = queuedPrompts;
    setQueuedPrompts(rest);
    void handleSendAgent(nextPrompt);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chatBusy, activeName, queuedPrompts.length]);

  const handleOpenProjectFolder = async (name: string) => {
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(name)}/open-folder`, { method: "POST" });
      if (!res.ok) throw new Error(await res.text());
    } catch (e) {
      notify(`Couldn't open the folder: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const handleOpenLocalPath = async (targetPath: string, mode: "reveal" | "open" = "reveal") => {
    if (!activeName) return;
    try {
      if (targetPath === "root") {
        await handleOpenProjectFolder(activeName);
        return;
      }
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/open-path`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ path: targetPath, mode }),
      });
      if (!res.ok) {
        const txt = await res.text().catch(() => "");
        throw new Error(txt || `HTTP ${res.status}`);
      }
      const data = await res.json().catch(() => ({}));
      notify(mode === "open" ? `Opened ${targetPath}` : `Revealed ${data.is_dir ? "folder" : "file"} in file manager`);
    } catch (e) {
      notify(`Couldn't open path: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const handleCopyLocalPath = async (targetPath: string) => {
    if (!activeName) return;
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/file-preview?path=${encodeURIComponent(targetPath)}`);
      if (!res.ok) throw new Error((await res.text().catch(() => "")) || `HTTP ${res.status}`);
      const { abs_path } = await res.json();
      await navigator.clipboard.writeText(abs_path);
      notify("Copied the full path");
    } catch (e) {
      notify(`Couldn't copy the path: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const handleLoadRenderFromPreview = (projectRelPath: string, filename: string) => {
    if (!activeName) return;
    const encodedRel = projectRelPath
      .replace(/\\/g, "/")
      .split("/")
      .filter(Boolean)
      .map(encodeURIComponent)
      .join("/");
    const relUrl = `/media/${encodeURIComponent(activeName)}/${encodedRel}`;
    masterBaseUrlRef.current = relUrl;
    setMasterUrl(`${API}${relUrl}?t=${Date.now()}`);
    setMasterMeta(filename);
    setStageMode("rendered");
    setWorkspace("edit");
    notify(`Loaded ${filename} in Stage`);
  };

  const handleExportOtio = async () => {
    try {
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/export-otio`, { method: "POST" });
      const d = await res.json();
      if (!res.ok) throw new Error(typeof d === "string" ? d : JSON.stringify(d));
      notify(`Timeline exported: ${d.path}`);
    } catch (e) {
      notify(`Timeline export failed: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const [transcodingFormat, setTranscodingFormat] = useState<string | null>(null);
  const handleTranscodeExport = async (format: "prores" | "webm" | "wav" | "mp3") => {
    if (!activeName) return;
    setTranscodingFormat(format);
    try {
      const current = masterBaseUrlRef.current?.split("?")[0] ?? "";
      const renderFile = current.includes("/renders/") ? decodeURIComponent(current.split("/renders/").pop() ?? "") : "";
      const res = await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/transcode`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ format, render_file: renderFile || undefined }),
      });
      if (!res.ok) throw new Error(await res.text());
      const d = await res.json();
      notify(`Exported ${d.filename} to renders/`);
    } catch (e) {
      notify(`Export failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setTranscodingFormat(null);
    }
  };

  const handleStyleSaved = (project: string, styleId: string, styleName: string, writeGuide: boolean) => {
    setSaveStyleFor(null);
    notify(`Saved "${styleName}" to your styles.`);
    if (!writeGuide) return;
    const text =
      `I saved this project as a reusable style pack called "${styleName}" in skills/${styleId}/ ` +
      `(SKILL.md, assets/, templates/, recipe/). Study this project: list_project_state, edit_plan.json, the scenes, script.md, ` +
      `the latest render and its qa contact sheet. Then replace the "Creative direction" placeholder in skills/${styleId}/SKILL.md ` +
      `with a concise style guide another project can follow on new footage: the hook, pacing and cut rhythm, caption treatment, ` +
      `motion language, color and typography, sound design, and a short do / don't list. Copy any other files the look depends on ` +
      `(fonts, images, overlay sources) into skills/${styleId}/assets/ and list them in the guide. Don't change or re-render this project.`;
    setPendingPrompt({ project, text });
    if (project !== activeName) openProject(project);
    setWorkspace("edit");
  };

  // Send a queued prompt once its project is open, its history has loaded and the director is free.
  useEffect(() => {
    if (!pendingPrompt || activeName !== pendingPrompt.project || chatBusy) return;
    const id = window.setTimeout(() => {
      void handleSendAgent(pendingPrompt.text);
      setPendingPrompt(null);
    }, 900);
    return () => window.clearTimeout(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pendingPrompt, activeName, chatBusy]);

  const handleNewConversation = async () => {
    const ok = await confirmDialog({
      title: "Start a new conversation?",
      body: "The director forgets this chat. Your edits and files stay exactly as they are.",
      confirmLabel: "New conversation",
    });
    if (!ok) return;
    await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/agent/history`, { method: "DELETE" }).catch(() => {});
    setMessages([]);
  };

  const handleSwitchProvider = async (stage: string, provider: string) => {
    await fetch(`${API}/api/projects/${encodeURIComponent(activeName)}/switch`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ stage, provider }),
    });
    await loadProject(activeName);
  };

  const changeDefaultAgent = (id: string) => {
    setDefaultAgent(id);
    setActiveAgent(id);
    writePref("cutroom.defaultAgent", id);
  };

  const changePermissionMode = (m: PermissionMode) => {
    setAgentPermissionMode(m);
    writePref("cutroom.permissionMode", m);
  };

  const rawVideoFullUrl = selectedVideoUrl
    ? selectedVideoUrl.startsWith("http")
      ? selectedVideoUrl
      : `${API}${selectedVideoUrl}`
    : "";
  const activeAgentInfo = agents.find((a) => a.id === activeAgent);
  const planLimits = usePlanLimits(
    API,
    activeAgentInfo?.id === "claude" && !!activeAgentInfo.available,
    chatBusy || runningProjects.length > 0
  );
  const activeKind = kindById(projectDetails.find((p) => p.name === activeName)?.kind);
  const inProject = view === "project" && Boolean(activeName);
  const tauriWindow = getTauriWindow();

  const windowControls = tauriWindow ? (
    <div className="win-controls">
      <button type="button" className="win-btn" onClick={() => getTauriWindow()?.minimize()} aria-label="Minimize">
        <Minus size={15} />
      </button>
      <button type="button" className="win-btn" onClick={() => getTauriWindow()?.toggleMaximize()} aria-label="Maximize">
        <Square size={11} />
      </button>
      <button type="button" className="win-btn close" onClick={() => getTauriWindow()?.close()} aria-label="Close">
        <X size={16} />
      </button>
    </div>
  ) : null;

  const renderButton = (
    <button
      type="button"
      className={`btn render-btn ${!masterUrl || planDirty ? "primary" : ""}`}
      disabled={busy || !selectedSourceFile}
      onClick={() => void handleRenderMaster()}
      title="Render the final video (Ctrl+S)"
    >
      {busy ? (
        <><Loader2 size={14} className="spin" /> Rendering…</>
      ) : !masterUrl ? (
        "Render"
      ) : planDirty ? (
        <><span className="render-dot" /> Render changes</>
      ) : (
        <><Check size={14} /> Rendered</>
      )}
    </button>
  );

  const hasEditMaterial =
    rawFiles.some((f) => f.role !== "reference") || (project?.transcript?.words.length ?? 0) > 0;
  // A brand-new project has nothing to show on the stage yet, so the conversation takes the screen.
  const projectIsBlank =
    project !== null &&
    historyLoadedFor === activeName &&
    !hasEditMaterial &&
    renderFiles.length === 0 &&
    messages.length === 0 &&
    !chatBusy &&
    !mediaUploading;
  const directorFocused = directorFocus ?? projectIsBlank;

  const setMediaPanel = (open: boolean) => {
    setMediaOpen(open);
    writePref("cutroom.mediaPanel", open ? "open" : "closed");
  };
  function openMediaPanel() {
    setDirectorFocus(false);
    setMediaPanel(true);
  }
  const setDirectorWidthPref = (w: number) => {
    const next = clampDirectorWidth(w);
    directorWidthRef.current = next;
    setDirectorWidth(next);
    return next;
  };
  const startDirectorResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const handle = e.currentTarget;
    const startX = e.clientX;
    const startW = directorWidthRef.current;
    handle.setPointerCapture(e.pointerId);
    setDirectorDragging(true);
    // Dragging away from the Director's own side widens it.
    const sign = directorSide === "left" ? 1 : -1;
    const move = (ev: PointerEvent) => setDirectorWidthPref(startW + sign * (ev.clientX - startX));
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
      setDirectorDragging(false);
      writePref("cutroom.directorWidth", String(directorWidthRef.current));
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  };

  const STEPS: Array<{ id: typeof workspace; label: string }> = [
    { id: "record", label: "Capture" },
    { id: "edit", label: "Studio" },
  ];

  return (
    <div className={`app ${sidebarCollapsed ? "sidebar-collapsed" : ""}`}>
      <Sidebar
        projects={projectDetails}
        activeName={activeName}
        view={inProject ? "project" : view === "project" ? "home" : view}
        collapsed={sidebarCollapsed}
        agent={activeAgentInfo}
        agents={agents}
        agentBusy={chatBusy || runningProjects.length > 0}
        planLimits={planLimits}
        runningProjects={runningProjects}
        onToggleCollapse={() =>
          setSidebarCollapsed((c) => {
            writePref("cutroom.sidebar", c ? "open" : "collapsed");
            return !c;
          })
        }
        onNewProject={() => setView("home")}
        onOpenProject={openProject}
        onOpenFolder={(n) => void handleOpenProjectFolder(n)}
        onDeleteProject={(n) => void handleDeleteProject(n)}
        onSaveAsStyle={(n) => setSaveStyleFor(n)}
        onOpenStyles={() => setShowStyleGallery(true)}
        onOpenSettings={openSettings}
      />

      <main className="app-main">
        <header className="topbar" data-tauri-drag-region>
          <div className="topbar-title" data-tauri-drag-region>
            {inProject ? (
              <>
                <h1 data-tauri-drag-region title={activeName}>{activeName}</h1>
                {activeKind && <span className="badge">{activeKind.title}</span>}
              </>
            ) : (
              <h1 data-tauri-drag-region>{view === "settings" ? "Settings" : "New project"}</h1>
            )}
          </div>

          {inProject && (
            <nav className="topbar-center steps" aria-label="Project steps">
              {STEPS.map((st, i) => (
                <button
                  key={st.id}
                  type="button"
                  className={`step ${workspace === st.id ? "active" : ""}`}
                  aria-current={workspace === st.id ? "step" : undefined}
                  onClick={() => setWorkspace(st.id)}
                >
                  <span className="step-num">{i + 1}</span>
                  {st.label}
                </button>
              ))}
            </nav>
          )}

          <div className="topbar-actions" data-tauri-drag-region>
            {inProject && (
              <>
                <button
                  type="button"
                  className="icon-btn"
                  disabled={!undoStack.length}
                  onClick={() => void handleUndo()}
                  title={undoStack.length ? `Undo ${undoStack[undoStack.length - 1].label} (Ctrl+Z)` : "Nothing to undo"}
                  aria-label="Undo"
                >
                  <Undo2 size={16} />
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  disabled={!redoStack.length}
                  onClick={() => void handleRedo()}
                  title={redoStack.length ? `Redo ${redoStack[redoStack.length - 1].label} (Ctrl+Shift+Z)` : "Nothing to redo"}
                  aria-label="Redo"
                >
                  <Redo2 size={16} />
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => setShowShortcuts(true)}
                  title="Keyboard shortcuts (?)"
                  aria-label="Keyboard shortcuts"
                >
                  <Keyboard size={16} />
                </button>
                {workspace === "edit" && (
                  <>
                    <span className="topbar-divider" />
                    <button
                      type="button"
                      className={`btn ${mediaOpen && !directorFocused ? "is-active" : ""}`}
                      aria-pressed={mediaOpen && !directorFocused}
                      onClick={() => (mediaOpen && !directorFocused ? setMediaPanel(false) : openMediaPanel())}
                      title="Your files, tagged as A-roll, B-roll or reference"
                    >
                      <FolderOpen size={14} /> Media
                      {rawFiles.length > 0 && <span className="btn-count">{rawFiles.length}</span>}
                    </button>
                    {renderButton}
                    <button
                      type="button"
                      className="btn"
                      onClick={() => setShowExportModal(true)}
                      title="Open Export & Delivery (versions, QA sheets, .srt, DaVinci/Premiere .otio)"
                    >
                      <Download size={14} /> Export
                    </button>
                  </>
                )}
              </>
            )}
            {windowControls}
          </div>
        </header>

        {view === "settings" ? (
          <SettingsView
            apiBase={API}
            section={settingsSection}
            onSection={setSettingsSection}
            agents={agents}
            defaultAgent={defaultAgent}
            onChangeDefaultAgent={changeDefaultAgent}
            permissionMode={agentPermissionMode}
            onChangePermissionMode={changePermissionMode}
            doctor={doctor}
            onRecheck={loadMeta}
            onRefreshAgents={() => refreshAgents(true)}
            providers={providers}
            project={project}
            activeName={activeName}
            onSwitchProvider={handleSwitchProvider}
            onNotify={notify}
            onShowOnboarding={() => setShowOnboarding(true)}
            onOpenBrandKit={() => setShowBrandMemory(true)}
          />
        ) : !inProject ? (
          <HomeView
            apiBase={API}
            projects={projectDetails}
            onCreate={handleCreateProject}
            onOpenProject={openProject}
            pendingStyleLabel={pendingStyle?.label}
            onClearPendingStyle={() => setPendingStyle(null)}
          />
        ) : workspace === "record" ? (
          <>
            <div className="capture-bar">
              <span className="hint">
                <Keyboard size={13} /> <kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>R</kbd> starts or stops recording, even when Zeiko is in the background.
              </span>
              <div className="gap-sm">
                <button
                  type="button"
                  className={`capture-toggle-pill ${autoTranscribeOnRecord ? "is-on" : ""}`}
                  onClick={() => {
                    const next = !autoTranscribeOnRecord;
                    setAutoTranscribeOnRecord(next);
                    writePref("cutroom.autoTranscribeOnRecord", next ? "1" : "0");
                  }}
                  title="Automatically transcribe with Parakeet right after you stop recording"
                >
                  Auto-transcribe: {autoTranscribeOnRecord ? "On" : "Off"}
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    setWorkspace("edit");
                                    suggestMessage(
                      "Help me research and write a tight, spoken-word script for this project and save it to script.md so I can read it on the teleprompter."
                    );
                  }}
                  title="Draft a spoken script with the AI Director, then read it on the teleprompter"
                >
                  <Sparkles size={14} /> Write script with AI
                </button>
                <input
                  ref={uploadInputRef}
                  type="file"
                  multiple
                  hidden
                  accept=".mp4,.mov,.webm,.mkv,.wav,.mp3,.m4a,.srt"
                  onChange={(e) => {
                    const picked = Array.from(e.target.files ?? []);
                    e.target.value = "";
                    // One at a time, so the first take (not whichever finishes last) is the main clip.
                    const main = picked.find((f) => /\.(mp4|mov|webm|mkv)$/i.test(f.name)) ?? picked.find((f) => isAudioFilename(f.name));
                    void (async () => {
                      for (const f of picked) await handleUploadFile(f, f === main);
                    })();
                  }}
                />
                <button type="button" className="btn" onClick={() => uploadInputRef.current?.click()}>
                  <Upload size={14} /> Upload files
                </button>
                <button type="button" className="btn primary" disabled={rawFiles.length === 0} onClick={() => setWorkspace("edit")}>
                  Open Studio <ArrowRight size={14} />
                </button>
              </div>
            </div>
            <div className="record-workspace">
              <LoomRecorder
                apiBase={API}
                projectName={activeName}
                requestedMode={requestedRecMode}
                onRecorded={async (fname, url) => {
                  await loadProject(activeName);
                  setSelectedSourceFile(fname);
                  setSelectedVideoUrl(url);
                  handleUpdateEditPlan({ source_file: fname }, true);
                  setWorkspace("edit");
                  setStageMode("rendered");
                                if (autoTranscribeOnRecord) {
                    void handleExtractSubtitles(fname);
                  }
                }}
                onPopOutPrompter={handlePopOutPrompter}
                onNotify={notify}
              />
            </div>
          </>
        ) : (
          <div
            className={`edit-workspace ${directorFocused ? "is-director-focus" : ""} ${
              directorSide === "right" ? "director-right" : ""
            }`}
          >
            <aside
              className={`director-col ${directorFocused ? "is-focus" : ""}`}
              style={directorFocused ? undefined : { width: directorWidth }}
              aria-label="Director"
            >
              <div className="director-col-head">
                <span className="director-col-title">
                  <Bot size={15} /> Director
                  {chatBusy && <span className="status-dot busy" />}
                </span>
                <span className="spacer" />
                {messages.length > 0 && (
                  <button
                    type="button"
                    className="icon-btn sm"
                    disabled={chatBusy}
                    onClick={() => void handleNewConversation()}
                    title="New conversation"
                    aria-label="New conversation"
                  >
                    <SquarePen size={15} />
                  </button>
                )}
                <button
                  type="button"
                  className="icon-btn sm"
                  onClick={() => setDirectorFocus(!directorFocused)}
                  title={directorFocused ? "Show the video and timeline" : "Focus on the conversation"}
                  aria-label={directorFocused ? "Show the video and timeline" : "Focus on the conversation"}
                >
                  {directorFocused ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
                </button>
                {!directorFocused && (
                  <button
                    type="button"
                    className="icon-btn sm"
                    onClick={() => {
                      const next = directorSide === "left" ? "right" : "left";
                      setDirectorSide(next);
                      writePref("cutroom.directorSide", next);
                    }}
                    title={directorSide === "left" ? "Move the director to the right" : "Move the director to the left"}
                    aria-label={directorSide === "left" ? "Move the director to the right" : "Move the director to the left"}
                  >
                    {directorSide === "left" ? <PanelRight size={15} /> : <PanelLeft size={15} />}
                  </button>
                )}
              </div>
              <div className="director-col-body">
                <AiDirectorRail
                  key={activeName}
                  apiBase={API}
                  projectName={activeName}
                  agents={agents}
                  activeAgent={activeAgent}
                  onChangeAgent={setActiveAgent}
                  selectedModel={agentModels[activeAgent] || ""}
                  onChangeModel={(m) => {
                    setAgentModels((prev) => ({ ...prev, [activeAgent]: m }));
                    writePref(`cutroom.agentModel.${activeAgent}`, m);
                  }}
                  selectedEffort={agentEfforts[activeAgent] || ""}
                  onChangeEffort={(ef) => {
                    setAgentEfforts((prev) => ({ ...prev, [activeAgent]: ef }));
                    writePref(`cutroom.agentEffort.${activeAgent}`, ef);
                  }}
                  permissionMode={agentPermissionMode}
                  onTogglePermissionMode={() =>
                    changePermissionMode(agentPermissionMode === "full-access" ? "supervised" : "full-access")
                  }
                  messages={messages}
                  chatInput={chatInput}
                  onChangeChatInput={setChatInput}
                  chatBusy={chatBusy}
                  liveDriver={liveDriver}
                  liveSteps={liveSteps}
                  liveStatus={liveStatus}
                  liveElapsedSec={liveElapsedSec}
                  queuedPrompts={queuedPrompts}
                  onQueuePrompt={(text) => setQueuedPrompts((prev) => [...prev, text])}
                  onSteerPrompt={handleSteerPrompt}
                  onRemoveQueuedPrompt={(idx) =>
                    setQueuedPrompts((prev) => prev.filter((_, i) => i !== idx))
                  }
                  onRestoreCheckpoint={(cpId) => void handleRestoreCheckpoint(cpId)}
                  onCancelAgent={handleCancelAgent}
                  onSendPrompt={handleSendAgent}
                  projectStyle={projectStyle}
                  onChangeProjectStyle={changeProjectStyle}
                  hasMaterial={hasEditMaterial}
                  mediaUploading={mediaUploading}
                  onNotify={notify}
                  onOpenMedia={openMediaPanel}
                  onUploadFiles={handleUploadFilesForChat}
                  onSetMediaRole={handleSetMediaRole}
                  onOpenStyles={() => setShowStyleGallery(true)}
                  onOpenAiSettings={() => openSettings("ai")}
                  onRefreshAgents={() => refreshAgents(true)}
                  onPreviewFile={(path, line) => setPreviewFile({ path, line })}
                  onRevealPath={(path) => void handleOpenLocalPath(path, "reveal")}
                  onOpenPath={(path) => void handleOpenLocalPath(path, "open")}
                  onCopyPath={(path) => void handleCopyLocalPath(path)}
                  directorPin={directorPin}
                  onClearDirectorPin={() => setDirectorPin(null)}
                  focusComposerSeq={focusComposerSeq}
                />
              </div>
            </aside>
            <div
              className={`col-resizer ${directorDragging ? "is-dragging" : ""}`}
              role="separator"
              aria-orientation="vertical"
              aria-label="Resize the director"
              aria-valuenow={directorWidth}
              aria-valuemin={DIRECTOR_MIN_W}
              aria-valuemax={DIRECTOR_MAX_W}
              tabIndex={0}
              title="Drag to resize. Double-click to reset."
              onPointerDown={startDirectorResize}
              onDoubleClick={() => writePref("cutroom.directorWidth", String(setDirectorWidthPref(DIRECTOR_DEFAULT_W)))}
              onKeyDown={(e) => {
                if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
                e.preventDefault();
                const outward = (e.key === "ArrowRight") === (directorSide === "left");
                const w = setDirectorWidthPref(directorWidthRef.current + (outward ? 24 : -24));
                writePref("cutroom.directorWidth", String(w));
              }}
            />
            <div className="edit-stage-col" aria-hidden={directorFocused || undefined}>
              <div className="stage-zone">
                <StageViewport
                  stageMode={stageMode}
                  onChangeStageMode={setStageMode}
                  masterUrl={masterUrl}
                  rawVideoUrl={rawVideoFullUrl}
                  sourceFilename={selectedSourceFile}
                  editPlan={editPlan}
                  zooms={zoomKeyframes}
                  words={project?.transcript?.words ?? []}
                  seekTarget={seekTarget}
                  videoDurationMs={videoDurationMs}
                  planDirty={planDirty}
                  busy={busy}
                  busyLabel={busyLabel}
                  selectedZoomIndex={selectedZoomIndex}
                  onSelectZoomIndex={handleSelectZoomIndex}
                  selectedItem={selectedItem}
                  onSelectItem={handleSelectItem}
                  onUpdateEditPlan={handleUpdateEditPlan}
                  onTimeUpdateMs={updatePlayheadMs}
                  onSeekMs={handleSeekMs}
                  onDurationMs={setVideoDurationMs}
                  onRenderMaster={handleRenderMaster}
                  onUpdateFocusX={(focusX, commit = true) => handleUpdateEditPlan({ focus_x: focusX }, commit)}
                  onAddZoomAtPoint={handleAddZoomAtPoint}
                  onMoveZoomPoint={handleMoveZoomPoint}
                  onUpdateZoomScale={handleUpdateZoomScale}
                  onDeleteZoom={handleDeleteZoom}
                  onToggleWordCut={handleToggleWordCut}
                  onCutAllFillers={handleCutAllFillers}
                  onTranscribe={() => handleExtractSubtitles(selectedSourceFile)}
                  slides={slideAssets}
                  apiBase={API}
                  onOpenStyles={() => setShowStyleGallery(true)}
                  versions={editVersions}
                  renderFiles={renderFiles}
                  onRestoreVersion={(v) => void handleRestoreEditVersion(v)}
                  onPinFrame={handlePinToDirector}
                  activePin={directorPin}
                />
              </div>

              <TimelineStrip
                words={project?.transcript?.words ?? []}
                zooms={zoomKeyframes}
                brollClips={editPlan.broll_clips}
                motionOverlays={editPlan.motion_overlays}
                sfxCues={editPlan.sfx_cues}
                effects={editPlan.effects}
                videoDurationMs={videoDurationMs}
                selectedZoomIndex={selectedZoomIndex}
                selectedItem={selectedItem}
                onSeekMs={handleSeekMs}
                onSelectZoomIndex={(idx) => {
                  handleSelectZoomIndex(idx);
                  setStageMode("reframe");
                }}
                onSelectItem={handleSelectItem}
                onAddZoomAtPlayhead={handleAddZoomAtPlayhead}
                onDeleteSelectedItem={handleDeleteSelectedItem}
                onUpdateEditPlan={handleUpdateEditPlan}
                onUpdateZoomRange={handleUpdateZoomRange}
                onUpdateZoomScale={handleUpdateZoomScale}
                onDropFiles={(files, dropMs) => void handleDropOnTimeline(files, dropMs)}
                sourceFilename={selectedSourceFile || editPlan.source_file}
                waveformBars={waveformBars}
                liveSyncing={chatBusy}
                storyboardScenes={project?.storyboard?.scenes}
                musicFile={editPlan.music_file}
                musicVolume={editPlan.music_volume}
                hasRenderedVideo={Boolean(masterUrl)}
                burnSubtitles={editPlan.burn_subtitles}
                remixingAudio={remixingAudio}
                onQuickRemixAudio={(v) => void handleQuickRemixAudio(v)}
                onDirectItem={handlePinToDirector}
                onRippleDelete={handleRippleDelete}
              />
            </div>

            {mediaOpen && (
              <aside className="media-col" aria-label="Media">
                <div className="right-panel-tabs">
                  <span className="panel-title">
                    <FolderOpen size={15} /> Media
                  </span>
                  <span className="spacer" />
                  <button
                    type="button"
                    className="icon-btn sm"
                    onClick={() => setMediaPanel(false)}
                    title="Hide media"
                    aria-label="Hide media"
                  >
                    <X size={15} />
                  </button>
                </div>
                <div className="right-panel-body">
                <MediaBin
                  apiBase={API}
                  files={rawFiles}
                  selectedSource={selectedSourceFile}
                  onSetRole={handleSetMediaRole}
                  onUseAsMain={(f) => {
                    setSelectedSourceFile(f.name);
                    setSelectedVideoUrl(f.url);
                    handleUpdateEditPlan({ source_file: f.name }, true);
                  }}
                  onUpload={(files, role) => handleUploadFilesForChat(files, role)}
                  onAskDirector={(prompt) => {
                    suggestMessage(prompt);
                  }}
                />
                </div>
              </aside>
            )}
          </div>
        )}
      </main>

      {showExportModal && inProject && (
        <ExportView
          apiBase={API}
          activeName={activeName}
          selectedSourceFile={selectedSourceFile}
          editPlan={editPlan}
          onUpdateEditPlan={handleUpdateEditPlan}
          busy={busy}
          planDirty={planDirty}
          onRender={() => void handleRenderMaster()}
          masterUrl={masterUrl}
          currentRenderUrl={masterBaseUrlRef.current}
          renderFiles={renderFiles}
          onPickRender={(r) => {
            masterBaseUrlRef.current = r.url;
            setMasterUrl(`${API}${r.url}?t=${Date.now()}`);
            setMasterMeta(r.name);
          }}
          qa={qa}
          qaSheets={qaSheets}
          qaSheetIndex={qaSheetIndex}
          onQaSheetIndex={setQaSheetIndex}
          qaSheetVersion={qaSheetVersion}
          onExpandSheet={setExpandedQaSheet}
          onOpenFolder={() => void handleOpenRendersFolder()}
          onExportOtio={() => void handleExportOtio()}
          onTranscodeExport={(f) => void handleTranscodeExport(f)}
          transcodingFormat={transcodingFormat}
          onSaveAsStyle={() => setSaveStyleFor(activeName)}
          onClose={() => setShowExportModal(false)}
        />
      )}

      {showShortcuts && (
        <Dialog title="Keyboard shortcuts" onClose={() => setShowShortcuts(false)}>
          <ShortcutsTable />
        </Dialog>
      )}

      <StyleGalleryDrawer
        open={showStyleGallery}
        apiBase={API}
        onClose={() => setShowStyleGallery(false)}
        current={inProject ? projectStyle.recipe : pendingStyle}
        onUseStyle={handleUseStyle}
      />

      <BrandMemoryModal
        open={showBrandMemory}
        apiBase={API}
        onClose={() => setShowBrandMemory(false)}
        onNotify={notify}
      />

      {expandedQaSheet && (
        <div className="modal-backdrop" onClick={() => setExpandedQaSheet(null)}>
          <img
            src={expandedQaSheet}
            alt="Frames sampled from the render"
            style={{ maxWidth: "92vw", maxHeight: "88vh", objectFit: "contain", borderRadius: 12, background: "#050507" }}
            onClick={(e) => e.stopPropagation()}
          />
        </div>
      )}

      {previewFile && activeName && (
        <FilePreviewModal
          apiBase={API}
          projectName={activeName}
          path={previewFile.path}
          line={previewFile.line}
          onClose={() => setPreviewFile(null)}
          onNavigatePath={(nextPath) => setPreviewFile({ path: nextPath })}
          onRevealPath={(targetPath) => void handleOpenLocalPath(targetPath, "reveal")}
          onOpenExternal={(targetPath) => void handleOpenLocalPath(targetPath, "open")}
          onLoadVideoOnStage={handleLoadRenderFromPreview}
        />
      )}

      {showOnboarding && (
        <Onboarding
          apiBase={API}
          agents={agents}
          defaultAgent={defaultAgent}
          onChangeDefaultAgent={changeDefaultAgent}
          doctor={doctor}
          onRecheck={loadMeta}
          onFinish={(next) => {
            writePref("cutroom.onboarded", "1");
            setShowOnboarding(false);
            if (next === "new-project") setView("home");
          }}
        />
      )}

      {saveStyleFor && (
        <SaveStyleDialog
          apiBase={API}
          project={saveStyleFor}
          onClose={() => setSaveStyleFor(null)}
          onSaved={(id, styleName, writeGuide) => handleStyleSaved(saveStyleFor, id, styleName, writeGuide)}
        />
      )}

      <ConfirmHost />
      {toast && <div className="toast" role="status">{toast}</div>}
    </div>
  );
};
