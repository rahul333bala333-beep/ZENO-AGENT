"""Sidecar main loop: read requests on stdin, answer on stdout.

Long work (warm-up, transcription) runs on one worker thread so that
`cancel` and `shutdown` are handled immediately; requests queue behind the
warm-up instead of loading the model twice. Results for cancelled requests are
discarded.

GPU keep-warm: a laptop GPU lowers its clocks within ~2 s of idle, which
measured 650-800 ms per decode instead of ~280 ms. While the user is speaking
the client sends `warm` with `timeout_ms`; the idle worker then runs encoder
passes on silence until a transcription arrives or the time runs out. It is
skipped on CPU, where it would only compete with the decode. Nothing is logged to stdout except protocol replies; no audio,
transcript or text is written to disk or logs.
"""

from __future__ import annotations

import queue
import sys
import threading
import time

from . import __version__, tts
from .planner import PlannerRejected, ProviderError, configured_adapter, plan, suggest
from .protocol import ProtocolError, encode, parse_line, reply
from .speech import Transcriber, availability, check_audio_path, read_wav_16k_mono, read_wav_b64

_out_lock = threading.Lock()
_cancelled: set[str] = set()
_cancel_lock = threading.Lock()
_warm = {"state": "pending", "ms": 0, "device": None, "fallback": None}


def send(msg: dict) -> None:
    data = encode(msg)
    with _out_lock:
        sys.stdout.buffer.write(data)
        sys.stdout.buffer.flush()


def is_cancelled(rid: str) -> bool:
    with _cancel_lock:
        return rid in _cancelled


def warm_up(t: Transcriber) -> None:
    try:
        _warm["ms"] = t.warm_up()
        _warm["device"] = f"{t.device}/{t.compute_type}"
        _warm["fallback"] = t.fallback_reason
        _warm["state"] = "ready"
    except Exception as e:  # pragma: no cover - host dependent
        _warm["state"] = f"failed ({type(e).__name__})"


def handle_transcribe(t: Transcriber, msg: dict, received: float) -> None:
    rid = msg["request_id"]
    try:
        if "audio_b64" in msg:
            samples = read_wav_b64(msg["audio_b64"])
        else:
            samples = read_wav_16k_mono(str(check_audio_path(msg.get("audio_path", ""))))
        if is_cancelled(rid):
            return
        queued_ms = int((time.perf_counter() - received) * 1000)
        r = t.transcribe_samples(
            samples,
            msg.get("language", "auto"),
            msg.get("numbers", "words"),
            msg.get("hotwords"),
            msg.get("mode", "command"),
        )
        if is_cancelled(rid):
            return
        send(
            reply(
                rid,
                "transcript",
                text=r["text"],
                detected_language=r["language"],
                language_probability=round(r["probability"], 4),
                timings={
                    "queued_ms": queued_ms,
                    "decode_ms": r["decode_ms"],
                    "audio_ms": r["audio_ms"],
                    "device": r["device"],
                    "no_speech_prob": r.get("no_speech_prob", 0.0),
                    "avg_logprob": r.get("avg_logprob", 0.0),
                    "rejected": r.get("rejected"),
                },
            )
        )
    except Exception as e:  # report, never crash the loop
        if not is_cancelled(rid):
            send(reply(rid, "error", error=f"transcription failed: {type(e).__name__}: {str(e)[:120]}"))


_WAKE = ("wake", ())


class Worker:
    """Single worker thread: jobs in order, keep-warm passes when idle."""

    MAX_KEEP_WARM_S = 20.0

    def __init__(self, t: Transcriber) -> None:
        self.t = t
        self.q: queue.Queue = queue.Queue()
        self.warm_until = 0.0
        self.keep_warm_passes = 0
        self.th = threading.Thread(target=self._run, daemon=True)
        self.th.start()

    def submit(self, fn, *args) -> None:
        self.q.put((fn, args))

    def keep_warm(self, seconds: float) -> None:
        self.warm_until = time.perf_counter() + min(max(seconds, 0.0), self.MAX_KEEP_WARM_S)
        self.q.put(_WAKE)  # the idle worker blocks on the queue: wake it up

    def _run(self) -> None:
        while True:
            warming = self.warm_until > time.perf_counter() and self.t.device == "cuda"
            try:
                job = self.q.get(timeout=0.0 if warming else None) if warming else self.q.get()
            except queue.Empty:
                try:
                    self.t.encode_silence()
                    self.keep_warm_passes += 1
                except Exception:
                    self.warm_until = 0.0
                continue
            if job is None:
                return
            if job is _WAKE:
                continue
            fn, args = job
            if fn is handle_transcribe:
                self.warm_until = 0.0  # the decode itself keeps the GPU busy
            try:
                fn(*args)
            except Exception:  # pragma: no cover - jobs report their own errors
                pass

    def stop(self) -> None:
        self.q.put(None)


def main() -> int:
    transcriber = Transcriber()
    pool = Worker(transcriber)
    a0 = availability()
    if a0.speech:
        pool.submit(warm_up, transcriber)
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
                "warm_up": _warm["state"], "device": _warm["device"],
                "audio_in_memory": True, "tts": tts.status(), "number_styles": ["words", "digits"],
            }))
        elif typ == "warm" and "timeout_ms" in msg:
            # Keep-warm while the user speaks (GPU only). Answers at once.
            pool.keep_warm(msg["timeout_ms"] / 1000.0)
            send(reply(rid, "warm_ok", capabilities={"device": _warm["device"], "keep_warm": transcriber.device == "cuda"}))
        elif typ == "warm":
            # Queued behind the warm-up on the single worker: answers once the
            # model is loaded and has decoded once.
            pool.submit(
                lambda r=rid: send(reply(r, "warm_ok", capabilities={
                    "warm_up": _warm["state"], "device": _warm["device"],
                    "warm_ms": _warm["ms"], "load_ms": transcriber.load_ms,
                    "fallback": _warm["fallback"],
                }))
            )
        elif typ == "transcribe":
            pool.submit(handle_transcribe, transcriber, msg, time.perf_counter())
        elif typ == "speak":
            # Off the speech worker: ZENO can listen while it prepares speech.
            def _speak(r=rid, m=msg):
                try:
                    out = tts.synthesize(m.get("text", ""), float(m.get("speed", 1.0)))
                    if not is_cancelled(r):
                        send(reply(r, "speech", **out))
                except Exception as e:
                    if not is_cancelled(r):
                        send(reply(r, "error", error=f"no speech: {str(e)[:200]}"))
            threading.Thread(target=_speak, name="zeno-tts", daemon=True).start()
        elif typ == "plan" and "planner" in msg:
            # Network I/O off the speech worker so transcription never waits.
            def _suggest(r=rid, m=msg):
                try:
                    send(reply(r, "plan_result", intent=suggest(m["planner"], m.get("text", ""))))
                except (PlannerRejected, ProviderError) as e:
                    send(reply(r, "error", error=str(e)[:300]))
            threading.Thread(target=_suggest, name="zeno-plan", daemon=True).start()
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
    pool.stop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
