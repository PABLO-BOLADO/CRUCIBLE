"""NHANES 2017-2018 public-use files -> legacy-EDC export package, profile ``generic_odm`` (docs/25 §5A.2).

A pure function of the upstream files and of the synthetic visit dates (``history.visit_dates``): no
randomness here.

- **Values as they are.** Every column of every file is carried except ``SEQN`` (the subject key). A
  numeric becomes the text a site would have typed (``%.15g``: ``120.0`` -> ``120``); a character value
  is carried unchanged. Sentinel codes (7/77/777 refused, 9/99/999 don't know, 55555/77777/99999 drug
  codes), the top-coded age, the numeric-coded categoricals, the structural missingness, the wide
  repeated readings (``BPXSY1``..``BPXDI4``), the duplicated SI and conventional units and the free-text
  drug names are kept exactly: they are the point of the set.
- **Names.** Items keep the NHANES variable names (the XPT label is the NHANES label, cut at 40
  characters). Mapping them to a target design is the mapping template's job, never the converter's.
- **Subjects.** The first ``N_SUBJECTS`` ascending ``SEQN`` present in DEMO_J, BPX_J and CBC_J. Site =
  pseudo-site of ``SDMVSTRA`` and ``SDMVPSU``.
- **Synthetic additions** (``history.py``): the visit dates (NHANES has one examination and no calendar
  date), the consent date ``RFICDAT``, the two visits ``SV``, the audit trail, signatures, attributes
  and queries. Nothing else is invented.
- **LB** is a long central-lab transfer (one row per subject and non-missing test), like A_control's.
  NHANES gives a unit only inside the variable label (``Albumin, refrigerated serum (g/dL)``): the unit
  column ``LBORRESU`` is that trailing parenthesis, ``LBTEST`` the label without it, ``LBTESTCD`` the
  NHANES variable name. A missing value is a missing row, not an empty result.

The files are read only through ``pyreadstat`` (untrusted data, never executed).
"""

from __future__ import annotations

import datetime as dt
import re
from dataclasses import dataclass, field
from pathlib import Path

from ...writers.xpt import XptColumn
from ..a_control.common import dtc_to_crf, num_text, sas_datetime
from ..a_control.convert import STRUCTURAL, Dataset, Package, RowInfo
from .common import (
    LOG_EVENT_OID,
    N_SUBJECTS,
    STUDY,
    VISIT_EXAM,
    VISIT_SCREENING,
    site_of,
    site_tz,
)

N_STRUCT = len(STRUCTURAL)
MAX_LABEL = 40

#: source file -> dataset of the package
DATASET_OF = {"DEMO_J": "DM", "BPX_J": "VS", "BMX_J": "VS", "CBC_J": "LB", "BIOPRO_J": "LB",
              "RXQ_RX_J": "CM", "MCQ_J": "MH"}
LAB_FILES = (("CBC_J", "CBC"), ("BIOPRO_J", "BIOCHEM"))

DATASET_LABELS = {"DM": "Demographics", "SV": "Subject visits", "VS": "Blood pressure and body measures",
                  "LB": "Laboratory transfer", "CM": "Prescription medications", "MH": "Medical conditions"}

LB_COLUMNS = [
    XptColumn("STUDYID", "Study identifier"), XptColumn("SITEID", "Site identifier"),
    XptColumn("SUBJID", "Subject key"), XptColumn("VISIT", "Visit name"),
    XptColumn("LBDTM", "Collection date-time (SAS datetime)", "num"), XptColumn("LBCAT", "Category"),
    XptColumn("LBTESTCD", "Test code (NHANES variable)"), XptColumn("LBTEST", "Test name (NHANES label)"),
    XptColumn("LBORRES", "Result as reported"), XptColumn("LBORRESU", "Unit (from the NHANES label)"),
]

_UNIT_RE = re.compile(r"^(.*?)\s*\(([^()]*)\)\s*$")


class ConversionError(RuntimeError):
    pass


