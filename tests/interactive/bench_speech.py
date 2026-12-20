"""Speech benchmark: CPU vs GPU Faster-Whisper decode latency and accuracy.

usage:
  python bench_speech.py [--clips DIR] [--devices cpu,cuda] [--runs 3] [--json OUT]

Without --clips, English command clips are synthesized with a local Windows
SAPI voice (no network). With --clips, every `*.wav` (16 kHz mono 16-bit) in
DIR is used and a same-named `.txt` file, if present, is the reference text.
Real microphone recordings belong in --clips; synthesized speech is cleaner
than a real room, so its accuracy is an upper bound.

Each device runs in its own process (the device is chosen at model load).
Reported per device: model load, warm-up, decode median/p95 per clip, real
time factor, and word error rate against the reference.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKER = ROOT / "workers" / "assistant"

# Commands from the SOP command guide (pp. 1, 4-7) plus numbers, times and names.
DEFAULT_SET = [
    "Open Notepad and type project review at four",
    "Zeno, stop",
    "Hey Zeno, open notepad and type check the booking screen at nine thirty",
    "Open Calculator and switch back to VS Code",
    "Snap this left and put the browser on the right",
    "Pause the music. What's my volume?",
    "Set the volume to forty percent",
    "Remind me at quarter past three",
    "Open Stayzy in VS Code",
    "Why is my PC slow?",
    "Start dictation",
    "Move it left",
]


def p95(xs: list[float]) -> float:
    if not xs:
        return float("nan")
    s = sorted(xs)
    k = max(0, min(len(s) - 1, round(0.95 * (len(s) - 1))))
    return s[k]


def words(t: str) -> list[str]:
    return re.findall(r"[\w']+", t.lower())


def wer(ref: str, hyp: str) -> float:
    r, h = words(ref), words(hyp)
    if not r:
        return 0.0 if not h else 1.0
    d = list(range(len(h) + 1))
    for i in range(1, len(r) + 1):
        prev, d[0] = d[0], i
        for j in range(1, len(h) + 1):
            cur = d[j]
            d[j] = min(d[j] + 1, d[j - 1] + 1, prev + (r[i - 1] != h[j - 1]))
            prev = cur
    return d[len(h)] / len(r)


def synthesize(texts: list[str], out: Path) -> list[tuple[Path, str]]:
    out.mkdir(parents=True, exist_ok=True)
    items = [(out / f"utt-bench-{i:02d}.wav", t) for i, t in enumerate(texts)]
    lines = [
        "Add-Type -AssemblyName System.Speech",
        "$s = New-Object System.Speech.Synthesis.SpeechSynthesizer",
        "$f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, "
        "([System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen), ([System.Speech.AudioFormat.AudioChannel]::Mono)",
    ]
    for p, t in items:
        lines.append(f"$s.SetOutputToWaveFile('{p}', $f); $s.Speak('{t.replace(chr(39), chr(39) * 2)}')")
    lines.append("$s.Dispose()")
    subprocess.run(["powershell", "-NoProfile", "-Command", "; ".join(lines)], check=True)
    for p, t in items:
        p.with_suffix(".txt").write_text(t, encoding="utf-8")
    return items


def load_clips(d: Path) -> list[tuple[Path, str]]:
    out = []
    for w in sorted(d.glob("*.wav")):
        ref = w.with_suffix(".txt")
        out.append((w, ref.read_text(encoding="utf-8").strip() if ref.exists() else ""))
    return out


def worker(device: str, clips: list[tuple[str, str]], runs: int, language: str) -> dict:
    """Runs inside a child process with ZENO_WHISPER_DEVICE set."""
    import time

    sys.path.insert(0, str(WORKER))
    from zeno_assistant.speech import Transcriber, read_wav_16k_mono

    t = Transcriber()
    t0 = time.perf_counter()
    warm_ms = t.warm_up()
    res = {
        "device": f"{t.device}/{t.compute_type}",
        "requested": device,
        "fallback": t.fallback_reason,
        "load_ms": t.load_ms,
        "warm_ms": warm_ms,
        "clips": [],
    }
    for path, ref in clips:
        samples = read_wav_16k_mono(path)
        times, text = [], ""
        for _ in range(runs):
            r = t.transcribe_samples(samples, language)
            times.append(r["decode_ms"])
            text = r["text"]
        res["clips"].append(
            {"clip": Path(path).name, "audio_ms": int(len(samples) / 16), "decode_ms": times, "text": text, "ref": ref}
        )
    res["total_s"] = round(time.perf_counter() - t0, 1)
    return res


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--clips", type=Path)
    ap.add_argument("--devices", default="cpu,cuda")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--language", default="auto")
    ap.add_argument("--json", type=Path)
    ap.add_argument("--_worker", help=argparse.SUPPRESS)
    a = ap.parse_args()

    if a._worker:
        spec = json.loads(Path(a._worker).read_text(encoding="utf-8"))
        print(json.dumps(worker(spec["device"], spec["clips"], spec["runs"], spec["language"])))
        return 0

    tmp = Path(tempfile.mkdtemp(prefix="zeno-bench-"))
    clips = load_clips(a.clips) if a.clips else synthesize(DEFAULT_SET, tmp)
    if not clips:
        print("no clips", file=sys.stderr)
        return 2
    report = {"clips_source": str(a.clips) if a.clips else "synthesized (SAPI, local)", "devices": []}
    for dev in a.devices.split(","):
        spec = tmp / f"spec-{dev}.json"
        spec.write_text(json.dumps({"device": dev, "clips": [(str(p), r) for p, r in clips], "runs": a.runs, "language": a.language}))
        env = dict(os.environ, ZENO_WHISPER_DEVICE=dev, HF_HUB_OFFLINE="1", PYTHONUTF8="1")
        p = subprocess.run([sys.executable, __file__, "--_worker", str(spec)], env=env, capture_output=True, text=True)
        if p.returncode != 0:
            report["devices"].append({"requested": dev, "error": (p.stderr or p.stdout).strip().splitlines()[-1:]})
            continue
        r = json.loads(p.stdout.strip().splitlines()[-1])
        # Drop the first run of each clip from the statistics only if runs > 1
        # (it can include one-off allocations for a new input length).
        flat = [ms for c in r["clips"] for ms in (c["decode_ms"][1:] if len(c["decode_ms"]) > 1 else c["decode_ms"])]
        audio = [c["audio_ms"] for c in r["clips"]]
        r["decode_median_ms"] = statistics.median(flat)
        r["decode_p95_ms"] = p95(flat)
        r["rtf_median"] = round(statistics.median(
            [statistics.median(c["decode_ms"]) / c["audio_ms"] for c in r["clips"]]), 3)
        refs = [c for c in r["clips"] if c["ref"]]
        if refs:
            r["wer_mean"] = round(sum(wer(c["ref"], c["text"]) for c in refs) / len(refs), 3)
        r["audio_median_ms"] = statistics.median(audio)
        report["devices"].append(r)

    for d in report["devices"]:
        if "error" in d:
            print(f"\n== {d['requested']}: FAILED {d['error']}")
            continue
        print(f"\n== {d['device']} (requested {d['requested']}){' fallback: ' + d['fallback'] if d['fallback'] else ''}")
        print(f"   load {d['load_ms']} ms, warm-up {d['warm_ms']} ms, clips {len(d['clips'])} x {a.runs} runs")
        print(f"   decode median {d['decode_median_ms']} ms, p95 {d['decode_p95_ms']} ms, RTF {d['rtf_median']}, WER {d.get('wer_mean')}")
        for c in d["clips"]:
            flag = "" if not c["ref"] or wer(c["ref"], c["text"]) == 0 else "  <-- differs"
            print(f"   {statistics.median(c['decode_ms']):6.0f} ms  {c['text']!r}{flag}")
    if a.json:
        a.json.write_text(json.dumps(report, indent=2), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
