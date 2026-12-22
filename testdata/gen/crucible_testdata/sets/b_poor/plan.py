"""B_poor plan inputs: mapping template, rulepack and scripted decisions (docs/25 §4.3, docs/13).

- ``template/b_poor_generic_odm.json`` — a ``crucible.mapping_template.v1`` template (docs/13 §11.1)
  for this package layout onto the XP-301 design. The label lookups of BP-24 are the enum tables
  ``sex_label_to_code`` and ``aesev_label_to_code``; variant ``no_label_lookup`` replaces this file
  with one whose two tables carry codes only.
- ``rulepack/`` — the B_poor study rulepack (docs/13 §2.2 layout, plain text because it is test
  data with no PHI): date rules, the SAS datetime rule, ``ascii_hyphen`` (BP-04), sentinels (BP-25),
  exact unit conversions (BP-21) and the soft ranges (BP-20).
- ``decisions.json`` — every human decision as data, with the role and test identity that takes it.
"""

from __future__ import annotations

import copy

from ... import design as D
from ...determinism import jcs_sha256, sha256_bytes
from .source import ITEM_COLUMNS, TECHNICAL_LIST, columns_of
from .study import SC_EDUCATION, SC_HANDEDNESS

TEMPLATE_FILE = "template/b_poor_generic_odm.json"
VS_UNIT_TO_CODE = {"mmHg": "MMHG", "beats/min": "BPM", "C": "C", "F": "F", "kg": "KG", "cm": "CM"}
IDENTITIES = [
    {"identity": "test.operator1", "role": "Operator"},
    {"identity": "test.supervisor1", "role": "Supervisor"},
    {"identity": "test.auditor1", "role": "Auditor"},
    {"identity": "test.release1", "role": "Release"},
]
SUPERVISOR = {"role": "Supervisor", "identity": "test.supervisor1"}
RELEASE = {"role": "Release", "identity": "test.release1"}


def _codes(cl: str) -> dict:
    return {c: c for c in D.codelist_codes(cl)}


