"""A_control's mapping template, study bindings and scripted decisions (docs/25 §3.3, §3.6, §4.3).

- ``template/mapping_template.json``: ``crucible.mapping_template.v1`` (docs/20 §11.3, docs/24 §4.3)
  for the ``generic_odm`` export of the pilot onto the XP-301 design. Codelist value maps hold only
  controlled terms (CT submission values, the pilot's arm codes and unit spellings), never free text.
- ``template/study_bindings.json``: what the study supplies at GATE 2 (visit map, site time zones).
- ``template/rulepack_seed.json``: the date rule, the sentinel and the unit factors the template's
  operations rely on (docs/13), PHI-free.
- ``decisions.json``: the scripted human decisions (docs/25 §4.3) with the role that takes each.

The oracle (``oracle.py``) applies exactly these tables; nothing here is computed from CRUCIBLE.
"""

from __future__ import annotations

from ... import design as D
from .common import SITE_TZ, event_oid
from .design_change import qscat_enum, review_records

TEMPLATE_ID = "generic_odm/cdiscpilot-control"
TEMPLATE_VERSION = 2  # 2: maps onto casebook version 2 (form QS of DC-A-01, H-249)
DESIGN_VERSION = "2"

# ------------------------------------------------------------------------------------------
# visit map (§3.3): pilot visit -> event; every other visit -> UNS
# ------------------------------------------------------------------------------------------
SCHEDULED_VISITS = {
    "SCREENING 1": "SCR", "BASELINE": "BL", "WEEK 2": "WK02", "WEEK 4": "WK04", "WEEK 8": "WK08",
    "WEEK 12": "WK12", "WEEK 16": "WK16", "WEEK 20": "WK20", "WEEK 24": "WK24", "WEEK 26": "EOT",
    "AE FOLLOW-UP": "FU",
}
UNS = "UNS"


def visit_map(visits: list[str]) -> list[dict]:
    """Rows of the visit map for every pilot visit name seen in the package (sorted by OID)."""
    rows = []
    for v in sorted(set(visits), key=event_oid):
        ev = SCHEDULED_VISITS.get(v, UNS)
        rows.append({"legacy_event_oid": event_oid(v), "pilot_visit": v, "event_group": ev, "event": ev})
    return rows


# ------------------------------------------------------------------------------------------
# codelist value maps (legacy controlled value -> design code)
# ------------------------------------------------------------------------------------------
def _ct_identity(codelist: str) -> dict:
    """CT submission value -> code for every CT entry of a design codelist."""
    for name, _, _, entries in D.CODELISTS:
        if name == codelist:
            return {sv: code for code, _, sv in entries if sv is not None}
    raise KeyError(codelist)


def _labels(codelist: str) -> dict:
    for name, _, _, entries in D.CODELISTS:
        if name == codelist:
            return {label: code for code, label, _ in entries}
    raise KeyError(codelist)


