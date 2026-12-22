"""B_poor variants (docs/25 §4.2), each stored as a patch over the main package.

``variants/<name>/variant.json`` lists the files the variant replaces or adds (path relative to the
set folder, with the sha256 of the variant file and of the main file it replaces); the replaced and
added files sit under ``variants/<name>/`` at the same relative path. A variant never copies the
whole package.
"""

from __future__ import annotations

import copy
from pathlib import Path

from ...determinism import sha256_bytes, sha256_file, write_bytes, write_json
from ...writers.xpt import write_xpt
from .outcomes import KEYS9, ideal_packages, readback, rejected_form_key, run_loads
from .source import columns_of, write_package, xpt_layout, xpt_values
from .study import CASCADE_SUBJECT, Row, record_id, subject_number

MAIN_MANUAL = 45
DELTA_SUBJECTS = ("XP301-003-8017", "XP301-003-8018")
DELTA_EVENTS = ("SCR", "BL")


def _store(root: Path, name: str, files: dict[str, bytes], meta: dict) -> dict:
    """Write the variant files and ``variant.json``; return its content."""
    vdir = root / "variants" / name
    replaces, adds = [], []
    for rel in sorted(files):
        data = files[rel]
        write_bytes(vdir / rel, data)
        base = root / rel
        entry = {"path": rel, "sha256": sha256_bytes(data), "bytes": len(data)}
        if base.exists():
            entry["base_sha256"] = sha256_file(base)
            replaces.append(entry)
        else:
            adds.append(entry)
    doc = {"variant": name, "based_on": "main package (B_poor/)", "replaces": replaces, "adds": adds, **meta}
    write_json(vdir / "variant.json", doc)
    return doc


# --------------------------------------------------------------------------------------------
def truncated_xpt(root: Path) -> dict:
    data = (root / "source" / "VS.xpt").read_bytes()
    start, reclen, _ = xpt_layout(root / "source" / "VS.xpt")
    cut = data[:-100]
    obs_bytes = len(cut) - start
    return _store(root, "truncated_xpt", {"source/VS.xpt": cut}, {
        "defect": "BP-01",
        "change": "source/VS.xpt loses its last 100 bytes",
        "detail": {"record_length": reclen, "bytes_after_last_whole_record": obs_bytes % reclen},
        "expected": {"gate": "GATE 1", "stop": True, "reason_code": "EXTRACT_ABORTED", "defect_class": "structural",
                     "exit_code": 2, "extract_kept": False},
    })


def truncated_rows(root: Path, st) -> dict:
    rows = st.rows["AE"]
    kept, dropped = rows[:-5], rows[-5:]
    assert all(r.odm for r in dropped)
    tmp = root / "variants" / ".tmp_ae.xpt"
    write_xpt(tmp, "AE", columns_of("AE"), (xpt_values(r) for r in kept), file_label="Adverse Events")
    data = tmp.read_bytes()
    tmp.unlink()
    return _store(root, "truncated_rows", {"source/AE.xpt": data}, {
        "defect": "BP-02",
        "change": "the last 5 rows of source/AE.xpt are removed at a record boundary; odm.xml is intact",
        "detail": {"rows_main": len(rows), "rows_variant": len(kept),
                   "removed_record_ids": [r.record_id for r in dropped]},
        "expected": {"gate": "GATE 1", "stop": True, "reason_code": "EXTRACT_MISMATCH",
                     "odm_records_without_xpt_row": 5, "exit_code": 2},
    })


def no_date_policy(root: Path, st, dec: dict) -> dict:
    from .plan import strip_date_policy

    bp17 = [r for r in st.rows["LBLOC"] if "BP-17" in r.defects]
    extra = [r for r in bp17 if r.profile == "T3" and not r.inherited]
    assert len(extra) == 14, len(extra)
    from ...determinism import json_text

    d = strip_date_policy(dec)
    return _store(root, "no_date_policy", {"decisions.json": json_text(d).encode("utf-8")}, {
        "defect": "BP-17",
        "change": "decisions.json without the per-site LBLOC date policies (POL-DATE-002, POL-DATE-003)",
        "expected": {"manual_review_count": MAIN_MANUAL + len(extra), "added_t5": len(extra),
                     "reason_code": "AMBIGUOUS_FORMAT", "gate2": "NOT_PASSED", "max_manual_review_records": 50, "gate2_passes": False},
    })


