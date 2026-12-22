"""C_massive: study XP-301, the reference case at scale (docs/25 §5; docs/10 §0.3).

Output (docs/25 §6.1)::

    C_massive/
      marginals.json  template/  rulepack/  decisions.json  inject/reject.json
      design_changes/DC-C-01.json  DOCS10_SYNC.md
      seed.json  MANIFEST.json  EXPECTED.json                    (committed)
      source/  inspect.db                                        (regenerated only)

Phase A (``model.build_plan``) constructs the study and every injected pattern exactly; phase B
(``write``) streams the package. Every binding figure of docs/25 §5.1 is asserted before the files are
written (``model.check_plan``) and again from the written files (``EXPECTED.json`` + tests).

Set ``CRUCIBLE_C_MASSIVE_NO_INSPECT=1`` to skip ``inspect.db`` (it is the slowest step; the manifest
then lacks it and ``verify`` reports it missing).
"""

from __future__ import annotations

import os
import time
from pathlib import Path

from ... import design as D
from ...determinism import jcs_sha256, remove_tree, sha256_bytes, write_bytes, write_json, write_text
from ...expected import final_row_status_counts, new_expected, pair_entry, profile_counts, write_expected
from ...manifest import write_manifest
from ...paths import set_dir
from ...seeds import Seeds
from ...ct import resolve as ct_resolve
from ...writers.csvs import write_attributes_csv, write_queries_csv
from ...writers.inspect_db import build_inspect_db
from . import model as M
from . import target as T
from . import docs_sync
from . import write as W
from .marginals import MARGINALS_PATH, learn_marginals, load_marginals  # noqa: F401  (CLI entry point)
from .oracle import run_oracle  # noqa: F401  (resident harness entry point, H-253)

SET_NAME = "C_massive"
# Resident run (H-253): C_massive is the third migration; the resident is at casebook version 7 when it starts
# (1 + DC-A-01 + DC-B_poor-01..05) and DC-C-01 makes it 8. tests/test_resident.py checks these against
# RESIDENT_EXPECTED.json.
RESIDENT_STEP, RESIDENT_BASE_VERSION = 3, 7
REGENERATED_ONLY: tuple[str, ...] = ("source", "inspect.db")


def plan(m: dict | None = None) -> tuple[Seeds, M.Plan]:
    """Phase A only (seconds): the full study model, for tests and for ``build``."""
    seeds = Seeds(SET_NAME)
    if m is None:
        m, _ = load_marginals()
    p = M.build_plan(seeds, m)
    M.check_plan(p)
    return seeds, p


# ------------------------------------------------------------------------------------------------
# side files
# ------------------------------------------------------------------------------------------------
RULEPACK_NAME, RULEPACK_VERSION = "xp301", 4
SENTINELS_TOML = """# C_massive rulepack: sentinels (docs/13 §4). Columns qualified as object.name (unique in the extract).
[global]
values = []

[per_column]
"LB.LBORRES" = ["ND", "-99"]
"LBLOC.LBORRES" = ["ND", "-99"]
"""
UNITS_TOML = """# Exact conversions (docs/13 §5.1). XP-301 pattern P-024: weight recorded in pounds at 3 sites.
[[unit]]
canonical = "kg"
from      = "lb"
analyte   = "body_weight"
factor    = "0.45359237"
scale     = 1
rounding  = "HALF_EVEN"
"""
RANGES_TOML = """# Ranges declared by the human (docs/13 §5). XP-301 pattern P-025.
[[range]]
column = "VS.WEIGHT"
min    = "20"
max    = "300"
unit   = "kg"
on_violation = "PATTERN"
"""
# (file, id, priority, text): rules of docs/13 §3; order = ascending priority, ties by id (§3.1)
RULES = [
    ("rules/005-sas-datetime-1960.toml", "sas_datetime_1960", 50,
     """# SAS datetime: seconds since 1960-01-01T00:00:00 (docs/13 §3.3); LB.LBDTM of the central-lab transfer
id          = "sas_datetime_1960"
version     = 1
class       = "timestamp"
priority    = 50
detect      = { kind = "sas_numeric", formats = ["DATETIME", "E8601DT"] }
parse       = { kind = "sas_datetime", epoch = "1960-01-01T00:00:00" }
locale      = "none"
shape_total = true
"""),
    ("rules/010-ascii-hyphen.toml", "ascii_hyphen", 100,
     """# Unicode hyphens U+2010, U+2011, U+2013, U+2212 -> U+002D (docs/25 §5.3, T2; each replacement reported)
id          = "ascii_hyphen"
version     = 1
class       = "text"
priority    = 100
detect      = { kind = "regex", pattern = "[\\\\u2010\\\\u2011\\\\u2013\\\\u2212]" }
parse       = { kind = "replace", to = "-" }
locale      = "none"
shape_total = true
"""),
    ("rules/015-date-iso.toml", "date-iso", 150,
     """# ISO dates yyyy-mm-dd (LBLOC at the one site with a newer system, docs/10 §0.3.2)
id          = "date-iso"
version     = 1
class       = "date"
priority    = 150
detect      = { kind = "regex", pattern = "^(\\\\d{4})-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$" }
parse       = { kind = "date", order = "ymd" }
locale      = "none"
shape_total = true
"""),
    ("rules/020-date-dmon-y-un.toml", "date-dmon-y-un", 190,
     """# Legacy CRF dates 'DD MON YYYY' with unknown parts UN / UNK (docs/13 §3.2)
id             = "date-dmon-y-un"
version        = 1
class          = "date"
priority       = 190
detect         = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01]|UN) (JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC|UNK) (\\\\d{4})$" }
parse          = { kind = "date", order = "dmy", month = "MON", unknown_tokens = ["UN", "UNK"], unknown_parts = ["day", "month"] }
locale         = "en-GB"
shape_total    = false
"""),
    ("rules/030-date-dmy.toml", "date-dmy", 200,
     """# Local-lab dates dd/mm/yyyy (P-017: ambiguous with mm/dd; resolved by the per-site policy, T3)
id          = "date-dmy"
version     = 1
class       = "date"
priority    = 200
detect      = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01])/(0[1-9]|1[0-2])/(\\\\d{4})$" }
parse       = { kind = "date", order = "dmy" }
ambiguity   = { conflicts_with = ["date-mdy"], on_conflict = "REPORT" }
locale      = "en-GB"
shape_total = false
"""),
    ("rules/031-date-mdy.toml", "date-mdy", 210,
     """# mm/dd/yyyy: the competing reading of P-017 (feeds the ambiguity census, docs/13 §3.1)
id          = "date-mdy"
version     = 1
class       = "date"
priority    = 210
detect      = { kind = "regex", pattern = "^(0[1-9]|1[0-2])/(0[1-9]|[12][0-9]|3[01])/(\\\\d{4})$" }
parse       = { kind = "date", order = "mdy" }
ambiguity   = { conflicts_with = ["date-dmy"], on_conflict = "REPORT" }
locale      = "en-US"
shape_total = false
"""),
]


def _toml_str(v: str) -> str:
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'