def enums() -> dict:
    """Named ``map_enum`` tables (``enums.toml`` equivalent). Keys are compared exactly (NFC bytes)."""
    t = {
        "ageu": _ct_identity("AGEU"),
        "sex": _ct_identity("SEX"),
        # the pilot uses the pre-2026 CT spelling of NHPI; both spellings are the same concept (C41219)
        "race": {**_ct_identity("RACE"), "NATIVE HAWAIIAN OR OTHER PACIFIC ISLANDER": "NHPI"},
        "ethnic": _ct_identity("ETHNIC"),
        "country": {c: c for c in D.codelist_codes("COUNTRY")},
        "armcd": {"Pbo": "PBO", "Xan_Lo": "XANL", "Xan_Hi": "XANH", "Scrnfail": "SCRNFAIL"},
        "ny": _ct_identity("NY"),
        "yn_checkbox": {"Y": "true", "N": "false"},
        "vspos": _ct_identity("VSPOS"),
        "vstpt": {"AFTER LYING DOWN FOR 5 MINUTES": "SUP5", "AFTER STANDING FOR 1 MINUTE": "STD1",
                  "AFTER STANDING FOR 3 MINUTES": "STD3"},
        "unit_bp": {"mmHg": "MMHG"},
        "unit_pulse": {"BEATS/MIN": "BPM"},
        "unit_temp": {"C": "C", "F": "F"},
        "lbcat": {"CHEMISTRY": "CHEM", "HEMATOLOGY": "HEMA", "URINALYSIS": "URIN", "OTHER": "OTHER"},
        "lbtestcd": {c: c for c in D.codelist_codes("LBTESTCD")},
        # labels, CT submission values and the pilot's synonyms THOU/uL, MILL/uL (A-F4)
        "lbunit": {**_labels("LBUNIT"), **_ct_identity("LBUNIT"), "THOU/uL": "E3_UL", "MILL/uL": "E6_UL"},
        "nrind": _ct_identity("NRIND"),
        "aesev": _ct_identity("AESEV"),
        "aerel": {"NONE": "NONE", "REMOTE": "REM", "POSSIBLE": "POSS", "PROBABLE": "PROB", "DEFINITE": "DEF"},
        "acn": _ct_identity("ACN"),
        "out": _ct_identity("OUT"),
        "cmdosu": {**_ct_identity("CMDOSU"), **_labels("CMDOSU")},
        "freq": {**_ct_identity("FREQ"), **_labels("FREQ")},
        "route": _ct_identity("ROUTE"),
        "extrt": {"XANOMELINE": "XAN", "PLACEBO": "PBO"},
        "exdosu": _ct_identity("EXDOSU"),
        "frm": _ct_identity("FRM"),
        "mhcat": {"PRIMARY DIAGNOSIS": "PRIM", "SIGNIFICANT PRE-EXISTING CONDITION": "SIGPRE",
                  "HISTORICAL DIAGNOSIS": "HIST"},
        "dscat": _ct_identity("DSCAT"),
        "dsdecod": {**{label.upper(): code for label, code in _labels("DSDECOD").items()}, **_ct_identity("DSDECOD")},
        "query_status": {"OPEN": "1", "ANSWERED": "2", "CLOSED": "3"},
        "qscat": qscat_enum(),
    }
    return {k: dict(sorted(v.items())) for k, v in sorted(t.items())}


#: (form, item) -> map_enum table, for codelist and checkbox items mapped from a source column
ITEM_TABLES = {
    ("DM", "AGEU"): "ageu", ("DM", "SEX"): "sex", ("DM", "RACE"): "race", ("DM", "ETHNIC"): "ethnic",
    ("DM", "COUNTRY"): "country", ("DM", "ARMCD"): "armcd",
    ("VS", "VSPERF"): "ny", ("VS", "VSPOS"): "vspos", ("VS", "VSTPT"): "vstpt",
    ("LB", "LBCAT"): "lbcat", ("LB", "LBTESTCD"): "lbtestcd", ("LB", "LBORRESU"): "lbunit",
    ("LB", "LBNRIND"): "nrind",
    ("AE", "AESEV"): "aesev", ("AE", "AESER"): "ny", ("AE", "AEREL"): "aerel", ("AE", "AEACN"): "acn",
    ("AE", "AEOUT"): "out", ("AE", "AESDTH"): "yn_checkbox", ("AE", "AESHOSP"): "yn_checkbox",
    ("AE", "AESLIFE"): "yn_checkbox", ("AE", "AESDISAB"): "yn_checkbox", ("AE", "AESCONG"): "yn_checkbox",
    ("CM", "CMDOSU"): "cmdosu", ("CM", "CMDOSFRQ"): "freq", ("CM", "CMROUTE"): "route",
    ("EX", "EXTRT"): "extrt", ("EX", "EXDOSU"): "exdosu", ("EX", "EXDOSFRM"): "frm", ("EX", "EXDOSFRQ"): "freq",
    ("EX", "EXROUTE"): "route",
    ("MH", "MHCAT"): "mhcat",
    ("DS", "DSCAT"): "dscat", ("DS", "DSDECOD"): "dsdecod",
}

