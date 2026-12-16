#!/usr/bin/env python3
"""
VideoHarness Future Extension: TTS Voiceover Worker (Kokoro-82M / Qwen3-TTS / ElevenLabs).
Disabled by default in v1 (v1 focuses on subtitles for existing recordings).
"""

import json
import sys


def main():
    req = json.loads(sys.stdin.read())
    resp = {
        "ok": False,
        "job_id": req.get("job_id", ""),
        "provider": req.get("provider", "kokoro-local"),
        "outputs": {},
        "warnings": [],
        "error": "TTS is a planned Phase 2 extension. In v1, use `vh subtitles` on existing recordings.",
    }
    sys.stdout.write(json.dumps(resp) + "\n")


if __name__ == "__main__":
    main()
