"""Defect injection for B_poor (docs/25 §4.1, BP-01 ... BP-42; H-249/H-250 outcomes).

Rules enforced here:

- every injected defect sits on a **different source row** (``Row.clean()`` is checked before a row
  is taken, and taking it marks it);
- subject ``XP301-003-8016`` (BP-11) and the collision subjects (BP-31) receive no other defect;
- the ``VS`` form of ``XP301-002-8004`` at ``WK08`` and its 18 ``LB`` rows (BP-32) stay clean;
- ``VS`` defects go to sites 001/002 only, because every ``VS`` row of site 003 already carries
  BP-21 (pounds and inches); ``DM`` defects go to sites 001/003 only, because every ``DM`` row of
  site 002 already carries BP-24 (sex labels).

Each injected case is an :class:`Instance` (one row, or one query / attribute / file). Cells are
resolved to ``(dataset, xpt_row, column)`` once the XPT files are written.
"""

from __future__ import annotations

import datetime as dt
from dataclasses import dataclass, field

from ...seeds import Seeds
from .study import (
    CASCADE_SUBJECT,
    COLLISION_SUBJECTS,
    DESIGN_TEST_ORDER,
    EVENT_ORDER,
    LBUNIT_LABEL,
    LOCAL_TESTS,
    NRIND_TEXT,
    REJECTED_VS_FORM,
    SPECIAL_SUBJECTS,
    VISIT_TEXT,
    Row,
    Study,
    dec_text,
    dmy,
    in_to_cm_text,
    kg_to_lb_text,
    cm_to_in_text,
    lb_to_kg_text,
    lbloc_row,
    nrind,
    record_id,
    sas_datetime,
    site_date,
)

ROLE_SUPERVISOR = "Supervisor"
ID_SUPERVISOR = "test.supervisor1"


@dataclass
class Instance:
    bp: str
    row: Row | None
    columns: list[str]
    reason_code: str | None
    profile: str | None
    decision: str | None
    expected_final: str | None = None          # filled by outcomes when it depends on the cascade
    source_values: dict = field(default_factory=dict)
    decision_value: dict | None = None         # target wire values set by CORRECT
    exclusion: bool = False                    # an entry of the exclusion register (H-249/H-250)
    exclusion_reason: str | None = None
    note: str | None = None
    extra: dict = field(default_factory=dict)
    seq: int = 0


