"""Golden outcomes of B_poor, computed by the generator from what it injected (docs/25 §8.1).

1. :func:`classify` gives every source row its profile (docs/06 §3 predicate, with every scripted
   policy and amendment in the plan and before the row decisions), its inherited disposition, its
   scripted decision and its ``final_row_status`` (docs/03 §6.3).
2. :func:`ideal_packages` builds the packages CRUCIBLE must send, in vaultsim's template schema, from
   the generator's ``truth`` (two loads: the plan declares each central ``LB`` item group dependent
   on the ``VS`` form of the same event, so ``LB`` goes in a later load and the ``LB`` item groups
   of a rejected ``VS`` form are held with ``PARENT_NOT_LOADED``).
3. :func:`readback` loads them into a copy of ``V_vault/vault.db`` with vaultsim (inject ``reject``,
   rules on) and classifies every item value as docs/23 §8.4 does.

vaultsim is the test double, not CRUCIBLE: using it here is not circular (rule 2 of docs/25 §1).
"""

from __future__ import annotations

import hashlib
import shutil
import sqlite3
from collections import Counter
from pathlib import Path

import blake3

from ...provenance import Provenance
from ...structkey import composite_key
from .defects import Instance
from .legacy import ITEM_MAP, Thread
from .study import COLLISION_SUBJECTS, DESIGN_TEST_ORDER, REJECTED_VS_FORM, SPECIAL_SUBJECTS, Row, Study

PRECEDENCE = {"T5": 5, "T4": 4, "T3": 3, "T2": 2, "T1": 1}
PAIRS = (("DM", "DM"), ("SV", "(event)"), ("VS", "VS"), ("LB", "LB"), ("LBLOC", "LB"),
         ("AE", "AE"), ("CM", "CM"), ("SC", "SC"))
#: H-265 (docs/23 §3.7): columns with data that have no casebook item, and the supplemental form that carries
#: them RAW-exact in their dataset
SUPPLEMENTAL = {("DM", "ETHOTH"): "DMSUPP"}
SUPP_FORMS = {"DM": "DMSUPP", "SV": "SVSUPP", "VS": "VSSUPP", "LB": "LBSUPP", "AE": "AESUPP", "CM": "CMSUPP",
              "SC": "SCSUPP"}
QUERY_STATUS = {"OPEN": "1", "ANSWERED": "2", "CLOSED": "3"}


def rejected_form_key() -> str:
    subj, ev = REJECTED_VS_FORM
    site = subj.split("-")[1]
    return f"{site}|{subj}|{ev}|1|{ev}|VS|1"