def enums_toml() -> str:
    """``enums.toml`` (docs/13 §2.2): the enum synonym tables, the same as the template's ``enums``."""
    out = ["# Enum synonym tables (docs/13 §2.2): value as entered -> design code. Controlled terms only (no PHI).", ""]
    for name, table in sorted(T.ENUMS.items()):
        out.append(f"[{name}]")
        for k, v in sorted(table.items()):
            out.append(f"{_toml_str(k)} = {_toml_str(v)}")
        out.append("")
    return "\n".join(out)


def write_rulepack(root: Path) -> list[str]:
    """``rulepack/`` in the layout of docs/13 §2.2: ``manifest.json``, ``rules/``, ``units.toml``,
    ``sentinels.toml``, ``enums.toml``, ``ranges.toml``. Digests are SHA-256 (BLAKE3 is not in the
    pinned test-data environment)."""
    files = {"sentinels.toml": SENTINELS_TOML, "units.toml": UNITS_TOML, "ranges.toml": RANGES_TOML,
             "enums.toml": enums_toml()}
    for name, _, _, text in RULES:
        files[name] = text
    for name, text in files.items():
        write_text(root / "rulepack" / name, text)
    order = [rid for _, rid, _, _ in sorted(RULES, key=lambda r: (r[2], r[1].encode()))]
    manifest = {
        "name": RULEPACK_NAME, "version": RULEPACK_VERSION, "digest": "sha256",
        "rules": [{"id": rid, "file": name, "priority": pr,
                   "sha256": sha256_bytes(text.encode("utf-8"))} for name, rid, pr, text in RULES],
        "order": order,
        "files": {n: sha256_bytes(t.encode("utf-8")) for n, t in sorted(files.items()) if not n.startswith("rules/")},
        "note": "C_massive rulepack (docs/25 §6.1) in the layout of docs/13 §2.2. Test data: not encrypted, "
                "carries no PHI (synthetic study).",
    }
    write_json(root / "rulepack" / "manifest.json", manifest)
    return ["manifest.json", *sorted(files)]


def decisions(p: M.Plan) -> dict:
    uns_of = {o["_row"]: u for u in M.uns_instances(p) for o in u["rows"]}
    orph = []
    for o in p.orphans:
        d = {"dataset": "LBLOC", "xpt_row": o["_row"], "record_id": o["RECORDID"], "subject": o["SUBJID"],
             "legacy_event": o["EVENTOID"], "category": o["_orphan"], "decision": o["_decision"]}
        if o["_decision"] == "CORRECT":
            d["corrected"] = {"column": "EVENTOID", "event": o["_correct_event"]}
        else:
            u = uns_of[o["_row"]]
            d["placed"] = {"event_group": u["event_group"], "event_group_seq": u["event_group_seq"],
                           "event": u["event"], "event_date": u["event_date"], "policy": "P-026"}
        orph.append(d)
    lbloc_sites = p.roles["lbloc"]
    obs = T.ethoth_observed(p)
    return {
        "set": SET_NAME,
        "note": "Scripted human decisions (docs/25 §4.3, §6.1). Roles follow docs/10 §0.3.6. No row is skipped and "
                "no clinical column is dropped (H-249, H-250).",
        "decisions": [
            {"id": "P-017", "kind": "policy", "decision": "CHANGE_OPS", "op": "date-dmy",
             "scope": {"dataset": "LBLOC", "column": "LBDAT", "sites": [s for s in lbloc_sites if s != p.roles["iso"]]},
             "iso_site": p.roles["iso"], "profile": "T3", "role": "Supervisor", "when": "GATE 2, before sign-off 1"},
            {"id": "DC-C-01", "kind": "design_change", "file": "design_changes/DC-C-01.json",
             "source": {"dataset": "DM", "column": "ETHOTH", "item_oid": "ETHNIC_OTHER_TEXT"},
             "gate2_reason_code": "NO_TARGET_ITEM", "triage": "CLINICAL", "outcome": "NEW_ITEM",
             "proposal": {"form": "DM", "item_group": "DM", "item": "ETHOTH", "label": T.ETHOTH_LABEL,
                          "type": "text", "length": obs["max_length"], "required": False, "rules": []},
             "proposed_by": {"role": "Operator", "account": "DOM\\jbolado"},
             "review": {"decision": "APPROVED", "role": "Supervisor", "account": "DOM\\asanz",
                        "capability": "APPROVE_DESIGN_CHANGE", "reauthentication": True},
             "external_signoff": {"role": "sponsor_data_owner", "reference": "DM-XP301-04-DC1"},
             "design_sink": "vaultsim apply-design-change",
             "casebook_version": {"standalone": {"base": 1, "applied": 2},
                                  "resident": {"base": RESIDENT_BASE_VERSION,
                                               "applied": RESIDENT_BASE_VERSION + 1,
                                               "rule": "base = the resident's current version (after A_control "
                                                       "and B_poor); applied = base + 1"}},
             "verification": "EXACT", "then": "re-baseline, GATE 2 re-run, sign-off 1 again on the diff"},
            {"id": "P-024", "kind": "amendment", "amendment": "amd_1", "decision": "CHANGE_OPS",
             "op": "normalize_unit", "params": {"from": "lb", "to": "kg", "factor": "0.45359237", "scale": 1,
                                                "rounding": "HALF_EVEN"},
             "scope": {"dataset": "VS", "column": "WEIGHT", "sites": p.roles["p024"]}, "profile": "T4 -> T2",
             "role": "Supervisor", "when": "GATE 3 -> amendment"},
            {"id": "P-025", "kind": "amendment", "amendment": "amd_1", "decision": "ACCEPT",
             "reason": "DOMAIN_KNOWLEDGE", "scope": {"dataset": "VS", "column": "WEIGHT", "range_kg": ["20", "300"]},
             "profile": "T4 -> T2", "role": "Supervisor", "when": "GATE 3 -> amendment"},
            {"id": "P-026", "kind": "amendment", "amendment": "amd_1", "decision": "CHANGE_OPS",
             "op": "assign_unscheduled",
             "params": {"event_group": M.UNS_EVENT, "event": M.UNS_EVENT, "applies_to": "event_missing",
                        "group_by": ["LBLOC.EVENTOID", "LBLOC.LBDAT"], "event_date": "LBLOC.LBDAT"},
             "scope": {"dataset": "LBLOC", "reason_code": "HIERARCHY_INCOMPLETE", "rows": M.ORPHAN_UNS},
             "profile": "T5 -> T2", "role": "Supervisor", "when": "GATE 3 -> amendment (docs/21 §0.7, H-250)"},
            {"id": "ORPHANS", "kind": "review-rows", "reason_code": "HIERARCHY_INCOMPLETE",
             "assign_unscheduled": M.ORPHAN_UNS, "correct": M.ORPHAN_CORRECT, "skip": 0, "rows": orph,
             "role": "Operator (CORRECT interventions), Supervisor (policy P-026, sign-off 2)"},
            {"id": "DM.AGE", "kind": "column", "decision": "NO_INFORMATION", "triage": "REDUNDANT",
             "function": T.AGE_FUNCTION, "counter_examples": 0,
             "note": "AGE is set by the design (rule R01); the legacy value is archived and compared as a rule effect",
             "role": "Supervisor (sign-off 2)"},
            {"id": "FORM_LEVEL_QUERIES", "kind": "override", "decision": "ACCEPT", "reason": "REGULATORY",
             "reason_code": "QUERY_NOT_TRANSFERABLE", "count": M.QUERY_FORM_LEVEL, "register": True,
             "role": "Supervisor"},
            {"id": "DNO_EVENTS", "kind": "plan", "decision": "did_not_occur",
             "scope": "scheduled events with no SV row (docs/04 §2.17.3)", "count": M.N_DNO,
             "reason": {"after_dropout": "DISC", "otherwise": "MISSED"}},
            {"id": "LOAD_DEPENDENCY", "kind": "plan", "decision": "declare",
             "dependency": "post-Baseline LB item groups with LBTESTCD = CREAT depend on the subject's BL VS form "
                           "(docs/23 §2.3)", "role": "Supervisor (sign-off 1)"},
            {"id": "RUN_3", "kind": "corrective_child_run", "run": "run_3", "parent_run": "run_2", "load": "L4",
             "fix": "the destination-side setting that rejected the 6 Baseline VS forms is fixed by the study team "
                    "before L4 (scripted: run_3 loads without the reject inject)",
             "sends": {"VS_forms": len(p.rejected), "LB_item_groups": len(p.held)},
             "not_resent": M.TOTAL_ROWS - len(p.rejected) - len(p.held), "role": "Operator, Supervisor"},
        ],
    }


