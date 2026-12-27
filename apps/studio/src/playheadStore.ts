import { useSyncExternalStore } from "react";

type Listener = () => void;

let currentPlayheadMs = 0;
const listeners = new Set<Listener>();

export function getPlayheadMs(): number {
  return currentPlayheadMs;
}

export function setPlayheadMs(ms: number): void {
  const next = Number.isFinite(ms) ? Math.max(0, Math.round(ms)) : 0;
  if (next === currentPlayheadMs) return;
  currentPlayheadMs = next;
  listeners.forEach((fn) => fn());
}

export function subscribePlayhead(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function usePlayheadMs(): number {
  return useSyncExternalStore(subscribePlayhead, getPlayheadMs, getPlayheadMs);
}
