"""
Cutroom Royalty-Free SFX & Music Fetcher
Supports:
  1. Mixkit Free SFX & Stock Music (no API key required, commercial royalty-free)
  2. Freesound.org CC0 API (when FREESOUND_API_KEY is set)
  3. Direct URL download into assets/sfx/ or assets/music/

CLI usage:
  python sfx_fetcher.py search "message notification" --kind sfx --limit 6
  python sfx_fetcher.py download "message notification" --name imessage_ding --kind sfx --out assets/sfx
  python sfx_fetcher.py seed-pack --root /path/to/VideoHarness
"""

import argparse
import json
import os
import re
import subprocess
import sys
import urllib.parse
import urllib.request
from pathlib import Path

UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) CutroomStudio/1.0"


def http_get(url: str, timeout: int = 20) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read()


def verify_audio(path: Path) -> dict | None:
    try:
        out = subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-show_entries",
                "format=duration,size",
                "-of",
                "json",
                str(path),
            ],
            stderr=subprocess.DEVNULL,
        )
        info = json.loads(out.decode("utf-8", errors="ignore"))
        dur = float(info.get("format", {}).get("duration", 0))
        if dur > 0.05:
            return {"duration_sec": round(dur, 2), "size_bytes": path.stat().st_size}
    except Exception:
        pass
    return None


def search_mixkit(query: str, kind: str = "sfx", limit: int = 8) -> list[dict]:
    slug = urllib.parse.quote(query.strip().lower().replace(" ", "-"))
    if kind == "music":
        urls = [
            f"https://mixkit.co/free-stock-music/tag/{slug}/",
            f"https://mixkit.co/free-stock-music/{slug}/",
            "https://mixkit.co/free-stock-music/lo-fi-beats/",
        ]
    else:
        urls = [
            f"https://mixkit.co/free-sound-effects/{slug}/",
            f"https://mixkit.co/free-sound-effects/discover/{slug}/",
        ]

    results = []
    seen = set()
    for page_url in urls:
        try:
            html = http_get(page_url, timeout=15).decode("utf-8", errors="ignore")
        except Exception:
            continue

        # Mixkit embeds data-audio-player-preview-url-value="https://assets.mixkit.co/..."
        # and item titles right next to each card
        cards = re.findall(
            r'data-audio-player-preview-url-value="(https://assets\.mixkit\.co/[^"]+\.(?:mp3|wav))"',
            html,
        )
        titles = re.findall(r'class="item-grid-card__title"[^>]*>\s*([^<]+?)\s*<', html)

        for idx, audio_url in enumerate(cards):
            if audio_url in seen:
                continue
            seen.add(audio_url)
            title = titles[idx].strip() if idx < len(titles) else Path(urllib.parse.urlparse(audio_url).path).stem
            results.append(
                {
                    "source": "mixkit",
                    "license": "Mixkit Free Commercial",
                    "title": title,
                    "url": audio_url,
                    "kind": kind,
                }
            )
            if len(results) >= limit:
                return results
        if results:
            break
    return results


def search_freesound(query: str, limit: int = 8) -> list[dict]:
    api_key = os.environ.get("FREESOUND_API_KEY", "").strip()
    if not api_key:
        return []
    q = urllib.parse.quote(query)
    url = (
        f"https://freesound.org/apiv2/search/text/?query={q}"
        f"&filter=license:%22Creative%20Commons%200%22"
        f"&fields=id,name,duration,previews,license&page_size={limit}&token={api_key}"
    )
    try:
        data = json.loads(http_get(url, timeout=15).decode("utf-8"))
        out = []
        for r in data.get("results", []):
            prev = r.get("previews", {}).get("preview-hq-mp3") or r.get("previews", {}).get("preview-lq-mp3")
            if prev:
                out.append(
                    {
                        "source": "freesound",
                        "license": "CC0",
                        "title": r.get("name", "sound"),
                        "duration_sec": r.get("duration"),
                        "url": prev,
                        "kind": "sfx",
                    }
                )
        return out
    except Exception:
        return []


