"""Pilot SDTM -> legacy-EDC export package, profile ``generic_odm`` (docs/25 §3.2, §6.2).

A pure function of the upstream files: no randomness here (the seeded history is ``history.py``).

- **Values as entered**: codelist values stay as the pilot has them; ISO dates become CRF text
  ``DD MON YYYY`` with ``UN``/``UNK``; numbers become the text a site would have typed. The converter
  never maps to design codes (that is the template's job, §3.6).
- **What is carried** follows §3.2. Columns the converter does not carry (``VSLOC``, ``VSSTAT``,
  ``VSSTRES*``, ``MHSEV``, ``AESCAN``, ``AESOD``, coded MedDRA/WHODrug columns, SDTM derivations) are not
  in the package at all, so they are not findings.
- **Synthetic addition A-S1**: the pilot's ``RFICDTC`` is empty for all 306 subjects; ``RFICDAT`` is
  set to the subject's ``SCREENING 1`` visit date (docs/25 §3.2 assumed the pilot had it; see EXPECTED
  ``synthetic_additions``).

The pilot files are read only through ``pyreadstat`` (untrusted data, never executed).
"""

from __future__ import annotations

import datetime as dt
from dataclasses import dataclass, field
from pathlib import Path

from ... import design as D
from ...writers.xpt import XptColumn
from .common import (
    LOG_EVENT_OID,
    PILOT_STUDY,
    dtc_to_crf,
    event_oid,
    iso_date,
    num_text,
    sas_datetime,
)

STRUCTURAL = [
    XptColumn("STUDYID", "Study identifier"),
    XptColumn("SITEID", "Site identifier"),
    XptColumn("SUBJID", "Subject key"),
    XptColumn("EVENTOID", "Legacy event OID"),
    XptColumn("EVENTSEQ", "Legacy event repeat key", "num"),
    XptColumn("FORMOID", "Legacy form OID"),
    XptColumn("FORMSEQ", "Legacy form repeat key", "num"),
    XptColumn("IGOID", "Legacy item group OID"),
    XptColumn("IGSEQ", "Legacy item group repeat key", "num"),
    XptColumn("RECORDID", "Legacy record id"),
]
N_STRUCT = len(STRUCTURAL)