#: source column -> target item, per (source dataset -> form) pair. Unit items list (value, unit) columns.
ITEM_MAP = {
    "DM": {"RFICDAT": "RFICDAT", "AGE": "AGE", "AGEU": "AGEU", "SEX": "SEX", "RACE": "RACE", "ETHNIC": "ETHNIC",
           "COUNTRY": "COUNTRY", "ARMCD": "ARMCD"},
    "VS": {"VSPERF": "VSPERF", "VSTIM": "VSTIM", "VSPOS": "VSPOS", "VSTPT": "VSTPT",
           ("SYSBP", "SYSBPU"): "VSORRES_SYSBP", ("DIABP", "DIABPU"): "VSORRES_DIABP",
           ("PULSE", "PULSEU"): "VSORRES_PULSE", ("TEMP", "TEMPU"): "VSORRES_TEMP",
           ("WEIGHT", "WEIGHTU"): "VSORRES_WEIGHT", ("HEIGHT", "HEIGHTU"): "VSORRES_HEIGHT"},
    "LB": {"LBDTM": ("LBDAT", "LBTIM"), "LBCAT": "LBCAT", "LBTESTCD": "LBTESTCD", "LBORRES": "LBORRES",
           "LBORRESU": "LBORRESU", "LBORNRLO": "LBORNRLO", "LBORNRHI": "LBORNRHI", "LBNRIND": "LBNRIND"},
    "AE": {c: c for c in ("AETERM", "AESTDAT", "AEENDAT", "AESEV", "AESER", "AESDTH", "AESHOSP", "AESLIFE",
                          "AESDISAB", "AESCONG", "AEREL", "AEACN", "AEOUT", "AESPID")},
    "CM": {c: c for c in ("CMTRT", "CMINDC", "CMDOSE", "CMDOSU", "CMDOSFRQ", "CMROUTE", "CMSTDAT", "CMENDAT")},
    "EX": {c: c for c in ("EXTRT", "EXDOSE", "EXDOSU", "EXDOSFRM", "EXDOSFRQ", "EXROUTE", "EXSTDAT", "EXENDAT")},
    "MH": {c: c for c in ("MHTERM", "MHCAT", "MHSTDAT")},
    "DS": {c: c for c in ("DSCAT", "DSDECOD", "DSTERM", "DSSTDAT")},
}
#: unit tables for unit items: target item -> ("map_enum", table) | ("normalize_unit", analyte)
UNIT_RULES = {
    "VSORRES_SYSBP": ("map_enum", "unit_bp"), "VSORRES_DIABP": ("map_enum", "unit_bp"),
    "VSORRES_PULSE": ("map_enum", "unit_pulse"), "VSORRES_TEMP": ("map_enum", "unit_temp"),
    "VSORRES_WEIGHT": ("normalize_unit", "body_weight"), "VSORRES_HEIGHT": ("normalize_unit", "body_height"),
}
#: exact factors (docs/13 §5.1): unit as entered -> factor to the canonical unit, and the canonical code
UNITS = {
    "body_weight": {"canonical": "KG", "scale": 1, "rounding": "HALF_EVEN",
                    "from": {"kg": "1", "LB": "0.45359237"}},
    "body_height": {"canonical": "CM", "scale": 1, "rounding": "HALF_EVEN",
                    "from": {"cm": "1", "IN": "2.54"}},
}
SENTINELS = {("LB", "LBORRESU"): ["NO UNITS"]}
AESPID_PATTERN = r"^E(\d+)$"
DATE_RULE = {"id": "date-dd-mon-yyyy-un", "detect": r"^(\d{2}|UN) (JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC|UNK) \d{4}$",
             "order": "dmy", "months": ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV",
                                        "DEC"],
             "unknown_tokens": {"day": ["UN"], "month": ["UNK"]}}
#: QS -> form QS of design change DC-A-01 (H-249): column -> (item, ops)
QS_ITEMS = {
    "QSCAT": ("QSCAT", [{"op": "trim"}, {"op": "map_enum", "table": "qscat", "on_missing": "error"}]),
    "QSTESTCD": ("QSTESTCD", [{"op": "trim"}]),
    "QSORRES": ("QSORRES", [{"op": "trim"}]),
}  # QSDAT is not mapped: REDUNDANT (copy of the visit date, triage below; H-255)


def text_cast_decimal(scale: int) -> dict:
    """``cast`` of a character (``RAW_TEXT``) source column to DECIMAL at the design item's precision
    (docs/21 §3, docs/23 §4.1). Every item column of the package is char (docs/25 §6.2), so no binary float
    is involved and nothing is rounded: no ``rounding`` is declared, and a text with more decimals than the
    item allows is an error, never a silent rounding (docs/25 ``BP-19``). A ``RAW_FLOAT``
    column would instead start with ``cast`` + ``scale`` + ``rounding`` (docs/21 §0.2; self-check in
    ``tests/test_template_casts.py``)."""
    return {"op": "cast", "to": "decimal", "scale": int(scale), "decimal_sep": ".", "group_sep": "none"}


