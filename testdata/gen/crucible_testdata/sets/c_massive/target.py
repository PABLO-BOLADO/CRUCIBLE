"""C_massive's mapping onto V_vault (the XP-301 template, docs/13 §11) and a small **oracle** of it.

One set of tables serves three uses:

1. ``template/mapping_template.json`` (shape of ``crucible.mapping_template.v1``, docs/13 §11.1);
2. the **item-value count** of the package B (``EXPECTED.json``): what the mapping sends, per row;
3. an independent conversion of source rows to vaultsim's template schema, used by the tests to load
   the rejected subjects into ``vaultsim`` (inject ``reject``) and check the 6 / 23 figures.

It is the generator's statement of the expected mapping, not CRUCIBLE's code (docs/25 §8.1).
"""

from __future__ import annotations

import datetime as dt
from decimal import ROUND_HALF_EVEN, Decimal

from ...exactnum import float_to_int
from ...paths import set_dir
from ...profiles import GENERIC_ODM_TECHNICAL
from ...provenance import Provenance, of_source
from ... import design as D
from . import model as M

LB_TO_KG = Decimal("0.45359237")

# --- enum tables (label or synonym as entered -> design code) ------------------------------------


def _codes_and_labels(codelist: str) -> dict:
    out = {}
    for name, _, _, entries in D.CODELISTS:
        if name == codelist:
            for code, label, _sv in entries:
                out[code] = code
                out[label] = code
    return out


ENUMS = {
    "sex_to_code": _codes_and_labels("SEX"),
    "race_to_code": _codes_and_labels("RACE"),
    "ethnic_to_code": _codes_and_labels("ETHNIC"),
    "aesev_to_code": _codes_and_labels("AESEV"),
    "checkbox_yn": {"Y": "true", "N": "false"},
    "lb_unit_to_code": {
        **{e[1]: e[0] for e in D.LBUNIT_ENTRIES},
        **{syn: code for code, syn in M.LB_UNIT_SYNONYM.items()},
    },
    "cm_dose_unit_to_code": {e[1]: e[0] for e in D.CMDOSU_ENTRIES},
    "cm_frequency_to_code": {e[0]: D.freq_code(e[0]) for e in D.FREQ_PILOT_VALUES},
    "route_to_code": {e[1]: e[0] for e in D.ROUTE_ENTRIES},
    "vs_unit_to_code": {
        "mmHg": "MMHG",
        "beats/min": "BPM",
        "C": "C",
        "F": "F",
        "kg": "KG",
        "cm": "CM",
    },
    "visit_to_event": {v: k for k, v in M.VISIT_TEXT.items()},
}

# (source dataset, source columns, target item, ops) — the template entries
VS_RESULTS = [
    ("SYSBP", "VSORRES_SYSBP"),
    ("DIABP", "VSORRES_DIABP"),
    ("PULSE", "VSORRES_PULSE"),
    ("TEMP", "VSORRES_TEMP"),
    ("WEIGHT", "VSORRES_WEIGHT"),
    ("HEIGHT", "VSORRES_HEIGHT"),
]
DM_ITEMS_BASE = [
    "RFICDAT",
    "BRTHDAT",
    "AGEU",
    "SEX",
    "RACE",
    "ETHNIC",
    "COUNTRY",
    "ARMCD",
]  # AGE: NO_INFORMATION
DM_ITEMS = DM_ITEMS_BASE + [
    "ETHOTH"
]  # ETHOTH carried after design change DC-C-01 (H-249)
AGE_FUNCTION = (
    "age in completed years at the SCR event date (SV.SVSTDAT) from DM.BRTHDAT"
)
AE_ITEMS = [
    "AESPID",
    "AETERM",
    "AESTDAT",
    "AEENDAT",
    "AEONGO",
    "AESEV",
    "AESER",
    "AEREL",
    "AEACN",
    "AEOUT",
]
CM_ITEMS = [
    "CMTRT",
    "CMINDC",
    "CMDOSE",
    "CMDOSU",
    "CMDOSFRQ",
    "CMROUTE",
    "CMSTDAT",
    "CMENDAT",
    "CMONGO",
]
LBLOC_ITEMS = [
    "LBDAT",
    "LBTESTCD",
    "LBORRES",
    "LBORRESU",
    "LBORNRLO",
    "LBORNRHI",
    "LBNRIND",
]


UNIT_CODELIST = {
    "SYSBP": "UNIT_BP",
    "DIABP": "UNIT_BP",
    "PULSE": "UNIT_PULSE",
    "TEMP": "UNIT_TEMP",
    "WEIGHT": "UNIT_WEIGHT",
    "HEIGHT": "UNIT_HEIGHT",
}
CODELIST_OF = {
    ("DM", "SEX"): "sex_to_code",
    ("DM", "RACE"): "race_to_code",
    ("DM", "ETHNIC"): "ethnic_to_code",
    ("AE", "AESEV"): "aesev_to_code",
    ("AE", "AEONGO"): "checkbox_yn",
    ("CM", "CMONGO"): "checkbox_yn",
    ("CM", "CMDOSU"): "cm_dose_unit_to_code",
    ("CM", "CMDOSFRQ"): "cm_frequency_to_code",
    ("CM", "CMROUTE"): "route_to_code",
    ("LB", "LBORRESU"): "lb_unit_to_code",
    ("LBLOC", "LBORRESU"): "lb_unit_to_code",
}


def _src(ds, *cols):
    return [f"{ds}.{c}" for c in cols]


