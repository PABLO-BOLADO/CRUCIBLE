"""N_nhanes: real public survey data (CDC NHANES 2017-2018) as a legacy-EDC export, plus a seeded defect layer
(docs/25 §5A).

Output::

    N_nhanes/
      UPSTREAM.lock.json   pinned URLs, sizes and SHA-256 of the seven NHANES files (committed)
      README               what is real and what is synthetic (committed)
      upstream/            downloaded NHANES XPTs (NOT committed)
      source/              generic_odm package of the real data as it comes (NOT committed)
      inspect.db           SQLite copy of that package (NOT committed)
      variants/seeded_defects/
        source/            the same package with the NN-01..NN-06 defects injected (NOT committed)
        inspect.db         with a ``defects`` table (NOT committed)
        defects.json       every injected defect with its cells and expected outcome (committed)
      seed.json  MANIFEST.json  EXPECTED.json   (committed)

The NHANES values are real, de-identified survey data (US federal public domain). Visit dates, the audit
trail, signatures, attributes and queries are synthetic, derived from a fixed seed (``history.py``). The
generator and its seed are the source of truth, as in the other sets.
"""

from __future__ import annotations

import copy
import shutil
import time
from pathlib import Path

from ...determinism import remove_tree, write_json
from ...expected import new_expected
from ...manifest import write_manifest
from ...paths import TESTDATA_ROOT, set_dir
from ...seeds import Seeds
from ...writers.inspect_db import build_inspect_db
from . import expectations as X
from .common import MASTER_SEED, N_SUBJECTS, SET_NAME, STUDY
from .convert import DATASET_OF, convert, read_raw, select_subjects
from .defects import CATALOGUE, SECOND_FORMAT, inject
from .history import N_QUERIES, N_UPDATES, build_history, visit_dates
from .package_writer import write_package
from .upstream import SET_NAME as _SET, ensure_files, lock_path, upstream_manifest_entry

assert _SET == SET_NAME

REGENERATED_ONLY: tuple[str, ...] = ("upstream", "source", "inspect.db", "variants/seeded_defects/source",
                                     "variants/seeded_defects/inspect.db")
KEEP = ("upstream", "UPSTREAM.lock.json", "README")
VARIANT = "seeded_defects"
CRF_KINDS = {"DM": "crf", "SV": "crf", "VS": "crf", "CM": "crf", "MH": "crf", "LB": "lab_transfer"}

