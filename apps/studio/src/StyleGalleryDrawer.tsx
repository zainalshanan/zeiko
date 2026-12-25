import React, { useEffect, useMemo, useState } from "react";
import { Check, Plus, X } from "lucide-react";
import type {
  ExtraSkillItem,
  MixOptionItem,
  SkillsCatalog,
  StyleCatalogItem,
  StyleRecipe,
} from "./types";

interface StyleGalleryDrawerProps {
  open: boolean;
  apiBase: string;
  onClose: () => void;
  /** The project's current recipe, so reopening the gallery shows what is picked. */
  current: StyleRecipe | null;
  /** Attach the look to the project. This never starts the director. */
  onUseStyle: (recipe: StyleRecipe, planFirst: boolean) => void;
}

const FALLBACK_STYLES: StyleCatalogItem[] = [
  {
    id: "apple-product-demo",
    name: "Apple Keynote",
    tagline: "Crisp dark-glass UI demos, restrained foley & precision 3D hardware glides",
    preview_image: "/assets/style-previews/apple-product-demo.png",
    palette: ["#05070B", "#60A5FA", "#F8FAFC"],
    formats: ["9:16", "16:9", "Faceless"],
    skill_id: "apple-product-demo",
    motif: "keynote",
  },
  {
    id: "papercut-kinetic",
    name: "Papercut Collage",
    tagline: "Tactile ripped-paper cutouts, bold ink stamps & rhythmic stop-motion beats",
    preview_image: "/assets/style-previews/papercut-kinetic.png",
    palette: ["#F5EFE6", "#E11D48", "#18181B"],
    formats: ["9:16", "Faceless", "Beat-Sync"],
    skill_id: "papercut-kinetic",
    motif: "papercut",
  },
  {
    id: "hormozi-viral",
    name: "Hormozi Viral",
    tagline: "High-retention punch-ins, kinetic yellow callouts & zero dead-air pacing",
    preview_image: "/assets/style-previews/hormozi-viral.png",
    palette: ["#0A0A0A", "#FACC15", "#22C55E"],
    formats: ["9:16", "Beat-Sync"],
    skill_id: "hormozi-viral",
    motif: "hormozi",
  },
  {
    id: "iman-gadzhi-cinematic",
    name: "Iman Gadzhi Doc",
    tagline: "Moody dark documentary grade, film grain & understated gold-accent glass",
    preview_image: "/assets/style-previews/iman-gadzhi-cinematic.png",
    palette: ["#090A0F", "#D4AF37", "#94A3B8"],
    formats: ["9:16", "16:9"],
    skill_id: "iman-gadzhi-cinematic",
    motif: "cinematic",
  },
  {
    id: "saas-founder-proof",
    name: "SaaS Founder Proof",
    tagline: "Live website scroll proof, metric callouts & clean desktop camera glides",
    preview_image: "/assets/style-previews/saas-founder-proof.png",
    palette: ["#0B1120", "#10B981", "#38BDF8"],
    formats: ["9:16", "16:9", "Faceless"],
    skill_id: "saas-founder-proof",
    motif: "saas",
  },
  {
    id: "vox-explainer",
    name: "Vox / Harris Explainer",
    tagline: "Editorial warm paper canvas, animated charts, maps & hand-drawn arrows",
    preview_image: "/assets/style-previews/vox-explainer.png",
    palette: ["#FAF8F3", "#EA580C", "#0F172A"],
    formats: ["16:9", "9:16", "Faceless"],
    skill_id: "vox-explainer",
    motif: "vox",
  },
  {
    id: "devin-jatho-clean",
    name: "Clean Creator Studio",
    tagline: "Balanced talking-head framing, crisp typography behind subject & soft LUT",
    preview_image: "/assets/style-previews/devin-jatho-clean.png",
    palette: ["#0F172A", "#A78BFA", "#F1F5F9"],
    formats: ["9:16", "16:9"],
    skill_id: "devin-jatho-clean",
    motif: "clean",
  },
  {
    id: "monochrome-editorial",
    name: "Monochrome Noir",
    tagline: "Stark high-contrast B&W frames, red editorial highlights & silhouette flashes",
    preview_image: "/assets/style-previews/monochrome-editorial.png",
    palette: ["#050505", "#FFFFFF", "#EF4444"],
    formats: ["9:16", "Faceless", "Beat-Sync"],
    skill_id: "monochrome-editorial",
    motif: "noir",
  },
  {
    id: "bento-glass-motion",
    name: "Bento Glass 3D",
    tagline: "Floating translucent glass bento cards, soft bloom & 3D object showcases",
    preview_image: "/assets/style-previews/bento-glass-motion.png",
    palette: ["#070B14", "#6EE7B7", "#818CF8"],
    formats: ["9:16", "16:9", "Faceless"],
    skill_id: "bento-glass-motion",
    motif: "bento",
  },
  {
    id: "carousel-editorial",
    name: "Carousel Swipe Deck",
    tagline: "Cohesive multi-slide IG / LinkedIn / TikTok decks with strong hook & CTA",
    preview_image: "/assets/style-previews/carousel-editorial.png",
    palette: ["#111318", "#F59E0B", "#F8FAFC"],
    formats: ["Carousel", "9:16"],
    skill_id: "carousel-editorial",
    motif: "carousel",
  },
  {
    id: "thumbnail-ctr-lab",
    name: "CTR Thumbnail Lab",
    tagline: "4-up high-contrast YouTube & Short cover variants built for instant glance CTR",
    preview_image: "/assets/style-previews/thumbnail-ctr-lab.png",
    palette: ["#090D16", "#FB7185", "#38BDF8"],
    formats: ["Carousel", "16:9"],
    skill_id: "thumbnail-ctr-lab",
    motif: "thumbs",
  },
];