def template() -> dict:
    """``template/mapping_template.json`` in the shape of ``crucible.mapping_template.v1`` (docs/20 §11.3,
    docs/13 §11.1): ``structure`` per (source dataset, form) pair, ``items`` per source column, ``unions``,
    ``codelist_maps`` + ``enums``, ``approved_exclusions`` (hints re-proved per study, H-249) and
    ``design_additions_seen``. It is the generic_odm/cdash-core template as XP-301 pins it: it does **not**
    carry ``DM.ETHNIC_OTHER_TEXT`` (no item in the base design; the study's design change ``DC-C-01`` adds it,
    see ``study_entries``)."""
    date_crf = [
        {"op": "trim"},
        {"op": "parse_date", "rules": ["date-dmon-y-un"], "partial": "un"},
    ]
    trim = [{"op": "trim"}]

    # Structural key (docs/21 §0.6, H-225, H-257). Sequences are never copied from the legacy repeat keys
    # (EVENTSEQ, FORMSEQ, IGSEQ: RAW_FLOAT in the XPT): a non-repeating level gets 1 (rule 2); a repeating
    # one is numbered 1..n by ``assign_sequence`` after sorting its partition by ``order_by``, then
    # ``design_order``, then the natural key of A, then ``union_tag`` (rule 3). The legacy keys stay in the
    # RAW shadow and the audit-archive join key only (rule 4, docs/02 §B.11).
    rule3 = ["order_by", "design_order", "natural_key", "union_tag"]

    def legacy(ds, *cols):
        return {
            "columns": _src(ds, *cols),
            "kept_in": ["raw_shadow", "audit_archive_join_key"],
            "copied_as_sequence": False,
        }

    def key(
        ds,
        event=None,
        form=None,
        sequences=(),
        legacy_cols=("EVENTSEQ", "FORMSEQ", "IGSEQ"),
    ):
        k = {
            "site": {"source": _src(ds, "SITEID"), "ops": trim},
            "subject": {"source": _src(ds, "SUBJID"), "ops": trim},
        }
        ev = event or {"source": _src(ds, "EVENTOID"), "ops": trim}
        k["event_group"] = ev
        k["event"] = ev
        if form:
            k["form"], k["item_group"] = form, form
        k["sequences"] = [
            {"derivation": "assign_sequence", **q, "tie_break": rule3}
            for q in sequences
        ]
        k["non_repeating_levels"] = "sequence 1 (docs/21 §0.6 rule 2)"
        if legacy_cols:
            k["legacy_repeat_key"] = legacy(ds, *legacy_cols)
        return k

    logs = {"constant": "LOGS"}
    visit = {
        "source": _src("LB", "VISIT"),
        "ops": [{"op": "trim"}, {"op": "map_enum", "table": "visit_to_event"}],
    }
    # one partition for both union members: (site, subject, event_group, event_group_seq, event, LB, 1)
    lb_seq = {
        "level": "item_group",
        "order_by": ["LBDAT"],
        "design_order": "LBTESTCD",
        "order_by_inputs": {"LB": "LB.LBDTM→LBDAT", "LBLOC": "LBLOC.LBDAT"},
        "partition_shared_by": ["LB", "LBLOC"],
    }
    structure = {
        "DM→DM": key("DM", form="DM"),
        "SV→event": {
            **key("SV", legacy_cols=("EVENTSEQ",)),
            "event_date": {"source": _src("SV", "SVSTDAT"), "ops": date_crf},
            "did_not_occur": "declared by the plan for every scheduled event with no SV row "
            "(docs/04 §2.17.3); reason DISC after the subject's last visit, else MISSED",
        },
        "VS→VS": key(
            "VS",
            form="VS",
            sequences=[{"level": "item_group", "order_by": ["VS.IGSEQ"]}],
        ),
        "LB→LB": {
            **key("LB", event=visit, form="LB", sequences=[lb_seq], legacy_cols=()),
            "natural_key": _src("LB", "SUBJID", "VISIT", "LBTESTCD"),
            "union_tag": "LB",
        },
        "LBLOC→LB": {
            **key(
                "LBLOC",
                form="LB",
                sequences=[lb_seq],
                legacy_cols=("EVENTSEQ", "FORMSEQ"),
            ),
            "natural_key": _src("LBLOC", "RECORDID"),
            "union_tag": "LBLOC",
        },
        "AE→AE": {
            **key(
                "AE",
                event=logs,
                form="AE",
                sequences=[{"level": "form", "order_by": ["AE.FORMSEQ"]}],
                legacy_cols=("FORMSEQ", "IGSEQ"),
            ),
            "natural_key": _src("AE", "SUBJID", "FORMSEQ"),
        },
        "CM→CM": {
            **key(
                "CM",
                event=logs,
                form="CM",
                sequences=[{"level": "form", "order_by": ["CM.FORMSEQ"]}],
                legacy_cols=("FORMSEQ", "IGSEQ"),
            ),
            "natural_key": _src("CM", "SUBJID", "FORMSEQ"),
        },
        "LOGS event": {
            "when": "the subject has a row in AE or CM",
            "event_group": logs,
            "event": logs,
            "non_repeating_levels": "sequence 1 (docs/21 §0.6 rule 2)",
            "event_date": None,
        },
    }
    items = []

    def item(ds, col, form, it, ops, cols=None, unit=None):
        e = {
            "entry": f"{ds}.{col}",
            "source": (
                {"dataset": ds, "column": col}
                if cols is None
                else {"dataset": ds, "columns": cols}
            ),
            "target": {"form": form, "item_group": form, "item": it},
            "ops": ops,
        }
        e["source"]["match"] = sorted({col, it})
        if unit:
            e["unit"] = unit
        items.append(e)

    for it in DM_ITEMS_BASE:
        tbl = CODELIST_OF.get(("DM", it))
        ops = (
            date_crf
            if it in ("RFICDAT", "BRTHDAT")
            else (
                [
                    {"op": "trim"},
                    {"op": "map_enum", "table": tbl, "on_missing": "error"},
                ]
                if tbl
                else trim
            )
        )
        item("DM", it, "DM", it, ops)
    item("VS", "VSPERF", "VS", "VSPERF", trim)
    for col, it in VS_RESULTS:
        # VS item columns are char (RAW_TEXT, docs/25 §6.2): text -> decimal at the design item's precision
        # (docs/21 §3, docs/23 §4.1); nothing is rounded, so no rounding is declared.
        ops = [
            {"op": "trim"},
            {
                "op": "cast",
                "to": "decimal",
                "scale": int(D.item_def("VS", it).precision),
                "decimal_sep": ".",
                "group_sep": "none",
            },
        ]
        if col == "WEIGHT":
            ops.append(
                {
                    "op": "normalize_unit",
                    "units": "units.toml",
                    "analyte": "body_weight",
                    "from": "lb",
                    "to": "kg",
                    "factor": "0.45359237",
                    "scale": 1,
                    "rounding": "HALF_EVEN",
                    "when_unit": "LB",
                    "policy": "P-024 (amendment amd_1)",
                }
            )
        item(
            "VS",
            col,
            "VS",
            it,
            ops,
            cols=[col, col + "U"],
            unit={
                "source": _src("VS", col + "U"),
                "ops": [{"op": "trim"}, {"op": "map_enum", "table": "vs_unit_to_code"}],
                "unit_codelist": UNIT_CODELIST[col],
            },
        )
    lb_common = [
        ("LBTESTCD", trim),
        ("LBORRES", [{"op": "null_map", "sentinels": "sentinels.toml"}]),
        (
            "LBORRESU",
            [
                {"op": "trim"},
                {"op": "map_enum", "table": "lb_unit_to_code", "on_missing": "error"},
            ],
        ),
        ("LBORNRLO", trim),
        ("LBORNRHI", trim),
        ("LBNRIND", trim),
    ]
    # one SAS date-time feeds the Date item and the Time item: parse_timestamp, then cast to date / to time
    # (docs/21 §3, H-257). Every LBDTM is a whole minute, so no ``seconds`` is declared (default: error).
    sas = {"op": "parse_timestamp", "rules": ["sas_datetime_1960"]}
    item("LB", "LBDTM", "LB", "LBDAT", [sas, {"op": "cast", "to": "date"}])
    items[-1]["entry"] = "LB.LBDTM→LBDAT"
    item(
        "LB",
        "LBDTM",
        "LB",
        "LBTIM",
        [sas, {"op": "cast", "to": "time", "format": "HH:mm"}],
    )
    items[-1]["entry"] = "LB.LBDTM→LBTIM"
    for c, ops in lb_common:
        item("LB", c, "LB", c, ops)
    item(
        "LBLOC",
        "LBDAT",
        "LB",
        "LBDAT",
        [
            {"op": "trim"},
            {
                "op": "parse_date",
                "rules": ["date-iso", "date-dmy"],
                "policy": "per_site (P-017)",
            },
        ],
    )
    for c, ops in lb_common:
        item("LBLOC", c, "LB", c, ops)
    for it in AE_ITEMS:
        tbl = CODELIST_OF.get(("AE", it))
        ops = (
            [{"op": "cast", "to": "text", "hyphens": "to_hyphen_minus"}]
            if it == "AETERM"
            else (
                date_crf
                if it in ("AESTDAT", "AEENDAT")
                else (
                    [
                        {"op": "trim"},
                        {"op": "map_enum", "table": tbl, "on_missing": "error"},
                    ]
                    if tbl
                    else trim
                )
            )
        )
        item("AE", it, "AE", it, ops)
    for it in CM_ITEMS:
        tbl = CODELIST_OF.get(("CM", it))
        ops = (
            [{"op": "cast", "to": "text", "hyphens": "to_hyphen_minus"}]
            if it == "CMTRT"
            else (
                date_crf
                if it in ("CMSTDAT", "CMENDAT")
                else (
                    [
                        {"op": "trim"},
                        {"op": "map_enum", "table": tbl, "on_missing": "error"},
                    ]
                    if tbl
                    else trim
                )
            )
        )
        item("CM", it, "CM", it, ops)
    constants = [
        {
            "entry": "LB.LBSRC",
            "source": {"constant": True},
            "target": {"form": "LB", "item_group": "LB", "item": "LBSRC"},
            "union_tag": "LB",
            "ops": [{"op": "constant", "value": {"kind": "text", "v": "CENTRAL"}}],
        },
        {
            "entry": "LBLOC.LBSRC",
            "source": {"constant": True},
            "target": {"form": "LB", "item_group": "LB", "item": "LBSRC"},
            "union_tag": "LBLOC",
            "ops": [{"op": "constant", "value": {"kind": "text", "v": "LOCAL"}}],
        },
    ]
    return {
        "schema": "crucible.mapping_template.v1",
        "template": "generic_odm/cdash-core",
        "version": 3,
        "predecessor": None,
        "source_profile": "generic_odm",
        "form_set": ["DM", "VS", "LB", "AE", "CM", "EX", "MH", "DS"],
        "rulepack_seed": "C_massive/rulepack (manifest.json)",
        "note": "Test-set statement of the expected XP-301 mapping (docs/25 §6.1), in the shape of "
        "crucible.mapping_template.v1 (docs/20 §11.3).",
        "structure": structure,
        "study_bindings": ["visit_to_event"],
        "items": items + constants,
        "unions": [
            {
                "form": "LB",
                "sources": ["LB", "LBLOC"],
                "union_tag": {"LB": "LB", "LBLOC": "LBLOC"},
            }
        ],
        "codelist_maps": [
            {
                "item": f"{'LB' if ds == 'LBLOC' else ds}.{c}",
                "source": f"{ds}.{c}",
                "table": t,
            }
            for (ds, c), t in sorted(CODELIST_OF.items())
        ],
        "enums": {k: dict(sorted(v.items())) for k, v in sorted(ENUMS.items())},
        "approved_exclusions": [
            {
                "source": {"dataset": "DM", "column": "AGE"},
                "reason_code": "INTENTIONAL_DROP",
                "triage": "REDUNDANT",
                "function": AGE_FUNCTION,
                "loss_register_text": "Legacy age is a function of the birth date and the Screening date; Vault sets "
                "AGE by rule R01.",
            },
        ],
        "design_additions_seen": [],
        "study_entries": [
            {
                "entry": "DM.ETHOTH",
                "requires_design_change": "DC-C-01",
                "source": {
                    "dataset": "DM",
                    "column": "ETHOTH",
                    "item_oid": "ETHNIC_OTHER_TEXT",
                },
                "target": {"form": "DM", "item_group": "DM", "item": "ETHOTH"},
                "ops": trim,
                "note": "study-level entry bound at GATE 2 after DC-C-01 is applied (casebook version 2); not part "
                "of the template, which never adds items (H-226, H-249)",
            }
        ],
        "evidence": [],
    }


