#!/usr/bin/env python3
"""
Cutroom Zero-Key SVG Icon & Vector Asset Fetcher (icon_fetcher.py).

Queries the public Iconify API (Lucide, Tabler, Phosphor, Solar, MDI — 200k+ open-source SVGs)
and saves crisp local `.svg` files into `<project>/assets/icons/` so motion scenes depict real
visual objects instead of plain boxes of words.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import urllib.parse
import urllib.request
from pathlib import Path

PREFERRED_PREFIXES = ["lucide", "tabler", "ph", "solar", "mdi", "heroicons"]


def slugify(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_")[:48] or "icon"


def http_get(url: str, timeout: int = 12) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "Cutroom-Studio/1.0"})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read()


def fetch_one(query: str, out_dir: Path, prefix: str, color: str) -> dict:
    # Allow direct `prefix:name` (e.g. `lucide:wifi`) or free-text search (`"submarine cable"`).
    chosen_icon = None
    if ":" in query and " " not in query.strip():
        chosen_icon = query.strip()
    else:
        qs = urllib.parse.urlencode(
            {
                "query": query,
                "limit": 12,
                **({"prefix": prefix} if prefix else {}),
            }
        )
        raw = http_get(f"https://api.iconify.design/search?{qs}")
        data = json.loads(raw.decode("utf-8", errors="ignore"))
        icons = data.get("icons") or []
        if icons:
            # Prefer clean, uniform stroke icon packs (lucide -> tabler -> phosphor -> others)
            for pref in PREFERRED_PREFIXES:
                hit = next((ic for ic in icons if ic.startswith(f"{pref}:")), None)
                if hit:
                    chosen_icon = hit
                    break
            if not chosen_icon:
                chosen_icon = icons[0]

    if not chosen_icon or ":" not in chosen_icon:
        return {"query": query, "ok": False, "error": f"No SVG icon found for '{query}'"}

    ic_prefix, ic_name = chosen_icon.split(":", 1)
    svg_params = {}
    if color:
        svg_params["color"] = color
    q_tail = f"?{urllib.parse.urlencode(svg_params)}" if svg_params else ""
    svg_url = f"https://api.iconify.design/{urllib.parse.quote(ic_prefix)}/{urllib.parse.quote(ic_name)}.svg{q_tail}"
    svg_bytes = http_get(svg_url)
    svg_text = svg_bytes.decode("utf-8", errors="ignore").strip()
    if "<svg" not in svg_text:
        return {"query": query, "ok": False, "error": f"Invalid SVG response for '{chosen_icon}'"}

    fname = f"{slugify(query)}.svg"
    out_path = out_dir / fname
    out_path.write_text(svg_text, encoding="utf-8")

    return {
        "query": query,
        "ok": True,
        "icon": chosen_icon,
        "file": f"assets/icons/{fname}",
        "absolute_path": str(out_path),
        "bytes": len(svg_bytes),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Fetch clean open-source SVG icons via Iconify.")
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--queries", required=True, help="JSON array of search terms or 'prefix:name' IDs.")
    parser.add_argument("--prefix", default="", help="Optional icon set prefix (e.g. lucide, tabler, ph).")
    parser.add_argument("--color", default="", help="Optional hex color (e.g. #1D4ED8).")
    args = parser.parse_args()

    out_dir = Path(args.out_dir[4:] if args.out_dir.startswith("\\\\?\\") else args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    try:
        try:
            queries = json.loads(args.queries)
        except json.JSONDecodeError:
            # Fallback for shell-stripped brackets or comma-separated lists (e.g. PowerShell 5.1)
            raw_q = args.queries.strip().strip("[]")
            queries = [part.strip().strip("\"'") for part in raw_q.split(",") if part.strip()]
        if isinstance(queries, str):
            queries = [queries]
        results = []
        for q in queries[:20]:
            try:
                results.append(fetch_one(str(q).strip(), out_dir, args.prefix.strip(), args.color.strip()))
            except Exception as exc:
                results.append({"query": str(q), "ok": False, "error": str(exc)})
        ok_count = sum(1 for r in results if r.get("ok"))
        sys.stdout.write(json.dumps({"ok": ok_count > 0, "count": ok_count, "icons": results}) + "\n")
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}) + "\n")
        sys.exit(1)


if __name__ == "__main__":
    main()