#: item columns per CRF dataset: (XPT name, label, role)
ITEMS = {
    "DM": [("RFICDAT", "Informed consent date", "item"), ("AGE", "Age", "item"), ("AGEU", "Age unit", "item"),
           ("SEX", "Sex", "item"), ("RACE", "Race", "item"), ("ETHNIC", "Ethnicity", "item"),
           ("COUNTRY", "Country", "item"), ("ARMCD", "Planned arm code", "item"),
           ("DTHFL", "Subject death flag", "item")],
    "SV": [("VISIT", "Visit name (legacy)", "structural"), ("VISITNUM", "Visit number (legacy)", "structural"),
           ("SVSTDAT", "Visit date", "item")],
    "VS": [("VSPERF", "Vital signs performed", "item"), ("VSTIM", "Time of measurements", "item"),
           ("VSPOS", "Position", "item"), ("VSTPT", "Planned time point", "item"),
           ("SYSBP", "Systolic blood pressure", "item"), ("SYSBPU", "Systolic blood pressure unit", "unit"),
           ("DIABP", "Diastolic blood pressure", "item"), ("DIABPU", "Diastolic blood pressure unit", "unit"),
           ("PULSE", "Pulse rate", "item"), ("PULSEU", "Pulse rate unit", "unit"),
           ("TEMP", "Temperature", "item"), ("TEMPU", "Temperature unit", "unit"),
           ("WEIGHT", "Weight", "item"), ("WEIGHTU", "Weight unit", "unit"),
           ("HEIGHT", "Height", "item"), ("HEIGHTU", "Height unit", "unit")],
    "AE": [("AETERM", "Adverse event term", "item"), ("AESTDAT", "Start date", "item"),
           ("AEENDAT", "End date", "item"), ("AESEV", "Severity", "item"), ("AESER", "Serious", "item"),
           ("AESDTH", "Results in death", "item"), ("AESHOSP", "Requires or prolongs hospitalization", "item"),
           ("AESLIFE", "Life threatening", "item"), ("AESDISAB", "Persistent or significant disability", "item"),
           ("AESCONG", "Congenital anomaly or birth defect", "item"),
           ("AEREL", "Relationship to study treatment", "item"),
           ("AEACN", "Action taken with study treatment", "item"), ("AEOUT", "Outcome", "item"),
           ("AESPID", "Sponsor-defined identifier", "item")],
    "CM": [("CMTRT", "Medication name", "item"), ("CMINDC", "Indication", "item"), ("CMDOSE", "Dose", "item"),
           ("CMDOSU", "Dose unit", "item"), ("CMDOSFRQ", "Frequency", "item"), ("CMROUTE", "Route", "item"),
           ("CMSTDAT", "Start date", "item"), ("CMENDAT", "End date", "item")],
    "EX": [("EXTRT", "Study treatment", "item"), ("EXDOSE", "Dose", "item"), ("EXDOSU", "Dose unit", "item"),
           ("EXDOSFRM", "Dose form", "item"), ("EXDOSFRQ", "Frequency", "item"), ("EXROUTE", "Route", "item"),
           ("EXSTDAT", "Start date", "item"), ("EXENDAT", "End date", "item")],
    "MH": [("MHTERM", "Medical history term", "item"), ("MHCAT", "Category", "item"),
           ("MHSTDAT", "Start date", "item")],
    "DS": [("DSCAT", "Category", "item"), ("DSDECOD", "Disposition event", "item"),
           ("DSTERM", "Reported term", "item"), ("DSSTDAT", "Disposition date", "item")],
    "QS": [("QSCAT", "Questionnaire category", "item"), ("QSTESTCD", "Question short name", "item"),
           ("QSORRES", "Result as collected", "item"), ("QSDAT", "Questionnaire date", "item")],
}

LB_COLUMNS = [
    XptColumn("STUDYID", "Study identifier"), XptColumn("SITEID", "Site identifier"),
    XptColumn("SUBJID", "Subject key"), XptColumn("VISIT", "Visit name"),
    XptColumn("LBDTM", "Collection date-time (SAS datetime)", "num"), XptColumn("LBCAT", "Category"),
    XptColumn("LBTESTCD", "Test code"), XptColumn("LBORRES", "Result as reported"),
    XptColumn("LBORRESU", "Unit as reported"), XptColumn("LBORNRLO", "Normal range lower limit"),
    XptColumn("LBORNRHI", "Normal range upper limit"), XptColumn("LBNRIND", "Reference range indicator"),
]

DATASET_LABELS = {
    "DM": "Demographics", "SV": "Subject visits", "VS": "Vital signs", "LB": "Central laboratory transfer",
    "AE": "Adverse events", "CM": "Concomitant medications", "EX": "Exposure", "MH": "Medical history",
    "DS": "Disposition", "QS": "Questionnaires",
}

#: VS tests -> (result column, unit column)
VS_TESTS = {"SYSBP": ("SYSBP", "SYSBPU"), "DIABP": ("DIABP", "DIABPU"), "PULSE": ("PULSE", "PULSEU"),
            "TEMP": ("TEMP", "TEMPU"), "WEIGHT": ("WEIGHT", "WEIGHTU"), "HEIGHT": ("HEIGHT", "HEIGHTU")}


@dataclass
class RowInfo:
    """Where a CRF row sits in the legacy ODM, and the date its record was entered."""

    site: str
    subject: str
    event_oid: str          # ODM StudyEventOID (COMMON for subject-level and log forms)
    event_seq: str
    form_oid: str
    form_seq: str
    ig_oid: str
    ig_seq: str
    record_id: str
    record_date: dt.date
    event_order: float      # ordering of events within a subject in the ODM