# --- conversions (oracle) -------------------------------------------------------------------------
_MON = {m: i for i, m in enumerate(M.MON) if m}


def crf_date_to_iso(v: str) -> str | None:
    if not v:
        return None
    d, mon, y = v.split(" ")
    if d == "UN":
        return f"{y}-UN-UN" if mon == "UNK" else f"{y}-{_MON[mon]:02d}-UN"
    return f"{y}-{_MON[mon]:02d}-{int(d):02d}"


def lbloc_date_to_iso(v: str) -> str:
    return M.lbloc_date_iso(v)  # per-site policy: dmy (P-017), ISO at one site


def sas_to_date_time(x: float) -> tuple[str, str]:
    """SAS datetime (RAW_FLOAT, whole seconds) -> date and HH:MM; a fraction is an error (docs/21 §0.5.1), and
    so are non-zero seconds, since the template declares no ``seconds: truncate`` (docs/21 §3, H-257)."""
    t = M.SAS_EPOCH + dt.timedelta(seconds=float_to_int(x))
    if t.second:
        raise ValueError(
            f"cast to time: non-zero seconds in {t.isoformat()} (OUT_OF_RANGE)"
        )
    return t.date().isoformat(), t.strftime("%H:%M")


def ascii_hyphen(v: str) -> str:
    for h in M.UNICODE_HYPHENS:
        v = v.replace(h, "-")
    return v


