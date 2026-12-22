"""A_control's triage and design change (docs/25 §3.6 A-F1, A-F2; H-249).

Generator side: computed from the converted package (``convert.Package``) and the visit map, written to
``A_control/design_changes/<change_id>.json`` (``crucible.design_change.v1``) and to ``decisions.json``. The
oracle (``oracle.py``) re-evaluates every triage rule from the **written** files on its own and fails if it
disagrees; it then applies the change with ``vaultsim apply-design-change`` before the load.

Triage of the source columns without a target item in design version 1:

- ``DM.DTHFL``: ``REDUNDANT`` if on every row ``DTHFL = 'Y'`` exactly when the subject has a ``DS`` record with
  ``DSDECOD = 'DEATH'`` and empty otherwise (declared function of the mapped ``DS`` disposition); else
  ``CLINICAL`` -> item ``DTHFL`` (codelist ``NY``) on form ``DM`` in change ``DC-A-02``.
- ``QS.QSDAT``: ``REDUNDANT`` if on every row it equals ``SV.SVSTDAT`` of the same subject and legacy event
  (``EVENTOID``, ``EVENTSEQ``): a copy of the visit date, which is ``MAPPED`` to the event date of the mapped
  event (declared function, H-249, H-255). Proven on 100 % of the rows; one counter-example and it is
  ``CLINICAL`` -> item ``QSDAT`` on the new form.
- ``QS.QSCAT``, ``QS.QSTESTCD``, ``QS.QSORRES``: ``CLINICAL`` (questionnaire responses; the exhaustive search
  over the 8 forms of version 1 finds no questionnaire form) -> **new form** ``QS`` in change ``DC-A-01``.

Names follow CDASH (QS domain) and the V_vault convention (item group = form name). Lengths come from the
data. ``QSCAT`` gets a sponsor codelist: CDISC CT ``C100129`` (Category of Questionnaire) was searched and holds
an exact term for one instrument only (``DAD``); the other five pilot categories are other versions of an
instrument (``NPI`` is the 12-item NPI, the pilot has NPI-X; ``MHIS-NACC`` is the NACC version of the Hachinski
score) or absent (ADAS-Cog, MMSE, CIBIC+). ``QSTESTCD`` keeps the pilot's test codes as text: CT's
per-instrument test-code codelists do not hold them.
"""

from __future__ import annotations

STUDY = "XP-301"
BASE_VERSION = 1
SIGNOFF = {"decision": "APPROVED", "approver_role": "Supervisor", "proposer_role": "Operator",
           "external_signoff_role": "sponsor_data_owner"}
SPONSOR_SIGNOFF_REFS = {"DC-A-01": "SPONSOR-CDISCPILOT01-QS-DC1", "DC-A-02": "SPONSOR-CDISCPILOT01-DM-DC2"}

#: pilot QSCAT value -> (design code, CT term of C100129 with the same meaning or None)
QSCAT_CODES = {
    "ALZHEIMER'S DISEASE ASSESSMENT SCALE": ("ADAS", None),
    "CLINICIAN'S INTERVIEW-BASED IMPRESSION OF CHANGE (CIBIC+)": ("CIBIC", None),
    "DISABILITY ASSESSMENT FOR DEMENTIA (DAD)": ("DAD", ("DAD", "C105165")),
    "MINI-MENTAL STATE": ("MMSE", None),
    "MODIFIED HACHINSKI ISCHEMIC SCORE": ("HACH", None),
    "NEUROPSYCHIATRIC INVENTORY - REVISED (NPI-X)": ("NPIX", None),
}
#: closest existing items of design version 1 and why they cannot carry the column (search evidence)
SEARCH = {
    ("QS", "QSCAT"): [("MH.MHCAT", "codelist: medical-history categories, not questionnaires"),
                      ("LB.LBCAT", "codelist: laboratory categories"),
                      ("DS.DSCAT", "codelist: disposition categories"),
                      ("VS.VSTPT", "codelist and meaning: time point"),
                      ("AE.AETERM", "form and meaning: adverse event (log form)")],
    ("QS", "QSTESTCD"): [("LB.LBTESTCD", "codelist: laboratory tests only"),
                         ("VS.VSPOS", "codelist and meaning: position"),
                         ("MH.MHTERM", "meaning: medical-history term"),
                         ("CM.CMTRT", "meaning: medication"),
                         ("AE.AESPID", "type: integer identifier")],
    ("QS", "QSORRES"): [("LB.LBORRES", "form: LB result, keyed by a laboratory test code"),
                        ("VS.VSORRES_PULSE", "type: unit item, vital sign"),
                        ("DS.DSTERM", "meaning: disposition term"),
                        ("AE.AETERM", "meaning: adverse event term"),
                        ("CM.CMINDC", "meaning: indication")],
    ("QS", "QSDAT"): [("event_date", "same information: the visit date of the same legacy event (checked by the "
                                     "REDUNDANT rule)"),
                      ("DS.DSSTDAT", "form and meaning: disposition date"),
                      ("LB.LBDAT", "form: laboratory collection date"),
                      ("AE.AESTDAT", "meaning: adverse event start"),
                      ("MH.MHSTDAT", "meaning: medical history start")],
    ("DM", "DTHFL"): [("DS.DSDECOD", "same information: DEATH disposition (checked by the REDUNDANT rule)"),
                      ("AE.AESDTH", "level: per adverse event, not per subject"),
                      ("AE.AEOUT", "level: per adverse event"),
                      ("DM.ETHNIC", "codelist and meaning"),
                      ("DS.DSTERM", "meaning: reported term")],
}


