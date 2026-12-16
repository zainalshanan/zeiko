export type LocalFileKind = "folder" | "video" | "audio" | "image" | "text" | "pdf" | "file";

export interface ResolvedLocalPath {
  /** Original raw text / href as authored in markdown. */
  raw: string;
  /** Cleaned path without file:// scheme, quotes, or trailing :line/#L suffixes. */
  path: string;
  /** Short readable label for chips (preserves line suffix when present). */
  displayLabel: string;
  isFolder: boolean;
  kind: LocalFileKind;
  line?: number;
}

const VIDEO_EXTS = new Set(["mp4", "mov", "webm", "mkv", "m4v"]);
const AUDIO_EXTS = new Set(["mp3", "wav", "m4a", "ogg", "flac", "aac"]);
const IMAGE_EXTS = new Set(["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"]);
const TEXT_EXTS = new Set([
  "json",
  "md",
  "markdown",
  "txt",
  "html",
  "htm",
  "css",
  "js",
  "mjs",
  "cjs",
  "ts",
  "tsx",
  "jsx",
  "py",
  "rs",
  "toml",
  "yaml",
  "yml",
  "srt",
  "ass",
  "vtt",
  "csv",
  "xml",
  "sh",
  "ps1",
  "cmd",
  "bat",
  "log",
  "otio",
]);

const KNOWN_EXTS = new Set<string>([
  ...VIDEO_EXTS,
  ...AUDIO_EXTS,
  ...IMAGE_EXTS,
  ...TEXT_EXTS,
  "pdf",
  "zip",
]);

const KNOWN_ROOT_DIRS = new Set([
  "renders",
  "raw",
  "scenes",
  "slides",
  "covers",
  "qa",
  "assets",
  "variants",
  "ads",
  "logs",
  "projects",
  "skills",
  "apps",
  "crates",
  "workers",
  "src",
  "public",
  "scripts",
  "docs",
  "sdk",
]);

const EXTERNAL_SCHEME_RE = /^(https?:|mailto:|tel:|data:|javascript:|blob:)/i;
const WIN_ABS_RE = /^[A-Za-z]:[\\/]/;
const UNIX_ABS_ROOT_RE = /^(\/(?:Users|home|mnt|tmp|var|opt|etc|Volumes|private|root)\/|~\/)/;
const RATIO_OR_PAIR_RE = /^(\d+\/\d+|[A-Za-z]{1,4}\/[A-Za-z]{1,4})$/;

function extractExtension(p: string): string {
  const clean = p.replace(/[\\/]+$/, "");
  const base = clean.split(/[\\/]/).pop() ?? "";
  const dot = base.lastIndexOf(".");
  if (dot <= 0 || dot === base.length - 1) return "";
  return base.slice(dot + 1).toLowerCase();
}

export function classifyLocalPathKind(p: string, explicitFolder: boolean): LocalFileKind {
  if (explicitFolder || /[\\/]$/.test(p)) return "folder";
  const ext = extractExtension(p);
  if (!ext) {
    const first = p.replace(/^\.[\\/]/, "").split(/[\\/]/)[0]?.toLowerCase() ?? "";
    if (KNOWN_ROOT_DIRS.has(first)) return "folder";
    return "file";
  }
  if (VIDEO_EXTS.has(ext)) return "video";
  if (AUDIO_EXTS.has(ext)) return "audio";
  if (IMAGE_EXTS.has(ext)) return "image";
  if (ext === "pdf") return "pdf";
  if (TEXT_EXTS.has(ext)) return "text";
  return "file";
}