def lb_to_kg(v: str) -> str:
    return str(
        (Decimal(v) * LB_TO_KG).quantize(Decimal("0.1"), rounding=ROUND_HALF_EVEN)
    )


def nonempty(v) -> bool:
    return v is not None and v != ""


# --- item values in B, per source row ------------------------------------------------------------
def values_dm(r: dict) -> int:
    return sum(1 for c in DM_ITEMS if nonempty(r[c]))


def values_vs(r: dict) -> int:
    return (1 if nonempty(r["VSPERF"]) else 0) + sum(
        1 for c, _ in VS_RESULTS if nonempty(r[c])
    )


def values_lb(row: list) -> int:
    # LBSRC (constant) + LBDAT + LBTIM (from LBDTM) + LBTESTCD + LBORRES + LBORRESU + LBORNRLO + LBORNRHI + LBNRIND
    res = row[6]
    n = 3 + 1  # LBSRC, LBDAT, LBTIM, LBTESTCD
    n += 1 if nonempty(res) and res not in M.SENTINELS else 0
    n += sum(1 for v in (row[7], row[8], row[9], row[10]) if nonempty(v))
    return n


def values_lbloc(r: dict) -> int:
    n = 1  # LBSRC
    for c in LBLOC_ITEMS:
        v = r[c]
        if c == "LBORRES" and v in M.SENTINELS:
            continue
        n += 1 if nonempty(v) else 0
    return n


def values_ae(r: dict) -> int:
    return sum(1 for c in AE_ITEMS if nonempty(r[c]))


def values_cm(r: dict) -> int:
    return sum(1 for c in CM_ITEMS if nonempty(r[c]))


VALUES = {
    "DM": values_dm,
    "VS": values_vs,
    "LBLOC": values_lbloc,
    "AE": values_ae,
    "CM": values_cm,
}


# --- vaultsim package rows (template schema crucible-vaultsim-template/1) ----------------------------
def _key(site, subj, ev, form, fseq=1, igseq=1, eg_seq=1):
    return {
        "site": site,
        "subject": subj,
        "event_group": ev,
        "event_group_seq": str(eg_seq),
        "event": ev,
        "form": form,
        "form_seq": str(fseq),
        "item_group": form,
        "item_group_seq": str(igseq),
    }