def search_all(query: str, kind: str = "sfx", limit: int = 8) -> list[dict]:
    res = []
    if kind == "sfx":
        res.extend(search_freesound(query, limit=limit))
    res.extend(search_mixkit(query, kind=kind, limit=limit))
    return res[:limit]


def download_sound(url: str, out_dir: Path, name: str) -> dict:
    out_dir.mkdir(parents=True, exist_ok=True)
    ext = ".wav" if url.lower().endswith(".wav") else ".mp3"
    clean_name = re.sub(r"[^a-zA-Z0-9_-]+", "_", name.strip().lower()).strip("_") or "sfx_clip"
    dest = out_dir / f"{clean_name}{ext}"
    data = http_get(url, timeout=25)
    dest.write_bytes(data)
    meta = verify_audio(dest)
    if not meta:
        dest.unlink(missing_ok=True)
        raise RuntimeError(f"Downloaded file from {url} failed ffprobe audio verification")
    return {"name": clean_name, "file": str(dest), "filename": dest.name, "url": url, **meta}


def seed_creator_pack(root: Path) -> list[dict]:
    sfx_dir = root / "assets" / "sfx"
    music_dir = root / "assets" / "music"
    sfx_dir.mkdir(parents=True, exist_ok=True)
    music_dir.mkdir(parents=True, exist_ok=True)

    sfx_targets = [
        ("imessage_ding_real", "notification"),
        ("whoosh_real", "whoosh"),
        ("camera_shutter_real", "camera"),
        ("pop_real", "pop"),
        ("boom_impact_real", "impact"),
        ("typing_click", "keyboard"),
        ("cash_register", "cash"),
        ("bell_ding", "bell"),
        ("swoosh_transition", "swoosh"),
        ("glitch_cut", "glitch"),
    ]
    music_targets = [
        ("lofi_founder_beat", "lo-fi-beats"),
        ("tech_minimal_bed", "technology"),
    ]

    downloaded = []
    for name, q in sfx_targets:
        matches = search_all(q, kind="sfx", limit=3)
        for m in matches:
            try:
                info = download_sound(m["url"], sfx_dir, name)
                info["source"] = m["source"]
                info["title"] = m["title"]
                downloaded.append(info)
                break
            except Exception:
                continue

    for name, q in music_targets:
        matches = search_mixkit(q, kind="music", limit=3)
        for m in matches:
            try:
                info = download_sound(m["url"], music_dir, name)
                info["source"] = m["source"]
                info["title"] = m["title"]
                downloaded.append(info)
                break
            except Exception:
                continue

    return downloaded


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)

    s = sub.add_parser("search")
    s.add_argument("query")
    s.add_argument("--kind", default="sfx", choices=["sfx", "music"])
    s.add_argument("--limit", type=int, default=8)

    d = sub.add_parser("download")
    d.add_argument("query_or_url")
    d.add_argument("--name", required=True)
    d.add_argument("--kind", default="sfx", choices=["sfx", "music"])
    d.add_argument("--out", required=True)

    sp = sub.add_parser("seed-pack")
    sp.add_argument("--root", required=True)

    args = p.parse_args()
    if args.cmd == "search":
        print(json.dumps({"ok": True, "results": search_all(args.query, args.kind, args.limit)}, indent=2))
    elif args.cmd == "download":
        target = args.query_or_url.strip()
        url = target
        meta_title = args.name
        source = "direct"
        if not (target.startswith("http://") or target.startswith("https://")):
            matches = search_all(target, kind=args.kind, limit=3)
            if not matches:
                print(json.dumps({"ok": False, "error": f"No royalty-free {args.kind} found for '{target}'"}))
                sys.exit(1)
            url = matches[0]["url"]
            meta_title = matches[0]["title"]
            source = matches[0]["source"]
        info = download_sound(url, Path(args.out), args.name)
        info["title"] = meta_title
        info["source"] = source
        print(json.dumps({"ok": True, **info}, indent=2))
    elif args.cmd == "seed-pack":
        items = seed_creator_pack(Path(args.root))
        print(json.dumps({"ok": True, "count": len(items), "downloaded": items}, indent=2))


if __name__ == "__main__":
    main()
