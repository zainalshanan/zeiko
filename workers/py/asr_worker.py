#!/usr/bin/env python3
"""
VideoHarness / Zeiko Python ASR Worker (Subtitles for Existing Recordings).
Speaks stdio JSON protocol with Rust `vh-core`.
Supports swappable providers: `parakeet-onnx`, `whisperx`.
"""

import json
import os
import subprocess
import sys
from pathlib import Path


def ensure_wav_16k(input_path: Path, project_dir: Path) -> Path:
    if input_path.suffix.lower() == ".wav":
        return input_path
    out_wav = project_dir / "audio" / f"{input_path.stem}_16k.wav"
    out_wav.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        "ffmpeg", "-y", "-i", str(input_path),
        "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le",
        str(out_wav),
    ]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    return out_wav


def append_words_proportional(words: list, text: str, seg_start_ms: int, seg_end_ms: int):
    tokens = text.strip().split()
    if not tokens:
        return
    span = max(100, seg_end_ms - seg_start_ms)
    total_chars = sum(max(1, len(t)) for t in tokens)
    cursor = seg_start_ms
    for i, tok in enumerate(tokens):
        weight = max(1, len(tok)) / total_chars
        w_end = seg_end_ms if i + 1 == len(tokens) else min(seg_end_ms, cursor + int(round(span * weight)))
        idx = len(words) + 1
        words.append({
            "id": f"w{idx:04d}",
            "text": tok,
            "start_ms": int(cursor),
            "end_ms": int(max(w_end, cursor + 40)),
            "confidence": 1.0,
            "speaker": None,
            "is_filler": False,
            "cut": False,
        })
        cursor = w_end


def run_parakeet(wav_path: Path, model_name: str):
    from model_files import load_speech_model

    try:
        import onnx_asr
    except ImportError as exc:
        raise RuntimeError(
            "onnx-asr is not installed. Rerun Zeiko setup"
        ) from exc

    model = load_speech_model(model_name or "nemo-parakeet-tdt-0.6b-v3")

    # Request token timestamps when supported by onnx-asr
    if hasattr(model, "with_timestamps"):
        try:
            model = model.with_timestamps()
        except Exception:
            pass

    # Use Silero VAD for recordings > 30s (note: with_vad().recognize() returns a generator!)
    if hasattr(model, "with_vad"):
        try:
            vad = onnx_asr.load_vad("silero")
            model = model.with_vad(vad)
        except Exception:
            pass

    result = model.recognize(str(wav_path))

    # Materialize generator/iterable cleanly!
    if isinstance(result, (str, bytes)):
        segments = [result]
    elif hasattr(result, "__iter__"):
        segments = list(result)
    else:
        segments = [result]

    words = []
    for seg in segments:
        if isinstance(seg, str):
            append_words_proportional(words, seg, 0, max(1000, len(seg.split()) * 320))
            continue

        seg_start_ms = int(round(float(getattr(seg, "start", 0.0) or 0.0) * 1000))
        seg_end_ms = int(round(float(getattr(seg, "end", 0.0) or 0.0) * 1000))
        seg_text = str(getattr(seg, "text", "") or "").strip()

        # Check if segment carries sub-word tokens + timestamps
        tokens = getattr(seg, "tokens", None)
        timestamps = getattr(seg, "timestamps", None)
        if tokens and timestamps and len(tokens) == len(timestamps):
            # Reconstruct whole words from SentencePiece/subword tokens (leading space marks new word)
            cur_word = ""
            cur_start_ms = None
            cur_end_ms = None
            for i, (tok, ts) in enumerate(zip(tokens, timestamps)):
                t_str = str(tok)
                t_ms = seg_start_ms + int(round(float(ts) * 1000))
                next_ms = (
                    seg_start_ms + int(round(float(timestamps[i + 1]) * 1000))
                    if i + 1 < len(timestamps)
                    else max(seg_end_ms, t_ms + 180)
                )
                starts_new = t_str.startswith(" ") or t_str.startswith("\u2581")
                piece = t_str.lstrip(" \u2581")
                if not piece:
                    continue
                if starts_new and cur_word:
                    idx = len(words) + 1
                    words.append({
                        "id": f"w{idx:04d}",
                        "text": cur_word,
                        "start_ms": int(cur_start_ms or 0),
                        "end_ms": int(max(cur_end_ms or 0, (cur_start_ms or 0) + 40)),
                        "confidence": 1.0,
                        "speaker": None,
                        "is_filler": False,
                        "cut": False,
                    })
                    cur_word = piece
                    cur_start_ms = t_ms
                    cur_end_ms = next_ms
                else:
                    if not cur_word:
                        cur_start_ms = t_ms
                    cur_word += piece
                    cur_end_ms = next_ms
            if cur_word:
                idx = len(words) + 1
                words.append({
                    "id": f"w{idx:04d}",
                    "text": cur_word,
                    "start_ms": int(cur_start_ms or 0),
                    "end_ms": int(max(cur_end_ms or 0, (cur_start_ms or 0) + 40)),
                    "confidence": 1.0,
                    "speaker": None,
                    "is_filler": False,
                    "cut": False,
                })
        elif seg_text:
            if seg_end_ms <= seg_start_ms:
                seg_end_ms = seg_start_ms + max(500, len(seg_text.split()) * 320)
            append_words_proportional(words, seg_text, seg_start_ms, seg_end_ms)

    return words