def package_rows(
    plan,
    seeds,
    subjects,
    uns: list | None = None,
    only: set | None = None,
    prov: Provenance | None = None,
) -> dict:
    """Ideal package B for the given subjects: ``{"events": [...], "forms": {FORM: [...]}}`` in vaultsim's
    template schema (casebook version 2: ``DM.ETHOTH`` exists), after the scripted decisions: 2 orphans
    ``CORRECT`` into their scheduled event, 35 placed by ``assign_unscheduled`` into ``UNS`` (P-026), AGE
    not sent (``NO_INFORMATION``, set by rule R01). ``only``: the forms to build (default all; events always). ``prov``: the
    provenance of the source package (default: the committed ``C_massive/source``)."""
    want = (lambda f: True) if only is None else (lambda f: f in only)
    events, forms = [], {"DM": [], "VS": [], "LB": [], "AE": [], "CM": []}
    prov = prov or of_source(set_dir("C_massive") / "source")
    pair_of = {(si, ev): i for i, (si, ev, _) in enumerate(plan.pairs)}
    if uns is None:
        uns = M.uns_instances(plan)
    uns_of: dict = {}
    for u in uns:
        uns_of.setdefault(u["subject_idx"], []).append(u)
    for s in subjects:
        visit_record = {r["EVENTOID"]: r["RECORDID"] for r in s.rows["SV"]}
        # The tested rule of `DNO_EVENTS` (template, `docs/04` §2.17.3): the reason is DISC after the
        # subject's last visit, else MISSED; the last visit is the last scheduled event that occurred.
        # It is read from the visits the subject has, as the migration does: the generator's dropout
        # draw is not something the source data carries (a sporadic miss at the tail of the schedule is
        # not a discontinuation, and `adjust_events` moves occurrences to hit the exact total).
        occurred_index = [i for i, ev in enumerate(M.SCHEDULED) if ev in s.occurred]
        last_occurred = max(occurred_index) if occurred_index else None
        for i, ev in enumerate(M.SCHEDULED):
            if ev in s.occurred:
                events.append(
                    {
                        **{
                            k: v
                            for k, v in _key(s.site, s.sid, ev, "x").items()
                            if k
                            in (
                                "site",
                                "subject",
                                "event_group",
                                "event_group_seq",
                                "event",
                            )
                        },
                        "event_date": s.occurred[ev].isoformat(),
                        "did_not_occur": "false",
                        **prov.row(visit_record[ev]),
                    }
                )
            else:
                after = last_occurred is not None and i > last_occurred
                events.append(
                    {
                        "site": s.site,
                        "subject": s.sid,
                        "event_group": ev,
                        "event_group_seq": "1",
                        "event": ev,
                        "did_not_occur": "true",
                        "dno_reason": "DISC" if after else "MISSED",
                        **prov.derived(),
                    }
                )
        for u in uns_of.get(s.idx, []):
            events.append(
                {
                    "site": s.site,
                    "subject": s.sid,
                    "event_group": u["event_group"],
                    "event_group_seq": str(u["event_group_seq"]),
                    "event": u["event"],
                    "event_date": u["event_date"],
                    "did_not_occur": "false",
                    **prov.earliest([r["RECORDID"] for r in u["rows"]]),
                }
            )
        if s.rows["AE"] or s.rows["CM"]:
            events.append(
                {
                    "site": s.site,
                    "subject": s.sid,
                    "event_group": "LOGS",
                    "event_group_seq": "1",
                    "event": "LOGS",
                    "did_not_occur": "false",
                    **prov.derived(),
                }
            )
        r = s.rows["DM"][0]
        if want("DM"):
            forms["DM"].append(
                {
                    **_key(s.site, s.sid, "SCR", "DM"),
                    "RFICDAT": crf_date_to_iso(r["RFICDAT"]),
                    "BRTHDAT": crf_date_to_iso(r["BRTHDAT"]),
                    "AGEU": r["AGEU"],
                    "SEX": ENUMS["sex_to_code"][r["SEX"]],
                    "RACE": ENUMS["race_to_code"][r["RACE"]],
                    "ETHNIC": r["ETHNIC"],
                    "ETHOTH": r["ETHOTH"] or None,
                    "COUNTRY": r["COUNTRY"],
                    "ARMCD": r["ARMCD"],
                    **prov.row(r["RECORDID"]),
                }
            )
        for r in s.rows["VS"] if want("VS") else []:
            row = {**_key(s.site, s.sid, r["EVENTOID"], "VS"), "VSPERF": r["VSPERF"]}
            for col, item in VS_RESULTS:
                v, u = r[col], r[col + "U"]
                if u == "LB":
                    v, u = lb_to_kg(v), "kg"
                row[item], row[item + "__UNIT"] = v, ENUMS["vs_unit_to_code"][u]
            forms["VS"].append({**row, **prov.row(r["RECORDID"])})
        local = lbloc_by_event(s)
        for ev in s.events_in_order if want("LB") else []:
            pi = pair_of[(s.idx, ev)]
            rows = M.lb_pair_rows(seeds, plan, pi)
            dates = {sas_to_date_time(lr[4])[0] for lr in rows}
            assert dates == {plan.pairs[pi][2].isoformat()}, (s.sid, ev, dates)
            cseq, lseq = M.lb_item_group_seqs(s.sid, ev, dates.pop(), local.get(ev, []))
            for lr in rows:
                d, t = sas_to_date_time(lr[4])
                res = None if lr[6] in M.SENTINELS else lr[6]
                forms["LB"].append(
                    {
                        **_key(s.site, s.sid, ev, "LB", igseq=cseq[lr[5]]),
                        "LBSRC": "CENTRAL",
                        "LBDAT": d,
                        "LBTIM": t,
                        "LBTESTCD": lr[5],
                        "LBORRES": res,
                        "LBORRESU": ENUMS["lb_unit_to_code"][lr[7]],
                        "LBORNRLO": lr[8],
                        "LBORNRHI": lr[9],
                        "LBNRIND": lr[10] or None,
                        **prov.row(None, lr[11]),
                    }
                )
            for r in local.get(ev, []):
                forms["LB"].append(
                    {
                        **_key(s.site, s.sid, ev, "LB", igseq=lseq[r["RECORDID"]]),
                        **lbloc_values(r),
                        **prov.row(r["RECORDID"]),
                    }
                )
        for u in uns_of.get(s.idx, []) if want("LB") else []:
            for j, r in enumerate(u["rows"], start=1):
                forms["LB"].append(
                    {
                        **_key(
                            s.site,
                            s.sid,
                            u["event"],
                            "LB",
                            igseq=j,
                            eg_seq=u["event_group_seq"],
                        ),
                        **lbloc_values(r),
                        **prov.row(r["RECORDID"]),
                    }
                )
        fseq_ae = log_form_seqs(s.rows["AE"])
        for r in s.rows["AE"] if want("AE") else []:
            forms["AE"].append(
                {
                    **_key(s.site, s.sid, "LOGS", "AE", fseq=fseq_ae[r["RECORDID"]]),
                    "AESPID": r["AESPID"],
                    "AETERM": ascii_hyphen(r["AETERM"]),
                    "AESTDAT": crf_date_to_iso(r["AESTDAT"]),
                    "AEENDAT": crf_date_to_iso(r["AEENDAT"]),
                    "AEONGO": ENUMS["checkbox_yn"][r["AEONGO"]],
                    "AESEV": ENUMS["aesev_to_code"][r["AESEV"]],
                    "AESER": r["AESER"],
                    "AEREL": r["AEREL"],
                    "AEACN": r["AEACN"],
                    "AEOUT": r["AEOUT"],
                    **prov.row(r["RECORDID"]),
                }
            )
        fseq_cm = log_form_seqs(s.rows["CM"])
        for r in s.rows["CM"] if want("CM") else []:
            forms["CM"].append(
                {
                    **_key(s.site, s.sid, "LOGS", "CM", fseq=fseq_cm[r["RECORDID"]]),
                    "CMTRT": ascii_hyphen(r["CMTRT"]),
                    "CMINDC": r["CMINDC"],
                    "CMDOSE": r["CMDOSE"],
                    "CMDOSU": ENUMS["cm_dose_unit_to_code"][r["CMDOSU"]],
                    "CMDOSFRQ": ENUMS["cm_frequency_to_code"][r["CMDOSFRQ"]],
                    "CMROUTE": ENUMS["route_to_code"][r["CMROUTE"]],
                    "CMSTDAT": crf_date_to_iso(r["CMSTDAT"]),
                    "CMENDAT": crf_date_to_iso(r["CMENDAT"]),
                    "CMONGO": ENUMS["checkbox_yn"][r["CMONGO"]],
                    **prov.row(r["RECORDID"]),
                }
            )
    return {"events": events, "forms": forms}


