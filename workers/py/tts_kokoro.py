#!/usr/bin/env python3
"""
Cutroom Free Local TTS Worker (tts_kokoro.py).

Engine fallback cascade (all local / $0):
  1. kokoro (PyTorch KPipeline) if installed
  2. kokoro_onnx if installed & model files are available
  3. edge_tts if installed (Microsoft Neural voices, free)
  4. Windows built-in offline SAPI (System.Speech.Synthesis.SpeechSynthesizer)

Normalizes output audio to 48 kHz mono 16-bit PCM WAV via ffmpeg and
optionally generates word-level timestamps (`words.json`) using engine word
timings, Parakeet ONNX ASR (when `--align-asr` is set), or speech-envelope
syllable-weighted alignment.

Prints a single valid JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import wave
from pathlib import Path


def strip_win_prefix(p: str) -> str:
    return p[4:] if p.startswith("\\\\?\\") else p


def find_bin(name: str) -> str:
    found = shutil.which(name)
    if found:
        return found
    home = Path.home()
    candidates = [
        home / "scoop" / "shims" / f"{name}.exe",
        Path("C:/ProgramData/chocolatey/bin") / f"{name}.exe",
        Path("C:/ffmpeg/bin") / f"{name}.exe",
    ]
    for c in candidates:
        if c.exists():
            return str(c)
    return name


def log(msg: str) -> None:
    print(f"[tts_kokoro] {msg}", file=sys.stderr)


def probe_duration_ms(wav_path: Path) -> int:
    ffprobe = find_bin("ffprobe")
    try:
        out = subprocess.check_output(
            [
                ffprobe,
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
                str(wav_path),
            ],
            stderr=subprocess.DEVNULL,
        )
        sec = float(out.decode("utf-8", errors="ignore").strip())
        if sec > 0:
            return int(round(sec * 1000))
    except Exception:
        pass
    try:
        with wave.open(str(wav_path), "rb") as wf:
            frames = wf.getnframes()
            rate = wf.getframerate() or 48000
            return int(round((frames / rate) * 1000))
    except Exception:
        return 0


def normalize_to_48k_mono(raw_audio: Path, out_wav: Path) -> None:
    ffmpeg = find_bin("ffmpeg")
    out_wav.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        ffmpeg,
        "-y",
        "-i",
        str(raw_audio),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "48000",
        "-c:a",
        "pcm_s16le",
        str(out_wav),
    ]
    proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        err = proc.stderr.decode("utf-8", errors="ignore").strip()
        raise RuntimeError(f"ffmpeg normalization failed: {err[-400:]}")


def estimate_speech_bounds_ms(wav_path: Path, total_ms: int) -> tuple[int, int]:
    """Detect active speech start/end bounds via RMS energy so timings hug actual speech."""
    try:
        import numpy as np

        with wave.open(str(wav_path), "rb") as wf:
            sr = wf.getframerate()
            n_frames = wf.getnframes()
            raw = wf.readframes(n_frames)
        samples = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
        if samples.size == 0:
            return 0, total_ms
        win = max(1, int(sr * 0.02))
        n_win = len(samples) // win
        if n_win < 3:
            return 0, total_ms
        blocks = samples[: n_win * win].reshape(n_win, win)
        rms = np.sqrt(np.mean(blocks * blocks, axis=1))
        peak = float(np.max(rms)) if rms.size else 0.0
        if peak <= 1e-4:
            return 0, total_ms
        active = np.where(rms > peak * 0.05)[0]
        if active.size == 0:
            return 0, total_ms
        start_ms = max(0, int(active[0] * 20))
        end_ms = min(total_ms, int((active[-1] + 1) * 20))
        if end_ms - start_ms < 150:
            return 0, total_ms
        return start_ms, end_ms
    except Exception:
        return 0, total_ms


def count_syllables(word: str) -> int:
    cleaned = re.sub(r"[^a-zA-Z]", "", word).lower()
    if not cleaned:
        return 1
    groups = re.findall(r"[aeiouy]+", cleaned)
    count = max(1, len(groups))
    if cleaned.endswith("e") and count > 1 and not cleaned.endswith("le"):
        count -= 1
    return max(1, count)


def build_proportional_words(text: str, start_ms: int, end_ms: int) -> list[dict]:
    tokens = [t for t in text.strip().split() if t]
    if not tokens:
        return []
    span = max(200, end_ms - start_ms)

    weights = []
    for tok in tokens:
        syl = count_syllables(tok)
        char_factor = max(1.0, len(re.sub(r"[^a-zA-Z0-9]", "", tok)) * 0.45)
        w = max(1.0, syl * 1.15 + char_factor * 0.35)
        pause = 0.0
        if tok.endswith((".", "!", "?")):
            pause = 1.6
        elif tok.endswith((",", ";", ":", "—", "-")):
            pause = 0.85
        weights.append((w, pause))

    total_weight = sum(w + p for w, p in weights)
    cursor = float(start_ms)
    fillers = {"um", "uh", "erm", "hmm", "uhh", "umm", "ah"}
    words: list[dict] = []

    for idx, (tok, (w, pause)) in enumerate(zip(tokens, weights), start=1):
        word_dur = span * (w / total_weight)
        pause_dur = span * (pause / total_weight)
        w_start = int(round(cursor))
        w_end = end_ms if idx == len(tokens) else int(round(cursor + word_dur))
        w_end = max(w_start + 40, min(end_ms, w_end))
        cleaned = "".join(c for c in tok.lower() if c.isalnum())
        words.append(
            {
                "id": f"w{idx:04d}",
                "text": tok,
                "start_ms": w_start,
                "end_ms": w_end,
                "confidence": 0.9,
                "speaker": None,
                "is_filler": cleaned in fillers,
                "cut": False,
            }
        )
        cursor += word_dur + pause_dur

    return words


def format_words_from_timings(raw_timings: list[dict], duration_ms: int) -> list[dict]:
    fillers = {"um", "uh", "erm", "hmm", "uhh", "umm", "ah"}
    words: list[dict] = []
    for idx, item in enumerate(raw_timings, start=1):
        tok = str(item.get("text", "")).strip()
        if not tok:
            continue
        start_ms = max(0, min(duration_ms, int(round(float(item.get("start_ms", 0))))))
        end_ms = int(round(float(item.get("end_ms", start_ms + 120))))
        if idx < len(raw_timings):
            next_start = int(round(float(raw_timings[idx].get("start_ms", end_ms))))
            if end_ms <= start_ms:
                end_ms = max(start_ms + 40, next_start)
        end_ms = max(start_ms + 40, min(max(duration_ms, start_ms + 40), end_ms))
        cleaned = "".join(c for c in tok.lower() if c.isalnum())
        words.append(
            {
                "id": f"w{len(words) + 1:04d}",
                "text": tok,
                "start_ms": start_ms,
                "end_ms": end_ms,
                "confidence": 1.0,
                "speaker": None,
                "is_filler": cleaned in fillers,
                "cut": False,
            }
        )
    return words


def compute_silences(words: list[dict]) -> list[dict]:
    silences = []
    prev_end = 0
    for w in words:
        if w["start_ms"] > prev_end and (w["start_ms"] - prev_end) >= 700:
            silences.append({"start_ms": prev_end, "end_ms": w["start_ms"]})
        if w["end_ms"] > prev_end:
            prev_end = w["end_ms"]
    return silences


def try_kokoro_pytorch(text: str, raw_out: Path, voice: str, speed: float) -> tuple[bool, list[dict]]:
    try:
        from kokoro import KPipeline  # type: ignore
        import numpy as np
        import soundfile as sf  # type: ignore
    except Exception:
        return False, []

    try:
        lang_code = voice[0].lower() if voice and voice[0].lower() in ("a", "b", "e", "f", "h", "i", "j", "p", "z") else "a"
        pipeline = KPipeline(lang_code=lang_code)
        chunks = []
        for _, _, audio in pipeline(text, voice=voice, speed=speed):
            if audio is not None and len(audio) > 0:
                chunks.append(np.asarray(audio, dtype=np.float32))
        if not chunks:
            return False, []
        full = np.concatenate(chunks)
        sf.write(str(raw_out), full, 24000)
        return True, []
    except Exception as exc:
        log(f"kokoro PyTorch engine unavailable/failed: {exc}")
        return False, []


def try_kokoro_onnx(text: str, raw_out: Path, voice: str, speed: float) -> tuple[bool, list[dict]]:
    try:
        from kokoro_onnx import Kokoro  # type: ignore
        import soundfile as sf  # type: ignore
    except Exception:
        return False, []

    try:
        model_path = os.environ.get("KOKORO_ONNX_MODEL", "")
        voices_path = os.environ.get("KOKORO_VOICES_BIN", "")
        if not (model_path and voices_path and Path(model_path).exists() and Path(voices_path).exists()):
            cache_dir = Path.home() / ".cache" / "kokoro-onnx"
            m = cache_dir / "kokoro-v1.0.onnx"
            v = cache_dir / "voices-v1.0.bin"
            if m.exists() and v.exists():
                model_path, voices_path = str(m), str(v)
            else:
                log("kokoro_onnx installed but model files not found in KOKORO_ONNX_MODEL / ~/.cache/kokoro-onnx")
                return False, []
        kokoro = Kokoro(model_path, voices_path)
        samples, sr = kokoro.create(text, voice=voice, speed=speed, lang="en-us")
        sf.write(str(raw_out), samples, sr)
        return True, []
    except Exception as exc:
        log(f"kokoro_onnx failed: {exc}")
        return False, []


def map_edge_voice(voice: str) -> str:
    if "Neural" in voice:
        return voice
    mapping = {
        "af_heart": "en-US-AvaNeural",
        "af_bella": "en-US-EmmaNeural",
        "af_sarah": "en-US-JennyNeural",
        "am_adam": "en-US-AndrewNeural",
        "am_michael": "en-US-BrianNeural",
        "bf_emma": "en-GB-SoniaNeural",
        "bm_george": "en-GB-RyanNeural",
    }
    return mapping.get(voice.lower(), "en-US-AvaNeural")


def try_edge_tts(text: str, raw_out: Path, voice: str, speed: float) -> tuple[bool, list[dict]]:
    try:
        import edge_tts  # type: ignore
    except Exception:
        return False, []

    async def _run() -> list[dict]:
        edge_voice = map_edge_voice(voice)
        pct = int(round((speed - 1.0) * 100))
        rate_str = f"{pct:+d}%"
        comm = edge_tts.Communicate(text, voice=edge_voice, rate=rate_str)
        timings: list[dict] = []
        with open(raw_out, "wb") as f:
            async for chunk in comm.stream():
                ctype = chunk.get("type")
                if ctype == "audio":
                    f.write(chunk["data"])
                elif ctype == "WordBoundary":
                    start_ms = chunk.get("offset", 0) / 10000.0
                    dur_ms = chunk.get("duration", 0) / 10000.0
                    timings.append(
                        {
                            "text": chunk.get("text", ""),
                            "start_ms": start_ms,
                            "end_ms": start_ms + dur_ms,
                        }
                    )
        return timings

    try:
        timings = asyncio.run(_run())
        if raw_out.exists() and raw_out.stat().st_size > 200:
            return True, timings
        return False, []
    except Exception as exc:
        log(f"edge_tts failed: {exc}")
        return False, []


def run_windows_sapi(text: str, raw_out: Path, voice: str, speed: float) -> tuple[bool, list[dict]]:
    """Offline Windows System.Speech.Synthesis fallback with exact SpeakProgress word timings."""
    if os.name != "nt":
        return False, []

    # Map speed (0.5 .. 2.0) to SAPI Rate (-5 .. +5)
    sapi_rate = max(-10, min(10, int(round((speed - 1.0) * 5.0))))

    with tempfile.TemporaryDirectory(prefix="cutroom_sapi_") as tmp:
        tmp_dir = Path(tmp)
        txt_file = tmp_dir / "script.txt"
        timings_file = tmp_dir / "timings.json"
        ps_file = tmp_dir / "synth.ps1"
        txt_file.write_text(text, encoding="utf-8")

        ps_script = r"""
