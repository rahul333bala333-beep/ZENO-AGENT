"""Recompute the phase summary of docs/SOP_PROGRESS.md from its requirement rows.

Usage: python scripts/sop-percent.py [--write]
A range row such as D01–D10 counts as ten requirements. The Master Prompt 3.0
table is not counted. Prints the totals; --write replaces the summary table.
"""
import re
import sys
from pathlib import Path

DOC = Path(__file__).resolve().parents[1] / "docs" / "SOP_PROGRESS.md"
CODES = ("CV", "IU", "PI", "FR", "NI", "BL")


def count(row_id: str) -> int:
    m = re.fullmatch(r"([A-Za-z.\-]*?)(\d+)–([A-Za-z.\-]*?)(\d+)", row_id)
    return int(m[4]) - int(m[2]) + 1 if m else 1


def summarize(text: str) -> tuple[list[tuple[str, dict[str, int]]], dict[str, int]]:
    phases: list[tuple[str, dict[str, int]]] = []
    for line in text.split("\n"):
        if line.startswith("## "):
            title = line[3:].strip()
            counted = re.match(r"(0\. Bugs|Phase \d|UI/UX)", title)
            if counted and not title.startswith("Phase summary"):
                phases.append((title, dict.fromkeys(CODES, 0)))
            else:
                phases.append(("", dict.fromkeys(CODES, 0)))
            continue
        cells = [c.strip() for c in line.strip().strip("|").split(" | ")]
        status = next((c for c in cells if c in CODES), None)
        if line.startswith("| ") and status and phases and phases[-1][0]:
            phases[-1][1][status] += count(cells[0])
    phases = [p for p in phases if p[0]]
    total = {c: sum(p[1][c] for p in phases) for c in CODES}
    return phases, total


def table(phases, total) -> str:
    def row(name, c, bold=False):
        n = sum(c.values())
        cells = [name, n, *(c[k] for k in CODES), f"{100 * (c['CV'] + c['IU']) / n:.0f} %", f"{100 * c['CV'] / n:.0f} %"]
        return "| " + " | ".join(f"**{x}**" if bold else str(x) for x in cells) + " |"

    head = "| Phase | Rows | CV | IU | PI | FR | NI | BL | Done (CV+IU) | Verified (CV) |\n|---|---|---|---|---|---|---|---|---|---|"
    return "\n".join([head, *(row(n, c) for n, c in phases), row("Total", total, True)])


if __name__ == "__main__":
    text = DOC.read_text(encoding="utf-8")
    phases, total = summarize(text)
    new = table(phases, total)
    if "--write" in sys.argv:
        text = re.sub(r"\| Phase \| Rows \| CV .*?\n\| \*\*Total\*\*[^\n]*", lambda _: new, text, count=1, flags=re.S)
        DOC.write_text(text, encoding="utf-8", newline="\n")
    sys.stdout.reconfigure(encoding="utf-8")
    print(new)