def lbloc_by_event(s) -> dict:
    """LBLOC rows of one subject per scheduled event they are placed in: their own event, or the event of
    the signed ``CORRECT`` (2 orphans); the 35 rows placed in ``UNS`` by ``assign_unscheduled`` are left out."""
    local: dict = {}
    for r in s.rows["LBLOC"]:
        ev = r["EVENTOID"]
        if "_orphan" in r:
            if r["_decision"] != "CORRECT":
                continue  # placed in UNS
            ev = r["_correct_event"]
        local.setdefault(ev, []).append(r)
    return local


def lb_placements(plan, uns: list | None = None) -> dict:
    """``RECORDID`` of every LBLOC row -> (event_group_seq, event, item_group_seq) of its LB item group in
    package B (docs/21 §0.6 rule 3, shared partition with the central-lab rows of the same event)."""
    out = {}
    for s in plan.subjects:
        local = lbloc_by_event(s)
        for ev, rows in local.items():
            central = s.occurred[ev].isoformat() if ev in s.occurred else None
            _, lseq = M.lb_item_group_seqs(s.sid, ev, central, rows)
            out.update({rid: (1, ev, n) for rid, n in lseq.items()})
    for u in M.uns_instances(plan) if uns is None else uns:
        for j, r in enumerate(u["rows"], start=1):
            out[r["RECORDID"]] = (u["event_group_seq"], u["event"], j)
    return out


def central_seq(s, ev: str, test: str) -> int:
    """``item_group_seq`` of the central-lab ``test`` item group of (subject, occurred event)."""
    cseq, _ = M.lb_item_group_seqs(
        s.sid, ev, s.occurred[ev].isoformat(), lbloc_by_event(s).get(ev, [])
    )
    return cseq[test]


def log_form_seqs(rows: list[dict]) -> dict:
    """``form_seq`` of a subject's log rows (AE or CM): ``assign_sequence`` with ``order_by = [FORMSEQ]``
    (the legacy repeat key as an ordering input, exact binary64 value, docs/21 §0.6 rule 3), numbered 1..n.
    The legacy keys are unique per subject, so the order is total before the tie-breaks."""
    keys = [r["FORMSEQ"] for r in rows]
    assert len(set(keys)) == len(keys)
    return {
        r["RECORDID"]: n
        for n, r in enumerate(sorted(rows, key=lambda r: float(r["FORMSEQ"])), start=1)
    }


def lbloc_values(r: dict) -> dict:
    res = None if r["LBORRES"] in M.SENTINELS else r["LBORRES"]
    return {
        "LBSRC": "LOCAL",
        "LBDAT": lbloc_date_to_iso(r["LBDAT"]),
        "LBTESTCD": r["LBTESTCD"],
        "LBORRES": res,
        "LBORRESU": ENUMS["lb_unit_to_code"][r["LBORRESU"]],
        "LBORNRLO": r["LBORNRLO"],
        "LBORNRHI": r["LBORNRHI"],
        "LBNRIND": r["LBNRIND"] or None,
    }


def held_item_groups(plan, package: dict) -> list[dict]:
    """Apply the plan's declared dependency (docs/23 §2.3) to package rows: post-Baseline LB item groups
    with LBTESTCD = CREAT of a subject whose Baseline VS form is rejected."""
    rejected = {(s.site, s.sid) for s, _ in plan.rejected}
    post_bl = set(M.POST_BL)
    return [
        r
        for r in package["forms"]["LB"]
        if (r["site"], r["subject"]) in rejected
        and r["event"] in post_bl
        and r["LBTESTCD"] == "CREAT"
    ]


