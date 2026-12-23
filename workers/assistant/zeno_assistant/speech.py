"""Local speech recognition with Faster-Whisper (SYSTRAN, MIT).

The model is loaded from a local directory only (HF_HUB_OFFLINE=1 is set by
the broker); this module never downloads anything at runtime. Provision the
model once with scripts/setup-assistant.ps1 -DownloadModel.

Performance design:
* The model is loaded once per sidecar process and warmed up at start, so
  every command after the first pays only decode time.
* An NVIDIA GPU is used when CUDA, cuBLAS 12 and cuDNN 9 are available
  (float16); otherwise CPU int8. ZENO_WHISPER_DEVICE=cpu|cuda forces one.
* Audio arrives in memory (base64 WAV over the private pipe), never on disk.
"""

from __future__ import annotations

import base64
import io
import os
import sys
import time
from dataclasses import dataclass
from pathlib import Path



def total_ram_gb() -> float:
    """Physical memory Windows can use (0 when it can't be read)."""
    try:
        import ctypes

        class Status(ctypes.Structure):
            _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong), *((n, ctypes.c_ulonglong) for n in ("total", "avail", "total_page", "avail_page", "total_virtual", "avail_virtual", "ext"))]

        st = Status()
        st.length = ctypes.sizeof(st)
        return st.total / 1e9 if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(st)) else 0.0
    except Exception:
        return 0.0


def save_memory(ram_gb: float) -> bool:
    """On a PC with little memory, leave out Intel MKL on the CPU: it reserves
    1.9 GB that is never used (2.8 GB committed with it, 0.84 GB without).
    The price, on 6 native Tamil clips: 10 % slower, 23.2 % instead of 21.8 %
    character errors; so PCs with 12 GB or more keep it. Must run before
    ctranslate2 is imported."""
    low = 0 < ram_gb < 12
    if low:
        os.environ.setdefault("CT2_USE_MKL", "0")
    return low


save_memory(total_ram_gb())

DEFAULT_MODEL = "small"  # multilingual; best of these for Tamil
# Preference order when several are provisioned (all multilingual).
MODEL_PREFERENCE = ("small", "base", "tiny")
# No initial prompt. The earlier style prompt ("Zeno, open Notepad and type
# meeting at four. Zeno, stop.") was echoed back by Whisper on non-speech
# audio (room noise, breath, clicks): 40/40 noise clips decoded to "Zeno,
# open Notepad" or "Zeno, stop." in command mode, which opened Notepad during
# the live microphone session. A prompt must never contain a command.
STYLE_PROMPT = None
# Proper names the decoder should prefer; user project aliases are appended.
# Kept: same English WER as the prompt (1.0 %, 20 synthesized commands) and
# "Zeno, stop" is spelled right; without them "Xeno, stop" and WER 3.5 %.
DEFAULT_HOTWORDS = "Zeno Notepad Stayzy VS Code Tanglish"
MAX_CLIP_SECONDS = 30

# Quality gate on Whisper's own per-segment signals (decided on the GPU model:
# 40 noise clips had no-speech probability 0.68-0.89, 20 spoken commands
# 0.01-0.04). A rejected segment is never a command.
NO_SPEECH_REJECT = float(os.environ.get("ZENO_NO_SPEECH_REJECT", "0.6"))
NO_SPEECH_DOUBT = 0.4  # with a low log-probability as well
LOGPROB_DOUBT = -0.6
LOGPROB_REJECT = -1.2  # garbled even if Whisper thinks it is speech
COMPRESSION_REJECT = 2.4  # repetition loops ("you you you ...")


def beam_for(samples: int, device: str | None) -> int:
    """Beam width. Sentences on a GPU get Whisper's usual search: 26 native
    Tamil recordings (FLEURS), four runs each: 24.4-26.5 % character errors
    instead of 27.2-31.6 %, for under 0.1 s more. Short commands and CPU-only PCs stay greedy, as measured."""
    forced = os.environ.get("ZENO_WHISPER_BEAM")
    if forced:
        return max(1, int(forced))
    return 5 if device == "cuda" and samples > 3 * 16000 else 1


def quality_gate(no_speech_prob: float, avg_logprob: float, compression_ratio: float, text: str) -> str | None:
    """Return why a decoded segment must be ignored, or None to accept it."""
    if not text.strip():
        return None  # plain silence is reported as such by the caller
    if no_speech_prob >= NO_SPEECH_REJECT:
        return "no speech"
    if no_speech_prob >= NO_SPEECH_DOUBT and avg_logprob < LOGPROB_DOUBT:
        return "no speech"
    if avg_logprob < LOGPROB_REJECT:
        return "unclear"
    if compression_ratio > COMPRESSION_REJECT:
        return "unclear"
    return None


