#!/usr/bin/env python3
"""
Cutroom Wikimedia Commons Asset & Attribution Fetcher (fetch_wikimedia.py).

Sequentially queries Wikimedia Commons (`action=query&generator=search&gsrnamespace=6`)
with a polite User-Agent, filters to public-domain and Creative Commons JPEG/PNG/WEBP
images, downloads thumbnails sequentially (avoiding HTTP 429 rate limits), and writes
both `credits.json` and `IMAGE_CREDITS.md` with exact author/license/URL attribution.

Prints a single valid JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import html
import json
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

API_URL = "https://commons.wikimedia.org/w/api.php"
USER_AGENT = "CutroomVideoHarness/1.0 (https://github.com/cutroom; local-media-tool) Python/urllib"
ALLOWED_MIMES = {"image/jpeg": ".jpg", "image/png": ".png", "image/webp": ".webp"}


def strip_win_prefix(p: str) -> str:
    return p[4:] if p.startswith("\\\\?\\") else p


def log(msg: str) -> None:
    print(f"[fetch_wikimedia] {msg}", file=sys.stderr)


def strip_html(raw: str) -> str:
    if not raw:
        return ""
    text = re.sub(r"<[^>]+>", " ", raw)
    text = html.unescape(text)
    return re.sub(r"\s+", " ", text).strip()


def slugify(name: str, max_len: int = 56) -> str:
    cleaned = re.sub(r"[^a-zA-Z0-9_-]+", "_", name.strip().lower()).strip("_")
    return (cleaned[:max_len].strip("_")) or "wikimedia_img"


def is_open_license(short_name: str, usage_terms: str) -> bool:
    combined = f"{short_name} {usage_terms}".lower()
    if not combined.strip():
        return False
    # Reject explicitly non-free or restricted images
    if "fair use" in combined or "non-free" in combined or "copyrighted" in combined and "creative commons" not in combined:
        return False
    allowed_tokens = (
        "public domain",
        "pd-",
        "pd ",
        "pdm",
        "cc0",
        "cc-zero",
        "cc by",
        "cc-by",
        "creative commons",
    )
    return any(tok in combined for tok in allowed_tokens)


def http_get_with_retry(url: str, timeout: int = 25, retries: int = 3) -> bytes:
    last_err: Exception | None = None
    for attempt in range(retries):
        req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "*/*"})
        try:
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                return resp.read()
        except urllib.error.HTTPError as exc:
            last_err = exc
            if exc.code in (429, 503, 502):
                retry_after = exc.headers.get("Retry-After")
                wait = float(retry_after) if retry_after and retry_after.isdigit() else (1.5 * (attempt + 1))
                log(f"HTTP {exc.code} on {url[:80]}... sleeping {wait:.1f}s")
                time.sleep(min(10.0, wait))
                continue
            raise
        except Exception as exc:
            last_err = exc
            time.sleep(1.0 * (attempt + 1))
    raise RuntimeError(f"HTTP request failed after {retries} attempts: {last_err}")


def parse_queries(raw: str) -> list[str]:
    s = raw.strip()
    if not s:
        return []
    if s.startswith("["):
        try:
            arr = json.loads(s)
            if isinstance(arr, list):
                return [str(q).strip() for q in arr if str(q).strip()]
        except Exception:
            pass
    return [part.strip() for part in s.split(",") if part.strip()]


def search_commons(query: str, limit: int) -> list[dict]:
    params = {
        "action": "query",
        "format": "json",
        "generator": "search",
        "gsrnamespace": "6",
        "gsrsearch": query,
        "gsrlimit": str(min(30, max(limit * 3, 10))),
        "prop": "imageinfo",
        "iiprop": "url|mime|size|extmetadata",
        "iiurlwidth": "1280",
    }
    url = f"{API_URL}?{urllib.parse.urlencode(params)}"
    data = json.loads(http_get_with_retry(url).decode("utf-8", errors="ignore"))
    pages = data.get("query", {}).get("pages", {})
    if not isinstance(pages, dict):
        return []

    # Sort by search index if available
    items = sorted(pages.values(), key=lambda p: p.get("index", 9999))
    candidates: list[dict] = []
    for page in items:
        title = str(page.get("title", ""))
        infos = page.get("imageinfo") or []
        if not infos:
            continue
        info = infos[0]
        mime = str(info.get("mime", "")).lower()
        if mime not in ALLOWED_MIMES:
            continue
        width = int(info.get("width", 0) or 0)
        height = int(info.get("height", 0) or 0)
        if width < 320 or height < 240:
            continue
        meta = info.get("extmetadata") or {}
        lic_short = strip_html(str(meta.get("LicenseShortName", {}).get("value", "")))
        usage_terms = strip_html(str(meta.get("UsageTerms", {}).get("value", "")))
        if not is_open_license(lic_short, usage_terms):
            continue
        artist = strip_html(str(meta.get("Artist", {}).get("value", ""))) or "Unknown / Wikimedia Commons contributor"
        lic_url = strip_html(str(meta.get("LicenseUrl", {}).get("value", "")))
        desc = strip_html(str(meta.get("ImageDescription", {}).get("value", "")))[:200]
        download_url = str(info.get("thumburl") or info.get("url") or "")
        if not download_url:
            continue
        candidates.append(
            {
                "title": title,
                "query": query,
                "mime": mime,
                "ext": ALLOWED_MIMES[mime],
                "width": int(info.get("thumbwidth") or width),
                "height": int(info.get("thumbheight") or height),
                "download_url": download_url,
                "source_url": str(info.get("descriptionurl") or info.get("url") or ""),
                "author": artist,
                "license": lic_short or usage_terms or "Public Domain / CC",
                "license_url": lic_url,
                "description": desc,
            }
        )
    return candidates


def write_credits_md(credits_md: Path, records: list[dict]) -> None:
    lines = [
        "# Wikimedia Commons Image Credits",
        "",
        "| File | Query | Author | License | Source |",
        "|------|-------|--------|---------|--------|",
    ]
    for r in records:
        fname = r["filename"]
        q = r["query"].replace("|", "/")
        author = r["author"].replace("|", "/")[:80]
        lic = r["license"].replace("|", "/")
        if r.get("license_url"):
            lic = f"[{lic}]({r['license_url']})"
        src = f"[Commons]({r['source_url']})" if r.get("source_url") else ""
        lines.append(f"| `{fname}` | {q} | {author} | {lic} | {src} |")
    lines.append("")
    credits_md.write_text("\n".join(lines), encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description="Cutroom Wikimedia Commons sequential image fetcher.")
    parser.add_argument("--out-dir", required=True, help="Output directory for downloaded images and credits.")
    parser.add_argument("--queries", required=True, help="JSON array or comma-separated list of search queries.")
    parser.add_argument("--per-query", type=int, default=4, help="Max images to download per query (default: 4).")
    args = parser.parse_args()

    try:
        out_dir = Path(strip_win_prefix(args.out_dir)).resolve()
        out_dir.mkdir(parents=True, exist_ok=True)
        queries = parse_queries(args.queries)
        if not queries:
            raise ValueError("No valid queries provided in --queries.")

        per_query = max(1, min(20, int(args.per_query)))
        seen_titles: set[str] = set()
        records: list[dict] = []
        downloaded_files: list[str] = []

        for q_idx, query in enumerate(queries):
            if q_idx > 0:
                time.sleep(0.4)
            try:
                candidates = search_commons(query, per_query)
            except Exception as exc:
                log(f"Search failed for '{query}': {exc}")
                continue

            got_for_q = 0
            q_slug = slugify(query, max_len=28)
            for cand in candidates:
                if got_for_q >= per_query:
                    break
                if cand["title"] in seen_titles:
                    continue
                seen_titles.add(cand["title"])

                stem = slugify(Path(cand["title"].replace("File:", "")).stem, max_len=36)
                filename = f"{q_slug}_{got_for_q + 1:02d}_{stem}{cand['ext']}"
                dest = out_dir / filename

                try:
                    time.sleep(0.35)
                    blob = http_get_with_retry(cand["download_url"], timeout=25, retries=3)
                    if len(blob) < 1024:
                        continue
                    dest.write_bytes(blob)
                    got_for_q += 1
                    downloaded_files.append(str(dest))
                    records.append(
                        {
                            "filename": filename,
                            "path": str(dest),
                            "query": query,
                            "title": cand["title"],
                            "author": cand["author"],
                            "license": cand["license"],
                            "license_url": cand["license_url"],
                            "source_url": cand["source_url"],
                            "download_url": cand["download_url"],
                            "width": cand["width"],
                            "height": cand["height"],
                            "description": cand["description"],
                        }
                    )
                except Exception as exc:
                    log(f"Download failed for {cand['title']}: {exc}")
                    continue

        credits_json = out_dir / "credits.json"
        credits_md = out_dir / "IMAGE_CREDITS.md"
        credits_json.write_text(json.dumps({"count": len(records), "images": records}, indent=2), encoding="utf-8")
        write_credits_md(credits_md, records)

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "downloaded_count": len(records),
                    "files": downloaded_files,
                    "credits_json": str(credits_json),
                    "credits_md": str(credits_md),
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(
            json.dumps(
                {
                    "ok": False,
                    "downloaded_count": 0,
                    "files": [],
                    "credits_json": None,
                    "credits_md": None,
                    "error": str(exc),
                }
            )
            + "\n"
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
