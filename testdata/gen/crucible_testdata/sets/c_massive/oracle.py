"""C_massive oracle: load XP-301 into a vault with vaultsim (H-249, H-250, H-253).

:func:`run_oracle` is the entry point of the resident harness (agent INFRA) and of the standalone check:

1. applies design change ``DC-C-01`` (``DM.ETHOTH``) through vaultsim's design sink, on top of whatever
   casebook version the vault holds (1 on a fresh copy of ``V_vault/vault.db``; 3 in the resident run);
2. ``run_2``: loads the ideal package B (generator's statement of the mapping, ``target.package_rows``)
   with the ``reject`` inject: 6 Baseline ``VS`` forms rejected, the 23 dependent ``LB`` item groups held
   by the plan (never sent);
3. ``run_3``: the corrective child run sends the 6 forms and the 23 item groups, without inject;
4. reads back: every value of B compared with V (100 %, per subject, streaming), rule effects counted.

Package files are written one form at a time from generators (rows are produced per subject; the central
lab is regenerated on demand). vaultsim itself parses each CSV file in memory, so the ``LB`` load needs a
few GB of RAM.

Loads: ``plan`` = L1 events + DM + VS, L2 LB + AE + CM, L3 queries + attributes, L4 corrective (docs/10
§0.3.5); ``compact`` = run_2 in one load + L4 (for a migration that has already used loads, S11).
``auto`` picks ``plan`` when 4 loads remain in **this migration's** S11 budget (loads counted ``WHERE migration
= <meta.migration>``, as vaultsim counts them; every load of the vault when no migration id is set), else
``compact``. In the resident run C_massive has its own migration id, so it uses ``plan`` as when alone.
"""

from __future__ import annotations

import shutil
import sqlite3
from pathlib import Path

from ...paths import ensure_vaultsim_importable
from . import model as M
from . import target as T
from . import write as W

STATUS = {"OPEN": "1", "ANSWERED": "2", "CLOSED": "3"}
KEYS = ("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq", "item_group",
        "item_group_seq")


class OracleError(RuntimeError):
    pass


# ------------------------------------------------------------------------------------------------
# package rows (generators)
# ------------------------------------------------------------------------------------------------
def _subject_packages(p, seeds, uns, only: set):
    for s in p.subjects:
        yield s, T.package_rows(p, seeds, [s], uns=uns, only=only)


def _form_rows(p, seeds, uns, form: str, keep=None):
    for _, pk in _subject_packages(p, seeds, uns, {form}):
        for r in pk["forms"][form]:
            if keep is None or keep(r):
                yield r


def _event_rows(p, seeds, uns):
    for _, pk in _subject_packages(p, seeds, uns, set()):
        yield from pk["events"]


def _held_keys(p) -> set:
    return {(s.site, s.sid, ev, str(T.central_seq(s, ev, "CREAT"))) for s, ev, _, _ in p.held}


def _is_held(held):
    return lambda r: (r["site"], r["subject"], r["event"], r["item_group_seq"]) in held


def _rejected_keys(p) -> set:
    return {(s.site, s.sid) for s, _ in p.rejected}


def _form_seqs(p) -> dict:
    """``RECORDID`` -> ``form_seq`` of every AE and CM row (``assign_sequence``, docs/21 §0.6)."""
    out = {}
    for s in p.subjects:
        for ds in ("AE", "CM"):
            out.update(T.log_form_seqs(s.rows[ds]))
    return out


def query_rows(p):
    """queries.csv (vaultsim schema): item- and event-level threads; form-level ones are not transferable.
    Each thread is attached to the target key of its record: sequences by ``assign_sequence`` (docs/21 §0.6),
    never the legacy repeat keys."""
    lb_place = T.lb_placements(p)
    fseqs = _form_seqs(p)
    for t in p.queries:
        if t["level"] == "FORM":
            continue
        r = t["row"]
        s = p.subjects[r["_s"]]
        ds = r["_ds"]
        if t["level"] == "EVENT" or ds == "SV":
            ev = r["EVENTOID"]
            base = {"level": "event", "site": s.site, "subject": s.sid, "event_group": ev, "event_group_seq": "1",
                    "event": ev}
        else:
            col = t["item"]
            egseq = 1
            if ds == "LBLOC":
                egseq, ev, igseq = lb_place[r["RECORDID"]]
                form, fseq, item = "LB", 1, col
            elif ds in ("AE", "CM"):
                ev, form, fseq, igseq, item = "LOGS", ds, fseqs[r["RECORDID"]], 1, col
            elif ds == "VS":
                ev, form, fseq, igseq = r["EVENTOID"], "VS", 1, 1
                item = col if col == "VSPERF" else f"VSORRES_{col}"
            else:  # DM
                ev, form, fseq, igseq, item = "SCR", "DM", 1, 1, col
            base = {"level": "item", "site": s.site, "subject": s.sid, "event_group": ev,
                    "event_group_seq": str(egseq), "event": ev, "form": form, "form_seq": str(fseq), "item_group": form,
                    "item_group_seq": str(igseq), "item": item}
        for k, status, text, _user, when in t["msgs"]:
            yield {"query_id": t["id"], **base, "msg_seq": str(k), "status": STATUS[status], "text": text,
                   "time_local": W.local(when)}


