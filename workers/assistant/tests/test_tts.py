import base64
import io
import wave

import pytest

from zeno_assistant import tts
from zeno_assistant.protocol import ProtocolError, encode, parse_line, reply

RID = "req_" + "a" * 32


def test_tanglish_is_spoken_as_tamil_and_names_stay():
    t = tts.tamil_script("Seri, naan Notepad open panren. PC-la enna problem irukku?")
    assert t == "சரி, நான் நோட்பேட் ஓப்பன் பண்றேன். பிசில என்ன ப்ராப்ளம் இருக்கு?"
    assert tts.tamil_script("Stayzy-la error") == "Stayzy ல எர்ரர்", "a project's name keeps its spelling"
    assert tts.is_tanglish("Seri, naan check panren")
    assert not tts.is_tanglish("The battery is at ninety percent")
    assert not tts.is_tanglish("சரி, நான் பார்க்கிறேன்")


def test_endings_join_the_word():
    assert tts.tamil_script("Ellam normal-ah irukku") == "எல்லாம் நார்மலா இருக்கு"
    assert tts.tamil_script("Battery thonnooru percent irukku") == "பேட்டரி தொண்ணூறு பர்சென்ட் இருக்கு"


def test_unknown_tamil_words_follow_the_sounds():
    assert tts.tamil_script("vandhudhu") == "வந்துது"
    assert tts.tamil_script("Antigravity") == "Antigravity"


def test_without_a_voice_there_is_a_reason_not_noise(monkeypatch, tmp_path):
    monkeypatch.setenv("ZENO_VOICE_DIR", str(tmp_path))
    assert tts.find_voice() is None
    with pytest.raises(RuntimeError, match="Tamil voice"):
        tts.synthesize("வணக்கம்")


def test_a_clip_is_a_wav_that_fits_one_message(monkeypatch):
    said = []

    def fake(_voice, text, out, speed):
        said.append((text, speed))
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(22050)
        out.writeframes(b"\0\0" * 22050)

    monkeypatch.setattr(tts, "_load", lambda: object())
    monkeypatch.setattr(tts, "_run", fake)
    r = tts.synthesize("  Seri,  naan ready. ", 1.2)
    assert said == [("சரி, நான் ரெடி.", 1.2)]
    assert r["timings"]["audio_ms"] == 1000
    assert len(encode(reply(RID, "speech", **r))) < 1024 * 1024
    assert wave.open(io.BytesIO(base64.b64decode(r["audio_b64"]))).getframerate() == 22050


def test_speak_messages_are_checked():
    ok = f'{{"v":1,"request_id":"{RID}","type":"speak","text":"hi","speed":1.1}}'
    assert parse_line(ok)["speed"] == 1.1
    with pytest.raises(ProtocolError):
        parse_line(ok.replace("1.1", "9"))