@dataclass
class RawFile:
    """One NHANES file as read: column names, labels, which columns are numeric, the rows by column."""

    columns: list
    labels: dict
    numeric: set
    rows: list            # list of {column: float | None | str}

    def text(self, row: dict, col: str) -> str:
        v = row[col]
        if col in self.numeric:
            return "" if v is None else num_text(v)
        return "" if v is None else str(v)


@dataclass
class NhPackage(Package):
    """``Package`` plus what the seeded layers and the defect variant need."""

    tz: dict = field(default_factory=dict)         # site -> IANA zone (synthetic)
    exam: dict = field(default_factory=dict)       # subject -> date of the EXAM visit
    no_odm: set = field(default_factory=set)       # {(dataset, row index)} rows the ODM does not hold
    raw_rows: dict = field(default_factory=dict)   # file -> number of rows read (before the selection)
    lb_tests: list = field(default_factory=list)   # [(file, category, code, name, unit)] in file order
    known_seqn: set = field(default_factory=set)   # every SEQN of DEMO_J as text (an invented key must not be one)
    orphans: list = field(default_factory=list)    # [(site, subject)] keys the defect variant adds (not in DM)


def read_raw(files: dict[str, Path]) -> dict[str, RawFile]:
    """Read the pinned XPT files with pyreadstat (str / float / None; a character blank is ``""``)."""
    import math

    import pandas as pd
    import pyreadstat

    out = {}
    for name, path in sorted(files.items()):
        df, meta = pyreadstat.read_xport(str(path))
        cols = list(df.columns)
        numeric = {c for c in cols if pd.api.types.is_numeric_dtype(df[c])}
        rows = []
        for rec in df.itertuples(index=False, name=None):
            row = {}
            for c, v in zip(cols, rec):
                if c in numeric:
                    row[c] = None if (v is None or (isinstance(v, float) and math.isnan(v))) else float(v)
                else:
                    row[c] = "" if v is None else str(v)
            rows.append(row)
        out[name] = RawFile(cols, dict(zip(meta.column_names, meta.column_labels)), numeric, rows)
    return out


def select_subjects(raw: dict[str, RawFile], n: int = N_SUBJECTS) -> list[int]:
    """The first ``n`` ascending SEQN present in DEMO_J, BPX_J and CBC_J."""
    sets = []
    for f in ("DEMO_J", "BPX_J", "CBC_J"):
        seqn = [int(r["SEQN"]) for r in raw[f].rows]
        if len(set(seqn)) != len(seqn):
            raise ConversionError(f"{f}: SEQN is not unique")
        sets.append(set(seqn))
    common = sorted(sets[0] & sets[1] & sets[2])
    if len(common) < n:
        raise ConversionError(f"only {len(common)} subjects are in DEMO_J, BPX_J and CBC_J")
    return common[:n]


def split_label(label: str) -> tuple[str, str]:
    """``'Albumin, refrigerated serum (g/dL)'`` -> (``'Albumin, refrigerated serum'``, ``'g/dL'``)."""
    m = _UNIT_RE.match(label.strip())
    if not m:
        return label.strip(), ""
    return m.group(1), m.group(2)


def _columns(raw: RawFile, skip=("SEQN",)) -> list[str]:
    return [c for c in raw.columns if c not in skip]


def _xpt_columns(files: list[RawFile], names: list[list[str]]) -> list[XptColumn]:
    out = []
    for raw, cols in zip(files, names):
        for c in cols:
            out.append(XptColumn(c, raw.labels.get(c, c)[:MAX_LABEL]))
    return out


