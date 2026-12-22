"""B_poor: the small defective study on the XP-301 design (docs/25 §4).

Build order (all deterministic; the master seed is the framework's)::

    roles -> base study -> LBLOC -> AE/CM -> defects (BP-03 ... BP-35) -> ODM history (BP-29)
    -> queries (BP-28) -> attributes (BP-30) -> source/ package -> classification (profiles,
    decisions, final_row_status) -> template/, rulepack/, decisions.json, inject/
    -> design_changes/ -> golden readback with vaultsim on a copy of V_vault/vault.db (design changes
    applied, run 2, corrective run 3) -> variants/ -> defects.json,
    inspect.db, EXPECTED.json, seed.json -> MANIFEST.json (last).
"""

from __future__ import annotations

import csv
import shutil
import tempfile
import time
from pathlib import Path

from ...determinism import json_text, remove_tree, sha256_file, write_json, write_text
from ...expected import new_expected
from ...manifest import write_manifest
from ...paths import ensure_vaultsim_importable, set_dir
from ...provenance import Provenance
from ...seeds import Seeds
from ...writers.inspect_db import build_inspect_db

SET_NAME = "B_poor"
REGENERATED_ONLY: tuple[str, ...] = ()
MAX_MANUAL_REVIEW = 50
EXPECTED_MANUAL_REVIEW = 45   # docs/25 §4.1 (H-249: the 3 glucose cells resolve after the codelist extension)


# --------------------------------------------------------------------------------------------
# inputs from V_vault
# --------------------------------------------------------------------------------------------
def vault_inputs(tmp: Path) -> Path:
    """The V_vault folder (committed one, or built into ``tmp`` when it is missing)."""
    root = set_dir("V_vault")
    if (root / "vault.db").exists() and (root / "cde.json").exists() and (root / "sites.csv").exists():
        return root
    from .. import v_vault

    v_vault.build(tmp)
    return tmp / "V_vault"


def read_sites(vroot: Path) -> dict:
    with open(vroot / "sites.csv", "r", encoding="utf-8", newline="") as fh:
        return {r["site"]: r for r in csv.DictReader(fh)}


# --------------------------------------------------------------------------------------------
# the study (also rebuilt by the delta and design_gap variants)
# --------------------------------------------------------------------------------------------
def make_study(sites: dict):
    from .defects import Injector, choose_roles
    from .legacy import build_attributes, build_history, build_queries
    from .study import Row, build_base, build_lbloc, build_logs

    Row._next = 0
    seeds = Seeds(SET_NAME)
    roles = choose_roles(seeds)
    st = build_base(seeds, sites, roles)
    lbloc_info = build_lbloc(st, seeds)
    build_logs(st, seeds)
    inj = Injector(st, seeds)
    inj.run(roles)
    hist = build_history(st, inj, seeds)
    threads = build_queries(st, inj, seeds)
    attrs = build_attributes(st, inj, seeds)
    return {"seeds": seeds, "roles": roles, "st": st, "inj": inj, "hist": hist, "threads": threads,
            "attrs": attrs, "lbloc": lbloc_info}


def main_inject() -> dict:
    from .outcomes import rejected_form_key

    return {"description": "BP-32: the target rejects the VS form of XP301-002-8004 at WK08 (first production run "
                           "only: loads 1 and 2, not the corrective load 3)",
            "reject": [rejected_form_key()]}


def _hashes(db: Path) -> dict:
    from vaultsim import db as vdb
    from vaultsim.snapshot import casebook_hashes

    con = vdb.connect(db)
    try:
        return casebook_hashes(con)
    finally:
        con.close()


def _version(db: Path) -> str:
    import sqlite3

    con = sqlite3.connect(db)
    try:
        return con.execute("SELECT value FROM meta WHERE key = 'casebook_version'").fetchone()[0]
    finally:
        con.close()


def _mode_summary(before: dict, after: dict, v0: str, v1: str, rb: dict, results: list, applied: list) -> dict:
    written = sorted(k for k in after if k not in before or after[k] != before[k])
    unchanged = sorted(k for k in before if after.get(k) == before[k])
    return {
        "base_casebook_version": v0, "final_casebook_version": v1,
        "design_changes_applied": [{k: a[k] for k in ("change_id", "base_version", "new_version")}
                                   for a in applied if a.get("applied")],
        "design_changes_not_applied": [{"change_id": a["change_id"], "reason": a["reason"]}
                                       for a in applied if not a.get("applied")],
        "loads": len(results),
        "casebooks_before": len(before), "casebooks_written": len(written), "casebooks_unchanged": len(unchanged),
        "casebooks_after": len(after),
        "preexisting_changed": sorted(k for k in before if after.get(k) != before[k]),
        "readback": dict(rb["summary"]),
    }


