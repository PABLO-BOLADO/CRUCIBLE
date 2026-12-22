"""A_control: the CDISC pilot (CDISCPILOT01) as a clean legacy-EDC export onto XP-301 (docs/25 §3).

Output (§6.1)::

    A_control/
      UPSTREAM.lock.json   pinned upstream URLs, commit, SHA-256 (committed)
      upstream/            downloaded pilot XPTs (NOT committed)
      source/              generic_odm export package (NOT committed)
      inspect.db           SQLite copy of the package (NOT committed)
      sites.csv            A_control's sites, registered in the resident vault before its migration (committed)
      template/            mapping template, study bindings, rulepack seed (committed)
      design_changes/      approved crucible.design_change.v1 files, applied in id order (committed, H-249)
      decisions.json  seed.json  MANIFEST.json  EXPECTED.json   (committed)

``EXPECTED.json`` is computed by ``oracle.py`` from the written files, not from the converter's state.

Target (H-253): V_vault's ``vault.db`` is the **resident** vault; the source sets are migrated into it one at
a time (A_control first). A_control has no vault of its own: its expectations hold for a fresh copy of
``V_vault/vault.db`` with ``sites.csv`` registered. Site ids (701-718) and subject keys (``01-7nn-nnnn``)
are checked at build time not to collide with V_vault's sites (001-048) and subjects (``XP301-*``).
"""

from __future__ import annotations

import shutil
import tempfile
import time
from pathlib import Path

from ... import design as D
from ...ct import resolve as ct_resolve
from ...determinism import jcs_sha256, remove_tree, write_csv, write_json, write_text
from ...expected import new_expected, write_expected
from ...manifest import write_manifest
from ...paths import TESTDATA_ROOT, ensure_vaultsim_importable, set_dir
from ...seeds import Seeds
from ...writers.inspect_db import build_inspect_db
from . import oracle
from .common import PILOT_STUDY, SET_NAME, SITE_TZ, SITES
from .convert import convert, read_pilot
from .design_change import build_changes
from .history import N_FORM_QUERIES, N_QUERIES, N_UPDATES, build_history
from .package_writer import write_package
from .template import decisions, mapping_template, rulepack_seed, study_bindings, visit_map
from .upstream import ensure_files, lock_path, upstream_manifest_entry

REGENERATED_ONLY: tuple[str, ...] = ("upstream", "source", "inspect.db")
RESIDENT_VAULT = TESTDATA_ROOT / "V_vault"
KEEP = ("upstream", "UPSTREAM.lock.json")

#: pilot input rows (docs/25 §3.5)
PILOT_ROWS = {"DM": 306, "SV": 3559, "VS": 29643, "LB": 59580, "AE": 1191, "CM": 7510, "EX": 591, "MH": 1818,
              "DS": 596, "QS": 121749}

ATTRIBUTION = (
    "This test data is synthetic or derived from open sources and contains no real patient data. A_control is "
    "built locally from the CDISC SDTM/ADaM Pilot Project (study CDISCPILOT01) data, (c) CDISC, as published in "
    "the PHUSE phuse-scripts repository; the pilot files are used unmodified as input and no altered copy is "
    "redistributed. Codelist labels are taken from CDISC Controlled Terminology, published by NCI EVS, release "
    "{release}. No MedDRA or WHODrug content is included."
)


def _clean(root: Path) -> None:
    root.mkdir(parents=True, exist_ok=True)
    for p in sorted(root.iterdir()):
        if p.name in KEEP:
            continue
        if p.is_dir():
            remove_tree(p)
        else:
            p.unlink()


def _visits(pkg) -> list[str]:
    out = set()
    for name in ("SV", "LB"):
        d = pkg.datasets[name]
        k = d.col("VISIT")
        out.update(r[k] for r in d.rows)
    return sorted(out)


def canonical_json(obj) -> str:
    """``crucible.design_change.v1`` file form: sorted keys, UTF-8, LF, 2-space indent."""
    import json

    return json.dumps(obj, sort_keys=True, ensure_ascii=False, indent=2) + "\n"


