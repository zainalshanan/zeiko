import React, { useCallback, useEffect, useMemo, useState } from "react";
import { AlertTriangle, RefreshCw } from "lucide-react";

export interface LimitWindow {
  id: string;
  label: string;
  used_percent: number;
  resets_at?: string;
}

export interface PlanLimits {
  plan?: string;
  windows: LimitWindow[];
  checked_ms: number;
  warn_percent?: number;
  error?: string;
}

interface RunUsage {
  ts_ms: number;
  project: string;
  driver: string;
  model?: string;
  duration_ms: number;
  ok: boolean;
  input_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  output_tokens: number;
  cost_usd?: number;
}

const DRIVER_NAMES: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex CLI",
  agy: "Antigravity CLI",
};

const RANGES = [
  { days: 7, label: "7 days" },
  { days: 30, label: "30 days" },
  { days: 90, label: "90 days" },
] as const;

/** Re-check plan limits on open when the saved reading is older than this. */
const STALE_LIMITS_MS = 5 * 60_000;

const DAY_MS = 86_400_000;

function tokensOf(r: RunUsage): number {
  return r.input_tokens + r.cache_read_tokens + r.cache_write_tokens + r.output_tokens;
}

export function fmtUsd(v: number): string {
  if (v === 0) return "$0";
  if (v < 0.01) return "<$0.01";
  return v < 100 ? `$${v.toFixed(2)}` : `$${Math.round(v).toLocaleString()}`;
}