def attribute_rows(p):
    out = []
    fseqs = _form_seqs(p)
    for a in p.attributes:
        r = a["row"]
        s = p.subjects[r["_s"]]
        ev = r["EVENTOID"] or "LOGS"
        fseq = fseqs[r["RECORDID"]] if r["_ds"] in ("AE", "CM") else 1  # DM and VS forms do not repeat
        out.append({"level": "form", "site": s.site, "subject": s.sid, "event_group": ev, "event_group_seq": "1",
                    "event": ev, "form": r["FORMOID"], "form_seq": str(fseq), "attribute": a["attr"],
                    "value": "true"})
    for s in p.subjects:
        if s.signed:
            out.append({"level": "subject", "site": s.site, "subject": s.sid, "attribute": "ESIG", "value": "true"})
    return out


# ------------------------------------------------------------------------------------------------
# run
# ------------------------------------------------------------------------------------------------
def run_oracle(db_path, *, resident: bool, work_dir=None, rules: bool = True, loads: str = "auto",
               compare: bool = True) -> dict:
    """Load C_massive (XP-301) into the vault at ``db_path`` (changed in place), applying ``DC-C-01`` first.

    ``resident=False``: ``db_path`` is a fresh copy of ``V_vault/vault.db`` (casebook version 1 -> 2).
    ``resident=True``: ``db_path`` is the resident after A_control and B_poor (version n -> n + 1).
    Returns a summary dict (casebook versions, per-load vaultsim counts, row/value figures, readback)."""
    ensure_vaultsim_importable()
    from vaultsim import db as vdb
    from vaultsim.design import Design
    from vaultsim.design_change import apply_design_change
    from vaultsim.loader import load_package
    from vaultsim.template import write_package

    from . import plan as build_plan

    db_path = Path(db_path)
    work = Path(work_dir) if work_dir else db_path.parent / "c_massive_oracle"
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    seeds, p = build_plan()
    uns = M.uns_instances(p)

    con = vdb.connect(db_path)
    base = int(vdb.meta_get(con, "casebook_version"))
    if not resident and base != 1:
        raise OracleError(f"standalone mode expects a fresh V_vault copy (casebook version 1), found {base}")
    missing = sorted({s.site for s in p.subjects}
                     - {r[0] for r in con.execute("SELECT site FROM site")})
    if missing:
        raise OracleError(f"sites not registered in the vault: {missing}")
    clash = con.execute("SELECT COUNT(*) FROM subject WHERE subject LIKE 'XP301-0__-____' AND "
                        "CAST(substr(subject, 11, 4) AS INTEGER) < 8000").fetchone()[0]
    if clash:
        raise OracleError(f"{clash} XP-301 subjects of C_massive already in the vault")
    # S11 budget per study migration (H-253): count only this migration's loads, as vaultsim does
    migration = vdb.meta_get(con, "migration")
    if migration is None:
        used = con.execute("SELECT COUNT(*) FROM load_log").fetchone()[0]
    elif any(r[1] == "migration" for r in con.execute("PRAGMA table_info(load_log)")):
        used = con.execute("SELECT COUNT(*) FROM load_log WHERE migration = ?", (migration,)).fetchone()[0]
    else:
        used = 0
    con.close()
    remaining = 7 - used
    mode = loads if loads != "auto" else ("plan" if remaining >= 4 else "compact")
    if remaining < (4 if mode == "plan" else 2):
        raise OracleError(f"only {remaining} loads left in the vault (S11); mode {mode}")

    new_version = apply_design_change(db_path, T.design_change(p, base))
    con = vdb.connect(db_path)
    design = Design.from_json_text(vdb.design_json(con))
    con.close()

    held = _held_keys(p)
    rej = _rejected_keys(p)
    inject = work / "reject.json"
    import json

    inject.write_text(json.dumps({"reject": [k for _, k in p.rejected]}), encoding="utf-8")
    not_held = (lambda r: not _is_held(held)(r))
    runs = []

    def load(name, run, forms=None, events=None, queries=None, attributes=None, inj=None):
        pkg = work / name
        write_package(pkg, design, forms=forms, events=events, queries=queries, attributes=attributes)
        res = load_package(db_path, pkg, rules=rules, inject=inj)
        runs.append({"load": name, "run": run, "load_no": res.load_no,
                     "counts": {t: dict(sorted(v.items())) for t, v in sorted(res.counts.items())},
                     "failed": sorted({(x[0], x[3]) for x in res.listings})})
        shutil.rmtree(pkg)
        return res

    lb = lambda: _form_rows(p, seeds, uns, "LB", not_held)  # noqa: E731
    if mode == "plan":
        load("L1", "run_2", forms={"DM": _form_rows(p, seeds, uns, "DM"), "VS": _form_rows(p, seeds, uns, "VS")},
             events=_event_rows(p, seeds, uns), inj=inject)
        load("L2", "run_2", forms={"LB": lb(), "AE": _form_rows(p, seeds, uns, "AE"),
                                   "CM": _form_rows(p, seeds, uns, "CM")})
        load("L3", "run_2", queries=query_rows(p), attributes=attribute_rows(p))
    else:
        load("L1", "run_2", forms={f: (lb() if f == "LB" else _form_rows(p, seeds, uns, f))
                                   for f in ("DM", "VS", "LB", "AE", "CM")},
             events=_event_rows(p, seeds, uns), queries=query_rows(p), attributes=attribute_rows(p), inj=inject)
    rej_subjects = [s for s, _ in p.rejected]
    vs_fix = [r for r in T.package_rows(p, seeds, rej_subjects, uns=uns, only={"VS"})["forms"]["VS"]
              if (r["site"], r["subject"]) in rej and r["event"] == "BL"]
    lb_fix = [r for r in T.package_rows(p, seeds, rej_subjects, uns=uns, only={"LB"})["forms"]["LB"]
              if _is_held(held)(r)]
    load("L4", "run_3", forms={"VS": vs_fix, "LB": lb_fix})

    summary = {"set": "C_massive", "mode": "resident" if resident else "standalone", "loads_mode": mode,
               "casebook_version": {"base": base, "after_design_change": new_version},
               "design_change": T.DC_ID,
               "design_changes_applied": [{"change_id": T.DC_ID, "casebook_version": str(new_version)}],
               "loads": runs,
               "run_3_sent": {"VS_forms": len(vs_fix), "LB_item_groups": len(lb_fix)}}
    if compare:
        summary["readback"] = readback(db_path, p, seeds, uns, [r["load_no"] for r in runs])
    return summary