def oracle_entry(work: Path, vault_db: Path | None = None) -> dict:
    """Public oracle path of A_control (used by the resident harness, H-253): register the sites, apply the
    design changes and load the oracle package into ``vault_db`` (default: a copy of the resident) under
    ``work``. Returns the oracle result; the loaded vault is ``work/vault.db``."""
    root = set_dir(SET_NAME)
    return oracle.run(root / "source", root / "template", vault_db or RESIDENT_VAULT / "vault.db",
                      root / "sites.csv", Path(work), root / "design_changes")


def site_rows() -> list[dict]:
    return [{"site": s, "name": f"Pilot site {s}", "country": "USA", "tz": SITE_TZ[s]} for s in SITES]


def check_no_collision(subjects: list[str], resident_dir: Path | None = None) -> dict:
    """A_control's sites and subjects must never collide with the resident vault's (H-253)."""
    import csv
    import sqlite3

    resident = Path(resident_dir) if resident_dir is not None else RESIDENT_VAULT
    with open(resident / "sites.csv", encoding="utf-8", newline="") as f:
        v_sites = {r["site"] for r in csv.DictReader(f)}
    con = sqlite3.connect(f"file:{(resident / 'vault.db').as_posix()}?mode=ro", uri=True)
    try:
        v_subjects = {r[0] for r in con.execute("SELECT subject FROM subject")}
        v_sites |= {r[0] for r in con.execute("SELECT site FROM site")}
    finally:
        con.close()
    clash_sites = sorted(set(SITES) & v_sites)
    clash_subj = sorted(set(subjects) & v_subjects)
    if clash_sites or clash_subj or any(s.startswith("XP301-") for s in subjects):
        raise RuntimeError(f"A_control collides with the resident vault: sites {clash_sites}, "
                           f"subjects {clash_subj[:5]}")
    return {"resident_sites": len(v_sites), "resident_subjects": len(v_subjects), "site_collisions": 0,
            "subject_collisions": 0}


def build(out_root: Path | None = None) -> dict:
    t0 = time.perf_counter()
    timings = {}
    ensure_vaultsim_importable()

    seeds = Seeds(SET_NAME)
    root = set_dir(SET_NAME, out_root)
    # When built into another output root, use that root's V_vault when it is
    # there (the portable packaging generates both into a temporary folder);
    # otherwise the committed testdata/V_vault (the normal development flow).
    resident = RESIDENT_VAULT
    if out_root is not None:
        candidate = Path(out_root) / "V_vault"
        if (candidate / "vault.db").is_file():
            resident = candidate
    _clean(root)
    if lock_path().resolve() != (root / "UPSTREAM.lock.json").resolve():
        shutil.copyfile(lock_path(), root / "UPSTREAM.lock.json")

    # 1. upstream (verified by hash) -> package
    files = ensure_files()
    pilot = read_pilot(files)
    input_rows = {k: len(v) for k, v in sorted(pilot.items())}
    if input_rows != dict(sorted(PILOT_ROWS.items())):
        raise RuntimeError(f"pilot row counts differ from docs/25 §3.5: {input_rows}")
    pkg = convert(pilot)
    hist = build_history(pkg, seeds)
    src = root / "source"
    written = write_package(pkg, hist, src)
    timings["package_s"] = round(time.perf_counter() - t0, 1)

    # 2. inspect.db
    inspect_counts = build_inspect_db(src, root / "inspect.db")

    # 3. template, bindings, rulepack seed, decisions
    tdir = root / "template"
    write_json(tdir / "mapping_template.json", mapping_template())
    write_json(tdir / "study_bindings.json", study_bindings(_visits(pkg)))
    write_json(tdir / "rulepack_seed.json", rulepack_seed())
    for extra in ("ranges.toml", "required.toml"):
        shutil.copyfile(Path(__file__).parent / extra, tdir / extra)
    release, nci = ct_resolve(D.CODELISTS)
    cde = D.cde(ct_release=release, nci_codes=nci)
    changes, triage = build_changes(pkg, visit_map(_visits(pkg)), [g["name"] for g in cde["event_groups"]])
    for ch in changes:
        write_text(root / "design_changes" / f"{ch['change_id']}.json", canonical_json(ch))
    write_json(root / "decisions.json", decisions(changes, triage))

    # 4. sites.csv for the resident vault (H-253); no vault of A_control's own
    sites = site_rows()
    write_csv(root / "sites.csv", ["site", "name", "country", "tz"],
              [[s["site"], s["name"], s["country"], s["tz"]] for s in sites])
    vault_counts = check_no_collision([s for _, s in pkg.subjects], resident)
    vault_counts["sites_added"] = len(sites)
    timings["inputs_s"] = round(time.perf_counter() - t0, 1)

    # 5. oracle -> EXPECTED.json
    with tempfile.TemporaryDirectory(prefix="crucible_a_oracle_") as tmp:
        orc = oracle.run(src, tdir, resident / "vault.db", root / "sites.csv", Path(tmp) / "work",
                         root / "design_changes")
    res = orc["result"]
    timings["oracle_s"] = round(time.perf_counter() - t0, 1)

    write_json(root / "seed.json", seeds.seed_json())
    expected = _expected(cde, release, written, inspect_counts, vault_counts, res, input_rows, pkg)
    write_expected(root, expected)
    write_manifest(root, SET_NAME, seeds.master, upstream=upstream_manifest_entry(), exclude=("upstream",))
    timings["total_s"] = round(time.perf_counter() - t0, 1)
    return {"set": SET_NAME, "rows": written["rows"], "odm": written["odm"], "t5": len(res["t5_cells"]),
            "readback": res["load"]["readback"], **timings}


