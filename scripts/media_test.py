"""Runs the real media features on this machine and checks the results: scene graphics and cut-outs (graphics
card against processor), voice, transcription, zooms, words behind the speaker, final render.

    target/release/zeiko setup ffmpeg browser voice
    workers/py/.venv/<bin|Scripts>/python scripts/media_test.py <portrait.png>
"""
import json, os, shutil, subprocess, sys, tempfile, time
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
EXE = ".exe" if os.name == "nt" else ""
TMP = Path(tempfile.mkdtemp(prefix="zeiko_media_"))
# Zeiko adds its own tools to PATH when it starts; do the same.
RT = ROOT / ".runtime"
os.environ["PATH"] = os.pathsep.join([str(RT / "ffmpeg"), os.environ["PATH"]])
failed = []


def check(name, ok, detail=""):
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}", flush=True)
    if not ok:
        failed.append(name)


def run(cmd, stdin=None, env=None):
    p = subprocess.run([str(c) for c in cmd], input=stdin, capture_output=True, text=True, encoding="utf-8",
                       errors="replace", cwd=ROOT, env={**os.environ, **(env or {})})
    if p.returncode:
        print(p.stdout[-1500:], p.stderr[-3000:], flush=True)
    return p


def frame(video, sec, fmt="rgb24", w=540, h=960):
    p = subprocess.run(["ffmpeg", "-v", "error", "-ss", str(sec), "-i", str(video), "-frames:v", "1", "-vf", f"scale={w}:{h}",
                        "-f", "rawvideo", "-pix_fmt", fmt, "-"], capture_output=True)
    return np.frombuffer(p.stdout, np.uint8).reshape(h, w, -1).astype(np.int16)


def zeiko(project, *actions):
    req = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "zeiko_execute", "arguments": {
        "project_dir": str(project), "actions": [{"op": o, "args": a} for o, a in actions]}}}
    p = run([ROOT / "target" / "release" / f"zeiko-mcp{EXE}"], json.dumps(req) + "\n")
    text = json.loads(p.stdout.strip().splitlines()[-1])["result"]["content"][0]["text"]
    try:
        return json.loads(text)
    except ValueError:
        return {"ok": False, "error": text}


def test_scene():
    scene = TMP / "scene" / "scenes" / "s"
    scene.mkdir(parents=True)
    (scene / "index.html").write_text("""<!doctype html><style>body{margin:0;background:transparent;perspective:1400px;font:700 90px sans-serif}
    .p{position:absolute;left:190px;top:300px;width:700px;height:1200px;border-radius:80px;background:linear-gradient(#fff,#cde);
    box-shadow:0 60px 160px rgba(0,0,0,.5);overflow:hidden}.b{position:absolute;inset:200px 80px;background:#0a7;filter:blur(24px)}
    .m{position:absolute;inset:0;-webkit-mask-image:linear-gradient(#000 60%,transparent);background:rgba(200,30,30,.4)}</style>
    <div class=p id=p><div class=b></div><div class=m></div><div style="position:absolute;top:60px;left:60px">Booked</div></div>
    <script>window.__VH_SEEK__=f=>{document.getElementById('p').style.transform=`rotateY(${-20+f/2}deg) translateY(${f}px)`}</script>""")
    out, secs = {}, {}
    # Best of two, taken in turns: one slow moment on a shared machine must not decide the timing.
    for n, (name, env) in enumerate((("cpu", {"ZEIKO_NO_GPU": "1"}), ("gpu", {})) * 2):
        req = {"job_id": "t", "stage": "render_scene_video", "provider": "playwright", "project_dir": str(TMP / "scene"), "cache_key": f"{name}{n}",
               "payload": {"html_path": str(scene / "index.html"), "scene_id": "s", "duration_ms": 2000, "transparent": True}}
        t = time.time()
        p = run(["node", ROOT / "workers" / "ts" / "dist" / "index.js"], json.dumps(req), env)
        secs[name] = min(time.time() - t, secs.get(name, 1e9))
        res = json.loads(p.stdout.strip().splitlines()[-1])
        if not res["ok"]:
            return check(f"scene render ({name})", False, str(res.get("error"))[:600])
        out[name] = TMP / f"scene_{name}.mov"
        shutil.move(res["outputs"]["absolute_path"], out[name])
    a, b = (frame(out[k], 1, "rgba") for k in ("cpu", "gpu"))
    check("scene is see-through around the graphic", b[5, 5, 3] == 0 and b[480, 270, 3] > 200)
    vis = lambda f: f[..., :3] * (f[..., 3:] / 255)
    check("scene looks the same on the graphics card", np.abs(vis(a) - vis(b)).mean() < 2, f"diff {np.abs(vis(a) - vis(b)).mean():.2f}/255")
    check("graphics card is not slower", secs["gpu"] < secs["cpu"] * 1.3, f"cpu {secs['cpu']:.1f}s gpu {secs['gpu']:.1f}s")


