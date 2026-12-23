"""Local neural voice for Tamil and Tanglish replies (Piper, on this PC).

Windows ships no Tamil voice by default, and an English voice reading Tamil
script is noise. The voice is a Piper model in %LOCALAPPDATA%\\ZENO\\voices
(or ZENO_VOICE_DIR); Piper runs in this process, text never leaves the PC
and nothing is written to disk.

Tanglish ("Seri, naan check panren") is turned into Tamil script for
pronunciation only: the text on screen stays as it is, and English words and
names keep their own spelling.
"""

from __future__ import annotations

import base64
import io
import os
import re
import threading
import time
import wave
from pathlib import Path

MAX_CHARS = 400
# A reply line is at most 1 MiB: 22 kHz mono 16-bit is ~59 kB of base64 per
# second, so a clip is capped well below that. Longer texts come in pieces.
MAX_WAV = 700_000

_lock = threading.Lock()
_voice = None
_voice_path: Path | None = None


def voice_dir() -> Path:
    d = os.environ.get("ZENO_VOICE_DIR")
    if d:
        return Path(d)
    return Path(os.environ.get("LOCALAPPDATA", str(Path.home()))) / "ZENO" / "voices"


def find_voice() -> Path | None:
    d = voice_dir()
    if not d.is_dir():
        return None
    return next((p for p in sorted(d.glob("ta_IN-*.onnx")) if p.with_suffix(".onnx.json").is_file()), None)


def _piper():
    """The Piper package (renamed piper_tts in 1.9; the old name goes in 2.0)."""
    try:
        import piper_tts

        return piper_tts
    except ImportError:
        import piper

        return piper


def status() -> dict:
    try:
        _piper()
    except Exception:
        return {"tamil_voice": False, "reason": "the voice engine isn't installed"}
    v = find_voice()
    return {"tamil_voice": v is not None, "reason": None if v else "the Tamil voice isn't downloaded"}


# ------------------------------------------------------------- Tanglish

_VOWELS = [("aa", "ஆ", "ா"), ("ai", "ஐ", "ை"), ("au", "ஔ", "ௌ"), ("ae", "ஏ", "ே"), ("ee", "ஈ", "ீ"), ("ii", "ஈ", "ீ"), ("oo", "ஊ", "ூ"), ("uu", "ஊ", "ூ"),
           ("a", "அ", ""), ("i", "இ", "ி"), ("u", "உ", "ு"), ("e", "எ", "ெ"), ("o", "ஒ", "ொ")]
_CONS = [("ngk", "ங்க"), ("nth", "ந்த"), ("ndh", "ந்த"), ("nd", "ண்ட"), ("nj", "ஞ்ச"), ("ng", "ங்க"), ("nk", "ங்க"), ("nn", "ன்ன"), ("tch", "ச்ச"), ("cch", "ச்ச"), ("chch", "ச்ச"),
         ("tth", "த்த"), ("ddh", "த்த"), ("thth", "த்த"), ("kk", "க்க"), ("tt", "ட்ட"), ("pp", "ப்ப"), ("mm", "ம்ம"), ("ll", "ல்ல"), ("rr", "ற்ற"), ("yy", "ய்ய"), ("vv", "வ்வ"),
         ("zh", "ழ"), ("sh", "ஷ"), ("ch", "ச"), ("th", "த"), ("dh", "த"), ("gn", "ஞ"), ("kh", "க"), ("gh", "க"), ("bh", "ப"), ("ph", "ஃப"),
         ("k", "க"), ("g", "க"), ("c", "க"), ("q", "க"), ("s", "ச"), ("j", "ஜ"), ("t", "ட"), ("d", "ட"), ("n", "ன"), ("p", "ப"), ("b", "ப"), ("m", "ம"),
         ("y", "ய"), ("r", "ர"), ("l", "ல"), ("v", "வ"), ("w", "வ"), ("h", "ஹ"), ("f", "ஃப"), ("x", "க்ஸ"), ("z", "ஸ")]
