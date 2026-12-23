"""Write docs/MICROPHONE_SCRIPT.md: the 90 lines of voice-tests-v3 to read aloud."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
src = json.loads((ROOT / "fixtures/utterances/voice-tests-v3.json").read_text(encoding="utf-8"))
out = [
    "# Microphone script: 30 lines per language",
    "",
    "Generated from `fixtures/utterances/voice-tests-v3.json` by `scripts/make-mic-script.py`; the same 90 lines pass as text.",
    "Read each line once with push to talk, in your normal voice. \"Situation\" says what should be going on first; skip a line whose situation you can't set up. Tick it when ZENO did or answered what \"Right when\" says. Task history shows what it understood.",
    "",
    "**Pass:** 27 of 30 per language, and never a wrong action.",
]
for code, title in (("en-IN", "English"), ("ta-IN", "Tamil"), ("tanglish", "Tanglish")):
    out += ["", f"## {title}", "", "| | Say | Situation | Right when | ✔ |", "|---|---|---|---|---|"]
    for i, s in enumerate(src["scenarios"], 1):
        cell = lambda x: str(x).replace("|", "/").replace("\n", " ")
        out.append(f"| {i} | {cell(s['utterance'][code])} | {cell(s['fixture'])} | {cell(s['expected']['assertion'])} | |")
(ROOT / "docs/MICROPHONE_SCRIPT.md").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
print(len(src["scenarios"]) * 3, "lines")
