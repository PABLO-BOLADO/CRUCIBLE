#!/usr/bin/env python3
"""Compare the numeric figures in the delivery documents with the measured sources.

Checked documents (must contain no number absent from the authoritative sources):
  * README.md
  * delivery/EXECUTIVE_SUMMARY.md
  * delivery/guide/index.html (rendered text, without scripts/styles/inline base64)
  * speaker notes of delivery/presentations/CRUCIBLE_project_presentation.pptx
  * speaker notes of delivery/presentations/CRUCIBLE_user_guide.pptx

Authoritative sources:
  * testdata/**/EXPECTED.json and testdata/RESIDENT_EXPECTED.json
  * delivery/RESULTS.md, except the superseded H-265 historical record in section 8
  * delivery/validation/INVENTORY_SUMMARY.json

Two figures are derived from those sources and added explicitly:
  * 16,577 = sum of the N_nhanes source dataset rows in EXPECTED.json
  * 2,384 = sum of the A_control seed 7 'after' row of RESULTS.md section 9

Non-result constants (not measurements) are declared in NON_RESULT_CONSTANTS with their
provenance. Dates, document/section references, gate/step labels, clock times and line
references are masked because they are not figures. Known pre-H-266 B_poor figures are
rejected explicitly even though they appear in the superseded historical record.
"""
from __future__ import annotations

import html as html_mod
import json
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parent.parent

NUM_RE = re.compile(r"(?<![\w.-])(\d{1,3}(?:[ ,]\d{3})+(?:\.\d+)?|\d+(?:\.\d+)?)(?![\w.-])")

NON_RESULT_CONSTANTS = {
    "63": "host methods dispatched (crates/crucible-engine/src/host.rs; docs/22-projects-and-runs.md)",
    "243": "plan audit findings (docs/19-audit-log.md)",
    "100000": "approximate lines of Rust (README overview, not a measurement)",
    "170": "studies in the problem statement (docs/00-vision.md)",
}

BANNED_STALE = {
    "92462": "pre-H-266 B_poor values read back equal (superseded by 99,335)",
    "92468": "pre-H-266 B_poor readback equal from the historical record (superseded by 99,335)",
    "92471": "pre-H-266 B_poor item values (superseded by the H-266 record)",
}
BANNED_PHRASES = [
    r"\b48 of 50\b",
    r"\b34/35\b",
]


def mask_non_figures(text: str) -> str:
    """Remove tokens that look numeric but are not numeric claims."""
    patterns = [
        r"https?://\S+",
        r"doi:\S+",
        r"\b(?:19|20)\d{2}[-/]\d{1,2}[-/]\d{1,2}\b",          # ISO dates
        r"\b\d{1,2}:\d{2}(?::\d{2})?\b",                       # clock times
        r"docs?/\d+(?:[.\-]\d+)*",                              # docs/25, docs/19-audit-log.md
        r"§\s*\d+(?:\.\d+)*",                                   # section references
        r"\bGATE\s+\d+(?:\.\d+)?\b",
        r"\bStep\s+\d+\b",
        r"\b(?:3\.2|4\.5|5\.5)\b",                              # control gate names
        r"\b0\d\b",                                             # zero-padded labels (01, 02 ...)
        r"\b[A-Za-z0-9_./-]+:\d+\b",                           # file:line references
        r"\b(?:H|D|F|NN|BP|DC|SPN)-[A-Za-z0-9_-]+",            # finding / change ids
        r"\b(?:C?Python|CPython|Python|WiX|PowerShell)\s+v?\d+(?:\.\d+)*",  # software versions
    ]
    for pat in patterns:
        text = re.sub(pat, " ", text, flags=re.I)
    return text


def tokens_with_context(text: str):
    masked = mask_non_figures(text)
    for m in NUM_RE.finditer(masked):
        raw = m.group(1)
        val = raw.replace(" ", "").replace(",", "")
        if val.endswith(".0"):
            val = val[:-2]
        line = masked.count("\n", 0, m.start()) + 1
        ctx = masked[max(0, m.start() - 55): m.end() + 55].replace("\n", " ")
        yield val, line, ctx


def add_number(store: set[str], raw: str) -> None:
    val = raw.replace(" ", "").replace(",", "")
    if val.endswith(".0"):
        val = val[:-2]
    store.add(val)


def walk_json(value, store: set[str]) -> None:
    if isinstance(value, dict):
        for item in value.values():
            walk_json(item, store)
    elif isinstance(value, list):
        for item in value:
            walk_json(item, store)
    elif isinstance(value, bool):
        return
    elif isinstance(value, (int, float)):
        add_number(store, str(value))
    elif isinstance(value, str):
        for val, _, _ in tokens_with_context(value):
            store.add(val)