const FALLBACK_OUTPUT_FORMATS: MixOptionItem[] = [
  { id: "9:16-short", label: "9:16 Short", detail: "1080×1920 vertical" },
  { id: "16:9-youtube", label: "16:9 YouTube", detail: "1920×1080 widescreen" },
  { id: "4:5-carousel", label: "4:5 IG/LI Carousel", detail: "1080×1350 slide deck" },
  { id: "9:16-slides", label: "9:16 TikTok Slides", detail: "1080×1920 photo deck" },
  { id: "4-up-thumbs", label: "4-Up Thumbnail Grid", detail: "4 cover variants + sheet" },
];

const FALLBACK_MOTION_DEVICES: MixOptionItem[] = [
  { id: "3d-iphone-ui", label: "3D iPhone / UI Demo" },
  { id: "text-behind-head", label: "Text Behind Head (Matte)" },
  { id: "traveling-camera", label: "Traveling Camera Glide" },
  { id: "explainer-charts", label: "Explainer Charts & Arrows" },
  { id: "montage-12fps", label: "12.5fps Montage Hook" },
  { id: "silhouette-flashes", label: "Silhouette Beat Flashes" },
  { id: "3d-glass-objects", label: "3D Glass Objects" },
];

const FALLBACK_AUDIO_MODES: MixOptionItem[] = [
  { id: "my-recording", label: "My Recording" },
  { id: "faceless-mic", label: "Faceless Audio / Mic" },
  { id: "local-tts", label: "Free Local AI Voice (TTS)" },
  { id: "music-beat-sync", label: "Music Beat-Sync" },
  { id: "apple-foley", label: "Restrained Apple Foley" },
  { id: "papercut-sfx", label: "Papercut Kinetic SFX" },
];

const FALLBACK_CATALOG: SkillsCatalog = {
  styles: FALLBACK_STYLES,
  output_formats: FALLBACK_OUTPUT_FORMATS,
  motion_devices: FALLBACK_MOTION_DEVICES,
  audio_modes: FALLBACK_AUDIO_MODES,
  extra_skills: [],
};