def models_root() -> Path:
    return Path(os.environ.get("LOCALAPPDATA", Path.home())) / "ZENO" / "models"


def model_dir() -> Path:
    env = os.environ.get("ZENO_WHISPER_MODEL_DIR")
    if env:
        return Path(env)
    name = os.environ.get("ZENO_WHISPER_MODEL")
    if name:
        return models_root() / f"faster-whisper-{name}"
    for name in MODEL_PREFERENCE:
        d = models_root() / f"faster-whisper-{name}"
        if (d / "model.bin").exists():
            return d
    return models_root() / f"faster-whisper-{DEFAULT_MODEL}"


def _add_cuda_dll_dirs() -> list[str]:
    """pip's nvidia-* wheels ship the CUDA DLLs inside site-packages; put them
    on the DLL search path before CTranslate2 loads them."""
    added = []
    for base in map(Path, sys.path):
        nv = base / "nvidia"
        if not nv.is_dir():
            continue
        for sub in ("cublas", "cudnn", "cuda_runtime", "cuda_nvrtc"):
            b = nv / sub / "bin"
            if b.is_dir():
                os.environ["PATH"] = str(b) + os.pathsep + os.environ.get("PATH", "")
                if hasattr(os, "add_dll_directory"):
                    os.add_dll_directory(str(b))
                added.append(str(b))
    return added


def choose_device() -> tuple[str, str]:
    """Return (device, compute_type)."""
    forced = os.environ.get("ZENO_WHISPER_DEVICE", "auto").lower()
    if forced == "cpu":
        return "cpu", "int8"
    try:
        _add_cuda_dll_dirs()
        import ctranslate2

        if ctranslate2.get_cuda_device_count() > 0 and "float16" in ctranslate2.get_supported_compute_types("cuda"):
            return "cuda", "float16"
    except Exception:
        pass
    if forced == "cuda":
        raise RuntimeError("CUDA requested but not available")
    return "cpu", "int8"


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


def digit_token_ids(tokenizer) -> list[int]:
    """Token ids whose text contains a digit. Suppressing them makes Whisper
    write numbers the way they were spoken ("nine thirty", not "9.30")."""
    ids = []
    for tok_id in range(tokenizer.eot):  # text tokens only, no specials
        try:
            s = tokenizer.decode([tok_id])
        except Exception:
            continue
        if any(ch.isdigit() for ch in s):
            ids.append(tok_id)
    return ids


def _hotwords(mode: str, extra: str | None) -> str | None:
    """Proper names the decoder should prefer. In wake mode only the wake word
    itself is biased, and nothing else, to limit false triggers."""
    if mode == "wake":
        return "Zeno"
    words = (DEFAULT_HOTWORDS + " " + (extra or "")).strip()
    return words[:200] or None


def _probe(model) -> None:
    """One real decode of 0.5 s of silence; raises if the device cannot run."""
    import numpy as np

    segs, _ = model.transcribe(np.zeros(8000, dtype=np.float32), language="en", beam_size=1, vad_filter=False)
    list(segs)