def collect_sources():
    facts: set[str] = set()
    files = sorted((ROOT / "testdata").rglob("EXPECTED.json"))
    files.append(ROOT / "testdata" / "RESIDENT_EXPECTED.json")
    files.append(ROOT / "delivery" / "validation" / "INVENTORY_SUMMARY.json")
    for path in files:
        if not path.exists():
            raise SystemExit(f"authoritative source missing: {path}")
        walk_json(json.loads(path.read_text(encoding="utf-8")), facts)

    results = (ROOT / "delivery" / "RESULTS.md").read_text(encoding="utf-8")
    # Section 8 is the explicit historical H-265 record; current figures are in EXPECTED.json
    # and sections 1-7 and 9. Excluding it stops stale pre-H-266 figures being accepted.
    start8 = results.index("## 8. H-265")
    start9 = results.index("## 9. W2")
    current_results = results[:start8] + results[start9:]
    for val, _, _ in tokens_with_context(current_results):
        facts.add(val)

    # Derived totals, computed from the authoritative sources above.
    nn = json.loads((ROOT / "testdata" / "N_nhanes" / "EXPECTED.json").read_text(encoding="utf-8"))
    facts.add(str(sum(row["rows"] for row in nn["source"]["datasets"].values())))  # 16,577
    # A_control seed 7 after: sum all four count columns of the table row.
    m = re.search(r"\|\s*A_control seed 7 \*\*after\*\*\s*\|([^\n]+)", results)
    if m:
        vals = [int(x.replace(",", "")) for x in re.findall(r"\d[\d,]*", m.group(1))]
        facts.add(str(sum(vals[:4])))  # 1,243 + 883 + 1 + 257 = 2,384
    facts.update(NON_RESULT_CONSTANTS.keys())
    return facts


def notes_text(path: Path):
    with zipfile.ZipFile(path) as z:
        names = sorted(
            (n for n in z.namelist() if re.fullmatch(r"ppt/notesSlides/notesSlide\d+\.xml", n)),
            key=lambda n: int(re.search(r"(\d+)", n).group(1)),
        )
        ns = {"a": "http://schemas.openxmlformats.org/drawingml/2006/main"}
        parts = []
        for n in names:
            rt = ET.fromstring(z.read(n))
            text = " ".join(t.text for t in rt.findall(".//a:t", ns) if t.text)
            parts.append({"label": n.split("/")[-1], "text": text})
        return parts


def html_text(path: Path):
    h = path.read_text(encoding="utf-8")
    h = re.sub(r"<script.*?</script>|<style.*?</style>", " ", h, flags=re.S | re.I)
    h = re.sub(r"data:text/vtt;base64,[A-Za-z0-9+/=]+", " ", h)
    h = re.sub(r"<[^>]+>", " ", h)
    return html_mod.unescape(h)


def main() -> int:
    facts = collect_sources()
    targets = [
        ("README.md", (ROOT / "README.md").read_text(encoding="utf-8")),
        ("delivery/EXECUTIVE_SUMMARY.md", (ROOT / "delivery" / "EXECUTIVE_SUMMARY.md").read_text(encoding="utf-8")),
        ("delivery/guide/index.html", html_text(ROOT / "delivery" / "guide" / "index.html")),
    ]
    for deck_rel in (
        "delivery/presentations/CRUCIBLE_project_presentation.pptx",
        "delivery/presentations/CRUCIBLE_user_guide.pptx",
    ):
        for part in notes_text(ROOT / deck_rel):
            targets.append((f"{deck_rel} :: {part['label']} (speaker notes)", part["text"]))

    discrepancies = []
    total_tokens = 0
    for name, text in targets:
        for val, line, ctx in tokens_with_context(text):
            # Years are dates, not figures.
            if re.fullmatch(r"(19|20)\d{2}", val):
                continue
            total_tokens += 1
            if val in facts:
                continue
            discrepancies.append((name, line, val, ctx))
        # explicit stale-figure checks
        for banned, why in BANNED_STALE.items():
            formatted = f"{int(banned):,}"
            for pat in (banned, formatted):
                if re.search(rf"(?<![\d,]){re.escape(pat)}(?![\d,])", text):
                    discrepancies.append((name, 0, pat, f"stale figure: {why}"))
        for phrase in BANNED_PHRASES:
            if re.search(phrase, text, flags=re.I):
                discrepancies.append((name, 0, phrase, "stale pre-H-266 phrase"))

    print(f"Authoritative source values: {len(facts)}")
    print(f"Numeric occurrences checked: {total_tokens} across {len(targets)} text parts")
    print("Declared non-result constants:")
    for val, why in NON_RESULT_CONSTANTS.items():
        print(f"  {val}: {why}")
    if discrepancies:
        print(f"\nDiscrepancies: {len(discrepancies)}")
        for name, line, val, ctx in discrepancies[:200]:
            loc = f":{line}" if line else ""
            print(f"  {name}{loc} -> {val}  [{ctx}]")
        return 1
    print("\nDiscrepancies: 0")
    return 0


if __name__ == "__main__":
    sys.exit(main())