const STYLE_FILTERS: Array<{ label: string; match?: string }> = [
  { label: "All" },
  { label: "Vertical", match: "9:16" },
  { label: "Landscape", match: "16:9" },
  { label: "No camera", match: "faceless" },
  { label: "Carousel", match: "4:5" },
];

function inferMotif(id: string): StyleCatalogItem["motif"] {
  const s = id.toLowerCase();
  if (s.includes("paper") || s.includes("collage") || s.includes("kinetic")) return "papercut";
  if (s.includes("hormozi") || s.includes("viral")) return "hormozi";
  if (s.includes("iman") || s.includes("doc") || s.includes("cinematic")) return "cinematic";
  if (s.includes("saas") || s.includes("founder") || s.includes("proof")) return "saas";
  if (s.includes("vox") || s.includes("explainer") || s.includes("harris")) return "vox";
  if (s.includes("clean") || s.includes("jatho") || s.includes("abdaal")) return "clean";
  if (s.includes("noir") || s.includes("mono") || s.includes("editorial")) return "noir";
  if (s.includes("bento") || s.includes("glass")) return "bento";
  if (s.includes("carousel") || s.includes("slide")) return "carousel";
  if (s.includes("thumb") || s.includes("cover")) return "thumbs";
  return "keynote";
}

function normalizeCatalogResponse(raw: unknown): SkillsCatalog {
  if (!raw || typeof raw !== "object") return FALLBACK_CATALOG;
  const obj = raw as Record<string, unknown>;

  const mapStyles = (arr: unknown): StyleCatalogItem[] => {
    if (!Array.isArray(arr) || arr.length === 0) return FALLBACK_STYLES;
    return arr.map((item, idx) => {
      const r = (item ?? {}) as Record<string, unknown>;
      const id = String(r.id ?? r.skill_id ?? r.slug ?? `style-${idx}`);
      const fb = FALLBACK_STYLES.find((f) => f.id === id || f.skill_id === id);
      const paletteRaw = r.palette ?? r.colors;
      const palette =
        Array.isArray(paletteRaw) && paletteRaw.length > 0
          ? paletteRaw.map(String)
          : fb?.palette ?? ["#0B0E14", "#6EE7B7", "#60A5FA"];
      const formatsRaw = r.formats ?? r.tags ?? r.badges;
      const formats =
        Array.isArray(formatsRaw) && formatsRaw.length > 0
          ? formatsRaw.map(String)
          : fb?.formats ?? ["9:16", "16:9"];
      const rawPreview = String(r.preview_image ?? r.preview ?? "");
      const preview_image = rawPreview
        ? rawPreview.startsWith("/") || rawPreview.startsWith("http")
          ? rawPreview
          : `/assets/style-previews/${rawPreview}`
        : fb?.preview_image ?? `/assets/style-previews/${id}.png`;
      return {
        id,
        name: String(r.name ?? r.title ?? fb?.name ?? id),
        tagline: String(r.tagline ?? r.description ?? fb?.tagline ?? ""),
        preview_image,
        palette,
        formats,
        skill_id: String(r.skill_id ?? r.skill ?? fb?.skill_id ?? id),
        motif: fb?.motif ?? inferMotif(id),
      };
    });
  };

  const mapOptions = (arr: unknown, fallback: MixOptionItem[]): MixOptionItem[] => {
    if (!Array.isArray(arr) || arr.length === 0) return fallback;
    return arr.map((item, idx) => {
      if (typeof item === "string") return { id: item, label: item };
      const r = (item ?? {}) as Record<string, unknown>;
      const id = String(r.id ?? r.slug ?? `opt-${idx}`);
      return {
        id,
        label: String(r.label ?? r.name ?? r.title ?? id),
        detail: r.detail ? String(r.detail) : r.description ? String(r.description) : undefined,
        badge: r.badge ? String(r.badge) : undefined,
      };
    });
  };

  const mapExtra = (arr: unknown): ExtraSkillItem[] => {
    if (!Array.isArray(arr)) return [];
    return arr
      .map((item, idx) => {
        if (typeof item === "string") return { id: item, name: item };
        const r = (item ?? {}) as Record<string, unknown>;
        const id = String(r.id ?? r.folder ?? r.name ?? `extra-${idx}`);
        return {
          id,
          name: String(r.name ?? r.title ?? id),
          description: r.description ? String(r.description) : r.summary ? String(r.summary) : undefined,
          path: r.path ? String(r.path) : undefined,
        };
      })
      .filter((x) => Boolean(x.id));
  };

  return {
    styles: mapStyles(obj.styles),
    output_formats: mapOptions(obj.output_formats ?? obj.formats, FALLBACK_OUTPUT_FORMATS),
    motion_devices: mapOptions(obj.motion_devices ?? obj.devices, FALLBACK_MOTION_DEVICES),
    audio_modes: mapOptions(obj.audio_modes ?? obj.audio, FALLBACK_AUDIO_MODES),
    extra_skills: mapExtra(obj.extra_skills ?? obj.community_skills),
  };
}