# --------------------------------------------------------------------------------------------
# classification (H-249 / H-250: every row ends LOADED, NO_INFORMATION or SPONSOR_DECLINED)
# --------------------------------------------------------------------------------------------
def classify(st: Study, instances: list[Instance]) -> dict:
    by_row: dict[int, list[Instance]] = {}
    for inst in instances:
        if inst.row is not None:
            by_row.setdefault(inst.row.uid, []).append(inst)
    dm = {r.subject: r for r in st.rows["DM"]}
    sv = {(r.subject, r.event): r for r in st.rows["SV"] if r.event is not None}
    for ds, rows in st.rows.items():
        for r in rows:
            if r.parent is None:
                if ds in ("VS", "LB", "LBLOC") and r.event is not None:
                    r.parent = sv.get((r.subject, r.event))
                elif ds in ("SV", "AE", "CM", "SC"):
                    r.parent = dm.get(r.tsubject)
            own = [i for i in by_row.get(r.uid, []) if i.profile]
            prof = "T1"
            for i in own:
                if PRECEDENCE[i.profile] > PRECEDENCE[prof]:
                    prof = i.profile
            r.profile = prof
            dec = [i.decision for i in by_row.get(r.uid, []) if i.profile == "T5"]
            r.decision = dec[0] if dec else None

    def quarantined(r: Row | None) -> bool:
        while r is not None:
            if r.decision and r.decision.startswith("QUARANTINE"):
                return True
            r = r.parent
        return False

    for ds, rows in st.rows.items():
        for r in rows:
            if r.decision is None or not r.decision.startswith("QUARANTINE"):
                if quarantined(r.parent):
                    r.inherited = "PARENT_QUARANTINED"   # until RELEASE_QUARANTINE (before sign-off 2)
                    r.profile = None
            if r.decision == "SKIP":                     # BP-05 only: NO_INFORMATION (DUPLICATE_ROW)
                r.outcome, r.final, r.after_run2, r.loaded_by = "NO_INFORMATION:DUPLICATE_ROW", "NOT_SENT",                     "NOT_SENT", None
            elif r.decision == "SPONSOR_DECLINED":       # a sponsor decline of a row stays ARCHIVED_ONLY
                r.outcome, r.final, r.after_run2 = "SPONSOR_DECLINED", "ARCHIVED_ONLY", "NOT_SENT"
            elif r.decision == "LOAD_SUPPLEMENTAL" or r.subject in COLLISION_SUBJECTS:
                # H-266: BP-06 copy and the rows of the colliding subjects are loaded whole into the
                # dataset's supplemental form beside the site's casebook
                r.supplemental = True
                r.outcome, r.final, r.after_run2, r.loaded_by = "LOADED", "LOADED_CREATED", "LOADED_CREATED", "supplemental"
                if r.decision is None:
                    r.decision = "LOAD_SUPPLEMENTAL"
            else:
                r.outcome, r.final, r.after_run2 = "LOADED", "LOADED_CREATED", "LOADED_CREATED"
                if (r.subject, r.event) == REJECTED_VS_FORM and ds == "VS":
                    r.after_run2, r.loaded_by = "DEST_REJECTED", "corrective_child_load"
                elif (r.subject, r.event) == REJECTED_VS_FORM and ds == "LB":
                    r.after_run2, r.hold, r.loaded_by = "HELD", "PARENT_NOT_LOADED", "corrective_child_load"
                elif r.uns:
                    r.loaded_by = "assign_unscheduled"
                elif r.inherited == "PARENT_QUARANTINED" or (r.decision or "").startswith("QUARANTINE"):
                    r.loaded_by = "quarantine_released"
                elif r.decision == "CORRECT":
                    r.loaded_by = "CORRECT"
                else:
                    r.loaded_by = "direct"
    place_unscheduled(st)
    for inst in instances:
        if inst.expected_final is None and inst.row is not None:
            inst.expected_final = inst.row.final
    manual = [r for rows in st.rows.values() for r in rows if r.profile == "T5"]
    return {"manual_review_rows": manual}


def place_unscheduled(st: Study) -> list[dict]:
    """``assign_unscheduled`` (docs/21 §0.7): rows whose event is missing become instances of the
    repeating event group ``UNS``; one instance per (subject, legacy visit, event date), numbered per
    subject by event date then legacy visit. Children of a placed ``SV`` row follow it."""
    groups: dict[str, dict[tuple, list[Row]]] = {}
    for ds in ("SV", "VS", "LB", "LBLOC"):
        for r in st.rows[ds]:
            if r.uns:
                d = r.date.isoformat()
                groups.setdefault(r.tsubject, {}).setdefault((d, r.legacy_event or ""), []).append(r)
    st.uns_instances = []
    for subj in sorted(groups):
        for n, key in enumerate(sorted(groups[subj]), start=1):
            rows = groups[subj][key]
            for r in rows:
                r.event, r.egseq = "UNS", n
            src = next((r for r in rows if r.ds == "SV"), rows[0])
            st.uns_instances.append({"site": src.site, "subject": subj, "event_group_seq": n, "event_date": key[0],
                                     "legacy_visit": key[1], "row": src, "record_ids": sorted({r.record_id for r in rows if r.record_id}),
                                     "rows": dict(sorted({ds: sum(1 for r in rows if r.ds == ds)
                                                          for ds in {r.ds for r in rows}}.items()))})
    return st.uns_instances


