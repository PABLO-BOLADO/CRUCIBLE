"""``defects.json`` and ``EXPECTED.json`` of B_poor (docs/25 §8), from what the generator injected
and from the vaultsim readback of the ideal packages (outcomes.py)."""

from __future__ import annotations

from collections import Counter

from ...determinism import sha256_file  # noqa: F401  (kept for callers)
from ...exactnum import float_text
from .outcomes import SUPPLEMENTAL, pair_counts, rejected_form_key, short_query_id
from .study import CASCADE_SUBJECT, COLLISION_SUBJECTS, REJECTED_VS_FORM


def _plain(v):
    """JSON-safe source value (floats are SAS numerics: written as the exact value of the binary64,
    docs/21 §0.5.1, never the shortest repr text)."""
    if isinstance(v, float):
        return float_text(v)
    if isinstance(v, dict):
        return {k: _plain(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        return [_plain(x) for x in v]
    return v


def _cells(inst) -> list[dict]:
    r = inst.row
    if r is None:
        return []
    return [{"dataset": r.ds, "xpt_row": r.xpt_row, "column": c} for c in (inst.columns or ["*"])]


# --------------------------------------------------------------------------------------------
# defects.json
# --------------------------------------------------------------------------------------------
def defects_document(st, instances) -> dict:
    entries = []
    for inst in sorted(instances, key=lambda i: (int(i.bp[3:]), i.seq)):
        r = inst.row
        e = {
            "seq": inst.seq,
            "id": inst.bp,
            "cells": _cells(inst),
            "record_id": r.record_id if r is not None else None,
            "subject": r.subject if r is not None else inst.extra.get("subject"),
            "site": r.site if r is not None else inst.extra.get("site"),
            "added_row": bool(r.added) if r is not None else False,
            "reason_code": inst.reason_code,
            "profile": inst.profile,
            "decision": inst.decision,
            "decision_value": _plain(inst.decision_value),
            "final_row_status": inst.expected_final,
            "exclusion": inst.exclusion,
            "exclusion_reason": inst.exclusion_reason,
            "source_values": _plain(inst.source_values),
        }
        if r is not None and r.profile is not None:
            e["row_profile"] = r.profile
        if r is not None and r.inherited:
            e["row_inherited"] = r.inherited
        if inst.note:
            e["note"] = inst.note
        if inst.extra:
            e["extra"] = _plain(inst.extra)
        entries.append(e)
    by = Counter(i.bp for i in instances)
    return {
        "set": "B_poor",
        "format": "crucible-testdata-defects",
        "format_version": 1,
        "note": ("One entry per injected instance (docs/25 §4.1). Cells are (dataset, xpt_row, column) of the "
                 "source/ package; column '*' = the whole row; column-level defects (BP-38 ... BP-41) have no cells and "
                 "name the column in extra. final_row_status is at the close act, after the scripted decisions."),
        "counts": {k: by[k] for k in sorted(by, key=lambda b: int(b[3:]))},
        "instances": entries,
    }


def defects_table(doc: dict):
    cols = ["seq", "defect", "dataset", "xpt_row", "column", "record_id", "subject", "reason_code", "profile",
            "decision", "final_row_status", "exclusion"]
    rows = []
    for e in doc["instances"]:
        cells = e["cells"] or [{"dataset": None, "xpt_row": None, "column": None}]
        for c in cells:
            rows.append([e["seq"], e["id"], c["dataset"], c["xpt_row"], c["column"], e["record_id"], e["subject"],
                         e["reason_code"], e["profile"], e["decision"], e["final_row_status"],
                         1 if e["exclusion"] else 0])
    return cols, rows




# --------------------------------------------------------------------------------------------
# source outcomes (H-249, H-250)
# --------------------------------------------------------------------------------------------
STRUCTURAL = {"STUDYID", "SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ",
              "VISIT"}
#: every column of the generic_odm closed list (crucible_testdata.profiles) is TECHNICAL wherever it occurs;
#: RECORDID (CRF datasets) and ACCSNUM (LB) are carried as provenance source_id and archive join keys
TECHNICAL_BY_PATH = {"RECORDID": "provenance source_id of the item group; join key of the audit archive",
                     "ACCSNUM": "provenance source_id of the LB item group (natural key of the lab transfer)"}
COLUMN_OUTCOME = {  # every other item column is MAPPED by the template (checked in column_outcomes)
    ("CM", "CMDOSTXT"): ("NO_INFORMATION", "EMPTY", "BP-38"),
    ("AE", "AESERDEC"): ("NO_INFORMATION", "REDUNDANT", "BP-39"),
    ("VS", "LSTCHGDT"): ("NO_INFORMATION", "TECHNICAL", "BP-40"),
    ("DM", "ETHOTH"): ("NEW_ITEM", "CLINICAL", "BP-26"),
    ("AE", "AECONTRT"): ("NEW_ITEM", "CLINICAL", "BP-41"),
    ("SC", "SCEDU"): ("NEW_ITEM", "CLINICAL", "BP-27"),
    ("SC", "SCHAND"): ("NEW_ITEM", "CLINICAL", "BP-27"),
}


def dataset_columns(ds: str) -> list[str]:
    from .source import columns_of

    return [c.name for c in columns_of(ds)]


def template_targets() -> dict:
    """{dataset: {column: {items}}} from the template entries (plan constants under column None)."""
    from .plan import template

    out: dict = {}
    for e in template()["entries"]:
        src, tgt = e["source"], e["target"]
        if src.get("constant"):
            continue
        for c in src.get("columns") or [src["column"]]:
            out.setdefault(src["dataset"], {}).setdefault(c, set()).add(tgt["item"])
    out["LB"][None] = {"LBSRC"}
    out["LBLOC"][None] = {"LBSRC"}
    return out


def _column_status(ds: str, c: str):
    """(outcome, triage, defect) of a non-structural source column."""
    from .source import TECHNICAL_LIST

    if (ds, c) in COLUMN_OUTCOME:
        return COLUMN_OUTCOME[(ds, c)]
    if c in TECHNICAL_LIST:
        return ("NO_INFORMATION", "TECHNICAL", None)
    return ("MAPPED", None, None)


def column_outcomes(st, instances) -> dict:
    tt = template_targets()
    cols = []
    for ds in st.rows:
        for c in dataset_columns(ds):
            if c in STRUCTURAL:
                continue
            outcome, triage, bp = _column_status(ds, c)
            if outcome == "MAPPED" and c not in tt.get(ds, {}):
                raise AssertionError(f"{ds}.{c} is neither mapped by the template nor triaged")
            e = {"dataset": ds, "column": c, "outcome": outcome}
            if triage:
                inst = next((i for i in instances if bp and i.bp == bp and i.row is None), None)
                e.update({"triage": triage, "defect": bp, "rows_checked": len(st.rows[ds]), "counter_examples": 0,
                          "base_rows": sum(1 for r in st.rows[ds] if not r.added)})
                if triage == "TECHNICAL":
                    e.update({"profile": "generic_odm", "closed_list_entry": c,
                              "non_empty_cells": sum(1 for r in st.rows[ds] if r.cols.get(c))})
                    if c in TECHNICAL_BY_PATH:
                        e["carried_by"] = TECHNICAL_BY_PATH[c]
                if inst is not None and "function" in inst.extra:
                    e["function"] = inst.extra["function"]
                if outcome == "NEW_ITEM":
                    e["design_change"] = {"SC": "DC-B_poor-02", "DM": "DC-B_poor-04"}.get(ds, "DC-B_poor-01")
                    e["applied"] = True
                    if (ds, c) in SUPPLEMENTAL:
                        e.update({"form": SUPPLEMENTAL[(ds, c)], "item": c, "raw_exact": True,
                                  "non_empty_cells": sum(1 for r in st.rows[ds]
                                                         if r.cols.get(c) and str(r.cols.get(c)).strip())})
            cols.append(e)
    return {"list": cols, "structural_key_columns": {ds: [c for c in dataset_columns(ds) if c in STRUCTURAL]
                                                    for ds in st.rows}}


def source_outcomes(st, instances) -> dict:
    co = column_outcomes(st, instances)
    lst = co["list"]
    tot = Counter(c["outcome"] for c in lst)
    detail = Counter(c["outcome"] + (":" + c["triage"] if c["outcome"] == "NO_INFORMATION" else "") for c in lst)
    rows = [r for rs in st.rows.values() for r in rs]
    by_ds = {}
    for ds, rs in st.rows.items():
        by_ds[ds] = dict(sorted(Counter((r.outcome if r.outcome != "LOADED" else "LOADED:" + r.loaded_by)
                                        for r in rs).items()))
    return {
        "columns": [c for c in lst if c["outcome"] != "MAPPED"],
        "columns_mapped": [f"{c['dataset']}.{c['column']}" for c in lst if c["outcome"] == "MAPPED"],
        "totals": {k: tot.get(k, 0) for k in ("MAPPED", "NO_INFORMATION", "NEW_ITEM", "SPONSOR_DECLINED")},
        "totals_detail": {k: detail.get(k, 0) for k in ("MAPPED", "NO_INFORMATION:EMPTY", "NO_INFORMATION:REDUNDANT",
                                                        "NO_INFORMATION:TECHNICAL", "NEW_ITEM", "SPONSOR_DECLINED")},
        "item_columns": len(lst),
        "structural_key_columns": sum(len(v) for v in co["structural_key_columns"].values()),
        "structural_note": ("Structural columns (study, site, subject, legacy event/form/item group keys, lab "
                            "VISIT) are consumed by the structural key; they are not triaged. RECORDID and ACCSNUM "
                            "are on the generic_odm closed list: TECHNICAL (provenance source_id, archive join "
                            "key)"),
        "datasets": {"SC": {"outcome": "NEW_ITEM", "kind": "new_form", "design_change": "DC-B_poor-02"},
                     "DM": {"outcome": "NEW_ITEM", "kind": "new_supplemental_form", "form": "DMSUPP",
                            "item": "ETHOTH", "design_change": "DC-B_poor-04", "raw_exact": True}},
        "codelist_values": [{"dataset": "LBLOC", "column": "LBORRESU", "value": "mmol/L", "outcome": "NEW_ITEM",
                             "codelist": "LBUNIT", "code": "MMOL_L", "design_change": "DC-B_poor-03",
                             "cells": sum(1 for r in st.rows["LBLOC"] if r.cols.get("LBORRESU") == "mmol/L")}],
        "rows": {
            "loaded": sum(1 for r in rows if r.outcome == "LOADED"),
            "assign_unscheduled": sum(1 for r in rows if r.loaded_by == "assign_unscheduled"),
            "NO_INFORMATION": sum(1 for r in rows if r.outcome.startswith("NO_INFORMATION")),
            "SPONSOR_DECLINED": sum(1 for r in rows if r.outcome == "SPONSOR_DECLINED"),
            "quarantined_at_signoff2": 0, "held_at_close": 0, "dest_rejected_at_close": 0,
            "skip_not_no_information": sum(1 for r in rows if r.decision == "SKIP"
                                           and not r.outcome.startswith("NO_INFORMATION")),
        },
        "rows_by_dataset": by_ds,
    }


# --------------------------------------------------------------------------------------------
# H-251: cell-level lineage closures (A <-> B before the load, A -> B -> V after the final load)
# --------------------------------------------------------------------------------------------
def lineage(st, pk: dict, rb_final: dict, instances) -> dict:
    from vaultsim.keys import make_key

    tt = template_targets()
    status = {(ds, c): v[0] + (":" + v[1] if v[0] == "NO_INFORMATION" else "")
              for ds in st.rows for c in dataset_columns(ds) if c not in STRUCTURAL
              for v in [_column_status(ds, c)] if v[0] != "MAPPED"}
    cats: Counter = Counter()
    unexplained_a = 0
    explained_b = set()
    from .source import xpt_raw_values
    for ds, rs in st.rows.items():
        cols = dataset_columns(ds)
        for r in rs:
            raw = xpt_raw_values(r) if r.supplemental else None
            for c in cols:
                v = raw.get(c, "") if raw is not None else r.cols.get(c)
                if r.outcome == "NO_INFORMATION:DUPLICATE_ROW":
                    cats["NO_INFORMATION:DUPLICATE_ROW"] += 1
                elif r.outcome == "SPONSOR_DECLINED":
                    cats["SPONSOR_DECLINED"] += 1
                elif r.supplemental:
                    # H-266: every non-empty source column is carried RAW-exact in the supplemental row
                    k = make_key(*r.supp_key, c)
                    nonempty = not (v is None or (isinstance(v, str) and not v.strip()))
                    if nonempty and k in pk["sent"]:
                        explained_b.add(k)
                    if c in STRUCTURAL:
                        cats["consumed_key"] += 1
                    elif not nonempty:
                        cats["consumed_null"] += 1
                    elif k in pk["sent"]:
                        cats["consumed_value"] += 1
                    else:
                        unexplained_a += 1
                elif c in STRUCTURAL:
                    cats["consumed_key"] += 1
                elif status.get((ds, c), "NEW_ITEM") != "NEW_ITEM":
                    cats[status[(ds, c)]] += 1
                elif v is None or (isinstance(v, str) and not v.strip()):
                    cats["consumed_null"] += 1
                elif ds == "LBLOC" and c == "LBORRES" and v in ("ND", "-99"):
                    cats["consumed_null_by_rule"] += 1           # BP-25 sentinels (MAP_NULL)
                elif ds == "SV":
                    cats["consumed_value"] += 1                   # event date (event level, events.csv)
                else:
                    form = SUPPLEMENTAL.get((ds, c))
                    keys = {make_key(*(r.supp_key if form else r.target_key), it)
                            for it in tt.get(ds, {}).get(c, set())}
                    hit = keys & pk["sent"].keys()
                    if hit:
                        cats["consumed_value"] += 1
                        explained_b |= hit
                    else:
                        unexplained_a += 1
    total = sum(len(st.rows[ds]) * len(dataset_columns(ds)) for ds in st.rows)
    assert sum(cats.values()) + unexplained_a == total
    # B -> A: every value CRUCIBLE sends comes from a source cell or a declared plan constant
    constants = 0
    corrections = 0
    corrected = {}
    for i in instances:
        if i.row is not None and i.decision_value and i.profile == "T5":
            corrected.setdefault(i.row.uid, set()).update(i.decision_value)
    unexplained_b = 0
    for ds, rs in st.rows.items():
        if ds == "SV":
            continue
        for r in rs:
            if r.outcome != "LOADED" or r.supplemental:
                continue
            for it in r.truth:
                k = make_key(*r.target_key, it)
                if k in explained_b:
                    continue
                if it in tt.get(ds, {}).get(None, set()):
                    constants += 1
                elif it in corrected.get(r.uid, ()):
                    corrections += 1                              # value of a signed CORRECT (source cell null)
                else:
                    unexplained_b += 1
            for (sds, scol) in SUPPLEMENTAL:
                if sds != ds or r.supp_key is None:
                    continue
                value = r.cols.get(scol)
                if value is None or (isinstance(value, str) and not value.strip()):
                    continue                                  # null: no item value is sent
                if make_key(*r.supp_key, scol) in explained_b:
                    continue
                unexplained_b += 1                            # a supplemental value not traced to its source cell
    for ds, rs in st.rows.items():
        for r in rs:
            if not r.supplemental:
                continue
            for col, value in xpt_raw_values(r).items():
                if value == "":
                    continue
                if make_key(*r.supp_key, col) not in explained_b:
                    unexplained_b += 1
            # the two control items derive from the decision and the source key
            constants += 2
    s = rb_final["summary"]
    return {
        "a_cells_total": total,
        "a_cells_by_outcome": dict(sorted(cats.items())),
        "unexplained_ab": unexplained_a + unexplained_b,
        "b_item_values": len(pk["sent"]),
        "b_values_from_source_cells": len(explained_b),
        "b_values_from_constants": constants,
        "b_values_from_signed_corrections": corrections,
        # every occurred instance sent with a date, UNS instances opened by local-lab rows included (H-264)
        "b_event_dates": sum(1 for e in pk["load1"]["events"] if e["did_not_occur"] == "false" and e["event_date"]),
        "unexplained_abv": s["READBACK_MISMATCH"],
        "rule_effect_values": s["RULE_EFFECT"],
        "rule_effect_by_rule": rb_final["detail"]["rule_effect_by_rule"],
        "note": ("A = every cell of every source XPT dataset (structural columns included); a cell of a row with a "
                 "row outcome takes that outcome; consumed_value cells reach at least one value of B; B -> A counts "
                 "the sent item values (LBSRC is a plan constant). A -> B -> V: every sent value is read back equal "
                 "or as a RULE_EFFECT, and every value the loads wrote is sent or a RULE_EFFECT."),
    }


# --------------------------------------------------------------------------------------------
# loss and exclusion register (docs/23 §7, H-249/H-250)
# --------------------------------------------------------------------------------------------
def exclusion_register(st, instances, pkg, threads) -> dict:
    from .source import TECHNICAL_LIST

    entries = []
    for bp in ("BP-38", "BP-39", "BP-40"):
        x = next(i for i in instances if i.bp == bp).extra
        entries.append({"category": "data_item", "reason_code": "INTENTIONAL_DROP", "defect": bp,
                        "source": {"dataset": x["dataset"], "column": x["column"]}, "count": x["cells"],
                        "outcome": "dropped", "source_outcome": "NO_INFORMATION",
                        "triage": {"class": x["triage"], "rows_checked": x["rows_checked"], "counter_examples": 0,
                                   **({"function": x["function"]} if "function" in x else {})}})
    # the other closed-list columns of the generic_odm profile (no seeded defect: RECORDID, ACCSNUM)
    for ds in st.rows:
        for c in dataset_columns(ds):
            if c in TECHNICAL_LIST and (ds, c) not in COLUMN_OUTCOME:
                entries.append({"category": "data_item", "reason_code": "INTENTIONAL_DROP", "defect": None,
                                "source": {"dataset": ds, "column": c},
                                "count": sum(1 for r in st.rows[ds] if r.cols.get(c)),
                                "outcome": "dropped", "source_outcome": "NO_INFORMATION",
                                "triage": {"class": "TECHNICAL", "rows_checked": len(st.rows[ds]),
                                           "counter_examples": 0, "profile": "generic_odm",
                                           "carried_by": TECHNICAL_BY_PATH.get(c)},
                                "kept_in": "legacy archive"})
    for i in instances:
        if i.bp == "BP-05":
            entries.append({"category": "data_row", "reason_code": "DUPLICATE_ROW", "defect": "BP-05",
                            "source": {"dataset": i.row.ds, "xpt_row": i.row.xpt_row}, "count": 1,
                            "outcome": "NOT_SENT", "source_outcome": "NO_INFORMATION",
                            "triage": {"class": "DUPLICATE_ROW",
                                       "identical_to_record_id": i.extra["original_record_id"]}})

    for i in instances:
        if i.bp == "BP-28":
            entries.append({"category": "query", "reason_code": "QUERY_NOT_TRANSFERABLE", "defect": "BP-28",
                            "source": {"query_id": i.extra["query_id"], "category": i.extra["category"]},
                            "count": 1, "outcome": "ARCHIVED_ONLY"})
        elif i.bp == "BP-30":
            entries.append({"category": "attribute", "reason_code": "ORPHAN_REFERENCE", "defect": "BP-30",
                            "source": {"attributes_row": i.extra["attributes_row"]}, "count": 1,
                            "outcome": "ARCHIVED_ONLY"})
    carried = [t for t in threads if t.category == "carried"]
    entries += [
        {"category": "audit_trail", "reason_code": None, "source": {"dataset": "odm.xml", "element": "AuditRecord"},
         "count": pkg["odm"]["audit_records"], "outcome": "ARCHIVED_ONLY",
         "text": "Pre-migration audit trail: certified archive with join keys"},
        {"category": "signature", "reason_code": None, "source": {"dataset": "odm.xml", "element": "Signature"},
         "count": pkg["odm"]["signatures"], "outcome": "ARCHIVED_ONLY",
         "text": "Original signer and date of the legacy signatures (ESIG attributes carried)"},
        {"category": "query_authorship", "reason_code": None, "source": {"dataset": "queries.csv"},
         "count": sum(len(t.messages) for t in carried), "outcome": "ARCHIVED_ONLY",
         "text": "Original authors and local times of the carried query messages (attributed to the Migration User)"},
    ]
    for n, e in enumerate(entries, start=1):
        e["entry"] = n
    by_reason = Counter(e["reason_code"] for e in entries if e["reason_code"])
    return {
        "entries": len(entries),
        "by_reason": {k: by_reason.get(k, 0) for k in ("INTENTIONAL_DROP", "DUPLICATE_ROW", "SPONSOR_DECLINED",
                                                       "QUERY_NOT_TRANSFERABLE", "ORPHAN_REFERENCE")},
        "by_category": dict(sorted(Counter(e["category"] for e in entries).items())),
        "by_source_outcome": {k: sum(1 for e in entries if e.get("source_outcome") == k)
                              for k in ("NO_INFORMATION", "SPONSOR_DECLINED")},
        "by_defect": dict(sorted(Counter(e["defect"] for e in entries if e.get("defect")).items(),
                                 key=lambda kv: int(kv[0][3:]))),
        "archived_only_only_for_sponsor_declined_data": True,
        "note_rows": "H-266: the rows of BP-06 and BP-31 are loaded in the supplemental forms, not archived only",
        "not_in_register": {"BP-21": "exact unit conversion (docs/23 §7.2)",
                            "BP-08/BP-10": "placed in UNS by assign_unscheduled (loaded)",
                            "BP-22": "glucose carried after the codelist extension DC-B_poor-03",
                            "BP-41/BP-27": "carried through the applied design changes DC-B_poor-01/02",
                            "BP-26": "carried RAW-exact in the supplemental form DMSUPP by the applied design "
                                     "change DC-B_poor-04 (H-265): no source column stays in the archive",
                            "BP-06/BP-31": "loaded whole in the dataset's supplemental form by LOAD_SUPPLEMENTAL "
                                           "(H-266): no source row stays archive-only"},
        "list": entries,
    }


# --------------------------------------------------------------------------------------------
# EXPECTED.json
# --------------------------------------------------------------------------------------------
def defect_summary(st, instances) -> list[dict]:
    out = []
    groups: dict[str, list] = {}
    for i in instances:
        groups.setdefault(i.bp, []).append(i)
    for bp in sorted(groups, key=lambda b: int(b[3:])):
        g = groups[bp]
        cells = sum(len(_cells(i)) for i in g) if any(i.row for i in g) else g[0].extra.get("cells", 0)
        out.append({
            "id": bp,
            "instances": len(g),
            "cells": cells,
            "reason_code": dict(sorted(Counter(str(i.reason_code) for i in g).items())),
            "profile": dict(sorted(Counter(str(i.profile) for i in g).items())),
            "decision": dict(sorted(Counter(str(i.decision) for i in g).items())),
            "final_row_status": dict(sorted(Counter(str(i.expected_final) for i in g).items())),
            "register_entries": sum(1 for i in g if i.exclusion),
        })
    return out


def package_levels(pk: dict) -> dict:
    ev = pk["load1"]["events"]
    subjects = {(e["site"], e["subject"]) for e in ev}
    seen = set()
    forms = set()
    for load in ("load1", "load2", "load3"):
        for rows in pk[load]["forms"].values():
            for r in rows:
                k = tuple(r[k] for k in ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                         "form_seq", "item_group", "item_group_seq"))
                seen.add(k)
                forms.add(k[:7])
    return {"subjects": len(subjects), "events_occurred": sum(1 for e in ev if e["did_not_occur"] == "false"),
            "events_dno": sum(1 for e in ev if e["did_not_occur"] == "true"), "forms": len(forms),
            "item_groups": len(seen), "item_values": len(pk["sent"])}


def expected_document(exp: dict, S: dict, pkg: dict, cls: dict, dec: dict, pk: dict, rb: dict, rb2: dict,
                      inject_main: dict, var: dict, changes: list, applied: list, mode_alone: dict) -> dict:
    from . import design_changes as DCM

    st, instances, threads, attrs = S["st"], S["inj"].instances, S["threads"], S["attrs"]
    by = lambda bp: [i for i in instances if i.bp == bp]  # noqa: E731
    exp["source"] = {
        "datasets": dict(pkg["rows"]),
        "base_rows": {ds: sum(1 for r in rows if not r.added) for ds, rows in st.rows.items()},
        "added_rows": {ds: sum(1 for r in rows if r.added) for ds, rows in st.rows.items()},
        "odm": {"item_data": pkg["odm"]["item_data"], "audit_records": pkg["odm"]["audit_records"],
                "signatures": pkg["odm"]["signatures"], "subjects": pkg["odm"]["subjects"],
                "study_events": pkg["odm"]["study_events"], "forms": pkg["odm"]["forms"],
                "item_groups": pkg["odm"]["item_groups"], "by_transaction": pkg["odm"]["by_transaction"]},
        "queries": {"threads": len(threads), "messages": pkg["query_messages"]},
        "attributes": pkg["attributes"],
        "raw_byte_patches": pkg["patches"],
        "subjects": len(st.subjects), "scheduled_events": len(st.subjects) * 11,
        "events_occurred": sum(len(v) for v in st.occurred.values()), "events_dno": len(st.dno),
        "lbloc_date_categories": S["lbloc"] if isinstance(S["lbloc"], dict) else None,
    }
    exp["gate1"] = {"stops": [], "duplicate_rows": len(by("BP-05")),
                    "findings": {"DUPLICATE_ROW": len(by("BP-05")), "ENCODING_INVALID": len(by("BP-03"))}}
    exp["pairs"] = pair_counts(st)
    exp["source_outcomes"] = source_outcomes(st, instances)
    exp["design_changes"] = DCM.summary(changes, applied)
    exp["design_gap"] = {"proposed_items": DCM.proposed_items(changes),
                         "max_new_items_per_study": DCM.MAX_NEW_ITEMS_PER_STUDY,
                         "blocked": DCM.proposed_items(changes) > DCM.MAX_NEW_ITEMS_PER_STUDY,
                         "codelist_extensions": sum(len(c["codelist_extensions"]) for c in changes)}
    exp["final_casebook_version"] = mode_alone["final_casebook_version"]
    manual = cls["manual_review_rows"]
    exp["manual_review_count"] = len(manual)
    exp["manual_review"] = {
        "max_manual_review_records": 50,
        "by_defect": dict(sorted(Counter(next(d for d in r.defects if d.startswith("BP-") and ":" not in d
                                              and d not in ("BP-21", "BP-24", "BP-29", "BP-34"))
                                         for r in manual).items(), key=lambda kv: int(kv[0][3:]))),
        "by_reason": dict(sorted(Counter(_t5_reason(r, instances) for r in manual).items())),
        "by_decision": dict(sorted(Counter(r.decision for r in manual).items())),
        "inherited_not_counted": sum(1 for rows in st.rows.values() for r in rows if r.inherited),
        "gate2_passes": len(manual) <= 50,
    }
    exp["patterns"] = [
        {"id": "PAT-BP20", "defect": "BP-20", "reason_code": "OUT_OF_RANGE", "profile_before": "T4",
         "cells": len(by("BP-20")), "resolution": "amendment AMD-01 ACCEPT", "profile_after": "T2"},
        {"id": "PAT-BP21", "defect": "BP-21", "kind": "convertible unit", "rows": len(by("BP-21")),
         "cells": 2 * len(by("BP-21")), "resolution": "amendment AMD-02 normalize_unit", "profile_after": "T2",
         "register_entry": False},
        {"id": "PAT-UNS", "defects": ["BP-08", "BP-10"], "reason_code": "HIERARCHY_INCOMPLETE",
         "rows": sum(1 for i in instances if i.decision == "POLICY assign_unscheduled"),
         "resolution": "policy POL-UNS (CHANGE_OPS assign_unscheduled)",
         "unscheduled_instances": len(st.uns_instances),
         "instances": [{"subject": u["subject"], "event_group_seq": u["event_group_seq"],
                        "event_date": u["event_date"], "legacy_visit": u["legacy_visit"], "rows": u["rows"]}
                       for u in st.uns_instances]},
    ]
    exp["defects"] = defect_summary(st, instances)
    exp["defects_file"] = "defects.json (one entry per instance, with cells)"
    exp["cascades"] = {
        "BP-11": {"subject": CASCADE_SUBJECT, "parent": "DM",
                  "disposition": "PARENT_QUARANTINED until RELEASE_QUARANTINE (before sign-off 2)",
                  "children_parent_quarantined": dict(sorted(Counter(
                      r.ds for rows in st.rows.values() for r in rows
                      if r.inherited == "PARENT_QUARANTINED").items())),
                  "quarantined_at_signoff2": 0, "final_row_status": "LOADED_CREATED"},
        "BP-10": {"sv_rows": len(by("BP-10")), "children_following_placement": dict(sorted(Counter(
            r.ds for ds in ("VS", "LB") for r in st.rows[ds] if r.uns).items())),
            "rows_loaded": sum(1 for ds in ("SV", "VS", "LB") for r in st.rows[ds] if r.uns)},
    }
    exp["exclusion_register"] = exclusion_register(st, instances, pkg, threads)
    carried = [t for t in threads if t.category == "carried"]
    exp["queries"] = {
        "carried": len(carried), "not_transferable": len(threads) - len(carried),
        "not_transferable_by_category": dict(sorted(Counter(t.category for t in threads
                                                            if t.category != "carried").items())),
        "carried_by_level": dict(sorted(Counter(t.level for t in carried).items())),
        "long_ids": [{"query_id": t.qid, "short_id": short_query_id(t.qid),
                       "rule": "QH- and the first 18 hex digits of the plain BLAKE3 digest of the legacy id, "
                               "recorded in the join index"}
                      for t in threads if t.long_id],
        "status_map": {"OPEN": "1", "ANSWERED": "2", "CLOSED": "3"},
    }
    exp["audit_archive"] = {
        "audit_records": pkg["odm"]["audit_records"], "item_data": pkg["odm"]["item_data"],
        "gaps": len(by("BP-29")), "gap_reason": "SUSPECT_EVIDENCE",
        "gaps_by_kind": dict(sorted(Counter(i.extra["gap"] for i in by("BP-29")).items())),
        "migrated_value": "the XPT value",
    }
    exp["attributes"] = {
        "rows": pkg["attributes"], "carried": sum(1 for a in attrs if a.carried),
        "not_carried": sum(1 for a in attrs if not a.carried),
        "carried_by_attribute": dict(sorted(Counter(a.attribute for a in attrs if a.carried).items())),
    }
    exp["package"] = {
        "loads": 3,
        "load_order": ["design changes DC-B_poor-01..05 applied (vaultsim apply-design-change), re-baseline, "
                       "sign-off 1 again",
                       "load 1 (run 2): subjects, events (occurred, UNS instances, did-not-occur, LOGS), DM, SC, VS, "
                       "AE, CM, the supplemental forms and queries, attributes; inject reject: the BP-32 VS form is "
                       "rejected",
                       "load 2 (run 2): LB (central and local, union_tag), dependent on the VS form of the same event "
                       "(DEP-LB-VS); the 18 LB groups of the rejected form are held (PARENT_NOT_LOADED)",
                       "load 3 (corrective child run run_3, no inject): the rejected VS form and its 18 LB groups"],
        "per_level": package_levels(pk),
        "values_held_after_run2": len(pk["held_after_run2"]),
        "held_after_run2_by_reason": dict(sorted(Counter(h[1] for h in pk["held_after_run2"].values()).items())),
        "short_query_ids": sum(1 for t in carried if len(t.qid) > 50),
    }
    exp["readback"] = dict(rb["summary"])
    exp["readback_detail"] = {k: v for k, v in rb["detail"].items() if k not in ("mismatch_changed",
                                                                                   "mismatch_missing")}
    exp["readback_after_run2"] = dict(rb2["summary"])
    exp["readback_after_run2_detail"] = {"dest_rejected_forms": rb2["detail"]["dest_rejected_forms"]}
    exp["lineage"] = lineage(st, pk, rb, instances)
    exp["load_holds"] = {
        "DEST_COLLISION": {"subjects": list(COLLISION_SUBJECTS), "gate": "GATE 4",
                           "rows": sum(1 for rows in st.rows.values() for r in rows if r.hold == "DEST_COLLISION"),
                           "resolution": "LOAD_SUPPLEMENTAL (SPN-03)", "final_row_status": "LOADED_CREATED"},
        "PARENT_NOT_LOADED": {"form_key": rejected_form_key(),
                              "lb_item_groups": sum(1 for r in st.rows["LB"] if r.hold == "PARENT_NOT_LOADED") +
                              sum(1 for r in st.rows["LBLOC"] if r.hold == "PARENT_NOT_LOADED"),
                              "resolution": "corrective child load run_3", "final_row_status": "LOADED_CREATED"},
        "at_close": {"QUARANTINED": 0, "HELD": 0, "DEST_REJECTED": 0},
    }
    exp["rule_effects"] = {
        "R01": rb["detail"]["rule_effect_by_rule"].get("R01", 0),
        "R02": rb["detail"]["rule_effect_by_rule"].get("R02", 0),
        "R03_system_queries": rb["detail"]["system_queries_by_rule"].get("R03", 0),
        "R01_subjects": sorted(i.row.subject for i in by("BP-34") if i.extra.get("rule") == "R01"),
        "note": ("R02 derives BMI for every loaded VS record with weight and height (not sent: RULE_EFFECT). With "
                 "V_vault/variants/no_sds/ every effect is flagged for review and none is accepted."),
    }
    exp["inject_files"] = [
        {"path": "inject/reject.json", "used_by": "main run (loads 1 and 2; not the corrective load 3)",
         "reject": inject_main["reject"]},
        {"path": "variants/mutate/inject/mutate.json", "used_by": "variant mutate (BP-33)"},
    ]
    exp["variants"] = {name: {"variant_json": f"variants/{name}/variant.json", "defect": v["defect"],
                              "files": [e["path"] for e in v["replaces"] + v["adds"]], **v["expected"]}
                       for name, v in sorted(var.items())}
    exp["modes"] = {"standalone": mode_alone,
                    "resident": {"step": 2, "computed_in": "RESIDENT_EXPECTED.json",
                                 # second migration: the resident is at version 2 after DC-A-01 (H-253)
                                 "base_casebook_version": "2",
                                 "final_casebook_version": str(2 + sum(1 for a in applied if a.get("applied"))),
                                 "casebooks_written": mode_alone["casebooks_written"],
                                 "held_collisions": len(COLLISION_SUBJECTS),
                                 "design_changes": [a["change_id"] for a in applied if a.get("applied")],
                                 "oracle": "crucible_testdata.sets.b_poor.run_oracle(db, resident=True)"}}
    exp["corrections_to_docs25"] = [{
        "defect": "BP-32",
        "docs25_says": "the 18 LB item groups of that event that the plan declares dependent are Failed-Parent",
        "actual": ("vaultsim lists only the rejected VS form's own item group as Failed-Parent (1 item group, "
                   "9 item values). The 18 LB item groups are not reported by the target: CRUCIBLE's plan "
                   "(DEP-LB-VS) holds them in load 2 with PARENT_NOT_LOADED; all 19 are loaded by run_3."),
        "expected_here": {"Failed-Parent_item_groups": 1, "lb_item_groups_held_PARENT_NOT_LOADED": sum(
            1 for ds in ("LB", "LBLOC") for r in st.rows[ds] if r.hold == "PARENT_NOT_LOADED")},
    }, {
        "defect": "BP-39/BP-40/BP-41",
        "docs25_says": "150 / 530 / 150 cells",
        "actual": ("the columns exist on every row, injected rows included: AE has 152 rows (BP-07 adds 2), VS has "
                   "536 rows (BP-05 adds 2, BP-10 adds 4); base-row cells are 150 / 530 / 150"),
    }]
    exp["notes"] = NOTES
    exp["rejected_vs_form"] = {"subject": REJECTED_VS_FORM[0], "event": REJECTED_VS_FORM[1]}
    exp["decisions_file"] = "decisions.json"
    exp["decisions_summary"] = {"row_decisions": len(dec["row_decisions"]),
                                "row_decisions_by_action": dict(sorted(Counter(d["action"] for d in
                                                                               dec["row_decisions"]).items())),
                                "policies": len(dec["policies"]), "amendments": len(dec["amendments"]),
                                "sponsor_decisions": len(dec["sponsor_decisions"]),
                                "design_changes": len(dec["design_changes"])}
    return exp


def _t5_reason(r, instances) -> str:
    for i in instances:
        if i.row is r and i.profile == "T5":
            return i.reason_code
    return "?"


NOTES = [
    "XPT v5 limits character values to 200 bytes: the 230-character AE terms (BP-18) are exported as AETERM "
    "(characters 1-200) plus the continuation column AETERM2; odm.xml holds the whole value; package.json maps "
    "both columns to the ODM item AETERM.",
    "BP-09: odm.xml keeps the two VS records under their true event (ODM cannot express an empty event key); "
    "the XPT EVENTOID is empty.",
    "Log forms (AE, CM) have an empty XPT EVENTOID; odm.xml places them in the legacy common event LOGS.",
    "BP-03: odm.xml holds the intended Unicode characters; the XPT bytes are Windows-1252. This difference is the "
    "encoding defect, not a BP-29 gap.",
    "BP-21 is not injected on subject XP301-003-8016 (BP-11 receives no other defect), so it covers every other "
    "VS row of site 003.",
    "BP-32 uses the plan dependency DEP-LB-VS declared by B_poor's decisions.json (each central LB item group "
    "depends on the VS form of the same event); LB is therefore sent in a second load, and the corrective child "
    "load (load 3) carries the rejected form and its 18 LB groups before close (H-250).",
    "BP-06: three LB copies are added. Pairs 1-2: the copy is another test of the same sample with a mistyped test "
    "code (CORRECT of LBTESTCD to PHOS / PROT, both rows loaded); pair 3: a repeat sample (accession + 'R') "
    "LOAD_SUPPLEMENTAL into LBSUPP with its reason and sponsor sign-off SPN-02 (H-266).",
    "AESERDEC (BP-39) and LSTCHGDT (BP-40) are export columns, not ODM ItemData (package.json roles 'decode' and "
    "'technical'); the generic_odm technical list assumed here is in template.source_profile_technical_list.",
    "Design changes (design_changes/*.json) are written for a fresh copy of V_vault/vault.db (base versions 1 to 5); "
    "in the resident run run_oracle(resident=True) re-bases each on the vault's current version.",
    "H-265/H-266 (docs/23 §3.7): DM.ETHOTH (BP-26) has no casebook item and is not declined. The approved design "
    "change DC-B_poor-04 adds the supplemental form DMSUPP and every DM row has one DMSUPP row (same subject, event "
    "and repeat keys), with ETHOTH loaded RAW-exact where the source has a value (6 cells). DC-B_poor-05 extends "
    "DMSUPP with every DM column plus SUPPREASON and SUPPSRCKEY and creates the other <FORM>SUPP forms; the rows "
    "decided LOAD_SUPPLEMENTAL (BP-06 copy, BP-31 rows) are loaded whole in their dataset's supplemental form, and "
    "no source column or row stays only in the archive.",
    "The rulepack manifest uses sha256 digests (the framework has no BLAKE3).",
    "The query short-id algorithm in EXPECTED.json is illustrative; CRUCIBLE's own algorithm decides the id.",
    "Did-not-occur events are declared in decisions.json (plan_declarations) with dno_reason MISSED.",
    "Golden readback figures come from vaultsim loading the generator's ideal packages into a copy of "
    "V_vault/vault.db (inject reject on loads 1-2, rules on); vaultsim is the test double, not CRUCIBLE.",
]
