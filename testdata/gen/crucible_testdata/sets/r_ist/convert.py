"""Read the two IST CSVs, align them row by row, normalise RDATE and choose the committed hospitals.

The two files carry no patient identifier. The row order is the identity: both have 19,435 data rows and every
column that version 2 did not touch (all but the 12 date-of-event columns, plus RDATE's spelling) is identical in
the same row of both files; ``read_patients`` refuses the pair otherwise. ``record`` is the 1-based data row.
"""

from __future__ import annotations

import csv
import hashlib
from collections import Counter
from pathlib import Path

from .common import (CSV_COLUMNS, MASTER_SEED, MAX_PATIENTS, N_COLUMNS, N_HOSPITALS_FULL, N_PATIENTS_FULL,
                     POLISH_MONTHS, SIZE_MAX, SIZE_MIN)

#: the 12 date-of-event columns the v2 commentary lists, plus FU1_COMP (all "days elapsed from randomisation")
V2_DATE_COLUMNS = ("DMAJNCHD", "DSIDED", "DRSISCD", "DRSHD", "DRSUNKD", "DPED", "DALIVED", "DDEADD", "FLASTD",
                   "FDEADD", "FU1_RECD", "FU2_DONE", "FU1_COMP")


class ConvertError(RuntimeError):
    pass


def _read(path: Path, encoding: str) -> tuple[list[str], list[list[str]]]:
    with open(path, "r", encoding=encoding, newline="") as fh:
        rows = list(csv.reader(fh))
    header = [h.strip() for h in rows[0]]
    return header, rows[1:]


def rdate_iso(corrected: str) -> str:
    """``paź-95`` (Polish spreadsheet locale) -> ``1995-10``."""
    mon, yy = corrected.split("-")
    return f"19{yy}-{POLISH_MONTHS[mon]:02d}"


def read_patients(files: dict[str, Path]) -> list[dict]:
    """Every patient: ``{"record", "hosp", "country", "cv": {col: corrected}, "ov": {col: original}}``.

    ``cv["RDATE"]`` and ``ov["RDATE"]`` are both the ISO year-month (the original's spelling, verified against the
    corrected file's Polish month names row by row)."""
    # the original is ASCII; the corrected file is Windows-1250 (RDATE's "paź" = October)
    ho, orows = _read(files["original"], "utf-8")
    hc, crows = _read(files["corrected"], "cp1250")
    if ho != hc or hc != CSV_COLUMNS_FILE_ORDER:
        raise ConvertError("the two files do not share the 112 expected columns in the expected order")
    if len(orows) != len(crows) or len(crows) != N_PATIENTS_FULL:
        raise ConvertError("the two files do not both have 19,435 data rows")
    differing: Counter = Counter()
    patients = []
    for n, (ro, rc) in enumerate(zip(orows, crows), start=1):
        if len(ro) != N_COLUMNS or len(rc) != N_COLUMNS:
            raise ConvertError(f"row {n}: not {N_COLUMNS} columns")
        ov = dict(zip(hc, ro))
        cv = dict(zip(hc, rc))
        iso = rdate_iso(cv["RDATE"])
        if iso != ov["RDATE"]:
            raise ConvertError(f"row {n}: RDATE {cv['RDATE']!r} is not the original's {ov['RDATE']!r}")
        cv["RDATE"] = iso
        for col in hc:
            if ov[col] != cv[col]:
                differing[col] += 1
        patients.append({"record": n, "hosp": cv["HOSPNUM"], "country": cv["COUNTRY"], "cv": cv, "ov": ov})
    unexpected = set(differing) - set(V2_DATE_COLUMNS)
    if unexpected:
        raise ConvertError(f"columns differ that the v2 commentary does not list: {sorted(unexpected)}")
    if len({p["hosp"] for p in patients}) != N_HOSPITALS_FULL:
        raise ConvertError("not 466 hospitals")
    return patients


#: the CSV header in file order (the table of common.py is in form order, so the file order is stated here)
CSV_COLUMNS_FILE_ORDER = (
    "HOSPNUM,RDELAY,RCONSC,SEX,AGE,RSLEEP,RATRIAL,RCT,RVISINF,RHEP24,RASP3,RSBP,RDEF1,RDEF2,RDEF3,RDEF4,RDEF5,"
    "RDEF6,RDEF7,RDEF8,STYPE,RDATE,HOURLOCAL,MINLOCAL,DAYLOCAL,RXASP,RXHEP,DASP14,DASPLT,DLH14,DMH14,DHH14,ONDRUG,"
    "DSCH,DIVH,DAP,DOAC,DGORM,DSTER,DCAA,DHAEMD,DCAREND,DTHROMB,DMAJNCH,DMAJNCHD,DMAJNCHX,DSIDE,DSIDED,DSIDEX,"
    "DDIAGISC,DDIAGHA,DDIAGUN,DNOSTRK,DNOSTRKX,DRSISC,DRSISCD,DRSH,DRSHD,DRSUNK,DRSUNKD,DPE,DPED,DALIVE,DALIVED,"
    "DPLACE,DDEAD,DDEADD,DDEADC,DDEADX,FDEAD,FLASTD,FDEADD,FDEADC,FDEADX,FRECOVER,FDENNIS,FPLACE,FAP,FOAC,FU1_RECD,"
    "FU2_DONE,COUNTRY,CNTRYNUM,FU1_COMP,NCCODE,CMPLASP,CMPLHEP,DIED,TD,EXPDD,EXPD6,EXPD14,SET14D,ID14,OCCODE,DEAD1,"
    "DEAD2,DEAD3,DEAD4,DEAD5,DEAD6,DEAD7,DEAD8,H14,ISC14,NK14,STRK14,HTI14,PE14,DVT14,TRAN14,NCB14"
).split(",")
assert sorted(CSV_COLUMNS_FILE_ORDER) == sorted(CSV_COLUMNS) and len(CSV_COLUMNS_FILE_ORDER) == N_COLUMNS


def _h(label: str) -> str:
    return hashlib.sha256(f"{MASTER_SEED}:select:{label}".encode()).hexdigest()


def select_hospitals(patients: list[dict]) -> list[str]:
    """The committed hospitals (whole hospitals, deterministic, documented in the README).

    One hospital per country: among the hospitals of the country with SIZE_MIN..SIZE_MAX patients, the one with the
    smallest ``sha256("<seed>:select:hosp:<HOSPNUM>")``. Countries are taken in ascending
    ``sha256("<seed>:select:country:<code>")`` order while the running total stays within MAX_PATIENTS; a country
    that would overflow is skipped (the next ones may still fit). Countries without a hospital in the size window
    are skipped. Returns HOSPNUM strings in ascending numeric order."""
    size: Counter = Counter(p["hosp"] for p in patients)
    country_of = {p["hosp"]: p["country"] for p in patients}
    by_country: dict[str, list[str]] = {}
    for hosp, n in size.items():
        if SIZE_MIN <= n <= SIZE_MAX:
            by_country.setdefault(country_of[hosp], []).append(hosp)
    chosen, total = [], 0
    for country in sorted(by_country, key=lambda c: _h(f"country:{c}")):
        hosp = min(by_country[country], key=lambda h: _h(f"hosp:{h}"))
        if total + size[hosp] <= MAX_PATIENTS:
            chosen.append(hosp)
            total += size[hosp]
    return sorted(chosen, key=int)