def pair_counts(st: Study) -> list[dict]:
    """Per (source dataset, form) pair: profiles, inherited dispositions, final_row_status at the close act
    (H-250: no HELD / DEST_REJECTED left) and the status after the first two loads. The `<FORM>SUPP` pairs
    of H-266: DMSUPP reads every DM row (the H-265 column mapping is explicit), the other supplemental
    forms read only the rows decided LOAD_SUPPLEMENTAL (row_scope = decided_supplemental)."""
    from ...expected import final_row_status_counts, pair_entry, profile_counts

    def entry(ds, form, rows, all_profiles=True):
        prof = {p: sum(1 for r in rows if r.profile == p) for p in ("T1", "T2", "T3", "T4", "T5")}
        if not all_profiles:
            prof = {"T1": len(rows), "T2": 0, "T3": 0, "T4": 0, "T5": 0}
        inh = sum(1 for r in rows if r.inherited)
        fin = {s: sum(1 for r in rows if r.final == s) for s in ("LOADED_CREATED", "HELD", "DEST_REJECTED",
                                                                  "NOT_SENT", "ARCHIVED_ONLY")}
        if not all_profiles:
            fin = {"LOADED_CREATED": len(rows), "HELD": 0, "DEST_REJECTED": 0, "NOT_SENT": 0, "ARCHIVED_ONLY": 0}
        e = pair_entry(ds, None if form == "(event)" else form, len(rows), profile_counts(**prof), 0,
                       final_row_status_counts(**fin))
        if form == "(event)":
            e["target"] = "event dates and did-not-occur (event level, no form)"
        e["inherited"] = {"PARENT_QUARANTINED": inh}
        e["union_tag"] = ds if ds in ("LB", "LBLOC") else None
        e["final_row_status_after_run2"] = {s: sum(1 for r in rows if r.after_run2 == s)
                                            for s in ("LOADED_CREATED", "HELD", "DEST_REJECTED", "NOT_SENT")}
        e["held_after_run2_by_reason"] = {k: sum(1 for r in rows if r.hold == k)
                                          for k in ("DEST_COLLISION", "PARENT_NOT_LOADED") if any(r.hold == k for r in rows)}
        e["row_outcomes"] = dict(sorted(Counter(r.outcome for r in rows).items()))
        e["loaded_by"] = dict(sorted(Counter(r.loaded_by for r in rows if r.outcome == "LOADED").items()))
        assert sum(prof.values()) + inh == len(rows)
        assert sum(fin.values()) == len(rows)
        assert fin["HELD"] == 0 and fin["DEST_REJECTED"] == 0
        return e

    out = []
    for ds, form in PAIRS:
        out.append(entry(ds, form, st.rows[ds]))
    # H-266 supplemental pairs: one per form that carries decided rows; DM's DMSUPP reads every DM row
    for ds in ("DM", "SV", "VS", "LB", "AE", "CM", "SC"):
        form = SUPP_FORMS[ds]
        rows = st.rows[ds] if ds == "DM" else [r for r in st.rows[ds] if r.supplemental]
        out.append(entry(ds, form, rows, all_profiles=(ds == "DM")))
    return out


# --------------------------------------------------------------------------------------------
# the ideal packages (what CRUCIBLE must send)
# --------------------------------------------------------------------------------------------
def _prov(r: Row, prov: Provenance) -> dict:
    return prov.row(r.record_id, r.cols.get("ACCSNUM"))