function fmtTokens(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${Math.round(n / 1e3)}k`;
  return String(n);
}

function fmtDuration(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return `${Math.max(1, Math.round(ms / 1000))} s`;
  if (min < 60) return `${min} min`;
  const h = Math.floor(min / 60);
  const m = min % 60;
  return m ? `${h} h ${m} min` : `${h} h`;
}

/** "in 3 h 10 min" when it is today-ish, else "Sun 10:00". */
export function fmtUntil(iso: string | undefined, now: number): string | null {
  if (!iso) return null;
  const t = Date.parse(iso);
  if (!Number.isFinite(t)) return null;
  const ms = t - now;
  if (ms <= 0) return "now";
  const min = Math.round(ms / 60_000);
  if (min < 60) return `in ${Math.max(1, min)} min`;
  const h = Math.floor(min / 60);
  if (h < 12) return `in ${h} h${min % 60 ? ` ${min % 60} min` : ""}`;
  return new Date(t).toLocaleString(undefined, { weekday: "short", hour: "numeric", minute: "2-digit" });
}

/** Lets the sidebar meter pick up a reading the Usage page just made. */
const LIMITS_EVENT = "zeiko:plan-limits";

function fmtAgo(ms: number, now: number): string {
  const min = Math.round((now - ms) / 60_000);
  if (min < 1) return "just now";
  if (min < 60) return `${min} min ago`;
  const h = Math.round(min / 60);
  return h < 48 ? `${h} h ago` : `${Math.round(h / 24)} days ago`;
}

function localDayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** Normal / warning / critical, by the plan's own warning line (Claude: 75%). */
export function limitSeverity(pct: number, warn = 75): "ok" | "warn" | "critical" {
  if (pct >= 90) return "critical";
  if (pct >= warn) return "warn";
  return "ok";
}

/**
 * Claude Code's plan limits for the sidebar meter. Reads the saved reading (the server
 * updates it from live rate-limit events while the director works), again when a run
 * ends, and every few minutes; asks Claude itself only when nothing was ever saved.
 */
export function usePlanLimits(apiBase: string, enabled: boolean, busy: boolean): PlanLimits | null {
  const [limits, setLimits] = useState<PlanLimits | null>(null);
  useEffect(() => {
    if (!enabled) {
      setLimits(null);
      return;
    }
    let alive = true;
    let probed = false;
    const load = async () => {
      try {
        const r = await fetch(`${apiBase}/api/usage?days=1`);
        if (!r.ok || !alive) return;
        const d = await r.json();
        let claude: PlanLimits | undefined = d.limits?.claude;
        if (!claude && !probed) {
          probed = true;
          const p = await fetch(`${apiBase}/api/usage/limits`, { method: "POST" });
          if (p.ok) claude = (await p.json()).limits?.claude;
        }
        if (alive && claude) setLimits(claude);
      } catch {
        /* server not up yet */
      }
    };
    void load();
    const id = window.setInterval(load, busy ? 60_000 : 5 * 60_000);
    const onFresh = (e: Event) => setLimits((e as CustomEvent<PlanLimits>).detail);
    window.addEventListener(LIMITS_EVENT, onFresh);
    return () => {
      alive = false;
      window.clearInterval(id);
      window.removeEventListener(LIMITS_EVENT, onFresh);
    };
  }, [apiBase, enabled, busy]);
  return limits;
}

export const UsageSection: React.FC<{ apiBase: string; claudeInstalled: boolean }> = ({ apiBase, claudeInstalled }) => {
  const [runs, setRuns] = useState<RunUsage[]>([]);
  const [limits, setLimits] = useState<Record<string, PlanLimits>>({});
  const [now, setNow] = useState(() => Date.now());
  const [loaded, setLoaded] = useState(false);
  const [checking, setChecking] = useState(false);
  const [days, setDays] = useState<number>(30);
  const [hoverDay, setHoverDay] = useState<number | null>(null);

  const refreshLimits = useCallback(async () => {
    setChecking(true);
    try {
      const r = await fetch(`${apiBase}/api/usage/limits`, { method: "POST" });
      if (r.ok) {
        const d = await r.json();
        setLimits(d.limits ?? {});
        setNow(Date.now());
        if (d.limits?.claude) window.dispatchEvent(new CustomEvent(LIMITS_EVENT, { detail: d.limits.claude }));
      }
    } finally {
      setChecking(false);
    }
  }, [apiBase]);

  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const r = await fetch(`${apiBase}/api/usage?days=90`);
        if (!r.ok) return;
        const d = await r.json();
        if (!alive) return;
        setRuns(Array.isArray(d.runs) ? d.runs : []);
        const l: Record<string, PlanLimits> = d.limits ?? {};
        setLimits(l);
        setNow(Date.now());
        const claude = l.claude;
        if (claudeInstalled && (!claude || Date.now() - claude.checked_ms > STALE_LIMITS_MS)) {
          void refreshLimits();
        }
      } finally {
        if (alive) setLoaded(true);
      }
    })();
    const tick = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => {
      alive = false;
      window.clearInterval(tick);
    };
  }, [apiBase, claudeInstalled, refreshLimits]);

  const inRange = useMemo(() => runs.filter((r) => r.ts_ms >= now - days * DAY_MS), [runs, days, now]);

  const totals = useMemo(() => {
    const t = { cost: 0, runs: inRange.length, ms: 0, tokens: 0, priced: 0 };
    for (const r of inRange) {
      if (typeof r.cost_usd === "number") {
        t.cost += r.cost_usd;
        t.priced += 1;
      }
      t.ms += r.duration_ms;
      t.tokens += tokensOf(r);
    }
    return t;
  }, [inRange]);

  // One bar per local day, oldest first.
  const daily = useMemo(() => {
    const byDay = new Map<string, { cost: number; runs: number; tokens: number }>();
    for (const r of inRange) {
      const k = localDayKey(r.ts_ms);
      const cur = byDay.get(k) ?? { cost: 0, runs: 0, tokens: 0 };
      cur.cost += r.cost_usd ?? 0;
      cur.runs += 1;
      cur.tokens += tokensOf(r);
      byDay.set(k, cur);
    }
    const out: Array<{ key: string; label: string; cost: number; runs: number; tokens: number }> = [];
    for (let i = days - 1; i >= 0; i--) {
      const ms = now - i * DAY_MS;
      const k = localDayKey(ms);
      const d = byDay.get(k) ?? { cost: 0, runs: 0, tokens: 0 };
      out.push({ key: k, label: new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" }), ...d });
    }
    return out;
  }, [inRange, days, now]);
  const usesCost = totals.priced > 0;
  const barValue = (d: { cost: number; tokens: number }) => (usesCost ? d.cost : d.tokens);
  const maxBar = Math.max(...daily.map(barValue), 0);

  const groupBy = (key: (r: RunUsage) => string) => {
    const m = new Map<string, { runs: number; cost: number; tokens: number; last: number }>();
    for (const r of inRange) {
      const k = key(r);
      const cur = m.get(k) ?? { runs: 0, cost: 0, tokens: 0, last: 0 };
      cur.runs += 1;
      cur.cost += r.cost_usd ?? 0;
      cur.tokens += tokensOf(r);
      cur.last = Math.max(cur.last, r.ts_ms);
      m.set(k, cur);
    }
    return Array.from(m.entries()).sort((a, b) => b[1].cost - a[1].cost || b[1].tokens - a[1].tokens);
  };
  const byProject = useMemo(() => groupBy((r) => r.project), [inRange]); // eslint-disable-line react-hooks/exhaustive-deps
  const byAgent = useMemo(
    () => groupBy((r) => (DRIVER_NAMES[r.driver] ?? r.driver) + (r.model ? ` · ${r.model}` : "")),
    [inRange] // eslint-disable-line react-hooks/exhaustive-deps
  );

  const claude = limits.claude;
  const hovered = hoverDay !== null ? daily[hoverDay] : null;

  return (
    <>
      <div>
        <h2>Usage</h2>
        <p className="page-sub">
          How much of your plan is left, and what each director run used. Everything here stays on this computer.
        </p>
      </div>

      <div className="settings-group">
        <div className="insp-head">
          <div className="settings-group-title">Plan limits</div>
          {claudeInstalled && (
            <button type="button" className="btn sm ghost" disabled={checking} onClick={() => void refreshLimits()}>
              <RefreshCw size={13} className={checking ? "spin" : undefined} /> {checking ? "Checking…" : "Check now"}
            </button>
          )}
        </div>
        <div className="list-card">
          {!claudeInstalled ? (
            <div className="list-row">
              <span className="row-sub">
                Plan limits are read from Claude Code. Install it in AI director to see them here.
              </span>
            </div>
          ) : !claude ? (
            <div className="list-row">
              <span className="row-sub">{checking ? "Asking Claude Code…" : "Not checked yet."}</span>
            </div>
          ) : (
            <>
              <div className="list-row usage-limit-head">
                <div className="row-main">
                  <div className="row-title">
                    Claude Code
                    {claude.plan && <span className="badge">{claude.plan.charAt(0).toUpperCase() + claude.plan.slice(1)} plan</span>}
                  </div>
                  <div className="row-sub">
                    Checked {fmtAgo(claude.checked_ms, now)}. Updates by itself while the director works; checking costs nothing.
                  </div>
                </div>
              </div>
              {claude.windows.map((w) => {
                const sev = limitSeverity(w.used_percent, claude.warn_percent);
                const until = fmtUntil(w.resets_at, now);
                return (
                  <div key={w.id} className="list-row usage-limit-row">
                    <div className="row-main">
                      <div className="usage-limit-top">
                        <span className="row-title">{w.label}</span>
                        <span className={`usage-limit-pct sev-${sev}`}>
                          {sev !== "ok" && <AlertTriangle size={12} aria-hidden />}
                          {Math.round(w.used_percent)}% used
                        </span>
                      </div>
                      <div
                        className="usage-meter"
                        role="meter"
                        aria-label={`${w.label} used`}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        aria-valuenow={Math.round(w.used_percent)}
                      >
                        <span className={`usage-meter-fill sev-${sev}`} style={{ width: `${Math.min(100, w.used_percent)}%` }} />
                      </div>
                      {until && <div className="row-sub">Resets {until}</div>}
                    </div>
                  </div>
                );
              })}
              {claude.error && (
                <div className="list-row">
                  <span className="row-sub">
                    {claude.windows.length ? `Couldn't refresh: ${claude.error}` : claude.error}
                  </span>
                </div>
              )}
            </>
          )}
        </div>
      </div>

      <div className="settings-group">
        <div className="insp-head">
          <div className="settings-group-title">Director runs</div>
          <div className="seg" role="group" aria-label="Time range">
            {RANGES.map((r) => (
              <button
                key={r.days}
                type="button"
                className={`seg-btn ${days === r.days ? "active" : ""}`}
                aria-pressed={days === r.days}
                onClick={() => setDays(r.days)}
              >
                {r.label}
              </button>
            ))}
          </div>
        </div>

        {!loaded ? (
          <div className="settings-group-sub">Loading…</div>
        ) : inRange.length === 0 ? (
          <div className="list-card">
            <div className="list-row">
              <span className="row-sub">No director runs in the last {days} days.</span>
            </div>
          </div>
        ) : (
          <>
            <div className="usage-tiles">
              <div className="usage-tile">
                <span className="usage-tile-label">At API prices</span>
                <span className="usage-tile-value">{usesCost ? fmtUsd(totals.cost) : "n/a"}</span>
              </div>
              <div className="usage-tile">
                <span className="usage-tile-label">Runs</span>
                <span className="usage-tile-value">{totals.runs}</span>
              </div>
              <div className="usage-tile">
                <span className="usage-tile-label">Directing time</span>
                <span className="usage-tile-value">{fmtDuration(totals.ms)}</span>
              </div>
              <div className="usage-tile">
                <span className="usage-tile-label">Tokens</span>
                <span className="usage-tile-value">{fmtTokens(totals.tokens)}</span>
              </div>
            </div>
            <div className="settings-group-sub">
              On a Claude, ChatGPT or Google plan you don't pay this: runs count against the plan limits above. Only Claude
              Code reports a price; most of its tokens are cheap cache reads.
            </div>

            <div className="list-card usage-chart-card">
              <div className="usage-chart-head">
                <span className="row-sub">{usesCost ? "Cost per day at API prices" : "Tokens per day"}</span>
                <span className="usage-chart-readout" aria-live="polite">
                  {hovered
                    ? `${hovered.label}: ${usesCost ? fmtUsd(hovered.cost) : fmtTokens(hovered.tokens)} · ${hovered.runs} run${hovered.runs === 1 ? "" : "s"}`
                    : `Busiest day: ${usesCost ? fmtUsd(maxBar) : fmtTokens(maxBar)}`}
                </span>
              </div>
              <div className="usage-bars" onPointerLeave={() => setHoverDay(null)}>
                {daily.map((d, i) => {
                  const v = barValue(d);
                  return (
                    <div
                      key={d.key}
                      className={`usage-bar-slot ${hoverDay === i ? "is-hover" : ""}`}
                      onPointerEnter={() => setHoverDay(i)}
                      aria-label={`${d.label}: ${usesCost ? fmtUsd(d.cost) : fmtTokens(d.tokens)}, ${d.runs} runs`}
                      role="img"
                    >
                      <span
                        className="usage-bar"
                        style={{ height: maxBar > 0 && v > 0 ? `max(3px, ${(v / maxBar) * 100}%)` : 0 }}
                      />
                    </div>
                  );
                })}
              </div>
              <div className="usage-axis">
                <span>{daily[0]?.label}</span>
                <span>Today</span>
              </div>
            </div>

            <UsageTable title="By project" rows={byProject} now={now} usesCost={usesCost} />
            <UsageTable title="By agent" rows={byAgent} now={now} usesCost={usesCost} />
          </>
        )}
      </div>
    </>
  );
};

const UsageTable: React.FC<{
  title: string;
  rows: Array<[string, { runs: number; cost: number; tokens: number; last: number }]>;
  now: number;
  usesCost: boolean;
}> = ({ title, rows, now, usesCost }) => (
  <div className="list-card">
    <table className="usage-table">
      <thead>
        <tr>
          <th scope="col">{title}</th>
          <th scope="col">Runs</th>
          {usesCost && <th scope="col">API price</th>}
          <th scope="col">Tokens</th>
          <th scope="col">Last run</th>
        </tr>
      </thead>
      <tbody>
        {rows.map(([name, v]) => (
          <tr key={name}>
            <th scope="row" title={name}>{name}</th>
            <td>{v.runs}</td>
            {usesCost && <td>{fmtUsd(v.cost)}</td>}
            <td>{fmtTokens(v.tokens)}</td>
            <td>{fmtAgo(v.last, now)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  </div>
);