QSDAT_RULE = ("QSDAT = SV.SVSTDAT of the same subject and legacy event (EVENTOID, EVENTSEQ); SV.SVSTDAT is "
              "MAPPED to the event date of the mapped event")


def _col(d, name):
    return d.col(name)


def triage_dthfl(pkg) -> dict:
    dm, ds = pkg.datasets["DM"], pkg.datasets["DS"]
    death = {r[_col(ds, "SUBJID")] for r in ds.rows if r[_col(ds, "DSDECOD")] == "DEATH"}
    bad = []
    for i, r in enumerate(dm.rows, start=1):
        v = (r[_col(dm, "DTHFL")] or "").strip()
        expect = "Y" if r[_col(dm, "SUBJID")] in death else ""
        if v != expect:
            bad.append(i)
    return {"dataset": "DM", "column": "DTHFL", "rule": "DTHFL = 'Y' iff the subject has DS.DSDECOD = 'DEATH', "
            "empty otherwise", "function_of": ["DS.DSDECOD", "DS.SUBJID"], "rows_checked": len(dm.rows),
            "non_empty": sum(1 for r in dm.rows if (r[_col(dm, "DTHFL")] or "").strip()),
            "counter_examples": len(bad), "triage_class": "REDUNDANT" if not bad else "CLINICAL"}


def triage_qsdat(pkg) -> dict:
    qs, sv = pkg.datasets["QS"], pkg.datasets["SV"]
    sv_date = {(r[_col(sv, "SUBJID")], r[_col(sv, "EVENTOID")], str(r[_col(sv, "EVENTSEQ")])):
               r[_col(sv, "SVSTDAT")] for r in sv.rows}
    bad = 0
    for r in qs.rows:
        k = (r[_col(qs, "SUBJID")], r[_col(qs, "EVENTOID")], str(r[_col(qs, "EVENTSEQ")]))
        if (r[_col(qs, "QSDAT")] or "") != (sv_date.get(k) or ""):
            bad += 1
    return {"dataset": "QS", "column": "QSDAT", "rule": QSDAT_RULE,
            "function_of": ["SV.SVSTDAT", "SV.SUBJID", "SV.EVENTOID", "SV.EVENTSEQ"],
            "rows_checked": len(qs.rows), "non_empty": sum(1 for r in qs.rows if r[_col(qs, "QSDAT")]),
            "counter_examples": bad, "triage_class": "REDUNDANT" if not bad else "CLINICAL"}


def _qsdat_unknown(qs) -> list[str]:
    vals = [r[qs.col("QSDAT")] or "" for r in qs.rows]
    out = []
    if any(v.startswith("UN ") for v in vals):
        out.append("day")
    if any(" UNK " in v for v in vals):
        out.append("month")
    return out


def _maxlen(d, col) -> int:
    return max((len(r[d.col(col)] or "") for r in d.rows), default=1)


def _qs_events(pkg, visit_rows: list[dict]) -> list[str]:
    ev_of = {r["legacy_event_oid"]: r["event_group"] for r in visit_rows}
    qs = pkg.datasets["QS"]
    groups = {ev_of[r[qs.col("EVENTOID")]] for r in qs.rows}
    groups.add("UNS")
    return sorted(groups)


def _item(dataset, column, proposal, triage="CLINICAL"):
    return {"source": {"dataset": dataset, "column": column}, "triage_class": triage,
            "search_evidence": [{"item": i, "rejected_because": why}
                                for i, why in SEARCH.get((dataset, column), [])],
            "proposal": proposal, "new_codelist": None,
            "review": {k: SIGNOFF[k] for k in ("decision", "approver_role", "external_signoff_role")}}


