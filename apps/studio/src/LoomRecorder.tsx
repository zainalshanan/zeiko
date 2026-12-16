import React, { useEffect, useRef, useState } from "react";
import { Camera, Mic, Monitor, MonitorPlay } from "lucide-react";
import { AudioMixer } from "./AudioMixer";
import "./recorder.css";

interface LoomRecorderProps {
  apiBase: string;
  projectName: string;
  onRecorded: (filename: string, url: string) => void;
  onPopOutPrompter: () => void;
  onNotify: (msg: string) => void;
  /** Ask the recorder to switch to this mode (e.g. from the new-project flow). */
  requestedMode?: RecMode | null;
}

export type RecMode = "webcam" | "screen-cam" | "screen" | "voice";
type PipCorner = "bottom-right" | "bottom-left" | "top-right";

interface NativeDevices {
  cameras: string[];
  microphones: string[];
  screens: string[];
}

interface RecorderPrefs {
  mode: RecMode;
  camera: string;
  microphone: string;
  screen: string;
  bubble_corner: string;
  bubble_size: number;
  fps: number;
  mic_volume: number;
  mic_muted: boolean;
}

const MIRROR_STORAGE_KEY = "cutroom.recorder.mirrorCam";
const GUIDE_STORAGE_KEY = "cutroom.recorder.guide916";
const COUNTDOWN_STORAGE_KEY = "cutroom.recorder.countdown";

function readBoolPref(key: string, fallback: boolean): boolean {
  try {
    const raw = window.localStorage.getItem(key);
    if (raw === "false" || raw === "0") return false;
    if (raw === "true" || raw === "1") return true;
  } catch {
    // Ignore storage access errors
  }
  return fallback;
}

function writeBoolPref(key: string, value: boolean): void {
  try {
    window.localStorage.setItem(key, String(value));
  } catch {
    // Ignore storage write errors
  }
}

const PIP_CORNERS: { id: PipCorner; short: string; label: string }[] = [
  { id: "bottom-right", short: "BR", label: "Bottom Right" },
  { id: "bottom-left", short: "BL", label: "Bottom Left" },
  { id: "top-right", short: "TR", label: "Top Right" },
];

const CAPTURE_MODES: {
  id: RecMode;
  icon: React.ReactNode;
  label: string;
  shortLabel: string;
  title: string;
}[] = [
  {
    id: "webcam",
    icon: <Camera size={14} />,
    label: "Camera",
    shortLabel: "Camera",
    title: "Record yourself on camera (ideal for talking-head shorts)",
  },
  {
    id: "screen-cam",
    icon: <MonitorPlay size={14} />,
    label: "Screen + camera",
    shortLabel: "Screen + cam",
    title: "Record your screen with your camera in a corner bubble",
  },
  {
    id: "screen",
    icon: <Monitor size={14} />,
    label: "Screen",
    shortLabel: "Screen",
    title: "Record your screen only",
  },
  {
    id: "voice",
    icon: <Mic size={14} />,
    label: "Voice only",
    shortLabel: "Voice",
    title: "Record your voice only — the AI builds the visuals around it",
  },
];

const VOICE_BAR_COUNT = 16;

/**
 * OBS Studio + Camtasia / Cap Hybrid Native Windows Recorder (Rust + FFmpeg gdigrab / dshow):
 * - Top (~66%): Recessed OBS-style 16:9 Studio Stage Monitor with live webcam, real PiP overlay,
 *   and TikTok 9:16 Framing Guide
 * - Bottom (~34%): 3-column Broadcast Dock (Sources with Camtasia toggles | OBS Audio Mixer | Controls)
 * - ZERO browser getDisplayMedia() popups, persistent device memory, global Ctrl+Shift+R hotkey
 */