def write_side_files(root: Path, p: M.Plan, marginals_raw: bytes) -> None:
    write_bytes(root / "marginals.json", marginals_raw)
    write_json(root / "template" / "mapping_template.json", T.template())
    write_rulepack(root)
    write_json(root / "decisions.json", decisions(p))
    write_json(root / "design_changes" / f"{T.DC_ID}.json", T.design_change(p, 1))
    write_json(root / "inject" / "reject.json", {
        "description": "C_massive / XP-301: the target rejects the Baseline VS form of 6 subjects in run_2 "
                       "(docs/25 §5.1). vaultsim lists only their own item groups as Failed-Parent; CRUCIBLE's plan "
                       "holds the 23 dependent LB item groups (PARENT_NOT_LOADED). run_3 loads without this file.",
        "reject": [key for _, key in p.rejected],
    })


# ------------------------------------------------------------------------------------------------
# injections (inspect.db table) and EXPECTED.json
# ------------------------------------------------------------------------------------------------
INJ_COLS = ["seq", "kind", "dataset", "xpt_row", "column", "value", "detail"]


def injections(p: M.Plan) -> list[list]:
    out = []

    def add(kind, ds, row, col, value, detail=""):
        out.append([kind, ds, row, col, value, detail])

    for o in p.orphans:
        add("ORPHAN_HIERARCHY_INCOMPLETE", "LBLOC", o["_row"], "EVENTOID", o["EVENTOID"],
            f"{o['_orphan']}; decision {o['_decision']}"
            + (f" -> {o['_correct_event']}" if o["_decision"] == "CORRECT" else ""))
    for ds in M.CRF_DATASETS:
        for r in p.rows[ds]:
            n = r["_row"]
            if r.get("_p017"):
                add("P-017", ds, n, "LBDAT", r["LBDAT"], "AMBIGUOUS_FORMAT dd/mm vs mm/dd")
            if r.get("_p024"):
                add("P-024", ds, n, "WEIGHTU", r["WEIGHTU"], f"WEIGHT {r['WEIGHT']} lb")
            if r.get("_p025"):
                add("P-025", ds, n, "WEIGHT", r["WEIGHT"], "OUT_OF_RANGE [20, 300] kg")
            if r.get("_r03"):
                add("R03_EFFECT", ds, n, "SYSBP", r["SYSBP"], f"DIABP {r['DIABP']}: system query after load")
            if r.get("_r05"):
                add("R05_EFFECT", ds, n, "TEMP", r["TEMP"], f"unit {r['TEMPU']}: system query after load")
            if r.get("_sentinel"):
                add("SENTINEL", ds, n, "LBORRES", r["LBORRES"], "rulepack sentinel -> MAP_NULL (T2)")
            if r.get("_aesev_label"):
                add("AESEV_LABEL", ds, n, "AESEV", r["AESEV"], "template map_enum")
            if r.get("_partial"):
                add("PARTIAL_DATE", ds, n, r["_partial"], r[r["_partial"]], "allowed by the design (T1)")
            if r.get("_hyphen"):
                col = "AETERM" if ds == "AE" else "CMTRT"
                add("UNICODE_HYPHEN", ds, n, col, r[col], "rulepack ascii_hyphen (T2)")
            if ds == "DM":
                if r["ETHOTH"]:
                    add("NO_TARGET_ITEM", ds, n, "ETHOTH", r["ETHOTH"],
                        "ETHNIC_OTHER_TEXT: CLINICAL -> NEW_ITEM, design change DC-C-01 (carried)")
                if r["SITEID"] in p.roles["labels"]:
                    add("DM_LABELS", ds, n, "SEX,RACE", f"{r['SEX']},{r['RACE']}", "template map_enum")
                s = p.subjects[r["_s"]]
                if s.age_legacy != s.age_r01:
                    add("AGE_DIFFERS_FROM_R01", ds, n, "AGE", r["AGE"], f"R01 gives {s.age_r01}")
    for s, key in p.rejected:
        r = next(x for x in s.rows["VS"] if x["EVENTOID"] == "BL")
        add("REJECTED_AT_LOAD", "VS", r["_row"], "", key, f"vaultsim inject reject; {s.rejected_k} held CREAT")
    for s, ev, pi, li in p.held:
        add("HELD_PARENT_NOT_LOADED", "LB", li + 1, "LBTESTCD", "CREAT", f"{s.sid} {ev}")
    for i in sorted(p.lb_synonym):
        add("LB_UNIT_SYNONYM", "LB", i + 1, "LBORRESU", "", "template map_enum")
    for i in sorted(p.lb_sentinel):
        add("SENTINEL", "LB", i + 1, "LBORRES", p.lb_sentinel[i], "rulepack sentinel -> MAP_NULL (T2)")
    return [[n, *r] for n, r in enumerate(out, start=1)]


def _defect_rows(p: M.Plan) -> dict:
    """Rows carrying at least one injected defect (binding or background; docs/25 §5.3 acceptance)."""
    out = {}
    lab = set(p.roles["labels"])
    out["DM"] = sum(1 for r in p.rows["DM"] if r["ETHOTH"] or r["SITEID"] in lab)
    out["SV"] = 0
    out["VS"] = sum(1 for r in p.rows["VS"] if r.get("_p024") or r.get("_p025"))
    out["LB"] = len(p.lb_synonym | set(p.lb_sentinel))
    out["LBLOC"] = sum(1 for r in p.rows["LBLOC"] if "_orphan" in r or r.get("_p017") or r.get("_sentinel"))
    for ds in ("AE", "CM"):
        out[ds] = sum(1 for r in p.rows[ds] if r.get("_aesev_label") or r.get("_partial") or r.get("_hyphen"))
    return out


