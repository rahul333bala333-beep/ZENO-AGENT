import json

import pytest

from zeno_assistant.protocol import MAX_LINE, ProtocolError, encode, parse_line, reply

RID = "req_" + "a" * 32


def line(**kw):
    m = {"v": 1, "request_id": RID, "type": "hello"}
    m.update(kw)
    return json.dumps(m)


def test_valid_hello():
    assert parse_line(line())["type"] == "hello"


@pytest.mark.parametrize(
    "bad",
    [
        line(approve=True),  # unknown field fails closed
        line(type="exec"),  # unknown type
        line(request_id="req_123"),  # bad id
        line(v=2),
        line(language="fr"),
        line(timeout_ms=10),
        "[1,2,3]",
        "not json",
    ],
)
def test_rejects(bad):
    with pytest.raises(ProtocolError):
        parse_line(bad)


def test_size_limit():
    with pytest.raises(ProtocolError):
        parse_line(b"x" * (MAX_LINE + 1))


def test_reply_roundtrip():
    data = encode(reply(RID, "transcript", text="open notepad", detected_language="en", language_probability=0.9))
    assert data.endswith(b"\n")
    assert parse_line(data.rstrip(b"\n"))["text"] == "open notepad"


def test_audio_and_mode_fields():
    assert parse_line(line(type="transcribe", audio_b64="UklGRg==", mode="wake", numbers="words"))["mode"] == "wake"
    assert parse_line(line(type="warm", timeout_ms=20000))["type"] == "warm"
    for bad in [
        line(type="transcribe", mode="shell"),
        line(type="transcribe", numbers="roman"),
        line(type="transcribe", audio_b64=5),
        line(type="transcribe", audio_b64="A" * 1_000_001),
        line(type="transcribe", hotwords="x" * 201),
    ]:
        with pytest.raises(ProtocolError):
            parse_line(bad)


def test_in_memory_wav_decoder():
    import base64
    import io
    import wave

    np = pytest.importorskip("numpy")
    from zeno_assistant.speech import read_wav_b64

    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(16000)
        w.writeframes(b"\x00\x40" * 1600)
    s = read_wav_b64(base64.b64encode(buf.getvalue()).decode())
    assert s.dtype == np.float32 and len(s) == 1600
    with pytest.raises(ValueError):
        read_wav_b64(base64.b64encode(b"not a wav at all").decode())
    with pytest.raises(ValueError):
        read_wav_b64("%%%")


def test_worker_keep_warm_wakes_idle_worker():
    """Regression: the idle worker blocked on its queue and never ran keep-warm passes."""
    import time

    from zeno_assistant.__main__ import Worker

    class FakeT:
        device = "cuda"
        n = 0

        def encode_silence(self):
            FakeT.n += 1
            time.sleep(0.01)

    w = Worker(FakeT())
    time.sleep(0.05)
    w.keep_warm(0.2)
    time.sleep(0.35)
    w.stop()
    assert FakeT.n >= 5


def test_worker_no_keep_warm_on_cpu():
    import time

    from zeno_assistant.__main__ import Worker

    class FakeT:
        device = "cpu"
        n = 0

        def encode_silence(self):
            FakeT.n += 1

    w = Worker(FakeT())
    w.keep_warm(0.2)
    time.sleep(0.3)
    w.stop()
    assert FakeT.n == 0