export const LoomRecorder: React.FC<LoomRecorderProps> = ({
  apiBase,
  projectName,
  onRecorded,
  onPopOutPrompter,
  onNotify,
  requestedMode = null,
}) => {
  const [devicesLoaded, setDevicesLoaded] = useState(false);
  const appliedRequestRef = useRef<RecMode | null>(null);
  const [devices, setDevices] = useState<NativeDevices>({
    cameras: [],
    microphones: [],
    screens: ["desktop"],
  });
  const [prefs, setPrefs] = useState<RecorderPrefs>({
    mode: "screen-cam",
    camera: "",
    microphone: "",
    screen: "desktop",
    bubble_corner: "bottom-right",
    bubble_size: 280,
    fps: 30,
    mic_volume: 1.0,
    mic_muted: false,
  });

  const [camPreviewOn, setCamPreviewOn] = useState(false);
  const [camStarting, setCamStarting] = useState(true);
  const [camPreviewFailed, setCamPreviewFailed] = useState(false);
  const [mirrorCam, setMirrorCam] = useState<boolean>(() =>
    readBoolPref(MIRROR_STORAGE_KEY, true)
  );
  const [showGuide, setShowGuide] = useState<boolean>(() =>
    readBoolPref(GUIDE_STORAGE_KEY, true)
  );
  const [countdownEnabled, setCountdownEnabled] = useState<boolean>(() =>
    readBoolPref(COUNTDOWN_STORAGE_KEY, true)
  );
  const [countdown, setCountdown] = useState(0);
  const [recording, setRecording] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [stopping, setStopping] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [errorMsg, setErrorMsg] = useState("");

  // Voice Booth Live Script / Beat Notes state (synced with project script.md + localStorage fallback)
  const [beatNotes, setBeatNotes] = useState("");
  const [notesSaveState, setNotesSaveState] = useState<"idle" | "saving" | "saved" | "local">("idle");
  const [notesFontSize, setNotesFontSize] = useState(15);

  const camVideoRef = useRef<HTMLVideoElement>(null);
  const camStreamRef = useRef<MediaStream | null>(null);
  const voiceHaloRef = useRef<HTMLDivElement>(null);
  const voiceRingOuterRef = useRef<HTMLDivElement>(null);
  const voiceLevelPctRef = useRef<HTMLSpanElement>(null);
  const voiceBarRefs = useRef<Array<HTMLDivElement | null>>([]);
  const notesSaveTimerRef = useRef<number | null>(null);
  const timerRef = useRef<number>(0);
  const recordingRef = useRef(false);
  const mountedRef = useRef(true);
  const previewReqIdRef = useRef(0);
  const actionsRef = useRef<{
    handleStartNative: () => Promise<void>;
    handleStopNative: () => Promise<void>;
  }>({
    handleStartNative: async () => {},
    handleStopNative: async () => {},
  });

  const isVoiceOnly = prefs.mode === "voice";
  const screenOn = prefs.mode === "screen-cam" || prefs.mode === "screen";
  const camOn = prefs.mode === "screen-cam" || prefs.mode === "webcam";
  const controlsLocked = recording || countdown > 0;
  const activeCorner: PipCorner =
    prefs.bubble_corner === "bottom-left" || prefs.bubble_corner === "top-right"
      ? prefs.bubble_corner
      : "bottom-right";

  const toggleMirrorCam = () => {
    setMirrorCam((prev) => {
      const next = !prev;
      writeBoolPref(MIRROR_STORAGE_KEY, next);
      return next;
    });
  };

  const toggleGuide = () => {
    setShowGuide((prev) => {
      const next = !prev;
      writeBoolPref(GUIDE_STORAGE_KEY, next);
      return next;
    });
  };

  const toggleCountdownEnabled = () => {
    setCountdownEnabled((prev) => {
      const next = !prev;
      writeBoolPref(COUNTDOWN_STORAGE_KEY, next);
      return next;
    });
  };

  useEffect(() => {
    recordingRef.current = recording;
  }, [recording]);

  // Load project script.md for Voice Booth Live Beat Notes (with localStorage fallback)
  useEffect(() => {
    let active = true;
    const localKey = `cutroom.voiceNotes.${projectName || "default"}`;
    const loadNotes = async () => {
      if (projectName) {
        try {
          const res = await fetch(`${apiBase}/api/projects/${encodeURIComponent(projectName)}/script`);
          if (res.ok) {
            const data = await res.json();
            if (active) {
              setBeatNotes(typeof data?.content === "string" ? data.content : "");
              setNotesSaveState("saved");
              return;
            }
          }
        } catch {
          // Fall back to local quick notes below
        }
      }
      try {
        const cached = window.localStorage.getItem(localKey) ?? "";
        if (active) {
          setBeatNotes(cached);
          setNotesSaveState(cached ? "local" : "idle");
        }
      } catch {
        // Ignore storage error
      }
    };
    void loadNotes();
    return () => {
      active = false;
      if (notesSaveTimerRef.current !== null) {
        window.clearTimeout(notesSaveTimerRef.current);
        notesSaveTimerRef.current = null;
      }
    };
  }, [apiBase, projectName]);

  const flushBeatNotesSave = async (val: string) => {
    if (notesSaveTimerRef.current !== null) {
      window.clearTimeout(notesSaveTimerRef.current);
      notesSaveTimerRef.current = null;
    }
    const localKey = `cutroom.voiceNotes.${projectName || "default"}`;
    try {
      window.localStorage.setItem(localKey, val);
    } catch {
      // Ignore storage error
    }
    if (!projectName) {
      setNotesSaveState("local");
      return;
    }
    setNotesSaveState("saving");
    try {
      const res = await fetch(`${apiBase}/api/projects/${encodeURIComponent(projectName)}/script`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ content: val }),
      });
      if (mountedRef.current) {
        setNotesSaveState(res.ok ? "saved" : "local");
      }
    } catch {
      if (mountedRef.current) setNotesSaveState("local");
    }
  };

  const handleBeatNotesChange = (val: string) => {
    setBeatNotes(val);
    setNotesSaveState("saving");
    if (notesSaveTimerRef.current !== null) {
      window.clearTimeout(notesSaveTimerRef.current);
    }
    notesSaveTimerRef.current = window.setTimeout(() => {
      void flushBeatNotesSave(val);
    }, 450);
  };

  // Direct DOM 60fps mic visualizer update for Voice Booth (zero React re-renders)
  const handleVoiceLevelFrame = (levelPct: number, bands: number[]) => {
    const norm = Math.max(0, Math.min(1, levelPct / 100));
    if (voiceHaloRef.current) {
      const scale = 1 + norm * 0.42;
      voiceHaloRef.current.style.transform = `scale(${scale.toFixed(3)})`;
      voiceHaloRef.current.style.opacity = `${(0.18 + norm * 0.65).toFixed(2)}`;
    }
    if (voiceRingOuterRef.current) {
      const scale = 1 + norm * 0.72;
      voiceRingOuterRef.current.style.transform = `scale(${scale.toFixed(3)})`;
      voiceRingOuterRef.current.style.opacity = `${(0.08 + norm * 0.42).toFixed(2)}`;
    }
    if (voiceLevelPctRef.current) {
      voiceLevelPctRef.current.textContent =
        prefs.mic_muted ? "MUTED" : levelPct < 1 ? "QUIET" : `${Math.round(levelPct)}%`;
    }
    for (let i = 0; i < VOICE_BAR_COUNT; i++) {
      const el = voiceBarRefs.current[i];
      if (!el) continue;
      // Symmetric studio EQ arc weighted toward center bars
      const centerWeight = 1 - Math.abs(i - (VOICE_BAR_COUNT - 1) / 2) / (VOICE_BAR_COUNT * 0.62);
      const bandVal = bands[i] ?? norm * centerWeight;
      const heightPct = Math.max(8, Math.min(100, Math.round((bandVal * 0.75 + norm * 0.35 * centerWeight) * 100)));
      el.style.height = `${heightPct}%`;
    }
  };

  // Ensure the persistent <video> element stays bound to the active preview stream across layout changes
  useEffect(() => {
    if (camOn && camPreviewOn && !recording && camVideoRef.current && camStreamRef.current) {
      if (camVideoRef.current.srcObject !== camStreamRef.current) {
        camVideoRef.current.srcObject = camStreamRef.current;
      }
      void camVideoRef.current.play().catch(() => {});
    }
  }, [camOn, camPreviewOn, recording, prefs.mode]);

  // Load saved native Windows DirectShow devices & preferences on mount (like OBS)
  const loadNativeDevices = async (): Promise<{
    isRecording: boolean;
    cameraName: string;
    mode: RecMode;
  }> => {
    try {
      const [res, st] = await Promise.all([
        fetch(`${apiBase}/api/recorder/devices`).then((r) => r.json()),
        fetch(`${apiBase}/api/recorder/status`).then((r) => r.json()),
      ]);
      if (!mountedRef.current) {
        return { isRecording: false, cameraName: "", mode: "screen-cam" };
      }
      if (res?.devices) setDevices(res.devices);
      const savedCamera = String(res?.prefs?.camera ?? "");
      const rawMode = String(res?.prefs?.mode ?? "screen-cam");
      const savedMode: RecMode =
        rawMode === "screen" ||
        rawMode === "webcam" ||
        rawMode === "screen-cam" ||
        rawMode === "voice"
          ? rawMode
          : "screen-cam";
      if (res?.prefs) {
        setPrefs({
          mic_volume: 1.0,
          mic_muted: false,
          ...res.prefs,
          mode: savedMode,
        });
      }
      setDevicesLoaded(true);
      if (st?.recording) {
        recordingRef.current = true;
        setRecording(true);
        setElapsedSec(st.elapsed_sec ?? 0);
        window.clearInterval(timerRef.current);
        timerRef.current = window.setInterval(() => {
          if (mountedRef.current) setElapsedSec((s) => s + 1);
        }, 1000);
        return { isRecording: true, cameraName: savedCamera, mode: savedMode };
      }
      return { isRecording: false, cameraName: savedCamera, mode: savedMode };
    } catch {
      if (mountedRef.current) {
        setErrorMsg("Waiting for Cutroom Rust engine on 127.0.0.1:4747...");
      }
      return { isRecording: false, cameraName: "", mode: "screen-cam" };
    }
  };

  useEffect(() => {
    mountedRef.current = true;
    let disposed = false;
    let unlisten: (() => void) | undefined;

    // Load native devices & auto-start live camera preview ONLY when webcam source is enabled (never in Voice Only or Screen Only!)
    void (async () => {
      const { isRecording, cameraName, mode } = await loadNativeDevices();
      if (disposed || !mountedRef.current) return;
      if (isRecording || mode === "screen" || mode === "voice") {
        stopCamPreview();
        setCamStarting(false);
      } else {
        await startCamPreview(cameraName);
      }
    })();

    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const tauriListen = (window as any).__TAURI__?.event?.listen;
    if (tauriListen) {
      Promise.resolve(
        tauriListen("cutroom://toggle-record", () => {
          if (recordingRef.current) void actionsRef.current.handleStopNative();
          else void actionsRef.current.handleStartNative();
        })
      )
        .then((fn: () => void) => {
          if (disposed) fn?.();
          else unlisten = fn;
        })
        .catch(() => {});
    }

    return () => {
      disposed = true;
      mountedRef.current = false;
      previewReqIdRef.current += 1;
      unlisten?.();
      camStreamRef.current?.getTracks().forEach((t) => t.stop());
      camStreamRef.current = null;
      if (camVideoRef.current) camVideoRef.current.srcObject = null;
      window.clearInterval(timerRef.current);
    };
  }, []);

  const persistPrefs = async (next: RecorderPrefs) => {
    setPrefs(next);
    await fetch(`${apiBase}/api/recorder/prefs`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(next),
    }).catch(() => {});
  };

  const stopCamPreview = () => {
    previewReqIdRef.current += 1;
    camStreamRef.current?.getTracks().forEach((t) => t.stop());
    camStreamRef.current = null;
    if (camVideoRef.current) camVideoRef.current.srcObject = null;
    if (mountedRef.current) {
      setCamPreviewOn(false);
      setCamStarting(false);
    }
  };

  /** Hardware camera framing preview (auto-starts on enter & auto-releases before FFmpeg dshow grabs webcam) */
  const startCamPreview = async (preferredCamera?: string) => {
    const reqId = ++previewReqIdRef.current;
    // Release any existing preview tracks cleanly first
    camStreamRef.current?.getTracks().forEach((t) => t.stop());
    camStreamRef.current = null;
    if (camVideoRef.current) camVideoRef.current.srcObject = null;

    if (mountedRef.current) {
      setErrorMsg("");
      setCamPreviewFailed(false);
      setCamStarting(true);
    }

    if (!navigator.mediaDevices?.getUserMedia) {
      if (mountedRef.current) {
        setCamStarting(false);
        setCamPreviewFailed(true);
      }
      return;
    }

    try {
      let deviceId: string | undefined;
      const needle = (preferredCamera ?? prefs.camera ?? "").trim().toLowerCase();
      if (needle && navigator.mediaDevices.enumerateDevices) {
        try {
          const devs = await navigator.mediaDevices.enumerateDevices();
          const hit = devs.find(
            (d) =>
              d.kind === "videoinput" &&
              d.label &&
              (d.label.toLowerCase().includes(needle) || needle.includes(d.label.toLowerCase()))
          );
          if (hit) deviceId = hit.deviceId;
        } catch {
          // Ignore enumeration failure and fall back to default webcam
        }
      }

      let stream: MediaStream;
      try {
        stream = await navigator.mediaDevices.getUserMedia({
          video: deviceId
            ? {
                deviceId: { ideal: deviceId },
                width: { ideal: 1280 },
                height: { ideal: 720 },
                frameRate: { ideal: 60 },
              }
            : { width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 60 } },
          audio: false,
        });
      } catch {
        // Retry once with permissive video constraint if preferred device/resolution rejected
        stream = await navigator.mediaDevices.getUserMedia({ video: true, audio: false });
      }

      // Guard against unmount, superseded request, or recording starting while getUserMedia was pending
      if (!mountedRef.current || previewReqIdRef.current !== reqId || recordingRef.current) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }

      camStreamRef.current = stream;
      if (camVideoRef.current) {
        camVideoRef.current.srcObject = stream;
        await camVideoRef.current.play().catch(() => {});
      }
      if (!mountedRef.current || previewReqIdRef.current !== reqId) {
        stream.getTracks().forEach((t) => t.stop());
        if (camStreamRef.current === stream) camStreamRef.current = null;
        return;
      }
      setCamPreviewOn(true);
      setCamStarting(false);
    } catch (e) {
      if (!mountedRef.current || previewReqIdRef.current !== reqId) return;
      setCamStarting(false);
      setCamPreviewOn(false);
      setCamPreviewFailed(true);
      setErrorMsg(`Camera preview note: ${e instanceof Error ? e.message : String(e)}`);
    }
  };

  // 1-Click Capture Mode Selector (Webcam Only | Screen + Cam | Screen Only | Voice Only)
  const handleSelectMode = (nextMode: RecMode) => {
    if (controlsLocked) return;
    const needsCam = nextMode === "webcam" || nextMode === "screen-cam";
    if (needsCam) {
      const nextCamera = prefs.camera || devices.cameras[0] || "";
      const cameraChanged = nextCamera !== prefs.camera;
      void persistPrefs({ ...prefs, mode: nextMode, camera: nextCamera });
      if (!recording && (!camPreviewOn || camPreviewFailed || cameraChanged)) {
        void startCamPreview(nextCamera);
      }
    } else {
      // Never hold camera open in Screen Only or Voice Only modes (keeps webcam LED off!)
      stopCamPreview();
      void persistPrefs({ ...prefs, mode: nextMode });
    }
  };

  useEffect(() => {
    if (!devicesLoaded || !requestedMode || appliedRequestRef.current === requestedMode) return;
    appliedRequestRef.current = requestedMode;
    if (prefs.mode !== requestedMode) handleSelectMode(requestedMode);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [devicesLoaded, requestedMode]);

  // Camtasia-style Source Toggles (synced with 1-click Mode Tabs; turning both video sources off enters Voice Only!)
  const handleToggleScreen = () => {
    if (controlsLocked) return;
    if (screenOn) {
      handleSelectMode(camOn ? "webcam" : "voice");
    } else {
      handleSelectMode(camOn ? "screen-cam" : "screen");
    }
  };

  const handleToggleWebcam = () => {
    if (controlsLocked) return;
    if (camOn) {
      handleSelectMode(screenOn ? "screen" : "voice");
    } else {
      handleSelectMode(screenOn ? "screen-cam" : "webcam");
    }
  };

  const handleCameraChange = (nextCamera: string) => {
    void persistPrefs({ ...prefs, camera: nextCamera });
    if (camOn && !recording) {
      if (nextCamera) {
        void startCamPreview(nextCamera);
      } else {
        stopCamPreview();
      }
    }
  };

  const handleRescanDevices = async () => {
    if (scanning || recording) return;
    setScanning(true);
    await loadNativeDevices();
    if (mountedRef.current) {
      setScanning(false);
      onNotify("Re-scanned Windows capture devices.");
    }
  };

  const handleStartNative = async () => {
    if (!projectName || recordingRef.current || countdown > 0) return;
    setErrorMsg("");

    // Release WebView camera handle so Windows DirectShow gives FFmpeg exclusive 60fps access
    stopCamPreview();

    if (countdownEnabled) {
      for (const n of [3, 2, 1]) {
        if (!mountedRef.current) return;
        setCountdown(n);
        await new Promise((r) => setTimeout(r, 650));
      }
      if (!mountedRef.current) return;
      setCountdown(0);
    }

    try {
      const res = await fetch(`${apiBase}/api/recorder/start`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ project: projectName, prefs }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(typeof data === "string" ? data : JSON.stringify(data));
      if (!mountedRef.current) return;
      recordingRef.current = true;
      setRecording(true);
      setElapsedSec(0);
      window.clearInterval(timerRef.current);
      timerRef.current = window.setInterval(() => {
        if (mountedRef.current) setElapsedSec((s) => s + 1);
      }, 1000);
      onNotify(`Native recording started (${prefs.mode}) — zero browser dialogs!`);
    } catch (e) {
      if (mountedRef.current) {
        setErrorMsg(`Native record failed: ${e instanceof Error ? e.message : String(e)}`);
        if (camOn) {
          void startCamPreview(prefs.camera);
        }
      }
    }
  };

  const handleStopNative = async () => {
    if (stopping) return;
    setStopping(true);
    window.clearInterval(timerRef.current);
    try {
      const res = await fetch(`${apiBase}/api/recorder/stop`, { method: "POST" });
      const data = await res.json();
      if (!res.ok) throw new Error(typeof data === "string" ? data : JSON.stringify(data));
      recordingRef.current = false;
      if (mountedRef.current) setRecording(false);
      onRecorded(data.filename, data.url);
      const isAudioOut = /\.(wav|mp3|m4a|ogg|flac)$/i.test(String(data.filename ?? ""));
      onNotify(
        isAudioOut
          ? `Saved studio voice take: ${data.filename}`
          : `Saved native MP4: ${data.filename}`
      );
      if (mountedRef.current && camOn) {
        void startCamPreview(prefs.camera);
      }
    } catch (e) {
      recordingRef.current = false;
      if (mountedRef.current) {
        setRecording(false);
        setErrorMsg(`Stop failed: ${e instanceof Error ? e.message : String(e)}`);
      }
    } finally {
      if (mountedRef.current) setStopping(false);
    }
  };

  // Keep global hotkey handlers fresh every render (zero stale closures)
  actionsRef.current = { handleStartNative, handleStopNative };

  const formatTimer = (s: number) =>
    `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;

  const modeLabel =
    prefs.mode === "voice"
      ? "Voice only"
      : prefs.mode === "screen-cam"
        ? "Screen + camera"
        : prefs.mode === "screen"
          ? "Screen"
          : "Camera";

  const notesWordCount = beatNotes
    .split(/\s+/)
    .map((w) => w.trim())
    .filter(Boolean).length;
  const estReadSec = Math.max(0, Math.round((notesWordCount / 145) * 60));

  const pipShortLabel =
    PIP_CORNERS.find((c) => c.id === activeCorner)?.short ?? "BR";

  const micStatusLabel = !prefs.microphone
    ? "No Mic"
    : prefs.mic_muted
      ? "Mic Muted"
      : `Mic ${Math.round((prefs.mic_volume ?? 1) * 100)}%`;

  const camLayerClass = !camOn
    ? "obs-cam-layer mode-hidden"
    : screenOn
      ? `obs-cam-layer mode-pip corner-${activeCorner}`
      : "obs-cam-layer mode-full";

  return (
    <div className="obs-studio-root">
      {/* ====================================================================
          TOP (~66% HEIGHT): OBS-STYLE LIVE STUDIO STAGE MONITOR
         ==================================================================== */}
      <div className={`obs-monitor-bay ${recording ? "is-recording" : ""}`}>
        {/* Frosted HUD Bar (Top-Left Live/Rec Status + Top-Center 1-Click Mode Tabs + Top-Right Quick Pills) */}
        <div className="obs-monitor-hud">
          <div className="obs-hud-left">
            <div className={`obs-live-badge ${recording ? "is-rec" : ""}`}>
              <span className={`obs-tally-dot ${recording ? "rec" : "live"}`} />
              {recording ? (
                <>
                  <span>REC</span>
                  <span className="obs-badge-timer">{formatTimer(elapsedSec)}</span>
                </>
              ) : (
                <span>Live</span>
              )}
              <span className="obs-badge-sep" />
              <span className="obs-badge-mode">{modeLabel}</span>
            </div>
          </div>

          <div className="obs-hud-center">
            <div className="obs-mode-bar" role="tablist" aria-label="Capture Mode">
              {CAPTURE_MODES.map((m) => {
                const active = prefs.mode === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    className={`obs-mode-tab ${active ? "active" : ""}`}
                    disabled={controlsLocked}
                    title={m.title}
                    onClick={() => handleSelectMode(m.id)}
                  >
                    <span className="obs-mode-icon" aria-hidden="true">{m.icon}</span>
                    <span>{m.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="obs-hud-right">
            {!screenOn && camOn && (
              <button
                type="button"
                className={`obs-hud-pill ${showGuide ? "active" : ""}`}
                onClick={toggleGuide}
                title="Toggle 9:16 TikTok / Reels framing safe zone"
              >
                <span className="obs-hud-pill-dot" />
                Vertical guide
              </button>
            )}

            {camOn && (
              <button
                type="button"
                className={`obs-hud-pill ${mirrorCam ? "active" : ""}`}
                onClick={toggleMirrorCam}
                title="Mirror webcam preview horizontally (remembered)"
              >
                Mirror
              </button>
            )}

            {isVoiceOnly ? (
              <span
                className="obs-hud-pill active"
                title="Lossless studio microphone capture (48kHz PCM WAV)"
              >
                <span className="obs-hud-pill-dot" />
                Studio-quality audio
              </span>
            ) : (
              <button
                type="button"
                className="obs-hud-pill"
                disabled={controlsLocked}
                onClick={() =>
                  void persistPrefs({ ...prefs, fps: prefs.fps === 60 ? 30 : 60 })
                }
                title="Toggle capture frame rate (30 / 60 fps)"
              >
                {prefs.fps} fps
              </button>
            )}
          </div>
        </div>

        {/* Exact 16:9 Studio Canvas Composition Viewport */}
        <div className="obs-monitor-canvas">
          {/* Voice Booth Stage Monitor (Voice Only Mode — Camera LED stays OFF!) */}
          {isVoiceOnly && (
            <div className={`obs-voice-stage ${recording ? "is-recording" : ""}`}>
              {/* Left: Animated Radial + 16-Bar Studio Mic Level Indicator */}
              <div className="obs-voice-meter-col">
                <div className="obs-voice-orb-wrap">
                  <div ref={voiceRingOuterRef} className="obs-voice-ring outer" aria-hidden="true" />
                  <div ref={voiceHaloRef} className="obs-voice-ring inner" aria-hidden="true" />
                  <div className={`obs-voice-core ${recording ? "is-rec" : ""} ${prefs.mic_muted ? "is-muted" : ""}`}>
                    <svg
                      width="28"
                      height="28"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.8"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                    >
                      <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
                      <path d="M19 10v2a7 7 0 0 1-14 0v-2" />
                      <line x1="12" y1="19" x2="12" y2="22" />
                    </svg>
                  </div>
                </div>

                <div className="obs-voice-eq" aria-hidden="true">
                  {Array.from({ length: VOICE_BAR_COUNT }).map((_, i) => (
                    <div key={i} className="obs-voice-eq-track">
                      <div
                        ref={(el) => {
                          voiceBarRefs.current[i] = el;
                        }}
                        className={`obs-voice-eq-bar ${recording ? "is-rec" : ""}`}
                      />
                    </div>
                  ))}
                </div>

                <div className="obs-voice-status-stack">
                  <div className="obs-voice-title">
                    {recording
                      ? `Recording Voiceover · ${formatTimer(elapsedSec)}`
                      : "Voice only"}
                  </div>
                  <div className="obs-voice-sub">
                    {prefs.microphone || "Choose a microphone below"}
                  </div>
                  <div className="obs-desktop-specs">
                    <span className={`obs-spec-chip ${recording ? "rec" : "ok"}`}>
                      {recording ? "● Recording" : "Camera off"}
                    </span>
                    <span className="obs-spec-chip">
                      <span ref={voiceLevelPctRef}>
                        {prefs.mic_muted ? "MUTED" : "READY"}
                      </span>
                    </span>
                    <span className="obs-spec-chip">48 kHz</span>
                  </div>
                </div>
              </div>

              {/* Right: Clean Live Script / Beat Notes Panel (synced with script.md) */}
              <div className="obs-voice-notes-col">
                <div className="obs-voice-notes-head">
                  <div className="obs-voice-notes-title-wrap">
                    <span className="obs-voice-notes-title">Script</span>
                    <span className={`obs-voice-save-pill state-${notesSaveState}`}>
                      {notesSaveState === "saving"
                        ? "Saving…"
                        : notesSaveState === "saved"
                          ? "script.md"
                          : notesSaveState === "local"
                            ? "Local notes"
                            : "Ready"}
                    </span>
                  </div>
                  <div className="obs-voice-notes-tools">
                    <span className="obs-voice-word-meta">
                      {notesWordCount}w{estReadSec > 0 ? ` · ~${estReadSec}s` : ""}
                    </span>
                    <button
                      type="button"
                      className="obs-voice-mini-btn"
                      onClick={() => setNotesFontSize((s) => Math.max(12, s - 2))}
                      title="Smaller script text"
                    >
                      A-
                    </button>
                    <button
                      type="button"
                      className="obs-voice-mini-btn"
                      onClick={() => setNotesFontSize((s) => Math.min(26, s + 2))}
                      title="Larger script text"
                    >
                      A+
                    </button>
                    <button
                      type="button"
                      className="obs-voice-mini-btn accent"
                      onClick={onPopOutPrompter}
                      title="Pop out Eye-Line Teleprompter window"
                    >
                      Teleprompter
                    </button>
                  </div>
                </div>
                <textarea
                  className="obs-voice-notes-area"
                  style={{ fontSize: notesFontSize }}
                  value={beatNotes}
                  onChange={(e) => handleBeatNotesChange(e.target.value)}
                  onBlur={() => void flushBeatNotesSave(beatNotes)}
                  placeholder={
                    "[HOOK — 0:00]\nOne punchy sentence to stop the scroll...\n\n[BEAT 2 — DEMO]\nRead one clean line at a time — pauses auto-trim.\n\n[CTA]\nComment 'STYLE' or click the link."
                  }
                />
              </div>
            </div>
          )}

          {/* Desktop Capture Backdrop (Screen + Cam & Screen-Only modes) */}
          {screenOn && (
            <div
              className={`obs-desktop-stage ${camOn ? "has-pip" : ""} ${
                recording ? "is-recording" : ""
              }`}
            >
              <div className="obs-desktop-card">
                <div className="obs-desktop-icon-ring" aria-hidden="true">
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                    <rect x="2" y="3" width="20" height="14" rx="2" />
                    <line x1="8" y1="21" x2="16" y2="21" />
                    <line x1="12" y1="17" x2="12" y2="21" />
                  </svg>
                </div>

                <div className="obs-desktop-title">
                  {recording
                    ? `Recording your screen · ${formatTimer(elapsedSec)}`
                    : "Your screen · 1920×1080"}
                </div>
                <div className="obs-desktop-sub">
                  {recording
                    ? "Press Ctrl+Shift+R to stop"
                    : camOn
                      ? `Your camera appears in the ${pipShortLabel} corner`
                      : "Ready to record your whole screen"}
                </div>

                <div className="obs-desktop-specs">
                  <span className={`obs-spec-chip ${recording ? "rec" : "ok"}`}>
                    {recording ? "● Recording" : "Screen"}
                  </span>
                  <span className="obs-spec-chip">{prefs.fps} FPS</span>
                  <span
                    className={`obs-spec-chip ${
                      !prefs.microphone || prefs.mic_muted ? "warn" : "ok"
                    }`}
                  >
                    {micStatusLabel}
                  </span>
                </div>
              </div>

              <div className="obs-desktop-taskbar" aria-hidden="true">
                <span className="obs-taskbar-pill accent" />
                <span className="obs-taskbar-pill" />
                <span className="obs-taskbar-pill" />
                <span className="obs-taskbar-pill" />
              </div>
            </div>
          )}

          {/* Persistent Hardware Webcam Feed (Full 16:9 in Webcam-only, Real PiP in Screen+Cam) */}
          <div className={camLayerClass}>
            <video
              ref={camVideoRef}
              muted
              playsInline
              className={`obs-cam-video ${mirrorCam ? "is-mirrored" : ""}`}
              style={{
                display: camPreviewOn && !recording ? "block" : "none",
              }}
            />

            {screenOn && camOn && camPreviewOn && !recording && (
              <div className="obs-pip-tag">Camera · {pipShortLabel}</div>
            )}

            {camOn && (!camPreviewOn || recording) && (
              <div className="obs-cam-fallback">
                {recording ? (
                  <>
                    <span className="obs-tally-dot rec" />
                    <div className="obs-cam-fallback-title">
                      {screenOn
                        ? `CAM REC · ${pipShortLabel}`
                        : `Recording Webcam MP4 · ${formatTimer(elapsedSec)}`}
                    </div>
                    <div className="obs-cam-fallback-sub">
                      DirectShow camera feed active in FFmpeg · Press Ctrl+Shift+R or Stop &amp; Save
                    </div>
                  </>
                ) : camStarting ? (
                  <>
                    <span className="obs-tally-dot live" />
                    <div className="obs-cam-fallback-title">Starting Camera…</div>
                    <div className="obs-cam-fallback-sub">
                      Opening 60fps framing preview (auto-releases cleanly before recording)
                    </div>
                  </>
                ) : (
                  <>
                    <div className="obs-cam-fallback-title">
                      {camPreviewFailed ? "Camera Preview Unavailable" : "Camera Preview Paused"}
                    </div>
                    <div className="obs-cam-fallback-sub">
                      {prefs.camera
                        ? `Device: ${prefs.camera}`
                        : "Select a camera in Sources below to preview"}
                    </div>
                    <button
                      type="button"
                      className="obs-retry-btn"
                      onClick={() => void startCamPreview(prefs.camera)}
                    >
                      {camPreviewFailed ? "Retry Camera" : "Enable Preview"}
                    </button>
                  </>
                )}
              </div>
            )}
          </div>

          {/* TikTok 9:16 Safe Zone Framing Guide (Webcam-only mode, ON by default) */}
          {!screenOn && camOn && showGuide && !recording && (
            <div className="obs-guide-overlay" aria-hidden="true">
              <div className="obs-guide-wing" />
              <div className="obs-guide-safe">
                <div className="obs-guide-thirds" />
                <span className="obs-guide-corner tl" />
                <span className="obs-guide-corner tr" />
                <span className="obs-guide-corner bl" />
                <span className="obs-guide-corner br" />
                <div className="obs-guide-pill">Vertical crop</div>
              </div>
              <div className="obs-guide-wing" />
            </div>
          )}
        </div>

        {/* Countdown Overlay (3, 2, 1) */}
        {countdown > 0 && (
          <div className="obs-countdown-overlay">
            <div key={countdown} className="obs-countdown-num">
              {countdown}
            </div>
            <div className="obs-countdown-label">Starting Native Capture</div>
          </div>
        )}

        {/* Non-Intrusive Error Toast inside Monitor */}
        {errorMsg && (
          <div className="obs-error-toast" role="alert">
            <span>{errorMsg}</span>
            <button
              type="button"
              className="obs-error-close"
              onClick={() => setErrorMsg("")}
              aria-label="Dismiss error"
            >
              ×
            </button>
          </div>
        )}
      </div>

      {/* ====================================================================
          BOTTOM (~34% HEIGHT, ~198px): OBS 3-COLUMN STUDIO DOCK
         ==================================================================== */}
      <div className="obs-dock-console">
        {/* DOCK 1 — SOURCES (Camtasia Simplicity!) */}
        <section className="obs-dock-panel" aria-label="Capture Sources">
          <div className="obs-dock-header">
            <span className="obs-dock-title">Sources</span>
            <button
              type="button"
              className="obs-dock-icon-btn"
              disabled={controlsLocked || scanning}
              onClick={() => void handleRescanDevices()}
              title="Re-scan Windows DirectShow cameras & microphones"
            >
              {scanning ? "Scanning…" : "Refresh devices"}
            </button>
          </div>

          <div className="obs-dock-body obs-sources-body">
            {/* Row 1: Screen Capture */}
            <div className={`obs-source-row ${screenOn ? "is-active" : ""}`}>
              <div className="obs-source-head">
                <div className="obs-source-label-group">
                  <div className="obs-source-icon" aria-hidden="true">
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                      <rect x="2" y="3" width="20" height="14" rx="2" />
                      <line x1="8" y1="21" x2="16" y2="21" />
                      <line x1="12" y1="17" x2="12" y2="21" />
                    </svg>
                  </div>
                  <div className="obs-source-meta">
                    <span className="obs-source-name">Screen</span>
                    <span className="obs-source-badge">
                      {screenOn ? "Main display" : "Off"}
                    </span>
                  </div>
                </div>

                <button
                  type="button"
                  role="switch"
                  aria-checked={screenOn}
                  aria-label="Toggle Screen Capture"
                  className={`obs-switch ${screenOn ? "is-on" : ""}`}
                  disabled={controlsLocked}
                  title={
                    screenOn
                      ? camOn
                        ? "Turn Screen Capture Off (Webcam Only)"
                        : "Turn Screen Capture Off (Voice Only)"
                      : "Turn Screen Capture On"
                  }
                  onClick={handleToggleScreen}
                >
                  <span className="obs-switch-thumb" />
                </button>
              </div>
            </div>

            {/* Row 2: Webcam + Device Picker + Compact PiP Corner */}
            <div className={`obs-source-row ${camOn ? "is-active" : ""}`}>
              <div className="obs-source-head">
                <div className="obs-source-label-group">
                  <div className="obs-source-icon" aria-hidden="true">
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                      <path d="m22 8-6 4 6 4V8Z" />
                      <rect x="2" y="6" width="14" height="12" rx="2" />
                    </svg>
                  </div>
                  <div className="obs-source-meta">
                    <span className="obs-source-name">Camera</span>
                    <span className="obs-source-badge">
                      {camOn ? (screenOn ? `Corner bubble · ${pipShortLabel}` : "Full frame") : "Off"}
                    </span>
                  </div>
                </div>

                <button
                  type="button"
                  role="switch"
                  aria-checked={camOn}
                  aria-label="Toggle Webcam"
                  className={`obs-switch ${camOn ? "is-on" : ""}`}
                  disabled={controlsLocked}
                  title={
                    camOn
                      ? screenOn
                        ? "Turn Webcam Off (Screen Only)"
                        : "Turn Webcam Off (Voice Only)"
                      : "Turn Webcam On"
                  }
                  onClick={handleToggleWebcam}
                >
                  <span className="obs-switch-thumb" />
                </button>
              </div>

              <div className={`obs-source-controls ${!camOn ? "is-dim" : ""}`}>
                <select
                  className="obs-select"
                  value={prefs.camera}
                  disabled={controlsLocked || !camOn}
                  onChange={(e) => handleCameraChange(e.target.value)}
                  aria-label="Webcam Device"
                >
                  <option value="">No Camera Selected</option>
                  {devices.cameras.map((c) => (
                    <option key={c} value={c}>
                      {c}
                    </option>
                  ))}
                </select>

                {screenOn && camOn && (
                  <div className="obs-pip-picker" role="group" aria-label="PiP Corner">
                    {PIP_CORNERS.map((corner) => (
                      <button
                        key={corner.id}
                        type="button"
                        className={`obs-pip-btn ${activeCorner === corner.id ? "active" : ""}`}
                        disabled={controlsLocked}
                        title={`Place webcam in ${corner.label}`}
                        onClick={() =>
                          void persistPrefs({ ...prefs, bubble_corner: corner.id })
                        }
                      >
                        {corner.short}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>
        </section>

        {/* DOCK 2 — AUDIO MIXER (OBS Studio Precision!) */}
        <AudioMixer
          microphones={devices.microphones}
          selectedMic={prefs.microphone}
          volume={prefs.mic_volume ?? 1.0}
          muted={prefs.mic_muted ?? false}
          disabled={controlsLocked}
          onChangeMic={(m) => void persistPrefs({ ...prefs, microphone: m })}
          onChangeVolume={(v) => void persistPrefs({ ...prefs, mic_volume: v })}
          onToggleMute={() => void persistPrefs({ ...prefs, mic_muted: !prefs.mic_muted })}
          onLevelFrame={isVoiceOnly ? handleVoiceLevelFrame : undefined}
        />

        {/* DOCK 3 — CONTROLS (OBS Broadcast Right Dock!) */}
        <section className="obs-dock-panel" aria-label="Recording Controls">
          <div className="obs-dock-header">
            <span className="obs-dock-title">Controls</span>
            <span className="obs-hotkey-chip">Ctrl+Shift+R</span>
          </div>

          <div className="obs-dock-body">
            {!recording ? (
              <button
                type="button"
                className="obs-rec-cta"
                disabled={countdown > 0 || !projectName}
                onClick={() => void handleStartNative()}
                title="Start Native Recording (Ctrl+Shift+R)"
              >
                <span className="obs-rec-cta-main">
                  <span>●</span>
                  <span>
                    {countdown > 0 ? `Starting in ${countdown}…` : "Start Recording"}
                  </span>
                </span>
                <span className="obs-rec-cta-sub">
                  {isVoiceOnly ? "Voice only · WAV" : `${modeLabel} · ${prefs.fps} fps`}
                </span>
              </button>
            ) : (
              <button
                type="button"
                className="obs-rec-cta is-recording"
                disabled={stopping}
                onClick={() => void handleStopNative()}
                title="Stop & Save Recording (Ctrl+Shift+R)"
              >
                <span className="obs-rec-cta-main">
                  <span>■</span>
                  <span>
                    {stopping
                      ? isVoiceOnly
                        ? "Finalizing WAV…"
                        : "Finalizing MP4…"
                      : "Stop & Save"}
                  </span>
                </span>
                <span className="obs-rec-cta-sub">
                  {formatTimer(elapsedSec)} · Ctrl+Shift+R
                </span>
              </button>
            )}

            <div className="obs-ctrl-grid">
              <button
                type="button"
                className={`obs-ctrl-btn ${countdownEnabled ? "is-active" : ""}`}
                disabled={recording || countdown > 0}
                onClick={toggleCountdownEnabled}
                title="Toggle 3-second pre-roll countdown"
              >
                <span className="obs-ctrl-dot" />
                3-second countdown
              </button>

              <button
                type="button"
                className="obs-ctrl-btn"
                onClick={onPopOutPrompter}
                title="Open floating eye-line teleprompter window"
              >
                Teleprompter
              </button>
            </div>

            <div className="obs-ctrl-footer">
              <span>{isVoiceOnly ? "48 kHz WAV" : "H.264 MP4"}</span>
              <span className="obs-ctrl-footer-status">
                {projectName || "No project"}
              </span>
            </div>
          </div>
        </section>
      </div>
    </div>
  );
};