@dataclass
class Dataset:
    name: str
    kind: str               # crf | lab_transfer
    in_odm: bool
    columns: list
    roles: dict
    rows: list = field(default_factory=list)
    info: list = field(default_factory=list)

    def col(self, name: str) -> int:
        return [c.name for c in self.columns].index(name)

    def item_columns(self) -> list[str]:
        return [c.name for c in self.columns if self.roles.get(c.name) in ("item", "unit")]


@dataclass
class Package:
    datasets: dict                    # name -> Dataset, in EXPORT order
    subjects: list                    # [(site, subject)] sorted
    screening: dict                   # subject -> date of SCREENING 1
    visitnum: dict                    # pilot visit name -> VISITNUM
    synthetic: dict                   # counts of synthetic additions
    repeated_visits: list             # [(subject, visit)] that occur more than once in SV


class ConversionError(RuntimeError):
    pass


def _s(v) -> str:
    return "" if v is None else str(v)


def convert(pilot: dict[str, list[dict]]) -> Package:
    dm = sorted(pilot["DM"], key=lambda r: (r["SITEID"], r["USUBJID"]))
    site_of = {r["USUBJID"]: r["SITEID"] for r in dm}
    sv = pilot["SV"]

    # visit numbers (consistent per visit name) and visit dates
    visitnum: dict[str, float] = {}
    for ds in ("SV", "VS", "LB", "CM", "EX", "MH", "DS", "QS"):
        for r in pilot[ds]:
            v, n = r.get("VISIT"), r.get("VISITNUM")
            if v and n is not None:
                n = round(n, 6)  # the pilot stores e.g. 9.3 as 9.299999999999999 in some datasets
                if visitnum.setdefault(v, n) != n:
                    raise ConversionError(f"visit {v!r} has VISITNUM {visitnum[v]} and {n}")
    oids = {}
    for v in visitnum:
        o = event_oid(v)
        if oids.setdefault(o, v) != v:
            raise ConversionError(f"visits {oids[o]!r} and {v!r} share event OID {o}")
    sv_date = {(r["USUBJID"], r["VISIT"]): r["SVSTDTC"] for r in sv}
    screening = {}
    for r in sv:
        if r["VISIT"] == "SCREENING 1":
            screening[r["USUBJID"]] = iso_date(r["SVSTDTC"])
    missing = [s for s in site_of if s not in screening]
    if missing:
        raise ConversionError(f"{len(missing)} subjects without a SCREENING 1 visit")

    def struct(site, subj, ev, evseq, form, fseq, ig, igseq):
        return [PILOT_STUDY, site, subj, ev, evseq, form, fseq, ig, igseq, None]

    out: dict[str, Dataset] = {}

    def crf(name: str) -> Dataset:
        cols = list(STRUCTURAL) + [XptColumn(n, l) for n, l, _ in ITEMS[name]]
        roles = {c.name: "structural" for c in STRUCTURAL}
        roles.update({n: role for n, _, role in ITEMS[name]})
        d = Dataset(name, "crf", True, cols, roles)
        out[name] = d
        return d

    def add(d: Dataset, structv: list, items: list, info: RowInfo):
        d.rows.append(structv + items)
        d.info.append(info)

    def finish(d: Dataset):
        """RECORDID in canonical order (rows are already sorted)."""
        for i, (row, info) in enumerate(zip(d.rows, d.info), start=1):
            rid = f"{d.name}-{i:06d}"
            row[N_STRUCT - 1] = rid
            info.record_id = rid

    # ---- DM (synthetic RFICDAT, A-S1) ---------------------------------------------------------
    d = crf("DM")
    for r in dm:
        subj, site = r["USUBJID"], r["SITEID"]
        scr = screening[subj]
        items = [dtc_to_crf(scr.isoformat()), num_text(r["AGE"]), r["AGEU"], r["SEX"], r["RACE"], r["ETHNIC"],
                 r["COUNTRY"], r["ARMCD"], r["DTHFL"]]
        add(d, struct(site, subj, "", None, "DM", 1, "DM", 1), items,
            RowInfo(site, subj, LOG_EVENT_OID, "1", "DM", "1", "DM", "1", "", scr, -1.0))
    finish(d)

    # ---- SV --------------------------------------------------------------------------------
    # A visit name can occur twice for one subject (the pilot has 01-711-1143 UNSCHEDULED 9.2 on two dates):
    # each occurrence is a repeat of the legacy event, EVENTSEQ 1..n by date. No other dataset may then
    # refer to that visit, because a visit name alone could not say which occurrence it means.
    d = crf("SV")
    occurrences: dict[tuple, int] = {}
    for r in sorted(sv, key=lambda r: (site_of[r["USUBJID"]], r["USUBJID"], visitnum[r["VISIT"]], r["VISIT"],
                                       r["SVSTDTC"])):
        subj = r["USUBJID"]
        site = site_of[subj]
        ev = event_oid(r["VISIT"])
        evseq = occurrences[(subj, r["VISIT"])] = occurrences.get((subj, r["VISIT"]), 0) + 1
        add(d, struct(site, subj, ev, evseq, "SV", 1, "SV", 1), [r["VISIT"], num_text(visitnum[r["VISIT"]]),
                                                                 dtc_to_crf(r["SVSTDTC"])],
            RowInfo(site, subj, ev, str(evseq), "SV", "1", "SV", "1", "", iso_date(r["SVSTDTC"]),
                    visitnum[r["VISIT"]]))
    finish(d)
    repeated_visits = {k for k, n in occurrences.items() if n > 1}
    for ds in ("VS", "LB", "CM", "DS", "QS"):
        for r in pilot[ds]:
            if (r["USUBJID"], r.get("VISIT")) in repeated_visits:
                raise ConversionError(f"{ds} refers to repeated visit {r['VISIT']!r} of {r['USUBJID']}")

    # ---- VS (pivoted) ------------------------------------------------------------------------
    d = crf("VS")
    by_visit: dict[tuple, list] = {}
    for r in pilot["VS"]:
        by_visit.setdefault((r["USUBJID"], r["VISIT"]), []).append(r)
    keys = sorted(by_visit, key=lambda k: (site_of[k[0]], k[0], visitnum[k[1]], k[1]))
    for subj, visit in keys:
        recs = by_visit[(subj, visit)]
        site = site_of[subj]
        dates = {r["VSDTC"] for r in recs}
        if len(dates) != 1:
            raise ConversionError(f"VS {subj} {visit}: several dates {sorted(dates)}")
        vdate = iso_date(dates.pop())
        groups: dict = {}
        loose = []
        for r in recs:
            if r["VSTPTNUM"] is None:
                loose.append(r)
            else:
                groups.setdefault(r["VSTPTNUM"], []).append(r)
        ordered = []
        for tpn in sorted(groups):
            g = groups[tpn]
            pos = {r["VSPOS"] for r in g}
            tpt = {r["VSTPT"] for r in g}
            if len(pos) != 1 or len(tpt) != 1:
                raise ConversionError(f"VS {subj} {visit} {tpn}: mixed position or time point")
            ordered.append({"VSPOS": pos.pop(), "VSTPT": tpt.pop(), "tests": {r["VSTESTCD"]: r for r in g},
                            "n": len(g)})
        if loose:
            if not ordered:
                ordered.append({"VSPOS": "", "VSTPT": "", "tests": {}, "n": 0})
            first = ordered[0]
            for r in loose:
                if r["VSTESTCD"] in first["tests"]:
                    raise ConversionError(f"VS {subj} {visit}: {r['VSTESTCD']} twice in one row")
                first["tests"][r["VSTESTCD"]] = r
        for igseq, g in enumerate(ordered, start=1):
            if any(t not in VS_TESTS for t in g["tests"]):
                raise ConversionError(f"VS {subj} {visit}: unknown test")
            vals = {}
            for t, (vc, uc) in VS_TESTS.items():
                r = g["tests"].get(t)
                v = _s(r["VSORRES"]) if r else ""
                vals[vc] = v
                vals[uc] = _s(r["VSORRESU"]) if (r and v) else ""
            performed = "Y" if any(vals[vc] for vc, _ in VS_TESTS.values()) else "N"
            items = [performed, "", g["VSPOS"], g["VSTPT"]]
            for vc, uc in VS_TESTS.values():
                items += [vals[vc], vals[uc]]
            ev = event_oid(visit)
            add(d, struct(site, subj, ev, 1, "VS", 1, "VS", igseq), items,
                RowInfo(site, subj, ev, "1", "VS", "1", "VS", str(igseq), "", vdate, visitnum[visit]))
    finish(d)

    # ---- LB (central-lab transfer: no CRF structure, not in the ODM) ---------------------------
    order = {c: i for i, c in enumerate(D.codelist_codes("LBTESTCD"))}
    lb = Dataset("LB", "lab_transfer", False, list(LB_COLUMNS), {c.name: "item" for c in LB_COLUMNS})
    for c in ("STUDYID", "SITEID", "SUBJID", "VISIT"):
        lb.roles[c] = "structural"
    out["LB"] = lb
    for r in sorted(pilot["LB"], key=lambda r: (site_of[r["USUBJID"]], r["USUBJID"], visitnum[r["VISIT"]], r["LBDTC"],
                                                 order.get(r["LBTESTCD"], 999), r["LBTESTCD"])):
        lb.rows.append([PILOT_STUDY, site_of[r["USUBJID"]], r["USUBJID"], r["VISIT"], sas_datetime(r["LBDTC"]),
                        r["LBCAT"], r["LBTESTCD"], r["LBORRES"], r["LBORRESU"], r["LBORNRLO"], r["LBORNRHI"],
                        r["LBNRIND"]])

    # ---- log forms -----------------------------------------------------------------------------
    def log_form(name: str, seqcol: str, items_of, date_of):
        d = crf(name)
        for r in sorted(pilot[name], key=lambda r: (site_of[r["USUBJID"]], r["USUBJID"], r[seqcol])):
            subj = r["USUBJID"]
            site = site_of[subj]
            fseq = int(r[seqcol])
            add(d, struct(site, subj, "", None, name, fseq, name, 1), items_of(r),
                RowInfo(site, subj, LOG_EVENT_OID, "1", name, str(fseq), name, "1", "", date_of(r), -1.0))
        finish(d)

    def after_screening(subj, dtc):
        c = iso_date(dtc)
        s = screening[subj]
        return c if c is not None and c >= s else s

    def visit_date(r):
        x = sv_date.get((r["USUBJID"], r.get("VISIT")))
        return iso_date(x) if x else screening[r["USUBJID"]]

    log_form("AE", "AESEQ",
             lambda r: [r["AETERM"], dtc_to_crf(r["AESTDTC"]), dtc_to_crf(r["AEENDTC"]), r["AESEV"], r["AESER"],
                        r["AESDTH"], r["AESHOSP"], r["AESLIFE"], r["AESDISAB"], r["AESCONG"], r["AEREL"], r["AEACN"],
                        r["AEOUT"], r["AESPID"]],
             lambda r: after_screening(r["USUBJID"], r["AESTDTC"]))
    log_form("CM", "CMSEQ",
             lambda r: [r["CMTRT"], r["CMINDC"], num_text(r["CMDOSE"]), r["CMDOSU"], r["CMDOSFRQ"], r["CMROUTE"],
                        dtc_to_crf(r["CMSTDTC"]), dtc_to_crf(r["CMENDTC"])],
             visit_date)
    log_form("EX", "EXSEQ",
             lambda r: [r["EXTRT"], num_text(r["EXDOSE"]), r["EXDOSU"], r["EXDOSFRM"], r["EXDOSFRQ"], r["EXROUTE"],
                        dtc_to_crf(r["EXSTDTC"]), dtc_to_crf(r["EXENDTC"])],
             lambda r: iso_date(r["EXSTDTC"]))
    log_form("MH", "MHSEQ",
             lambda r: [r["MHTERM"], r["MHCAT"], dtc_to_crf(r["MHSTDTC"])],
             lambda r: screening[r["USUBJID"]])

    # ---- DS (legacy visit event; every record goes to EOT in the template) ----------------------
    d = crf("DS")
    for r in sorted(pilot["DS"], key=lambda r: (site_of[r["USUBJID"]], r["USUBJID"], r["DSSEQ"])):
        subj = r["USUBJID"]
        site = site_of[subj]
        ev = event_oid(r["VISIT"])
        igseq = int(r["DSSEQ"])
        add(d, struct(site, subj, ev, 1, "DS", 1, "DS", igseq),
            [r["DSCAT"], r["DSDECOD"], r["DSTERM"], dtc_to_crf(r["DSSTDTC"])],
            RowInfo(site, subj, ev, "1", "DS", "1", "DS", str(igseq), "", iso_date(r["DSSTDTC"]),
                    visitnum[r["VISIT"]]))
    finish(d)

    # ---- QS (no form in design version 1: new-form design change DC-A-01, H-249) ----------------
    d = crf("QS")
    for r in sorted(pilot["QS"], key=lambda r: (site_of[r["USUBJID"]], r["USUBJID"], visitnum[r["VISIT"]], r["QSSEQ"])):
        subj = r["USUBJID"]
        site = site_of[subj]
        ev = event_oid(r["VISIT"])
        igseq = int(r["QSSEQ"])
        rdate = iso_date(r["QSDTC"]) or visit_date(r)
        add(d, struct(site, subj, ev, 1, "QS", 1, "QS", igseq), [r["QSCAT"], r["QSTESTCD"], _s(r["QSORRES"]),
                                                               dtc_to_crf(r["QSDTC"])],
            RowInfo(site, subj, ev, "1", "QS", "1", "QS", str(igseq), "", rdate, visitnum[r["VISIT"]]))
    finish(d)

    datasets = {n: out[n] for n in ("DM", "SV", "VS", "LB", "AE", "CM", "EX", "MH", "DS", "QS")}
    for name, ds in datasets.items():
        if ds.kind == "crf":
            seen = set()
            for i in ds.info:
                k = (i.subject, i.event_oid, i.event_seq, i.form_oid, i.form_seq, i.ig_oid, i.ig_seq)
                if k in seen:
                    raise ConversionError(f"{name}: duplicate legacy key {k}")
                seen.add(k)
    return Package(
        datasets=datasets,
        subjects=[(r["SITEID"], r["USUBJID"]) for r in dm],
        screening=screening,
        visitnum=visitnum,
        synthetic={"RFICDAT_from_screening_visit": len(dm)},
        repeated_visits=sorted(repeated_visits),
    )


def read_pilot(files: dict[str, Path]) -> dict[str, list[dict]]:
    """Read the pinned pilot XPT files with pyreadstat into plain rows (str / float / None)."""
    import math

    import pyreadstat

    out = {}
    for ds, path in files.items():
        df, _ = pyreadstat.read_xport(str(path))
        cols = list(df.columns)
        rows = []
        for rec in df.itertuples(index=False, name=None):
            row = {}
            for c, v in zip(cols, rec):
                if isinstance(v, float):
                    row[c] = None if math.isnan(v) else v
                elif v is None:
                    row[c] = ""
                else:
                    row[c] = str(v)
            rows.append(row)
        out[ds] = rows
    return out