def build_expected(p: M.Plan, design_sha: str, xpt_rows: dict, lb: dict, odm: dict, qmsgs, attrs) -> dict:
    exp = new_expected(SET_NAME, design_sha)
    rows = {**{ds: xpt_rows[ds] for ds in M.CRF_DATASETS}, "LB": lb["rows"]}
    order = ["DM", "SV", "VS", "LB", "LBLOC", "AE", "CM"]
    ncols = {ds: len(M.STRUCT) + len(M.ITEMS[ds]) for ds in M.CRF_DATASETS}
    ncols["LB"] = len(M.LB_COLUMNS)
    exp["source"]["datasets"] = {ds: {"rows": rows[ds], "columns": ncols[ds], "cells": rows[ds] * ncols[ds]}
                                 for ds in order}
    exp["source"]["total_rows"] = sum(rows.values())
    exp["source"]["total_cells"] = sum(rows[ds] * ncols[ds] for ds in order)
    c_odm = odm["counts"]
    exp["source"]["odm"] = {"item_data": c_odm["item_data"], "audit_records": c_odm["audit_records"],
                            "signatures": c_odm["signatures"], "subjects": c_odm["subjects"], "study_events": c_odm["study_events"],
                            "forms": c_odm["forms"], "item_groups": c_odm["item_groups"], "by_transaction": c_odm["by_transaction"],
                            "inserts": odm["inserts"], "updates": odm["updates"],
                            "audit_records_by_dataset": odm["audit_by_dataset"],
                            "inserts_by_dataset": odm["inserts_by_dataset"],
                            "signatures_by_dataset": odm["signatures_by_dataset"],
                            "signature_level": "FORM", "signed_casebooks": M.SIGNED_CASEBOOKS,
                            "unsigned_casebooks": M.N_SUBJECTS - M.SIGNED_CASEBOOKS,
                            "log_forms_event_oid": "LOGS"}
    by_status = {}
    for t in p.queries:
        if t["level"] != "FORM":
            by_status[t["final"]] = by_status.get(t["final"], 0) + 1
    by_level = {lv: sum(1 for t in p.queries if t["level"] == lv) for lv in ("ITEM", "EVENT", "FORM")}
    exp["source"]["queries"] = {"threads": len(p.queries), "messages": len(qmsgs), "by_level": by_level,
                                "carried_by_final_status": dict(sorted(by_status.items()))}
    by_attr = {}
    for a in attrs:
        by_attr[a.ATTRIBUTE] = by_attr.get(a.ATTRIBUTE, 0) + 1
    exp["source"]["attributes"] = len(attrs)
    exp["source"]["attributes_by_kind"] = {"SDV": by_attr.get("SDV", 0), "FREEZE": by_attr.get("FREEZE", 0),
                                           "LOCK": 0}

    # --- item values in B and loaded
    lab = set(p.roles["labels"])
    uns = M.uns_instances(p)
    n_uns = len(uns)
    vals = {ds: sum(T.VALUES[ds](r) for r in p.rows[ds]) for ds in ("DM", "VS", "LBLOC", "AE", "CM")}
    vals["LB"] = lb["values"]
    rej_rows = [next(x for x in s.rows["VS"] if x["EVENTOID"] == "BL") for s, _ in p.rejected]
    rejected_values = sum(T.values_vs(r) for r in rej_rows)
    held_values = lb["held_values"]
    total_values = sum(vals.values())
    ethoth_values = sum(1 for r in p.rows["DM"] if r["ETHOTH"])
    uns_values = sum(T.values_lbloc(r) for u in uns for r in u["rows"])
    n_forms = {"DM": M.N_SUBJECTS, "VS": M.N_OCCURRED, "LB": M.N_OCCURRED + n_uns, "AE": M.ROWS["AE"],
               "CM": M.ROWS["CM"]}
    n_igs = {"DM": M.N_SUBJECTS, "VS": M.N_OCCURRED, "LB": M.ROWS["LB"] + M.ROWS["LBLOC"], "AE": M.ROWS["AE"],
             "CM": M.ROWS["CM"]}
    logs_events = sum(1 for s in p.subjects if s.rows["AE"] or s.rows["CM"])
    exp["package"]["per_level"] = {
        "subjects": M.N_SUBJECTS, "events_occurred": M.N_OCCURRED, "events_dno": M.N_DNO,
        "events_unscheduled": n_uns, "events_logs": logs_events, "event_dates": M.N_OCCURRED + n_uns,
        "forms": sum(n_forms.values()), "item_groups": sum(n_igs.values()), "item_values": total_values}
    exp["package"]["casebook_version"] = {"standalone": "2", "resident": str(RESIDENT_BASE_VERSION + 1)}
    exp["package"]["forms_by_form"] = n_forms
    exp["package"]["item_groups_by_form"] = n_igs
    exp["package"]["unscheduled"] = {
        "event_group": M.UNS_EVENT, "instances": n_uns, "lb_forms": n_uns,
        "lb_item_groups": sum(len(u["rows"]) for u in uns), "item_values": uns_values,
        "rule": "assign_unscheduled (docs/21 §0.7): one UNS instance per (subject, legacy visit, collection date); "
                "event_group_seq per subject by event date; item-group sequences by assign_sequence (docs/21 "
                "§0.6 rule 3: LBDAT, LBTESTCD codelist order, natural key, union_tag)",
        "instances_list": [{"subject": u["subject"], "event_group_seq": u["event_group_seq"],
                            "event_date": u["event_date"], "legacy_event": u["legacy_event"],
                            "xpt_rows": [r["_row"] for r in u["rows"]]} for u in uns]}
    exp["package"]["item_values_by_pair"] = {"DM->DM": vals["DM"], "VS->VS": vals["VS"], "LB->LB": vals["LB"],
                                             "LBLOC->LB": vals["LBLOC"], "AE->AE": vals["AE"], "CM->CM": vals["CM"]}
    exp["package"]["item_values_detail"] = {"DM.ETHOTH": ethoth_values, "LBLOC rows placed in UNS": uns_values}
    exp["package"]["item_value_rule"] = (
        "non-empty mapped values sent in B (template/mapping_template.json + study entry DM.ETHOTH after DC-C-01): "
        "DM 9 items (8 + ETHOTH; AGE is NO_INFORMATION / REDUNDANT, set by rule R01); VS VSPERF + 6 results (unit "
        "is part of the value); LB LBSRC (constant) + LBDAT + LBTIM (from LBDTM) + LBTESTCD + LBORRES + LBORRESU + "
        "LBORNRLO + LBORNRHI + LBNRIND; LBLOC LBSRC + LBDAT + LBTESTCD + LBORRES + LBORRESU + LBORNRLO + LBORNRHI + "
        "LBNRIND; sentinels -> NULL (not counted); AE/CM every non-empty item column; all 12,480 LBLOC rows (2 "
        "corrected, 35 placed in UNS)")
    cells = dict(vals)
    cells["LB"] = vals["LB"] - 2 * M.ROWS["LB"]
    cells["LBLOC"] = vals["LBLOC"] - M.ROWS["LBLOC"]
    exp["package"]["item_values_mapped_source_cells"] = {
        "total": sum(cells.values()), "by_pair": {f"{k}->{'LB' if k == 'LBLOC' else k}": v for k, v in cells.items()},
        "rule": "non-empty source cells mapped to an item (LBDTM once; constant LBSRC not counted); the figure "
                "comparable to docs/10 §0.3 'item values'. Readback compares item_values (values in B)."}
    loaded_values = total_values - rejected_values - held_values
    exp["package"]["run_2_loaded"] = {
        "item_values": loaded_values, "rejected_vs_values": rejected_values, "held_lb_values": held_values,
        "forms": sum(n_forms.values()) - len(p.rejected), "lb_item_groups": n_igs["LB"] - M.HELD}
    exp["package"]["run_3_loaded"] = {
        "rows_sent": len(p.rejected) + len(p.held), "vs_forms": len(p.rejected), "lb_item_groups": len(p.held),
        "item_values": rejected_values + held_values, "not_resent": M.TOTAL_ROWS - len(p.rejected) - len(p.held)}
    exp["package"]["at_close"] = {"item_values": total_values, "forms": sum(n_forms.values()),
                                  "item_groups": sum(n_igs.values())}

    # --- pairs (final_row_status = state after run_2; after run_3 every row is LOADED_CREATED)
    vs_t4 = sum(1 for r in p.rows["VS"] if r.get("_p024") or r.get("_p025"))
    lb_t2 = len(p.lb_sentinel)
    lbloc = p.rows["LBLOC"]
    l_t5 = sum(1 for r in lbloc if "_orphan" in r)
    l_t3 = sum(1 for r in lbloc if "_orphan" not in r and r.get("_p017"))
    l_t2 = sum(1 for r in lbloc if "_orphan" not in r and not r.get("_p017") and r.get("_sentinel"))
    ae_t2 = sum(1 for r in p.rows["AE"] if r.get("_hyphen"))
    cm_t2 = sum(1 for r in p.rows["CM"] if r.get("_hyphen"))
    R = M.ROWS
    pairs = [
        pair_entry("DM", "DM", R["DM"], profile_counts(T1=R["DM"]), 0,
                   final_row_status_counts(LOADED_CREATED=R["DM"])),
        pair_entry("SV", "events", R["SV"], profile_counts(T1=R["SV"]), 0,
                   final_row_status_counts(LOADED_CREATED=R["SV"])),
        pair_entry("VS", "VS", R["VS"], profile_counts(T1=R["VS"] - vs_t4, T4=vs_t4), 0,
                   final_row_status_counts(LOADED_CREATED=R["VS"] - len(p.rejected), DEST_REJECTED=len(p.rejected))),
        pair_entry("LB", "LB", R["LB"], profile_counts(T1=R["LB"] - lb_t2, T2=lb_t2), 0,
                   final_row_status_counts(LOADED_CREATED=R["LB"] - M.HELD, HELD=M.HELD)),
        pair_entry("LBLOC", "LB", R["LBLOC"], profile_counts(T1=R["LBLOC"] - l_t5 - l_t3 - l_t2, T2=l_t2, T3=l_t3,
                                                             T5=l_t5), 0,
                   final_row_status_counts(LOADED_CREATED=R["LBLOC"])),
        pair_entry("AE", "AE", R["AE"], profile_counts(T1=R["AE"] - ae_t2, T2=ae_t2), 0,
                   final_row_status_counts(LOADED_CREATED=R["AE"])),
        pair_entry("CM", "CM", R["CM"], profile_counts(T1=R["CM"] - cm_t2, T2=cm_t2), 0,
                   final_row_status_counts(LOADED_CREATED=R["CM"])),
    ]
    for e in pairs:
        f = e["final_row_status"]
        e["final_row_status"] = {"LOADED_CREATED": f["LOADED_CREATED"], "LOADED_UPDATED": 0, "LOADED_UNCHANGED": 0,
                                 "HELD": f["HELD"], "DEST_REJECTED": f["DEST_REJECTED"], "NOT_SENT": f["NOT_SENT"],
                                 "ARCHIVED_ONLY": 0}
        e["final_row_status_run"] = "run_2"
        e["final_row_status_after_run_3"] = {**e["final_row_status"], "LOADED_CREATED": e["rows"], "HELD": 0,
                                             "DEST_REJECTED": 0}
    pairs[2]["profile_after_amendment"] = profile_counts(T1=R["VS"] - vs_t4, T2=vs_t4)
    pairs[4]["profile_after_decisions"] = {**pairs[4]["profile"], "T5": 0, "T2": l_t2 + M.ORPHAN_UNS,
                                           "T1": pairs[4]["profile"]["T1"] + M.ORPHAN_CORRECT,
                                           "note": "P-026 (amendment amd_1) T5 -> T2 for 35 rows; 2 rows CORRECT "
                                                   "(interventions) -> T1"}
    pairs[4]["placement"] = {"direct": R["LBLOC"] - M.N_ORPHANS, "CORRECT": M.ORPHAN_CORRECT,
                             "assign_unscheduled": M.ORPHAN_UNS}
    exp["pairs"] = pairs
    exp["profile_rule"] = ("row profile = highest tier of its cells at the first pass, before decisions; template "
                           "map_enum resolutions and allowed partial dates are T1")
    tot = {k: sum(e["final_row_status"][k] for e in pairs) for k in pairs[0]["final_row_status"]}
    exp["final_row_status_total"] = tot
    exp["final_row_status_after_run_3"] = {"LOADED_CREATED": M.TOTAL_ROWS, "HELD": 0, "DEST_REJECTED": 0,
                                           "NOT_SENT": 0, "ARCHIVED_ONLY": 0}
    exp["manual_review_count"] = l_t5

    # --- patterns and defects
    p024_cells = sum(1 for r in p.rows["VS"] if r.get("_p024"))
    exp["patterns"] = [
        {"id": "P-017", "reason_code": "AMBIGUOUS_FORMAT", "dataset": "LBLOC", "column": "LBDAT",
         "cells": sum(1 for r in lbloc if r.get("_p017")), "profile": "T3", "decision": "CHANGE_OPS date-dmy",
         "by_site": _by_site(r for r in lbloc if r.get("_p017"))},
        {"id": "P-024", "reason_code": "CODELIST_CODE_UNKNOWN (convertible unit)", "dataset": "VS",
         "column": "WEIGHT/WEIGHTU", "cells": p024_cells, "sites": p.roles["p024"], "profile": "T4 -> T2",
         "decision": "CHANGE_OPS normalize_unit lb -> kg (amendment amd_1)"},
        {"id": "P-025", "reason_code": "OUT_OF_RANGE", "dataset": "VS", "column": "WEIGHT", "cells": M.P025_CELLS,
         "profile": "T4 -> T2", "decision": "ACCEPT (amendment amd_1)",
         "cells_list": [{"dataset": "VS", "xpt_row": r["_row"], "column": "WEIGHT", "value": r["WEIGHT"]}
                        for r in p.rows["VS"] if r.get("_p025")]},
        {"id": "P-026", "reason_code": "HIERARCHY_INCOMPLETE", "dataset": "LBLOC", "column": "EVENTOID",
         "rows": M.ORPHAN_UNS, "profile": "T5 -> T2",
         "decision": "CHANGE_OPS assign_unscheduled -> UNS (amendment amd_1)", "unscheduled_instances": n_uns},
    ]
    exp["patterns_cells_total"] = sum(x.get("cells", 0) for x in exp["patterns"])
    exp["patterns_cells_rule"] = "cells of P-017 + P-024 + P-025 (P-026 is counted in rows)"
    defect_rows = _defect_rows(p)
    ratio_num = sum(defect_rows.values())
    exp["background_defects"] = {
        "LB_unit_synonym": {"dataset": "LB", "rows": len(p.lb_synonym), "resolution": "template map_enum (T1)"},
        "LB_sentinel": {"dataset": "LB", "rows": len(p.lb_sentinel), "resolution": "rulepack sentinel MAP_NULL (T2)"},
        "LBLOC_sentinel": {"dataset": "LBLOC", "rows": sum(1 for r in lbloc if r.get("_sentinel")),
                           "resolution": "rulepack sentinel MAP_NULL (T2)"},
        "DM_labels": {"dataset": "DM", "sites": p.roles["labels"],
                      "rows": sum(1 for r in p.rows["DM"] if r["SITEID"] in lab), "resolution": "template map_enum"},
        "AESEV_labels": {"dataset": "AE", "rows": sum(1 for r in p.rows["AE"] if r.get("_aesev_label")),
                         "resolution": "template map_enum"},
        "partial_dates": {"AE": sum(1 for r in p.rows["AE"] if r.get("_partial")),
                          "CM": sum(1 for r in p.rows["CM"] if r.get("_partial")),
                          "resolution": "allowed by the design (T1)"},
        "unicode_hyphens": {"AE": ae_t2, "CM": cm_t2, "resolution": "rulepack ascii_hyphen (T2)"},
        "rows_with_any_defect_by_dataset": defect_rows,
        "rows_with_any_defect": ratio_num,
        "ratio_per_mille": round(1000 * ratio_num / M.TOTAL_ROWS),
    }
    ratio = ratio_num / M.TOTAL_ROWS
    assert M.DEFECT_BAND[0] <= ratio <= M.DEFECT_BAND[1], ratio
    uns_of = {r["_row"]: u for u in uns for r in u["rows"]}
    obs = T.ethoth_observed(p)
    exp["defects"] = [
        {"id": "ORPHANS", "reason_code": "HIERARCHY_INCOMPLETE", "profile": "T5",
         "cells": [{"dataset": "LBLOC", "xpt_row": o["_row"], "column": "EVENTOID", "value": o["EVENTOID"],
                    "record_id": o["RECORDID"], "subject": o["SUBJID"], "category": o["_orphan"],
                    "decision": o["_decision"], "corrected_event": o.get("_correct_event"),
                    "placed_event_group_seq": uns_of[o["_row"]]["event_group_seq"] if o["_row"] in uns_of else None,
                    "final_row_status": "LOADED_CREATED"}
                   for o in p.orphans]},
        {"id": "ETHNIC_OTHER_TEXT", "reason_code": "NO_TARGET_ITEM", "dataset": "DM", "column": "ETHOTH",
         "item_oid": "ETHNIC_OTHER_TEXT", "non_empty_cells": obs["non_empty"], "cells_total": M.N_SUBJECTS,
         "triage": "CLINICAL", "outcome": "NEW_ITEM", "decision": "design change DC-C-01 (APPROVED, applied)",
         "carried_to": "DM.ETHOTH", "final": "MAPPED after casebook version 2"},
    ]

    # --- source outcomes (H-249, H-250)
    cols = T.column_outcomes(p, lb.get("studyid_counter_examples", 0))
    keys = ["MAPPED", "NO_INFORMATION:EMPTY", "NO_INFORMATION:REDUNDANT", "NO_INFORMATION:TECHNICAL", "NEW_ITEM",
            "SPONSOR_DECLINED"]
    counts = {k: sum(1 for c in cols if T.outcome_key(c) == k) for k in keys}
    assert sum(counts.values()) == len(cols)
    rows_by_ds = {ds: M.ROWS[ds] for ds in ("DM", "SV", "VS", "LB", "LBLOC", "AE", "CM")}
    exp["outcomes"] = {
        "columns": {"total": len(cols), "counts": counts,
                    "mapped_via": {v: sum(1 for c in cols if c.get("via") == v) for v in ("item", "unit", "structure")},
                    "list": [c for c in cols if c["outcome"] != "MAPPED"],
                    "mapped": [f"{c['dataset']}.{c['column']}" for c in cols if c["outcome"] == "MAPPED"]},
        "codelist_values": _codelist_value_outcomes(p),
        "rows": {"by_dataset": {ds: {"LOADED": n, "NO_INFORMATION": 0, "SPONSOR_DECLINED": 0}
                                for ds, n in rows_by_ds.items()},
                 "total": {"LOADED": M.TOTAL_ROWS, "NO_INFORMATION": 0, "SPONSOR_DECLINED": 0},
                 "loaded_by": {"direct": M.TOTAL_ROWS - M.N_ORPHANS, "CORRECT": M.ORPHAN_CORRECT,
                               "assign_unscheduled": M.ORPHAN_UNS},
                 "loaded_in_run": {"run_2": M.TOTAL_ROWS - len(p.rejected) - len(p.held),
                                   "run_3": len(p.rejected) + len(p.held)},
                 "skip": 0, "quarantined_at_signoff2": 0, "held_at_close": 0, "dest_rejected_at_close": 0},
    }
    dc_new_design, dc_summary = _apply_dc_to_design(p)
    exp["design_changes"] = {
        "final_casebook_version": {"standalone": "2", "resident": str(RESIDENT_BASE_VERSION + 1)},
        "changes": [{
            "change_id": T.DC_ID, "file": f"design_changes/{T.DC_ID}.json", "dataset": "DM", "kind": "new_items",
            "base_casebook_version": "1", "applied_casebook_version": "2",
            "items": [{"form": "DM", "item_group": "DM", "item": "ETHOTH", "label": T.ETHOTH_LABEL, "type": "text",
                       "length": obs["max_length"], "required": False, "rules": [], "decision": "APPROVED",
                       "proposer": "DOM\\jbolado (Operator)", "approver": "DOM\\asanz (Supervisor)"}],
            "observed": obs, "sponsor_signoff": "DM-XP301-04-DC1", "verification": "EXACT",
            "vaultsim_summary": dc_summary, "items_after": dc_summary["item_count_after"],
            "design_sha256_after": jcs_sha256(dc_new_design)}],
    }
    exp["design_gap"] = {"proposed_items": 1, "max_new_items_per_study": 10, "blocked": False}

    # --- exclusion register (H-249, H-250; replaces the loss register block)
    entries = []
    for c in cols:
        if c["outcome"] == "NO_INFORMATION":
            entries.append({"category": "data_item", "reason_code": "INTENTIONAL_DROP",
                            "source": {"dataset": c["dataset"], "column": c["column"]}, "count": M.ROWS[c["dataset"]],
                            "source_outcome": "NO_INFORMATION", "triage": c["triage"],
                            "proof_kind": c["proof"]["kind"], "proof": c["proof"], "outcome": "dropped",
                            "kept_in": "legacy archive"})
    entries += [
        {"category": "query", "reason_code": "QUERY_NOT_TRANSFERABLE",
         "source": {"dataset": "queries", "scope": "form_level"}, "count": M.QUERY_FORM_LEVEL,
         "outcome": "ARCHIVED_ONLY", "decision": "override ACCEPT (REGULATORY)", "kept_in": "legacy archive"},
        {"category": "audit_trail", "reason_code": None, "source": {"dataset": "odm.xml", "element": "AuditRecord"},
         "count": c_odm["audit_records"], "outcome": "ARCHIVED_ONLY", "decision": "policy H-228",
         "kept_in": "crucible.audit_archive.v1 with the join-key index"},
        {"category": "signature", "reason_code": None,
         "source": {"dataset": "odm.xml", "element": "Signature (original signer and date)"},
         "count": c_odm["signatures"], "outcome": "carried_as_attribute", "decision": "policy H-228",
         "kept_in": "legacy archive (signatures part)"},
        {"category": "query_authorship", "reason_code": None,
         "source": {"dataset": "queries", "scope": "original authors and times of carried queries"},
         "count": len(p.queries) - M.QUERY_FORM_LEVEL, "outcome": "ARCHIVED_ONLY",
         "decision": "policy (target attributes them to the migration user)", "kept_in": "legacy archive"},
    ]
    for i, e in enumerate(entries, start=1):
        e["entry"] = i
    by_cat: dict = {}
    for e in entries:
        by_cat[e["category"]] = by_cat.get(e["category"], 0) + 1
    exp["exclusion_register"] = {
        "entries": len(entries), "by_category": dict(sorted(by_cat.items())),
        "by_source_outcome": {"NO_INFORMATION": counts["NO_INFORMATION:EMPTY"] + counts["NO_INFORMATION:REDUNDANT"]
                              + counts["NO_INFORMATION:TECHNICAL"], "SPONSOR_DECLINED": 0},
        "by_triage": {k.split(":")[1]: counts[k] for k in keys if k.startswith("NO_INFORMATION:")},
        "archived_only_data": 0, "hierarchy_incomplete_skipped": 0, "accept_unloaded": 0,
        "detail": entries}

    exp["queries"] = {"carried": len(p.queries) - M.QUERY_FORM_LEVEL, "not_transferable": M.QUERY_FORM_LEVEL,
                      "carried_item_level": by_level["ITEM"], "carried_event_level": by_level["EVENT"]}
    exp["audit_archive"] = {"audit_records": c_odm["audit_records"], "gaps": 0,
                            "join_key_index_source_records": M.TOTAL_ROWS,
                            "join_key_index_with_dno": M.TOTAL_ROWS + M.N_DNO,
                            "without_vault_identity_after_run_2": len(p.rejected) + len(p.held),
                            "without_vault_identity_after_run_3": 0}

    # --- load / readback (vaultsim, inject reject in run_2 only)
    exp["load"] = {
        "rejected_forms": [{"key": key, "subject": s.sid, "post_baseline_creat_held": s.rejected_k}
                           for s, key in p.rejected],
        "dest_rejected": len(p.rejected), "held_parent_not_loaded": len(p.held),
        "held_item_groups": [{"subject": s.sid, "event": ev, "lb_xpt_row": li + 1,
                              "key": f"{s.site}|{s.sid}|{ev}|1|{ev}|LB|1|LB|{T.central_seq(s, ev, 'CREAT')}"}
                             for s, ev, _, li in p.held],
        "vaultsim_failed_parent_item_groups": len(p.rejected),
        "dependency": "post-Baseline LB item groups with LBTESTCD = CREAT depend on the subject's BL VS form "
                      "(docs/23 §2.3; declared by the plan, not by vaultsim)",
        "run_2": {"dest_rejected": len(p.rejected), "held": len(p.held)},
        "run_3": {"parent_run": "run_2", "sent": len(p.rejected) + len(p.held), "inject": None,
                  "dest_rejected": 0, "held": 0, "loaded": len(p.rejected) + len(p.held)},
        "at_close": {"dest_rejected": 0, "held": 0, "quarantined": 0}}
    n_r03 = sum(1 for r in p.rows["VS"] if r.get("_r03"))
    n_r05 = sum(1 for r in p.rows["VS"] if r.get("_r05"))
    exp["readback"] = {
        "run": "run_2",
        "equal": loaded_values, "READBACK_MISMATCH": 0,
        "RULE_EFFECT": M.N_SUBJECTS + (M.N_OCCURRED - len(p.rejected)),
        "rule_effects": {"R01_AGE": M.N_SUBJECTS, "R01_AGE_equal_legacy": M.N_SUBJECTS - M.AGE_DIFFER,
                         "R01_AGE_differs": M.AGE_DIFFER, "R01_AGE_differs_subjects": p.stats["age_differ_subjects"],
                         "R02_BMI": M.N_OCCURRED - len(p.rejected), "R03_system_queries": n_r03,
                         "R05_system_queries": n_r05, "R04_system_queries": 0, "R06_system_queries": 0},
        "DEST_REJECTED": len(p.rejected), "HELD": len(p.held),
        "only_in_v": {"subjects": 20, "note": "V_vault's 20 pre-existing casebooks (never compared); in the resident "
                                              "run also every earlier migration's casebooks"},
        "system_queries": n_r03 + n_r05,
        "queries_in_v_after_load": (len(p.queries) - M.QUERY_FORM_LEVEL) + n_r03 + n_r05,
    }
    exp["readback_after_run_3"] = {
        "equal": total_values, "READBACK_MISMATCH": 0, "RULE_EFFECT": M.N_SUBJECTS + M.N_OCCURRED,
        "rule_effects": {"R01_AGE": M.N_SUBJECTS, "R02_BMI": M.N_OCCURRED, "R03_system_queries": n_r03,
                         "R05_system_queries": n_r05},
        "DEST_REJECTED": 0, "HELD": 0}
    exp["lineage"] = _lineage(cols, total_values, rejected_values + held_values, len(p.rejected) + len(p.held),
                              n_r03 + n_r05)
    loads = ["run_2: L1 events+DM+VS, L2 LB+AE+CM, L3 queries+attributes",
             "run_3: L4 corrective (6 VS forms + 23 LB item groups)"]
    exp["modes"] = {"standalone": {"vault": "fresh copy of V_vault/vault.db", "sites_registered_before": [],
                                   "sites_used": sorted({s["site"] for s in p.sites}),
                                   "base_casebook_version": "1", "final_casebook_version": "2",
                                   "casebooks_written": M.N_SUBJECTS, "casebooks_preexisting_unchanged": 20,
                                   "loads": loads, "loads_this_migration": 4},
                    "resident": {"step": RESIDENT_STEP, "base_casebook_version": str(RESIDENT_BASE_VERSION),
                                 "final_casebook_version": str(RESIDENT_BASE_VERSION + 1),
                                 "casebooks_written": M.N_SUBJECTS, "loads": loads, "loads_this_migration": 4,
                                 "figures": "identical to standalone except the casebook version labels (the S11 "
                                            "budget is per migration, so the plan's 4 loads are used in both "
                                            "modes); resident counts in testdata/RESIDENT_EXPECTED.json"}}
    exp["inject_files"] = ["inject/reject.json"]
    exp["roles"] = {"lbloc_sites": p.roles["lbloc"], "iso_date_site": p.roles["iso"], "p024_sites": p.roles["p024"],
                    "label_sites": p.roles["labels"]}
    exp["sites"] = [{"site": s["site"], "country": s["country"], "subjects": s["n"]} for s in p.sites]
    exp["lbloc_date_census"] = _date_census(p)
    return exp


