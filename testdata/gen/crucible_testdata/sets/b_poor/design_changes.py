"""B_poor design changes (H-249; docs/23 §3.4, interface ``crucible.design_change.v1``).

One change per source dataset, applied in this order by ``vaultsim apply-design-change`` (the study
designer of the test sets) before sign-off 1 is given again:

==============  =======  =========================================================  ==================
change          dataset  content                                                    review
==============  =======  =========================================================  ==================
DC-B_poor-01    AE       new item ``AE.AECONTRT``, codelist ``NY`` (BP-41)          APPROVED, applied
DC-B_poor-02    SC       new form ``SC`` in event group ``SCR``: ``SCEDU``,         APPROVED, applied
                         ``SCHAND`` with two study codelists (BP-27)
DC-B_poor-03    LBLOC    codelist extension ``LBUNIT.MMOL_L`` (BP-22 glucose)       APPROVED, applied
DC-B_poor-04    DM       new supplemental form ``DMSUPP`` with ``ETHOTH``      APPROVED, applied
                         (BP-26, H-265)
==============  =======  =========================================================  ==================

Standalone (fresh copy of ``V_vault/vault.db``) the casebook version goes 1 → 2 → 3 → 4 → 5. H-265
(docs/23 §3.7): no source column is declined; a column with data that has no casebook item is carried
RAW-exact in its dataset's supplemental form ``<FORM>SUPP``, "Supplemental data: source columns with
no casebook item (H-265); no edit checks". The variant ``no_sponsor_signoff`` builds the change with
``decline_ethoth=True``: the pre-H-265 declined version that its missing sponsor sign-off leaves
waiting. The files are canonical JSON (sorted keys, UTF-8, LF).
"""

from __future__ import annotations

import json

from .study import SC_EDUCATION, SC_HANDEDNESS

MAX_NEW_ITEMS_PER_STUDY = 10
SPONSOR_ROLE = "sponsor_data_owner"
SUPP_FORM_LABEL = "Supplemental data: source columns with no casebook item (H-265); no edit checks"
ETHOTH_LABEL = "Ethnicity, other, specify"


def _review(decision: str, signoff: str, **kw) -> dict:
    return {"decision": decision, "approver_role": "Supervisor", "external_signoff_role": SPONSOR_ROLE,
            "proposer_role": "Operator", "sponsor_signoff_ref": signoff, **kw}


def _item(dataset, column, proposal, evidence, review, new_codelist=None, observed=None) -> dict:
    return {"source": {"dataset": dataset, "column": column}, "triage_class": "CLINICAL",
            "search_evidence": evidence, "proposal": proposal, "new_codelist": new_codelist, "review": review,
            "observed": observed or {}}


def _proposal(form, item, label, type_, length=None, codelist=None) -> dict:
    return {"form": form, "item_group": form, "item": item, "label": label, "type": type_, "length": length,
            "precision": None, "codelist": codelist, "required": False}


def _ev(item: str, why: str) -> dict:
    return {"item": item, "rejected_because": why}


def _change(n: int, dataset: str, base: int, items=(), new_forms=(), exts=()) -> dict:
    return {"schema": "crucible.design_change.v1", "change_id": f"DC-B_poor-{n:02d}", "study": "XP-301",
            "base_casebook_version": base, "source_dataset": dataset, "items": list(items),
            "new_forms": list(new_forms), "codelist_extensions": list(exts)}


def _study_codelist(name: str, codes: list[str]) -> dict:
    return {"name": name, "source": {"kind": "study"},
            "entries": [{"code": c, "label": c.capitalize(), "nci_code": None, "order": i}
                        for i, c in enumerate(codes, start=1)]}


#: H-266: the supplemental form of each dataset whose rows can be decided LoadSupplemental. DM already
#: has DMSUPP from DC-B_poor-04 (H-265); the others are created by DC-B_poor-05.
SUPP_FORMS = {"DM": "DMSUPP", "SV": "SVSUPP", "VS": "VSSUPP", "LB": "LBSUPP", "AE": "AESUPP", "CM": "CMSUPP",
              "SC": "SCSUPP"}
SUPP_ROW_LABEL = ("Supplemental data: whole rows the casebook cannot take (H-266), RAW-exact, plus SUPPREASON  "
                  "and SUPPSRCKEY; no edit checks")
CONTROL_LABELS = {"SUPPREASON": "Reason and reference of the supplemental row",
                  "SUPPSRCKEY": "Source key of the supplemental row"}
EVENT_GROUP_ORDER = ["SCR", "BL", "WK02", "WK04", "WK08", "WK12", "WK16", "WK20", "WK24", "EOT", "FU", "LOGS",
                     "UNS"]


def _supp_columns(ds: str) -> list[tuple[str, str]]:
    from .source import columns_of

    cols = [(c.name, c.label or c.name) for c in columns_of(ds)]
    cols += [(name, CONTROL_LABELS[name]) for name in ("SUPPREASON", "SUPPSRCKEY")]
    return cols


