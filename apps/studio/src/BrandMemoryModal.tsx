import React, { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import type { BrandKitData } from "./types";

interface BrandMemoryModalProps {
  open: boolean;
  apiBase: string;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

type BrandTab = "brand" | "notes" | "blacklist";

const DEFAULT_BRAND: BrandKitData = {
  name: "",
  handle: "",
  website: "",
  niche: "",
  default_cta: "",
  primary_color: "#6EE7B7",
  accent_color: "#60A5FA",
  background_color: "#090B10",
  heading_font: "Inter, system-ui, sans-serif",
  body_font: "Inter, system-ui, sans-serif",
};

const STORAGE_FALLBACK_KEY = "cutroom.brandMemory.fallback";

const FONT_PRESETS = [
  "Inter, system-ui, sans-serif",
  "SF Pro Display, -apple-system, sans-serif",
  "Plus Jakarta Sans, sans-serif",
  "Space Grotesk, sans-serif",
  "Playfair Display, Georgia, serif",
  "JetBrains Mono, monospace",
];

const STARTER_RULES = [
  {
    label: "+ Anti-Slop Restraint",
    text: "- Keep visual FX restrained (max 3–5 intentional moments/min) and match SFX strictly to on-screen motion.",
  },
  {
    label: "+ Zero-Fluff Hooks",
    text: "- Every video and carousel opens with a concrete result or sharp tension in under 1.5 seconds — never 'Hey guys, welcome back'.",
  },
  {
    label: "+ Real UI Only",
    text: "- Use real product screenshots, brand palette colors, and exact domain spellings instead of generic stock placeholders.",
  },
];

const AI_CLICHE_PRESET = [
  "delve",
  "tapestry",
  "game-changer",
  "unlock the power",
  "in today's fast-paced world",
  "revolutionize",
  "elevate your",
  "seamless",
  "unleash",
].join("\n");

function normalizeColorHex(raw: unknown, fallback: string): string {
  const s = typeof raw === "string" ? raw.trim() : "";
  if (/^#[0-9a-fA-F]{6}$/.test(s)) return s;
  if (/^#[0-9a-fA-F]{3}$/.test(s)) {
    return `#${s[1]}${s[1]}${s[2]}${s[2]}${s[3]}${s[3]}`;
  }
  return fallback;
}

function parseBrandMemoryResponse(raw: unknown): {
  brand: BrandKitData;
  notes: string;
  blacklist: string;
  rawBrandExtra: Record<string, unknown>;
} {
  const root = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const rawBrandObj = (
    root.brand && typeof root.brand === "object"
      ? root.brand
      : root.brand_json && typeof root.brand_json === "object"
        ? root.brand_json
        : {}
  ) as Record<string, unknown>;
  const palette = (
    rawBrandObj.palette && typeof rawBrandObj.palette === "object" ? rawBrandObj.palette : {}
  ) as Record<string, unknown>;
  const typography = (
    rawBrandObj.typography && typeof rawBrandObj.typography === "object"
      ? rawBrandObj.typography
      : {}
  ) as Record<string, unknown>;

  const brand: BrandKitData = {
    name: String(rawBrandObj.name ?? rawBrandObj.brand_name ?? DEFAULT_BRAND.name),
    handle: String(rawBrandObj.handle ?? rawBrandObj.social_handle ?? DEFAULT_BRAND.handle),
    website: String(rawBrandObj.website ?? rawBrandObj.url ?? DEFAULT_BRAND.website),
    niche: String(rawBrandObj.niche ?? rawBrandObj.category ?? DEFAULT_BRAND.niche),
    default_cta: String(rawBrandObj.default_cta ?? rawBrandObj.cta ?? DEFAULT_BRAND.default_cta),
    primary_color: normalizeColorHex(
      rawBrandObj.primary_color ?? palette.primary,
      DEFAULT_BRAND.primary_color
    ),
    accent_color: normalizeColorHex(
      rawBrandObj.accent_color ?? palette.accent,
      DEFAULT_BRAND.accent_color
    ),
    background_color: normalizeColorHex(
      rawBrandObj.background_color ?? palette.background,
      DEFAULT_BRAND.background_color
    ),
    heading_font: String(
      rawBrandObj.heading_font ?? typography.display_font ?? DEFAULT_BRAND.heading_font
    ),
    body_font: String(
      rawBrandObj.body_font ?? typography.body_font ?? DEFAULT_BRAND.body_font
    ),
  };

  const notes = String(root.notes ?? root.notes_md ?? "");
  const blacklist = String(root.blacklist ?? root.blacklist_md ?? "");

  return { brand, notes, blacklist, rawBrandExtra: rawBrandObj };
}

export const BrandMemoryModal: React.FC<BrandMemoryModalProps> = ({
  open,
  apiBase,
  onClose,
  onNotify,
}) => {
  const [tab, setTab] = useState<BrandTab>("brand");
  const [brand, setBrand] = useState<BrandKitData>(DEFAULT_BRAND);
  const [notes, setNotes] = useState("");
  const [blacklist, setBlacklist] = useState("");
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [statusNote, setStatusNote] = useState("");

  const extraBrandFieldsRef = useRef<Record<string, unknown>>({});

  useEffect(() => {
    if (!open) return;
    let active = true;
    setLoading(true);
    setStatusNote("");

    const load = async () => {
      try {
        const res = await fetch(`${apiBase}/api/brand-memory`);
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const data = await res.json();
        if (!active) return;
        const parsed = parseBrandMemoryResponse(data);
        extraBrandFieldsRef.current = parsed.rawBrandExtra;
        setBrand(parsed.brand);
        setNotes(parsed.notes);
        setBlacklist(parsed.blacklist);
        setDirty(false);
      } catch {
        // Fallback to localStorage draft if API endpoint isn't available yet
        if (!active) return;
        try {
          const cached = window.localStorage.getItem(STORAGE_FALLBACK_KEY);
          if (cached) {
            const parsed = parseBrandMemoryResponse(JSON.parse(cached));
            setBrand(parsed.brand);
            setNotes(parsed.notes);
            setBlacklist(parsed.blacklist);
            setStatusNote("Loaded local draft (engine offline)");
          }
        } catch {
          // Ignore storage error
        }
      } finally {
        if (active) setLoading(false);
      }
    };

    void load();
    return () => {
      active = false;
    };
  }, [open, apiBase]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  const updateBrand = (patch: Partial<BrandKitData>) => {
    setBrand((prev) => ({ ...prev, ...patch }));
    setDirty(true);
  };

  const handleSave = async () => {
    setSaving(true);
    setStatusNote("");
    const mergedBrand = {
      ...extraBrandFieldsRef.current,
      ...brand,
      palette: {
        ...(extraBrandFieldsRef.current.palette &&
        typeof extraBrandFieldsRef.current.palette === "object"
          ? (extraBrandFieldsRef.current.palette as Record<string, unknown>)
          : {}),
        primary: brand.primary_color,
        accent: brand.accent_color,
        background: brand.background_color,
      },
      typography: {
        ...(extraBrandFieldsRef.current.typography &&
        typeof extraBrandFieldsRef.current.typography === "object"
          ? (extraBrandFieldsRef.current.typography as Record<string, unknown>)
          : {}),
        display_font: brand.heading_font,
        body_font: brand.body_font,
      },
    };
    const payload = {
      brand: mergedBrand,
      notes,
      blacklist,
      notes_md: notes,
      blacklist_md: blacklist,
    };

    try {
      window.localStorage.setItem(STORAGE_FALLBACK_KEY, JSON.stringify(payload));
    } catch {
      // Ignore storage error
    }

    try {
      const res = await fetch(`${apiBase}/api/brand-memory`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!res.ok) {
        const txt = await res.text().catch(() => `HTTP ${res.status}`);
        throw new Error(txt || `HTTP ${res.status}`);
      }
      setDirty(false);
      setStatusNote("Saved to brand.json, NOTES.md & blacklist.md");
      onNotify("Saved Creator Brand Kit & permanent AI rules!");
    } catch (e) {
      setStatusNote(
        `Saved locally (${e instanceof Error ? e.message : "engine unreachable"})`
      );
      onNotify("Brand Memory saved locally — sync when engine is ready.");
    } finally {
      setSaving(false);
    }
  };

  const bannedCount = blacklist
    .split(/\r?\n|,/)
    .map((s) => s.trim())
    .filter((s) => Boolean(s) && !s.startsWith("#")).length;

  const rulesLineCount = notes
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean).length;

  if (!open) return null;

  return (
    <div
      className="bm-backdrop"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="Creator Brand Kit and Permanent Rules"
    >
      <div className="bm-modal" onClick={(e) => e.stopPropagation()}>
        {/* HEADER */}
        <header className="bm-header">
          <div className="bm-header-title">
            <span className="bm-header-dot" style={{ background: brand.primary_color }} />
            <div>
              <strong>Brand kit</strong>
              <span className="muted">
                Your name, colors and rules. Shared with the AI only if you turn it on in Settings → Brand kit.
              </span>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} title="Close (Esc)" aria-label="Close">
            <X size={16} />
          </button>
        </header>

        {/* TABS */}
        <div className="bm-tabs" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "brand"}
            className={`bm-tab ${tab === "brand" ? "active" : ""}`}
            onClick={() => setTab("brand")}
          >
            <span>Brand Kit</span>
            <code className="bm-tab-file">brand.json</code>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "notes"}
            className={`bm-tab ${tab === "notes" ? "active" : ""}`}
            onClick={() => setTab("notes")}
          >
            <span>Rules</span>
            <code className="bm-tab-file">NOTES.md</code>
            {rulesLineCount > 0 && <span className="bm-tab-count">{rulesLineCount}</span>}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "blacklist"}
            className={`bm-tab ${tab === "blacklist" ? "active" : ""}`}
            onClick={() => setTab("blacklist")}
          >
            <span>Banned words</span>
            <code className="bm-tab-file">blacklist.md</code>
            {bannedCount > 0 && <span className="bm-tab-count warn">{bannedCount}</span>}
          </button>
        </div>

        {/* BODY */}
        <div className="bm-body">
          {loading ? (
            <div className="bm-loading">Loading creator brand memory…</div>
          ) : tab === "brand" ? (
            <div className="bm-brand-layout">
              {/* Live Brand Identity Preview Card */}
              <div
                className="bm-live-swatch-card"
                style={{
                  background: brand.background_color,
                  borderColor: `${brand.primary_color}44`,
                }}
              >
                <div className="bm-swatch-top">
                  <span
                    className="bm-swatch-pill"
                    style={{
                      background: `${brand.primary_color}22`,
                      color: brand.primary_color,
                      borderColor: `${brand.primary_color}55`,
                    }}
                  >
                    {brand.niche || "Creator Studio"}
                  </span>
                  <span className="bm-swatch-handle" style={{ color: brand.accent_color }}>
                    {brand.handle || "@yourhandle"}
                  </span>
                </div>
                <div
                  className="bm-swatch-name"
                  style={{ fontFamily: brand.heading_font }}
                >
                  {brand.name || "Your Brand Name"}
                </div>
                <div
                  className="bm-swatch-sub"
                  style={{ fontFamily: brand.body_font }}
                >
                  <span>{brand.website || "yourdomain.com"}</span>
                  {brand.default_cta && (
                    <span
                      className="bm-swatch-cta"
                      style={{ background: brand.primary_color, color: "#05070b" }}
                    >
                      {brand.default_cta}
                    </span>
                  )}
                </div>
              </div>

              <div className="bm-field-grid">
                <label className="bm-field">
                  <span>Brand / Studio Name</span>
                  <input
                    value={brand.name}
                    onChange={(e) => updateBrand({ name: e.target.value })}
                    placeholder="e.g. Northside Studio"
                  />
                </label>
                <label className="bm-field">
                  <span>Handle</span>
                  <input
                    value={brand.handle}
                    onChange={(e) => updateBrand({ handle: e.target.value })}
                    placeholder="e.g. @yourhandle"
                  />
                </label>
                <label className="bm-field">
                  <span>Website</span>
                  <input
                    value={brand.website}
                    onChange={(e) => updateBrand({ website: e.target.value })}
                    placeholder="e.g. https://yourstudio.com"
                  />
                </label>
                <label className="bm-field">
                  <span>Niche / Positioning</span>
                  <input
                    value={brand.niche}
                    onChange={(e) => updateBrand({ niche: e.target.value })}
                    placeholder="e.g. AI Software & High-Converting Web Design"
                  />
                </label>
                <label className="bm-field span-2">
                  <span>Default CTA</span>
                  <input
                    value={brand.default_cta}
                    onChange={(e) => updateBrand({ default_cta: e.target.value })}
                    placeholder="e.g. Comment 'SITE' and I'll DM you the link"
                  />
                </label>
              </div>

              {/* Colors */}
              <div className="bm-colors-grid">
                {(
                  [
                    { key: "primary_color", label: "Primary Color" },
                    { key: "accent_color", label: "Accent Color" },
                    { key: "background_color", label: "Background" },
                  ] as const
                ).map((c) => (
                  <label key={c.key} className="bm-color-field">
                    <span>{c.label}</span>
                    <div className="bm-color-input-row">
                      <input
                        type="color"
                        value={normalizeColorHex(brand[c.key], "#6ee7b7")}
                        onChange={(e) => updateBrand({ [c.key]: e.target.value })}
                      />
                      <input
                        type="text"
                        value={brand[c.key]}
                        onChange={(e) => updateBrand({ [c.key]: e.target.value })}
                        placeholder="#6EE7B7"
                      />
                    </div>
                  </label>
                ))}
              </div>

              {/* Fonts */}
              <div className="bm-field-grid">
                <label className="bm-field">
                  <span>Heading Font</span>
                  <input
                    list="bm-font-presets"
                    value={brand.heading_font}
                    onChange={(e) => updateBrand({ heading_font: e.target.value })}
                    placeholder="Inter, system-ui, sans-serif"
                  />
                </label>
                <label className="bm-field">
                  <span>Body Font</span>
                  <input
                    list="bm-font-presets"
                    value={brand.body_font}
                    onChange={(e) => updateBrand({ body_font: e.target.value })}
                    placeholder="Inter, system-ui, sans-serif"
                  />
                </label>
                <datalist id="bm-font-presets">
                  {FONT_PRESETS.map((f) => (
                    <option key={f} value={f} />
                  ))}
                </datalist>
              </div>
            </div>
          ) : tab === "notes" ? (
            <div className="bm-editor-pane">
              <div className="bm-editor-hint">
                Every rule you write in <code>NOTES.md</code> permanently governs Claude, Antigravity &amp;
                Codex across all videos, carousels, and thumbnails.
              </div>
              <div className="bm-quick-row">
                {STARTER_RULES.map((r) => (
                  <button
                    key={r.label}
                    type="button"
                    className="bm-quick-chip"
                    onClick={() => {
                      setNotes((prev) => (prev.trim() ? `${prev.trim()}\n${r.text}` : r.text));
                      setDirty(true);
                    }}
                  >
                    {r.label}
                  </button>
                ))}
              </div>
              <textarea
                className="bm-markdown-editor"
                value={notes}
                onChange={(e) => {
                  setNotes(e.target.value);
                  setDirty(true);
                }}
                placeholder={
                  "# Permanent Creator Rules\n\n- Always spell my brand and product names exactly as written in the Brand kit.\n- Never stack more than 4 visual effects per minute.\n- Prefer clean dark-glass Apple Keynote overlays over loud cartoon popups.\n- Always end carousels with a crisp 1-line CTA slide."
                }
              />
            </div>
          ) : (
            <div className="bm-editor-pane">
              <div className="bm-editor-hint">
                Words and cliché phrases scripts, hooks, and carousels will <strong>never</strong>{" "}
                use (one per line or comma-separated).
              </div>
              <div className="bm-quick-row">
                <button
                  type="button"
                  className="bm-quick-chip"
                  onClick={() => {
                    setBlacklist((prev) =>
                      prev.trim() ? `${prev.trim()}\n${AI_CLICHE_PRESET}` : AI_CLICHE_PRESET
                    );
                    setDirty(true);
                  }}
                >
                  + Add Common AI Clichés
                </button>
              </div>
              <textarea
                className="bm-markdown-editor"
                value={blacklist}
                onChange={(e) => {
                  setBlacklist(e.target.value);
                  setDirty(true);
                }}
                placeholder={"delve\ntapestry\ngame-changer\nunlock the power\nrevolutionize"}
              />
            </div>
          )}
        </div>

        {/* FOOTER */}
        <footer className="bm-footer">
          <span className="bm-status-note">
            {statusNote || (dirty ? "Unsaved changes" : "Saved")}
          </span>
          <div className="bm-footer-actions">
            <button type="button" onClick={onClose}>
              Close
            </button>
            <button
              type="button"
              className="primary"
              disabled={saving || loading}
              onClick={() => void handleSave()}
            >
              {saving ? "Saving…" : "Save"}
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
};
