"""Voice latency through the real sidecar pipe protocol, with realistic timing.

usage: python latency_pipe.py [--clips DIR] [--idle 6] [--rounds 2] [--hangover 650] [--no-keep-warm]

For every clip: wait `idle` seconds (the GPU/CPU goes idle between commands),
send `warm` with timeout_ms at "speech start" (what the desktop VAD does),
wait for the clip's duration (the user speaking) plus the end-of-speech
hangover, then send the in-memory clip and time the round trip.

Reported, from the *end of speech* (last voiced audio):
  transcript = hangover + engine round trip
  ack        = transcript + broker acknowledgement (measured separately by
               `zeno-cli`, ~5 ms) -- UI paint time is not included here; the
               desktop app records the full figure in System > Voice latency.
Clips are synthesized with a local SAPI voice unless --clips is given.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import secrets
import statistics
import subprocess
import sys
import tempfile
import time
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from bench_speech import DEFAULT_SET, load_clips, p95, synthesize, wer  # noqa: E402

WORKER = HERE.parents[1] / "workers" / "assistant"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--clips", type=Path)
    ap.add_argument("--idle", type=float, default=6.0)
    ap.add_argument("--rounds", type=int, default=2)
    ap.add_argument("--hangover", type=int, default=650)
    ap.add_argument("--no-keep-warm", action="store_true")
    ap.add_argument("--device", default="auto")
    ap.add_argument("--json", type=Path)
    a = ap.parse_args()

    clips = load_clips(a.clips) if a.clips else synthesize(DEFAULT_SET, Path(tempfile.mkdtemp(prefix="zeno-lat-")))
    env = dict(os.environ, HF_HUB_OFFLINE="1", PYTHONUTF8="1", ZENO_WHISPER_DEVICE=a.device)
    p = subprocess.Popen([sys.executable, "-m", "zeno_assistant"], cwd=WORKER, env=env,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def send(msg):
        rid = "req_" + secrets.token_hex(16)
        p.stdin.write((json.dumps({"v": 1, "request_id": rid, **msg}) + "\n").encode())
        p.stdin.flush()
        return rid

    def wait(rid, timeout=180):
        t0 = time.time()
        while time.time() - t0 < timeout:
            r = json.loads(p.stdout.readline())
            if r.get("request_id") == rid:
                return r
        raise TimeoutError

    hello = wait(send({"type": "hello"}))
    warm = wait(send({"type": "warm"}))
    device = warm["capabilities"]["device"]
    print(f"engine {hello['capabilities']['engine']} device {device} warm-up {warm['capabilities']['warm_ms']} ms")

    rows = []
    for rnd in range(a.rounds):
        for path, ref in clips:
            with wave.open(str(path), "rb") as w:
                audio_s = w.getnframes() / 16000
            b64 = base64.b64encode(Path(path).read_bytes()).decode()
            time.sleep(a.idle)
            if not a.no_keep_warm:
                wait(send({"type": "warm", "timeout_ms": 20000}))
            time.sleep(audio_s + a.hangover / 1000)  # user speaking, then the VAD's silence wait
            t0 = time.perf_counter()
            r = wait(send({"type": "transcribe", "audio_b64": b64, "language": "auto", "mode": "command", "timeout_ms": 20000}))
            rt = (time.perf_counter() - t0) * 1000
            rows.append({"clip": Path(path).name, "round_trip_ms": round(rt), "decode_ms": r["timings"]["decode_ms"],
                         "transcript_ms": round(a.hangover + rt), "text": r.get("text", ""), "ref": ref})
            print(f"  {rows[-1]['transcript_ms']:5d} ms speech end -> transcript (decode {r['timings']['decode_ms']} ms)  {r.get('text','')!r}")
    wait(send({"type": "shutdown"}), timeout=5)
    tm = [r["transcript_ms"] for r in rows]
    summary = {
        "device": device, "keep_warm": not a.no_keep_warm, "idle_s": a.idle, "hangover_ms": a.hangover, "n": len(rows),
        "transcript_median_ms": statistics.median(tm), "transcript_p95_ms": p95(tm),
        "decode_median_ms": statistics.median(r["decode_ms"] for r in rows), "decode_p95_ms": p95([r["decode_ms"] for r in rows]),
        "wer_mean": round(sum(wer(r["ref"], r["text"]) for r in rows if r["ref"]) / max(1, sum(1 for r in rows if r["ref"])), 3),
    }
    print(json.dumps(summary, indent=2))
    if a.json:
        a.json.write_text(json.dumps({"summary": summary, "rows": rows}, indent=2), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