def text_cast_int() -> dict:
    """``cast`` of a character source column to INTEGER (docs/21 §3: ``to = int``, separators mandatory)."""
    return {"op": "cast", "to": "int", "decimal_sep": ".", "group_sep": "none"}


def _ops_for(form: str, item: str, column) -> list[dict]:
    it = D.item_def(form, item)
    if it.type == "date":
        return [{"op": "trim"}, {"op": "parse_date", "rules": [DATE_RULE["id"]],
                                 "partial": "un" if it.allow_unknown else "error"}]
    if it.type == "integer":
        if item == "AESPID":
            return [{"op": "trim"}, {"op": "regex_extract", "pattern": AESPID_PATTERN, "group": 1}, text_cast_int()]
        return [{"op": "trim"}, text_cast_int()]
    if it.type == "float":
        return [{"op": "trim"}, text_cast_decimal(it.precision)]
    if it.type in ("codelist", "checkbox"):
        ops = [{"op": "trim"}]
        if (form, column) in SENTINELS:
            ops.append({"op": "null_map", "sentinels": f"{form}.{column}", "to": "null"})
        return ops + [{"op": "map_enum", "table": ITEM_TABLES[(form, item)], "on_missing": "error"}]
    if it.type == "unit":
        kind, ref = UNIT_RULES[item]
        if kind == "normalize_unit":
            u = UNITS[ref]
            return [{"op": "trim"}, text_cast_decimal(it.precision),
                    {"op": "normalize_unit", "units": "rulepack_seed.json#units", "analyte": ref,
                     "scale": u["scale"], "rounding": u["rounding"]}]
        return [{"op": "trim"}, text_cast_decimal(it.precision)]
    return [{"op": "trim"}]


