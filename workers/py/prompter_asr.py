#!/usr/bin/env python3
"""
Persistent local Parakeet TDT worker for Zeiko's real-time Voice-Follow Teleprompter.
Stays warm in memory (1 JSON line in -> 1 JSON line out) so 1.5s mic chunks transcribe in ~80-150ms
100% offline inside Windows WebView2 (bypassing WebView2's disabled webkitSpeechRecognition).
"""

import base64
import io
import json
import sys
import tempfile
from pathlib import Path


def main():
    from model_files import load_speech_model

    try:
        import onnx_asr  # noqa: F401
    except ImportError as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": f"onnx-asr missing: {exc}"}) + "\n")
        sys.stdout.flush()
        return

    # Load Parakeet once and keep warm
    model = load_speech_model("nemo-parakeet-tdt-0.6b-v3")
    sys.stdout.write(json.dumps({"ok": True, "ready": True}) + "\n")
    sys.stdout.flush()

    for raw_line in sys.stdin:
        line = raw_line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
            wav_b64 = req.get("wav_base64", "")
            wav_bytes = base64.b64decode(wav_b64)
            with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tf:
                tf.write(wav_bytes)
                tmp_path = Path(tf.name)
            try:
                res = model.recognize(str(tmp_path))
                if isinstance(res, list):
                    text = " ".join(getattr(s, "text", str(s)) for s in res).strip()
                else:
                    text = getattr(res, "text", str(res)).strip()
            finally:
                tmp_path.unlink(missing_ok=True)
            sys.stdout.write(json.dumps({"ok": True, "text": text}) + "\n")
            sys.stdout.flush()
        except Exception as exc:
            sys.stdout.write(json.dumps({"ok": False, "text": "", "error": str(exc)}) + "\n")
            sys.stdout.flush()


if __name__ == "__main__":
    main()
