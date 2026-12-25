import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check, Copy, X } from "lucide-react";

/** Dropdown menu anchored to its trigger; closes on outside click and Escape. */
export const Menu: React.FC<{
  trigger: (props: { open: boolean; toggle: () => void }) => React.ReactNode;
  children: (close: () => void) => React.ReactNode;
  placement?: "up-left" | "up-right" | "down-left" | "down-right";
  width?: number;
}> = ({ trigger, children, placement = "down-left", width }) => {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const [vertical, horizontal] = placement.split("-");
  // Slide a left-aligned menu back so it never runs past the window's right edge.
  const menuRef = useRef<HTMLDivElement>(null);
  const [shift, setShift] = useState(0);
  useLayoutEffect(() => {
    if (!open || horizontal !== "left" || !ref.current || !menuRef.current) return;
    const right = ref.current.getBoundingClientRect().left + menuRef.current.offsetWidth;
    setShift(Math.min(0, window.innerWidth - 8 - right));
  }, [open, horizontal]);
  return (
    <div className="menu-anchor" ref={ref}>
      {trigger({ open, toggle: () => setOpen((v) => !v) })}
      {open && (
        <div
          ref={menuRef}
          className={`menu ${vertical} ${horizontal}`}
          role="menu"
          style={{ width, ...(horizontal === "left" ? { left: shift } : {}) }}
        >
          {children(() => setOpen(false))}
        </div>
      )}
    </div>
  );
};

/** Centered modal dialog with title, optional subtitle, body and footer. */
export const Dialog: React.FC<{
  title: React.ReactNode;
  subtitle?: React.ReactNode;
  onClose?: () => void;
  footer?: React.ReactNode;
  wide?: boolean;
  className?: string;
  header?: React.ReactNode;
  children: React.ReactNode;
}> = ({ title, subtitle, onClose, footer, wide, className, header, children }) => {
  useEffect(() => {
    if (!onClose) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose?.()}>
      <div className={`dialog ${wide ? "wide" : ""} ${className ?? ""}`} role="dialog" aria-modal="true">
        {header}
        <div className="dialog-head">
          <div>
            <h2 className="dialog-title">{title}</h2>
            {subtitle && <p className="dialog-sub">{subtitle}</p>}
          </div>
          {onClose && (
            <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
              <X size={16} />
            </button>
          )}
        </div>
        <div className="dialog-body">{children}</div>
        {footer && <div className="dialog-foot">{footer}</div>}
      </div>
    </div>
  );
};

export const Switch: React.FC<{
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  disabled?: boolean;
}> = ({ checked, onChange, label, disabled }) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={label}
    disabled={disabled}
    className={`switch ${checked ? "on" : ""}`}
    onClick={() => onChange(!checked)}
  />
);

/** Command line with a copy button. */
export const CommandBox: React.FC<{ command: string }> = ({ command }) => {
  const [copied, setCopied] = useState(false);
  return (
    <div className="cmd-box">
      <code>{command}</code>
      <button
        type="button"
        className="icon-btn sm"
        aria-label="Copy command"
        onClick={() => {
          void navigator.clipboard?.writeText(command).then(() => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1400);
          });
        }}
      >
        {copied ? <Check size={14} /> : <Copy size={14} />}
      </button>
    </div>
  );
};

export function readPref<T extends string = string>(key: string, fallback: NoInfer<T>): T {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (raw as T) : fallback;
  } catch {
    return fallback;
  }
}

export function writePref(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Storage can be unavailable (private mode); preferences then last for the session only.
  }
}

export function timeAgo(ms: number): string {
  if (!ms) return "";
  const diff = Math.max(0, Date.now() - ms);
  const min = Math.floor(diff / 60000);
  if (min < 1) return "Just now";
  if (min < 60) return `${min}m ago`;
  const hr = Math.floor(min / 60);
  if (hr < 24) return `${hr}h ago`;
  const day = Math.floor(hr / 24);
  if (day < 7) return `${day}d ago`;
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/* ---------- Promise-based confirm dialog ---------- */
type ConfirmOptions = {
  title: string;
  body?: React.ReactNode;
  confirmLabel?: string;
  danger?: boolean;
};
type ConfirmRequest = ConfirmOptions & { resolve: (ok: boolean) => void };
let pushConfirm: ((req: ConfirmRequest) => void) | null = null;

/** Ask the user to confirm an action. Resolves false if dismissed. Requires <ConfirmHost/> mounted once. */
export function confirmDialog(opts: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    if (!pushConfirm) {
      resolve(window.confirm(opts.title));
      return;
    }
    pushConfirm({ ...opts, resolve });
  });
}

export const ConfirmHost: React.FC = () => {
  const [req, setReq] = useState<ConfirmRequest | null>(null);
  useEffect(() => {
    pushConfirm = setReq;
    return () => {
      pushConfirm = null;
    };
  }, []);
  if (!req) return null;
  const done = (ok: boolean) => {
    req.resolve(ok);
    setReq(null);
  };
  return (
    <Dialog
      title={req.title}
      subtitle={req.body}
      onClose={() => done(false)}
      footer={
        <>
          <button type="button" className="btn ghost" onClick={() => done(false)}>Cancel</button>
          <button type="button" className={`btn ${req.danger ? "danger" : "primary"}`} autoFocus onClick={() => done(true)}>
            {req.confirmLabel ?? "Confirm"}
          </button>
        </>
      }
    >
      {null}
    </Dialog>
  );
};