def _codelist_value_outcomes(p: M.Plan) -> dict:
    """Every distinct source value of an enum-mapped column maps to an existing design code (no codelist
    extension needed in XP-301)."""
    out = {}
    for (ds, col), table in sorted(T.CODELIST_OF.items()):
        if ds == "LB":
            continue  # central-lab units: the template covers the label and synonym of every unit code
        vals = {r[col] for r in p.rows[ds] if r[col] not in ("", None)}
        miss = sorted(v for v in vals if v not in T.ENUMS[table])
        assert not miss, (ds, col, miss)
        out[f"{ds}.{col}"] = {"distinct": len(vals), "MAPPED": len(vals), "NEW_ITEM": 0, "SPONSOR_DECLINED": 0}
    return out


def _apply_dc_to_design(p: M.Plan) -> tuple[dict, dict]:
    """Run vaultsim's design sink (pure part) on the V_vault design: proves the change is accepted and gives
    the version-2 design."""
    from ...paths import ensure_vaultsim_importable

    ensure_vaultsim_importable()
    from vaultsim.design_change import plan_change

    release, nci = ct_resolve(D.CODELISTS)
    cde = D.cde(ct_release=release, nci_codes=nci)
    new, summary = plan_change(cde, T.design_change(p, 1), "1", set())
    summary = dict(summary)
    summary["item_count_after"] = sum(len(ig["items"]) for f in new["forms"] for ig in f["item_groups"])
    return new, summary