def _expected(cde, release, written, inspect_counts, vault_counts, res, input_rows, pkg) -> dict:
    e = new_expected(SET_NAME, jcs_sha256(cde))
    odm = res["odm"]
    q = res["queries"]
    e["source"] = {
        "input_rows": input_rows,
        "input_total": sum(input_rows.values()),
        "datasets": {k: {"rows": v} for k, v in written["rows"].items()},
        "odm": {"subjects": odm["subjects"], "study_events": odm["study_events"], "forms": odm["forms"],
                "item_groups": odm["item_groups"], "item_data": odm["item_data"],
                "audit_records": odm["audit_records"], "inserts": odm.get("tx_Insert", 0),
                "updates": odm.get("tx_Update", 0), "removes": odm.get("tx_Remove", 0),
                "signatures": odm["signatures"],
                "last_transaction_differs_from_xpt": res["odm_last_transaction_mismatches"]},
        "queries": {"threads": q["threads"], "messages": q["messages"]},
        "attributes": res["attributes"]["legacy_rows"],
        "inspect_db_tables": dict(sorted(inspect_counts.items())),
    }
    e["gate1"] = {"stops": [], "duplicate_rows": 0}
    e["pairs"] = res["pairs"]
    e["manual_review_count"] = len(res["t5_cells"]) + len(res["hierarchy_incomplete"])
    e["t5_cells"] = res["t5_cells"]
    e["hierarchy_incomplete"] = res["hierarchy_incomplete"]
    e["patterns"] = res["patterns"]
    tri = res["triage"]
    entries = []
    linked = {("DM", "DTHFL"): ("A-F2", "A-D02"), ("QS", "QSDAT"): ("A-F1", "A-D01")}
    for c in res["outcomes"]["columns"]["list"]:
        if c["outcome"].startswith("NO_INFORMATION"):
            f, dcs = linked.get((c["dataset"], c["column"]), (None, None))
            entries.append({"kind": "NO_INFORMATION", "class": c["outcome"].split(":")[1],
                            "source": {"dataset": c["dataset"], "column": c["column"]},
                            "non_empty_cells": c["non_empty_cells"], "proof": c["proof"],
                            "finding": f, "decision": dcs})
    non_data = [
        {"kind": "NON_DATA_ARCHIVED", "item": "form_level_queries", "finding": "A-F8",
         "reason_code": "QUERY_NOT_TRANSFERABLE", "count": q["not_transferable"], "decision": "A-D05"},
        {"kind": "NON_DATA_ARCHIVED", "item": "pre_migration_audit_trail", "finding": "A-F10",
         "count": odm["audit_records"], "decision": "A-D07"},
        {"kind": "NON_DATA_ARCHIVED", "item": "original_signatures", "finding": "A-F9",
         "count": odm["signatures"], "carried_as": "ESIG attribute", "decision": "A-D06"},
        {"kind": "NON_DATA_ARCHIVED", "item": "query_authorship", "finding": "A-F8",
         "count": q["carried"], "decision": None},
    ]
    e["exclusion_register"] = {
        "no_information": entries, "sponsor_declined": [], "non_data_archived": non_data,
        "counts": {"NO_INFORMATION": len(entries), "SPONSOR_DECLINED": 0, "NON_DATA_ARCHIVED": len(non_data)},
        "archived_only": 0,
        "note": "H-249/H-250: NO_INFORMATION entries carry their proof; ARCHIVED_ONLY applies only to "
                "SPONSOR_DECLINED data (none). Non-data items stay in the certified archive with join keys.",
    }
    e["triage"] = tri
    e["outcomes"] = res["outcomes"]
    ld0 = res["load"]
    dsg = ld0["design"]
    e["design_changes"] = {
        "changes": [{"change_id": ch["change_id"], "dataset": ch["source_dataset"],
                     "kind": "new_form" if ch["new_forms"] else "new_items",
                     "base_version": str(ch["base_casebook_version"]),
                     "applied_version": next(a["casebook_version"] for a in dsg["applied"]
                                             if a["change_id"] == ch["change_id"]),
                     "items": [{"form": x["proposal"]["form"], "item": x["proposal"]["item"],
                                "type": x["proposal"]["type"], "codelist": x["proposal"]["codelist"],
                                "length": x["proposal"]["length"], "source": x["source"],
                                "decision": x["review"]["decision"], "proposer": "Operator",
                                "approver": x["review"]["approver_role"],
                                "external_signoff_role": x["review"]["external_signoff_role"]}
                               for x in ch["items"]],
                     "new_forms": [{"form": nf["form"], "event_groups": nf["event_groups"],
                                    "repeating": nf["repeating"]} for nf in ch["new_forms"]],
                     "new_codelists": [x["new_codelist"]["name"] for x in ch["items"] if x.get("new_codelist")],
                     "sponsor_signoff": True}
                    for ch in res["changes"]],
        "verification": dsg["verification"]["result"],
        "base_casebook_version": dsg["base_casebook_version"],
        "final_casebook_version": dsg["final_casebook_version"],
    }
    n_new = sum(len(ch["items"]) for ch in res["changes"])
    e["design_gap"] = {"proposed_items": n_new, "max_new_items_per_study": 10, "blocked": n_new > 10}
    e["lineage"] = res["lineage"]
    snaps = ld0["snapshots"]
    e["modes"] = {
        "standalone": {"base_casebook_version": dsg["base_casebook_version"],
                       "final_casebook_version": dsg["final_casebook_version"],
                       "casebooks_before": snaps["casebooks_before"], "casebooks_written": snaps["written"],
                       "casebooks_unchanged": snaps["unchanged"], "casebooks_after": snaps["casebooks_after"],
                       "snapshot_root_before": snaps["before"], "snapshot_root_after": snaps["after_load"]},
        "resident": {"step": 1, "base_casebook_version": dsg["base_casebook_version"],
                     "final_casebook_version": dsg["final_casebook_version"],
                     "casebooks_written": snaps["written"], "casebooks_unchanged": snaps["unchanged"],
                     "note": "A_control is the first migration into the resident: identical to standalone. "
                             "testdata/RESIDENT_EXPECTED.json states the whole sequence."},
    }
    e["queries"] = {"carried": q["carried"], "not_transferable": q["not_transferable"], "orphaned": q["orphaned"],
                    "carried_messages": q["carried_messages"]}
    e["audit_archive"] = {"audit_records": odm["audit_records"], "gaps": 0, "with_join_key": odm["audit_records"]}
    e["package"] = {"per_level": res["package_per_level"], "forms_by_name": res["forms_by_name"],
                    "item_groups_by_name": res["item_groups_by_name"], "events": res["events"],
                    "attributes": res["attributes"]["by_name"], "attribute_rows": res["attributes"]["package_rows"]}
    ld = res["load"]
    e["readback"] = ld["readback"]
    e["vaultsim_load"] = {"rules": "on", "inject": None, "task_type_status": ld["task_type_status"],
                          "listings": ld["listings"], "rule_effects": ld["rule_effects"],
                          "only_in_v_by_writer": ld["only_in_v_by_writer"],
                          "system_queries_by_rule": ld["system_queries_by_rule"],
                          "migrated_queries": ld["migrated_queries"]}
    e["resident_vault"] = {"file": "V_vault/vault.db", "study": D.STUDY, "decision": "H-253",
                           "sites_registered_before_load": vault_counts["sites_added"],
                           "resident_sites": vault_counts["resident_sites"],
                           "resident_subjects": vault_counts["resident_subjects"],
                           "site_collisions": 0, "subject_collisions": 0,
                           "load_no": ld["load_no"], "after_load": ld["resident_vault_after_load"],
                           "sites_added_by": "vaultsim add-sites",
                           "note": "Expectations hold for a fresh copy of V_vault/vault.db with sites.csv "
                                   "registered (vaultsim add-sites), DC-A-01 applied (casebook version 2) and "
                                   "A_control loaded alone (first load)."}
    e["ct_release"] = release
    e["findings"] = _findings(res, q, odm, input_rows)
    e["synthetic_additions"] = {
        "A-S1": {"what": "DM.RFICDAT = date of the subject's SCREENING 1 visit (pilot RFICDTC is empty)",
                 "subjects": pkg.synthetic.get("RFICDAT_from_screening_visit", 0)},
        "audit_updates": N_UPDATES, "query_threads": N_QUERIES, "form_level_queries": N_FORM_QUERIES,
        "signatures": odm["signatures"], "attributes": res["attributes"]["legacy_rows"],
    }
    e["study"] = {"source": PILOT_STUDY, "target": D.STUDY}
    e["attribution"] = ATTRIBUTION.format(release=release)
    return e