def convert(raw: dict[str, RawFile], dates: dict[int, tuple[dt.date, dt.date]]) -> NhPackage:
    """Build the package. ``dates[seqn] = (screening date, exam date)`` comes from the seeded layer."""
    subjects = select_subjects(raw)
    demo = {int(r["SEQN"]): r for r in raw["DEMO_J"].rows}
    site = {s: site_of(demo[s]["SDMVSTRA"], demo[s]["SDMVPSU"]) for s in subjects}
    key = {s: str(s) for s in subjects}
    sites = sorted(set(site.values()))
    tz = site_tz(sites)
    ordered = sorted(subjects, key=lambda s: (site[s], key[s]))
    missing = [s for s in subjects if s not in dates]
    if missing:
        raise ConversionError(f"{len(missing)} subjects have no visit dates")

    out: dict[str, Dataset] = {}

    def crf(name: str, item_columns: list[XptColumn], roles: dict | None = None) -> Dataset:
        cols = list(STRUCTURAL) + item_columns
        r = {c.name: "structural" for c in STRUCTURAL}
        r.update({c.name: "item" for c in item_columns})
        r.update(roles or {})
        d = Dataset(name, "crf", True, cols, r)
        out[name] = d
        return d

    def struct(s, ev, evseq, form, fseq, ig, igseq):
        return [STUDY, site[s], key[s], ev, evseq, form, fseq, ig, igseq, None]

    def finish(d: Dataset):
        for i, (row, info) in enumerate(zip(d.rows, d.info), start=1):
            rid = f"{d.name}-{i:06d}"
            row[N_STRUCT - 1] = rid
            info.record_id = rid

    # ---- DM: one row per subject; RFICDAT is synthetic (the screening date) ---------------------
    demo_cols = _columns(raw["DEMO_J"])
    d = crf("DM", [XptColumn("RFICDAT", "Consent date (synthetic)")] + _xpt_columns([raw["DEMO_J"]], [demo_cols]))
    for s in ordered:
        d0 = dates[s][0]
        items = [dtc_to_crf(d0.isoformat())] + [raw["DEMO_J"].text(demo[s], c) for c in demo_cols]
        d.rows.append(struct(s, "", None, "DM", 1, "DM", 1) + items)
        d.info.append(RowInfo(site[s], key[s], LOG_EVENT_OID, "1", "DM", "1", "DM", "1", "", d0, -1.0))
    finish(d)

    # ---- SV: two synthetic visits per subject ---------------------------------------------------
    d = crf("SV", [XptColumn("VISIT", "Visit name (legacy)"), XptColumn("VISITNUM", "Visit number (legacy)"),
                   XptColumn("SVSTDAT", "Visit date (synthetic)")],
            {"VISIT": "structural", "VISITNUM": "structural"})
    for s in ordered:
        for (ev, num), day in zip((VISIT_SCREENING, VISIT_EXAM), dates[s]):
            d.rows.append(struct(s, ev, 1, "SV", 1, "SV", 1) + [ev, str(num), dtc_to_crf(day.isoformat())])
            d.info.append(RowInfo(site[s], key[s], ev, "1", "SV", "1", "SV", "1", "", day, float(num)))
    finish(d)

    # ---- VS: BPX_J and BMX_J side by side, one wide row per subject (readings 1-4 stay columns) -----
    bpx = {int(r["SEQN"]): r for r in raw["BPX_J"].rows}
    bmx = {int(r["SEQN"]): r for r in raw["BMX_J"].rows}
    if len(bpx) != len(raw["BPX_J"].rows) or len(bmx) != len(raw["BMX_J"].rows):
        raise ConversionError("SEQN is not unique in BPX_J or BMX_J")
    bpx_cols, bmx_cols = _columns(raw["BPX_J"]), _columns(raw["BMX_J"])
    if set(bpx_cols) & set(bmx_cols):
        raise ConversionError("BPX_J and BMX_J share a column")
    d = crf("VS", _xpt_columns([raw["BPX_J"], raw["BMX_J"]], [bpx_cols, bmx_cols]))
    ev = VISIT_EXAM[0]
    for s in ordered:
        if s not in bpx and s not in bmx:
            continue
        items = [raw["BPX_J"].text(bpx[s], c) if s in bpx else "" for c in bpx_cols]
        items += [raw["BMX_J"].text(bmx[s], c) if s in bmx else "" for c in bmx_cols]
        d.rows.append(struct(s, ev, 1, "VS", 1, "VS", 1) + items)
        d.info.append(RowInfo(site[s], key[s], ev, "1", "VS", "1", "VS", "1", "", dates[s][1], float(VISIT_EXAM[1])))
    finish(d)

    # ---- LB: long central-lab transfer (no CRF structure, not in the ODM) ------------------------
    lb = Dataset("LB", "lab_transfer", False, list(LB_COLUMNS), {c.name: "item" for c in LB_COLUMNS})
    for c in ("STUDYID", "SITEID", "SUBJID", "VISIT"):
        lb.roles[c] = "structural"
    out["LB"] = lb
    tests = []
    by_file = {}
    for fname, cat in LAB_FILES:
        rf = raw[fname]
        by_file[fname] = {int(r["SEQN"]): r for r in rf.rows}
        if len(by_file[fname]) != len(rf.rows):
            raise ConversionError(f"{fname}: SEQN is not unique")
        for c in _columns(rf):
            name, unit = split_label(rf.labels.get(c, c))
            tests.append((fname, cat, c, name, unit))
    lb_rows = []
    for s in ordered:
        exam = dates[s][1]
        minutes = 8 * 60 + (s * 7919) % 180            # deterministic collection time 08:00-10:59, no random stream
        stamp = dt.datetime.combine(exam, dt.time(minutes // 60, minutes % 60))
        sas = sas_datetime(stamp.isoformat())
        for fname, cat, c, name, unit in tests:
            r = by_file[fname].get(s)
            if r is None or r[c] is None:
                continue
            lb_rows.append([STUDY, site[s], key[s], VISIT_EXAM[0], sas, cat, c, name, raw[fname].text(r, c), unit])
    lb.rows = lb_rows

    # ---- CM: the prescription file, one row per drug (log form, FORMSEQ 1..n per subject) -----------
    rxq = raw["RXQ_RX_J"]
    rx_cols = _columns(rxq)
    d = crf("CM", _xpt_columns([rxq], [rx_cols]))
    per: dict[int, list] = {}
    for r in rxq.rows:
        if int(r["SEQN"]) in site:
            per.setdefault(int(r["SEQN"]), []).append(r)
    for s in ordered:
        for n, r in enumerate(per.get(s, []), start=1):
            d.rows.append(struct(s, "", None, "CM", n, "CM", 1) + [rxq.text(r, c) for c in rx_cols])
            d.info.append(RowInfo(site[s], key[s], LOG_EVENT_OID, "1", "CM", str(n), "CM", "1", "", dates[s][0], -1.0))
    finish(d)

    # ---- MH: the medical-conditions questionnaire, one wide row per subject (log form) -------------
    mcq = raw["MCQ_J"]
    mc_cols = _columns(mcq)
    mrow = {int(r["SEQN"]): r for r in mcq.rows}
    d = crf("MH", _xpt_columns([mcq], [mc_cols]))
    for s in ordered:
        if s not in mrow:
            continue
        d.rows.append(struct(s, "", None, "MH", 1, "MH", 1) + [mcq.text(mrow[s], c) for c in mc_cols])
        d.info.append(RowInfo(site[s], key[s], LOG_EVENT_OID, "1", "MH", "1", "MH", "1", "", dates[s][0], -1.0))
    finish(d)

    datasets = {n: out[n] for n in EXPORT_ORDER}
    for name, ds in datasets.items():
        if ds.kind == "crf":
            seen = set()
            for i in ds.info:
                k = (i.subject, i.event_oid, i.event_seq, i.form_oid, i.form_seq, i.ig_oid, i.ig_seq)
                if k in seen:
                    raise ConversionError(f"{name}: duplicate legacy key {k}")
                seen.add(k)
    return NhPackage(
        datasets=datasets,
        subjects=[(site[s], key[s]) for s in ordered],
        screening={key[s]: dates[s][0] for s in subjects},
        visitnum={VISIT_SCREENING[0]: VISIT_SCREENING[1], VISIT_EXAM[0]: VISIT_EXAM[1]},
        synthetic={"visit_dates": len(subjects), "RFICDAT_from_screening_visit": len(subjects)},
        repeated_visits=[],
        tz=tz,
        exam={key[s]: dates[s][1] for s in subjects},
        raw_rows={f: len(r.rows) for f, r in sorted(raw.items())},
        lb_tests=tests,
        known_seqn={str(int(r["SEQN"])) for r in raw["DEMO_J"].rows},
    )


EXPORT_ORDER = ("DM", "SV", "VS", "LB", "CM", "MH")