def target_keys(st: Study) -> None:
    """Structural key of every row that reaches the target (docs/23 §2.2 sequences), and the key of its
    supplemental row when a decision sends the row whole into `<FORM>SUPP` (H-266)."""
    normal = lambda r: r.outcome == "LOADED" and not r.supplemental  # noqa: E731
    for ds in ("DM", "VS", "SC"):
        for r in st.rows[ds]:
            if normal(r):
                r.target_key = (r.site, r.tsubject, r.event, r.egseq, r.event, ds, 1, ds, 1)
                if ds == "DM":
                    # H-265: the same subject, event and repeat keys, one supplemental row per DM row
                    r.supp_key = (r.site, r.tsubject, r.event, r.egseq, r.event, "DMSUPP", 1, "DMSUPP", 1)
    for ds in ("AE", "CM"):
        per: dict[str, list[Row]] = {}
        for r in st.rows[ds]:
            if normal(r):
                per.setdefault(r.tsubject, []).append(r)
        for subj, rows in per.items():
            for n, r in enumerate(sorted(rows, key=lambda x: (x.form_seq, composite_key([x.record_id]))), start=1):
                r.target_key = (r.site, subj, "LOGS", 1, "LOGS", ds, n, ds, 1)
    per = {}
    for ds in ("LB", "LBLOC"):
        for r in st.rows[ds]:
            if normal(r):
                per.setdefault((r.tsubject, r.event, r.egseq), []).append(r)
    for (subj, ev, egseq), rows in per.items():
        rows.sort(key=_lb_order_key)
        for n, r in enumerate(rows, start=1):
            r.target_key = (r.site, subj, ev, egseq, ev, "LB", 1, "LB", n)
    for r in st.rows["SV"]:
        if normal(r):
            r.target_key = (r.site, r.tsubject, r.event, r.egseq, r.event)

    # H-266 supplemental keys: the decided rows (BP-06 copy and every row of the colliding subjects)
    for ds in ("DM", "SV", "VS", "LB", "AE", "CM", "SC"):
        form = SUPP_FORMS[ds]
        rows = [r for r in st.rows[ds] if r.outcome == "LOADED" and (r.supplemental or ds == "DM")]
        if ds in ("DM", "SV", "VS", "SC"):
            for r in rows:
                r.supp_key = (r.site, r.tsubject, r.event, r.egseq, r.event, form, 1, form, 1)
        elif ds in ("AE", "CM"):
            per_subj: dict[str, list[Row]] = {}
            for r in rows:
                per_subj.setdefault(r.tsubject, []).append(r)
            for subj, group in per_subj.items():
                for n, r in enumerate(sorted(group, key=lambda x: (x.form_seq, composite_key([x.record_id]))), start=1):
                    r.supp_key = (r.site, subj, "LOGS", 1, "LOGS", form, n, form, 1)
        else:  # LB
            per_ev: dict[tuple, list[Row]] = {}
            for r in rows:
                per_ev.setdefault((r.tsubject, r.event, r.egseq), []).append(r)
            for (subj, ev, egseq), group in per_ev.items():
                group.sort(key=lambda x: (int(x.cols["LBDTM"]), str(x.cols["LBTESTCD"]),
                                          composite_key(_lb_natural_key(x)), x.ds))
                for n, r in enumerate(group, start=1):
                    r.supp_key = (r.site, subj, ev, egseq, ev, form, n, form, 1)


LB_NATURAL_KEY = ("SITEID", "SUBJID", "VISIT", "LBTESTCD", "ACCSNUM")  # = plan.py structure, LB


def _lb_natural_key(r: Row) -> list:
    """Natural key of A (plan.py ``structure``): central LB (SITEID, SUBJID, VISIT, LBTESTCD, ACCSNUM); LBLOC
    RECORDID."""
    if r.ds == "LB":
        src = {"SITEID": r.site, "SUBJID": r.subject, **r.cols}   # source values (SITEID/SUBJID held on the Row)
        return [src.get(c) or "" for c in LB_NATURAL_KEY]
    return [r.record_id]


def _lb_order_key(r: Row) -> tuple:
    """docs/21 §0.6 rule 3 for the LB item group (order_by [LBDAT], design_order LBTESTCD): collection date
    (NULL last), codelist position, natural key of A (composite_key bytes), union_tag."""
    d = r.truth["LBDAT"][0]
    return (d is None, d or "", DESIGN_TEST_ORDER[r.truth["LBTESTCD"][0]], composite_key(_lb_natural_key(r)), r.ds)


KEYS9 = ("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq", "item_group",
         "item_group_seq")


def _form_row(r: Row, prov: Provenance) -> dict:
    d = dict(zip(KEYS9, r.target_key))
    for item, (v, u) in r.truth.items():
        d[item] = v
        if u is not None:
            d[item + "__UNIT"] = u
    d.update(_prov(r, prov))
    return d


def _sort_rows(rows: list[dict]) -> None:
    rows.sort(key=lambda d: tuple((0, d[k]) if isinstance(d[k], int) else (1, d[k]) for k in KEYS9))