ATTRIBUTION = (
    "N_nhanes is built locally from the National Health and Nutrition Examination Survey (NHANES) 2017-2018 "
    "public-use data files, CDC National Center for Health Statistics (https://wwwn.cdc.gov/nchs/nhanes/): "
    "real, de-identified survey data, a work of the US federal government in the public domain. The NCHS Data "
    "User Agreement applies by use (https://www.cdc.gov/nchs/policy/data-user-agreement.html): statistical use "
    "only, no attempt to identify any participant, no linkage. The measured values are the published ones, "
    "unchanged; visit dates, the audit trail, signatures, attributes and queries are synthetic and are marked "
    "as such. The downloaded files and the packages derived from them are not committed."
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


def _sync_committed(root: Path) -> None:
    """When building into a temporary folder (``verify``), bring the committed hand-written files along."""
    committed = TESTDATA_ROOT / SET_NAME
    for name in ("UPSTREAM.lock.json", "README"):
        src = committed / name
        if src.exists() and src.resolve() != (root / name).resolve():
            shutil.copyfile(src, root / name)


def _odm_summary(odm: dict) -> dict:
    return {"subjects": odm["subjects"], "study_events": odm["study_events"], "forms": odm["forms"],
            "item_groups": odm["item_groups"], "item_data": odm["item_data"], "audit_records": odm["audit_records"],
            "inserts": odm["by_transaction"].get("Insert", 0), "updates": odm["by_transaction"].get("Update", 0),
            "signatures": odm["signatures"]}


def build(out_root: Path | None = None) -> dict:
    t0 = time.perf_counter()
    seeds = Seeds(SET_NAME, master=MASTER_SEED)
    root = set_dir(SET_NAME, out_root)
    _clean(root)
    _sync_committed(root)

    # 1. upstream (verified by hash) -> the package of the real data
    raw = read_raw(ensure_files())
    subjects = select_subjects(raw)
    demo = {int(r["SEQN"]): r for r in raw["DEMO_J"].rows if int(r["SEQN"]) in set(subjects)}
    dates = visit_dates(demo, seeds)
    pkg = convert(raw, dates)
    hist = build_history(pkg, seeds)
    src = root / "source"
    written = write_package(pkg, hist, src)
    inspect_counts = build_inspect_db(src, root / "inspect.db")

    # 2. the seeded-defect variant, on copies
    vpkg, vhist = copy.deepcopy(pkg), copy.deepcopy(hist)
    instances = inject(vpkg, vhist, seeds)
    vroot = root / "variants" / VARIANT
    vwritten = write_package(vpkg, vhist, vroot / "source")
    defects_doc = _defects_document(instances, vwritten, vpkg, seeds)
    write_json(vroot / "defects.json", defects_doc)
    cols = ["defect_id", "dataset", "xpt_row", "column", "reason_code", "profile", "decision"]
    rows = [[x["id"], c["dataset"], c["xpt_row"], c["column"], x["reason_code"], x["profile"], x["decision"]]
            for x in instances for c in x["cells"]]
    build_inspect_db(vroot / "source", vroot / "inspect.db", extra_tables={"defects": (cols, rows)})

    # 3. expectations, seed, manifest (last)
    write_json(root / "seed.json", seeds.seed_json())
    write_json(root / "EXPECTED.json", _expected(raw, pkg, hist, written, inspect_counts, src, vpkg, vwritten, vroot,
                                                 instances))
    manifest = write_manifest(root, SET_NAME, seeds.master, upstream=upstream_manifest_entry(),
                              exclude=("upstream",))
    return {"set": SET_NAME, "rows": written["rows"], "defect_variant_rows": vwritten["rows"],
            "odm_item_data": written["odm"]["item_data"], "files": len(manifest["files"]),
            "seconds": round(time.perf_counter() - t0, 1)}


def _defects_document(instances: list[dict], vwritten: dict, vpkg, seeds: Seeds) -> dict:
    by_id: dict[str, dict] = {}
    for x in instances:
        e = by_id.setdefault(x["id"], {"instances": 0, "cells": 0})
        e["instances"] += 1
        e["cells"] += len(x["cells"])
    return {
        "set": SET_NAME,
        "variant": VARIANT,
        "based_on": "N_nhanes/source (the real data as it comes)",
        "seed": seeds.master,
        "coordinates": "dataset, 1-based XPT row (xpt_row), column; as in inspect.db",
        "note": "Expected outcomes use the vocabulary of docs/25 §4.1 (B_poor). They are what the generator "
                "injected, not what the engine did: no engine run is recorded here.",
        "catalogue": CATALOGUE,
        "totals": dict(sorted(by_id.items())),
        "rows": vwritten["rows"],
        "instances": instances,
    }


def _expected(raw, pkg, hist, written, inspect_counts, src, vpkg, vwritten, vroot, instances) -> dict:
    e = new_expected(SET_NAME, "none")
    del e["design_sha256"]
    e["note"] = ("No target design and no oracle load: N_nhanes is a source set. The engine's findings on the "
                 "real-data variant are to be recorded from a real run; the defect variant lists what was injected.")
    e["study"] = {"source": STUDY, "cycle": "2017-2018", "subjects": N_SUBJECTS,
                  "selection": "the first 300 ascending SEQN present in DEMO_J, BPX_J and CBC_J"}
    subjects = [k for _, k in pkg.subjects]
    e["subjects"] = {"count": len(subjects), "first_seqn": min(subjects, key=int),
                     "last_seqn": max(subjects, key=int), "sites": len(X.per_site(pkg)),
                     "per_site": X.per_site(pkg), "site_rule": "pseudo-site = SDMVSTRA-SDMVPSU (masked variance units)"}
    e["source"] = {
        "input_rows": pkg.raw_rows,
        "input_total": sum(pkg.raw_rows.values()),
        "datasets": {k: {"rows": v} for k, v in written["rows"].items()},
        "dataset_sources": {k: sorted(f for f, d in DATASET_OF.items() if d == k) for k in written["rows"]},
        "odm": _odm_summary(written["odm"]),
        "queries": {"threads": len({m.QUERYID for m in hist.queries}), "messages": len(hist.queries)},
        "attributes": written["attributes"],
        "inspect_db_tables": dict(sorted(inspect_counts.items())),
    }
    e["gate1"] = {"stops": [], "duplicate_rows": 0}
    e["real_mess"] = X.real_mess(src)
    e["synthetic_additions"] = {
        "what": "NHANES has one examination per person and no calendar date; everything below is invented from "
                "the seed. The measured values are the published ones.",
        "visit_dates": {"subjects": len(subjects), "rule": "screening date in the six-month period RIDEXMON names "
                                                           "(1 = Nov-Apr, 2 = May-Oct; years 2017/2018 chosen), exam "
                                                           "date 1-28 days later"},
        "RFICDAT": "DM.RFICDAT = the screening date (no such column in NHANES)",
        "SV": f"{written['rows']['SV']} rows: the two synthetic visits SCREENING and EXAM per subject",
        "lb_collection_time": "LB.LBDTM = exam date + a deterministic time 08:00-10:59",
        "audit_updates": N_UPDATES, "query_threads": N_QUERIES, "signatures": written["odm"]["signatures"],
        "users": "role identifiers only (site<id>.crc1, .crc2, .pi, dm.reviewer1, cra.monitor1)",
        "time_zones": "one US zone per pseudo-site, assigned in site order (NHANES masks the geography)",
    }
    e["variants"] = {
        "real": {"path": "source", "defects": 0},
        VARIANT: {"path": f"variants/{VARIANT}/source", "defects_file": f"variants/{VARIANT}/defects.json",
                  "defect_ids": [c["id"] for c in CATALOGUE],
                  "instances": len(instances), "cells": sum(len(x["cells"]) for x in instances),
                  "datasets": {k: {"rows": v} for k, v in vwritten["rows"].items()},
                  "added_rows": {k: vwritten["rows"][k] - written["rows"][k] for k in written["rows"]
                                 if vwritten["rows"][k] != written["rows"][k]},
                  "odm": _odm_summary(vwritten["odm"]),
                  "date_format_site": next(x["site"] for x in instances if x["id"] == "NN-02"),
                  "unit_site": next(x["site"] for x in instances if x["id"] == "NN-03"),
                  "second_date_format": SECOND_FORMAT},
    }
    e["attribution"] = ATTRIBUTION
    return e


__all__ = ["SET_NAME", "REGENERATED_ONLY", "build", "lock_path", "KEEP", "CRF_KINDS"]
