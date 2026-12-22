"""Resident-vault harness (docs/25 §1 rule 2, §8.4; H-253).

    python -m crucible_testdata resident [--check]

Copies ``V_vault/vault.db`` (the committed resident, never changed in place) to ``work/resident.db``
(git-ignored) and migrates **A_control, then B_poor, then C_massive** into that one copy through each set's
vaultsim oracle path (their design changes applied in order, each later set mapping against the resident
design version it finds). Around each step it takes a per-casebook hash snapshot (``vaultsim.snapshot``)
and asserts that every casebook not written by the step is unchanged (non-regression of the resident).
Each step runs under its own migration id (``vaultsim set-migration MIG-<set>``): the S11 budget of 7 loads
is per study migration, not per vault file. Writes ``testdata/RESIDENT_EXPECTED.json``; ``--check`` compares a fresh run with the committed file instead.

Entry points used (public functions of each set, no private code):

- A_control: ``sets.a_control.oracle.run`` (registers sites 701-718 with ``vaultsim add-sites``, applies
  DC-A-01, loads); it works on a copy, which this harness copies back into the resident;
- B_poor: ``sets.b_poor.run_oracle(db, resident=True)`` (in place);
- C_massive: ``sets.c_massive.run_oracle(db, resident=True, work_dir=...)`` (in place).
"""

from __future__ import annotations

import hashlib
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path

from .determinism import json_text, write_text
from .determinism import sqlite_dump_sha256
from .paths import TESTDATA_ROOT, ensure_vaultsim_importable, set_dir

WORK = TESTDATA_ROOT / "work"
OUT = TESTDATA_ROOT / "RESIDENT_EXPECTED.json"
ORDER = ("A_control", "B_poor", "C_massive")
_TABLES_WITH_LOAD = ("subject", "event_group", "event", "form", "item_group", "item", "attribute", "query")


class ResidentError(RuntimeError):
    pass


# ------------------------------------------------------------------------------------------------
# one step per set (thin adapters over the sets' public oracle entry points)
# ------------------------------------------------------------------------------------------------
def _step_a(db: Path, work: Path) -> dict:
    from .sets.a_control import oracle as a_oracle

    root = set_dir("A_control")
    if not (root / "source" / "package.json").exists():
        raise ResidentError("A_control/source is missing: run `python -m crucible_testdata A_control` first")
    with tempfile.TemporaryDirectory(prefix="crucible_resident_a_") as tmp:
        res = a_oracle.run(root / "source", root / "template", db, root / "sites.csv", Path(tmp) / "w",
                           root / "design_changes")
        shutil.copyfile(Path(tmp) / "w" / "vault.db", db)
    ld = res["result"]["load"]
    return {"sites_added": ld["sites_added"], "design_changes": [a["change_id"] for a in ld["design"]["applied"]],
            "readback": ld["readback"], "unexplained_abv": ld["unexplained_abv"]}


def _step_b(db: Path, work: Path) -> dict:
    from .sets import b_poor

    out = b_poor.run_oracle(db, resident=True)
    return {"sites_added": [], "design_changes": [a["change_id"] for a in out.get("design_changes_applied", [])],
            "design_changes_not_applied": out.get("design_changes_not_applied", []),
            "readback": out.get("readback"), "load_nos": out.get("load_nos")}


def _step_c(db: Path, work: Path) -> dict:
    from .sets import c_massive

    # package scratch outside the (possibly OneDrive-synchronised) testdata folder: the sync client locks
    # freshly written files and breaks the oracle's clean-up
    with tempfile.TemporaryDirectory(prefix="crucible_resident_c_") as tmp:
        out = c_massive.run_oracle(db, resident=True, work_dir=Path(tmp) / "c_massive_oracle")
    applied = out.get("design_changes_applied") or out.get("design_changes") or []
    ids = [a["change_id"] if isinstance(a, dict) else a for a in applied]
    return {"sites_added": [], "design_changes": ids, "readback": out.get("readback")}


STEPS = {"A_control": _step_a, "B_poor": _step_b, "C_massive": _step_c}


# ------------------------------------------------------------------------------------------------
# state of the resident
# ------------------------------------------------------------------------------------------------
def _max_load(con) -> int:
    return con.execute("SELECT COALESCE(MAX(load_no), 0) FROM load_log").fetchone()[0]


def _written_by_loads(con, lo: int, hi: int) -> set[str]:
    out = set()
    for t in _TABLES_WITH_LOAD:
        for s, u in con.execute(f"SELECT DISTINCT site, subject FROM {t} WHERE load_no > ? AND load_no <= ? "
                                "AND subject IS NOT NULL", (lo, hi)):
            out.add(f"{s}|{u}")
    return out


def _state(con, origin_of_load: dict) -> dict:
    def origin(load_no):
        return "V_vault" if load_no is None else origin_of_load.get(load_no, f"load {load_no}")

    cb = {}
    for load_no, n in con.execute("SELECT load_no, COUNT(*) FROM subject GROUP BY load_no"):
        cb[origin(load_no)] = cb.get(origin(load_no), 0) + n
    vals = {}
    for load_no, n in con.execute("SELECT load_no, COUNT(*) FROM item GROUP BY load_no"):
        vals[origin(load_no)] = vals.get(origin(load_no), 0) + n
    by_writer = dict(con.execute("SELECT written_by, COUNT(*) FROM item GROUP BY written_by ORDER BY written_by"))
    dc = []
    if con.execute("SELECT 1 FROM sqlite_master WHERE name = 'design_changes'").fetchone():
        dc = [r[0] for r in con.execute("SELECT change_id FROM design_changes ORDER BY seq")]
    return {
        "casebook_version": con.execute("SELECT value FROM meta WHERE key = 'casebook_version'").fetchone()[0],
        "sites": con.execute("SELECT COUNT(*) FROM site").fetchone()[0],
        "casebooks": sum(cb.values()),
        "casebooks_by_origin": dict(sorted(cb.items())),
        "item_values": sum(vals.values()),
        "item_values_by_origin": dict(sorted(vals.items())),
        "item_values_by_written_by": by_writer,
        "forms_by_name": dict(con.execute("SELECT form, COUNT(*) FROM form GROUP BY form ORDER BY form")),
        "queries_by_origin": dict(con.execute("SELECT origin, COUNT(*) FROM query GROUP BY origin ORDER BY origin")),
        "loads": _max_load(con),
        "loads_by_migration": _loads_by_migration(con),
        "design_changes": dc,
    }


