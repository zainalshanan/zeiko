import React, { useEffect, useRef, useState } from "react";

interface AudioMixerProps {
  microphones: string[];
  selectedMic: string;
  volume: number; // 0.0..2.0
  muted: boolean;
  disabled?: boolean;
  onChangeMic: (mic: string) => void;
  onChangeVolume: (vol: number) => void;
  onToggleMute: () => void;
  onLevelFrame?: (levelPct: number, bands: number[]) => void;
}

const DB_FLOOR = -48;

function dbToPct(db: number): number {
  const clamped = Math.max(DB_FLOOR, Math.min(0, db));
  return ((clamped - DB_FLOOR) / -DB_FLOOR) * 100;
}

/**
 * OBS-Style Live Audio Mixer (Dock 2):
 * - Real-time 60fps stereo-style segmented green -> amber -> red dB VU meter + peak-hold ticks
 *   (direct DOM refs, zero React stutter)
 * - Gain fader (0% - 200%) & instant Mute toggle wired straight to FFmpeg's `volume` filter
 */
export const AudioMixer: React.FC<AudioMixerProps> = ({
  microphones,
  selectedMic,
  volume,
  muted,
  disabled,
  onChangeMic,
  onChangeVolume,
  onToggleMute,
  onLevelFrame,
}) => {
  const [monitoring, setMonitoring] = useState(false);
  const [meterError, setMeterError] = useState("");

  const fillLRef = useRef<HTMLDivElement>(null);
  const fillRRef = useRef<HTMLDivElement>(null);
  const peakLRef = useRef<HTMLDivElement>(null);
  const peakRRef = useRef<HTMLDivElement>(null);
  const dbLabelRef = useRef<HTMLSpanElement>(null);
  const onLevelFrameRef = useRef(onLevelFrame);

  useEffect(() => {
    onLevelFrameRef.current = onLevelFrame;
  }, [onLevelFrame]);

  const streamRef = useRef<MediaStream | null>(null);
  const ctxRef = useRef<AudioContext | null>(null);
  const rafRef = useRef<number>(0);
  const peakLValRef = useRef<number>(0);
  const peakRValRef = useRef<number>(0);
  const volRef = useRef(volume);
  const mutedRef = useRef(muted);
  const mountedRef = useRef(true);
  const meterReqIdRef = useRef(0);

  useEffect(() => {
    volRef.current = volume;
    mutedRef.current = muted;
  }, [volume, muted]);

  const resetMeterVisuals = () => {
    peakLValRef.current = 0;
    peakRValRef.current = 0;
    if (fillLRef.current) fillLRef.current.style.width = "0%";
    if (fillRRef.current) fillRRef.current.style.width = "0%";
    if (peakLRef.current) {
      peakLRef.current.style.left = "0%";
      peakLRef.current.style.opacity = "0";
    }
    if (peakRRef.current) {
      peakRRef.current.style.left = "0%";
      peakRRef.current.style.opacity = "0";
    }
    if (dbLabelRef.current) {
      dbLabelRef.current.textContent = "-∞ dB";
      dbLabelRef.current.style.color = "#64748b";
    }
    onLevelFrameRef.current?.(0, []);
  };

  const stopMeter = () => {
    meterReqIdRef.current += 1;
    cancelAnimationFrame(rafRef.current);
    rafRef.current = 0;
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
    ctxRef.current?.close().catch(() => {});
    ctxRef.current = null;
    resetMeterVisuals();
    if (mountedRef.current) setMonitoring(false);
  };

  const startMeter = async () => {
    stopMeter();
    const reqId = ++meterReqIdRef.current;
    if (mountedRef.current) setMeterError("");
    if (!navigator.mediaDevices?.getUserMedia) {
      if (mountedRef.current) setMeterError("Mic meter unavailable");
      return;
    }

    try {
      // Match the selected Windows mic name to browser audioinput deviceId when available
      let deviceId: string | undefined;
      if (selectedMic && navigator.mediaDevices.enumerateDevices) {
        try {
          const devs = await navigator.mediaDevices.enumerateDevices();
          if (!mountedRef.current || meterReqIdRef.current !== reqId) return;
          const needle = selectedMic.trim().toLowerCase();
          const hit = devs.find(
            (d) =>
              d.kind === "audioinput" &&
              d.label &&
              (d.label.toLowerCase().includes(needle) || needle.includes(d.label.toLowerCase()))
          );
          if (hit) deviceId = hit.deviceId;
        } catch {
          // Ignore enumeration failure and fall back to default input
        }
      }

      let stream: MediaStream;
      try {
        stream = await navigator.mediaDevices.getUserMedia({
          audio: deviceId
            ? {
                deviceId: { ideal: deviceId },
                echoCancellation: false,
                noiseSuppression: false,
                autoGainControl: false,
              }
            : {
                echoCancellation: false,
                noiseSuppression: false,
                autoGainControl: false,
              },
          video: false,
        });
      } catch {
        stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
      }

      // Immediately release stream if component unmounted or a newer meter start occurred while awaiting mic
      if (!mountedRef.current || meterReqIdRef.current !== reqId) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }

      streamRef.current = stream;

      const ctx = new AudioContext();
      ctxRef.current = ctx;
      const src = ctx.createMediaStreamSource(stream);
      const splitter = ctx.createChannelSplitter(2);
      const analyserL = ctx.createAnalyser();
      const analyserR = ctx.createAnalyser();
      analyserL.fftSize = 1024;
      analyserR.fftSize = 1024;
      src.connect(splitter);
      splitter.connect(analyserL, 0);
      splitter.connect(analyserR, 1);

      const dataL = new Float32Array(analyserL.fftSize);
      const dataR = new Float32Array(analyserR.fftSize);
      const freqBuf = new Uint8Array(analyserL.frequencyBinCount);
      const bandsOut = new Array<number>(16).fill(0);
      setMonitoring(true);

      const calcRms = (buf: Float32Array) => {
        let sumSq = 0;
        let maxAbs = 0;
        for (let i = 0; i < buf.length; i++) {
          const v = buf[i];
          sumSq += v * v;
          const a = v < 0 ? -v : v;
          if (a > maxAbs) maxAbs = a;
        }
        return { rms: Math.sqrt(sumSq / buf.length), maxAbs };
      };

      const loop = () => {
        if (!mountedRef.current || !ctxRef.current || meterReqIdRef.current !== reqId) return;

        analyserL.getFloatTimeDomainData(dataL);
        analyserR.getFloatTimeDomainData(dataR);

        const gain = mutedRef.current ? 0 : volRef.current;
        const left = calcRms(dataL);
        const right = calcRms(dataR);

        // Mono Windows USB mics produce silence on channel 1; mirror L cleanly for balanced stereo-style metering
        const rmsL = left.rms * gain;
        const rmsR = (right.maxAbs > 0.00001 ? right.rms : left.rms) * gain;

        const dbL = rmsL > 0.00001 ? Math.max(DB_FLOOR, Math.min(0, 20 * Math.log10(rmsL))) : DB_FLOOR;
        const dbR = rmsR > 0.00001 ? Math.max(DB_FLOOR, Math.min(0, 20 * Math.log10(rmsR))) : DB_FLOOR;
        const dbMax = Math.max(dbL, dbR);

        const pctL = dbToPct(dbL);
        const pctR = dbToPct(dbR);

        peakLValRef.current = Math.max(pctL, peakLValRef.current - 0.72);
        peakRValRef.current = Math.max(pctR, peakRValRef.current - 0.72);

        if (fillLRef.current) fillLRef.current.style.width = `${pctL.toFixed(1)}%`;
        if (fillRRef.current) fillRRef.current.style.width = `${pctR.toFixed(1)}%`;

        if (peakLRef.current) {
          peakLRef.current.style.left = `${Math.min(99, peakLValRef.current).toFixed(1)}%`;
          peakLRef.current.style.opacity = peakLValRef.current > 1.5 ? "1" : "0";
        }
        if (peakRRef.current) {
          peakRRef.current.style.left = `${Math.min(99, peakRValRef.current).toFixed(1)}%`;
          peakRRef.current.style.opacity = peakRValRef.current > 1.5 ? "1" : "0";
        }

        if (dbLabelRef.current) {
          if (mutedRef.current) {
            dbLabelRef.current.textContent = "MUTED";
            dbLabelRef.current.style.color = "#f87171";
          } else if (dbMax <= DB_FLOOR + 0.5) {
            dbLabelRef.current.textContent = "-∞ dB";
            dbLabelRef.current.style.color = "#64748b";
          } else {
            dbLabelRef.current.textContent = `${dbMax.toFixed(1)} dB`;
            dbLabelRef.current.style.color =
              dbMax > -4 ? "#f87171" : dbMax > -12 ? "#fbbf24" : "#6ee7b7";
          }
        }

        if (onLevelFrameRef.current) {
          analyserL.getByteFrequencyData(freqBuf);
          const effectivePct = mutedRef.current ? 0 : Math.max(pctL, pctR);
          const usableBins = Math.min(96, freqBuf.length);
          const stride = Math.max(1, Math.floor(usableBins / 16));
          for (let b = 0; b < 16; b++) {
            let acc = 0;
            for (let k = 0; k < stride; k++) {
              acc += freqBuf[Math.min(freqBuf.length - 1, b * stride + k)];
            }
            const raw = mutedRef.current ? 0 : (acc / (stride * 255)) * Math.min(1.6, volRef.current);
            bandsOut[b] = Math.max(0, Math.min(1, raw));
          }
          onLevelFrameRef.current(effectivePct, bandsOut);
        }

        rafRef.current = requestAnimationFrame(loop);
      };
      loop();
    } catch (e) {
      if (mountedRef.current && meterReqIdRef.current === reqId) {
        setMeterError(e instanceof Error ? e.message : "Mic access denied");
      }
    }
  };

  // Auto-start live OBS mic monitoring when selectedMic changes (and cleanly stop on unmount / None)
  useEffect(() => {
    mountedRef.current = true;
    if (selectedMic) {
      void startMeter();
    } else {
      stopMeter();
    }
    return () => {
      mountedRef.current = false;
      stopMeter();
    };
  }, [selectedMic]);

  const clampedVol = Math.max(0, Math.min(2, volume));
  const faderPct = (clampedVol / 2) * 100;
  const faderFillColor = muted ? "#ef4444" : clampedVol > 1.35 ? "#f59e0b" : "#34d399";

  return (
    <section className="obs-dock-panel" aria-label="Audio Mixer">
      <div className="obs-dock-header">
        <span className="obs-dock-title">Microphone</span>
        <div className="obs-mixer-status-row">
          <span ref={dbLabelRef} className="obs-db-readout">
            {muted ? "MUTED" : "-∞ dB"}
          </span>
          <button
            type="button"
            className={`obs-vu-toggle ${monitoring ? "live" : ""}`}
            onClick={() => (monitoring ? stopMeter() : void startMeter())}
            disabled={!selectedMic && !monitoring}
            title={monitoring ? "Pause live VU meter" : "Start live VU meter"}
          >
            <span className="obs-vu-dot" />
            {monitoring ? "Live" : "Idle"}
          </button>
        </div>
      </div>

      <div className="obs-dock-body">
        {/* Microphone Input Selector */}
        <div className="obs-mixer-mic-row">
          <div className="obs-mixer-mic-icon" aria-hidden="true">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
              <path d="M19 10v2a7 7 0 0 1-14 0v-2" />
              <line x1="12" y1="19" x2="12" y2="22" />
            </svg>
          </div>
          <select
            className="obs-select"
            value={selectedMic}
            disabled={disabled}
            onChange={(e) => onChangeMic(e.target.value)}
            aria-label="Microphone Input"
          >
            <option value="">No Microphone (Muted)</option>
            {microphones.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
        </div>

        {/* Real-Time 60fps Stereo-Style Segmented dB Level Bar */}
        <div className="obs-vu-section">
          <div className="obs-vu-stereo" aria-label="Live Microphone Level Meter">
            <div className="obs-vu-track">
              <div ref={fillLRef} className="obs-vu-fill" />
              <div className="obs-vu-segments" />
              <div ref={peakLRef} className="obs-vu-peak" />
            </div>
            <div className="obs-vu-track">
              <div ref={fillRRef} className="obs-vu-fill" />
              <div className="obs-vu-segments" />
              <div ref={peakRRef} className="obs-vu-peak" />
            </div>
          </div>

          <div className="obs-vu-scale" aria-hidden="true">
            <span className="obs-vu-tick tick-start">-48</span>
            <span className="obs-vu-tick" style={{ left: "50%" }}>-24</span>
            <span className="obs-vu-tick" style={{ left: "75%" }}>-12</span>
            <span className="obs-vu-tick" style={{ left: "87.5%" }}>-6</span>
            <span className="obs-vu-tick tick-end">0 dB</span>
          </div>
        </div>

        {/* Smooth Gain Fader (0–200%) + Instant Mute Button */}
        <div className="obs-fader-row">
          <button
            type="button"
            className={`obs-mute-btn ${muted ? "is-muted" : ""}`}
            onClick={onToggleMute}
            title={muted ? "Unmute Microphone" : "Mute Microphone"}
            aria-label={muted ? "Unmute Microphone" : "Mute Microphone"}
          >
            {muted ? "🔇" : "🔊"}
          </button>

          <div className="obs-fader-wrap">
            <div className="obs-fader-unity" title="100% Unity Gain" />
            <input
              type="range"
              className="obs-fader"
              min={0}
              max={2}
              step={0.05}
              value={clampedVol}
              onChange={(e) => onChangeVolume(Number(e.target.value))}
              aria-label="Microphone Gain"
              style={{
                background: `linear-gradient(90deg, ${faderFillColor} 0%, ${faderFillColor} ${faderPct}%, #1f2432 ${faderPct}%, #1f2432 100%)`,
              }}
            />
          </div>

          <span className={`obs-gain-pct ${muted ? "is-muted" : ""}`}>
            {muted ? "MUTE" : `${Math.round(clampedVol * 100)}%`}
          </span>
        </div>

        {meterError && (
          <div className="obs-mixer-err" title={meterError}>
            {meterError}
          </div>
        )}
      </div>
    </section>
  );
};