# --- source outcomes (H-249): every source column ends in exactly one outcome -------------------------
# Structural columns the template's ``structure`` reads (site, subject, event, the ``order_by`` inputs of
# ``assign_sequence`` and the legacy repeat keys it keeps in the RAW shadow and the archive join key, never
# copied as sequences: docs/21 §0.6 rule 4). A column the structure reads is MAPPED (via structure); every
# other column that no item entry maps is triaged.
STRUCTURE_READS = {
    "DM": {"SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMSEQ", "IGSEQ"},
    "SV": {"SITEID", "SUBJID", "EVENTOID", "EVENTSEQ"},
    "VS": {"SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMSEQ", "IGSEQ"},
    "LB": {"SITEID", "SUBJID", "VISIT"},
    "LBLOC": {"SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMSEQ"},
    "AE": {"SITEID", "SUBJID", "FORMSEQ", "IGSEQ"},
    "CM": {"SITEID", "SUBJID", "FORMSEQ", "IGSEQ"},
}
# generic_odm source profile, closed list of technical columns (docs/23 §3.5), shared by every set:
# carried by the archive, the provenance fields (source_id) and the join-key index, never as an item
TECHNICAL_LIST = GENERIC_ODM_TECHNICAL


def item_columns_of(ds: str) -> dict:
    """source column -> target (item, or 'unit of <item>') for the item entries of the template, plus the
    study entry DM.ETHOTH (after DC-C-01)."""
    if ds == "DM":
        return {**{c: f"DM.{c}" for c in DM_ITEMS_BASE}}
    if ds == "SV":
        return {"SVSTDAT": "event.event_date"}
    if ds == "VS":
        out = {"VSPERF": "VS.VSPERF"}
        for col, it in VS_RESULTS:
            out[col] = f"VS.{it}"
            out[col + "U"] = f"VS.{it} (unit)"
        return out
    if ds == "LB":
        return {
            "LBDTM": "LB.LBDAT + LB.LBTIM",
            **{
                c: f"LB.{c}"
                for c in (
                    "LBTESTCD",
                    "LBORRES",
                    "LBORRESU",
                    "LBORNRLO",
                    "LBORNRHI",
                    "LBNRIND",
                )
            },
        }
    if ds == "LBLOC":
        return {c: f"LB.{c}" for c in LBLOC_ITEMS}
    if ds == "AE":
        return {c: f"AE.{c}" for c in AE_ITEMS}
    if ds == "CM":
        return {c: f"CM.{c}" for c in CM_ITEMS}
    raise KeyError(ds)


def _empty(v) -> bool:
    return v is None or (isinstance(v, str) and v.strip() == "")


def column_outcomes(plan, lb_studyid_counter_examples: int = 0) -> list[dict]:
    """Outcome of every source column (docs/23 §3.3-§3.5), with the proof of each NO_INFORMATION class
    computed on 100 % of the rows (counter-examples must be 0). ``LB`` (not held in memory) is proven by
    the writer's stream (``lb_studyid_counter_examples``)."""
    out = []
    datasets = [("DM", M.STRUCT + [(c, l, "char") for c, l in M.ITEMS["DM"]])]
    datasets += [
        (ds, M.STRUCT + [(c, l, "char") for c, l in M.ITEMS[ds]]) for ds in ("SV", "VS")
    ]
    datasets += [("LB", M.LB_COLUMNS)]
    datasets += [
        (ds, M.STRUCT + [(c, l, "char") for c, l in M.ITEMS[ds]])
        for ds in ("LBLOC", "AE", "CM")
    ]
    scr = {s.sid: s.occurred["SCR"] for s in plan.subjects}
    for ds, cols in datasets:
        rows = None if ds == "LB" else plan.rows[ds]
        n = M.ROWS[ds]
        mapped = item_columns_of(ds)
        for col, label, _ in cols:
            rec = {"dataset": ds, "column": col, "label": label}
            if col in mapped:
                rec.update(
                    outcome="MAPPED",
                    via="unit" if mapped[col].endswith("(unit)") else "item",
                    target=mapped[col],
                )
            elif col in STRUCTURE_READS[ds]:
                rec.update(outcome="MAPPED", via="structure", target="structural key")
            elif ds == "DM" and col == "ETHOTH":
                ne = sum(1 for r in rows if not _empty(r["ETHOTH"]))
                rec.update(
                    outcome="NEW_ITEM",
                    triage="CLINICAL",
                    via="design_change",
                    target="DM.ETHOTH",
                    design_change="DC-C-01",
                    item_oid=M.ODM_ITEM_OID["ETHOTH"],
                    checks={"EMPTY": False, "REDUNDANT": False, "TECHNICAL": False},
                    non_empty=ne,
                    rows_checked=n,
                    carried_after="casebook version 2 (standalone)",
                )
            elif rows is not None and all(_empty(r[col]) for r in rows):
                rec.update(
                    outcome="NO_INFORMATION",
                    triage="EMPTY",
                    proof={
                        "kind": "all_empty",
                        "rows_checked": n,
                        "counter_examples": 0,
                    },
                )
            elif col == "STUDYID":
                bad = (
                    lb_studyid_counter_examples
                    if rows is None
                    else sum(1 for r in rows if r[col] != M.STUDYID)
                )
                assert bad == 0, (ds, col, bad)
                rec.update(
                    outcome="NO_INFORMATION",
                    triage="REDUNDANT",
                    proof={
                        "kind": "function",
                        "function": f"constant '{M.STUDYID}' (the study of the "
                        "project and of the vault)",
                        "rows_checked": n,
                        "counter_examples": bad,
                    },
                )
            elif (
                col in ("FORMOID", "IGOID", "FORMSEQ", "IGSEQ")
                and ds != "LBLOC"
                or (ds == "LBLOC" and col in ("FORMOID", "IGOID"))
            ):
                vals = {r[col] for r in rows}
                assert len(vals) == 1, (ds, col, vals)
                v = next(iter(vals))
                why = {
                    "FORMOID": "the legacy form OID of the pair",
                    "IGOID": "the legacy item group OID of the pair",
                    "FORMSEQ": "the legacy form repeat key",
                    "IGSEQ": "the legacy item group repeat key",
                }
                rec.update(
                    outcome="NO_INFORMATION",
                    triage="REDUNDANT",
                    proof={
                        "kind": "function",
                        "function": f"constant {v!r} on every row ({why[col]}; "
                        f"{ds} carries one record per occurrence)",
                        "rows_checked": n,
                        "counter_examples": 0,
                    },
                )
            elif ds == "LBLOC" and col == "IGSEQ":
                rank: dict = {}
                bad = 0
                for r in sorted(rows, key=lambda r: r["_row"]):
                    k = (r["SUBJID"], r["EVENTOID"])
                    rank[k] = rank.get(k, 0) + 1
                    bad += r["IGSEQ"] != rank[k]
                assert bad == 0, bad
                rec.update(
                    outcome="NO_INFORMATION",
                    triage="REDUNDANT",
                    proof={
                        "kind": "function",
                        "function": "rank of the row within (SUBJID, EVENTOID) "
                        "in source row order",
                        "rows_checked": n,
                        "counter_examples": bad,
                    },
                )
            elif ds == "DM" and col == "AGE":
                bad = 0
                for r in rows:
                    b = dt.date.fromisoformat(crf_date_to_iso(r["BRTHDAT"]))
                    bad += int(r["AGE"]) != M.age_years(b, scr[r["SUBJID"]])
                assert bad == 0, bad
                rec.update(
                    outcome="NO_INFORMATION",
                    triage="REDUNDANT",
                    proof={
                        "kind": "function",
                        "function": AGE_FUNCTION,
                        "rows_checked": n,
                        "counter_examples": bad,
                    },
                    note="Vault sets AGE by rule R01 at informed consent; the 12 subjects whose two ages "
                    "differ are rule effects, not migration differences",
                )
            elif col in TECHNICAL_LIST:
                rec.update(
                    outcome="NO_INFORMATION",
                    triage="TECHNICAL",
                    proof={
                        "kind": "closed_list",
                        "profile": "generic_odm",
                        "entry": TECHNICAL_LIST[col],
                        "rows_checked": n,
                    },
                )
            else:
                raise AssertionError(f"column {ds}.{col} has no outcome")
            out.append(rec)
    return out


