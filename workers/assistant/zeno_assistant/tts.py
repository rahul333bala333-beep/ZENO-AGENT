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
    "naal": "நாள்", "neram": "நேரம்", "velai": "வேலை", "veedu": "வீடு", "thirandhaachu": "திறந்தாச்சு", "innum": "இன்னும்", "edhuvum": "எதுவும்", "ellam": "எல்லாம்", "ellaam": "எல்லாம்", "mattum": "மட்டும்", "aana": "ஆனா", "aanaa": "ஆனா", "adhaan": "அதான்", "athaan": "அதான்", "dhaan": "தான்", "thaan": "தான்", "than": "தான்", "kitta": "கிட்ட", "kooda": "கூட", "mela": "மேல", "keezha": "கீழ", "munnadi": "முன்னாடி", "pinnadi": "பின்னாடி", "inimel": "இனிமேல்", "onnu": "ஒண்ணு", "rendu": "ரெண்டு", "moonu": "மூணு", "naalu": "நாலு", "anju": "அஞ்சு", "aaru": "ஆறு", "ezhu": "ஏழு", "ettu": "எட்டு", "onbadhu": "ஒன்பது", "pathu": "பத்து", "irupadhu": "இருபது", "muppadhu": "முப்பது", "naapadhu": "நாப்பது", "ambadhu": "அம்பது", "arubadhu": "அறுபது", "ezhubadhu": "எழுபது", "enbadhu": "எண்பது", "thonnooru": "தொண்ணூறு", "nooru": "நூறு",
}
# English words people say in Tamil sentences, as they are pronounced. The
# voice has no English sounds: spelled in Latin letters they come out garbled.
_LOAN = dict(p.split("=") for p in """
calculator=கால்குலேட்டர் notepad=நோட்பேட் computer=கம்ப்யூட்டர் laptop=லேப்டாப் pc=பிசி system=சிஸ்டம் window=விண்டோ windows=விண்டோஸ் screen=ஸ்க்ரீன் display=டிஸ்ப்ளே
open=ஓப்பன் close=க்ளோஸ் check=செக் start=ஸ்டார்ட் stop=ஸ்டாப் save=சேவ் delete=டிலீட் copy=காப்பி paste=பேஸ்ட் type=டைப் click=க்ளிக் search=சர்ச் download=டவுன்லோட் upload=அப்லோட் update=அப்டேட் install=இன்ஸ்டால் move=மூவ் change=சேஞ்ச் set=செட் send=சென்ட் ready=ரெடி continue=கன்டினியூ cancel=கேன்சல் undo=அண்டூ help=ஹெல்ப் explain=எக்ஸ்ப்ளெயின் try=ட்ரை work=வொர்க் run=ரன் play=ப்ளே pause=பாஸ் mute=ம்யூட்
file=ஃபைல் files=ஃபைல்ஸ் folder=ஃபோல்டர் document=டாக்குமென்ட் documents=டாக்குமென்ட்ஸ் downloads=டவுன்லோட்ஸ் desktop=டெஸ்க்டாப் browser=ப்ரவுசர் chrome=க்ரோம் edge=எட்ஜ் excel=எக்ஸெல் word=வேர்ட் app=ஆப் apps=ஆப்ஸ் page=பேஜ் tab=டேப் link=லிங்க் website=வெப்சைட் internet=இன்டர்நெட் network=நெட்வொர்க் wifi=வைஃபை bluetooth=ப்ளூடூத்
battery=பேட்டரி percent=பர்சென்ட் charge=சார்ஜ் volume=வால்யூம் sound=சவுண்ட் music=மியூசிக் song=சாங் brightness=ப்ரைட்னஸ் memory=மெமரி ram=ராம் storage=ஸ்டோரேஜ் disk=டிஸ்க் cpu=சிபியு gpu=ஜிபியு speed=ஸ்பீட் slow=ஸ்லோ fast=ஃபாஸ்ட் temporary=டெம்பரரி permanent=பெர்மனென்ட் data=டேட்டா
email=ஈமெயில் mail=மெயில் message=மெசேஜ் meeting=மீட்டிங் calendar=காலண்டர் reminder=ரிமைண்டர் time=டைம் today=டுடே office=ஆபீஸ் movie=மூவி phone=ஃபோன் photo=ஃபோட்டோ video=வீடியோ project=ப்ராஜெக்ட் error=எர்ரர் problem=ப்ராப்ளம் password=பாஸ்வேர்ட் settings=செட்டிங்ஸ் permission=பர்மிஷன் permissions=பர்மிஷன்ஸ் zeno=ஜீனோ
okay=ஓகே ok=ஓகே please=ப்ளீஸ் sorry=சாரி super=சூப்பர் hi=ஹாய் hello=ஹலோ bye=பை thanks=தேங்க்ஸ் tired=டயர்ட் rest=ரெஸ்ட் tea=டீ coffee=காஃபி left=லெஃப்ட் right=ரைட் side=சைட் full=ஃபுல் new=நியூ next=நெக்ஸ்ட் number=நம்பர் example=எக்ஸாம்பிள் difference=டிஃபரன்ஸ் model=மாடல் normal=நார்மல்
""".split())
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


_SIGN = {"அ": "", "ஆ": "ா", "இ": "ி", "உ": "ு", "ஐ": "ை", "ஓ": "ோ"}


def _join(head: str, end: str) -> str:
    """நார்மல் + ஆ = நார்மலா: a final consonant takes the ending's vowel."""
    if head.endswith("்") and end[0] in _SIGN:
        return head[:-1] + _SIGN[end[0]] + end[1:]
    return head + end


def tamil_script(text: str) -> str:
    """Tanglish with its Tamil words in Tamil script; the rest unchanged."""

    def word(m: re.Match) -> str:
        w = m.group(0)
        low = w.lower()
        if low in _WORDS:
            return _WORDS[low]
        if low in _LOAN:
            return _LOAN[low]
        for s, t in _SUFFIX:
            if low.endswith(s) and len(low) > len(s) + 1:
                stem = w[: -len(s)]
                head = _WORDS.get(stem.lower()) or _LOAN.get(stem.lower())
                # "app-la": an unknown name keeps its spelling, the ending is spoken.
                return _join(head, t) if head else f"{stem} {t}"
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
    # Tamil script with English words in it gets their pronunciation too.
    spoken = tamil_script(text) if is_tanglish(text) or re.search(r"[\u0B80-\u0BFF]", text) else text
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
