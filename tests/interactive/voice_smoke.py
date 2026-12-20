"""Voice smoke test: drive the real sidecar over its pipe protocol.

usage: python voice_smoke.py <audio_dir> <wav_in_audio_dir> [language]

Prints the handshake capabilities and the transcript as JSON. Exits 1 if
speech is unavailable or the transcript is empty.
"""

import json
import os
import secrets
import subprocess
import sys
import time
from pathlib import Path

worker = Path(__file__).resolve().parents[2] / "workers" / "assistant"
audio_dir, wav = sys.argv[1], sys.argv[2]
language = sys.argv[3] if len(sys.argv) > 3 else "auto"

env = dict(os.environ, ZENO_AUDIO_DIR=audio_dir, HF_HUB_OFFLINE="1", PYTHONUTF8="1")
p = subprocess.Popen(
    [sys.executable, "-m", "zeno_assistant"],
    cwd=worker,
    env=env,
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
)


def ask(msg, timeout=120):
    rid = "req_" + secrets.token_hex(16)
    msg = {"v": 1, "request_id": rid, **msg}
    p.stdin.write((json.dumps(msg) + "\n").encode())
    p.stdin.flush()
    t0 = time.time()
    while time.time() - t0 < timeout:
        line = p.stdout.readline()
        if not line:
            break
        r = json.loads(line)
        if r.get("request_id") == rid:
            r["_elapsed_ms"] = int((time.time() - t0) * 1000)
            return r
    raise TimeoutError(msg["type"])


hello = ask({"type": "hello"})
print(json.dumps(hello, indent=2))
ok = hello.get("capabilities", {}).get("speech")
if ok:
    # First call loads the model; the second shows warm latency.
    for run in (1, 2):
        r = ask({"type": "transcribe", "audio_path": wav, "language": language, "timeout_ms": 60000})
        print(json.dumps({"run": run, **r}, indent=2, ensure_ascii=True))
        ok = ok and r.get("type") == "transcript" and r.get("text", "").strip() != ""
ask({"type": "shutdown"}, timeout=5)
p.wait(timeout=10)
sys.exit(0 if ok else 1)