def template(label_lookups: bool = True, supplemental: bool = True) -> dict:
    sex = _codes("SEX")
    aesev = _codes("AESEV")
    if label_lookups:
        sex.update({"Male": "M", "Female": "F", "Unknown": "U"})
        aesev.update({"Mild": "MILD", "Moderate": "MOD", "Severe": "SEV"})
    enums = {
        "event_oid_to_event": {e: e for e in D.SCHEDULED_EVENTS},
        "visit_to_event": {"SCREENING": "SCR", "BASELINE": "BL", "WEEK 2": "WK02", "WEEK 4": "WK04", "WEEK 8": "WK08",
                           "WEEK 12": "WK12", "WEEK 16": "WK16", "WEEK 20": "WK20", "WEEK 24": "WK24",
                           "END OF TREATMENT": "EOT", "FOLLOW-UP": "FU"},
        "sex_label_to_code": sex,
        "aesev_label_to_code": aesev,
        "vs_unit_to_code": dict(VS_UNIT_TO_CODE),
        "lb_unit_to_code": {**{label: code for code, label in D.LBUNIT_ENTRIES}, "mmol/L": "MMOL_L"},
        "nrind_to_code": {"NORMAL": "N", "LOW": "L", "HIGH": "H", "ABNORMAL": "ABN"},
        "yn_to_boolean": {"Y": "true", "N": "false"},
        "legacy_query_status": {"OPEN": "1", "ANSWERED": "2", "CLOSED": "3"},
    }
    enums["scedu_codes"] = {c: c for c in SC_EDUCATION}
    enums["schand_codes"] = {c: c for c in SC_HANDEDNESS}
    for cl in ("AGEU", "RACE", "ETHNIC", "COUNTRY", "ARMCD", "NY", "VSPOS", "VSTPT", "LBTESTCD", "AEREL", "ACN", "OUT",
               "CMDOSU", "FREQ", "ROUTE"):
        enums[f"{cl.lower()}_codes"] = _codes(cl)

    def e(ds, col, form, item, ops, component=None):
        src = {"dataset": ds, "columns": col} if isinstance(col, list) else {"dataset": ds, "column": col}
        tgt = {"form": form, "item": item}
        if component:
            tgt["component"] = component
        return {"source": src, "target": tgt, "ops": ops}

    trim = {"op": "trim"}
    dmy_un = {"op": "parse_date", "rules": ["date-dd-mon-yyyy-un"], "partial": "un"}
    dmy_full = {"op": "parse_date", "rules": ["date-dd-mon-yyyy"], "partial": "none"}

    def enum(table):
        return {"op": "map_enum", "table": table}

    # Item columns of the package are char (RAW_TEXT, docs/25 §6.2): text -> number casts at the design item's
    # precision with their mandatory separators (docs/21 §3). No rounding: a text with more decimals than the
    # item allows is BP-19 (TYPE_MISMATCH, no silent rounding). The only numeric (RAW_FLOAT) column read as a
    # value is LB.LBDTM, which starts with parse_timestamp(sas_datetime_1960) (docs/21 §5, H-224).
    cast_int = {"op": "cast", "to": "int", "decimal_sep": ".", "group_sep": "none"}

    def cast_dec(form, item):
        return {"op": "cast", "to": "decimal", "scale": int(D.item_def(form, item).precision), "decimal_sep": ".",
                "group_sep": "none"}

    entries = [
        e("DM", "RFICDAT", "DM", "RFICDAT", [trim, dmy_full]),
        e("DM", "BRTHDAT", "DM", "BRTHDAT", [trim, dmy_un]),
        e("DM", "AGE", "DM", "AGE", [trim, cast_int]),
        e("DM", "AGEU", "DM", "AGEU", [trim, enum("ageu_codes")]),
        e("DM", "SEX", "DM", "SEX", [trim, enum("sex_label_to_code")]),
        e("DM", "RACE", "DM", "RACE", [trim, enum("race_codes")]),
        e("DM", "ETHNIC", "DM", "ETHNIC", [trim, enum("ethnic_codes")]),
        e("DM", "COUNTRY", "DM", "COUNTRY", [trim, enum("country_codes")]),
        e("DM", "ARMCD", "DM", "ARMCD", [trim, enum("armcd_codes")]),
        e("SV", "SVSTDAT", "(event)", "event_date", [trim, dmy_full]),
        e("VS", "VSPERF", "VS", "VSPERF", [trim, enum("ny_codes")]),
        e("VS", "VSTIM", "VS", "VSTIM", [trim, {"op": "cast", "to": "time", "format": "HH:mm"}]),
        e("VS", "VSPOS", "VS", "VSPOS", [trim, enum("vspos_codes")]),
        e("VS", "VSTPT", "VS", "VSTPT", [trim, enum("vstpt_codes")]),
    ]
    for short, item in (("SYSBP", "VSORRES_SYSBP"), ("DIABP", "VSORRES_DIABP"), ("PULSE", "VSORRES_PULSE"),
                        ("TEMP", "VSORRES_TEMP")):
        entries.append(e("VS", short, "VS", item, [trim, cast_dec("VS", item)]))
        entries.append(e("VS", short + "U", "VS", item, [trim, enum("vs_unit_to_code")], component="unit"))
    for short, item, analyte, code in (("WEIGHT", "VSORRES_WEIGHT", "body_weight", "KG"),
                                       ("HEIGHT", "VSORRES_HEIGHT", "body_height", "CM")):
        entries.append(e("VS", [short, short + "U"], "VS", item,
                         [trim, cast_dec("VS", item),
                          {"op": "normalize_unit", "units": "units.toml", "analyte": analyte, "scale": 1,
                           "rounding": "HALF_EVEN"}]))
        entries.append({"source": {"constant": True}, "target": {"form": "VS", "item": item, "component": "unit"},
                        "ops": [{"op": "constant", "value": {"kind": "text", "v": code}}]})
    lbts = {"op": "parse_timestamp", "rules": ["sas_datetime_1960"]}
    entries += [
        e("LB", "LBDTM", "LB", "LBDAT", [lbts, {"op": "cast", "to": "date"}]),
        e("LB", "LBDTM", "LB", "LBTIM", [lbts, {"op": "cast", "to": "time", "format": "HH:mm"}]),
        {"source": {"constant": True}, "target": {"form": "LB", "item": "LBSRC", "union_tag": "LB"},
         "ops": [{"op": "constant", "value": {"kind": "text", "v": "CENTRAL"}}]},
        e("LBLOC", "LBDAT", "LB", "LBDAT", [trim, {"op": "parse_date", "rules": ["date-dmy", "date-mdy"],
                                                   "partial": "none", "ambiguity": "per-site policy (decisions.json)"}]),
        {"source": {"constant": True}, "target": {"form": "LB", "item": "LBSRC", "union_tag": "LBLOC"},
         "ops": [{"op": "constant", "value": {"kind": "text", "v": "LOCAL"}}]},
    ]
    for ds in ("LB", "LBLOC"):
        entries += [
            e(ds, "LBTESTCD", "LB", "LBTESTCD", [trim, enum("lbtestcd_codes")]),
            e(ds, "LBORRES", "LB", "LBORRES", [trim] + ([{"op": "null_map", "sentinels": "sentinels.toml"}]
                                                         if ds == "LBLOC" else [])),
            e(ds, "LBORRESU", "LB", "LBORRESU", [trim, enum("lb_unit_to_code")]),
            e(ds, "LBORNRLO", "LB", "LBORNRLO", [trim]),
            e(ds, "LBORNRHI", "LB", "LBORNRHI", [trim]),
            e(ds, "LBNRIND", "LB", "LBNRIND", [trim, enum("nrind_to_code")]),
        ]
    entries += [
        e("AE", ["AETERM", "AETERM2"], "AE", "AETERM",
          [{"op": "concat", "separator": "", "null_policy": "skip"}, {"op": "rulepack", "rule": "ascii-hyphen"}]),
        e("AE", "AESTDAT", "AE", "AESTDAT", [trim, dmy_un]),
        e("AE", "AEENDAT", "AE", "AEENDAT", [trim, dmy_un]),
        e("AE", "AESEV", "AE", "AESEV", [trim, enum("aesev_label_to_code")]),
        e("AE", "AESER", "AE", "AESER", [trim, enum("ny_codes")]),
        e("AE", "AEREL", "AE", "AEREL", [trim, enum("aerel_codes")]),
        e("AE", "AEACN", "AE", "AEACN", [trim, enum("acn_codes")]),
        e("AE", "AEOUT", "AE", "AEOUT", [trim, enum("out_codes")]),
        e("AE", "AESPID", "AE", "AESPID", [trim, cast_int]),
    ]
    for cb in ("AEONGO", "AESDTH", "AESHOSP", "AESLIFE", "AESDISAB", "AESCONG", "AESMIE"):
        entries.append(e("AE", cb, "AE", cb, [trim, enum("yn_to_boolean")]))
    # items added by approved design changes (valid on the casebook version that holds them, H-249)
    entries += [
        dict(e("AE", "AECONTRT", "AE", "AECONTRT", [trim, enum("ny_codes")]), design_change="DC-B_poor-01"),
        dict(e("SC", "SCEDU", "SC", "SCEDU", [trim, enum("scedu_codes")]), design_change="DC-B_poor-02"),
        dict(e("SC", "SCHAND", "SC", "SCHAND", [trim, enum("schand_codes")]), design_change="DC-B_poor-02"),
    ]
    if supplemental:
        # H-265 (docs/23 §3.7): DM.ETHOTH is carried RAW-exact in the dataset's supplemental form DMSUPP.
        entries.append(dict(e("DM", "ETHOTH", "DMSUPP", "ETHOTH", [{"op": "identity"}]),
                            design_change="DC-B_poor-04"))
    entries += [
        e("CM", "CMTRT", "CM", "CMTRT", [trim, {"op": "rulepack", "rule": "ascii-hyphen"}]),
        e("CM", "CMINDC", "CM", "CMINDC", [trim]),
        e("CM", "CMDOSE", "CM", "CMDOSE", [trim, cast_dec("CM", "CMDOSE")]),
        e("CM", "CMDOSU", "CM", "CMDOSU", [trim, enum("cmdosu_codes")]),
        e("CM", "CMDOSFRQ", "CM", "CMDOSFRQ", [trim, enum("freq_codes")]),
        e("CM", "CMROUTE", "CM", "CMROUTE", [trim, enum("route_codes")]),
        e("CM", "CMSTDAT", "CM", "CMSTDAT", [trim, dmy_un]),
        e("CM", "CMENDAT", "CM", "CMENDAT", [trim, dmy_un]),
        e("CM", "CMONGO", "CM", "CMONGO", [trim, enum("yn_to_boolean")]),
        e("CM", "CMPRIOR", "CM", "CMPRIOR", [trim, enum("yn_to_boolean")]),
    ]
    structure = [
        {"dataset": "DM", "form": "DM", "item_group": "DM", "event": {"constant": "SCR"},
         "event_group": {"constant": "SCR"}},
        {"dataset": "SV", "target": "event", "event": {"column": "EVENTOID", "map_enum": "event_oid_to_event"}},
        {"dataset": "VS", "form": "VS", "item_group": "VS",
         "event": {"column": "EVENTOID", "map_enum": "event_oid_to_event"}},
        {"dataset": "LB", "form": "LB", "item_group": "LB", "union_tag": "LB",
         "event": {"column": "VISIT", "map_enum": "visit_to_event"},
         "natural_key": ["SITEID", "SUBJID", "VISIT", "LBTESTCD", "ACCSNUM"],
         "sequence": {"level": "item_group", "order_by": ["LBDAT"], "design_order": "LBTESTCD"}},
        {"dataset": "LBLOC", "form": "LB", "item_group": "LB", "union_tag": "LBLOC",
         "event": {"column": "EVENTOID", "map_enum": "event_oid_to_event"}, "natural_key": ["RECORDID"],
         "sequence": {"level": "item_group", "order_by": ["LBDAT"], "design_order": "LBTESTCD"}},
        {"dataset": "AE", "form": "AE", "item_group": "AE", "event": {"constant": "LOGS"},
         "natural_key": ["RECORDID"], "sequence": {"level": "form", "order_by": ["FORMSEQ"]}},
        {"dataset": "CM", "form": "CM", "item_group": "CM", "event": {"constant": "LOGS"},
         "natural_key": ["RECORDID"], "sequence": {"level": "form", "order_by": ["FORMSEQ"]}},
        {"dataset": "SC", "form": "SC", "item_group": "SC", "event": {"constant": "SCR"},
         "event_group": {"constant": "SCR"}, "design_change": "DC-B_poor-02"},
    ]
    if supplemental:
        # H-265/H-266: the supplemental form of each dataset. DMSUPP carries DM.ETHOTH for every DM row
        # (DC-B_poor-04) and, with `row_scope = decided_supplemental`, the whole rows decided
        # LOAD_SUPPLEMENTAL (H-266). The other datasets' <FORM>SUPP forms (DC-B_poor-05) exist for the
        # decided rows only.
        structure.append({"dataset": "DM", "form": "DMSUPP", "item_group": "DMSUPP", "event": {"constant": "SCR"},
                          "event_group": {"constant": "SCR"}, "natural_key": ["RECORDID"],
                          "row_scope": "decided_supplemental", "design_change": "DC-B_poor-04"})
        structure.append({"dataset": "SV", "form": "SVSUPP", "item_group": "SVSUPP",
                          "event": {"column": "EVENTOID", "map_enum": "event_oid_to_event"},
                          "natural_key": ["RECORDID"], "row_scope": "decided_supplemental",
                          "design_change": "DC-B_poor-05"})
        structure.append({"dataset": "VS", "form": "VSSUPP", "item_group": "VSSUPP",
                          "event": {"column": "EVENTOID", "map_enum": "event_oid_to_event"},
                          "natural_key": ["RECORDID"], "row_scope": "decided_supplemental",
                          "design_change": "DC-B_poor-05"})
        structure.append({"dataset": "LB", "form": "LBSUPP", "item_group": "LBSUPP",
                          "event": {"column": "VISIT", "map_enum": "visit_to_event"},
                          "natural_key": ["SITEID", "SUBJID", "VISIT", "LBTESTCD", "ACCSNUM"],
                          "sequence": {"level": "form", "order_by": ["LBDTM", "LBTESTCD"]},
                          "row_scope": "decided_supplemental", "design_change": "DC-B_poor-05"})
        structure.append({"dataset": "AE", "form": "AESUPP", "item_group": "AESUPP",
                          "event": {"constant": "LOGS"}, "natural_key": ["RECORDID"],
                          "sequence": {"level": "form", "order_by": ["FORMSEQ"]},
                          "row_scope": "decided_supplemental", "design_change": "DC-B_poor-05"})
        structure.append({"dataset": "CM", "form": "CMSUPP", "item_group": "CMSUPP",
                          "event": {"constant": "LOGS"}, "natural_key": ["RECORDID"],
                          "sequence": {"level": "form", "order_by": ["FORMSEQ"]},
                          "row_scope": "decided_supplemental", "design_change": "DC-B_poor-05"})
        structure.append({"dataset": "SC", "form": "SCSUPP", "item_group": "SCSUPP",
                          "event": {"constant": "SCR"}, "event_group": {"constant": "SCR"},
                          "natural_key": ["RECORDID"], "row_scope": "decided_supplemental",
                          "design_change": "DC-B_poor-05"})
    t = {
        "schema": "crucible.mapping_template.v1",
        "template": "generic_odm/b-poor-xp301",
        "version": 1,
        "source_profile": "generic_odm",
        "form_set": "xp301-v-vault",
        "rulepack": "b_poor@1",
        "note": ("B_poor test template (docs/25 §4). Structural columns STUDYID, SITEID, SUBJID, EVENTSEQ, "
                 "FORMOID, FORMSEQ, IGOID, IGSEQ and the lab VISIT are keys, not data; RECORDID and ACCSNUM are on the "
                 "generic_odm closed list (TECHNICAL: provenance source_id, archive join key). "
                 "label_lookups=" + ("on" if label_lookups else "off (variant no_label_lookup)") + ". Entries marked "
                 "design_change apply on the casebook version that holds the approved addition. "
                 + ("H-265/H-266: DM.ETHOTH has no casebook item and is carried RAW-exact in the supplemental form "
                    "DMSUPP (DC-B_poor-04); rows a decision sends to the supplemental form (LOAD_SUPPLEMENTAL) are "
                    "carried whole in the dataset's <FORM>SUPP form (DC-B_poor-05) with SUPPREASON and SUPPSRCKEY; "
                    "no source column is declined and no row stays archive-only."
                    if supplemental else
                    "Variant no_sponsor_signoff: the pre-H-265 template, DM.ETHOTH is not mapped here.")),
        "source_profile_technical_list": list(TECHNICAL_LIST),
        "structure": structure,
        "entries": entries,
        "enums": enums,
        "design_changes": (["DC-B_poor-01", "DC-B_poor-02", "DC-B_poor-03", "DC-B_poor-04", "DC-B_poor-05"]
                           if supplemental else ["DC-B_poor-01", "DC-B_poor-02", "DC-B_poor-03"]),
        "not_mapped": ([{"dataset": "DM", "column": "ETHOTH", "item_oid": "ETHNIC_OTHER_TEXT",
                         "reason_code": "NO_TARGET_ITEM", "triage": "CLINICAL", "outcome": "SPONSOR_DECLINED",
                         "design_change": "DC-B_poor-04"}] if not supplemental else []) + [
            {"dataset": "CM", "column": "CMDOSTXT", "reason_code": "NO_TARGET_ITEM", "triage": "EMPTY",
             "outcome": "NO_INFORMATION"},
            {"dataset": "AE", "column": "AESERDEC", "reason_code": "NO_TARGET_ITEM", "triage": "REDUNDANT",
             "outcome": "NO_INFORMATION",
             "function": {"kind": "decode", "codelist": "NY", "of": "AE.AESER", "table": {"Y": "Yes", "N": "No"}}},
            {"dataset": "VS", "column": "LSTCHGDT", "reason_code": "NO_TARGET_ITEM", "triage": "TECHNICAL",
             "outcome": "NO_INFORMATION", "profile_list": "generic_odm technical list"},
        ] + [{"dataset": ds, "column": c, "reason_code": "NO_TARGET_ITEM", "triage": "TECHNICAL",
              "outcome": "NO_INFORMATION", "profile_list": "generic_odm technical list",
              "carried_as": "provenance source_id"}
             for ds in ("DM", "SV", "SC", "VS", "LBLOC", "AE", "CM", "LB") for c in
             [x.name for x in columns_of(ds)] if c in TECHNICAL_LIST and (ds, c) != ("VS", "LSTCHGDT")],
    }
    return t