def run_oracle(db_path, *, resident: bool) -> dict:
    """Load B_poor into the vault at ``db_path`` (in place): apply its approved design changes (re-based on
    the vault's current casebook version when ``resident``), then load 1, load 2 (inject ``reject``) and the
    corrective child load 3, rules on. Returns the readback summary and the casebook counts of the step,
    with the non-regression check of every casebook not written by B_poor (H-253)."""
    ensure_vaultsim_importable()
    from . import design_changes as DCM
    from .outcomes import classify, ideal_packages, readback, run_loads
    from .source import assign_rows

    db_path = Path(db_path)
    with tempfile.TemporaryDirectory(prefix="crucible_bpoor_oracle_") as tmp_s:
        tmp = Path(tmp_s)
        vroot = vault_inputs(tmp / "vv")
        S = make_study(read_sites(vroot))
        assign_rows(S["st"])
        classify(S["st"], S["inj"].instances)
        changes = DCM.build_changes(S["st"])
        pk = ideal_packages(S["st"], S["threads"], S["attrs"], Provenance(set_dir(SET_NAME) / "source"))
        before, v0 = _hashes(db_path), _version(db_path)
        work = tmp / "work"
        work.mkdir()
        db, results, applied = run_loads(None, work, None, pk, main_inject(), changes=changes, db=db_path,
                                         rebase=resident)
        rb = readback(db, pk, results)
        out = _mode_summary(before, _hashes(db_path), v0, _version(db_path), rb, results, applied)
    collision = {f"001|{subject}" for subject in ("XP301-001-9001", "XP301-001-9002")}
    # H-266: the colliding casebooks receive only supplemental form instances beside the site's forms;
    # every other pre-existing casebook keeps its hash byte for byte.
    non_regression = "PASS" if set(out["preexisting_changed"]) <= collision else "FAIL"
    out.update({"set": SET_NAME, "mode": "resident" if resident else "alone",
                "load_nos": [r.load_no for r in results], "non_regression": non_regression})
    return out


def build(out_root: Path | None = None) -> dict:
    t0 = time.perf_counter()
    ensure_vaultsim_importable()
    from vaultsim.design import Design

    from . import design_changes as DCM
    from . import golden as X
    from . import plan as P
    from . import variants as V
    from .outcomes import classify, ideal_packages, readback, run_loads
    from .source import write_package

    root = set_dir(SET_NAME, out_root)
    remove_tree(root)
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="crucible_bpoor_") as tmp_s:
        tmp = Path(tmp_s)
        vroot = vault_inputs(tmp / "vv")
        cde_text = (vroot / "cde.json").read_text(encoding="utf-8")
        design = Design.from_json_text(cde_text)
        sites = read_sites(vroot)

        S = make_study(sites)
        st, inj = S["st"], S["inj"]
        instances = inj.instances
        pkg = write_package(st, S["hist"], S["threads"], S["attrs"], root / "source")

        cls = classify(st, instances)
        manual = cls["manual_review_rows"]
        if len(manual) != EXPECTED_MANUAL_REVIEW:
            raise AssertionError(f"manual_review_count {len(manual)} != {EXPECTED_MANUAL_REVIEW}")

        # design changes (H-249), plan inputs
        changes = DCM.build_changes(st)
        for ch in changes:
            write_text(root / "design_changes" / f"{ch['change_id']}.json", DCM.change_text(ch))
        tmpl = P.template(label_lookups=True)
        write_json(root / P.TEMPLATE_FILE, tmpl)
        for rel, text in P.rulepack_files().items():
            write_text(root / "rulepack" / rel, text)
        dec = P.decisions(st, instances, S["attrs"], date_policy=True, changes=changes)
        write_json(root / "decisions.json", dec)
        inject_main = main_inject()
        write_json(root / "inject" / "reject.json", inject_main)

        # golden readback (vaultsim: design changes, inject reject on run 2, corrective run 3, rules on)
        pk = ideal_packages(st, S["threads"], S["attrs"], Provenance(root / "source"))
        r2 = tmp / "run2"
        r2.mkdir()
        db2, res2, _ = run_loads(vroot / "vault.db", r2, design, pk, inject_main, changes=changes, corrective=False)
        rb2 = readback(db2, pk, res2, after_run2=True)
        work = tmp / "main"
        work.mkdir()
        db, results, applied = run_loads(vroot / "vault.db", work, design, pk, inject_main, changes=changes)
        rb = readback(db, pk, results)
        mode_alone = _mode_summary(_hashes(vroot / "vault.db"), _hashes(db), _version(vroot / "vault.db"),
                                   _version(db), rb, results, applied)
        mode_alone["vault"] = "fresh copy of V_vault/vault.db (B_poor's sites 001-003 are already registered)"
        mode_alone["sites_added"] = []

        # variants
        var = V.build_variants(root, tmp, vroot, design, sites, S, pk, dec, tmpl, changes)

        # defects.json, inspect.db, EXPECTED.json
        defects_doc = X.defects_document(st, instances)
        write_json(root / "defects.json", defects_doc)
        build_inspect_db(root / "source", root / "inspect.db", extra_tables={"defects": X.defects_table(defects_doc)})
        expected = X.expected_document(new_expected(SET_NAME, sha256_text_jcs(cde_text)), S, pkg, cls, dec, pk, rb,
                                       rb2, inject_main, var, changes, applied, mode_alone)
        write_json(root / "EXPECTED.json", expected)
    write_json(root / "seed.json", S["seeds"].seed_json())
    manifest = write_manifest(root, SET_NAME, S["seeds"].master)
    return {
        "set": SET_NAME,
        "path": str(root),
        "files": len(manifest["files"]),
        "bytes": sum(f["bytes"] for f in manifest["files"]),
        "manual_review_count": len(manual),
        "defect_instances": len(instances),
        "final_casebook_version": mode_alone["final_casebook_version"],
        "seconds": round(time.perf_counter() - t0, 2),
    }


def sha256_text_jcs(cde_text: str) -> str:
    import json

    from ...determinism import jcs_sha256

    return jcs_sha256(json.loads(cde_text))


__all__ = ["SET_NAME", "REGENERATED_ONLY", "build", "make_study", "run_oracle", "json_text", "sha256_file", "shutil"]