def _supp_events(ds: str) -> list[str]:
    groups = set()
    if ds in ("AE", "CM"):
        groups.add("LOGS")
    elif ds in ("DM", "SC"):
        groups.add("SCR")
    else:
        groups.update(["SCR", "BL", "WK02", "WK04", "WK08", "WK12", "WK16", "WK20", "WK24", "EOT", "FU"])
    return [g for g in EVENT_GROUP_ORDER if g in groups]


def _supp_item_entries(ds: str, form: str, signoff: str, skip: tuple = ()) -> tuple[list[dict], list[dict]]:
    """The proposals of the supplemental form of ``ds`` (one item per source column plus SUPPREASON and
    SUPPSRCKEY) and their reviewed ``items[]`` entries (H-266)."""
    proposals = []
    entries = []
    for name, label in _supp_columns(ds):
        if name in skip:
            continue
        proposal = _proposal(form, name, label[:250], "text", 250)
        proposals.append(proposal)
        entry = _item(ds, name, proposal, [_ev("DM.ETHOTH", "supplemental_form")],
                      _review("APPROVED", signoff, approver_identity="test.supervisor2"),
                      observed={"raw_exact": True, "supplemental_form": form})
        entry["supplemental"] = True
        entries.append(entry)
    return proposals, entries


def build_changes(st, decline_ethoth: bool = False) -> list[dict]:
    """The four change documents, from the observed source values. ``decline_ethoth`` builds DC-B_poor-04
    as it was before H-265 (the sponsor declined DM.ETHOTH): the variant no_sponsor_signoff only."""
    dm = st.rows["DM"]
    ethoth = [r.cols["ETHOTH"] for r in dm if r.cols.get("ETHOTH")]
    sc = st.rows["SC"]
    edu = [c for c in SC_EDUCATION if any(r.cols["SCEDU"] == c for r in sc)]
    hand = [c for c in SC_HANDEDNESS if any(r.cols["SCHAND"] == c for r in sc)]
    ae = st.rows["AE"]

    contrt = [r.cols["AECONTRT"] for r in ae]
    dc1 = _change(1, "AE", 1, items=[_item(
        "AE", "AECONTRT", _proposal("AE", "AECONTRT", "Treatment given for the event", "codelist", codelist="NY"),
        [_ev("AE.AEACN", "codelist"), _ev("CM.CMINDC", "form"), _ev("AE.AESER", "score_below_min"),
         _ev("AE.AEOUT", "codelist"), _ev("CM.CMTRT", "form")],
        _review("APPROVED", "SPN-DC-01", approver_identity="test.supervisor2",
                self_approval_attempt={"identity": "test.operator1", "result": "CAPABILITY_DENIED"}),
        observed={"rows": len(ae), "non_empty": len(contrt), "distinct": len(set(contrt)), "closed_set": True,
                  "codelist_match": "NY (CDISC CT C66742)"})])

    sc_props = [_proposal("SC", "SCEDU", "Education level", "codelist", codelist="SCEDU"),
                _proposal("SC", "SCHAND", "Handedness", "codelist", codelist="SCHAND")]
    dc2 = _change(2, "SC", 2, items=[
        _item("SC", "SCEDU", sc_props[0],
              [_ev("DM.ETHNIC", "codelist"), _ev("DM.RACE", "codelist"), _ev("MH.MHTERM", "form"),
               _ev("DM.COUNTRY", "codelist"), _ev("DS.DSTERM", "form")],
              _review("APPROVED", "SPN-DC-02", approver_identity="test.supervisor2"), new_codelist=_study_codelist("SCEDU", edu),
              observed={"rows": len(sc), "non_empty": len(sc), "distinct": len(edu), "closed_set": True}),
        _item("SC", "SCHAND", sc_props[1],
              [_ev("DM.SEX", "codelist"), _ev("VS.VSPOS", "codelist"), _ev("MH.MHTERM", "form"),
               _ev("DM.RACE", "codelist"), _ev("DS.DSTERM", "form")],
              _review("APPROVED", "SPN-DC-02", approver_identity="test.supervisor2"), new_codelist=_study_codelist("SCHAND", hand),
              observed={"rows": len(sc), "non_empty": len(sc), "distinct": len(hand), "closed_set": True})],
        new_forms=[{"form": "SC", "label": "Subject Characteristics", "item_group": "SC", "repeating": False,
                    "event_groups": ["SCR"], "items": sc_props}])

    glu = [r for r in st.rows["LBLOC"] if r.cols.get("LBORRESU") == "mmol/L"]
    dc3 = _change(3, "LBLOC", 3, exts=[{
        "codelist": "LBUNIT", "code": "MMOL_L", "decode": "mmol/L", "nci_code": "C64387",
        "source_values": ["mmol/L"], "cells": len(glu),
        "search_evidence": [{"code": "MG_DL", "rejected_because": "different unit; no exact conversion declared"}],
        "review": _review("APPROVED", "SPN-DC-03", approver_identity="test.supervisor2")}])

    eth_evidence = [_ev("DM.ETHNIC", "codelist"), _ev("DM.RACE", "codelist"), _ev("MH.MHTERM", "form"),
                    _ev("AE.AETERM", "form"), _ev("CM.CMINDC", "form")]
    eth_observed = {"rows": len(dm), "non_empty": len(ethoth), "distinct": len(set(ethoth)),
                    "max_length": max(len(x) for x in ethoth), "closed_set": False,
                    "legacy_item_oid": "ETHNIC_OTHER_TEXT"}
    if decline_ethoth:
        dc4 = _change(4, "DM", 4, items=[_item(
            "DM", "ETHOTH", _proposal("DM", "ETHOTH", ETHOTH_LABEL, "text", 200), eth_evidence,
            _review("SPONSOR_DECLINED", "SPN-01", approver_identity="test.supervisor2",
                    destination="SPONSOR_DECLINED",
                    rationale="The sponsor declines the addition; the free-text ethnicity stays in the certified "
                              "archive"),
            observed=eth_observed)])
        return [dc1, dc2, dc3, dc4]
    eth_prop = _proposal("DMSUPP", "ETHOTH", ETHOTH_LABEL, "text", 200)
    dc4 = _change(4, "DM", 4, items=[_item(
        "DM", "ETHOTH", eth_prop, eth_evidence,
        _review("APPROVED", "SPN-DC-04", approver_identity="test.supervisor2"),
        observed=dict(eth_observed, raw_exact=True, supplemental_form="DMSUPP"))],
        new_forms=[{"form": "DMSUPP", "label": SUPP_FORM_LABEL, "item_group": "DMSUPP", "repeating": True,
                    "event_groups": ["SCR"], "items": [eth_prop]}])
    # H-266: the whole-row supplemental forms (docs/23 §3.7). DMSUPP is extended with the remaining DM
    # columns and the two control items; the other datasets with rows decided LoadSupplemental get their
    # own <FORM>SUPP form. Items are marked `supplemental`: they do not count towards the automatic
    # design-gap cap (the cap guards unmapped casebook columns).
    items5: list[dict] = []
    forms5: list[dict] = []
    dm_props, dm_entries = _supp_item_entries("DM", "DMSUPP", "SPN-DC-05", skip=("ETHOTH",))
    items5.extend(dm_entries)
    for ds, form in SUPP_FORMS.items():
        if ds == "DM":
            continue
        props, entries = _supp_item_entries(ds, form, "SPN-DC-05")
        items5.extend(entries)
        forms5.append({"form": form, "label": SUPP_ROW_LABEL, "item_group": form, "repeating": True,
                       "event_groups": _supp_events(ds), "items": props})
    dc5 = _change(5, "XP-301", 5, items=items5, new_forms=forms5)
    return [dc1, dc2, dc3, dc4, dc5]