# --------------------------------------------------------------------------------------------
# rulepack (docs/13 §2.2)
# --------------------------------------------------------------------------------------------
RULE_FILES = {
    "rules/001-date-dd-mon-yyyy.toml": '''id          = "date-dd-mon-yyyy"
version     = 1
class       = "date"
priority    = 100
detect      = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01]) (JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC) (\\\\d{4})$" }
parse       = { kind = "date", order = "dmy", month_names = "en-upper-3" }
locale      = "en-GB"
shape_total = true
''',
    "rules/002-date-dd-mon-yyyy-un.toml": '''id             = "date-dd-mon-yyyy-un"
version        = 1
class          = "date"
priority       = 110
detect         = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01]|UN) (JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC|UNK) (\\\\d{4})$" }
parse          = { kind = "date", order = "dmy", month_names = "en-upper-3", unknown_tokens = ["UN", "UNK"], unknown_parts = ["day", "month"] }
locale         = "en-GB"
shape_total    = true
''',
    "rules/010-date-dmy.toml": '''id          = "date-dmy"
version     = 1
class       = "date"
priority    = 200
detect      = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01])/(0[1-9]|1[0-2])/(\\\\d{4})$" }
parse       = { kind = "date", order = "dmy" }
ambiguity   = { conflicts_with = ["date-mdy"], on_conflict = "REPORT" }
locale      = "es-ES"
shape_total = false
''',
    "rules/011-date-mdy.toml": '''id          = "date-mdy"
version     = 1
class       = "date"
priority    = 201
detect      = { kind = "regex", pattern = "^(0[1-9]|1[0-2])/(0[1-9]|[12][0-9]|3[01])/(\\\\d{4})$" }
parse       = { kind = "date", order = "mdy" }
ambiguity   = { conflicts_with = ["date-dmy"], on_conflict = "REPORT" }
locale      = "en-US"
shape_total = false
''',
    "rules/020-sas-datetime-1960.toml": '''id          = "sas_datetime_1960"
version     = 1
class       = "timestamp"
priority    = 300
detect      = { kind = "numeric" }
parse       = { kind = "sas_datetime", epoch = "1960-01-01T00:00:00", unit = "seconds", zone = "site" }
shape_total = true
''',
    "rules/030-ascii-hyphen.toml": '''id          = "ascii-hyphen"
version     = 1
class       = "text"
priority    = 400
# B_poor BP-04: Unicode hyphens are replaced by U+002D (HYPHEN-MINUS); every replacement is reported.
detect      = { kind = "regex", pattern = "[\\\\x{2010}\\\\x{2011}\\\\x{2012}\\\\x{2013}\\\\x{2014}\\\\x{2015}\\\\x{2212}\\\\x{FE58}\\\\x{FE63}\\\\x{FF0D}]" }
replace     = { with = "-", report = "each" }
shape_total = true
''',
}
UNITS_TOML = '''# Exact conversions (docs/13 §5.1). Factors are exact decimals, never floats.
[[unit]]
canonical = "kg"
from      = "kg"
analyte   = "body_weight"
factor    = "1"
scale     = 1
rounding  = "HALF_EVEN"

[[unit]]
canonical = "kg"
from      = "LB"
analyte   = "body_weight"     # B_poor BP-21: site 003 records weight in pounds
factor    = "0.45359237"
scale     = 1
rounding  = "HALF_EVEN"

[[unit]]
canonical = "cm"
from      = "cm"
analyte   = "body_height"
factor    = "1"
scale     = 1
rounding  = "HALF_EVEN"

[[unit]]
canonical = "cm"
from      = "IN"
analyte   = "body_height"     # B_poor BP-21: site 003 records height in inches
factor    = "2.54"
scale     = 1
rounding  = "HALF_EVEN"

# No mmol/L -> mg/dL entry for glucose: B_poor BP-22 (no exact conversion is declared): the unit is added to
# LBUNIT by the codelist extension DC-B_poor-03 instead.
'''
SENTINELS_TOML = '''[global]
values = []

[global_pending]
values = []

[per_column]
"LBLOC.LBORRES" = ["ND", "-99"]   # B_poor BP-25 -> MAP_NULL (T2)
'''
RANGES_TOML = '''# Soft ranges declared by the human (docs/13 §5). Violations form a pattern (T4) until a policy decides.
[[range]]
column = "VS.SYSBP"          # item VSORRES_SYSBP
min    = "60"
max    = "250"
on_violation = "PATTERN"

[[range]]
column = "VS.PULSE"          # item VSORRES_PULSE
min    = "30"
max    = "200"
on_violation = "PATTERN"

[[range]]
column = "VS.WEIGHT"         # item VSORRES_WEIGHT, after conversion to kg
min    = "20"
max    = "300"
unit   = "kg"
on_violation = "PATTERN"
'''
ENUMS_TOML = '''# B_poor declares its enum tables in the mapping template (template/b_poor_generic_odm.json).
'''