def ideal_packages(st: Study, threads: list[Thread], attrs, prov: Provenance) -> dict:
    """Three loads, as keyword arguments of vaultsim.template.write_package:

    - ``load1``: subjects, events (occurred, UNS instances, did-not-occur, LOGS), DM, SC, VS, AE, CM, queries,
      attributes (the BP-32 VS form is rejected by the target in this load);
    - ``load2``: LB (central and local, union_tag), dependent on the VS form of the same event (DEP-LB-VS): the
      18 LB item groups of the rejected VS form are held with PARENT_NOT_LOADED;
    - ``load3``: the corrective child load before close (H-250): the rejected VS form and its 18 LB groups.

    Plus ``sent`` = every item value CRUCIBLE writes ``{item key: (value, unit)}`` and ``held_after_run2``."""
    from vaultsim.keys import make_key

    target_keys(st)
    loaded_subjects = sorted({(r.site, r.subject) for r in st.rows["DM"] if r.outcome == "LOADED"})
    loaded = {s for _, s in loaded_subjects}
    events = []
    for r in st.rows["SV"]:
        if r.outcome == "LOADED":
            key = r.target_key if r.target_key is not None else (r.site, r.tsubject, r.event, r.egseq, r.event)
            events.append({**dict(zip(KEYS9[:5], key)), "event_date": r.truth["event_date"][0],
                           "did_not_occur": "false", **_prov(r, prov)})
    for u in st.uns_instances:                      # UNS instances opened by LBLOC rows (no SV row)
        r = u["row"]
        if r.ds != "SV":
            events.append({"site": u["site"], "subject": u["subject"], "event_group": "UNS",
                           "event_group_seq": u["event_group_seq"], "event": "UNS", "event_date": u["event_date"],
                           "did_not_occur": "false", **prov.earliest(u["record_ids"])})
    for subj, ev, reason in st.dno:
        if subj in loaded:
            site = st.site_of[subj]
            events.append({"site": site, "subject": subj, "event_group": ev, "event_group_seq": 1, "event": ev,
                           "event_date": None, "did_not_occur": "true", "dno_reason": reason,
                           **prov.derived()})
    logs = sorted({(r.site, r.tsubject) for ds in ("AE", "CM") for r in st.rows[ds] if r.outcome == "LOADED"})
    for site, subj in logs:
        events.append({"site": site, "subject": subj, "event_group": "LOGS", "event_group_seq": 1, "event": "LOGS",
                       "event_date": None, "did_not_occur": "false", **prov.derived()})
    events.sort(key=lambda e: (e["site"], e["subject"], e["event_group"], e["event_group_seq"]))

    forms1: dict[str, list[dict]] = {"DM": [], "DMSUPP": [], "SC": [], "VS": [], "AE": [], "CM": [],
                                     "SVSUPP": [], "VSSUPP": [], "LBSUPP": [], "AESUPP": [], "CMSUPP": [],
                                     "SCSUPP": []}
    forms2: dict[str, list[dict]] = {"LB": []}
    forms3: dict[str, list[dict]] = {"VS": [], "LB": []}
    sent: dict[str, tuple] = {}
    held: dict[str, tuple] = {}

    def _supp_row(r: Row) -> dict:
        from .source import supp_source_key, xpt_raw_values
        form = SUPP_FORMS[r.ds]
        supp = dict(zip(KEYS9, r.supp_key))
        for col, value in xpt_raw_values(r).items():
            if value != "":
                supp[col] = value
                sent[make_key(*r.supp_key, col)] = (value, None)
        reason = ("KEY_CONFLICT (SPN-02)" if r.decision == "LOAD_SUPPLEMENTAL" and r.ds == "LB"
                  and "BP-06" in r.defects else "DEST_COLLISION (SPN-03)")
        supp["SUPPREASON"] = reason
        sent[make_key(*r.supp_key, "SUPPREASON")] = (reason, None)
        skey = supp_source_key(r)
        supp["SUPPSRCKEY"] = skey
        sent[make_key(*r.supp_key, "SUPPSRCKEY")] = (skey, None)
        supp.update(_prov(r, prov))
        return supp

    for ds, f1, f3 in (("DM", forms1["DM"], None), ("SC", forms1["SC"], None), ("VS", forms1["VS"], forms3["VS"]),
                       ("AE", forms1["AE"], None), ("CM", forms1["CM"], None), ("LB", forms2["LB"], forms3["LB"]),
                       ("LBLOC", forms2["LB"], forms3["LB"])):
        for r in st.rows[ds]:
            if r.outcome == "LOADED" and not r.supplemental:
                if r.loaded_by == "corrective_child_load":
                    f3.append(_form_row(r, prov))
                    if r.after_run2 == "DEST_REJECTED":      # also sent (and rejected) in load 1
                        f1.append(_form_row(r, prov))
                else:
                    f1.append(_form_row(r, prov))
                for item, vu in r.truth.items():
                    sent[make_key(*r.target_key, item)] = vu
                if ds == "DM":
                    # H-265: DM.ETHOTH goes RAW-exact to the dataset's supplemental form DMSUPP (DC-B_poor-04)
                    supp = dict(zip(KEYS9, r.supp_key))
                    value = r.cols.get("ETHOTH")
                    if value is not None and str(value).strip():
                        supp["ETHOTH"] = value
                        sent[make_key(*r.supp_key, "ETHOTH")] = (value, None)
                    supp.update(_prov(r, prov))
                    forms1["DMSUPP"].append(supp)
                if r.after_run2 == "HELD":
                    for item, vu in r.truth.items():
                        held[make_key(*r.target_key, item)] = (vu, r.hold, ds)
            elif r.outcome == "LOADED" and r.supplemental:
                forms1[SUPP_FORMS[r.ds]].append(_supp_row(r))
    for r in st.rows["SV"]:
        if r.outcome == "LOADED" and r.supplemental:
            forms1["SVSUPP"].append(_supp_row(r))
    for b in (forms1, forms2, forms3):
        for rows in b.values():
            _sort_rows(rows)

    # queries (carried) in the target's rules: event or item level, statuses 1/2/3, short ids
    qrows = []
    for t in threads:
        if t.category != "carried":
            continue
        r = t.row
        qid = short_query_id(t.qid) if len(t.qid) > 50 else t.qid
        if t.level == "EVENT":
            k = dict(zip(KEYS9[:5], r.target_key))
            k.update({"form": None, "form_seq": None, "item_group": None, "item_group_seq": None, "item": None})
            level = "event"
        else:
            k = dict(zip(KEYS9, r.target_key))
            k["item"] = ITEM_MAP[r.ds][t.column]
            level = "item"
        for n, (status, text, _user, when) in enumerate(t.messages, start=1):
            qrows.append({"query_id": qid, "level": level, **k, "msg_seq": n, "status": QUERY_STATUS[status],
                          "text": text, "time_local": when})
    arows = []
    for a in attrs:
        if not a.carried:
            continue
        r = a.row
        # the vault writes a set flag as "true" (V_vault, A_control oracle, the engine): a legacy "Y" is that flag
        value = "true" if a.value == "Y" else a.value
        if a.level == "SUBJECT":
            arows.append({"level": "subject", "site": r.site, "subject": r.subject, "attribute": a.attribute,
                          "value": value})
        else:
            arows.append({"level": "form", **dict(zip(KEYS9[:7], r.target_key[:7])), "attribute": a.attribute,
                          "value": value})
    return {
        "load1": {"events": events, "forms": forms1, "queries": qrows, "attributes": arows},
        "load2": {"events": [], "forms": forms2},
        "load3": {"events": [], "forms": forms3},
        "sent": sent, "held_after_run2": held,
    }