param(
  [string]$TextFile,
  [string]$OutWav,
  [string]$TimingsFile,
  [string]$VoiceHint,
  [int]$Rate
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.Rate = $Rate

$voices = $synth.GetInstalledVoices() | Where-Object { $_.Enabled }
if ($voices.Count -gt 0 -and $VoiceHint) {
  $exact = $voices | Where-Object { $_.VoiceInfo.Name -like "*$VoiceHint*" } | Select-Object -First 1
  if ($exact) {
    $synth.SelectVoice($exact.VoiceInfo.Name)
  } elseif ($VoiceHint -match '^(am_|bm_|male)') {
    $male = $voices | Where-Object { $_.VoiceInfo.Gender -eq 'Male' } | Select-Object -First 1
    if ($male) { $synth.SelectVoice($male.VoiceInfo.Name) }
  } elseif ($VoiceHint -match '^(af_|bf_|female)') {
    $female = $voices | Where-Object { $_.VoiceInfo.Gender -eq 'Female' } | Select-Object -First 1
    if ($female) { $synth.SelectVoice($female.VoiceInfo.Name) }
  }
}

$script:events = New-Object System.Collections.ArrayList
$handler = [System.EventHandler[System.Speech.Synthesis.SpeakProgressEventArgs]]{
  param($s, $e)
  if ($e.Text) {
    $null = $script:events.Add([PSCustomObject]@{
      text = $e.Text
      start_ms = [math]::Round($e.AudioPosition.TotalMilliseconds, 1)
    })
  }
}
$synth.add_SpeakProgress($handler)

$text = [System.IO.File]::ReadAllText($TextFile, [System.Text.Encoding]::UTF8)
$synth.SetOutputToWaveFile($OutWav)
$synth.Speak($text)
$synth.SetOutputToNull()
$synth.Dispose()

$json = ConvertTo-Json -InputObject @($script:events) -Compress
[System.IO.File]::WriteAllText($TimingsFile, $json, [System.Text.Encoding]::UTF8)
"""
        ps_file.write_text(ps_script, encoding="utf-8")
        proc = subprocess.run(
            [
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                str(ps_file),
                "-TextFile",
                str(txt_file),
                "-OutWav",
                str(raw_out),
                "-TimingsFile",
                str(timings_file),
                "-VoiceHint",
                voice,
                "-Rate",
                str(sapi_rate),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        if proc.returncode != 0:
            err = proc.stderr.decode("utf-8", errors="ignore").strip()
            log(f"Windows SAPI failed: {err[-400:]}")
            return False, []

        timings: list[dict] = []
        if timings_file.exists():
            try:
                raw_json = json.loads(timings_file.read_text(encoding="utf-8-sig"))
                if isinstance(raw_json, dict):
                    raw_json = [raw_json]
                if isinstance(raw_json, list):
                    for i, ev in enumerate(raw_json):
                        st = float(ev.get("start_ms", 0))
                        en = float(raw_json[i + 1]["start_ms"]) if i + 1 < len(raw_json) else st + 220.0
                        timings.append({"text": str(ev.get("text", "")), "start_ms": st, "end_ms": en})
            except Exception as exc:
                log(f"Could not parse SAPI timings: {exc}")

        return raw_out.exists() and raw_out.stat().st_size > 100, timings


def try_parakeet_align(wav_path: Path) -> list[dict] | None:
    """Optionally align synthesized WAV using existing local Parakeet ONNX ASR."""
    try:
        workers_py_dir = Path(__file__).resolve().parent
        if str(workers_py_dir) not in sys.path:
            sys.path.insert(0, str(workers_py_dir))
        import asr_worker  # type: ignore

        with tempfile.TemporaryDirectory(prefix="cutroom_tts_asr_") as tmp:
            wav_16k = Path(tmp) / "speech_16k.wav"
            ffmpeg = find_bin("ffmpeg")
            subprocess.run(
                [ffmpeg, "-y", "-i", str(wav_path), "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(wav_16k)],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            words = asr_worker.run_parakeet(wav_16k, "nemo-parakeet-tdt-0.6b-v3")
            return words if words else None
    except Exception as exc:
        log(f"Parakeet alignment skipped/failed: {exc}")
        return None


def main() -> None:
    parser = argparse.ArgumentParser(description="Cutroom free local TTS worker (Kokoro -> Edge-TTS -> Windows SAPI).")
    parser.add_argument("--text", type=str, default="", help="Text to synthesize.")
    parser.add_argument("--script-file", type=str, default="", help="Path to UTF-8 script text file.")
    parser.add_argument("--out-wav", type=str, required=True, help="Output 48kHz mono PCM WAV path.")
    parser.add_argument("--out-words", type=str, default="", help="Optional output words.json path.")
    parser.add_argument("--voice", type=str, default="af_heart", help="Voice name (default: af_heart).")
    parser.add_argument("--speed", type=float, default=1.0, help="Speech speed multiplier (default: 1.0).")
    parser.add_argument("--align-asr", action="store_true", help="Run local Parakeet ONNX ASR to refine word timings.")
    args = parser.parse_args()

    try:
        text = args.text.strip()
        if not text and args.script_file:
            sf_path = Path(strip_win_prefix(args.script_file))
            if not sf_path.exists():
                raise FileNotFoundError(f"Script file not found: {sf_path}")
            text = sf_path.read_text(encoding="utf-8").strip()
        if not text:
            raise ValueError("Provide --text or --script-file with non-empty text.")

        out_wav = Path(strip_win_prefix(args.out_wav)).resolve()
        out_wav.parent.mkdir(parents=True, exist_ok=True)
        speed = max(0.5, min(2.0, float(args.speed)))

        engine = ""
        raw_timings: list[dict] = []

        with tempfile.TemporaryDirectory(prefix="cutroom_tts_") as tmp:
            tmp_dir = Path(tmp)
            raw_wav = tmp_dir / "raw.wav"
            raw_mp3 = tmp_dir / "raw.mp3"
            raw_source: Path | None = None

            ok, raw_timings = try_kokoro_pytorch(text, raw_wav, args.voice, speed)
            if ok:
                engine = "kokoro"
                raw_source = raw_wav

            if not raw_source:
                ok, raw_timings = try_kokoro_onnx(text, raw_wav, args.voice, speed)
                if ok:
                    engine = "kokoro_onnx"
                    raw_source = raw_wav

            if not raw_source:
                ok, raw_timings = try_edge_tts(text, raw_mp3, args.voice, speed)
                if ok:
                    engine = "edge_tts"
                    raw_source = raw_mp3

            if not raw_source:
                ok, raw_timings = run_windows_sapi(text, raw_wav, args.voice, speed)
                if ok:
                    engine = "windows_sapi"
                    raw_source = raw_wav

            if not raw_source or not raw_source.exists():
                raise RuntimeError(
                    "No TTS engine succeeded (tried kokoro, kokoro_onnx, edge_tts, windows_sapi). "
                    "Install one with: pip install kokoro soundfile  OR  pip install edge-tts"
                )

            normalize_to_48k_mono(raw_source, out_wav)

        duration_ms = probe_duration_ms(out_wav)
        words_path_str: str | None = None
        word_count = 0

        if args.out_words:
            out_words = Path(strip_win_prefix(args.out_words)).resolve()
            out_words.parent.mkdir(parents=True, exist_ok=True)

            words: list[dict] | None = None
            if args.align_asr:
                words = try_parakeet_align(out_wav)

            if not words and raw_timings:
                words = format_words_from_timings(raw_timings, duration_ms)

            if not words:
                sp_start, sp_end = estimate_speech_bounds_ms(out_wav, duration_ms)
                words = build_proportional_words(text, sp_start, sp_end)

            word_count = len(words)
            payload = {
                "source_media": str(out_wav),
                "provider": f"tts:{engine}",
                "language": "en",
                "duration_ms": duration_ms,
                "words": words,
                "silences": compute_silences(words),
            }
            out_words.write_text(json.dumps(payload, indent=2), encoding="utf-8")
            words_path_str = str(out_words)

        result = {
            "ok": True,
            "engine": engine,
            "wav_path": str(out_wav),
            "duration_ms": duration_ms,
            "words_path": words_path_str,
            "word_count": word_count,
        }
        sys.stdout.write(json.dumps(result) + "\n")
    except Exception as exc:
        sys.stdout.write(
            json.dumps(
                {
                    "ok": False,
                    "engine": None,
                    "wav_path": None,
                    "duration_ms": 0,
                    "words_path": None,
                    "word_count": 0,
                    "error": str(exc),
                }
            )
            + "\n"
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