def rulepack_files() -> dict[str, str]:
    files = dict(RULE_FILES)
    files["units.toml"] = UNITS_TOML
    files["sentinels.toml"] = SENTINELS_TOML
    files["ranges.toml"] = RANGES_TOML
    files["enums.toml"] = ENUMS_TOML
    rules = sorted(k for k in RULE_FILES)
    ids = []
    for k in rules:
        rid = next(line.split("=", 1)[1].strip().strip('"') for line in RULE_FILES[k].splitlines()
                   if line.startswith("id"))
        ids.append({"id": rid, "file": k, "sha256": sha256_bytes(RULE_FILES[k].encode("utf-8"))})
    import json

    manifest = {
        "name": "b_poor", "version": 1,
        "digest_note": "sha256 stands in for the BLAKE3 digest of docs/13 §2.2 (no BLAKE3 in the pinned environment)",
        "rules": ids, "order": [i["id"] for i in ids],
        "files": {k: sha256_bytes(files[k].encode("utf-8")) for k in ("units.toml", "sentinels.toml", "ranges.toml",
                                                                         "enums.toml")},
    }
    files["manifest.json"] = json.dumps(manifest, indent=2, ensure_ascii=False) + "\n"
    return files


# --------------------------------------------------------------------------------------------
# decisions.json
# --------------------------------------------------------------------------------------------
def cell_of(inst) -> list[dict]:
    r = inst.row
    return [{"dataset": r.ds, "xpt_row": r.xpt_row, "column": c} for c in inst.columns]