def short_query_id(qid: str) -> str:
    """The identifier CRUCIBLE sends a thread with when the legacy one is longer than the target's
    50 characters (docs/23 §6.2): ``QH-`` and the first 18 hexadecimal digits of the plain BLAKE3
    digest of the legacy identifier. This is the engine rule
    (``crates/crucible-engine/src/sidestreams.rs``, ``short_query_id``), so the oracle's resident
    vault carries the same query ids as the engine's and the two snapshot roots compare equal."""
    return "QH-" + blake3.blake3(qid.encode("utf-8")).hexdigest()[:18]


def write_ideal(pkg_dir: Path, design, spec: dict) -> None:
    from vaultsim.template import write_package

    write_package(pkg_dir, design, forms=spec["forms"], events=spec["events"] or None, queries=spec.get("queries"), attributes=spec.get("attributes"))


# --------------------------------------------------------------------------------------------
# design changes and loads with vaultsim
# --------------------------------------------------------------------------------------------
def apply_changes(db: Path, changes: list[dict], *, rebase: bool = False) -> list[dict]:
    """Apply the set's design changes with ``vaultsim apply-design-change`` (the study designer of the
    test sets). Changes with no approved addition (the sponsor declined every item) are not sent to the
    sink. With ``rebase`` (resident run) each change is re-based on the vault's current casebook version,
    and additions the resident design already holds with the same definition are dropped first (a design
    addition seen in an earlier migration, H-249)."""
    import copy
    import json
    import sqlite3

    from vaultsim.design_change import apply_design_change

    out = []
    for ch in changes:
        approved = [x for x in ch["items"] if x["review"]["decision"] == "APPROVED"] + \
            [x for x in ch["codelist_extensions"] if x["review"]["decision"] == "APPROVED"]
        if not approved:
            out.append({"change_id": ch["change_id"], "applied": False, "reason": "no approved addition"})
            continue
        c = copy.deepcopy(ch)
        con = sqlite3.connect(db)
        try:
            cur = con.execute("SELECT value FROM meta WHERE key = 'casebook_version'").fetchone()[0]
            cde = json.loads(con.execute("SELECT value FROM meta WHERE key = 'cde_json'").fetchone()[0])
        finally:
            con.close()
        dropped = []
        if rebase:
            c["base_casebook_version"] = int(cur)
            dropped = _drop_present(c, cde)
            if not [x for x in c["items"] if x["review"]["decision"] == "APPROVED"] + \
                    [x for x in c["codelist_extensions"] if x["review"]["decision"] == "APPROVED"]:
                out.append({"change_id": ch["change_id"], "applied": False, "reason": "already in the design",
                            "already_present": dropped})
                continue
        v = apply_design_change(db, c)
        out.append({"change_id": ch["change_id"], "applied": True, "base_version": str(cur), "new_version": str(v),
                    "already_present": dropped})
    return out