function stripFileScheme(input: string): string {
  let s = input.trim();
  if (/^file:\/\//i.test(s)) {
    s = s.replace(/^file:\/\//i, "");
    try {
      s = decodeURIComponent(s);
    } catch {
      // Keep raw if malformed percent-encoding
    }
    // Windows `file:///C:/foo` -> `C:/foo`
    if (/^\/[A-Za-z]:[\\/]/.test(s)) {
      s = s.slice(1);
    }
  }
  return s;
}

function splitLineSuffix(input: string): { path: string; line?: number } {
  let p = input;
  let line: number | undefined;

  const hashMatch = p.match(/#L(\d+)(?:-L?\d+)?$/i);
  if (hashMatch) {
    line = Number(hashMatch[1]);
    p = p.slice(0, hashMatch.index);
  }

  // Strip `:line` or `:line:col` while preserving Windows drive `C:\...`
  const colonMatch = p.match(/^(.+?):(\d+)(?::(\d+))?$/);
  if (colonMatch && colonMatch[1].length > 1) {
    const candidateBase = colonMatch[1];
    // Avoid matching `9:16` or `16:9`
    if (!/^\d+$/.test(candidateBase)) {
      p = candidateBase;
      if (line === undefined) line = Number(colonMatch[2]);
    }
  }

  return { path: p, line };
}

function buildResolved(raw: string, normalized: string, line?: number): ResolvedLocalPath {
  const isTrailingSlash = /[\\/]$/.test(normalized);
  const ext = extractExtension(normalized);
  const segs = normalized.replace(/[\\/]+$/, "").split(/[\\/]/).filter(Boolean);
  const isFolder = isTrailingSlash || (!ext && segs.length > 0 && KNOWN_ROOT_DIRS.has(segs[0].toLowerCase()));
  const kind = classifyLocalPathKind(normalized, isFolder);

  // Compact readable display label: keep relative paths intact, shorten deep absolute paths to last 2-3 segments
  let displayLabel = normalized;
  if (WIN_ABS_RE.test(normalized) || normalized.startsWith("/")) {
    const tail = segs.slice(-2).join("/");
    displayLabel = isFolder && tail ? `${tail}/` : tail || normalized;
  }
  if (line !== undefined) {
    displayLabel = `${displayLabel}:${line}`;
  }

  return {
    raw,
    path: normalized,
    displayLabel,
    isFolder,
    kind,
    line,
  };
}

/**
 * Resolve a markdown link `href` (`[label](target)`) to a local file/folder target, or `null` if external.
 */
export function resolveMarkdownHrefTarget(href: string | undefined): ResolvedLocalPath | null {
  if (!href) return null;
  const trimmed = href.trim();
  if (!trimmed || trimmed.startsWith("#") || EXTERNAL_SCHEME_RE.test(trimmed)) {
    return null;
  }
  const unschemed = stripFileScheme(trimmed);
  const { path, line } = splitLineSuffix(unschemed);
  const clean = path.trim();
  if (!clean) return null;
  return buildResolved(trimmed, clean, line);
}

/**
 * Classify whether an inline code token (`` `...` ``) refers to a local file or folder path
 * (modeled after T3 Code's `markdownLinks.ts`).
 */
export function resolveInlineCodeFileTarget(text: string): ResolvedLocalPath | null {
  const raw = text.trim();
  if (!raw || raw.length > 260 || /[\r\n]/.test(raw)) return null;
  if (EXTERNAL_SCHEME_RE.test(raw)) return null;
  // Reject shell pipelines, flags, expressions, or key:value pairs
  if (/^-{1,2}[A-Za-z]/.test(raw)) return null;
  if (/[|;&<>`$*?]/.test(raw)) return null;
  if (/:\s/.test(raw)) return null;
  if (RATIO_OR_PAIR_RE.test(raw)) return null;

  const isFileUri = /^file:\/\//i.test(raw);
  const unschemed = stripFileScheme(raw);
  const { path, line } = splitLineSuffix(unschemed);
  const clean = path.trim();
  if (!clean) return null;

  // 1. Explicit file:// URI or absolute local path
  if (isFileUri || WIN_ABS_RE.test(clean) || UNIX_ABS_ROOT_RE.test(clean)) {
    return buildResolved(raw, clean, line);
  }

  // Reject spaces in relative paths unless they start with a known project folder
  const normalizedSlash = clean.replace(/\\/g, "/");
  const strippedDot = normalizedSlash.replace(/^\.\//, "");
  const firstSeg = strippedDot.split("/")[0]?.toLowerCase() ?? "";
  const hasSlash = normalizedSlash.includes("/");
  const hasTrailingSlash = normalizedSlash.endsWith("/");
  const ext = extractExtension(normalizedSlash);

  if (/\s/.test(clean) && !KNOWN_ROOT_DIRS.has(firstSeg)) {
    return null;
  }

  // 2. Explicit trailing slash folder like `assets/brand/` or `renders/`
  if (hasTrailingSlash) {
    if (KNOWN_ROOT_DIRS.has(firstSeg)) {
      return buildResolved(raw, normalizedSlash, line);
    }
    // Multi-segment folder path without weird punctuation (e.g. `foo/bar/`)
    if (
      normalizedSlash.split("/").filter(Boolean).length >= 2 &&
      /^[A-Za-z0-9._\-/]+$/.test(normalizedSlash)
    ) {
      return buildResolved(raw, normalizedSlash, line);
    }
    return null;
  }

  // 3. Relative path with directory separator (`renders/foo.mp4`, `scenes/beat_01/index.html`, `qa/contact_01.png`)
  if (hasSlash) {
    if (KNOWN_ROOT_DIRS.has(firstSeg)) {
      return buildResolved(raw, normalizedSlash, line);
    }
    if (ext && KNOWN_EXTS.has(ext) && /^[A-Za-z0-9._\-/]+$/.test(normalizedSlash)) {
      return buildResolved(raw, normalizedSlash, line);
    }
    return null;
  }

  // 4. Root-level file with recognized extension (`edit_plan.json`, `words.json`, `script.md`, `output.mp4`)
  if (ext && KNOWN_EXTS.has(ext) && /^[A-Za-z0-9._\-]+$/.test(clean) && !clean.startsWith(".")) {
    return buildResolved(raw, clean, line);
  }

  return null;
}

/**
 * Rewrite local markdown image `src` into Cutroom's local raw-file URL so `![...](qa/contact_01.png)` renders inline.
 */
export function resolveMarkdownImageSrc(
  src: string | undefined,
  apiBase: string,
  projectName: string
): string | undefined {
  if (!src) return undefined;
  const trimmed = src.trim();
  if (!trimmed) return undefined;
  if (EXTERNAL_SCHEME_RE.test(trimmed)) return trimmed;
  if (!projectName) return trimmed;
  const unschemed = stripFileScheme(trimmed);
  return `${apiBase}/api/projects/${encodeURIComponent(projectName)}/file-raw?path=${encodeURIComponent(unschemed)}`;
}
