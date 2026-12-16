import React, { useEffect, useMemo, useRef, useState } from "react";

const API = "http://127.0.0.1:4747";

/** Encode mono Float32 PCM samples (resampled to 16kHz) into a base64 WAV string for local Parakeet ASR. */
function encodeWav16kBase64(chunks: Float32Array[], inputSampleRate: number): string {
  const totalIn = chunks.reduce((acc, c) => acc + c.length, 0);
  if (totalIn === 0 || !Number.isFinite(inputSampleRate) || inputSampleRate <= 0) {
    return "";
  }
  const ratio = inputSampleRate / 16000;
  const outLen = Math.max(1, Math.floor(totalIn / ratio));
  const merged = new Float32Array(totalIn);
  let off = 0;
  for (const c of chunks) {
    merged.set(c, off);
    off += c.length;
  }

  const buffer = new ArrayBuffer(44 + outLen * 2);
  const view = new DataView(buffer);
  const writeStr = (offset: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(offset + i, s.charCodeAt(i));
  };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + outLen * 2, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, 16000, true);
  view.setUint32(28, 32000, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, outLen * 2, true);

  let idx = 44;
  for (let i = 0; i < outLen; i++) {
    const srcIdx = Math.min(totalIn - 1, Math.floor(i * ratio));
    const s = Math.max(-1, Math.min(1, merged[srcIdx]));
    view.setInt16(idx, s < 0 ? s * 0x8000 : s * 0x7fff, true);
    idx += 2;
  }

  const bytes = new Uint8Array(buffer);
  const CHUNK = 0x2000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += CHUNK) {
    parts.push(String.fromCharCode(...bytes.subarray(i, Math.min(i + CHUNK, bytes.length))));
  }
  return btoa(parts.join(""));
}

interface ParsedLine {
  kind: "cue" | "spoken";
  text: string;
}

/**
 * Strip markdown noise and separate [CUE] / // comment lines from spoken lines
 * so Voice Follow ONLY tracks real spoken words!
 */
