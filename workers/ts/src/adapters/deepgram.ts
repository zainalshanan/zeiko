import fs from "node:fs";
import path from "node:path";
import type { WorkerRequest, WorkerResponse } from "../types.js";

/**
 * Cloud ASR fallback via Deepgram Nova-3 (zero Python/GPU requirement on Windows/Mac).
 */
export async function runDeepgramAsr(req: WorkerRequest): Promise<WorkerResponse> {
  const apiKey = process.env.DEEPGRAM_API_KEY;
  if (!apiKey) {
    return {
      ok: false,
      job_id: req.job_id,
      provider: "deepgram",
      outputs: {},
      warnings: [],
      error: "DEEPGRAM_API_KEY is not set. Set DEEPGRAM_API_KEY or switch `asr` to `parakeet-onnx`, `whisperx`, or `srt-import`.",
    };
  }

  const inputPath = String(req.payload.input ?? "");
  const audioBytes = fs.readFileSync(inputPath);
  const res = await fetch("https://api.deepgram.com/v1/listen?model=nova-3&smart_format=true&punctuate=true", {
    method: "POST",
    headers: {
      Authorization: `Token ${apiKey}`,
      "Content-Type": "application/octet-stream",
    },
    body: audioBytes,
  });

  if (!res.ok) {
    return {
      ok: false,
      job_id: req.job_id,
      provider: "deepgram",
      outputs: {},
      warnings: [],
      error: `Deepgram API error ${res.status}: ${await res.text()}`,
    };
  }

  const json = (await res.json()) as {
    results?: {
      channels?: Array<{
        alternatives?: Array<{
          words?: Array<{ word: string; punctuated_word?: string; start: number; end: number; confidence: number }>;
        }>;
      }>;
    };
  };

  const dgWords = json.results?.channels?.[0]?.alternatives?.[0]?.words ?? [];
  const words = dgWords.map((w, idx) => ({
    id: `w${String(idx + 1).padStart(4, "0")}`,
    text: w.punctuated_word ?? w.word,
    start_ms: Math.round(w.start * 1000),
    end_ms: Math.round(w.end * 1000),
    confidence: w.confidence ?? 1.0,
    speaker: null,
    is_filler: false,
    cut: false,
  }));

  const duration_ms = words.length ? words[words.length - 1].end_ms : 0;
  const wordsPath = path.join(req.project_dir, "words.json");
  fs.writeFileSync(
    wordsPath,
    JSON.stringify(
      {
        source_media: inputPath,
        provider: "deepgram",
        language: "en",
        duration_ms,
        words,
        silences: [],
      },
      null,
      2
    ),
    "utf-8"
  );

  return {
    ok: true,
    job_id: req.job_id,
    provider: "deepgram",
    outputs: { words_path: wordsPath, word_count: words.length },
    warnings: [],
  };
}