def no_label_lookup(root: Path, st) -> dict:
    from ...determinism import json_text
    from .plan import TEMPLATE_FILE, template

    bp24 = [r for ds in ("DM", "AE") for r in st.rows[ds] if "BP-24" in r.defects]
    extra = [r for r in bp24 if r.profile in ("T1", "T2", "T3", "T4") and not r.inherited]
    assert len(extra) == 28, len(extra)
    sex = sum(1 for r in extra if r.ds == "DM")
    sev = sum(1 for r in extra if r.ds == "AE")
    t = template(label_lookups=False)
    return _store(root, "no_label_lookup", {TEMPLATE_FILE: json_text(t).encode("utf-8")}, {
        "defect": "BP-24",
        "change": "template without the label -> code lookups (sex_label_to_code, aesev_label_to_code hold codes only)",
        "expected": {"manual_review_count": MAIN_MANUAL + len(extra), "added_t5": len(extra),
                     "reason_code": "CODELIST_CODE_UNKNOWN", "gate2": "NOT_PASSED",
                     "patterns": [{"column": "DM.SEX", "cells": sex}, {"column": "AE.AESEV", "cells": sev}],
                     "max_manual_review_records": 50, "gate2_passes": False},
    })


def mutate(root: Path, tmp: Path, vroot: Path, design, st, pk: dict, seeds, changes: list) -> dict:
    """BP-33: inject ``reject`` (as in the main run) + 2 ``mutate`` + 1 ``drop_unlisted``."""
    from vaultsim.keys import make_key

    s = seeds.stream("variants/mutate")
    vs = [r for r in st.rows["VS"] if r.final == "LOADED_CREATED" and r.clean() and r.loaded_by == "direct"]
    a, b = sorted(s.sample(vs, 2), key=lambda r: r.uid)
    muts = []
    for r, item in ((a, "VSORRES_PULSE"), (b, "VSORRES_SYSBP")):
        v, u = r.truth[item]
        muts.append({"key": make_key(*r.target_key, item), "value": str(int(v) + 1), "unit": u})
    lb = [r for r in st.rows["LB"] if r.final == "LOADED_CREATED" and r.clean() and r.loaded_by == "direct"]
    c = lb[s.below(len(lb))]
    ig_key = make_key(*c.target_key)
    inject = {"description": "BP-33: the target changes 2 values and loses 1 item group without reporting them",
              "reject": [rejected_form_key()], "mutate": muts, "drop_unlisted": [ig_key]}
    work = tmp / "mutate"
    work.mkdir()
    db, results, _ = run_loads(vroot / "vault.db", work, design, pk, inject, changes=changes)
    rb = readback(db, pk, results)
    lost_values = len(c.truth)
    assert rb["summary"]["READBACK_MISMATCH"] == 2 + lost_values, rb["summary"]
    from ...determinism import json_text

    return _store(root, "mutate", {"inject/mutate.json": json_text(inject).encode("utf-8")}, {
        "defect": "BP-33",
        "change": "the run uses inject/mutate.json (in this folder) instead of inject/reject.json",
        "expected": {
            "gate": "GATE 5.5", "reason_code": "READBACK_MISMATCH",
            "incidents": 3, "incidents_changed_values": 2, "incidents_missing_not_reported": 1,
            "readback": rb["summary"],
            "readback_item_values": {"changed": 2, "missing_not_reported": lost_values},
            "missing_item_group": ig_key,
            "vaultsim_reports_missing_group": False,
            "main_run_readback_mismatch": 0,
        },
    })