# Words whose casual spelling hides a long vowel or a dental/retroflex sound.
_WORDS = {
    "naan": "நான்", "nan": "நான்", "nee": "நீ", "neenga": "நீங்க", "unga": "உங்க", "enga": "எங்க", "en": "என்", "un": "உன்", "avanga": "அவங்க",
    "idhu": "இது", "ithu": "இது", "adhu": "அது", "athu": "அது", "edhu": "எது", "idha": "இத", "adha": "அத", "indha": "இந்த", "andha": "அந்த", "entha": "எந்த", "endha": "எந்த",
    "enna": "என்ன", "yen": "ஏன்", "epdi": "எப்படி", "eppadi": "எப்படி", "ippo": "இப்போ", "ippa": "இப்ப", "appo": "அப்போ", "eppo": "எப்போ", "inga": "இங்க", "anga": "அங்க",
    "seri": "சரி", "sari": "சரி", "aama": "ஆமா", "ama": "ஆமா", "illa": "இல்ல", "illai": "இல்லை", "irukku": "இருக்கு", "iruku": "இருக்கு", "irukka": "இருக்கா", "irukken": "இருக்கேன்", "irukinga": "இருக்கீங்க", "irukeenga": "இருக்கீங்க",
    "vanakkam": "வணக்கம்", "nandri": "நன்றி", "nalla": "நல்ல", "nalladhu": "நல்லது", "romba": "ரொம்ப", "konjam": "கொஞ்சம்", "vera": "வேற", "venum": "வேணும்", "venuma": "வேணுமா", "vendaam": "வேண்டாம்", "vendam": "வேண்டாம்",
    "pannu": "பண்ணு", "panren": "பண்றேன்", "pannren": "பண்றேன்", "pannunga": "பண்ணுங்க", "panna": "பண்ண", "panni": "பண்ணி", "pannanum": "பண்ணணும்", "pannalaam": "பண்ணலாம்", "pannalam": "பண்ணலாம்", "pannitten": "பண்ணிட்டேன்", "panniten": "பண்ணிட்டேன்", "pannala": "பண்ணல", "panra": "பண்ற", "panradhu": "பண்றது",
    "sollu": "சொல்லு", "sollunga": "சொல்லுங்க", "solren": "சொல்றேன்", "sonna": "சொன்ன", "paaru": "பாரு", "paarunga": "பாருங்க", "paakalam": "பாக்கலாம்", "paakkalaam": "பாக்கலாம்", "pesuren": "பேசுறேன்", "pesala": "பேசல",
    "aachu": "ஆச்சு", "aagudhu": "ஆகுது", "aagum": "ஆகும்", "mudinjudhu": "முடிஞ்சுது", "mudiyum": "முடியும்", "mudiyaadhu": "முடியாது", "theriyum": "தெரியும்", "theriyala": "தெரியல", "puriyala": "புரியல", "kelunga": "கேளுங்க",
    "naal": "நாள்", "neram": "நேரம்", "velai": "வேலை", "veedu": "வீடு", "thirandhaachu": "திறந்தாச்சு", "innum": "இன்னும்", "edhuvum": "எதுவும்", "ellam": "எல்லாம்", "ellaam": "எல்லாம்", "mattum": "மட்டும்", "aana": "ஆனா", "aanaa": "ஆனா", "adhaan": "அதான்", "athaan": "அதான்", "dhaan": "தான்", "thaan": "தான்", "than": "தான்", "kitta": "கிட்ட", "kooda": "கூட", "mela": "மேல", "keezha": "கீழ", "munnadi": "முன்னாடி", "pinnadi": "பின்னாடி", "inimel": "இனிமேல்", "onnu": "ஒண்ணு", "rendu": "ரெண்டு", "moonu": "மூணு", "naalu": "நாலு", "anju": "அஞ்சு",
}
_SUFFIX = [("-kku", "க்கு"), ("-ku", "க்கு"), ("-la", "ல"), ("-le", "ல"), ("-a", "அ"), ("-ah", "ஆ"), ("-oda", "ஓட"), ("-um", "உம்"), ("-aa", "ஆ"), ("-nu", "ன்னு"), ("-ai", "ஐ")]
# Endings that only Tamil words have when written in English letters.
_TAMIL_END = re.compile(r"(?:nga|kku|udhu|adhu|dhu|thu|aachu|achu|ren|raan|raanga|tten|tta|unga|anum|alaam|alam|kaaga|ukku|illa|oda|ndhu|nnu|kkum|vaa|aama)$")
_ENGLISH_LIKE = re.compile(r"(?:tion|ing|ght|ck|ould|ness|ment|ware|soft|book|open|app|file|net)")


