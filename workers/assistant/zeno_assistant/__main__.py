"""Sidecar main loop: read requests on stdin, answer on stdout.

Long work (transcription) runs on a worker thread so that `cancel` and
`shutdown` are handled immediately. Results for cancelled requests are
discarded. Nothing is logged to stdout except protocol replies; no audio,
transcript or text is written to disk or logs.
"""

from __future__ import annotations

import sys
import threading
from concurrent.futures import ThreadPoolExecutor

from . import __version__
from .planner import PlannerRejected, configured_adapter, plan
from .protocol import ProtocolError, encode, parse_line, reply
from .speech import Transcriber, availability, check_audio_path

_out_lock = threading.Lock()
_cancelled: set[str] = set()
_cancel_lock = threading.Lock()


def send(msg: dict) -> None:
    data = encode(msg)
    with _out_lock:
        sys.stdout.buffer.write(data)
        sys.stdout.buffer.flush()


def is_cancelled(rid: str) -> bool:
    with _cancel_lock:
        return rid in _cancelled


def handle_transcribe(t: Transcriber, msg: dict) -> None:
    rid = msg["request_id"]
    try:
        path = check_audio_path(msg.get("audio_path", ""))
        text, lang, prob = t.transcribe(str(path), msg.get("language", "auto"))
        if is_cancelled(rid):
            return
        send(reply(rid, "transcript", text=text, detected_language=lang, language_probability=round(prob, 4)))
    except Exception as e:  # report, never crash the loop
        if not is_cancelled(rid):
            send(reply(rid, "error", error=f"transcription failed: {type(e).__name__}"))


def main() -> int:
    transcriber = Transcriber()
    pool = ThreadPoolExecutor(max_workers=1)
    for raw in sys.stdin.buffer:
        try:
            msg = parse_line(raw.rstrip(b"\r\n"))
        except ProtocolError:
            continue  # malformed input is ignored; the broker times out
        rid, typ = msg["request_id"], msg["type"]
        if typ == "hello":
            a = availability()
            send(reply(rid, "hello_ok", capabilities={
                "version": __version__, "speech": a.speech, "engine": a.engine,
                "reason": a.reason, "languages": a.languages,
                "planner": configured_adapter() is not None,
            }))
        elif typ == "transcribe":
            pool.submit(handle_transcribe, transcriber, msg)
        elif typ == "plan":
            try:
                intent = plan(configured_adapter(), msg.get("text", ""), cloud_consent=False)
                send(reply(rid, "plan_result", intent=intent))
            except PlannerRejected as e:
                send(reply(rid, "error", error=str(e)))
        elif typ == "cancel":
            with _cancel_lock:
                _cancelled.add(rid)
            send(reply(rid, "cancelled"))
        elif typ == "shutdown":
            send(reply(rid, "cancelled"))
            break
    pool.shutdown(wait=False, cancel_futures=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