# --------------------------------------------------------------------------------------------
def _clone(r: Row, subj: str) -> Row:
    n = copy.copy(r)
    Row._next += 1
    n.uid = Row._next
    n.subject = subj
    n.cols = dict(r.cols)
    n.truth = dict(r.truth) if r.truth is not None else None
    n.defects = list(r.defects)
    old, new = subject_number(r.subject), subject_number(subj)
    if r.record_id:
        n.record_id = r.record_id.replace(f"-{r.site}-{old}-", f"-{r.site}-{new}-")
    if "ACCSNUM" in n.cols:
        n.cols["ACCSNUM"] = n.cols["ACCSNUM"].replace(f"A{r.site}{old}", f"A{r.site}{new}", 1)
    n.xpt_row = None
    return n


def delta(root: Path, tmp: Path, sites: dict, main_st, pk: dict) -> dict:
    """BP-36: the same study two weeks later (rebuilt from the same seeds, then changed)."""
    from vaultsim.keys import make_key

    from . import make_study

    S = make_study(sites)
    st, hist, threads = S["st"], S["hist"], S["threads"]
    s = S["seeds"].stream("variants/delta")
    queried = {(t.row.uid, t.column) for t in threads}
    queried_rows = {t.row.uid for t in threads}

    # 1. two subjects added at site 003 (screening and baseline), cloned from a clean subject of site 003
    def eligible(subj):
        rows = [r for ds in ("DM", "SV", "VS", "LB") for r in st.by_subject(ds, subj)
                if ds in ("DM",) or r.event in DELTA_EVENTS]
        return all(set(r.defects) <= {"BP-21"} and not r.reserved for r in rows) and \
            all(e in st.occurred[subj] for e in DELTA_EVENTS)

    pool = [subj for site, subj in st.subjects if site == "003" and subj != CASCADE_SUBJECT and eligible(subj)]
    template_subj = pool[s.below(len(pool))]
    added = {}
    for subj in DELTA_SUBJECTS:
        st.subjects.append(("003", subj))
        st.site_of[subj] = "003"
        st.timeline[subj] = dict(st.timeline[template_subj])
        st.occurred[subj] = list(DELTA_EVENTS)
        for ds in ("DM", "SC", "SV", "VS", "LB"):
            for r in st.by_subject(ds, template_subj):
                if ds in ("DM", "SC") or r.event in DELTA_EVENTS:
                    st.add(_clone(r, subj))
                    added[ds] = added.get(ds, 0) + 1

    # 2. twelve values changed (VS pulse, rows of loaded subjects with no query and no history on it)
    cands = [r for r in st.rows["VS"] if r.clean() and not r.added and (r.uid, "PULSE") not in queried
             and (r.record_id, "PULSE") not in hist.updates]
    changed = []
    for r in sorted(s.sample(cands, 12), key=lambda x: x.uid):
        old = r.cols["PULSE"]
        new = str(int(old) + 3)
        r.cols["PULSE"] = new
        r.truth["VSORRES_PULSE"] = (new, r.truth["VSORRES_PULSE"][1])
        hist.updates[(r.record_id, "PULSE")] = [("Insert", old), ("Update", new)]
        changed.append({"dataset": "VS", "record_id": r.record_id, "column": "PULSE", "item": "VSORRES_PULSE",
                        "old": old, "new": new, "subject": r.subject, "event": r.event})

    # 3. one AE form removed (ODM keeps it with TransactionType="Remove"; the XPT row is gone)
    ae = [r for r in st.rows["AE"] if r.clean() and not r.added and r.uid not in queried_rows
          and not any(k[0] == r.record_id for k in hist.updates)]
    gone = ae[s.below(len(ae))]
    st.rows["AE"].remove(gone)
    gone.removed = True
    st.removed = [gone]

    out = tmp / "delta_src"
    write_package(st, hist, threads, S["attrs"], out)
    files = {}
    for p in sorted(out.iterdir()):
        data = p.read_bytes()
        base = root / "source" / p.name
        if not base.exists() or base.read_bytes() != data:
            files[f"source/{p.name}"] = data

    # 4. after the first load a site user edits one loaded value (the first changed value, main key)
    main_rows = {r.record_id: r for r in main_st.rows["VS"]}
    first = main_rows[changed[0]["record_id"]]
    v, u = first.truth["VSORRES_PULSE"]
    edit = {"key": make_key(*first.target_key, "VSORRES_PULSE"), "value": str(int(v) + 5), "unit": u,
            "user": "site.user", "reason": "Site correction after the first load"}
    from ...determinism import json_text

    files["edit.json"] = json_text(edit).encode("utf-8")
    n_added = sum(added.values())
    return _store(root, "delta", files, {
        "defect": "BP-36",
        "change": ("the same study two weeks later: 2 subjects added at site 003 (SCR and BL), 12 VS pulse values "
                   "changed, 1 AE form removed (ODM TransactionType Remove); after the first load, "
                   "`vaultsim edit` applies edit.json to the loaded value of the first changed cell"),
        "detail": {"added_subjects": list(DELTA_SUBJECTS), "added_rows": dict(sorted(added.items())),
                   "cloned_from": template_subj, "changed": changed,
                   "removed": {"dataset": "AE", "record_id": gone.record_id, "subject": gone.subject},
                   "note": ("Added subjects copy the data of an existing site 003 subject (new keys, record ids and "
                            "accession numbers); their VS rows carry BP-21 like every VS row of site 003")},
        "expected": {
            "extract_diff": {"ADDED": n_added, "ADDED_subjects": 2, "CHANGED": 12, "REMOVED": 1},
            "edit": {"key": edit["key"], "corrective_reload": "HELD", "reason_code": "DEST_MODIFIED_SINCE_LOAD"},
        },
    })