def _lineage(cols: list, b_values: int, pending_values: int, pending_rows: int, system_queries: int) -> dict:
    """H-251: the two closures, 100 % of cells. Per outcome: cells of A (rows x columns) by column outcome."""
    per = {}
    for c in cols:
        k = T.outcome_key(c) + (f" ({c['via']})" if c["outcome"] == "MAPPED" else "")
        per[k] = per.get(k, 0) + M.ROWS[c["dataset"]]
    total = sum(M.ROWS[c["dataset"]] for c in cols)
    return {
        "a_cells_total": total,
        "a_cells_by_outcome": dict(sorted(per.items())),
        "a_cells_consumed_by_b": total - sum(v for k, v in per.items() if k.startswith("NO_INFORMATION")),
        "a_cells_no_information": sum(v for k, v in per.items() if k.startswith("NO_INFORMATION")),
        "a_cells_sponsor_declined": 0,
        "unexplained_ab": 0,
        "b_item_values": b_values,
        "abv_after_run_2": {"pending_rows": pending_rows, "pending_item_values": pending_values,
                            "note": "DEST_REJECTED + HELD; the close act is refused until run_3"},
        "unexplained_abv": 0,
        "v_values_traced_to_a_after_run_3": b_values,
        "rule_effect_values": {"R01_AGE": M.N_SUBJECTS, "R02_BMI": M.N_OCCURRED},
        "rule_effect_system_queries": system_queries,
        "rule": "every cell of A is consumed by B (MAPPED via item, unit or structure, or NEW_ITEM carried after "
                "DC-C-01) or has a proven NO_INFORMATION outcome; every value of V written by CRUCIBLE equals "
                "readback_normalize(wire_encode(transform(A))) or is a rule effect (R01, R02)",
    }


