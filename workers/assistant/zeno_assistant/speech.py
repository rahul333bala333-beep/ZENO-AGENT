"""Local speech recognition with Faster-Whisper (SYSTRAN, MIT).

The model is loaded from a local directory only (HF_HUB_OFFLINE=1 is set by
the broker); this module never downloads anything at runtime. Provision the
model once with scripts/setup-assistant.ps1 -DownloadModel.
"""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

DEFAULT_MODEL = "small"  # multilingual; covers English and Tamil


def model_dir() -> Path:
    env = os.environ.get("ZENO_WHISPER_MODEL_DIR")
    if env:
        return Path(env)
    base = Path(os.environ.get("LOCALAPPDATA", Path.home())) / "ZENO" / "models"
    return base / f"faster-whisper-{DEFAULT_MODEL}"


@dataclass
class Availability:
    speech: bool
    engine: str | None
    reason: str | None
    languages: list[str]


def availability() -> Availability:
    try:
        import faster_whisper  # noqa: F401
    except Exception:  # pragma: no cover - depends on host
        return Availability(False, None, "faster-whisper is not installed. Run scripts\\setup-assistant.ps1.", [])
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
            self._model = WhisperModel(str(model_dir()), device="cpu", compute_type="int8", local_files_only=True)
        return self._model

    def transcribe(self, audio_path: str, language: str = "auto") -> tuple[str, str, float]:
        model = self._load()
        lang = None if language == "auto" else language
        segments, info = model.transcribe(
            audio_path,
            language=lang,
            vad_filter=True,
            beam_size=5,
            condition_on_previous_text=False,
        )
        text = " ".join(s.text.strip() for s in segments).strip()
        return text, info.language or "unknown", float(info.language_probability or 0.0)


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