def _findings(res, q, odm, input_rows) -> list[dict]:
    pats = res["patterns"]

    def cells(pred):
        return sum(p["cells"] for p in pats if pred(p))

    return [
        {"id": "A-F1", "outcome": "NEW_ITEM", "design_change": "DC-A-01", "rows_loaded": next(
            p["final_row_status"]["LOADED_CREATED"] for p in res["pairs"] if p["source"] == "QS"),
         "rows": input_rows["QS"],
         "new_items": [x["proposal"]["item"] for ch in res["changes"] if ch["change_id"] == "DC-A-01"
                       for x in ch["items"]],
         "QSDAT": {"outcome": "NO_INFORMATION:" + res["triage"]["QS.QSDAT"]["triage_class"]
                   if res["triage"]["QS.QSDAT"]["triage_class"] == "REDUNDANT" else "NEW_ITEM",
                   "rows_checked": res["triage"]["QS.QSDAT"]["rows_checked"],
                   "counter_examples": res["triage"]["QS.QSDAT"]["counter_examples"]}},
        {"id": "A-F2", "outcome": "NO_INFORMATION:" + res["triage"]["DM.DTHFL"]["triage_class"]
         if res["triage"]["DM.DTHFL"]["triage_class"] == "REDUNDANT" else "NEW_ITEM",
         "non_empty_cells": res["dthfl_non_empty"], "rows_checked": res["triage"]["DM.DTHFL"]["rows_checked"],
         "counter_examples": res["triage"]["DM.DTHFL"]["counter_examples"]},
        {"id": "A-F3", "outcome": "map_enum", "codelist_code_unknown": sum(
            1 for c in res["t5_cells"] if c["reason_code"] == "CODELIST_CODE_UNKNOWN")},
        {"id": "A-F4", "outcome": "map_enum + sentinel",
         "no_units_cells": cells(lambda p: p["policy"] == "SENTINEL_NULL")},
        {"id": "A-F5", "outcome": "normalize_unit",
         "weight_lb_cells": cells(lambda p: p["column"] == "WEIGHT"),
         "height_in_cells": cells(lambda p: p["column"] == "HEIGHT")},
        {"id": "A-F6", "outcome": "partial dates loaded", "t5": sum(
            1 for c in res["t5_cells"] if c["reason_code"].startswith("PARTIAL"))},
        {"id": "A-F7", "outcome": "UNS", "uns_events": res["events"]["uns"]},
        {"id": "A-F8", "outcome": "QUERY_NOT_TRANSFERABLE (archived, non-data)", "form_level": q["not_transferable"],
         "carried": q["carried"]},
        {"id": "A-F9", "outcome": "ESIG + exclusion register (original signer archived)", "signatures": odm["signatures"]},
        {"id": "A-F10", "outcome": "archived with join key", "audit_records": odm["audit_records"]},
    ]
