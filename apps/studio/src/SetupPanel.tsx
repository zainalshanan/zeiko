import React, { useCallback, useEffect, useRef, useState } from "react";
import { Download, LogIn, RefreshCw, ShieldCheck, AlertTriangle } from "lucide-react";

export interface SetupComponent {
  id: string;
  label: string;
  why: string;
  required: boolean;
  ok: boolean;
  detail: string;
  installable: boolean;
  signed_in?: boolean | null;
  account_label?: string | null;
}

interface SetupJob {
  running: boolean;
  finished: boolean;
  ok: boolean;
  error?: string | null;
  log: string[];
}

interface SetupState {
  components: SetupComponent[];
  job: SetupJob;
  os: string;
  workspace: string;
}

/** AI director CLIs Cutroom can install. None is preferred; the user picks the plan they have. */
export const AGENT_IDS = ["claude", "agy", "codex"];

interface SetupPanelProps {
  apiBase: string;
  /** "tools" = FFmpeg/Node/browser/ASR, "agents" = AI director CLIs. */
  group?: "tools" | "agents" | "all";
  /** Called after an install finishes so the app can refresh agents and tools. */
  onChanged?: () => void | Promise<void>;
  /** Hide the "Install everything" call to action. */
  hideInstallAll?: boolean;
}

/** One-click installer for FFmpeg, Node, the headless browser, the transcription engine and the AI agents. */
export const SetupPanel: React.FC<SetupPanelProps> = ({ apiBase, group = "all", onChanged, hideInstallAll }) => {
  const [state, setState] = useState<SetupState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [showLog, setShowLog] = useState(false);
  const logRef = useRef<HTMLPreElement>(null);
  const wasRunning = useRef(false);

  const load = useCallback(async () => {
    try {
      const res = await fetch(`${apiBase}/api/setup`);
      if (!res.ok) throw new Error(await res.text());
      const next = (await res.json()) as SetupState;
      setState(next);
      setError(null);
      if (wasRunning.current && !next.job.running) {
        wasRunning.current = false;
        await onChanged?.();
      }
      if (next.job.running) wasRunning.current = true;
    } catch {
      setError("Can't reach the Cutroom engine yet.");
    }
  }, [apiBase, onChanged]);

  useEffect(() => {
    void load();
  }, [load]);

  const running = state?.job.running ?? false;
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => void load(), 1000);
    return () => window.clearInterval(t);
  }, [running, load]);

  useEffect(() => {
    if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight;
  }, [state?.job.log.length, showLog]);

  const install = async (components: string[]) => {
    setShowLog(true);
    try {
      const res = await fetch(`${apiBase}/api/setup/install`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ components }),
      });
      if (!res.ok && res.status !== 409) throw new Error(await res.text());
      wasRunning.current = true;
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Install failed to start.");
    }
  };

  const signIn = async (agent: string) => {
    try {
      const res = await fetch(`${apiBase}/api/setup/sign-in`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ agent }),
      });
      if (!res.ok) throw new Error(await res.text());
      // Automatically re-check auth when the user returns to Cutroom after completing browser/CLI login.
      const onFocus = () => {
        window.removeEventListener("focus", onFocus);
        void load();
        void onChanged?.();
      };
      window.addEventListener("focus", onFocus, { once: true });
    } catch (e) {
      setError(e instanceof Error ? e.message : "Couldn't open a terminal.");
    }
  };

  const recheck = async () => {
    setChecking(true);
    try {
      await load();
      await onChanged?.();
    } finally {
      setChecking(false);
    }
  };

  if (!state) {
    return <div className="callout">{error ?? "Checking your computer…"}</div>;
  }

  const showTools = group !== "agents";
  const comps = state.components.filter((c) =>
    group === "all" ? true : group === "agents" ? AGENT_IDS.includes(c.id) : !AGENT_IDS.includes(c.id)
  );
  const toolComps = comps.filter((c) => !AGENT_IDS.includes(c.id));
  const agentComps = comps.filter((c) => AGENT_IDS.includes(c.id));
  const missingRequired = comps.filter((c) => c.required && !c.ok);

  const row = (c: SetupComponent) => (
    <div key={c.id} className="list-row">
      <span className={`status-dot ${c.ok ? "ok" : running ? "busy" : c.required ? "warn" : "off"}`} />
      <div className="row-main">
        <div className="row-title">{c.label}</div>
        <div className="row-sub">
          {c.why}
          {c.ok && c.detail ? <> · <span style={{ color: "var(--text-3)" }}>{c.detail}</span></> : null}
        </div>
      </div>
      {c.ok ? (
        AGENT_IDS.includes(c.id) ? (
          c.signed_in === true ? (
            <span className="badge ok">Signed in</span>
          ) : (
            <button type="button" className="btn sm" onClick={() => void signIn(c.id)} title={`Opens a terminal to sign in to ${c.label}`}>
              <LogIn size={13} /> Sign in
            </button>
          )
        ) : (
          <span className="badge ok">Installed</span>
        )
      ) : c.installable ? (
        <button type="button" className="btn sm" disabled={running} onClick={() => void install([c.id])}>
          <Download size={13} /> Install
        </button>
      ) : (
        <span className="badge warn">Missing</span>
      )}
    </div>
  );
  const job = state.job;
  const lastLine = job.log.length ? job.log[job.log.length - 1] : "";

  return (
    <div className="setup-panel">
      {showTools &&
        (missingRequired.length === 0 ? (
          <div className="callout"><ShieldCheck size={14} color="var(--success)" /> Everything Cutroom needs is installed.</div>
        ) : (
          <div className="callout warn">
            <AlertTriangle size={14} />
            <span>
              {missingRequired.length} thing{missingRequired.length === 1 ? "" : "s"} to install. Cutroom downloads{" "}
              {missingRequired.length === 1 ? "it" : "them"} for you, with no admin password needed.
            </span>
          </div>
        ))}

      {toolComps.length > 0 && <div className="list-card">{toolComps.map(row)}</div>}

      {agentComps.length > 0 && (
        <>
          {group === "all" && (
            <div className="setup-subhead">
              <strong>AI director</strong>
              <span className="field-hint">Install whichever one you have a plan for, then sign in once.</span>
            </div>
          )}
          <div className="list-card">{agentComps.map(row)}</div>
        </>
      )}

      {(running || job.finished) && (
        <div className="setup-progress">
          <div className="setup-progress-head">
            {running ? (
              <><RefreshCw size={13} className="spin" /> <span className="setup-progress-line">{lastLine || "Starting…"}</span></>
            ) : job.ok ? (
              <><ShieldCheck size={13} color="var(--success)" /> <span>Installed.</span></>
            ) : (
              <><AlertTriangle size={13} color="var(--amber)" /> <span>{job.error ?? "Something didn't install."}</span></>
            )}
            <span className="spacer" />
            <button type="button" className="btn ghost sm" onClick={() => setShowLog((v) => !v)}>
              {showLog ? "Hide details" : "Show details"}
            </button>
          </div>
          {showLog && <pre ref={logRef} className="step-pre setup-log">{job.log.join("\n")}</pre>}
        </div>
      )}

      {error && <div className="callout warn"><AlertTriangle size={14} /> {error}</div>}

      <div className="setup-actions">
        {!hideInstallAll && missingRequired.length > 0 && (
          <button type="button" className="btn accent" disabled={running} onClick={() => void install([])}>
            <Download size={14} /> {running ? "Installing…" : "Install everything"}
          </button>
        )}
        <button type="button" className="btn" disabled={checking || running} onClick={() => void recheck()}>
          <RefreshCw size={14} className={checking ? "spin" : ""} /> Re-check
        </button>
      </div>
      {showTools && (
        <span className="field-hint">
          Downloads go into <code>{state.workspace}{state.os === "windows" ? "\\" : "/"}.runtime</code> and are used only by Cutroom.
        </span>
      )}
    </div>
  );
};