def _by_site(rows) -> dict:
    out = {}
    for r in rows:
        out[r["SITEID"]] = out.get(r["SITEID"], 0) + 1
    return dict(sorted(out.items()))


def _date_census(p: M.Plan) -> dict:
    iso = dm_gt12 = same = amb = 0
    for r in p.rows["LBLOC"]:
        if r["_iso"]:
            iso += 1
        elif r["_date"].day > 12:
            dm_gt12 += 1
        elif r["_date"].day == r["_date"].month:
            same += 1
        else:
            amb += 1
    return {"iso": iso, "dmy_day_gt_12": dm_gt12, "dmy_day_eq_month": same, "dmy_ambiguous": amb,
            "sentinel": 0, "total": iso + dm_gt12 + same + amb}


# ------------------------------------------------------------------------------------------------
# build
# ------------------------------------------------------------------------------------------------
def build(out_root: Path | None = None) -> dict:
    timings = {}
    t0 = time.perf_counter()
    marg, marg_raw = load_marginals()
    seeds, p = plan(marg)
    timings["plan"] = time.perf_counter() - t0
    root = set_dir(SET_NAME, out_root)
    remove_tree(root)
    root.mkdir(parents=True, exist_ok=True)
    src = root / "source"

    t = time.perf_counter()
    xpt_rows = W.write_crf_xpts(src, p)
    timings["crf_xpt"] = time.perf_counter() - t
    t = time.perf_counter()
    lb = W.write_lb_xpt(src, seeds, p)
    timings["lb_xpt"] = time.perf_counter() - t
    t = time.perf_counter()
    odm = W.write_odm(src / "odm.xml", seeds, p)
    timings["odm"] = time.perf_counter() - t
    t = time.perf_counter()
    qmsgs = W.query_messages(p)
    write_queries_csv(src / "queries.csv", qmsgs)
    attrs = W.attribute_rows(p, odm["sig_dates"])
    write_attributes_csv(src / "attributes.csv", attrs)
    W.write_package(src, p)
    write_side_files(root, p, marg_raw)
    timings["csv_side"] = time.perf_counter() - t

    release, nci = ct_resolve(D.CODELISTS)
    cde = D.cde(ct_release=release, nci_codes=nci)
    exp = build_expected(p, jcs_sha256(cde), xpt_rows, lb, odm, qmsgs, attrs)
    assert exp["lineage"]["a_cells_total"] == exp["source"]["total_cells"]
    write_text(root / "DOCS10_SYNC.md", docs_sync.markdown(exp))
    if os.environ.get("CRUCIBLE_C_MASSIVE_NO_INSPECT") != "1":
        t = time.perf_counter()
        counts = build_inspect_db(src, root / "inspect.db", extra_tables={"injections": (INJ_COLS, injections(p))})
        timings["inspect_db"] = time.perf_counter() - t
        assert counts["odm_audit"] == M.AUDIT_RECORDS and counts["LB"] == M.ROWS["LB"]
    write_json(root / "seed.json", Seeds(SET_NAME).seed_json())
    write_expected(root, exp)
    t = time.perf_counter()
    manifest = write_manifest(root, SET_NAME, seeds.master)
    timings["manifest"] = time.perf_counter() - t
    timings["total"] = time.perf_counter() - t0
    sizes = {f["path"]: f["bytes"] for f in manifest["files"]}
    return {"set": SET_NAME, "path": str(root), "files": len(manifest["files"]), "bytes": sum(sizes.values()),
            "odm_bytes": sizes.get("source/odm.xml"), "item_values": exp["package"]["per_level"]["item_values"],
            "audit_records": exp["source"]["odm"]["audit_records"],
            "seconds": {k: round(v, 1) for k, v in timings.items()}}