SPONSOR = {"role": "sponsor_data_owner", "identity": "test.sponsor1"}
OPERATOR = {"role": "Operator", "identity": "test.operator1"}
SUPERVISOR2 = {"role": "Supervisor", "identity": "test.supervisor2"}
DESIGNER = {"role": "study_designer", "identity": "vaultsim apply-design-change"}

RATIONALE = {
    "BP-03": "Source document checked; medication name re-typed in ASCII",
    "BP-05": "Exact duplicate of a loaded row (same RECORDID and every cell equal): NO_INFORMATION",
    "BP-07": "Subject key not in DM; the site names the right subject",
    "BP-09": "Event identified from the visit date of the subject's SV rows",
    "BP-12": "Value taken from the source document",
    "BP-13": "Numeric value read from the source document",
    "BP-14": "Start date confirmed with the site",
    "BP-16": "Full consent date confirmed with the signed consent form",
    "BP-18": "Shorter verbatim term agreed with the investigator (no truncation)",
    "BP-19": "Value with one decimal taken from the source document",
    "BP-22": "Unit typed as K; the value is in degrees Celsius",
    "BP-23": "Code confirmed with the site",
}


def decisions(st, instances, attrs, date_policy: bool = True, changes: list | None = None,
              sponsor_signoffs: bool = True) -> dict:
    from .outcomes import rejected_form_key

    rows = []
    for inst in instances:
        if inst.profile != "T5" or inst.decision.startswith("POLICY"):
            continue
        r = inst.row
        cells = cell_of(inst) if inst.columns != ["*"] else [{"dataset": r.ds, "xpt_row": r.xpt_row, "column": "*"}]
        d = {"defect": inst.bp, "cells": cells, "record_id": r.record_id, "subject": r.subject,
             "reason_code": inst.reason_code, "action": inst.decision, "value": inst.decision_value, **SUPERVISOR,
             "command": "crucible review-rows",
             "rationale": inst.note if inst.bp in ("BP-06", "BP-08") else RATIONALE.get(inst.bp, "")}
        if inst.decision == "SKIP":
            d["source_outcome"] = "NO_INFORMATION"
            d["proof"] = {"kind": "DUPLICATE_ROW", "identical_to_record_id": inst.extra["original_record_id"]}
        elif inst.decision == "SPONSOR_DECLINED":
            d["sponsor_signoff"] = inst.extra["sponsor_signoff"]
            d["command"] = "crucible intervene (ATTACH_SIGNOFF)"
        elif inst.decision == "LOAD_SUPPLEMENTAL":
            d["sponsor_signoff"] = inst.extra["sponsor_signoff"]
            d["command"] = "crucible review-rows"
        elif inst.decision.startswith("QUARANTINE"):
            d["action"] = "CORRECT"
            d["steps"] = [{"action": "QUARANTINE", "when": "GATE 2 review", "reason": "site asked for the value",
                           **SUPERVISOR},
                          {"action": "CORRECT", "when": "site answer, before sign-off 2", **SUPERVISOR},
                          {"action": "RELEASE_QUARANTINE", "when": "before sign-off 2", **SUPERVISOR}]
            d["children_parent_quarantined"] = sum(1 for rs in st.rows.values() for x in rs
                                                   if x.inherited == "PARENT_QUARANTINED")
        rows.append(d)
    # H-266: every held row of the two colliding subjects is decided LOAD_SUPPLEMENTAL (SPN-03): it is
    # loaded whole into the dataset's supplemental form beside the site's casebook.
    from .study import COLLISION_SUBJECTS
    for ds in st.rows:
        for r in st.rows[ds]:
            if r.subject not in COLLISION_SUBJECTS:
                continue
            rows.append({
                "defect": "BP-31",
                "cells": [{"dataset": ds, "xpt_row": r.xpt_row, "column": "*"}],
                "record_id": r.record_id, "subject": r.subject, "reason_code": "DEST_COLLISION",
                "action": "LOAD_SUPPLEMENTAL", "value": None, **SUPERVISOR,
                "command": "crucible review-rows",
                "rationale": "The subject already has a casebook in the target: the row is loaded whole into "
                             "the dataset's supplemental form beside it (H-266); the site's casebook is untouched",
                "sponsor_signoff": "SPN-03"})
    by = lambda bp: [i for i in instances if i.bp == bp]  # noqa: E731
    policies = []
    if date_policy:
        for site, order in (("002", "dmy"), ("003", "mdy")):
            policies.append({"id": f"POL-DATE-{site}", "defect": "BP-17", "kind": "date_policy",
                             "scope": {"dataset": "LBLOC", "column": "LBDAT", "site": site},
                             "rule": "date-dmy" if order == "dmy" else "date-mdy", "order": order,
                             "reason_code": "AMBIGUOUS_FORMAT", "profile": "T3",
                             "cells": sum(1 for i in by("BP-17") if i.row.site == site), **SUPERVISOR,
                             "signed_at": "sign-off 1"})
    uns = [i for i in instances if i.decision == "POLICY assign_unscheduled"]
    policies.append({
        "id": "POL-UNS", "defects": ["BP-08", "BP-10"], "kind": "CHANGE_OPS", "pattern": "HIERARCHY_INCOMPLETE",
        "operation": {"op": "assign_unscheduled", "event_group": "UNS", "event": "UNS",
                      "applies_to": "event_missing", "group_by": ["SUBJID", "EVENTOID"],
                      "event_date": {"SV": "SVSTDAT", "LBLOC": "LBDAT"}},
        "rows": [{"defect": i.bp, "dataset": i.row.ds, "xpt_row": i.row.xpt_row, "record_id": i.row.record_id,
                  "subject": i.row.subject, "legacy_visit": i.source_values.get("EVENTOID"),
                  "unscheduled_instance": i.row.egseq} for i in uns],
        "children_following_parents": sum(1 for ds in ("VS", "LB") for r in st.rows[ds] if r.uns),
        "original_visit_kept": "RAW shadow (__src_*) and legacy audit archive join key", **SUPERVISOR,
        "signed_at": "sign-off 1"})
    amendments = [
        {"id": "AMD-01", "defect": "BP-20", "pattern": "PAT-BP20", "reason_code": "OUT_OF_RANGE",
         "action": "ACCEPT", "profile_before": "T4", "profile_after": "T2",
         "cells": [c for i in by("BP-20") for c in cell_of(i)], **SUPERVISOR,
         "rationale": "Values confirmed against the source documents; clinically possible"},
        {"id": "AMD-02", "defect": "BP-21", "kind": "normalize_unit", "scope": {"dataset": "VS", "site": "003",
                                                                                "columns": ["WEIGHT", "HEIGHT"]},
         "units": "rulepack/units.toml", "conversions": ["LB -> kg (0.45359237)", "IN -> cm (2.54)"],
         "scale": 1, "rounding": "HALF_EVEN", "profile": "T2", "cells": 2 * len(by("BP-21")), **SUPERVISOR},
    ]
    rulepack_rules = [
        {"defect": "BP-04", "rule": "ascii-hyphen", "file": "rulepack/rules/030-ascii-hyphen.toml",
         "columns": ["AE.AETERM", "CM.CMTRT"], "cells": len(by("BP-04")), "profile": "T2", **SUPERVISOR},
        {"defect": "BP-25", "sentinels": "rulepack/sentinels.toml", "column": "LBLOC.LBORRES",
         "values": ["ND", "-99"], "action": "MAP_NULL", "cells": len(by("BP-25")), "profile": "T2", **SUPERVISOR},
    ]
    col = {i.bp: i for i in instances if i.bp in ("BP-38", "BP-39", "BP-40", "BP-41")}
    columns = []
    for bp in ("BP-38", "BP-39", "BP-40"):
        x = col[bp].extra
        columns.append({"defect": bp, "dataset": x["dataset"], "column": x["column"], "reason_code": "NO_TARGET_ITEM",
                        "triage": x["triage"], "source_outcome": "NO_INFORMATION", "action": "INTENTIONAL_DROP",
                        "proof": {"rows_checked": x["rows_checked"], "counter_examples": 0, "rule": x["proof"],
                                  **({"function": x["function"]} if "function" in x else {})},
                        **SUPERVISOR, "signed_at": "sign-off 2"})
    columns += [
        {"defect": "BP-41", "dataset": "AE", "column": "AECONTRT", "reason_code": "NO_TARGET_ITEM",
         "triage": "CLINICAL", "source_outcome": "NEW_ITEM", "design_change": "DC-B_poor-01", "action": "MAP",
         "target": {"form": "AE", "item_group": "AE", "item": "AECONTRT"}, **SUPERVISOR},
        {"defect": "BP-27", "dataset": "SC", "reason_code": "NO_TARGET_ITEM", "triage": "CLINICAL",
         "source_outcome": "NEW_ITEM", "design_change": "DC-B_poor-02", "action": "MAP",
         "rows": len(st.rows["SC"]), "target": {"form": "SC", "item_group": "SC", "items": ["SCEDU", "SCHAND"]},
         **SUPERVISOR},
    ]
    if sponsor_signoffs:
        # H-265: the 6 free-text values are loaded RAW-exact in the supplemental form DMSUPP (DC-B_poor-04).
        columns.append(
            {"defect": "BP-26", "dataset": "DM", "column": "ETHOTH", "reason_code": "NO_TARGET_ITEM",
             "triage": "CLINICAL", "source_outcome": "NEW_ITEM", "design_change": "DC-B_poor-04", "action": "MAP",
             "target": {"form": "DMSUPP", "item_group": "DMSUPP", "item": "ETHOTH"},
             "rows": len(st.rows["DM"]), "non_empty_cells": len(by("BP-26")), "raw_exact": True, **SUPERVISOR2})
    else:
        # variant no_sponsor_signoff: the pre-H-265 decline of DM.ETHOTH with its sponsor sign-off missing
        columns.append(
            {"defect": "BP-26", "dataset": "DM", "column": "ETHOTH", "item_oid": "ETHNIC_OTHER_TEXT",
             "reason_code": "NO_TARGET_ITEM", "triage": "CLINICAL", "source_outcome": "SPONSOR_DECLINED",
             "design_change": "DC-B_poor-04", "action": "SPONSOR_DECLINED", "non_empty_cells": len(by("BP-26")),
             "sponsor_signoff": None, **SUPERVISOR2})
    design_steps = []
    for ch in changes or []:
        cid = ch["change_id"]
        step = {"change_id": cid, "file": f"design_changes/{cid}.json", "dataset": ch["source_dataset"],
                "propose": {"command": "crucible design-change propose", **OPERATOR},
                "review": [], "export": {"command": "crucible design-change export", **OPERATOR}}
        for x in ch["items"]:
            rv = x["review"]
            e = {"item": f"{x['proposal']['form']}.{x['proposal']['item']}", "decision": rv["decision"],
                 "command": "crucible design-change review", "reauthentication": True, **SUPERVISOR2,
                 "sponsor_signoff": rv["sponsor_signoff_ref"]}
            if rv.get("self_approval_attempt"):
                e["refused_before"] = {"identity": "test.operator1", "role": "Supervisor",
                                       "result": "CAPABILITY_DENIED", "why": "the proposer never approves"}
            if rv["decision"] == "SPONSOR_DECLINED":
                e["destination"] = "SPONSOR_DECLINED"
                if not sponsor_signoffs:
                    e["sponsor_signoff"] = None
            step["review"].append(e)
        for x in ch["codelist_extensions"]:
            step["review"].append({"codelist_extension": f"{x['codelist']}.{x['code']}",
                                   "decision": x["review"]["decision"], "command": "crucible design-change review",
                                   "reauthentication": True, **SUPERVISOR2,
                                   "sponsor_signoff": x["review"]["sponsor_signoff_ref"]})
        approved = any(r["decision"] == "APPROVED" for r in step["review"])
        step["apply"] = ({"command": f"vaultsim apply-design-change design_changes/{cid}.json --db <vault.db>",
                          **DESIGNER} if approved else None)
        step["verify"] = ({"command": "crucible design-change verify", "expected": "EXACT", **OPERATOR}
                          if approved else None)
        design_steps.append(step)
    # H-265: the main set declines no column. SPN-01 (the decline of DM.ETHOTH) exists in the
    # variant no_sponsor_signoff only, where DC-B_poor-04 is reviewed SPONSOR_DECLINED.
    sponsor = [
        {"id": "SPN-02", "defect": "BP-06", "subject_of_decision": "LB invalid repeat sample (1 row)",
         "decision": "LOAD_SUPPLEMENTAL", "rows_outcome": "LOADED_CREATED",
         "rationale": "The sponsor confirms an invalid repeat sample: the casebook keeps the valid row and the "
                      "invalid repeat is loaded whole into the supplemental form LBSUPP"},
        {"id": "SPN-03", "defect": "BP-31", "subject_of_decision": "rows of XP301-001-9001 and XP301-001-9002 held "
                                                                     "with DEST_COLLISION",
         "decision": "LOAD_SUPPLEMENTAL", "rows_outcome": "LOADED_CREATED",
         "rationale": "The site's casebooks are never overwritten; the legacy rows are added to the existing "
                      "subject in the supplemental forms (H-266)"},
    ] + [{"id": f"SPN-DC-{n:02d}", "design_change": f"DC-B_poor-{n:02d}", "decision": "APPROVED"} for n in (1, 2, 3, 4, 5)]
    if not sponsor_signoffs:
        sponsor = [{"id": "SPN-01", "defect": "BP-26", "subject_of_decision": "DM.ETHOTH (6 non-empty cells)",
                    "decision": "SPONSOR_DECLINED", "design_change": "DC-B_poor-04",
                    "rows_outcome": "ARCHIVED_ONLY"}] + [x for x in sponsor if x["id"] not in ("SPN-DC-04", "SPN-DC-05")]
    for x in sponsor:
        x.update(SPONSOR)
        x["command"] = "crucible intervene ATTACH_SIGNOFF"
        x["external"] = True
    holds = [
        {"defect": "BP-31", "subjects": ["XP301-001-9001", "XP301-001-9002"], "load_hold": "DEST_COLLISION",
         "resolution": "LOAD_SUPPLEMENTAL", "sponsor_signoff": "SPN-03", "at": "before the close act", **RELEASE},
        {"defect": "BP-32", "form_key": rejected_form_key(), "outcome": "DEST_REJECTED",
         "dependent_hold": "PARENT_NOT_LOADED", "resolution": "CORRECTIVE_CHILD_LOAD",
         "child_run": "run_3 (load 3: the VS form and its 18 LB item groups, no inject)", "at": "before the close act",
         **RELEASE},
    ]
    return {
        "set": "B_poor",
        "format": "crucible-testdata-decisions",
        "format_version": 2,
        "note": ("Scripted human decisions (docs/25 §4.3, H-249, H-250). The harness applies them through the normal "
                 "commands as the named test identities; values are target wire values (docs/23 §4.1). SKIP only "
                 "for NO_INFORMATION rows; nothing QUARANTINED, HELD or DEST_REJECTED at close."),
        "project_config": {"max_manual_review_records": 50, "max_new_items_per_study": 10},
        "identities": IDENTITIES + [{"identity": "test.supervisor2", "role": "Supervisor"},
                                    {"identity": "test.sponsor1", "role": "sponsor_data_owner", "external": True}],
        "plan_declarations": {
            "did_not_occur": [{"site": st.site_of[s], "subject": s, "event": e, "dno_reason": reason,
                               "basis": "scheduled event with no SV row"} for s, e, reason in st.dno],
            "load_dependencies": [{
                "id": "DEP-LB-VS", "dependent": {"source": "LB", "union_tag": "LB", "form": "LB", "item_group": "LB"},
                "depends_on": {"form": "VS", "same_subject": True, "same_event": True},
                "effect": "the dependent item groups go in a later load and are held with PARENT_NOT_LOADED when the "
                          "VS form they depend on is rejected",
                "rationale": "The sponsor reviews each visit's central laboratory results together with the same "
                             "visit's vital signs", **SUPERVISOR, "signed_at": "sign-off 1"}],
            "query_status_map": {"table": "legacy_query_status", "OPEN": "1", "ANSWERED": "2", "CLOSED": "3",
                                 "not_mapped": ["CANCELLED", "DELETED"]},
            "source_freeze_ref": "MANIFEST.json files source/* (sha256)",
        },
        "policies": policies,
        "amendments": amendments,
        "rulepack_rules": rulepack_rules,
        "column_decisions": columns,
        "design_changes": design_steps,
        "row_decisions": rows,
        "sponsor_decisions": sponsor,
        "load_holds": holds,
        "signoffs": [
            {"signoff": "sign-off 1", **SUPERVISOR, "covers": ["plan", "policies", "load_dependencies"],
             "given_again_after": [s["change_id"] for s in design_steps if s["apply"]]},
            {"signoff": "sign-off 2", **RELEASE, "covers": ["exclusion_register", "row_decisions", "patterns",
                                                            "lineage_root_ab"],
             "requires": ["no NEW_ITEM unapplied", "no sponsor decision pending", "quarantine 0"]},
        ],
    }


def strip_date_policy(dec: dict) -> dict:
    d = copy.deepcopy(dec)
    d["policies"] = [p for p in d["policies"] if p.get("defect") != "BP-17"]
    d["note"] += " Variant no_date_policy: the per-site LBLOC date policies are removed (BP-17)."
    return d


def template_hash(t: dict) -> str:
    return jcs_sha256(t)


_ = ITEM_COLUMNS  # imported for the template's column list consistency checks in tests