/** Wait for the running install or update; returns what went wrong, or null. */
async function waitForSetupJob(apiBase: string): Promise<string | null> {
  for (;;) {
    await new Promise((r) => window.setTimeout(r, 1200));
    const s = (await (await fetch(`${apiBase}/api/setup`)).json()) as SetupState;
    if (!s.job.running) return s.job.ok ? null : s.job.error ?? "Something went wrong";
  }
}

/** Update one installed AI agent CLI to its newest release. */
export const AgentUpdateButton: React.FC<{
  apiBase: string;
  agentId: string;
  latest: string;
  onDone: (error: string | null) => void | Promise<void>;
}> = ({ apiBase, agentId, latest, onDone }) => {
  const [busy, setBusy] = useState(false);
  const update = async () => {
    setBusy(true);
    let error: string | null;
    try {
      const res = await fetch(`${apiBase}/api/agents/update`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ agent: agentId }),
      });
      error = res.ok ? await waitForSetupJob(apiBase) : (await res.text()) || "Couldn't start the update";
    } catch {
      error = "Can't reach the Cutroom engine";
    }
    await onDone(error);
    setBusy(false);
  };
  return (
    <button type="button" className="btn sm accent" disabled={busy} onClick={() => void update()}>
      {busy ? <RefreshCw size={13} className="spin" /> : <Download size={13} />} {busy ? "Updating…" : `Update to ${latest}`}
    </button>
  );
};

/** Install or sign in to one AI agent CLI, inline in a list row. */
export const AgentSetupButton: React.FC<{
  apiBase: string;
  agentId: string;
  installed: boolean;
  signedIn?: boolean | null;
  onChanged?: () => void | Promise<void>;
}> = ({ apiBase, agentId, installed, signedIn, onChanged }) => {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  const post = (path: string, body: unknown) =>
    fetch(`${apiBase}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });

  const install = async () => {
    setBusy(true);
    setFailed(null);
    try {
      const res = await post("/api/setup/install", { components: [agentId] });
      if (!res.ok) throw new Error(res.status === 409 ? "Another install is running" : await res.text());
      setFailed(await waitForSetupJob(apiBase));
      await onChanged?.();
    } catch (e) {
      setFailed(e instanceof Error ? e.message : "Install failed");
    } finally {
      setBusy(false);
    }
  };

  const signIn = async () => {
    setFailed(null);
    const res = await post("/api/setup/sign-in", { agent: agentId }).catch(() => null);
    if (!res?.ok) {
      setFailed("Couldn't open a terminal");
      return;
    }
    const onFocus = () => {
      window.removeEventListener("focus", onFocus);
      void onChanged?.();
    };
    window.addEventListener("focus", onFocus, { once: true });
  };

  if (installed) {
    if (signedIn === true) return null;
    return (
      <button type="button" className="btn sm" onClick={() => void signIn()} title={`Opens a terminal to sign in to ${agentId}`}>
        <LogIn size={13} /> Sign in
      </button>
    );
  }
  return (
    <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
      {failed && <span className="row-sub" style={{ color: "var(--amber)" }} title={failed}>Didn't install</span>}
      <button type="button" className="btn sm" disabled={busy} onClick={() => void install()}>
        {busy ? <RefreshCw size={13} className="spin" /> : <Download size={13} />} {busy ? "Installing…" : "Install"}
      </button>
    </span>
  );
};