class Injector:
    def __init__(self, st: Study, seeds: Seeds):
        self.st = st
        self.seeds = seeds
        self.instances: list[Instance] = []

    # --- bookkeeping -------------------------------------------------------------------
    def add(self, bp: str, row: Row | None, columns, reason_code, profile, decision, **kw) -> Instance:
        inst = Instance(bp, row, list(columns), reason_code, profile, decision, **kw)
        inst.seq = len(self.instances) + 1
        if row is not None:
            if row.subject in SPECIAL_SUBJECTS and bp not in ("BP-11", "BP-12", "BP-31", "BP-27", "BP-26"):
                raise AssertionError(f"{bp} on special subject {row.subject}")
            row.defects.append(bp)
            if inst.source_values == {}:
                inst.source_values = {c: row.cols.get(c) for c in columns}
        self.instances.append(inst)
        return inst

    def pick(self, rows, k: int, stream: str, pred=None) -> list[Row]:
        pool = [r for r in rows if r.clean() and (pred is None or pred(r))]
        if len(pool) < k:
            raise RuntimeError(f"{stream}: only {len(pool)} eligible rows for {k}")
        s = self.seeds.stream(f"inject/{stream}")
        out = sorted(s.sample(pool, k), key=lambda r: r.uid)
        return out

    # --- the catalogue -------------------------------------------------------------------
    def run(self, roles: dict) -> list[Instance]:
        st = self.st
        self.site_wide()
        self.dm(roles)
        self.sv_vs_lb()
        self.lbloc()
        self.ae()
        self.cm()
        self.sc()
        self.columns()
        for subj in COLLISION_SUBJECTS:
            self.add("BP-31", None, [], "DEST_COLLISION", None, "LOAD_SUPPLEMENTAL (SPN-03)",
                     expected_final="LOADED_CREATED", exclusion=False,
                     extra={"subject": subj, "site": st.site_of[subj], "load_hold": "DEST_COLLISION",
                            "gate": "GATE 4", "after_run2": "LOADED_CREATED", "sponsor_signoff": "SPN-03"})
        return self.instances

    def columns(self) -> None:
        """BP-38 ... BP-41: whole source columns with no target item, one instance per column (H-249)."""
        st = self.st
        n = {ds: len(st.rows[ds]) for ds in ("AE", "CM", "VS")}
        for bp, ds, col, triage, outcome, extra in (
                ("BP-38", "CM", "CMDOSTXT", "EMPTY", "NO_INFORMATION",
                 {"proof": "every cell null or blank"}),
                ("BP-39", "AE", "AESERDEC", "REDUNDANT", "NO_INFORMATION",
                 {"function": "decode(NY, AE.AESER)", "proof": "equal to the decode of mapped AESER on every row"}),
                ("BP-40", "VS", "LSTCHGDT", "TECHNICAL", "NO_INFORMATION",
                 {"profile_list": "generic_odm technical list", "proof": "column on the closed list"}),
                ("BP-41", "AE", "AECONTRT", "CLINICAL", "NEW_ITEM",
                 {"design_change": "DC-B_poor-01", "new_item": "AE.AE.AECONTRT", "verification": "EXACT"})):
            vals = [r.cols.get(col) for r in st.rows[ds]]
            non_empty = sum(1 for v in vals if v not in (None, "") and str(v).strip())
            noinfo = outcome == "NO_INFORMATION"
            self.add(bp, None, [], "NO_TARGET_ITEM", None,
                     "INTENTIONAL_DROP (triage)" if noinfo else "DESIGN_CHANGE DC-B_poor-01 APPROVED",
                     expected_final=None if noinfo else "LOADED_CREATED", exclusion=noinfo,
                     exclusion_reason="INTENTIONAL_DROP" if noinfo else None,
                     extra={"dataset": ds, "column": col, "triage": triage, "source_outcome": outcome,
                            "rows_checked": n[ds], "cells": n[ds], "base_row_cells": sum(1 for r in st.rows[ds] if not r.added),
                            "non_empty_cells": non_empty,
                            "counter_examples": 0, **extra})

    def site_wide(self) -> None:
        st = self.st
        # BP-21: weight in pounds and height in inches at site 003 (all its VS rows except BP-11/BP-31)
        for r in st.rows["VS"]:
            if r.site != "003" or r.subject in SPECIAL_SUBJECTS:
                continue
            kg, cm = r.truth["VSORRES_WEIGHT"][0], r.truth["VSORRES_HEIGHT"][0]
            lb, inch = kg_to_lb_text(kg), cm_to_in_text(cm)
            src = {"WEIGHT": lb, "WEIGHTU": "LB", "HEIGHT": inch, "HEIGHTU": "IN"}
            r.cols.update(src)
            r.truth["VSORRES_WEIGHT"] = (lb_to_kg_text(lb), "KG")
            r.truth["VSORRES_HEIGHT"] = (in_to_cm_text(inch), "CM")
            self.add("BP-21", r, ["WEIGHT", "HEIGHT"], None, "T2", "AMENDMENT normalize_unit",
                     source_values=src, extra={"unit_columns": ["WEIGHTU", "HEIGHTU"],
                                               "converted": {"VSORRES_WEIGHT": r.truth["VSORRES_WEIGHT"][0],
                                                             "VSORRES_HEIGHT": r.truth["VSORRES_HEIGHT"][0]}})
        # BP-24 (DM part): sex labels at site 002 (16 subjects)
        for r in st.rows["DM"]:
            if r.site != "002":
                continue
            r.cols["SEX"] = {"M": "Male", "F": "Female"}[r.truth["SEX"][0]]
            self.add("BP-24", r, ["SEX"], None, "T1", "TEMPLATE map_enum sex_label_to_code",
                     extra={"code": r.truth["SEX"][0], "pattern": "DM.SEX labels"})

    def dm(self, roles: dict) -> None:
        st = self.st
        dm = {r.subject: r for r in st.rows["DM"]}
        # BP-11 / BP-12: the cascade subject's DM row loses SEX; it is quarantined while the site is asked,
        # then corrected and released before sign-off 2 (H-250)
        r = dm[CASCADE_SUBJECT]
        r.cols["SEX"] = None
        self.add("BP-12", r, ["SEX"], "REQUIRED_MISSING", "T5", "QUARANTINE+CORRECT+RELEASE_QUARANTINE",
                 decision_value={"SEX": r.truth["SEX"][0]},
                 note="Also BP-11: the quarantine cascades to every child row of the subject until the release")
        self.add("BP-11", r, [], "PARENT_QUARANTINED", None, "RELEASE_QUARANTINE (via BP-12)",
                 extra={"subject": CASCADE_SUBJECT})
        r.defects.remove("BP-11")  # one row, one defect: BP-11 is the cascade, counted on its children
        # BP-12: a second required SEX missing
        r = dm[roles["sex_missing"]]
        r.cols["SEX"] = None
        self.add("BP-12", r, ["SEX"], "REQUIRED_MISSING", "T5", "CORRECT", decision_value={"SEX": r.truth["SEX"][0]})
        # BP-16: partial consent date where not allowed
        for subj in roles["march_consent"]:
            r = dm[subj]
            r.cols["RFICDAT"] = "UN MAR 2025"
            self.add("BP-16", r, ["RFICDAT"], "TYPE_MISMATCH", "T5", "CORRECT",
                     decision_value={"RFICDAT": r.truth["RFICDAT"][0]})
        # BP-23: race code not in the codelist
        for subj in roles["race"]:
            r = dm[subj]
            r.cols["RACE"] = "CAUCASIAN"
            r.truth["RACE"] = ("WHITE", None)
            self.add("BP-23", r, ["RACE"], "CODELIST_CODE_UNKNOWN", "T5", "CORRECT", decision_value={"RACE": "WHITE"})
        # BP-26: ETHOTH (ETHNIC_OTHER_TEXT) has no target item: CLINICAL -> item ETHOTH proposed (DC-B_poor-04);
        # the Supervisor rejects it with destination SPONSOR_DECLINED and the sponsor signs (SPN-01): dropped,
        # kept in the archive (H-249)
        for subj in sorted(roles["ethoth"]):
            r = dm[subj]
            self.add("BP-26", r, ["ETHOTH"], "NO_TARGET_ITEM", "T1", "SPONSOR_DECLINED (SPN-01)",
                     exclusion=True, exclusion_reason="SPONSOR_DECLINED",
                     extra={"item_oid": "ETHNIC_OTHER_TEXT", "triage": "CLINICAL", "design_change": "DC-B_poor-04",
                            "sponsor_signoff": "SPN-01", "source_outcome": "SPONSOR_DECLINED"})
        # BP-34 (R01): source AGE differs from the age computed from BRTHDAT and RFICDAT
        from vaultsim.rules import age_years

        for subj in sorted(roles["r01"]):
            r = dm[subj]
            computed = age_years(dt.date.fromisoformat(r.truth["BRTHDAT"][0]),
                                 dt.date.fromisoformat(r.truth["RFICDAT"][0]))
            self.add("BP-34", r, ["AGE"], "RULE_EFFECT", "T1", None,
                     extra={"rule": "R01", "source_age": r.cols["AGE"], "rule_value": str(computed)})

    def sv_vs_lb(self) -> None:
        st = self.st
        vs_ok = lambda r: r.site in ("001", "002")  # noqa: E731
        # BP-12: SV date missing on an occurred event
        for r in self.pick(st.rows["SV"], 2, "BP-12/SV"):
            r.cols["SVSTDAT"] = None
            self.add("BP-12", r, ["SVSTDAT"], "REQUIRED_MISSING", "T5", "CORRECT",
                     decision_value={"event_date": r.truth["event_date"][0]})
        # BP-10: event not in the design (WK06) with its VS row and 18 LB rows
        s = self.seeds.stream("inject/BP-10")
        cands = sorted({r.subject for r in st.rows["SV"] if r.clean() and r.site in ("001", "002")
                        and {"WK04", "WK08"} <= set(st.occurred[r.subject])})
        subs = sorted(s.sample(cands, 4))
        for subj in subs:
            site = st.site_of[subj]
            t = st.timeline[subj]
            d = t["WK04"] + (t["WK08"] - t["WK04"]) // 2
            sv = st.add(Row("SV", site, subj, {"SVSTDAT": dmy(d)}, event=None, form="(event)", truth=None,
                            record_id=record_id("SV", subj, "WK06", 1, 1), legacy_event="WK06", date=d))
            sv.added = True
            sv.truth = {"event_date": (d.isoformat(), None)}
            sv.uns = True
            self.add("BP-10", sv, ["EVENTOID"], "HIERARCHY_INCOMPLETE", "T5", "POLICY assign_unscheduled",
                     source_values={"EVENTOID": "WK06"}, decision_value={"event_group": "UNS", "event": "UNS"},
                     extra={"children": {"VS": 1, "LB": 18}, "policy": "POL-UNS"})
            vstim = f"{s.randint(8, 11):02d}:{s.randint(0, 59):02d}"
            cols = {"VSPERF": "Y", "VSTIM": vstim, "VSPOS": "SIT", "VSTPT": None, "SYSBP": str(s.randint(110, 140)),
                    "SYSBPU": "mmHg", "DIABP": str(s.randint(65, 85)), "DIABPU": "mmHg", "PULSE": str(s.randint(60, 90)),
                    "PULSEU": "beats/min", "TEMP": dec_text(s.uniform(36.2, 37.2), 1), "TEMPU": "C",
                    "WEIGHT": dec_text(s.uniform(60.0, 95.0), 1), "WEIGHTU": "kg",
                    "HEIGHT": dec_text(s.uniform(158.0, 188.0), 1),
                    "HEIGHTU": "cm"}
            from .study import last_change

            cols["LSTCHGDT"] = last_change(d, vstim)
            vtruth = {"VSPERF": ("Y", None), "VSTIM": (vstim, None), "VSPOS": ("SIT", None)}
            for short, item in (("SYSBP", "VSORRES_SYSBP"), ("DIABP", "VSORRES_DIABP"), ("PULSE", "VSORRES_PULSE"),
                                ("TEMP", "VSORRES_TEMP"), ("WEIGHT", "VSORRES_WEIGHT"), ("HEIGHT", "VSORRES_HEIGHT")):
                vtruth[item] = (cols[short], {"mmHg": "MMHG", "beats/min": "BPM", "C": "C", "kg": "KG",
                                              "cm": "CM"}[cols[short + "U"]])
            vs = st.add(Row("VS", site, subj, cols, event=None, form="VS", truth=vtruth,
                            record_id=record_id("VS", subj, "WK06", 1, 1), legacy_event="WK06", date=d))
            vs.added = True
            vs.uns = True
            vs.parent = sv
            vs.defects.append("BP-10:child")
            from ... import design as D

            for test in D.CENTRAL_LAB_TESTS:
                val = dec_text(max(test.mean * 0.2, s.gauss(test.mean, test.sd)), test.decimals)
                ind = nrind(val, test.low, test.high)
                cols = {"VISIT": VISIT_TEXT["WK06"], "LBDTM": sas_datetime(d, vstim), "LBTESTCD": test.code,
                        "LBORRES": val, "LBORRESU": LBUNIT_LABEL[test.unit], "LBORNRLO": test.low,
                        "LBORNRHI": test.high, "LBNRIND": NRIND_TEXT[ind],
                        "ACCSNUM": f"A{site}{subj.split('-')[2]}{EVENT_ORDER['WK06']:02d}"}
                ltruth = {"LBSRC": ("CENTRAL", None), "LBDAT": (d.isoformat(), None), "LBTIM": (vstim, None),
                          "LBTESTCD": (test.code, None), "LBORRES": (val, None), "LBORRESU": (test.unit, None),
                          "LBORNRLO": (test.low, None), "LBORNRHI": (test.high, None), "LBNRIND": (ind, None)}
                lb = st.add(Row("LB", site, subj, cols, event=None, form="LB", truth=ltruth, legacy_event="WK06",
                                date=d))
                lb.added = True
                lb.uns = True
                lb.parent = sv
                lb.defects.append("BP-10:child")

        vs_rows = [r for r in st.rows["VS"] if not r.added]
        # BP-05: exact duplicate rows
        for r in self.pick(vs_rows, 2, "BP-05", vs_ok):
            dup = Row("VS", r.site, r.subject, dict(r.cols), event=r.event, form="VS", truth=None,
                      record_id=r.record_id, legacy_event=r.legacy_event, date=r.date)
            dup.added = True
            dup.duplicate_of = r
            dup.odm = False  # the ODM holds the record once
            st.add(dup)
            r.defects.append("BP-05:original")
            self.add("BP-05", dup, ["*"], "DUPLICATE_ROW", "T5", "SKIP", expected_final="NOT_SENT",
                     exclusion=True, exclusion_reason="DUPLICATE_ROW",
                     note="Second copy of an identical row: NO_INFORMATION (identical on every cell to a loaded row)",
                     extra={"original_record_id": r.record_id, "source_outcome": "NO_INFORMATION",
                            "triage": "DUPLICATE_ROW"})
        # BP-09: event key missing
        for r in self.pick(vs_rows, 2, "BP-09", vs_ok):
            r.legacy_event = ""
            self.add("BP-09", r, ["EVENTOID"], "HIERARCHY_INCOMPLETE", "T5", "CORRECT",
                     source_values={"EVENTOID": ""}, decision_value={"event": r.event},
                     note="Event taken from the visit date (the subject's SV row with the same date); the ODM "
                          "keeps the record under its true StudyEventData")
        # BP-13: text in a numeric item
        picks = self.pick(vs_rows, 3, "BP-13", vs_ok)
        for r, (col, item, src, val) in zip(picks, [("PULSE", "VSORRES_PULSE", "72 bpm", "72"),
                                                     ("PULSE", "VSORRES_PULSE", "seventy", "70"),
                                                     ("SYSBP", "VSORRES_SYSBP", "120/80", "120")]):
            r.cols[col] = src
            r.truth[item] = (val, r.truth[item][1])
            if col == "SYSBP":
                r.cols["DIABP"] = "80"
                r.truth["VSORRES_DIABP"] = ("80", "MMHG")
            self.add("BP-13", r, [col], "TYPE_MISMATCH", "T5", "CORRECT", decision_value={item: val},
                     source_values={col: src})
        # BP-19: more decimals than the precision
        for r, val in zip(self.pick(vs_rows, 2, "BP-19", vs_ok), ("37.3", "37.2")):
            r.cols["TEMP"] = "37.25"
            r.truth["VSORRES_TEMP"] = (val, "C")
            self.add("BP-19", r, ["TEMP"], "TYPE_MISMATCH", "T5", "CORRECT", decision_value={"VSORRES_TEMP": val},
                     note="No silent rounding: the corrected value comes from the source document")
        # BP-20: outside a declared soft range (one pattern, accepted by an amendment)
        picks = self.pick(vs_rows, 5, "BP-20", vs_ok)
        for r, (col, item, val) in zip(picks, [("SYSBP", "VSORRES_SYSBP", "300"), ("SYSBP", "VSORRES_SYSBP", "310"),
                                               ("PULSE", "VSORRES_PULSE", "0"), ("PULSE", "VSORRES_PULSE", "250"),
                                               ("WEIGHT", "VSORRES_WEIGHT", "350.0")]):
            r.cols[col] = val
            r.truth[item] = (val, r.truth[item][1])
            self.add("BP-20", r, [col], "OUT_OF_RANGE", "T2", "AMENDMENT ACCEPT",
                     extra={"profile_before_amendment": "T4", "pattern": "PAT-BP20"})
        # BP-22 (VS part): temperature unit K
        for r in self.pick(vs_rows, 2, "BP-22/VS", vs_ok):
            r.cols["TEMPU"] = "K"
            self.add("BP-22", r, ["TEMPU"], "CODELIST_CODE_UNKNOWN", "T5", "CORRECT",
                     decision_value={"VSORRES_TEMP": r.truth["VSORRES_TEMP"][0], "VSORRES_TEMP__UNIT": "C"})
        # BP-34 (R03): systolic <= diastolic
        for r in self.pick(vs_rows, 3, "BP-34/R03", vs_ok):
            dia = int(r.cols["DIABP"])
            sys_ = max(60, dia - self.seeds.stream(f"inject/R03/{r.uid}").randint(0, 4))
            r.cols["SYSBP"] = str(sys_)
            r.truth["VSORRES_SYSBP"] = (str(sys_), "MMHG")
            self.add("BP-34", r, ["SYSBP", "DIABP"], "RULE_EFFECT", "T1", None,
                     extra={"rule": "R03", "system_query": True})
        # BP-06: same key (subject, visit, test), different values. Pairs 1-2: the copy is another test of the
        # same sample whose test code was mistyped (CORRECT of LBTESTCD, both rows loaded); pair 3: an invalid
        # repeat sample (original confirmed, the copy SPONSOR_DECLINED by the sponsor, H-250)
        lb_rows = [r for r in st.rows["LB"] if not r.added]
        from decimal import Decimal

        real_tests = (("PHOS", "MG_DL", "2.5", "4.5", 3.6, 0.5, 1), ("PROT", "G_DL", "6.0", "8.3", 7.1, 0.5, 1))
        for k, r in enumerate(self.pick(lb_rows, 3, "BP-06")):
            alt = dict(r.cols)
            v = r.truth["LBORRES"][0]
            if k < 2:
                code, unit, lo, hi, mean, sd, decs = real_tests[k]
                ts = self.seeds.stream(f"inject/BP-06/{r.uid}")
                val = dec_text(max(mean * 0.5, ts.gauss(mean, sd)), decs)
                ind = nrind(val, lo, hi)
                alt.update({"LBORRES": val, "LBORRESU": LBUNIT_LABEL[unit], "LBORNRLO": lo, "LBORNRHI": hi,
                            "LBNRIND": NRIND_TEXT[ind]})
                truth = {**r.truth, "LBTESTCD": (code, None), "LBORRES": (val, None), "LBORRESU": (unit, None),
                         "LBORNRLO": (lo, None), "LBORNRHI": (hi, None), "LBNRIND": (ind, None)}
                cp = Row("LB", r.site, r.subject, alt, event=r.event, form="LB", truth=truth, legacy_event=r.event,
                         date=r.date)
                cp.added = True
                st.add(cp)
                self.add("BP-06", r, ["LBORRES"], "KEY_CONFLICT", "T5", "CORRECT",
                         decision_value={"LBORRES": v}, note="Confirmed against the laboratory report (no change)",
                         extra={"pair": cp.uid, "pair_kind": "mistyped test code", "keep": True})
                self.add("BP-06", cp, ["LBTESTCD"], "KEY_CONFLICT", "T5", "CORRECT",
                         decision_value={"LBTESTCD": code}, source_values={"LBTESTCD": alt["LBTESTCD"]},
                         note=f"The site confirms a transcription error: the test is {code}",
                         extra={"pair": r.uid, "pair_kind": "mistyped test code", "keep": True})
            else:
                dec = len(v.split(".")[1]) if "." in v else 0
                step = Decimal(1).scaleb(-dec) if dec else Decimal(1)
                alt["LBORRES"] = str(Decimal(v) + step * 3)
                alt["ACCSNUM"] = r.cols["ACCSNUM"] + "R"
                cp = Row("LB", r.site, r.subject, alt, event=r.event, form="LB", truth=None, legacy_event=r.event,
                         date=r.date)
                cp.added = True
                st.add(cp)
                self.add("BP-06", r, ["LBORRES"], "KEY_CONFLICT", "T5", "CORRECT",
                         decision_value={"LBORRES": v}, note="Confirmed against the laboratory report (no change)",
                         extra={"pair": cp.uid, "pair_kind": "invalid repeat sample", "keep": True})
                self.add("BP-06", cp, ["LBORRES"], "KEY_CONFLICT", "T5", "LOAD_SUPPLEMENTAL",
                         expected_final="LOADED_CREATED", exclusion=False,
                         note="The sponsor confirms an invalid repeat sample: the row is loaded whole into the "
                              "supplemental form LBSUPP (external sign-off SPN-02, H-266)",
                         extra={"pair": r.uid, "pair_kind": "invalid repeat sample", "keep": False,
                                "sponsor_signoff": "SPN-02", "source_outcome": "LOADED_CREATED"})

    def lbloc(self) -> None:
        st = self.st
        rows = list(st.rows["LBLOC"])
        # BP-17: the 14 ambiguous dates (the 3 with day = month are not counted)
        for r in rows:
            if getattr(r, "date_category", None) == "ambiguous":
                self.add("BP-17", r, ["LBDAT"], "AMBIGUOUS_FORMAT", "T3", f"POLICY POL-DATE-{r.site}",
                         extra={"site_order": "dmy" if r.site == "002" else "mdy"})
        clear = lambda r: getattr(r, "date_category", None) == "clear"  # noqa: E731
        # BP-22 (LBLOC part): glucose in mmol/L: no code of LBUNIT means mmol/L and no exact conversion is
        # declared -> codelist extension LBUNIT.MMOL_L (design change DC-B_poor-03), then map_enum (T2, H-249)
        for r in self.pick(rows, 3, "BP-22/LBLOC", clear):
            s = self.seeds.stream(f"inject/GLUC/{r.uid}")
            val = dec_text(s.uniform(4.2, 6.4), 1)
            ind = nrind(val, "3.9", "5.5")
            r.cols.update({"LBTESTCD": "GLUC", "LBORRES": val, "LBORRESU": "mmol/L", "LBORNRLO": "3.9",
                           "LBORNRHI": "5.5", "LBNRIND": NRIND_TEXT[ind]})
            r.truth.update({"LBTESTCD": ("GLUC", None), "LBORRES": (val, None), "LBORRESU": ("MMOL_L", None),
                            "LBORNRLO": ("3.9", None), "LBORNRHI": ("5.5", None), "LBNRIND": (ind, None)})
            self.add("BP-22", r, ["LBORRESU"], "CODELIST_CODE_UNKNOWN", "T2",
                     "DESIGN_CHANGE DC-B_poor-03 codelist extension + map_enum",
                     note="No existing LBUNIT code means mmol/L and no exact conversion is declared",
                     extra={"profile_before_design_change": "T5", "codelist_extension": "LBUNIT.MMOL_L"})
        # BP-25: result sentinels
        for r, sent in zip(self.pick(rows, 5, "BP-25", clear), ("ND", "ND", "ND", "-99", "-99")):
            r.cols["LBORRES"] = sent
            r.cols["LBNRIND"] = None
            r.truth.pop("LBORRES", None)
            r.truth.pop("LBNRIND", None)
            self.add("BP-25", r, ["LBORRES"], None, "T2", "RULEPACK sentinel MAP_NULL")
        # BP-08: visit with no event record for that subject (3 added rows)
        s = self.seeds.stream("inject/BP-08")
        dno = [(subj, ev) for subj, ev, _ in st.dno if st.site_of[subj] in ("002", "003")]
        picked = sorted(s.sample(dno, 3), key=lambda x: (x[0], EVENT_ORDER[x[1]]))
        correct_idx = s.below(3)
        existing = {(r.subject, r.event, r.truth["LBTESTCD"][0] if r.truth else r.cols["LBTESTCD"]) for r in rows}
        for i, (subj, ev) in enumerate(picked):
            site = st.site_of[subj]
            planned = st.timeline[subj][ev]
            if i == correct_idx:
                # the sample was in fact taken at the subject's nearest occurred visit (clear date)
                occ = [e for e in st.occurred[subj]
                       if st.timeline[subj][e].day > 12 and (subj, e) != REJECTED_VS_FORM
                       and any((subj, e, t[0]) not in existing for t in LOCAL_TESTS)]
                real = min(occ, key=lambda e: (abs((st.timeline[subj][e] - planned).days), EVENT_ORDER[e]))
                d = st.timeline[subj][real]
                test = next(t for t in LOCAL_TESTS if (subj, real, t[0]) not in existing)
                r = lbloc_row(st, s, site, subj, real, d, test, 1, legacy_event=ev)
                r.added = True
                st.add(r)
                self.add("BP-08", r, ["EVENTOID"], "HIERARCHY_INCOMPLETE", "T5", "CORRECT",
                         source_values={"EVENTOID": ev}, decision_value={"event": real},
                         note=f"Collected at {real} (date matches the {real} visit)")
            else:
                d = planned
                while d.day <= 12:
                    d += dt.timedelta(days=1)
                test = LOCAL_TESTS[s.below(len(LOCAL_TESTS))]
                r = lbloc_row(st, s, site, subj, ev, d, test, 1)
                r.added = True
                r.event = None
                st.add(r)
                r.uns = True
                self.add("BP-08", r, ["EVENTOID"], "HIERARCHY_INCOMPLETE", "T5", "POLICY assign_unscheduled",
                         source_values={"EVENTOID": ev}, decision_value={"event_group": "UNS", "event": "UNS"},
                         note=f"{ev} did not occur for {subj} (no SV row; declared did-not-occur by the plan): "
                              "placed in UNS, original visit kept in the RAW shadow and the archive",
                         extra={"policy": "POL-UNS"})

    def ae(self) -> None:
        st = self.st
        rows = [r for r in st.rows["AE"]]
        tl = st.timeline

        def covers(r, first: dt.date, last: dt.date) -> bool:
            t = tl[r.subject]
            return t["BL"] <= first and t["EOT"] >= last

        # BP-04 (AE part): Unicode hyphens
        terms = [("Flu‐like symptoms", "Flu-like symptoms", "U+2010"),
                 ("Non‑cardiac chest pain", "Non-cardiac chest pain", "U+2011"),
                 ("Back pain – lower", "Back pain - lower", "U+2013"),
                 ("Post−procedural pain", "Post-procedural pain", "U+2212")]
        for r, (src, fixed, cp) in zip(self.pick(rows, 4, "BP-04/AE"), terms):
            r.cols["AETERM"] = src
            r.truth["AETERM"] = (fixed, None)
            self.add("BP-04", r, ["AETERM"], None, "T2", "RULEPACK ascii_hyphen", extra={"code_point": cp,
                                                                                     "replaced_by": "U+002D"})
        # BP-12 (AE part): required AETERM missing
        for r in self.pick(rows, 1, "BP-12/AE"):
            r.cols["AETERM"] = None
            self.add("BP-12", r, ["AETERM"], "REQUIRED_MISSING", "T5", "CORRECT",
                     decision_value={"AETERM": r.truth["AETERM"][0]})
        # BP-14: impossible date
        for r, day in zip(self.pick(rows, 2, "BP-14", lambda r: covers(r, dt.date(2025, 2, 1),
                                                                         dt.date(2025, 2, 28))), (28, 13)):
            d = dt.date(2025, 2, day)
            self._set_ae_start(r, d)
            r.cols["AESTDAT"] = "31 FEB 2025"
            self.add("BP-14", r, ["AESTDAT"], "OUT_OF_RANGE", "T5", "CORRECT", decision_value={"AESTDAT": d.isoformat()},
                     note="Value is ERROR (no such date)")
        # BP-15 (AE part, control): partial date where allowed
        for r in self.pick(rows, 6, "BP-15/AE", lambda r: covers(r, dt.date(2025, 1, 1), dt.date(2025, 1, 31))):
            r.cols["AESTDAT"] = "UN JAN 2025"
            r.truth["AESTDAT"] = ("2025-01-UN", None)
            r.cols["AEENDAT"] = None
            r.cols["AEONGO"] = "Y"
            r.cols["AEOUT"] = "NREC"
            r.truth.pop("AEENDAT", None)
            r.truth["AEONGO"] = ("true", None)
            r.truth["AEOUT"] = ("NREC", None)
            self.add("BP-15", r, ["AESTDAT"], None, "T1", None, extra={"wire_value": "2025-01-UN", "control": True})
        # BP-18: text longer than the item (230 characters; XPT v5 splits it into AETERM + AETERM2)
        long_terms = self._long_terms()
        for r, (full, fixed) in zip(self.pick(rows, 2, "BP-18"), long_terms):
            r.cols["AETERM"], r.cols["AETERM2"] = full[:200], full[200:]
            r.truth["AETERM"] = (fixed, None)
            r.odm_values = {"AETERM": full}
            self.add("BP-18", r, ["AETERM", "AETERM2"], "LENGTH_EXCEEDED", "T5", "CORRECT",
                     decision_value={"AETERM": fixed}, extra={"length": len(full)},
                     note="Never truncated (H-221): the reviewer writes a shorter verbatim term")
        # BP-23 (AE part): severity code not in the codelist
        for r in self.pick(rows, 2, "BP-23/AE"):
            r.cols["AESEV"] = "4"
            r.truth["AESEV"] = ("SEV", None)
            self.add("BP-23", r, ["AESEV"], "CODELIST_CODE_UNKNOWN", "T5", "CORRECT", decision_value={"AESEV": "SEV"})
        # BP-24 (AE part): severity labels
        for r in self.pick(rows, 12, "BP-24/AE", lambda r: r.truth["AESEV"][0] in ("MILD", "MOD")):
            r.cols["AESEV"] = {"MILD": "Mild", "MOD": "Moderate"}[r.truth["AESEV"][0]]
            self.add("BP-24", r, ["AESEV"], None, "T1", "TEMPLATE map_enum aesev_label_to_code",
                     extra={"code": r.truth["AESEV"][0], "pattern": "AE.AESEV labels"})
        # BP-35: PHI canaries (valid text)
        s = self.seeds.stream("inject/BP-35")
        for r in self.pick(rows, 3, "BP-35"):
            token = "CANARY-" + "".join("0123456789abcdef"[s.below(16)] for _ in range(16))
            text = f"{r.truth['AETERM'][0]} {token}"
            r.cols["AETERM"] = text
            r.truth["AETERM"] = (text, None)
            self.add("BP-35", r, ["AETERM"], None, "T1", None, extra={"canary": token})
        # BP-07: subject not in DM (2 added rows)
        for i, (subj, real) in enumerate((("XP301-001-8061", "XP301-001-8016"), ("XP301-002-8041", "XP301-002-8014"))):
            site = subj.split("-")[1]
            t = tl[real]
            d = t["BL"] + dt.timedelta(days=20 + i)
            cols = {"AETERM": "Headache", "AETERM2": None, "AESTDAT": dmy(d), "AEENDAT": dmy(d + dt.timedelta(days=2)),
                    "AEONGO": "N", "AESEV": "MILD", "AESER": "N", "AESDTH": None, "AESHOSP": None, "AESLIFE": None,
                    "AESDISAB": None, "AESCONG": None, "AESMIE": None, "AEREL": "NONE", "AEACN": "DNC",
                    "AEOUT": "REC", "AESPID": "1"}
            cols["AESERDEC"] = "No"
            cols["AECONTRT"] = "N"
            truth = {"AETERM": ("Headache", None), "AESTDAT": (d.isoformat(), None),
                     "AEENDAT": ((d + dt.timedelta(days=2)).isoformat(), None), "AEONGO": ("false", None),
                     "AESEV": ("MILD", None), "AESER": ("N", None), "AEREL": ("NONE", None), "AEACN": ("DNC", None),
                     "AEOUT": ("REC", None), "AESPID": ("1", None), "AECONTRT": ("N", None)}
            r = st.add(Row("AE", site, subj, cols, event="LOGS", form="AE", truth=truth,
                           record_id=record_id("AE", subj, "LOGS", 1, 1), date=d))
            r.added = True
            r.target_subject = real
            self.add("BP-07", r, ["SUBJID"], "ORPHAN_REFERENCE", "T5", "CORRECT",
                     source_values={"SUBJID": subj}, decision_value={"subject": real},
                     note=f"Subject key not in DM: the site names the right subject ({real})")

    def _set_ae_start(self, r: Row, d: dt.date) -> None:
        r.truth["AESTDAT"] = (d.isoformat(), None)
        end = r.truth.get("AEENDAT")
        if end is not None and end[0] < d.isoformat():
            e = d + dt.timedelta(days=4)
            r.truth["AEENDAT"] = (e.isoformat(), None)
            r.cols["AEENDAT"] = dmy(e)

    def _long_terms(self) -> list[tuple[str, str]]:
        a = ("Intermittent throbbing headache on the right side of the head, starting in the late afternoon and "
             "lasting several hours, accompanied by sensitivity to light and noise, mild nausea without vomiting, "
             "and difficulty concentrating at work during the episodes")
        b = ("Itchy red raised rash first noticed on both forearms and later spreading to the upper chest and "
             "neck, worse after hot showers and at night, partly relieved by an over the counter cream, with no "
             "blistering, no fever and no new soaps or detergents used at home")
        a, b = (a + " " * 300)[:230].rstrip(), (b + " " * 300)[:230].rstrip()
        a = a.ljust(230, ".")
        b = b.ljust(230, ".")
        assert len(a) == 230 and len(b) == 230
        return [(a, "Intermittent right-sided headache with light and noise sensitivity and mild nausea"),
                (b, "Itchy red rash on forearms, upper chest and neck")]

    def cm(self) -> None:
        st = self.st
        rows = st.rows["CM"]
        # BP-03: Windows-1252 bytes in a source declared UTF-8 (the XPT cell is patched after writing)
        cp1252 = [("Parac#tamol", b"\xe9", "Paracétamol", "Paracetamol", "0xE9"),
                  ("M#toclopramide", b"\xe9", "Métoclopramide", "Metoclopramide", "0xE9"),
                  ("Co#trimoxazole", b"\x96", "Co–trimoxazole", "Co-trimoxazole", "0x96"),
                  ("Amoxicillin#clavulanate", b"\x96", "Amoxicillin–clavulanate", "Amoxicillin-clavulanate", "0x96")]
        for r, (placeholder, byte, odm_text, fixed, label) in zip(self.pick(rows, 4, "BP-03"), cp1252):
            r.cols["CMTRT"] = placeholder
            r.raw_patch = ("CMTRT", placeholder.encode("ascii"), placeholder.encode("ascii").replace(b"#", byte))
            r.odm_values = {"CMTRT": odm_text}
            r.truth["CMTRT"] = (fixed, None)
            self.add("BP-03", r, ["CMTRT"], "ENCODING_INVALID", "T5", "CORRECT", decision_value={"CMTRT": fixed},
                     source_values={"CMTRT": placeholder.replace("#", f"<{label}>")},
                     extra={"raw_bytes_hex": r.raw_patch[2].hex(), "byte": label,
                            "cp1252_reading": odm_text})
        # BP-04 (CM part): Unicode hyphens
        names = [("Co‐codamol", "Co-codamol", "U+2010"), ("Co‑amoxiclav", "Co-amoxiclav", "U+2011"),
                 ("Trimethoprim–sulfamethoxazole", "Trimethoprim-sulfamethoxazole", "U+2013"),
                 ("Co−careldopa", "Co-careldopa", "U+2212")]
        for r, (src, fixed, cp) in zip(self.pick(rows, 4, "BP-04/CM"), names):
            r.cols["CMTRT"] = src
            r.truth["CMTRT"] = (fixed, None)
            self.add("BP-04", r, ["CMTRT"], None, "T2", "RULEPACK ascii_hyphen", extra={"code_point": cp,
                                                                                    "replaced_by": "U+002D"})
        # BP-15 (CM part, control): unknown day and month
        for r in self.pick(rows, 8, "BP-15/CM", lambda r: r.cols["CMPRIOR"] == "Y"):
            r.cols["CMSTDAT"] = "UN UNK 2019"
            r.truth["CMSTDAT"] = ("2019-UN-UN", None)
            self.add("BP-15", r, ["CMSTDAT"], None, "T1", None, extra={"wire_value": "2019-UN-UN", "control": True})

    def sc(self) -> None:
        for r in self.st.rows["SC"]:
            self.add("BP-27", r, ["SCEDU", "SCHAND"], "NO_TARGET_ITEM", "T1",
                     "DESIGN_CHANGE DC-B_poor-02 new form SC APPROVED",
                     extra={"triage": "CLINICAL", "new_form": "SC"})


def choose_roles(seeds: Seeds) -> dict:
    """Subjects whose DM row carries a defect (sites 001 and 003 only; see module doc)."""
    from .study import subject_list

    pool = [s for site, s in subject_list() if site in ("001", "003") and s not in SPECIAL_SUBJECTS]
    s = seeds.stream("roles/DM")
    picked = s.sample(pool, 14)
    roles = {
        "sex_missing": picked[0],
        "march_consent": sorted(picked[1:3]),
        "race": sorted(picked[3:5]),
        "ethoth": {}, "r01": sorted(picked[11:14]),
    }
    from .study import ETHOTH_TEXTS

    for subj, text in zip(sorted(picked[5:11]), ETHOTH_TEXTS):
        roles["ethoth"][subj] = text
    return roles