def mapping_template() -> dict:
    structure = {
        "DM→DM": {"site": {"source": ["DM.SITEID"]}, "subject": {"source": ["DM.SUBJID"]},
                  "event_group": {"constant": "SCR"}, "event": {"constant": "SCR"}, "form": "DM", "item_group": "DM",
                  "sequences": []},
        "SV→event": {"site": {"source": ["SV.SITEID"]}, "subject": {"source": ["SV.SUBJID"]},
                     "event_group": {"source": ["SV.EVENTOID"], "ops": [{"op": "map_enum", "table": "visit_to_event"}]},
                     "event": {"source": ["SV.EVENTOID"], "ops": [{"op": "map_enum", "table": "visit_to_event"}]},
                     "event_date": {"source": ["SV.SVSTDAT"], "ops": _ops_for("DS", "DSSTDAT", "DSSTDAT")},
                     "sequences": [{"level": "event_group", "order_by": ["SV.SVSTDAT", "SV.VISITNUM", "SV.EVENTSEQ"],
                                    "applies_to": "repeating event groups (UNS)"}]},
        "DS→EOT event": {"when": "the subject has no SV row mapped to EOT",
                         "event_group": {"constant": "EOT"}, "event": {"constant": "EOT"},
                         "event_date": {"source": ["DS.DSSTDAT"], "filter": "DS.DSCAT = 'DISPOSITION EVENT'",
                                        "ops": _ops_for("DS", "DSSTDAT", "DSSTDAT")},
                         "decision": "A-D10"},
        "LOGS event": {"when": "the subject has a row in AE, CM, EX or MH", "event_group": {"constant": "LOGS"},
                       "event": {"constant": "LOGS"}, "event_date": None},
        "VS→VS": {"site": {"source": ["VS.SITEID"]}, "subject": {"source": ["VS.SUBJID"]},
                  "event": {"source": ["VS.EVENTOID"], "ops": [{"op": "map_enum", "table": "visit_to_event"}]},
                  "form": "VS", "item_group": "VS",
                  "sequences": [{"level": "item_group", "order_by": ["VS.IGSEQ"]}]},
        "LB→LB": {"site": {"source": ["LB.SITEID"]}, "subject": {"source": ["LB.SUBJID"]},
                  "event": {"source": ["LB.VISIT"], "ops": [{"op": "map_enum", "table": "visit_name_to_event"}]},
                  "form": "LB", "item_group": "LB", "union_tag": "LB",
                  "natural_key": ["LB.SUBJID", "LB.VISIT", "LB.LBTESTCD"],
                  "sequences": [{"level": "item_group", "order_by": ["LBDAT", "LBTIM"], "design_order": "LBTESTCD",
                                 "tie_break": ["natural_key", "union_tag"]}]},
        "DS→DS": {"site": {"source": ["DS.SITEID"]}, "subject": {"source": ["DS.SUBJID"]},
                  "event_group": {"constant": "EOT"}, "event": {"constant": "EOT"}, "form": "DS", "item_group": "DS",
                  "sequences": [{"level": "item_group", "order_by": ["DSSTDAT", "DS.IGSEQ"]}]},
    }
    structure["QS→QS"] = {"site": {"source": ["QS.SITEID"]}, "subject": {"source": ["QS.SUBJID"]},
                          "event": {"source": ["QS.EVENTOID"], "ops": [{"op": "map_enum", "table": "visit_to_event"}]},
                          "form": "QS", "item_group": "QS", "design_change": "DC-A-01",
                          "sequences": [{"level": "event_group", "applies_to": "UNS",
                                         "from": "the SV visit of the same legacy event"},
                                        {"level": "item_group", "order_by": ["QS.IGSEQ"]}]}
    for f in ("AE", "CM", "EX", "MH"):
        structure[f"{f}→{f}"] = {"site": {"source": [f"{f}.SITEID"]}, "subject": {"source": [f"{f}.SUBJID"]},
                                 "event_group": {"constant": "LOGS"}, "event": {"constant": "LOGS"}, "form": f,
                                 "item_group": f, "sequences": [{"level": "form", "order_by": [f"{f}.FORMSEQ"]}]}
    items = []
    for ds, cols in ITEM_MAP.items():
        for col, item in cols.items():
            if ds == "LB" and col == "LBDTM":
                # one date-time feeds a Date item and a Time item: parse_timestamp, then cast to date / to
                # time (docs/21 §3, H-257). Every LBDTM is a whole minute, so no ``seconds`` is declared.
                for it, cast in (("LBDAT", {"op": "cast", "to": "date"}),
                                 ("LBTIM", {"op": "cast", "to": "time", "format": "HH:mm"})):
                    items.append({"entry": f"LB.LBDTM→{it}", "source": {"dataset": "LB", "column": "LBDTM"},
                                  "target": {"form": "LB", "item_group": "LB", "item": it},
                                  "ops": [{"op": "parse_timestamp", "rules": ["sas_datetime_1960"], "zone": "site"},
                                          cast],
                                  "note": "SAS datetime of the local collection time; a pilot date without a time "
                                          "was transferred as midnight"})
                continue
            if isinstance(col, tuple):
                vcol, ucol = col
                kind, ref = UNIT_RULES[item]
                unit = ({"source": [f"{ds}.{ucol}"], "ops": [{"op": "trim"}, {"op": "map_enum", "table": ref}]}
                        if kind == "map_enum" else
                        {"source": [], "ops": [{"op": "constant", "value": {"kind": "text", "v": UNITS[ref]["canonical"]}}]})
                unit["unit_codelist"] = D.item_def(ds, item).unit_codelist
                items.append({"entry": f"{ds}.{vcol}", "source": {"dataset": ds, "columns": [vcol, ucol],
                                                                 "match": [item, vcol]},
                              "target": {"form": ds, "item_group": ds, "item": item},
                              "ops": _ops_for(ds, item, vcol), "unit": unit})
                continue
            items.append({"entry": f"{ds}.{col}", "source": {"dataset": ds, "column": col, "match": [item]},
                          "target": {"form": ds, "item_group": ds, "item": item}, "ops": _ops_for(ds, item, col)})
    for col, (item, ops) in QS_ITEMS.items():
        items.append({"entry": f"QS.{col}", "source": {"dataset": "QS", "column": col, "match": [item]},
                      "target": {"form": "QS", "item_group": "QS", "item": item}, "ops": ops,
                      "design_change": "DC-A-01"})
    items.append({"entry": "SV.SVSTDAT", "source": {"dataset": "SV", "column": "SVSTDAT", "match": ["event_date"]},
                  "target": {"level": "event", "item": "event_date"}, "ops": _ops_for("DS", "DSSTDAT", "DSSTDAT"),
                  "note": "visit date -> event date of the mapped event"})
    items.append({"entry": "LB.LBSRC", "source": {"constant": True},
                  "target": {"form": "LB", "item_group": "LB", "item": "LBSRC"},
                  "ops": [{"op": "constant", "value": {"kind": "text", "v": "CENTRAL"}}]})
    return {
        "schema": "crucible.mapping_template.v1",
        "template": TEMPLATE_ID,
        "version": TEMPLATE_VERSION,
        "predecessor": None,
        "source_profile": "generic_odm",
        "design_version": DESIGN_VERSION,
        "design_changes": ["DC-A-01"],
        "form_set": ["DM", "VS", "LB", "AE", "CM", "EX", "MH", "DS", "QS"],
        "rulepack_seed": "rulepack_seed.json",
        "structure": structure,
        "study_bindings": ["visit_to_event", "visit_name_to_event", "site_time_zones"],
        "items": items,
        "unions": [{"form": "LB", "sources": ["LB"], "union_tag": {"LB": "LB"}}],
        "codelist_maps": [{"item": f"{f}.{i}", "table": t} for (f, i), t in sorted(ITEM_TABLES.items())]
        + [{"item": "QS.QSCAT", "table": "qscat", "design_change": "DC-A-01"}],
        "enums": enums(),
        "approved_exclusions": [],
        "triage": [
            {"source": {"dataset": "DM", "column": "DTHFL"}, "reason_code": "NO_TARGET_ITEM",
             "rule": "REDUNDANT if DTHFL = 'Y' exactly when the subject has DS.DSDECOD = 'DEATH' (empty otherwise), "
                     "on every row; else CLINICAL -> item DTHFL (codelist NY) on form DM",
             "function": {"kind": "flag_if_exists", "of": "DS.DSDECOD", "equals": "DEATH", "per": "subject",
                          "true": "Y", "false": ""}, "finding": "A-F2"},
            {"source": {"dataset": "QS", "column": "QSDAT"}, "reason_code": "NO_TARGET_ITEM",
             "rule": "REDUNDANT if QSDAT equals SV.SVSTDAT of the same subject and legacy event (EVENTOID, "
                     "EVENTSEQ) on every row; else CLINICAL -> item QSDAT (date) on the new form QS",
             "function": {"kind": "copy", "of": "SV.SVSTDAT", "join": ["SUBJID", "EVENTOID", "EVENTSEQ"],
                          "mapped_as": "event_date"}, "finding": "A-F1"},
            {"source": {"dataset": "QS", "columns": ["QSCAT", "QSTESTCD", "QSORRES"]}, "reason_code": "NO_TARGET_ITEM",
             "triage_class": "CLINICAL", "design_change": "DC-A-01", "finding": "A-F1"},
        ],
        "not_mapped_design_items": sorted(
            f"{f[0]}.{it.name}" for f in D.FORMS for it in f[4]
            if not it.derived_by and not _is_mapped(f[0], it.name)),
        "evidence": [],
    }