CMX_COLUMNS = (  # BP-42: eight more clinical CM columns (closed sets, none empty, none derivable)
    ("CMX01", "Taken with food", ("Y", "N")),
    ("CMX02", "Prescriber type", ("GP", "SPECIALIST", "SELF")),
    ("CMX03", "Adherence", ("FULL", "PARTIAL", "POOR")),
    ("CMX04", "Source of supply", ("PHARMACY", "HOSPITAL", "OTC")),
    ("CMX05", "Dose changed during study", ("Y", "N")),
    ("CMX06", "Reason stopped", ("COMPLETED", "AE", "INEFFECTIVE", "OTHER")),
    ("CMX07", "Patient-reported benefit", ("NONE", "SOME", "MARKED")),
    ("CMX08", "Generic product", ("Y", "N")),
)


def design_gap(root: Path, tmp: Path, sites: dict, changes: list) -> dict:
    """BP-42: the main package with 8 more CLINICAL CM columns -> 4 + 8 = 12 proposed items > 10."""
    from . import make_study
    from . import source as SRC
    from .design_changes import MAX_NEW_ITEMS_PER_STUDY, proposed_items

    S = make_study(sites)
    st = S["st"]
    for r in st.rows["CM"]:
        s = S["seeds"].stream(f"variants/design_gap/{r.uid}")
        for name, _label, values in CMX_COLUMNS:
            r.cols[name] = s.choice(values)
    saved = SRC.ITEM_COLUMNS["CM"]
    SRC.ITEM_COLUMNS["CM"] = saved + [(n, l) for n, l, _ in CMX_COLUMNS]
    try:
        out = tmp / "design_gap_src"
        SRC.write_package(st, S["hist"], S["threads"], S["attrs"], out)
    finally:
        SRC.ITEM_COLUMNS["CM"] = saved
    files = {}
    for p in sorted(out.iterdir()):
        data = p.read_bytes()
        base = root / "source" / p.name
        if not base.exists() or base.read_bytes() != data:
            files[f"source/{p.name}"] = data
    main = proposed_items(changes)
    total = main + len(CMX_COLUMNS)
    return _store(root, "design_gap", files, {
        "defect": "BP-42",
        "change": "source/CM.xpt (and odm.xml, package.json) with 8 more clinical columns CMX01-CMX08",
        "detail": {"columns": [{"column": n, "label": l, "values": list(v)} for n, l, v in CMX_COLUMNS]},
        "expected": {"proposed_items": total, "proposed_items_main": main, "proposed_items_added": len(CMX_COLUMNS),
                     "max_new_items_per_study": MAX_NEW_ITEMS_PER_STUDY, "study_state": "BLOCKED",
                     "reason_code": "DESIGN_GAP_TOO_LARGE", "proposals_submitted": 0, "design_changes_applied": 0},
    })