def outcome_key(rec: dict) -> str:
    return rec["outcome"] + (
        f":{rec['triage']}" if rec["outcome"] == "NO_INFORMATION" else ""
    )


# --- design change DC-C-01 (H-249; interface crucible.design_change.v1 of the integration brief) -------
DC_ID = "DC-C-01"
ETHOTH_LABEL = "Ethnicity, other, specify"


def ethoth_observed(plan) -> dict:
    vals = [r["ETHOTH"] for r in plan.rows["DM"] if not _empty(r["ETHOTH"])]
    return {
        "non_empty": len(vals),
        "distinct": len(set(vals)),
        "max_length": max(len(v) for v in vals),
        "closed_set": False,
        "subjects": len(vals),
        "sites": len({r["SITEID"] for r in plan.rows["DM"] if not _empty(r["ETHOTH"])}),
        "rows_checked": len(plan.rows["DM"]),
    }


def design_change(plan, base_casebook_version: int = 1) -> dict:
    """``DC-C-01``: new item ``DM.ETHOTH`` for ``DM.ETHNIC_OTHER_TEXT`` (XPT ``ETHOTH``), scripted APPROVED."""
    obs = ethoth_observed(plan)
    return {
        "schema": "crucible.design_change.v1",
        "change_id": DC_ID,
        "study": M.STUDYID,
        "base_casebook_version": int(base_casebook_version),
        "source_dataset": "DM",
        "items": [
            {
                "source": {
                    "dataset": "DM",
                    "column": "ETHOTH",
                    "item_oid": "ETHNIC_OTHER_TEXT",
                },
                "triage_class": "CLINICAL",
                "triage_checks": {
                    "EMPTY": False,
                    "REDUNDANT": False,
                    "TECHNICAL": False,
                },
                "observed": obs,
                "search_evidence": [
                    {"item": "DM.ETHNIC", "rejected_because": "codelist"},
                    {"item": "DM.RACE", "rejected_because": "codelist"},
                    {"item": "MH.MHTERM", "rejected_because": "form"},
                    {"item": "AE.AETERM", "rejected_because": "form"},
                    {"item": "CM.CMTRT", "rejected_because": "form"},
                ],
                "proposal": {
                    "form": "DM",
                    "item_group": "DM",
                    "item": "ETHOTH",
                    "label": ETHOTH_LABEL,
                    "type": "text",
                    "length": obs["max_length"],
                    "precision": None,
                    "codelist": None,
                    "required": False,
                },
                "new_codelist": None,
                "review": {
                    "decision": "APPROVED",
                    "approver_role": "Supervisor",
                    "approver": "DOM\\asanz",
                    "proposer_role": "Operator",
                    "proposer": "DOM\\jbolado",
                    "external_signoff_role": "sponsor_data_owner",
                    "external_signoff": "DM-XP301-04-DC1",
                },
            }
        ],
        "new_forms": [],
        "codelist_extensions": [],
    }
