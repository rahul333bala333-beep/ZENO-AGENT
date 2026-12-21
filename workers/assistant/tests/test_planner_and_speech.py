import json
import os
from pathlib import Path

import pytest

from zeno_assistant.planner import PlannerRejected, plan, validate_model_intent
from zeno_assistant.speech import check_audio_path, read_wav_16k_mono


def _wav(path: Path, rate=16000, channels=1, frames=1600):
    import wave

    with wave.open(str(path), "wb") as w:
        w.setnchannels(channels)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(b"\x00\x40" * frames * channels)


def test_wav_decoder(tmp_path: Path):
    np = pytest.importorskip("numpy")
    ok = tmp_path / "utt-a.wav"
    _wav(ok)
    s = read_wav_16k_mono(str(ok))
    assert s.dtype == np.float32 and len(s) == 1600 and abs(s[0] - 0.5) < 1e-6
    for bad in [dict(rate=44100), dict(channels=2)]:
        p = tmp_path / "utt-b.wav"
        _wav(p, **bad)
        with pytest.raises(ValueError):
            read_wav_16k_mono(str(p))


def test_model_intent_valid():
    i = validate_model_intent(json.dumps({"kind": "notepad_type", "app": "notepad", "text": "hi", "confidence": 0.9}))
    assert i["parser"] == "model"
    assert i["control"] is None


@pytest.mark.parametrize(
    "obj",
    [
        {"kind": "notepad_type", "app": "notepad", "text": "x", "confidence": 0.9, "target_ref": "tref_1"},
        {"kind": "notepad_type", "app": "notepad", "text": "x", "confidence": 0.9, "approved": True},
        {"kind": "shell", "confidence": 1},
        {"kind": "app_launch", "app": "cmd.exe", "confidence": 1},
        {"kind": "notepad_type", "app": "notepad", "text": "", "confidence": 1},
        {"kind": "window_move", "direction": "up", "confidence": 1},
        {"kind": "unknown", "confidence": 3},
    ],
)
def test_model_cannot_mint_refs_approvals_or_tools(obj):
    with pytest.raises(PlannerRejected):
        validate_model_intent(json.dumps(obj))


class FakeCloud:
    name = "fake"
    is_cloud = True

    def complete_json(self, system, user, schema, timeout_s):
        return json.dumps({"kind": "unknown", "confidence": 0.1})


def test_cloud_planning_needs_consent():
    with pytest.raises(PlannerRejected):
        plan(FakeCloud(), "hello", cloud_consent=False)
    assert plan(FakeCloud(), "hello", cloud_consent=True)["kind"] == "unknown"


def test_no_planner_configured():
    with pytest.raises(PlannerRejected):
        plan(None, "hello", cloud_consent=True)


def test_audio_path_confined(tmp_path: Path, monkeypatch):
    monkeypatch.setenv("ZENO_AUDIO_DIR", str(tmp_path))
    ok = tmp_path / "utt-0011.wav"
    ok.write_bytes(b"RIFF0000WAVE")
    assert check_audio_path(str(ok)) == ok.resolve()
    outside = tmp_path.parent / "utt-0011.wav"
    outside.write_bytes(b"RIFF")
    for bad in [str(outside), str(tmp_path / "secret.txt"), str(tmp_path / ".." / "x.wav")]:
        with pytest.raises(PermissionError):
            check_audio_path(bad)
    monkeypatch.delenv("ZENO_AUDIO_DIR")
    with pytest.raises(PermissionError):
        check_audio_path(str(ok))


# ---- speech quality gate (live session: noise decoded as "Zeno, open Notepad")

def test_prompt_never_contains_a_command():
    from zeno_assistant import speech

    # The old prompt was echoed on noise and opened Notepad.
    assert speech.STYLE_PROMPT is None or not any(
        w in speech.STYLE_PROMPT.lower() for w in ("open", "type", "stop", "launch", "close", "delete")
    )


@pytest.mark.parametrize(
    "nsp,alp,cr,text,expected",
    [
        # Measured on the GPU model: noise clips decoded by the old prompt.
        (0.746, -0.62, 0.9, "Zeno, open Notepad.", "no speech"),
        (0.886, -0.80, 0.9, "Zeno, stop.", "no speech"),
        (0.683, -0.61, 0.9, "Zeno Notepad", "no speech"),
        (0.45, -0.75, 1.0, "you", "no speech"),
        (0.05, -1.5, 1.0, "garbled words", "unclear"),
        (0.02, -0.3, 3.1, "you you you you you you you you", "unclear"),
        # Spoken commands: no-speech 0.01-0.04, log-prob above -0.5.
        (0.013, -0.34, 0.99, "Open Calculator", None),
        (0.037, -0.49, 0.95, "Zeno, stop.", None),
        (0.45, -0.3, 1.0, "what's my volume", None),
        (0.9, -2.0, 1.0, "", None),  # empty text is reported as silence by the caller
    ],
)
def test_quality_gate(nsp, alp, cr, text, expected):
    from zeno_assistant.speech import quality_gate

    assert quality_gate(nsp, alp, cr, text) == expected