def run_whisperx(wav_path: Path):
    try:
        import whisperx
    except ImportError as exc:
        raise RuntimeError("whisperx is not installed. Run: pip install whisperx") from exc

    device = "cuda" if os.environ.get("VH_CUDA") == "1" else "cpu"
    model = whisperx.load_model("small", device, compute_type="int8")
    audio = whisperx.load_audio(str(wav_path))
    res = model.transcribe(audio, batch_size=8)
    align_model, meta = whisperx.load_align_model(language_code=res["language"], device=device)
    aligned = whisperx.align(res["segments"], align_model, meta, audio, device)

    words = []
    idx = 1
    for seg in aligned.get("segments", []):
        for w in seg.get("words", []):
            if "start" not in w or "end" not in w:
                continue
            words.append({
                "id": f"w{idx:04d}",
                "text": w["word"].strip(),
                "start_ms": int(w["start"] * 1000),
                "end_ms": int(w["end"] * 1000),
                "confidence": float(w.get("score", 1.0)),
                "speaker": w.get("speaker"),
                "is_filler": False,
                "cut": False,
            })
            idx += 1
    return words


def main():
    req = json.loads(sys.stdin.read())
    job_id = req["job_id"]
    provider = req["provider"]
    project_dir = Path(req["project_dir"])
    payload = req.get("payload", {})
    input_path = Path(payload["input"])
    options = payload.get("options", {})

    try:
        wav_path = ensure_wav_16k(input_path, project_dir)
        if provider == "parakeet-onnx":
            words = run_parakeet(wav_path, options.get("model", "nemo-parakeet-tdt-0.6b-v3"))
        elif provider == "whisperx":
            words = run_whisperx(wav_path)
        else:
            raise RuntimeError(f"Unsupported Python ASR provider: {provider}")

        # Annotate filler words & silences cleanly
        fillers = {"um", "uh", "erm", "hmm", "uhh", "umm", "ah"}
        silences = []
        prev_end = 0
        for w in words:
            cleaned = "".join(c for c in w["text"].lower() if c.isalnum())
            w["is_filler"] = cleaned in fillers
            if w["start_ms"] > prev_end and (w["start_ms"] - prev_end) >= 700:
                silences.append({"start_ms": prev_end, "end_ms": w["start_ms"]})
            if w["end_ms"] > prev_end:
                prev_end = w["end_ms"]

        duration_ms = words[-1]["end_ms"] if words else 0
        words_path = project_dir / "words.json"
        words_path.write_text(
            json.dumps(
                {
                    "source_media": str(input_path),
                    "provider": provider,
                    "language": "en",
                    "duration_ms": duration_ms,
                    "words": words,
                    "silences": silences,
                },
                indent=2,
            ),
            encoding="utf-8",
        )
        resp = {
            "ok": True,
            "job_id": job_id,
            "provider": provider,
            "outputs": {"words_path": str(words_path), "word_count": len(words)},
            "warnings": [],
        }
    except Exception as exc:
        resp = {
            "ok": False,
            "job_id": job_id,
            "provider": provider,
            "outputs": {},
            "warnings": [],
            "error": str(exc),
        }

    sys.stdout.write(json.dumps(resp) + "\n")


if __name__ == "__main__":
    main()