def test_matte(video):
    out, secs = {}, {}
    for name, env in (("warm", {}), ("cpu", {"ZEIKO_NO_GPU": "1"}), ("gpu", {})):
        out[name] = TMP / f"matte_{name}.mov"
        t = time.time()
        p = run([sys.executable, ROOT / "workers/py/subject_matte.py", "--input", video, "--out", out[name], "--mode", "video",
                 "--max-sec", "2", "--model", "u2net_human_seg"], env=env)
        secs[name] = time.time() - t
        if p.returncode:
            return check(f"cut-out ({name})", False)
    print("      ", p.stdout.strip()[:200])
    a, b = (frame(out[k], 0.5, "rgba")[..., 3] for k in ("cpu", "gpu"))
    check("cut-out finds the person", 0.1 < (b > 128).mean() < 0.9, f"{(b > 128).mean():.0%} of the frame")
    check("cut-out is the same as on the processor", np.abs(a - b).mean() < 3, f"diff {np.abs(a - b).mean():.2f}/255")
    check("cut-out is not slower", secs["gpu"] < secs["cpu"] * 1.3, f"cpu {secs['cpu']:.1f}s, default {secs['gpu']:.1f}s")


def test_voice():
    wav = TMP / "v.wav"
    p = run([sys.executable, ROOT / "workers/py/tts_kokoro.py", "--text", "Customers can now book a haircut at any time of the day.",
             "--out-wav", wav, "--out-words", TMP / "v.json"])
    check("natural voice", '"kokoro_onnx"' in p.stdout, p.stdout.strip()[:120])
    return wav


def link_speech_model():
    """Windows: download the speech model the way older versions did (as links, where the PC allows them)."""
    code = "import onnx_asr\ntry: onnx_asr.load_model('nemo-parakeet-tdt-0.6b-v3')\nexcept Exception as e: print('linked model:', str(e)[:90])"
    print("      ", run([sys.executable, "-c", code], env={"HF_HUB_DISABLE_SYMLINKS": "0"}).stdout.strip()[-200:])


def test_edit(portrait, wav):
    proj = TMP / "projects" / "edit"
    p = run([ROOT / "target" / "release" / f"zeiko{EXE}", "init", "edit", "--dir", proj])
    proj = next(proj.parent.rglob("harness.config.yaml")).parent
    (proj / "raw").mkdir(exist_ok=True)
    video = proj / "raw" / "a.mp4"
    # A white square of known size in the lower part shows exactly how far a zoom went.
    run(["ffmpeg", "-v", "error", "-y", "-loop", "1", "-i", portrait, "-i", wav, "-filter_complex",
         "[0]scale=1080:1080,pad=1080:1920:0:300:0x667788,drawbox=x=440:y=1560:w=200:h=200:c=white:t=fill[v];[1]apad[a]",
         "-map", "[v]", "-map", "[a]", "-t", "6", "-r", "30", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", video])
    r = zeiko(proj, ("transcribe", {"input": "a.mp4"}))
    check("transcription", r.get("ok") and "haircut" in json.dumps(r).lower(), json.dumps(r)[:160])
    r = zeiko(proj, ("set_zooms", {"source_file": "a.mp4", "subject": "screen", "keyframes": [
                  {"start_ms": 1000, "end_ms": 5000, "cx": 0.5, "cy": 0.86, "scale": 1.5, "easing": "smooth", "label": "z"}]}),
              ("save_edit_plan", {"source_file": "a.mp4", "aspect_ratio": "9:16", "burn_subtitles": True, "caption_y": 0.1}),
              ("stack_type", {"cards": [{"start_ms": 200, "end_ms": 900, "behind_subject": True, "lines": [{"text": "Booked.", "size": 200}]}]}),
              ("graphic", {"graphics": [{"id": "g", "kind": "stat-pill", "theme": "brutal", "value": "60%", "label": "after hours", "start_ms": 5050, "end_ms": 5950}]}),
              ("preview_frames", {"times_ms": [600, 3000], "width": 540}),
              ("render_composite", {}))
    check("full edit renders", bool(r.get("ok")), "" if r.get("ok") else json.dumps(r)[:1500])
    if not r.get("ok"):
        return video
    notes = next(x["result"] for x in r["results"] if x["op"] == "stack_type")
    check("words sit behind the speaker", notes["cards"][0]["matte"], str(notes.get("notes")))
    final = max((proj / "renders").glob("*.mp4"), key=lambda f: f.stat().st_mtime)
    width = lambda f: int((f[740:, :].min(axis=2) > 235).any(axis=0).sum())
    before, after = width(frame(final, 0.1)), width(frame(final, 3))
    check("zoom really zooms", 1.35 < after / max(before, 1) < 1.65, f"square {before} -> {after} px (expect 1.5x)")
    keep = ROOT / "media_test_out"
    keep.mkdir(exist_ok=True)
    for i, t in enumerate((0.6, 3, 5.6)):
        run(["ffmpeg", "-v", "error", "-y", "-ss", str(t), "-i", final, "-frames:v", "1", "-vf", "scale=360:-2", keep / f"final_{i}.png"])
    Image.fromarray(frame(TMP / "scene_gpu.mov", 1, "rgba").astype(np.uint8)).save(keep / "scene_gpu.png")
    return video


def main():
    portrait = Path(sys.argv[1]).resolve()
    test_scene()
    wav = test_voice()
    if os.name == "nt":
        link_speech_model()
    video = test_edit(portrait, wav)
    test_matte(video)
    shutil.rmtree(TMP, ignore_errors=True)
    print(f"\n{len(failed)} failed: {failed}" if failed else "\nEverything works on this machine.")
    sys.exit(1 if failed else 0)


main()