class Transcriber:
    def __init__(self) -> None:
        self._model = None
        self.device = "cpu"
        self.compute_type = "int8"
        self.load_ms = 0
        self.fallback_reason: str | None = None
        self._silence_feats = None
        self._digit_ids: list[int] | None = None

    def load(self):
        if self._model is None:
            from faster_whisper import WhisperModel

            t0 = time.perf_counter()
            self.device, self.compute_type = choose_device()
            # 0 = CTranslate2 default. More threads measured slower on a hybrid
            # (P/E-core) i5-12500H: 3.2-3.6 s vs 2.4 s warm for a 3 s clip.
            threads = int(os.environ.get("ZENO_WHISPER_THREADS", "0"))
            try:
                model = WhisperModel(
                    str(model_dir()),
                    device=self.device,
                    compute_type=self.compute_type,
                    cpu_threads=threads,
                    local_files_only=True,
                )
                if self.device != "cpu":
                    # CTranslate2 loads cuBLAS/cuDNN lazily: a model can load on
                    # CUDA and still fail on the first encode. Probe it now.
                    _probe(model)
                self._model = model
            except Exception as e:
                if self.device == "cpu" or os.environ.get("ZENO_WHISPER_DEVICE", "auto").lower() == "cuda":
                    raise
                # GPU present but its runtime libraries failed: fall back to CPU.
                self.fallback_reason = f"{type(e).__name__}: {str(e)[:160]}"
                self.device, self.compute_type = "cpu", "int8"
                self._model = WhisperModel(
                    str(model_dir()), device="cpu", compute_type="int8", cpu_threads=threads, local_files_only=True
                )
            self.load_ms = int((time.perf_counter() - t0) * 1000)
        return self._model

    def warm_up(self) -> int:
        """Load the model and run one short decode so the first real command
        does not pay initialisation costs. Returns milliseconds spent."""
        import numpy as np

        t0 = time.perf_counter()
        model = self.load()
        try:
            segs, _ = model.transcribe(np.zeros(16000, dtype=np.float32), language="en", beam_size=1, vad_filter=False)
            list(segs)
        except Exception:
            pass
        return int((time.perf_counter() - t0) * 1000)

    def encode_silence(self) -> None:
        """One encoder pass on silence (GPU keep-warm). ~110 ms on a laptop GPU."""
        import numpy as np

        model = self.load()
        if self._silence_feats is None:
            self._silence_feats = model.feature_extractor(np.zeros(16000, dtype=np.float32))
        feats = self._silence_feats
        n = 3000
        if feats.shape[-1] < n:
            feats = np.pad(feats, ((0, 0), (0, n - feats.shape[-1])))
        model.encode(feats[:, :n])

    def _digits(self, model) -> list[int]:
        if self._digit_ids is None:
            try:
                from faster_whisper.tokenizer import Tokenizer

                tok = Tokenizer(model.hf_tokenizer, model.model.is_multilingual, task="transcribe", language="en")
                self._digit_ids = digit_token_ids(tok)
            except Exception:
                self._digit_ids = []
        return self._digit_ids

    def transcribe_samples(
        self,
        samples,
        language: str = "auto",
        numbers: str = "words",
        hotwords: str | None = None,
        mode: str = "command",
    ) -> dict:
        model = self.load()
        lang = None if language == "auto" else language
        suppress = [-1]
        if numbers == "words":
            suppress += self._digits(model)
        t0 = time.perf_counter()
        segments, info = model.transcribe(
            samples,
            language=lang,
            # The client already trims silence with its own VAD; a second
            # Silero pass only adds latency for short commands.
            vad_filter=False,
            beam_size=beam_for(len(samples), self.device),
            condition_on_previous_text=False,
            without_timestamps=True,
            initial_prompt=STYLE_PROMPT,
            hotwords=_hotwords(mode, hotwords),
            suppress_tokens=suppress,
        )
        segments = list(segments)
        text = " ".join(s.text.strip() for s in segments).strip()
        decode_ms = int((time.perf_counter() - t0) * 1000)
        nsp = max((float(s.no_speech_prob) for s in segments), default=0.0)
        alp = min((float(s.avg_logprob) for s in segments), default=0.0)
        cr = max((float(s.compression_ratio) for s in segments), default=0.0)
        return {
            "text": text,
            "language": info.language or "unknown",
            "probability": float(info.language_probability or 0.0),
            "decode_ms": decode_ms,
            "audio_ms": int(len(samples) / 16),
            "device": f"{self.device}/{self.compute_type}",
            "no_speech_prob": round(nsp, 3),
            "avg_logprob": round(alp, 3),
            "compression_ratio": round(cr, 2),
            "rejected": quality_gate(nsp, alp, cr, text),
        }

    # Backwards-compatible path-based entry point.
    def transcribe(self, audio_path: str, language: str = "auto") -> tuple[str, str, float]:
        r = self.transcribe_samples(read_wav_16k_mono(audio_path), language)
        return r["text"], r["language"], r["probability"]


def _decode_wav(fileobj):
    import wave

    import numpy as np

    with wave.open(fileobj, "rb") as w:
        if w.getnchannels() != 1 or w.getsampwidth() != 2 or w.getframerate() != 16000:
            raise ValueError("expected 16 kHz mono 16-bit PCM WAV")
        if w.getnframes() > 16000 * MAX_CLIP_SECONDS:
            raise ValueError(f"clip longer than {MAX_CLIP_SECONDS} s")
        raw = w.readframes(w.getnframes())
    return np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0


def read_wav_16k_mono(path: str):
    """Decode ZENO's own clip format (16 kHz, mono, 16-bit PCM WAV) with the
    standard library. Avoids the PyAV/FFmpeg decoder entirely (PyAV 19 is
    incompatible with faster-whisper 1.1.1's decode_audio)."""
    return _decode_wav(path)


def read_wav_b64(data: str):
    """Decode an in-memory base64 WAV clip (no disk involved)."""
    try:
        raw = base64.b64decode(data, validate=True)
    except Exception:
        raise ValueError("audio_b64 is not valid base64") from None
    if raw[:4] != b"RIFF" or raw[8:12] != b"WAVE":
        raise ValueError("audio_b64 is not a WAV clip")
    return _decode_wav(io.BytesIO(raw))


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
