"""What N_nhanes says about itself (``EXPECTED.json``, docs/25 §5A.5).

Computed from the **written files** (``read_xpt`` of each XPT), not from the converter's state, as
A_control's oracle does. N_nhanes has no target template and no oracle load (the engine cannot be run by
the generator): the expectations are the facts of the source package, the real-data mess it must show,
the synthetic additions, and, for the defect variant, every injected defect with its expected code.
Expected *engine* outcomes of the real-data variant are not stated; they are to be recorded from a real
run and reviewed.
"""

from __future__ import annotations

from collections import Counter
from pathlib import Path

from ...writers.xpt import read_xpt

#: sentinel codes the NHANES documentation defines, per column (7/77/777 refused, 9/99/999 don't know,
#: 55555/77777/99999 for the drug file)
SENTINELS = {
    ("DM", "DMQMILIZ"): ("7", "9"), ("DM", "DMDBORN4"): ("77", "99"), ("DM", "DMDCITZN"): ("7", "9"),
    ("DM", "DMDYRSUS"): ("77", "99"), ("DM", "DMDEDUC3"): ("77", "99"), ("DM", "DMDEDUC2"): ("7", "9"),
    ("DM", "DMDMARTL"): ("77", "99"), ("DM", "INDHHIN2"): ("77", "99"), ("DM", "INDFMIN2"): ("77", "99"),
    ("CM", "RXDUSE"): ("7", "9"), ("CM", "RXQSEEN"): ("7", "9"),
    ("CM", "RXDDRGID"): ("55555", "77777", "99999"), ("CM", "RXDDAYS"): ("77777", "99999"),
}
YES_NO_CODES = {"1", "2", "7", "9"}
WIDE_READINGS = ("BPXSY1", "BPXSY2", "BPXSY3", "BPXSY4", "BPXDI1", "BPXDI2", "BPXDI3", "BPXDI4")


def read_dataset(src: Path, name: str) -> tuple[list[str], list[str], list[list]]:
    meta, rows = read_xpt(src / f"{name}.xpt")
    return meta["columns"], meta["types"], rows


def _text(v) -> str:
    """A cell as text for counting (numeric cells of the lab/readings are text in the CRF datasets)."""
    if v is None:
        return ""
    return v if isinstance(v, str) else repr(v)


def empty_cells(src: Path, kinds: dict[str, str]) -> dict:
    """Per dataset: item cells and how many are empty (structural missingness), columns empty in every row."""
    out = {}
    for name, kind in kinds.items():
        cols, types, rows = read_dataset(src, name)
        first_item = 10 if kind == "crf" else 4          # structural columns come first
        per = [sum(1 for r in rows if r[k] in ("", None)) for k in range(len(cols))]
        item_idx = range(first_item, len(cols))
        out[name] = {"item_columns": len(cols) - first_item,
                     "item_cells": len(rows) * (len(cols) - first_item),
                     "empty_cells": sum(per[k] for k in item_idx),
                     "columns_empty_in_every_row": [cols[k] for k in item_idx if rows and per[k] == len(rows)]}
    return out


def sentinel_counts(src: Path) -> dict:
    """Cells that hold a sentinel code (kept as data: the real mess), per (dataset, column)."""
    out = {}
    for name in ("DM", "CM", "MH"):
        cols, types, rows = read_dataset(src, name)
        for k, c in enumerate(cols):
            if (name, c) in SENTINELS:
                codes = SENTINELS[(name, c)]
            elif name == "MH":
                vals = {r[k] for r in rows if r[k] not in ("", None)}
                if not vals or not vals <= YES_NO_CODES:
                    continue
                codes = ("7", "9")
            else:
                continue
            cnt = Counter(r[k] for r in rows if r[k] in codes)
            if cnt:
                out[f"{name}.{c}"] = {code: cnt[code] for code in codes if cnt[code]}
    # the free-text drug name column also carries the drug-file sentinels
    cols, _, rows = read_dataset(src, "CM")
    k = cols.index("RXDDRUG")
    cnt = Counter(r[k] for r in rows if r[k] in ("55555", "77777", "99999"))
    if cnt:
        out["CM.RXDDRUG"] = dict(sorted(cnt.items()))
    return dict(sorted(out.items()))


def real_mess(src: Path) -> dict:
    """The facts that make the set what it is, counted on the package."""
    dm_cols, _, dm = read_dataset(src, "DM")
    age = dm_cols.index("RIDAGEYR")
    ages = [int(r[age]) for r in dm if r[age] not in ("", None)]
    vs_cols, _, vs = read_dataset(src, "VS")
    cm_cols, _, cm = read_dataset(src, "CM")
    first_item = 10
    key = {}
    identical = 0
    for r in cm:
        k = (r[2],) + tuple(r[first_item:])
        if k in key:
            identical += 1
        key[k] = True
    lb_cols, _, lb = read_dataset(src, "LB")
    return {
        "age_top_coded": {"column": "DM.RIDAGEYR", "max": max(ages), "cells_at_max": sum(1 for a in ages if a == max(ages)),
                          "note": "NHANES top-codes age at 80 years"},
        "sentinel_codes": sentinel_counts(src),
        "numeric_coded_categoricals": "every categorical of DM, VS and MH is a numeric code as published "
                                      "(RIAGENDR 1/2, RIDRETH1, DMDEDUC2, MCQ010, ...); no codelist is in the package",
        "wide_repeated_readings": {c: sum(1 for r in vs if r[vs_cols.index(c)] != "") for c in WIDE_READINGS},
        "free_text": {"CM.RXDDRUG": "generic drug names as published (not a dictionary the package carries)",
                      "CM.RXDDRGID": "drug code as published, with the 55555/77777/99999 sentinels"},
        "units_only_in_labels": "VS and DM carry no unit column; LB.LBORRESU is parsed from the NHANES "
                                "variable label; SI and conventional units are both published (e.g. "
                                "LBXSGL mg/dL and LBDSGLSI mmol/L)",
        "cm_rows_identical_in_every_item_of_one_subject": identical,
        "lb_same_test_in_two_units": _two_units(lb_cols, lb),
        "structural_missingness": empty_cells(src, {"DM": "crf", "SV": "crf", "VS": "crf", "CM": "crf", "MH": "crf"}),
    }


def _two_units(cols: list[str], rows: list[list]) -> dict:
    """Tests NHANES publishes twice, in conventional and SI units: ``{test name: [units]}``."""
    name, unit = cols.index("LBTEST"), cols.index("LBORRESU")
    units: dict[str, set] = {}
    for r in rows:
        units.setdefault(r[name], set()).add(r[unit])
    return {k: sorted(v) for k, v in sorted(units.items()) if len(v) > 1}


def dataset_rows(src: Path) -> dict[str, int]:
    return {p.stem: len(read_xpt(p)[1]) for p in sorted(src.glob("*.xpt"))}


def per_site(pkg) -> dict:
    count: dict[str, int] = {}
    for site, _ in pkg.subjects:
        count[site] = count.get(site, 0) + 1
    return dict(sorted(count.items()))