def _loads_by_migration(con) -> dict:
    if not any(r[1] == "migration" for r in con.execute("PRAGMA table_info(load_log)")):
        return {}
    return {(m or "(none)"): n for m, n in con.execute(
        "SELECT migration, COUNT(*) FROM load_log GROUP BY migration ORDER BY migration")}


def _unchanged_hash(hashes: dict, keys: list[str]) -> str:
    text = "".join(f"{k} {hashes[k]}\n" for k in sorted(keys))
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def run(work: Path = WORK, sets: tuple = ORDER) -> dict:
    ensure_vaultsim_importable()
    from vaultsim.ops import set_migration
    from vaultsim.snapshot import compare, snapshot

    work = Path(work)
    work.mkdir(parents=True, exist_ok=True)
    (work / "snapshots").mkdir(exist_ok=True)
    src = TESTDATA_ROOT / "V_vault" / "vault.db"
    db = work / "resident.db"
    shutil.copyfile(src, db)
    snap = snapshot(db)
    write_text(work / "snapshots" / "step0.json", json_text(snap))
    con = sqlite3.connect(db)
    base_state = _state(con, {})
    con.close()
    result = {
        "schema": "crucible.resident_expected.v1",
        "decision": "H-253",
        "resident_base": {"file": "V_vault/vault.db", "vault_db_sha256_canonical": sqlite_dump_sha256(src),
                          "casebook_version": snap["casebook_version"], "casebooks": snap["casebooks"],
                          "snapshot_root": snap["root"], "state": base_state},
        "steps": [],
    }
    origin_of_load: dict[int, str] = {}
    for n, name in enumerate(sets, start=1):
        con = sqlite3.connect(db)
        lo = _max_load(con)
        v_before = con.execute("SELECT value FROM meta WHERE key = 'casebook_version'").fetchone()[0]
        con.close()
        before = snap
        set_migration(db, f"MIG-{name}")  # S11 budget per study migration (H-253)
        info = STEPS[name](db, work)
        snap = snapshot(db)
        write_text(work / "snapshots" / f"step{n}.json", json_text(snap))
        con = sqlite3.connect(db)
        hi = _max_load(con)
        for k in range(lo + 1, hi + 1):
            origin_of_load[k] = name
        written = _written_by_loads(con, lo, hi)
        state = _state(con, origin_of_load)
        con.close()
        diff = compare(before, snap)
        regress = sorted(k for k in diff["changed"] + diff["removed"] if k not in written)
        if regress:
            raise ResidentError(f"step {n} ({name}): casebooks not written by it changed: {regress[:10]}")
        unchanged = [k for k in before["hashes"] if k not in written]
        bad = [k for k in unchanged if snap["hashes"].get(k) != before["hashes"][k]]
        if bad:
            raise ResidentError(f"step {n} ({name}): non-regression failed for {bad[:10]}")
        held_existing = sorted(k for k in before["hashes"] if k in written and before["hashes"][k] ==
                               snap["hashes"].get(k))
        result["steps"].append({
            "step": n, "set": name,
            "sites_added": info.get("sites_added", []),
            "loads": list(range(lo + 1, hi + 1)),
            "migration_id": f"MIG-{name}",
            "loads_this_migration": hi - lo,
            "load_budget": {"max_loads_per_migration": 7, "used": hi - lo},
            "design": {"casebook_version_before": v_before, "casebook_version_after": snap["casebook_version"],
                       "design_changes": info.get("design_changes", []),
                       **({"design_changes_not_applied": info["design_changes_not_applied"]}
                          if info.get("design_changes_not_applied") else {})},
            "casebooks": {"before": before["casebooks"], "written": len(written),
                          "written_new": len(diff["added"]), "written_existing": len(diff["changed"]),
                          "touched_unchanged": len(held_existing),
                          "unchanged": len(unchanged), "total_after": snap["casebooks"]},
            "non_regression": "PASS",
            "unchanged_hashes": _unchanged_hash(before["hashes"], unchanged),
            "snapshot_root_before": before["root"], "snapshot_root_after": snap["root"],
            "state_after": state,
            "readback": info.get("readback"),
        })
        print(f"[resident] step {n} {name}: version {v_before} -> {snap['casebook_version']}, "
              f"written {len(written)}, unchanged {len(unchanged)}, total {snap['casebooks']}", flush=True)
    return result


def main(argv: list[str]) -> int:
    res = run()
    text = json_text(res, allow_float=True)
    if "--check" in argv:
        old = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if old != text:
            print("[resident] RESIDENT_EXPECTED.json differs from a fresh run", file=sys.stderr)
            return 1
        print("[resident] RESIDENT_EXPECTED.json reproduced")
        return 0
    write_text(OUT, text)
    print(f"[resident] wrote {OUT}")
    return 0
