"""Local speech recognition with Faster-Whisper (SYSTRAN, MIT).

The model is loaded from a local directory only (HF_HUB_OFFLINE=1 is set by
the broker); this module never downloads anything at runtime. Provision the
model once with scripts/setup-assistant.ps1 -DownloadModel.
"""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

DEFAULT_MODEL = "small"  # multilingual; best of these for Tamil
# Preference order when several are provisioned (all multilingual).
MODEL_PREFERENCE = ("small", "base", "tiny")
# Decoding bias only (never instructions): spell the wake word "Zeno" and keep
# spoken numbers as words, because dictated text must stay as spoken.
NUMBER_STYLE_PROMPT = "Zeno, open Notepad and type meeting at four. Zeno, stop. Write twelve notes, not 12."


def models_root() -> Path:
    return Path(os.environ.get("LOCALAPPDATA", Path.home())) / "ZENO" / "models"


def model_dir() -> Path:
    env = os.environ.get("ZENO_WHISPER_MODEL_DIR")
    if env:
        return Path(env)
    for name in MODEL_PREFERENCE:
        d = models_root() / f"faster-whisper-{name}"
        if (d / "model.bin").exists():
            return d
    return models_root() / f"faster-whisper-{DEFAULT_MODEL}"


@dataclass
class Availability:
    speech: bool
    engine: str | None
    reason: str | None
    languages: list[str]


def availability() -> Availability:
    try:
        import faster_whisper  # noqa: F401
    except ModuleNotFoundError as e:  # pragma: no cover - depends on host
        return Availability(
            False, None, f"Speech engine incomplete (missing module '{e.name}'). Run scripts\\setup-assistant.ps1.", []
        )
    except Exception as e:  # pragma: no cover - depends on host
        return Availability(False, None, f"Speech engine failed to load ({type(e).__name__}).", [])
    md = model_dir()
    if not (md / "model.bin").exists():
        return Availability(
            False,
            "faster-whisper",
            f"Speech model not provisioned at {md}. Run scripts\\setup-assistant.ps1 -DownloadModel.",
            [],
        )
    return Availability(True, f"faster-whisper ({md.name}, on device)", None, ["en", "ta", "ta-en (experimental)"])


class Transcriber:
    def __init__(self) -> None:
        self._model = None

    def _load(self):
        if self._model is None:
            from faster_whisper import WhisperModel

            # int8 on CPU keeps memory modest and needs no GPU.
            # 0 = CTranslate2 default. More threads measured slower on a hybrid
            # (P/E-core) i5-12500H: 3.2-3.6 s vs 2.4 s warm for a 3 s clip.
            threads = int(os.environ.get("ZENO_WHISPER_THREADS", "0"))
            self._model = WhisperModel(
                str(model_dir()), device="cpu", compute_type="int8", cpu_threads=threads, local_files_only=True
            )
        return self._model

    def transcribe(self, audio_path: str, language: str = "auto") -> tuple[str, str, float]:
        model = self._load()
        lang = None if language == "auto" else language
        samples = read_wav_16k_mono(audio_path)
        segments, info = model.transcribe(
            samples,
            language=lang,
            vad_filter=True,
            # Greedy decoding: short commands, latency matters more than beam search.
            beam_size=int(os.environ.get("ZENO_WHISPER_BEAM", "1")),
            condition_on_previous_text=False,
            # Whisper normalises "four" to "4"; dictated text must stay as spoken.
            initial_prompt=NUMBER_STYLE_PROMPT if lang in (None, "en") else None,
        )
        text = " ".join(s.text.strip() for s in segments).strip()
        return text, info.language or "unknown", float(info.language_probability or 0.0)


def read_wav_16k_mono(path: str):
    """Decode ZENO's own clip format (16 kHz, mono, 16-bit PCM WAV) with the
    standard library. Avoids the PyAV/FFmpeg decoder entirely (PyAV 19 is
    incompatible with faster-whisper 1.1.1's decode_audio)."""
    import wave

    import numpy as np

    with wave.open(path, "rb") as w:
        if w.getnchannels() != 1 or w.getsampwidth() != 2 or w.getframerate() != 16000:
            raise ValueError("expected 16 kHz mono 16-bit PCM WAV")
        if w.getnframes() > 16000 * 60:
            raise ValueError("clip longer than 60 s")
        raw = w.readframes(w.getnframes())
    return np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0


def check_audio_path(path: str) -> Path:
    """Only accept WAV clips inside the broker's private audio directory."""
    p = Path(path).resolve()
    allowed = os.environ.get("ZENO_AUDIO_DIR")
    if not allowed:
        raise PermissionError("audio directory not configured")
    root = Path(allowed).resolve()
    if root != p.parent or p.suffix.lower() != ".wav" or not p.name.startswith("utt-"):
        raise PermissionError("audio path outside the private audio directory")
    if not p.is_file() or p.stat().st_size > 10 * 1024 * 1024:
        raise PermissionError("audio clip missing or too large")
    return p