/** Crisp animated CSS/palette miniature fallback when a rendered PNG preview isn't present yet */
const StyleMiniatureFallback: React.FC<{ styleItem: StyleCatalogItem }> = ({ styleItem }) => {
  const bg = styleItem.palette[0] || "#090D16";
  const accent = styleItem.palette[1] || "#6EE7B7";
  const fg = styleItem.palette[2] || "#F8FAFC";
  const motif = styleItem.motif ?? inferMotif(styleItem.id);

  return (
    <div
      className={`sg-mini-stage motif-${motif}`}
      style={
        {
          "--sg-bg": bg,
          "--sg-accent": accent,
          "--sg-fg": fg,
        } as React.CSSProperties
      }
      aria-hidden="true"
    >
      <div className="sg-mini-glow" />
      {motif === "carousel" ? (
        <div className="sg-mini-slides">
          <div className="sg-mini-slide back" />
          <div className="sg-mini-slide front">
            <span className="sg-mini-kicker" />
            <span className="sg-mini-line lg" />
            <span className="sg-mini-line sm" />
          </div>
          <div className="sg-mini-slide peek" />
        </div>
      ) : motif === "thumbs" ? (
        <div className="sg-mini-thumb-grid">
          <div className="sg-mini-thumb-cell" />
          <div className="sg-mini-thumb-cell" />
          <div className="sg-mini-thumb-cell" />
          <div className="sg-mini-thumb-cell" />
        </div>
      ) : motif === "vox" || motif === "saas" ? (
        <div className="sg-mini-chart-wrap">
          <div className="sg-mini-bars">
            <span style={{ height: "38%" }} />
            <span style={{ height: "62%" }} />
            <span style={{ height: "48%" }} />
            <span style={{ height: "86%" }} />
          </div>
          <div className="sg-mini-caption-bar" />
        </div>
      ) : motif === "papercut" ? (
        <div className="sg-mini-paper">
          <div className="sg-mini-cutout a" />
          <div className="sg-mini-cutout b">
            <span className="sg-mini-line lg" />
          </div>
        </div>
      ) : (
        <div className="sg-mini-hero">
          <div className="sg-mini-glass-card">
            <span className="sg-mini-pill" />
            <span className="sg-mini-line lg" />
            <span className="sg-mini-line sm" />
          </div>
          <div className="sg-mini-sub-bar" />
        </div>
      )}
    </div>
  );
};