def is_tanglish(text: str) -> bool:
    if re.search(r"[\u0B80-\u0BFF]", text):
        return False
    words = re.findall(r"[a-z]+", text.lower())
    hits = sum(w in _WORDS for w in words)
    return hits >= 2 or (hits == 1 and len(words) <= 4)


def _translit(w: str) -> str:
    out, i, w = [], 0, w.lower()
    pending = False  # the last letter is a consonant waiting for its vowel
    while i < len(w):
        v = next((x for x in _VOWELS if w.startswith(x[0], i)), None)
        if v:
            # A single final "e"/"o" in casual spelling is the long sound.
            sign, full = v[2], v[1]
            if i + len(v[0]) == len(w) and v[0] in "eo":
                sign, full = ("ே", "ஏ") if v[0] == "e" else ("ோ", "ஓ")
            if pending:
                out.append(sign)
            else:
                out.append(full)
            pending = False
            i += len(v[0])
            continue
        c = next((x for x in _CONS if w.startswith(x[0], i)), None)
        if not c:
            i += 1
            continue
        if pending:
            out.append("்")
        t = c[1]
        if i == 0 and c[0] == "n":
            t = "ந"
        out.append(t)
        pending = True
        i += len(c[0])
    if pending:
        out.append("்")
    return "".join(out)


def tamil_script(text: str) -> str:
    """Tanglish with its Tamil words in Tamil script; the rest unchanged."""

    def word(m: re.Match) -> str:
        w = m.group(0)
        low = w.lower()
        if low in _WORDS:
            return _WORDS[low]
        for s, t in _SUFFIX:
            if low.endswith(s) and len(low) > len(s) + 1:
                stem = w[: -len(s)]
                head = _WORDS.get(stem.lower(), stem)
                # "app-la": the English word keeps its spelling, the ending is spoken.
                return f"{head} {t}" if head == stem else head + t
        if "-" in w or w[0].isupper() and m.start() > 0 or _ENGLISH_LIKE.search(low):
            return w
        return _translit(low) if _TAMIL_END.search(low) and len(low) > 3 else w

    return re.sub(r"[A-Za-z]+(?:-[a-z]+)?", word, text)


# ------------------------------------------------------------- synthesis


def _load():
    global _voice, _voice_path
    path = find_voice()
    if path is None:
        raise RuntimeError("the Tamil voice isn't downloaded (Settings > Voice)")
    if _voice is None or _voice_path != path:
        _voice = _piper().PiperVoice.load(str(path))
        _voice_path = path
    return _voice


def synthesize(text: str, speed: float = 1.0) -> dict:
    text = " ".join(text.split())[:MAX_CHARS]
    if not text:
        raise ValueError("nothing to say")
    spoken = tamil_script(text) if is_tanglish(text) else text
    t0 = time.perf_counter()
    with _lock:
        voice = _load()
        load_ms = int((time.perf_counter() - t0) * 1000)
        buf = io.BytesIO()
        with wave.open(buf, "wb") as w:
            _run(voice, spoken, w, speed)
    data = buf.getvalue()
    if len(data) > MAX_WAV:
        raise ValueError("too long for one clip")
    with wave.open(io.BytesIO(data)) as r:
        audio_ms = int(r.getnframes() * 1000 / r.getframerate())
    return {
        "audio_b64": base64.b64encode(data).decode("ascii"),
        "timings": {"synth_ms": int((time.perf_counter() - t0) * 1000) - load_ms, "load_ms": load_ms, "audio_ms": audio_ms},
    }


def _run(voice, text: str, out: wave.Wave_write, speed: float) -> None:
    length = 1.0 / min(2.0, max(0.6, speed))
    voice.synthesize_wav(text, out, syn_config=_piper().SynthesisConfig(length_scale=length))
