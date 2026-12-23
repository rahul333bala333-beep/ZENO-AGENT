"""Line-delimited JSON protocol (packages/contracts/schemas/sidecar-message.schema.json).

Every message is one JSON object per line, at most 1 MiB, carrying v=1, a
request_id of the form req_<32 hex> and a known type. Unknown fields fail
closed.
"""

from __future__ import annotations

import json
import re
from typing import Any

MAX_LINE = 1024 * 1024
REQUEST_ID = re.compile(r"^req_[0-9a-f]{32}$")
TYPES = {
    "hello", "hello_ok", "transcribe", "transcript", "plan", "plan_result",
    "cancel", "cancelled", "error", "shutdown", "warm", "warm_ok", "speak", "speech",
}
ALLOWED_FIELDS = {
    "v", "request_id", "type", "audio_path", "audio_b64", "language", "text", "detected_language",
    "language_probability", "intent", "capabilities", "error", "timeout_ms", "numbers", "hotwords", "timings", "mode",
    "planner", "speed",
}
PLANNER_FIELDS = {"provider", "model", "endpoint", "credential", "examples"}
PROVIDERS = {"ollama", "claude", "openai", "gemini"}
LANGUAGES = {"auto", "en", "ta"}
NUMBER_STYLES = {"words", "digits"}
# command: wake word spelled "Zeno", numbers as spoken.
# wake: hands-free segment; no "Zeno" bias in the prompt so ambient speech is
#       not pulled towards the wake word (false triggers).
# dictation: literal text; no prompt, numbers as spoken, punctuation kept.
MODES = {"command", "wake", "dictation"}
# base64 of a 30 s 16 kHz mono 16-bit WAV is ~1.28 MB, over the 1 MiB line
# limit; clients keep utterances under ~22 s (the VAD caps them at 20 s).
MAX_AUDIO_B64 = 1_000_000


class ProtocolError(ValueError):
    pass


def parse_line(raw: bytes | str) -> dict[str, Any]:
    if isinstance(raw, str):
        raw = raw.encode("utf-8")
    if len(raw) > MAX_LINE:
        raise ProtocolError("message too large")
    try:
        msg = json.loads(raw)
    except json.JSONDecodeError as e:
        raise ProtocolError(f"invalid json: {e.msg}") from None
    if not isinstance(msg, dict):
        raise ProtocolError("message must be an object")
    unknown = set(msg) - ALLOWED_FIELDS
    if unknown:
        raise ProtocolError(f"unknown field(s): {sorted(unknown)}")
    if msg.get("v") != 1:
        raise ProtocolError("unsupported protocol version")
    rid = msg.get("request_id")
    if not isinstance(rid, str) or not REQUEST_ID.match(rid):
        raise ProtocolError("invalid request_id")
    if msg.get("type") not in TYPES:
        raise ProtocolError("unknown message type")
    if "language" in msg and msg["language"] not in LANGUAGES:
        raise ProtocolError("unsupported language")
    if "timeout_ms" in msg:
        t = msg["timeout_ms"]
        if not isinstance(t, int) or not (100 <= t <= 120_000):
            raise ProtocolError("timeout_ms out of range")
    if "text" in msg and (not isinstance(msg["text"], str) or len(msg["text"]) > 10_000):
        raise ProtocolError("text must be a string under 10,000 characters")
    if "audio_path" in msg and (not isinstance(msg["audio_path"], str) or len(msg["audio_path"]) > 1024):
        raise ProtocolError("invalid audio_path")
    if "audio_b64" in msg and (not isinstance(msg["audio_b64"], str) or len(msg["audio_b64"]) > MAX_AUDIO_B64):
        raise ProtocolError("invalid audio_b64")
    if "speed" in msg and (not isinstance(msg["speed"], (int, float)) or not 0.5 <= msg["speed"] <= 2.0):
        raise ProtocolError("speed out of range")
    if "numbers" in msg and msg["numbers"] not in NUMBER_STYLES:
        raise ProtocolError("numbers must be 'words' or 'digits'")
    if "mode" in msg and msg["mode"] not in MODES:
        raise ProtocolError("mode must be command, wake or dictation")
    if "hotwords" in msg and (not isinstance(msg["hotwords"], str) or len(msg["hotwords"]) > 200):
        raise ProtocolError("hotwords must be a string under 200 characters")
    if "planner" in msg:
        p = msg["planner"]
        if not isinstance(p, dict) or set(p) - PLANNER_FIELDS:
            raise ProtocolError("invalid planner")
        if p.get("provider") not in PROVIDERS:
            raise ProtocolError("unknown planner provider")
        if not isinstance(p.get("model"), str) or not 0 < len(p["model"]) <= 100:
            raise ProtocolError("invalid planner model")
        for k, n in (("endpoint", 200), ("credential", 400)):
            if p.get(k) is not None and (not isinstance(p[k], str) or len(p[k]) > n):
                raise ProtocolError(f"invalid planner {k}")
        ex = p.get("examples", [])
        if not isinstance(ex, list) or len(ex) > 60 or not all(isinstance(e, str) and len(e) <= 120 for e in ex):
            raise ProtocolError("invalid planner examples")
    return msg


def encode(msg: dict[str, Any]) -> bytes:
    data = json.dumps(msg, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    if len(data) > MAX_LINE:
        raise ProtocolError("reply too large")
    return data + b"\n"


def reply(request_id: str, type_: str, **fields: Any) -> dict[str, Any]:
    msg = {"v": 1, "request_id": request_id, "type": type_}
    msg.update({k: v for k, v in fields.items() if v is not None})
    return msg