function parseScriptLines(raw: string): ParsedLine[] {
  const out: ParsedLine[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed === "---") continue;
    if (trimmed.startsWith("//") || trimmed.startsWith("#")) {
      const label = trimmed.replace(/^(#|\/\/)+\s*/, "").trim();
      if (label) out.push({ kind: "cue", text: label });
      continue;
    }
    if (trimmed.startsWith("[") && trimmed.endsWith("]")) {
      out.push({ kind: "cue", text: trimmed.slice(1, -1).trim() });
      continue;
    }
    const clean = trimmed.replace(/^>\s*/, "").replace(/[*_`]/g, "").trim();
    if (clean) out.push({ kind: "spoken", text: clean });
  }
  return out;
}

/**
 * True native OS floating Eye-Line Teleprompter window (`prompter.html`).
 * Uses 100% LOCAL NVIDIA Parakeet (`/api/prompter/transcribe-chunk`) for real-time Voice Follow
 * so it works reliably offline inside Windows WebView2 (no broken Google SpeechRecognition!).
 */
export const FloatingPrompter: React.FC = () => {
  const params = new URLSearchParams(window.location.search);
  const [project, setProject] = useState(params.get("project") || "");
  const [rawScript, setRawScript] = useState("");
  const [editing, setEditing] = useState(false);
  const [mode, setMode] = useState<"voice" | "wpm">("voice");
  const [scrolling, setScrolling] = useState(false);
  const [listening, setListening] = useState(false);
  const [loadingAsr, setLoadingAsr] = useState(false);
  const [heardText, setHeardText] = useState("");
  const [cursor, setCursor] = useState(0);
  const [wpm, setWpm] = useState(140);
  const [fontSize, setFontSize] = useState(20);

  const boxRef = useRef<HTMLDivElement>(null);
  const micBarRef = useRef<HTMLDivElement>(null);
  const activeRef = useRef<HTMLSpanElement | null>(null);
  const cursorRef = useRef(0);

  const streamRef = useRef<MediaStream | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const procRef = useRef<ScriptProcessorNode | null>(null);
  const gainRef = useRef<GainNode | null>(null);
  const pcmBufRef = useRef<Float32Array[]>([]);
  const flushTimerRef = useRef<number>(0);
  const inFlightRef = useRef(false);
  const mountedRef = useRef(true);
  const voiceReqIdRef = useRef(0);
  const editingRef = useRef(false);
  const projectRef = useRef(project);
  const rawScriptRef = useRef(rawScript);
  const saveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    cursorRef.current = cursor;
  }, [cursor]);
  useEffect(() => {
    editingRef.current = editing;
  }, [editing]);
  useEffect(() => {
    projectRef.current = project;
  }, [project]);
  useEffect(() => {
    rawScriptRef.current = rawScript;
  }, [rawScript]);

  const flushScriptSave = async (val = rawScriptRef.current, proj = projectRef.current) => {
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    if (!proj) return;
    await fetch(`${API}/api/projects/${encodeURIComponent(proj)}/script`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ content: val }),
    }).catch(() => {});
  };

  useEffect(() => {
    mountedRef.current = true;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const invoke = (window as any).__TAURI__?.core?.invoke;
    if (invoke) {
      invoke("get_prompter_project")
        .then((p: string) => { if (p && mountedRef.current) setProject(p); })
        .catch(() => {});
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        // First Escape exits script editor cleanly instead of closing the whole prompter window
        if (editingRef.current) {
          e.preventDefault();
          void flushScriptSave();
          setEditing(false);
          return;
        }
        void handleClose();
      }
    };
    const onResize = () => {
      if (activeRef.current) {
        activeRef.current.scrollIntoView({ behavior: "auto", block: "center" });
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("resize", onResize);
    return () => {
      mountedRef.current = false;
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onResize);
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (!project) return;
    fetch(`${API}/api/projects/${encodeURIComponent(project)}/script`)
      .then((r) => r.json())
      .then((d) => {
        if (mountedRef.current) setRawScript(d.content || "");
      })
      .catch(() => {});
  }, [project]);

  const parsedLines = useMemo(() => parseScriptLines(rawScript), [rawScript]);

  // Flatten spoken words + build O(1) lookup map for smooth cursor tracking
  const { spokenWords, spokenIndexMap } = useMemo(() => {
    const list: Array<{ lineIdx: number; wordIdx: number; norm: string }> = [];
    const indexMap = new Map<string, number>();
    parsedLines.forEach((line, li) => {
      if (line.kind !== "spoken") return;
      line.text.split(/\s+/).forEach((w, wi) => {
        const norm = w.toLowerCase().replace(/[^a-z0-9]/g, "");
        if (norm) {
          indexMap.set(`${li}:${wi}`, list.length);
          list.push({ lineIdx: li, wordIdx: wi, norm });
        }
      });
    });
    return { spokenWords: list, spokenIndexMap: indexMap };
  }, [parsedLines]);

  useEffect(() => {
    if (spokenWords.length === 0) {
      if (cursor !== 0) setCursor(0);
    } else if (cursor >= spokenWords.length) {
      setCursor(spokenWords.length - 1);
    }
  }, [spokenWords.length, cursor]);

  const spokenWordsRef = useRef(spokenWords);
  useEffect(() => {
    spokenWordsRef.current = spokenWords;
  }, [spokenWords]);

  useEffect(() => {
    if (mode === "voice" && activeRef.current) {
      activeRef.current.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }, [cursor, mode]);

  useEffect(() => {
    if (!scrolling || mode !== "wpm") return;
    let raf = 0;
    let last = performance.now();
    const tick = (now: number) => {
      const dt = (now - last) / 1000;
      last = now;
      if (boxRef.current) boxRef.current.scrollTop += wpm * 0.28 * dt;
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [scrolling, mode, wpm]);

  const stopVoice = () => {
    voiceReqIdRef.current += 1;
    window.clearInterval(flushTimerRef.current);
    flushTimerRef.current = 0;
    if (procRef.current) {
      procRef.current.onaudioprocess = null;
      procRef.current.disconnect();
      procRef.current = null;
    }
    gainRef.current?.disconnect();
    gainRef.current = null;
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
    audioCtxRef.current?.close().catch(() => {});
    audioCtxRef.current = null;
    pcmBufRef.current = [];
    if (micBarRef.current) micBarRef.current.style.width = "0%";
    if (mountedRef.current) {
      setListening(false);
      setLoadingAsr(false);
    }
  };

  const advanceCursorWithText = (heard: string) => {
    const words = heard
      .toLowerCase()
      .split(/\s+/)
      .map((w) => w.replace(/[^a-z0-9]/g, ""))
      .filter((w) => w.length >= 2);
    const scriptW = spokenWordsRef.current;
    if (!words.length || !scriptW.length) return;

    const cur = cursorRef.current;
    const end = Math.min(scriptW.length - 1, cur + 28);
    let best = cur;
    for (const hw of words) {
      for (let idx = cur; idx <= end; idx++) {
        const target = scriptW[idx].norm;
        if (target === hw || (hw.length >= 4 && target.startsWith(hw.slice(0, 4)))) {
          if (idx >= best) best = Math.min(scriptW.length - 1, idx + 1);
          break;
        }
      }
    }
    if (best > cur) setCursor(best);
  };

  const startLocalParakeetVoice = async () => {
    stopVoice();
    const reqId = ++voiceReqIdRef.current;
    setHeardText("Starting local Parakeet mic listener...");
    setLoadingAsr(true);
    try {
      // Match the exact microphone saved in Cutroom's Audio Mixer (`cutroom_devices.json`)!
      let deviceId: string | undefined;
      let micLabel = "Default Mic";
      try {
        const recInfo = await fetch(`${API}/api/recorder/devices`).then((r) => r.json());
        const savedMic = String(recInfo?.prefs?.microphone ?? "").trim();
        if (savedMic && navigator.mediaDevices?.enumerateDevices) {
          const devs = await navigator.mediaDevices.enumerateDevices();
          const needle = savedMic.toLowerCase();
          const hit = devs.find(
            (d) =>
              d.kind === "audioinput" &&
              (d.label.toLowerCase().includes(needle) || needle.includes(d.label.toLowerCase()))
          );
          if (hit) {
            deviceId = hit.deviceId;
            micLabel = savedMic;
          }
        }
      } catch {
        // Fallback to default mic
      }

      if (!mountedRef.current || voiceReqIdRef.current !== reqId) return;

      const stream = await navigator.mediaDevices.getUserMedia({
        audio: deviceId
          ? { deviceId: { exact: deviceId }, echoCancellation: true, noiseSuppression: true }
          : { echoCancellation: true, noiseSuppression: true },
        video: false,
      });

      // Immediately release mic if prompter closed or voice listener restarted while awaiting permission
      if (!mountedRef.current || voiceReqIdRef.current !== reqId) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }

      streamRef.current = stream;

      const ctx = new AudioContext();
      audioCtxRef.current = ctx;
      const src = ctx.createMediaStreamSource(stream);
      const proc = ctx.createScriptProcessor(4096, 1, 1);
      procRef.current = proc;
      // Route through zero-gain node so WebView2 never feeds mic audio back to speakers
      const zeroGain = ctx.createGain();
      zeroGain.gain.value = 0;
      gainRef.current = zeroGain;

      const MAX_BUFFERED_CHUNKS = 75; // ~6.4s cap at 48kHz to avoid unbounded growth during ASR warmup
      proc.onaudioprocess = (ev) => {
        const input = ev.inputBuffer.getChannelData(0);
        // Copy chunk into bounded ring buffer
        pcmBufRef.current.push(new Float32Array(input));
        if (pcmBufRef.current.length > MAX_BUFFERED_CHUNKS) {
          pcmBufRef.current.splice(0, pcmBufRef.current.length - MAX_BUFFERED_CHUNKS);
        }
        // Update live mic level bar (direct DOM, zero re-renders)
        let sum = 0;
        for (let i = 0; i < input.length; i++) sum += input[i] * input[i];
        const rms = Math.sqrt(sum / input.length);
        const pct = Math.min(100, Math.round(rms * 450));
        if (micBarRef.current) micBarRef.current.style.width = `${pct}%`;
      };

      src.connect(proc);
      proc.connect(zeroGain);
      zeroGain.connect(ctx.destination);
      setListening(true);
      setHeardText(`Listening on ${micLabel}...`);

      // Every 1.4s, if voice energy > silence threshold, transcribe locally via warm Parakeet worker
      flushTimerRef.current = window.setInterval(async () => {
        if (!mountedRef.current || voiceReqIdRef.current !== reqId) return;
        if (inFlightRef.current || pcmBufRef.current.length === 0) return;
        const chunks = pcmBufRef.current.splice(0, pcmBufRef.current.length);
        // Check if chunk actually contains speech (skip pure silence)
        let peak = 0;
        for (const c of chunks) {
          for (let i = 0; i < c.length; i += 8) {
            const a = Math.abs(c[i]);
            if (a > peak) peak = a;
          }
        }
        if (peak < 0.015) return;

        const wavB64 = encodeWav16kBase64(chunks, ctx.sampleRate);
        if (!wavB64) return;

        inFlightRef.current = true;
        try {
          const res = await fetch(`${API}/api/prompter/transcribe-chunk`, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ wav_base64: wavB64 }),
          });
          const data = await res.json();
          if (!mountedRef.current || voiceReqIdRef.current !== reqId) return;
          setLoadingAsr(false);
          if (data.ok && data.text) {
            setHeardText(`Heard: "${data.text}"`);
            advanceCursorWithText(data.text);
          } else if (data.error) {
            setHeardText(`ASR: ${data.error}`);
          }
        } catch (err) {
          if (mountedRef.current && voiceReqIdRef.current === reqId) {
            setLoadingAsr(false);
            setHeardText(`ASR error: ${err instanceof Error ? err.message : String(err)}`);
          }
        } finally {
          inFlightRef.current = false;
        }
      }, 1400);
    } catch (err) {
      if (mountedRef.current && voiceReqIdRef.current === reqId) {
        setLoadingAsr(false);
        setHeardText(`Mic error: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
  };

  useEffect(() => () => stopVoice(), []);

  const handleSaveScript = (val: string) => {
    setRawScript(val);
    rawScriptRef.current = val;
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
    }
    saveTimerRef.current = window.setTimeout(() => {
      void flushScriptSave(val, projectRef.current);
    }, 350);
  };

  const handleClose = async () => {
    stopVoice();
    await flushScriptSave();
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const invoke = (window as any).__TAURI__?.core?.invoke;
    if (invoke) {
      await invoke("close_prompter_window").catch(() => window.close());
    } else {
      window.close();
    }
  };

  const activeWord = spokenWords[cursor];

  return (
    <div
      style={{
        height: "100vh",
        width: "100vw",
        background: "#0b0e15",
        border: "1px solid rgba(110, 231, 183, 0.45)",
        padding: "8px 12px",
        display: "flex",
        flexDirection: "column",
        gap: 6,
        color: "#F8FAFC",
      }}
    >
      {/* Top Drag Bar + Live Mic Indicator */}
      <div data-tauri-drag-region className="row" style={{ fontSize: 11, cursor: "grab", userSelect: "none" }}>
        <div className="gap-sm" data-tauri-drag-region>
          <span style={{ color: "#6EE7B7", fontWeight: 700 }}>▲ Eye-Line</span>
          <div style={{ width: 42, height: 5, borderRadius: 99, background: "#1e293b", overflow: "hidden" }} title="Live mic input">
            <div ref={micBarRef} style={{ width: "0%", height: "100%", background: "#6EE7B7", transition: "width 50ms linear" }} />
          </div>
        </div>
        <div className="gap-sm">
          <button
            style={{ padding: "2px 8px", fontSize: 11 }}
            className={listening || scrolling ? "primary" : ""}
            onClick={() => {
              if (mode === "voice") {
                if (listening) stopVoice();
                else startLocalParakeetVoice();
              } else {
                setScrolling((v) => !v);
              }
            }}
          >
            {mode === "voice" ? (listening ? "Stop Mic" : "Listen (Local)") : scrolling ? "Pause" : "Scroll"}
          </button>
          <button
            style={{ padding: "2px 7px", fontSize: 11 }}
            onClick={() => {
              const next = mode === "voice" ? "wpm" : "voice";
              setMode(next);
              if (next === "wpm") stopVoice();
              else setScrolling(false);
            }}
          >
            {mode === "voice" ? "WPM" : "Voice"}
          </button>
          <button style={{ padding: "2px 6px", fontSize: 11 }} onClick={() => setFontSize((s) => (s >= 26 ? 16 : s + 2))}>
            A+
          </button>
          <button
            style={{ padding: "2px 7px", fontSize: 11 }}
            onClick={() => {
              setCursor(0);
              if (boxRef.current) boxRef.current.scrollTop = 0;
            }}
          >
            ↺
          </button>
          <button
            style={{ padding: "2px 7px", fontSize: 11 }}
            onClick={() => {
              if (editing) void flushScriptSave();
              setEditing((v) => !v);
            }}
          >
            {editing ? "Done" : "Edit"}
          </button>
          <button style={{ padding: "2px 8px", fontSize: 11, color: "#f87171" }} onClick={handleClose} title="Close (Esc)">
            ×
          </button>
        </div>
      </div>

      {/* Script Body (Clean spoken lines + subtle non-spoken [CUE] badges) */}
      {editing ? (
        <textarea
          autoFocus
          style={{ flex: 1, width: "100%", fontSize: 13, lineHeight: 1.45, resize: "none" }}
          value={rawScript}
          onChange={(e) => handleSaveScript(e.target.value)}
          onBlur={() => void flushScriptSave()}
          placeholder={"[HOOK]\nYour spoken line here...\n\n[STORY]\nYour next bullet here..."}
        />
      ) : (
        <div
          ref={boxRef}
          style={{
            flex: 1,
            overflowY: "auto",
            fontSize,
            lineHeight: 1.48,
            display: "flex",
            flexDirection: "column",
            gap: 8,
            paddingRight: 4,
          }}
        >
          {parsedLines.length === 0 ? (
            <div className="muted" style={{ fontSize: 13 }}>Click <strong>Edit</strong> to type your script. Use <code>[HOOK]</code> or <code>// note</code> for non-spoken cues.</div>
          ) : (
            parsedLines.map((line, li) => {
              if (line.kind === "cue") {
                return (
                  <div
                    key={li}
                    style={{
                      fontSize: 10,
                      textTransform: "uppercase",
                      letterSpacing: "0.08em",
                      color: "#60a5fa",
                      fontWeight: 700,
                      marginTop: 2,
                    }}
                  >
                    {line.text}
                  </div>
                );
              }
              const words = line.text.split(/\s+/);
              return (
                <div key={li}>
                  {words.map((w, wi) => {
                    const flatIdx = spokenIndexMap.get(`${li}:${wi}`) ?? -1;
                    const isSpoken = mode === "voice" && flatIdx >= 0 && flatIdx < cursor;
                    const isCurrent = mode === "voice" && activeWord?.lineIdx === li && activeWord?.wordIdx === wi;
                    return (
                      <span
                        key={wi}
                        ref={isCurrent ? activeRef : undefined}
                        onClick={() => { if (flatIdx >= 0) setCursor(flatIdx); }}
                        style={{
                          cursor: "pointer",
                          opacity: isSpoken ? 0.35 : 1,
                          color: isCurrent ? "#6EE7B7" : "#F8FAFC",
                          background: isCurrent ? "rgba(110,231,183,0.22)" : "transparent",
                          borderRadius: 4,
                          padding: isCurrent ? "0 3px" : 0,
                          marginRight: 5,
                          display: "inline-block",
                        }}
                      >
                        {w}
                      </span>
                    );
                  })}
                </div>
              );
            })
          )}
        </div>
      )}

      {/* Footer Status: Shows live heard speech from local Parakeet OR WPM slider */}
      <div className="row" style={{ fontSize: 10, color: "#94a3b8", borderTop: "1px solid #1f293b", paddingTop: 4 }}>
        <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", maxWidth: "75%" }}>
          {loadingAsr
            ? "Warming up local Parakeet ASR (first run downloads model)..."
            : heardText || "Press Listen (Local) — tracks your speech 100% offline"}
        </span>
        {mode === "wpm" ? (
          <input type="range" min={80} max={220} value={wpm} onChange={(e) => setWpm(Number(e.target.value))} style={{ width: 65, padding: 0 }} />
        ) : (
          <span>Esc to close</span>
        )}
      </div>
    </div>
  );
};