def readback(db_path, p, seeds, uns, load_nos: list[int]) -> dict:
    """Compare every value of B with V (per subject, streaming) and count rule effects."""
    con = sqlite3.connect(db_path)
    marks = ",".join("?" * len(load_nos))
    equal = mismatch = missing = 0
    by_writer: dict = {}
    for s in p.subjects:
        got = {}
        for row in con.execute(
                "SELECT site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
                "item_group_seq, item, value, unit, written_by FROM item WHERE site = ? AND subject = ?",
                (s.site, s.sid)):
            got[tuple(str(x) for x in row[:10])] = (row[10], row[11], row[12])
        seen = set()
        pk = T.package_rows(p, seeds, [s], uns=uns)
        for f, rows in pk["forms"].items():
            for r in rows:
                base = tuple(str(r[c]) for c in KEYS)
                for k, v in r.items():
                    if v in (None, "") or k in KEYS or k.endswith("__UNIT") or k.startswith("source_"):
                        continue
                    key = (*base, k)
                    seen.add(key)
                    g = got.get(key)
                    if g is None:
                        missing += 1
                    elif g[0] == v and (r.get(k + "__UNIT") in (None, "", g[1])):
                        equal += 1
                    else:
                        mismatch += 1
        for key, g in got.items():
            if key not in seen:
                by_writer[g[2]] = by_writer.get(g[2], 0) + 1
    counts = {
        "events_unscheduled": con.execute(
            "SELECT COUNT(*) FROM event WHERE event_group = 'UNS' AND load_no IN (" + marks + ")",
            load_nos).fetchone()[0],
        "forms": con.execute("SELECT COUNT(*) FROM form WHERE load_no IN (" + marks + ")", load_nos).fetchone()[0],
        "item_groups": con.execute("SELECT COUNT(*) FROM item_group WHERE load_no IN (" + marks + ")",
                                   load_nos).fetchone()[0],
        "migrated_queries": con.execute("SELECT COUNT(*) FROM query WHERE origin = 'migrated' AND load_no IN ("
                                        + marks + ")", load_nos).fetchone()[0],
        "system_queries": dict(con.execute(
            "SELECT rule_id, COUNT(*) FROM query WHERE origin = 'system' AND load_no IN (" + marks + ") "
            "GROUP BY rule_id ORDER BY rule_id", load_nos).fetchall()),
        "dm_items": [r[0] for r in con.execute(
            "SELECT item FROM item WHERE form = 'DM' AND subject = ? ORDER BY item", (p.subjects[0].sid,))],
    }
    con.close()
    return {"equal": equal, "READBACK_MISMATCH": mismatch, "missing_in_v": missing,
            "only_in_v_by_writer": dict(sorted(by_writer.items())), **counts}
