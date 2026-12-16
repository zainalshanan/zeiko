#!/usr/bin/env python3
"""
Cutroom Unified Stock Media & HD B-Roll Fetcher (fetch_stock.py).

Sources real HD stock videos and photography into `<project>/assets/stock/`:
  1. Pexels API (HD stock video + photo) when `PEXELS_API_KEY` is configured.
  2. Pixabay API (HD stock video + photo) when `PIXABAY_API_KEY` is configured.
  3. Zero-key fallback: NASA Image & Video Library + Openverse / Wikimedia Commons
     so every creator gets real, non-watermarked B-roll even with zero API keys.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import urllib.parse
import urllib.request
from pathlib import Path


def slugify(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_")[:42] or "clip"


def http_json(url: str, headers: dict[str, str] | None = None, timeout: int = 15) -> dict:
    hdrs = {"User-Agent": "Cutroom-Studio/1.0"}
    if headers:
        hdrs.update(headers)
    req = urllib.request.Request(url, headers=hdrs)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8", errors="ignore"))


def download_file(url: str, dest: Path, headers: dict[str, str] | None = None, timeout: int = 35) -> int:
    hdrs = {"User-Agent": "Cutroom-Studio/1.0"}
    if headers:
        hdrs.update(headers)
    req = urllib.request.Request(url, headers=hdrs)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        data = resp.read()
    dest.write_bytes(data)
    return len(data)


def fetch_pexels(query: str, kind: str, orientation: str, per_query: int, out_dir: Path, api_key: str) -> list[dict]:
    items: list[dict] = []
    headers = {"Authorization": api_key}
    ori_param = f"&orientation={urllib.parse.quote(orientation)}" if orientation in ("landscape", "portrait", "square") else ""
    if kind == "video":
        url = f"https://api.pexels.com/videos/search?query={urllib.parse.quote(query)}&per_page={per_query}{ori_param}"
        data = http_json(url, headers=headers)
        for idx, vid in enumerate(data.get("videos") or []):
            files = sorted(
                [f for f in (vid.get("video_files") or []) if f.get("file_type") == "video/mp4" and f.get("link")],
                key=lambda f: abs((f.get("width") or 1280) - 1280),
            )
            if not files:
                continue
            chosen = files[0]
            fname = f"pexels_{slugify(query)}_{idx + 1}.mp4"
            dest = out_dir / fname
            size = download_file(chosen["link"], dest)
            items.append({
                "provider": "pexels",
                "kind": "video",
                "query": query,
                "file": f"assets/stock/{fname}",
                "absolute_path": str(dest),
                "width": chosen.get("width"),
                "height": chosen.get("height"),
                "duration_sec": vid.get("duration"),
                "bytes": size,
            })
    else:
        url = f"https://api.pexels.com/v1/search?query={urllib.parse.quote(query)}&per_page={per_query}{ori_param}"
        data = http_json(url, headers=headers)
        for idx, ph in enumerate(data.get("photos") or []):
            link = (ph.get("src") or {}).get("large2x") or (ph.get("src") or {}).get("large")
            if not link:
                continue
            fname = f"pexels_{slugify(query)}_{idx + 1}.jpg"
            dest = out_dir / fname
            size = download_file(link, dest)
            items.append({
                "provider": "pexels",
                "kind": "image",
                "query": query,
                "file": f"assets/stock/{fname}",
                "absolute_path": str(dest),
                "width": ph.get("width"),
                "height": ph.get("height"),
                "bytes": size,
            })
    return items


def fetch_pixabay(query: str, kind: str, orientation: str, per_query: int, out_dir: Path, api_key: str) -> list[dict]:
    items: list[dict] = []
    if kind == "video":
        url = f"https://pixabay.com/api/videos/?key={urllib.parse.quote(api_key)}&q={urllib.parse.quote(query)}&per_page={max(3, per_query)}"
        data = http_json(url)
        for idx, hit in enumerate((data.get("hits") or [])[:per_query]):
            vids = hit.get("videos") or {}
            chosen = vids.get("medium") or vids.get("large") or vids.get("small")
            if not chosen or not chosen.get("url"):
                continue
            fname = f"pixabay_{slugify(query)}_{idx + 1}.mp4"
            dest = out_dir / fname
            size = download_file(chosen["url"], dest)
            items.append({
                "provider": "pixabay",
                "kind": "video",
                "query": query,
                "file": f"assets/stock/{fname}",
                "absolute_path": str(dest),
                "width": chosen.get("width"),
                "height": chosen.get("height"),
                "duration_sec": hit.get("duration"),
                "bytes": size,
            })
    else:
        ori = "vertical" if orientation == "portrait" else ("horizontal" if orientation == "landscape" else "all")
        url = f"https://pixabay.com/api/?key={urllib.parse.quote(api_key)}&q={urllib.parse.quote(query)}&orientation={ori}&per_page={max(3, per_query)}"
        data = http_json(url)
        for idx, hit in enumerate((data.get("hits") or [])[:per_query]):
            link = hit.get("largeImageURL") or hit.get("webformatURL")
            if not link:
                continue
            fname = f"pixabay_{slugify(query)}_{idx + 1}.jpg"
            dest = out_dir / fname
            size = download_file(link, dest)
            items.append({
                "provider": "pixabay",
                "kind": "image",
                "query": query,
                "file": f"assets/stock/{fname}",
                "absolute_path": str(dest),
                "width": hit.get("imageWidth"),
                "height": hit.get("imageHeight"),
                "bytes": size,
            })
    return items


def fetch_open_fallback(query: str, kind: str, per_query: int, out_dir: Path) -> list[dict]:
    """Zero-key CC0/public-domain fallback via Openverse (images) & Wikimedia Commons."""
    items: list[dict] = []
    if kind == "video":
        # NASA public-domain video search works great for tech/space/science/earth shots
        try:
            nasa_url = f"https://images-api.nasa.gov/search?q={urllib.parse.quote(query)}&media_type=video"
            data = http_json(nasa_url)
            for idx, item in enumerate(((data.get("collection") or {}).get("items") or [])[:per_query]):
                asset_href = item.get("href")
                if not asset_href:
                    continue
                assets = http_json(asset_href)
                mp4 = next((u for u in assets if isinstance(u, str) and u.lower().endswith("~medium.mp4")), None) or next(
                    (u for u in assets if isinstance(u, str) and u.lower().endswith(".mp4")), None
                )
                if not mp4:
                    continue
                fname = f"nasa_{slugify(query)}_{idx + 1}.mp4"
                dest = out_dir / fname
                size = download_file(mp4, dest)
                items.append({
                    "provider": "nasa-public-domain",
                    "kind": "video",
                    "query": query,
                    "file": f"assets/stock/{fname}",
                    "absolute_path": str(dest),
                    "bytes": size,
                })
        except Exception:
            pass
    if items:
        return items

    # Openverse public-domain / CC image search (zero API key required)
    try:
        ov_url = f"https://api.openverse.org/v1/images/?q={urllib.parse.quote(query)}&page_size={max(4, per_query * 2)}"
        data = http_json(ov_url)
        for idx, res in enumerate(data.get("results") or []):
            if len(items) >= per_query:
                break
            link = res.get("url")
            if not link or not any(link.lower().split("?")[0].endswith(ext) for ext in (".jpg", ".jpeg", ".png", ".webp")):
                continue
            ext = Path(urllib.parse.urlparse(link).path).suffix.lower() or ".jpg"
            fname = f"openverse_{slugify(query)}_{len(items) + 1}{ext}"
            dest = out_dir / fname
            try:
                size = download_file(link, dest)
                if size < 4096:
                    dest.unlink(missing_ok=True)
                    continue
                items.append({
                    "provider": "openverse",
                    "kind": "image",
                    "query": query,
                    "file": f"assets/stock/{fname}",
                    "absolute_path": str(dest),
                    "width": res.get("width"),
                    "height": res.get("height"),
                    "license": res.get("license"),
                    "bytes": size,
                })
            except Exception:
                dest.unlink(missing_ok=True)
    except Exception:
        pass
    return items


def main() -> None:
    parser = argparse.ArgumentParser(description="Fetch HD stock video/photos (Pexels, Pixabay, Openverse/NASA).")
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--queries", required=True)
    parser.add_argument("--kind", default="video", choices=["video", "image"])
    parser.add_argument("--orientation", default="landscape", choices=["landscape", "portrait", "square", "any"])
    parser.add_argument("--per-query", type=int, default=2)
    args = parser.parse_args()

    out_dir = Path(args.out_dir[4:] if args.out_dir.startswith("\\\\?\\") else args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    pexels_key = os.environ.get("PEXELS_API_KEY", "").strip()
    pixabay_key = os.environ.get("PIXABAY_API_KEY", "").strip()

    try:
        try:
            queries = json.loads(args.queries)
        except json.JSONDecodeError:
            raw_q = args.queries.strip().strip("[]")
            queries = [p.strip().strip("\"'") for p in raw_q.split(",") if p.strip()]
        if isinstance(queries, str):
            queries = [queries]

        downloaded: list[dict] = []
        notes: list[str] = []
        if not pexels_key and not pixabay_key:
            notes.append("No PEXELS_API_KEY or PIXABAY_API_KEY set; using zero-key public-domain fallback (NASA Video + Openverse).")

        for q in queries[:10]:
            q_str = str(q).strip()
            if not q_str:
                continue
            hits: list[dict] = []
            if pexels_key:
                try:
                    hits = fetch_pexels(q_str, args.kind, args.orientation, args.per_query, out_dir, pexels_key)
                except Exception as exc:
                    notes.append(f"Pexels failed for '{q_str}': {exc}")
            if not hits and pixabay_key:
                try:
                    hits = fetch_pixabay(q_str, args.kind, args.orientation, args.per_query, out_dir, pixabay_key)
                except Exception as exc:
                    notes.append(f"Pixabay failed for '{q_str}': {exc}")
            if not hits:
                hits = fetch_open_fallback(q_str, args.kind, args.per_query, out_dir)
            downloaded.extend(hits)

        sys.stdout.write(
            json.dumps(
                {
                    "ok": len(downloaded) > 0,
                    "count": len(downloaded),
                    "items": downloaded,
                    "notes": notes,
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}) + "\n")
        sys.exit(1)


if __name__ == "__main__":
    main()