def _drop_present(c: dict, cde: dict) -> list[str]:
    forms = {f["name"]: f for f in cde["forms"]}
    cls = {x["name"]: x for x in cde["codelists"]}
    dropped = []
    keep = []
    for x in c["items"]:
        p = x["proposal"]
        f = forms.get(p["form"])
        if f is not None and any(it["name"] == p["item"] for g in f["item_groups"] for it in g["items"]):
            dropped.append(f"{p['form']}.{p['item']}")
        else:
            keep.append(x)
    c["items"] = keep
    c["new_forms"] = [nf for nf in c["new_forms"] if nf["form"] not in forms or dropped.append(nf["form"])]
    ext = []
    for x in c["codelist_extensions"]:
        cl = cls.get(x["codelist"])
        if cl is not None and any(e["code"] == x["code"] for e in cl["entries"]):
            dropped.append(f"{x['codelist']}.{x['code']}")
        else:
            ext.append(x)
    c["codelist_extensions"] = ext
    return dropped


def current_design(db: Path):
    import sqlite3

    from vaultsim.design import Design

    con = sqlite3.connect(db)
    try:
        return Design.from_json_text(con.execute("SELECT value FROM meta WHERE key = 'cde_json'").fetchone()[0])
    finally:
        con.close()


def run_loads(vault_src: Path | None, work: Path, design, pk: dict, inject: dict | None, *,
              changes: list[dict] | None = None, db: Path | None = None, rebase: bool = False,
              corrective: bool = True) -> tuple[Path, list, list]:
    """Copy ``vault_src`` to ``work/vault.db`` (or use ``db`` in place), apply the design changes, then
    load 1, load 2 (``inject`` on both: the first production run) and the corrective child load 3 (no
    inject). ``design`` is ignored when changes are applied: the packages follow the vault's new design."""
    from vaultsim.loader import load_package

    if db is None:
        db = work / "vault.db"
        shutil.copyfile(vault_src, db)
    applied = apply_changes(db, changes or [], rebase=rebase)
    design = current_design(db)
    results = []
    for n in ("load1", "load2", "load3") if corrective else ("load1", "load2"):
        p = work / n
        write_ideal(p, design, pk[n])
        results.append(load_package(db, p, rules=True, inject=inject if n != "load3" else None))
    return db, results, applied