def _is_mapped(form: str, item: str) -> bool:
    if form == "LB" and item in ("LBDAT", "LBTIM", "LBSRC"):
        return True
    for col, it in ITEM_MAP.get(form, {}).items():
        if it == item:
            return True
    return False


def rulepack_seed() -> dict:
    return {
        "schema": "crucible.rulepack_seed.v1 (A_control excerpt, CRUCIBLE's own layout)",
        "profile": "generic_odm",
        "date_rules": [DATE_RULE],
        "sentinels": [{"column": f"{ds}.{col}", "values": v, "to": "null", "policy": "A-D03"}
                      for (ds, col), v in sorted(SENTINELS.items())],
        "units": UNITS,
    }


def study_bindings(visits: list[str]) -> dict:
    vm = visit_map(visits)
    return {
        "study": "CDISCPILOT01 -> XP-301 design (vault label CDISCPILOT01-MIG)",
        "visit_to_event": vm,
        "visit_name_to_event": [{"pilot_visit": r["pilot_visit"], "event": r["event"]} for r in vm],
        "unscheduled": {"event_group": UNS, "sequence_order_by": ["visit date", "VISITNUM", "legacy EVENTSEQ"]},
        "absent_scheduled_events": "left absent, not marked did-not-occur (decision A-D09)",
        "site_time_zones": dict(sorted(SITE_TZ.items())),
    }