def build_changes(pkg, visit_rows: list[dict], design_order: list[str]) -> tuple[list[dict], dict]:
    """``([change, ...], triage)``: the scripted, approved design changes in application order."""
    qs = pkg.datasets["QS"]
    tri = {"DM.DTHFL": triage_dthfl(pkg), "QS.QSDAT": triage_qsdat(pkg)}
    groups = [g for g in design_order if g in set(_qs_events(pkg, visit_rows))]
    p_cat = {"form": "QS", "item_group": "QS", "item": "QSCAT", "label": "Questionnaire category",
             "type": "codelist", "length": None, "precision": None, "codelist": "QSCAT", "required": False}
    p_tc = {"form": "QS", "item_group": "QS", "item": "QSTESTCD", "label": "Question short name",
            "type": "text", "length": _maxlen(qs, "QSTESTCD"), "precision": None, "codelist": None,
            "required": False}
    p_res = {"form": "QS", "item_group": "QS", "item": "QSORRES", "label": "Result as collected",
             "type": "text", "length": _maxlen(qs, "QSORRES"), "precision": None, "codelist": None,
             "required": False}
    seen = sorted({r[qs.col("QSCAT")] for r in qs.rows})
    unknown = [v for v in seen if v not in QSCAT_CODES]
    if unknown:
        raise RuntimeError(f"QSCAT values without a design code: {unknown}")
    entries = []
    for n, v in enumerate(seen, start=1):
        code, ct = QSCAT_CODES[v]
        entries.append({"code": code, "label": v, "ct_submission_value": ct[0] if ct else None,
                        "nci_code": ct[1] if ct else None, "order": n})
    cat = _item("QS", "QSCAT", p_cat)
    cat["new_codelist"] = {"name": "QSCAT", "source": {"kind": "sponsor"}, "entries": entries}
    items = [cat, _item("QS", "QSTESTCD", p_tc), _item("QS", "QSORRES", p_res)]
    form_items = [p_cat, p_tc, p_res]
    if tri["QS.QSDAT"]["triage_class"] == "CLINICAL":
        p_dat = {"form": "QS", "item_group": "QS", "item": "QSDAT", "label": "Questionnaire date", "type": "date",
                 "length": None, "precision": None, "codelist": None, "required": False,
                 "allow_unknown": _qsdat_unknown(qs)}
        items.append(_item("QS", "QSDAT", p_dat))
        form_items.append(p_dat)
    dc1 = {"schema": "crucible.design_change.v1", "change_id": "DC-A-01", "study": STUDY,
           "base_casebook_version": BASE_VERSION, "source_dataset": "QS", "items": items,
           "new_forms": [{"form": "QS", "label": "Questionnaires", "item_group": "QS", "repeating": True,
                          "event_groups": groups,
                          "items": [{k: v for k, v in p.items() if k not in ("form", "item_group")}
                                    for p in form_items]}],
           "codelist_extensions": []}
    changes = [dc1]
    if tri["DM.DTHFL"]["triage_class"] == "CLINICAL":
        p = {"form": "DM", "item_group": "DM", "item": "DTHFL", "label": "Subject death flag", "type": "codelist",
             "length": None, "precision": None, "codelist": "NY", "required": False}
        changes.append({"schema": "crucible.design_change.v1", "change_id": "DC-A-02", "study": STUDY,
                        "base_casebook_version": BASE_VERSION + 1, "source_dataset": "DM",
                        "items": [_item("DM", "DTHFL", p)], "new_forms": [], "codelist_extensions": []})
    return changes, tri


def qscat_enum() -> dict:
    return {v: code for v, (code, _) in sorted(QSCAT_CODES.items())}


def review_records(changes: list[dict]) -> list[dict]:
    """One review record per item, never batched (H-249): proposer, approver, sponsor's sign-off."""
    out = []
    for ch in changes:
        for x in ch["items"]:
            p = x["proposal"]
            out.append({"change_id": ch["change_id"], "item": f"{p['form']}.{p['item_group']}.{p['item']}",
                        "source": f"{x['source']['dataset']}.{x['source']['column']}",
                        "triage_class": x["triage_class"], "proposed_by": SIGNOFF["proposer_role"],
                        "decision": x["review"]["decision"], "approved_by": x["review"]["approver_role"],
                        "reauthenticated": True, "external_signoff_role": x["review"]["external_signoff_role"],
                        "external_signoff_ref": SPONSOR_SIGNOFF_REFS[ch["change_id"]]})
    return out