def readback(db: Path, pk: dict, results: list, *, after_run2: bool = False) -> dict:
    """Classify every item value (docs/23 §8.4) against what CRUCIBLE sent. Only the values written by
    this set's loads (``results``) are compared; ``only_in_v`` counts the values the loads did not write."""
    from vaultsim.keys import make_key

    loads = sorted(res.load_no for res in results)
    ph = ",".join("?" * len(loads))
    con = sqlite3.connect(db)
    try:
        stored = {}
        for row in con.execute("SELECT site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
                               f"item_group_seq, item, value, unit, written_by FROM item WHERE load_no IN ({ph})",
                               loads):
            stored[make_key(*row[:10])] = (row[10], row[11], row[12])
        only_in_v = con.execute(f"SELECT COUNT(*) FROM item WHERE load_no IS NULL OR load_no NOT IN ({ph})",
                                loads).fetchone()[0]
        sysq = con.execute(f"SELECT rule_id, COUNT(*) FROM query WHERE origin = 'system' AND load_no IN ({ph}) "
                           "GROUP BY rule_id ORDER BY rule_id", loads).fetchall()
        migq = con.execute(f"SELECT COUNT(*) FROM query WHERE origin = 'migrated' AND load_no IN ({ph})",
                           loads).fetchone()[0]
        attrs = con.execute(f"SELECT attribute, COUNT(*) FROM attribute WHERE load_no IN ({ph}) GROUP BY attribute "
                            "ORDER BY attribute", loads).fetchall()
        ev = con.execute(f"SELECT SUM(did_not_occur = 0), SUM(did_not_occur = 1) FROM event WHERE load_no IN ({ph})",
                         loads).fetchone()
        lvl = {
            "subjects": con.execute(f"SELECT COUNT(*) FROM subject WHERE load_no IN ({ph})", loads).fetchone()[0],
            "events_occurred": ev[0] or 0, "events_dno": ev[1] or 0,
            "forms": con.execute(f"SELECT COUNT(*) FROM form WHERE load_no IN ({ph})", loads).fetchone()[0],
            "item_groups": con.execute(f"SELECT COUNT(*) FROM item_group WHERE load_no IN ({ph})",
                                       loads).fetchone()[0],
            "item_values": len(stored),
        }
        version = con.execute("SELECT value FROM meta WHERE key = 'casebook_version'").fetchone()[0]
    finally:
        con.close()
    rejected_forms = {k for res in results for s, lvl_, k, reason, d in res.listings if s == "Failed_Skipped"
                      and lvl_ == "form"}
    held = pk["held_after_run2"] if after_run2 else {}
    expected = {k: v for k, v in pk["sent"].items() if k not in held}
    out = {"equal": 0, "READBACK_MISMATCH": 0, "RULE_EFFECT": 0, "DEST_REJECTED": 0,
           "HELD": len(held), "only_in_v": only_in_v,
           "system_queries": sum(n for _, n in sysq)}
    detail = {"mismatch_changed": [], "mismatch_missing": [], "rule_effect_by_rule": {}, "dest_rejected_forms":
              sorted(rejected_forms) if after_run2 else [], "casebook_version": version}
    for key, (v, u) in expected.items():
        got = stored.get(key)
        if got is None:
            fkey = "|".join(key.split("|")[:7])
            if after_run2 and fkey in rejected_forms:
                out["DEST_REJECTED"] += 1
            else:
                out["READBACK_MISMATCH"] += 1
                detail["mismatch_missing"].append(key)
        elif (got[0], got[1]) == (v, u):
            out["equal"] += 1
        elif got[2].startswith("rule:"):
            out["RULE_EFFECT"] += 1
            rid = got[2][5:]
            detail["rule_effect_by_rule"][rid] = detail["rule_effect_by_rule"].get(rid, 0) + 1
        else:
            out["READBACK_MISMATCH"] += 1
            detail["mismatch_changed"].append(key)
    for key, (v, u, wb) in stored.items():
        if key not in pk["sent"]:
            if wb.startswith("rule:"):
                out["RULE_EFFECT"] += 1
                rid = wb[5:]
                detail["rule_effect_by_rule"][rid] = detail["rule_effect_by_rule"].get(rid, 0) + 1
            else:
                out["READBACK_MISMATCH"] += 1
                detail["mismatch_changed"].append(key)
    detail["rule_effect_by_rule"] = dict(sorted(detail["rule_effect_by_rule"].items()))
    detail["system_queries_by_rule"] = {r: n for r, n in sysq}
    detail["migrated_queries"] = migq
    detail["attributes_loaded"] = {a: n for a, n in attrs}
    detail["per_level_in_vault"] = lvl
    detail["vaultsim_reports"] = [
        {"load": i + 1,
         "task_type_status": {t: c for t, c in sorted(res.counts.items()) if any(c.values())},
         "listings": {s: sum(1 for x in res.listings if x[0] == s) for s in ("Failed_Skipped", "Orphaned",
                                                                             "Failed-Parent")},
         "rule_effects": res.rule_effects}
        for i, res in enumerate(results)]
    return {"summary": out, "detail": detail}