export const StyleGalleryDrawer: React.FC<StyleGalleryDrawerProps> = ({
  open,
  apiBase,
  onClose,
  current,
  onUseStyle,
}) => {
  const [catalog, setCatalog] = useState<SkillsCatalog>(FALLBACK_CATALOG);
  const [catalogLoadedFromApi, setCatalogLoadedFromApi] = useState(false);
  const [failedImages, setFailedImages] = useState<Record<string, boolean>>({});
  const [formatFilter, setFormatFilter] = useState<string>("All");

  // Selection state (1 primary style OR blend up to 2 styles; optional mix pills)
  const [selectedStyles, setSelectedStyles] = useState<string[]>([]);
  // "" = the director matches the footage
  const [outputFormat, setOutputFormat] = useState<string>("");
  const [motionDevices, setMotionDevices] = useState<string[]>([]);
  const [audioModes, setAudioModes] = useState<string[]>([]);
  const [selectedExtraSkills, setSelectedExtraSkills] = useState<string[]>([]);

  // Open on this project's own pick, never on one left over from another project.
  useEffect(() => {
    if (!open) return;
    const sel = current?.selection;
    setSelectedStyles(sel?.styles ?? []);
    setOutputFormat(sel?.format ?? "");
    setMotionDevices(sel?.motion ?? []);
    setAudioModes(sel?.audio ?? []);
    setSelectedExtraSkills(sel?.extras ?? []);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  useEffect(() => {
    if (!open) return;
    let active = true;
    fetch(`${apiBase}/api/skills/catalog`)
      .then((r) => (r.ok ? r.json() : null))
      .then((data) => {
        if (!active || !data) return;
        setCatalog(normalizeCatalogResponse(data));
        setCatalogLoadedFromApi(true);
      })
      .catch(() => {
        // Fallback catalog already active
      });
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

  const toggleStyle = (id: string) => {
    setSelectedStyles((prev) => {
      if (prev.includes(id)) {
        return prev.filter((x) => x !== id);
      }
      if (prev.length >= 2) {
        // Keep primary, swap secondary blend seamlessly
        return [prev[0], id];
      }
      return [...prev, id];
    });
  };

  const toggleMulti = (
    id: string,
    setter: React.Dispatch<React.SetStateAction<string[]>>
  ) => {
    setter((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const handleReset = () => {
    setSelectedStyles([]);
    setOutputFormat("");
    setMotionDevices([]);
    setAudioModes([]);
    setSelectedExtraSkills([]);
  };

  const filteredStyles = useMemo(() => {
    if (formatFilter === "All") return catalog.styles;
    const needle = (STYLE_FILTERS.find((f) => f.label === formatFilter)?.match ?? formatFilter).toLowerCase();
    return catalog.styles.filter((s) =>
      s.formats.some((f) => f.toLowerCase().includes(needle))
    );
  }, [catalog.styles, formatFilter]);

  const selectedStyleObjs = useMemo(
    () =>
      selectedStyles
        .map((id) => catalog.styles.find((s) => s.id === id))
        .filter((s): s is StyleCatalogItem => Boolean(s)),
    [selectedStyles, catalog.styles]
  );

  const selectedFormatObj = useMemo(
    () => catalog.output_formats.find((f) => f.id === outputFormat),
    [outputFormat, catalog.output_formats]
  );

  const selectedDeviceObjs = useMemo(
    () =>
      motionDevices
        .map((id) => catalog.motion_devices.find((m) => m.id === id))
        .filter((m): m is MixOptionItem => Boolean(m)),
    [motionDevices, catalog.motion_devices]
  );

  const selectedAudioObjs = useMemo(
    () =>
      audioModes
        .map((id) => catalog.audio_modes.find((a) => a.id === id))
        .filter((a): a is MixOptionItem => Boolean(a)),
    [audioModes, catalog.audio_modes]
  );

  const selectedExtraObjs = useMemo(
    () =>
      selectedExtraSkills
        .map((id) => catalog.extra_skills.find((s) => s.id === id))
        .filter((s): s is ExtraSkillItem => Boolean(s)),
    [selectedExtraSkills, catalog.extra_skills]
  );

  const summaryLine = useMemo(() => {
    const parts: string[] = [];
    if (selectedStyleObjs.length > 0) {
      parts.push(selectedStyleObjs.map((s) => s.name).join(" + "));
    }
    if (selectedFormatObj) parts.push(selectedFormatObj.label);
    if (selectedDeviceObjs.length > 0) {
      parts.push(selectedDeviceObjs.map((d) => d.label.replace(/\s*\([^)]*\)/g, "")).join(" + "));
    }
    if (selectedAudioObjs.length > 0) {
      parts.push(selectedAudioObjs.map((a) => a.label).join(" + "));
    }
    if (selectedExtraObjs.length > 0) {
      parts.push(`+${selectedExtraObjs.length} community skill${selectedExtraObjs.length === 1 ? "" : "s"}`);
    }
    return parts.join(" · ") || "Nothing selected yet";
  }, [selectedStyleObjs, selectedFormatObj, selectedDeviceObjs, selectedAudioObjs, selectedExtraObjs]);

  const hasSelection =
    selectedStyleObjs.length > 0 ||
    Boolean(selectedFormatObj) ||
    selectedDeviceObjs.length > 0 ||
    selectedAudioObjs.length > 0 ||
    selectedExtraObjs.length > 0;

  const buildRecipe = (): StyleRecipe => {
    const skillIds = Array.from(
      new Set([
        "director-storyboard",
        ...selectedStyleObjs.map((s) => s.skill_id || s.id),
        ...selectedExtraObjs.map((e) => e.id),
      ])
    );
    const styleDesc =
      selectedStyleObjs.length === 2
        ? `Blend Primary Style "${selectedStyleObjs[0].name}" (${selectedStyleObjs[0].id}) with Secondary Style "${selectedStyleObjs[1].name}" (${selectedStyleObjs[1].id})`
        : selectedStyleObjs.length === 1
          ? `Primary Style: "${selectedStyleObjs[0].name}" (${selectedStyleObjs[0].id})`
          : "Custom Style Mix";
    const formatDesc = selectedFormatObj
      ? `Output Format: ${selectedFormatObj.label}${selectedFormatObj.detail ? ` (${selectedFormatObj.detail})` : ""}`
      : "Output Format: match the footage and the style";
    const devicesDesc =
      selectedDeviceObjs.length > 0
        ? `Motion Devices: ${selectedDeviceObjs.map((d) => d.label).join(", ")}`
        : "Motion Devices: Choose restrained, high-taste motion devices matching the style";
    const audioDesc =
      selectedAudioObjs.length > 0
        ? `Audio & Voice: ${selectedAudioObjs.map((a) => a.label).join(", ")}`
        : "Audio & Voice: Auto-match project recording & tasteful foley";
    const extraDesc =
      selectedExtraObjs.length > 0
        ? `\n- Community Skills: ${selectedExtraObjs.map((e) => e.name).join(", ")}`
        : "";

    // Brackets and pipes delimit the directive in the chat, so keep them out of names.
    const clean = (s: string) => s.replace(/[[\]|]/g, " ").trim();
    const label = clean(
      selectedStyleObjs.map((s) => s.name).join(" + ") ||
        selectedExtraObjs.map((e) => e.name).join(" + ") ||
        "Custom mix"
    );
    const details = clean(
      [
        "The user chose this look for the project; use it instead of picking another.",
        `- ${styleDesc}`,
        `- ${formatDesc}`,
        `- ${devicesDesc}`,
        `- ${audioDesc}${extraDesc}`,
        `- Skills to load via read_skill: ${skillIds.join(", ")}`,
        "If the project has no footage, voice, script or topic to work from yet, ask for it and stop instead of building or rendering anything.",
      ].join("\n")
    );
    return {
      label,
      directive: `[Style recipe: ${label} | ${details}]\n\n`,
      selection: {
        styles: selectedStyles,
        format: outputFormat,
        motion: motionDevices,
        audio: audioModes,
        extras: selectedExtraSkills,
      },
    };
  };

  if (!open) return null;

  return (
    <div className="sg-backdrop" onClick={onClose} role="dialog" aria-modal="true" aria-label="Styles">
      <div className="sg-drawer" onClick={(e) => e.stopPropagation()}>
        {/* HEADER */}
        <header className="sg-header">
          <div className="sg-header-left">
            <div className="sg-header-copy">
              <strong>Styles</strong>
              <span className="muted">
                Pick a look for this project, or two to blend them. Nothing starts until you send a message to the director.
              </span>
            </div>
          </div>

          <div className="sg-header-right">
            <div className="sg-filter-pills" role="tablist" aria-label="Filter styles">
              {STYLE_FILTERS.map(({ label: tag }) => (
                <button
                  key={tag}
                  type="button"
                  role="tab"
                  aria-selected={formatFilter === tag}
                  className={`sg-filter-pill ${formatFilter === tag ? "active" : ""}`}
                  onClick={() => setFormatFilter(tag)}
                >
                  {tag}
                </button>
              ))}
            </div>
            <button type="button" className="icon-btn" onClick={onClose} title="Close (Esc)" aria-label="Close">
              <X size={16} />
            </button>
          </div>
        </header>

        {/* SCROLLABLE GALLERY + MIX-AND-MATCH BODY */}
        <div className="sg-body">
          {/* SECTION 1: STYLE PREVIEW CARDS GRID */}
          <section className="sg-section">
            <div className="sg-section-head">
              <span className="sg-section-title">
                Looks ({filteredStyles.length})
              </span>
              <span className="sg-section-hint">
                {selectedStyles.length === 0
                  ? "Select a style"
                  : selectedStyles.length === 1
                    ? "Click another to blend two"
                    : "Blending two styles"}
              </span>
            </div>

            <div className="sg-card-grid">
              {filteredStyles.map((st) => {
                const selIdx = selectedStyles.indexOf(st.id);
                const isSelected = selIdx !== -1;
                const imgFailed = Boolean(failedImages[st.id]);
                const imgSrc = st.preview_image.startsWith("http")
                  ? st.preview_image
                  : `${apiBase}${st.preview_image}`;

                return (
                  <button
                    key={st.id}
                    type="button"
                    className={`sg-style-card ${isSelected ? "selected" : ""} ${
                      selIdx === 1 ? "is-blend" : ""
                    }`}
                    onClick={() => toggleStyle(st.id)}
                  >
                    <div className="sg-card-preview">
                      {!imgFailed ? (
                        <img
                          src={imgSrc}
                          alt={`${st.name} style preview`}
                          className="sg-card-img"
                          loading="lazy"
                          onError={() =>
                            setFailedImages((prev) => ({ ...prev, [st.id]: true }))
                          }
                        />
                      ) : (
                        <StyleMiniatureFallback styleItem={st} />
                      )}

                      {isSelected && (
                        <span className={`sg-sel-badge ${selIdx === 1 ? "blend" : "primary"}`}>
                          {selIdx === 0 ? "Selected" : "Blend"}
                        </span>
                      )}

                      <div className="sg-palette-dots" title="Style color palette">
                        {st.palette.slice(0, 4).map((hex, i) => (
                          <span
                            key={`${st.id}-c-${i}`}
                            className="sg-palette-dot"
                            style={{ background: hex }}
                          />
                        ))}
                      </div>
                    </div>

                    <div className="sg-card-info">
                      <div className="sg-card-title-row">
                        <span className="sg-card-name">{st.name}</span>
                      </div>
                      <p className="sg-card-tagline">{st.tagline}</p>
                      <div className="sg-format-pills">
                        {st.formats.map((f) => (
                          <span key={f} className="sg-format-pill">
                            {f}
                          </span>
                        ))}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          </section>

          {/* SECTION 2: MIX-AND-MATCH BAR (ZERO LOCK-IN) */}
          <section className="sg-mix-panel">
            <div className="sg-section-head">
              <span className="sg-section-title">Customize (optional)</span>
              <span className="sg-section-hint">Leave these empty and the director chooses for you</span>
            </div>

            <div className="sg-mix-group">
              <div className="sg-mix-label">Format</div>
              <div className="sg-pill-wrap">
                {catalog.output_formats.map((opt) => {
                  const active = outputFormat === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      className={`sg-mix-pill format ${active ? "active" : ""}`}
                      title={opt.detail}
                      onClick={() => setOutputFormat(active ? "" : opt.id)}
                    >
                      <span>{opt.label}</span>
                      {opt.detail && <span className="sg-pill-sub">{opt.detail}</span>}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="sg-mix-group">
              <div className="sg-mix-label">
                Motion <span className="sg-mix-sub">(pick any)</span>
              </div>
              <div className="sg-pill-wrap">
                {catalog.motion_devices.map((opt) => {
                  const active = motionDevices.includes(opt.id);
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      className={`sg-mix-pill motion ${active ? "active" : ""}`}
                      onClick={() => toggleMulti(opt.id, setMotionDevices)}
                    >
                      {active && <Check size={12} className="sg-pill-check" />}
                      <span>{opt.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="sg-mix-group">
              <div className="sg-mix-label">
                Sound &amp; voice <span className="sg-mix-sub">(pick any)</span>
              </div>
              <div className="sg-pill-wrap">
                {catalog.audio_modes.map((opt) => {
                  const active = audioModes.includes(opt.id);
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      className={`sg-mix-pill audio ${active ? "active" : ""}`}
                      onClick={() => toggleMulti(opt.id, setAudioModes)}
                    >
                      {active && <Check size={12} className="sg-pill-check" />}
                      <span>{opt.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          </section>

          {/* SECTION 3: DISCOVERED COMMUNITY SKILLS (skills/<folder>/SKILL.md) */}
          {catalog.extra_skills.length > 0 && (
            <section className="sg-mix-panel">
              <div className="sg-section-head">
                <span className="sg-section-title">
                  More skills ({catalog.extra_skills.length})
                </span>
                <span className="sg-section-hint">Installed in your skills folder. Add any to this edit.</span>
              </div>
              <div className="sg-extra-grid">
                {catalog.extra_skills.map((sk) => {
                  const active = selectedExtraSkills.includes(sk.id);
                  return (
                    <button
                      key={sk.id}
                      type="button"
                      className={`sg-extra-card ${active ? "active" : ""}`}
                      onClick={() => toggleMulti(sk.id, setSelectedExtraSkills)}
                    >
                      <div className="sg-extra-head">
                        <span className="sg-extra-name">{sk.name}</span>
                        <span className="sg-extra-badge">
                          {active ? <><Check size={11} /> Added</> : <><Plus size={11} /> Add</>}
                        </span>
                      </div>
                      {sk.description && (
                        <p className="sg-extra-desc">{sk.description}</p>
                      )}
                    </button>
                  );
                })}
              </div>
            </section>
          )}
        </div>

        {/* BOTTOM STICKY ACTION BAR */}
        <footer className="sg-footer">
          <div className="sg-summary-wrap">
            <span className="sg-summary-label">Your selection</span>
            <span className="sg-summary-text" title={summaryLine}>
              {summaryLine}
            </span>
          </div>

          <div className="sg-footer-actions">
            <button type="button" className="btn ghost" onClick={handleReset}>
              Reset
            </button>
            <button
              type="button"
              className="btn"
              disabled={!hasSelection}
              title="Adds the style and writes a planning message for you to send"
              onClick={() => {
                onUseStyle(buildRecipe(), true);
                onClose();
              }}
            >
              Use and plan with me
            </button>
            <button
              type="button"
              className="btn primary"
              disabled={!hasSelection}
              title="Adds the style to this project. Nothing starts yet."
              onClick={() => {
                onUseStyle(buildRecipe(), false);
                onClose();
              }}
            >
              <Check size={14} /> Use this style
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
};