def no_sponsor_signoff(root: Path, st, S: dict, changes: list) -> dict:
    """H-265: the main set declines nothing; this variant keeps the pre-H-265 decline of DM.ETHOTH (DC-B_poor-04
    reviewed SPONSOR_DECLINED) and removes the sponsor's external sign-off SPN-01: sign-off 2 is refused while
    the decline waits for the sponsor (the engine still enforces SPONSOR_DECLINED as a right of the sponsor)."""
    from ...determinism import json_text
    from .design_changes import build_changes
    from .plan import TEMPLATE_FILE, decisions, template

    declined = build_changes(st, decline_ethoth=True)
    d = decisions(st, S["inj"].instances, S["attrs"], date_policy=True, changes=declined, sponsor_signoffs=False)
    d["note"] += " Variant no_sponsor_signoff: the sponsor's sign-off SPN-01 of BP-26 (DM.ETHOTH) is missing."
    t = template(label_lookups=True, supplemental=False)
    return _store(root, "no_sponsor_signoff",
                  {"decisions.json": json_text(d).encode("utf-8"), TEMPLATE_FILE: json_text(t).encode("utf-8")}, {
        "defect": "BP-26",
        "change": ("decisions.json without the sponsor's external sign-off SPN-01 (BP-26, DM.ETHOTH SPONSOR_DECLINED, "
                   "DC-B_poor-04 reviewed SPONSOR_DECLINED) and the pre-H-265 template that does not map DM.ETHOTH "
                   "to DMSUPP"),
        "expected": {"signoff2": "REFUSED", "pending": [{"defect": "BP-26", "dataset": "DM", "column": "ETHOTH",
                                                         "waiting_for": "sponsor_data_owner external sign-off"}],
                     "close_act": "REFUSED"},
    })


def changed_after_freeze(root: Path) -> dict:
    path = root / "source" / "CM.xpt"
    start, reclen, cols = xpt_layout(path)
    data = bytearray(path.read_bytes())
    off, _ = cols["CMINDC"]
    at = start + off  # first character of CMINDC in observation 1
    old = data[at]
    new = ord("X") if old != ord("X") else ord("Y")
    data[at] = new
    return _store(root, "changed_after_freeze", {"source/CM.xpt": bytes(data)}, {
        "defect": "BP-37",
        "change": "one byte of source/CM.xpt changed after the source freeze",
        "source_freeze_ref": {"path": "source/CM.xpt", "sha256": sha256_file(path)},
        "detail": {"offset": at, "old_byte": f"{old:02x}", "new_byte": f"{new:02x}", "xpt_row": 1,
                   "column": "CMINDC"},
        "expected": {"gate": "GATE 5.1", "after": "SOURCE_FINGERPRINT_CHECKED", "reason_code": "EXTRACT_MISMATCH"},
    })


def build_variants(root: Path, tmp: Path, vroot: Path, design, sites: dict, S: dict, pk: dict, dec: dict,
                   tmpl: dict, changes: list) -> dict:
    st = S["st"]
    out = {
        "design_gap": design_gap(root, tmp, sites, changes),
        "no_sponsor_signoff": no_sponsor_signoff(root, st, S, changes),
        "truncated_xpt": truncated_xpt(root),
        "truncated_rows": truncated_rows(root, st),
        "no_date_policy": no_date_policy(root, st, dec),
        "no_label_lookup": no_label_lookup(root, st),
        "mutate": mutate(root, tmp, vroot, design, st, pk, S["seeds"], changes),
        "changed_after_freeze": changed_after_freeze(root),
    }
    out["delta"] = delta(root, tmp, sites, st, pk)
    _ = (KEYS9, ideal_packages, tmpl)
    return out