def proposed_items(changes: list[dict]) -> int:
    """Items proposed (before review): the guard rail max_new_items_per_study counts these. The rows'
    supplemental forms (marked `supplemental`, H-266) do not tap the cap meant for unmapped casebook columns."""
    return sum(1 for c in changes for x in c["items"] if not x.get("supplemental"))


def change_text(change: dict) -> str:
    return json.dumps(change, sort_keys=True, ensure_ascii=False, indent=2) + "\n"


def summary(changes: list[dict], applied: list[dict]) -> list[dict]:
    by = {a["change_id"]: a for a in applied}
    out = []
    for c in changes:
        a = by.get(c["change_id"], {})
        kind = ("new_form" if c["new_forms"] else "codelist_extension" if c["codelist_extensions"] and not c["items"]
                else "new_items")
        out.append({
            "change_id": c["change_id"], "file": f"design_changes/{c['change_id']}.json", "dataset": c["source_dataset"],
            "kind": kind,
            "items": [{"form": x["proposal"]["form"], "item": x["proposal"]["item"], "type": x["proposal"]["type"],
                       "codelist": x["proposal"]["codelist"],
                       "new_codelist": (x["new_codelist"] or {}).get("name"), "decision": x["review"]["decision"],
                       "proposer": "Operator (test.operator1)", "approver": "Supervisor (test.supervisor2)",
                       "sponsor_signoff_ref": x["review"]["sponsor_signoff_ref"]} for x in c["items"]],
            "codelist_extensions": [{"codelist": x["codelist"], "code": x["code"], "nci_code": x["nci_code"],
                                     "decision": x["review"]["decision"]} for x in c["codelist_extensions"]],
            "new_forms": [{"form": f["form"], "event_groups": f["event_groups"]} for f in c["new_forms"]],
            "sponsor_signoff": True,
            "applied": bool(a.get("applied")),
            "base_version": a.get("base_version"), "applied_version": a.get("new_version"),
            "verification": "EXACT" if a.get("applied") else None,
            "rejected_self_approval": sum(1 for x in c["items"] if x["review"].get("self_approval_attempt")),
            "reason_not_applied": a.get("reason"),
        })
    return out