def decisions(changes: list[dict] | None = None, triage: dict | None = None) -> dict:
    sup, op = "Supervisor", "Operator"
    d = [
        ("A-D01", "A-F1", "design_change", "APPROVED", sup,
         "QS has no target form: triage CLINICAL, new-form design change DC-A-01 (QSCAT, QSTESTCD, QSORRES) "
         "proposed by the Operator, approved item by item by the Supervisor with the sponsor's sign-off, applied "
         "as casebook version 2; every QS row is loaded (H-249). QS.QSDAT is not proposed: it equals the visit "
         "date of the same legacy event on every row (REDUNDANT, proof in the exclusion register; H-255)."),
        ("A-D02", "A-F2", "triage", "NO_INFORMATION:REDUNDANT" if not triage or
         triage["DM.DTHFL"]["triage_class"] == "REDUNDANT" else "DESIGN_CHANGE", sup,
         "DM.DTHFL has no target item: the declared REDUNDANT rule (DTHFL = Y exactly when the subject has "
         "DS.DSDECOD = DEATH) is evaluated on every row; REDUNDANT -> NO_INFORMATION with its proof in the "
         "exclusion register, CLINICAL -> item DTHFL in design change DC-A-02."),
        ("A-D03", "A-F4", "policy", "MAP_NULL", sup,
         "Rulepack sentinel 'NO UNITS' in LB.LBORRESU maps to an empty unit (T2)."),
        ("A-D04", "A-F5", "policy", "normalize_unit", sup,
         "VS weight in LB and height in IN converted to KG and CM with exact factors (T2)."),
        ("A-D05", "A-F8", "policy", "ARCHIVE_NON_DATA", sup,
         "Form-level legacy queries cannot be carried (QUERY_NOT_TRANSFERABLE); not data rows, kept in the "
         "certified archive with their join keys (H-250)."),
        ("A-D06", "A-F9", "policy", "ACCEPT", sup,
         "Legacy signatures carried as ESIG attributes; original signer and date kept in the archive (H-228)."),
        ("A-D07", "A-F10", "policy", "ACCEPT", sup,
         "Legacy audit trail archived with its join key, not replayed into the target (H-228)."),
        ("A-D08", "A-F7", "template", "visit_to_event", op,
         "Visit map of the template bindings; visits outside the schedule go to UNS, sequence by (visit date, "
         "VISITNUM, legacy EVENTSEQ)."),
        ("A-D09", None, "plan", "ABSENT", sup,
         "Scheduled events with no pilot visit are left absent, not marked did-not-occur."),
        ("A-D10", None, "plan", "EOT_FROM_DS", sup,
         "Subjects with DS records and no WEEK 26 visit get event EOT dated on their DISPOSITION EVENT date, "
         "so that every DS record has its EOT event."),
        ("A-D11", None, "plan", "SITE_TIME_ZONES", op,
         "Site time zones declared in the study bindings (the pilot has none)."),
        ("A-D12", None, "template", "query_status", op,
         "Legacy query statuses mapped by map_enum OPEN->1, ANSWERED->2, CLOSED->3."),
        ("A-D13", "A-F6", "template", "parse_date partial=un", op,
         "Partial dates of items that allow unknown parts loaded as yyyy-MM-UN / yyyy-UN-UN."),
        ("A-D14", "A-F3", "template", "map_enum", op,
         "CT submission values, pilot arm codes and unit synonyms mapped to design codes by the template tables."),
    ]
    return {
        "set": "A_control",
        "format": "crucible-testdata-decisions",
        "format_version": 1,
        "note": "Scripted human decisions (docs/25 §4.3). A_control has no T5 rows, so no row-level decision. Design change reviews are one per item (H-249).",
        "decisions": [{"id": i, "finding": f, "kind": k, "decision": dec, "role": r, "text": t}
                      for i, f, k, dec, r, t in d],
        "row_decisions": [],
        "design_change_reviews": review_records(changes or []),
        "triage": [triage[k] for k in sorted(triage)] if triage else [],
    }
