"""R_ist: REAL participant data of the International Stroke Trial (IST-1, dataset version 2) as a Medidata Rave
ODM 1.3.2 snapshot (docs/25 §5D).

Output::

    R_ist/
      README  MAPPING.md  UPSTREAM.lock.json  seed.json  EXPECTED.json  MANIFEST.json
      upstream/                    the four DataShare files (NOT committed, SHA-256 locked in upstream.py)
      source/odm.xml               the committed subset: whole hospitals, ~700-1000 patients
      source/package.json          crucible.rave_like_odm.v1 (what rave.rs reads)
      source/CITATIONS.json

The values are the published ones, unchanged (ODC-By). The EDC shell (dates, users, flags, signatures, extra
queries) is synthetic. The real audit trail is the corrected-vs-original difference of the two published files.
``python -m crucible_testdata.sets.r_ist --full [--out DIR]`` rebuilds all 19,435 patients into a non-committed
folder (default ``testdata/work/R_ist_full``).
"""

from __future__ import annotations

import shutil
import time
from collections import Counter
from pathlib import Path

from ...determinism import remove_tree, write_json, write_text
from ...manifest import write_manifest
from ...paths import TESTDATA_ROOT, set_dir
from ...seeds import Seeds
from . import citations
from .common import (COLUMN_FORM, DICTIONARY_NAME, DICTIONARY_ONLY, EVENTS, FORMS, MASTER_SEED, MAX_PATIENTS,
                     MDSOL_NS, MDV_OID, N_HOSPITALS_FULL, N_PATIENTS_FULL, SET_NAME, SIZE_MAX, SIZE_MIN, STUDY_OID)
from .convert import V2_DATE_COLUMNS, read_patients, select_hospitals
from .odm import write_odm
from .shell import build_patient
from .upstream import (LOCK_NAME, ensure_files, lock_document, upstream_manifest_entry, write_lock)

REGENERATED_ONLY: tuple[str, ...] = ("upstream",)
# `template/` and `rulepack/` map R_ist onto its own design V_ist; `sets/v_ist.py` writes them (docs/25 §2B.6).
KEEP = ("upstream", "README", "template", "rulepack")

ATTRIBUTION = (
    "Contains the International Stroke Trial database (IST-1), version 2: Sandercock PAG, Niewada M, Czlonkowska A, "
    "et al. (International Stroke Trial Collaborative Group), University of Edinburgh, Edinburgh DataShare, "
    "doi:10.7488/ds/104, made available under the Open Data Commons Attribution License (ODC-By) v1.0 "
    "(https://opendatacommons.org/licenses/by/1-0/). The participant values are the published ones; the export "
    "shell around them is synthetic."
)


GITIGNORE = ("# the committed subset is part of this set (the root rule ignores every testdata/**/source/)\n"
             "!source/\n")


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
    committed = TESTDATA_ROOT / SET_NAME / "README"
    if committed.exists() and committed.resolve() != (root / "README").resolve():
        shutil.copyfile(committed, root / "README")


def mapping_markdown() -> str:
    lines = ["# R_ist: where every IST variable goes", "",
             "Generated from `gen/crucible_testdata/sets/r_ist/common.py` (the single source of truth); do not edit.",
             "", "All 112 columns of `IST_corrected.csv` become an ItemData `FORM.COLUMN`; none is dropped. "
             "`conditional` = a missing value is not entered at all; otherwise the CRF asks for it and a missing "
             "value is `IsNull=\"Yes\"`. Dictionary names that differ from the CSV header: "
             + ", ".join(f"CSV `{k}` = dictionary `{v}`" for k, v in DICTIONARY_NAME.items())
             + ". Dictionary variables the published CSV does not carry: "
             + ", ".join(f"`{v}`" for v in DICTIONARY_ONLY) + ".", ""]
    for eoid, ename in EVENTS:
        lines.append(f"## Event `{eoid}`: {ename}")
        lines.append("")
        for oid, event, name, who, items in FORMS:
            if event != eoid:
                continue
            lines += [f"### Form `{oid}`: {name} (entered by {'the site CRC' if who == 'crc' else 'the derivation job'})",
                      "", "| ItemOID | CSV column | ODM type | conditional | code list | label |",
                      "| --- | --- | --- | --- | --- | --- |"]
            for col, dtype, label, cond, cl in items:
                lines.append(f"| `{oid}.{col}` | `{col}` | {dtype} | {'yes' if cond else 'no'} | {cl or ''} | {label} |")
            lines.append("")
    lines += ["## Representation notes", "",
              "* `RDATE`: the corrected file spells it with Polish month abbreviations (`sty-91`, `paź-95`, "
              "Windows-1250), the original as `1991-01`. R_ist stores the ISO year-month; the generator checks the "
              "mapping against all 19,435 rows. It is a spreadsheet-locale artefact, not a v2 correction, and "
              "gets no audit history.",
              "* The 13 date-of-event columns (`DMAJNCHD`, `DSIDED`, `DRSISCD`, `DRSHD`, `DRSUNKD`, `DPED`, "
              "`DALIVED`, `DDEADD`, `FLASTD`, `FDEADD`, `FU1_RECD`, `FU2_DONE`, `FU1_COMP`) hold *days elapsed from "
              "randomisation* (the dictionary says yyyy/mm/dd). They are stored as published; they are the "
              "columns version 2 corrected.",
              "* Values are kept as published, including the oddities (`y`, `n`, `u` lowercase, `U` in Y/N "
              "fields, `H` heparin from the pilot, `99` for unknown local time).",
              "* `HOSPNUM` is also the site (`SITE.<HOSPNUM>`) and part of the SubjectKey "
              "`IST-<HOSPNUM>-<row>`, where `<row>` is the 1-based data row of `IST_corrected.csv` (the CSV has "
              "no patient id).", ""]
    return "\n".join(lines)


def _patients_stats(patients: list[dict]) -> Counter:
    c: Counter = Counter()
    for p in patients:
        for col in V2_DATE_COLUMNS:
            if p["cv"][col] != p["ov"][col]:
                c["cells"] += 1
    return c


def _expected(patients, chosen, stats, odm_bytes, full_stats) -> dict:
    by_country = Counter(p["country"] for p in patients)
    by_hosp = Counter(p["hosp"] for p in patients)
    corr_by_kind = {k.split(":", 1)[1]: v for k, v in sorted(stats.items()) if k.startswith("corr:")}
    return {
        "set": SET_NAME, "profile": "rave", "real_data": True, "synthetic_shell": True,
        "unverified_against_real_export": True,
        "note": "Facts of the generated package (read from the model while writing; tests/test_r_ist.py recomputes "
                "them from odm.xml). No engine result, no target mapping, no oracle load. The participant "
                "values are real (IST-1 v2, ODC-By); the dates, users, flags, signatures and the extra queries "
                "are synthetic.",
        "attribution": ATTRIBUTION,
        "source": {
            "package": "source/odm.xml", "format": "CDISC ODM 1.3.2 Snapshot with Medidata mdsol: extensions",
            "namespace": MDSOL_NS, "study_oid": STUDY_OID, "mdv_oid": MDV_OID, "odm_bytes": odm_bytes,
            "sites": len(chosen), "subjects": stats["subjects"],
            "subjects_by_country": dict(sorted(by_country.items())),
            "subjects_by_site": {h: by_hosp[h] for h in sorted(by_hosp, key=int)},
            "events": sum(stats[f"event:{e}"] for e, _ in EVENTS),
            "events_by_type": {e: stats[f"event:{e}"] for e, _ in EVENTS},
            "forms": sum(stats[f"form:{f[0]}"] for f in FORMS),
            "forms_by_name": {f[0]: stats[f"form:{f[0]}"] for f in FORMS},
            "item_groups": sum(stats[f"item_group:{f[0]}"] for f in FORMS),
            "item_groups_by_form": {f[0]: stats[f"item_group:{f[0]}"] for f in FORMS},
            "item_data": stats["item_data"], "item_data_null": stats["item_data_null"],
            "item_data_by_transaction": {t: stats[f"tx:{t}"] for t in ("Insert", "Update")},
            "audit_records": stats["audit_records"],
            "queries": stats["queries"],
            "queries_by_status": {s: stats[f"query:{s}"] for s in ("Open", "Answered", "Closed", "Cancelled", "Forwarded")},
            "queries_v2_correction": stats["queries"] - stats["extra_queries"],
            "queries_synthetic_extra": stats["extra_queries"],
            "signatures": stats["signatures"],
            "signatures_by_form": {f: stats[f"signature:{f}"] for f in ("RAND", "DISCH", "FU6")},
            "attributes": {"SDV": stats["attr:Verify"], "FREEZE": stats["attr:Freeze"], "LOCK": stats["attr:Lock"]},
            "attribute_elements": "mdsol:Verify|Freeze|Lock on the last transaction of an ItemData",
            "specify_values": 0,
        },
        "real_audit_trail": {
            "what": "cells that differ between IST_original.csv (first release) and IST_corrected.csv (version 2); "
                    "each is an Insert of the original and an Update of the corrected value with a "
                    "ReasonForChange and a Closed query",
            "corrections": stats["corr:value_to_value"] + stats["corr:blank_to_null"] + stats["corr:null_to_value"],
            "by_kind": corr_by_kind,
            "by_column": {k.split(":", 1)[1]: v for k, v in sorted(stats.items()) if k.startswith("corr_col:")},
            "not_a_correction": "RDATE (locale spelling, see MAPPING.md)",
        },
        "selection": {
            "rule": "one hospital per country: the hospital with the smallest sha256('<seed>:select:hosp:<HOSPNUM>') "
                    f"among those with {SIZE_MIN}..{SIZE_MAX} patients; countries in ascending "
                    f"sha256('<seed>:select:country:<code>') order while the total stays <= {MAX_PATIENTS}",
            "hospitals": chosen, "countries": sorted(by_country), "seed": MASTER_SEED,
        },
        "full_dataset": {"patients": N_PATIENTS_FULL, "hospitals": N_HOSPITALS_FULL,
                         "corrected_cells_excluding_rdate": full_stats["cells"],
                         "how_to_rebuild": "python -m crucible_testdata.sets.r_ist --full [--out DIR]"},
    }


def _build_into(source_dir: Path, patients: list[dict], files: dict, seeds: Seeds) -> tuple[Counter, list[str]]:
    hosp_country = {}
    for p in patients:
        hosp_country[p["hosp"]] = p["country"]
    hospitals = [(h, hosp_country[h]) for h in sorted(hosp_country, key=int)]
    rates = {h: seeds.stream(f"h{h}").uniform(0.25, 0.9) for h, _ in hospitals}
    stats: Counter = Counter()

    def subjects():
        for p in patients:
            forms, pstats = build_patient(p, seeds, rates[p["hosp"]])
            stats.update(pstats)
            yield p, forms

    odm_stats = write_odm(source_dir / "odm.xml", hospitals, subjects())
    stats.update(odm_stats)
    write_json(source_dir / "CITATIONS.json", citations.source_documents())
    write_json(source_dir / "package.json", {
        "format": "crucible.rave_like_odm.v1", "source_profile": "rave", "study": STUDY_OID, "odm": "odm.xml",
        "namespace": MDSOL_NS, "synthetic": True, "unverified_against_real_export": True,
        "citations": "CITATIONS.json", "files": ["odm.xml", "CITATIONS.json"],
    })
    return stats, [h for h, _ in hospitals]


def build(out_root: Path | None = None) -> dict:
    t0 = time.perf_counter()
    seeds = Seeds(SET_NAME, master=MASTER_SEED)
    root = set_dir(SET_NAME, out_root)
    _clean(root)
    _sync_committed(root)
    patients = read_patients(ensure_files())
    chosen = select_hospitals(patients)
    subset = [p for p in patients if p["hosp"] in set(chosen)]
    stats, _ = _build_into(root / "source", subset, None, seeds)
    odm_bytes = (root / "source" / "odm.xml").stat().st_size
    write_lock(root)
    write_text(root / ".gitignore", GITIGNORE)
    write_text(root / "MAPPING.md", mapping_markdown())
    write_json(root / "seed.json", seeds.seed_json())
    write_json(root / "EXPECTED.json", _expected(subset, chosen, stats, odm_bytes, _patients_stats(patients)))
    manifest = write_manifest(root, SET_NAME, seeds.master, upstream=upstream_manifest_entry(), exclude=("upstream",))
    return {"set": SET_NAME, "subjects": stats["subjects"], "hospitals": len(chosen), "item_data": stats["item_data"],
            "odm_bytes": odm_bytes, "files": len(manifest["files"]), "seconds": round(time.perf_counter() - t0, 1)}


def build_full(out_dir: Path) -> dict:
    """All 19,435 patients into ``out_dir/source`` (not committed); ``out_dir/EXPECTED_FULL.json`` has the counts."""
    t0 = time.perf_counter()
    seeds = Seeds(SET_NAME, master=MASTER_SEED)
    patients = read_patients(ensure_files())
    stats, hospitals = _build_into(out_dir / "source", patients, None, seeds)
    facts = {k: v for k, v in sorted(stats.items()) if not k.startswith(("corr_col:",))}
    write_json(out_dir / "EXPECTED_FULL.json", {"set": SET_NAME, "variant": "full", "hospitals": len(hospitals),
                                                "counts": facts})
    return {"subjects": stats["subjects"], "hospitals": len(hospitals), "item_data": stats["item_data"],
            "odm_bytes": (out_dir / "source" / "odm.xml").stat().st_size,
            "seconds": round(time.perf_counter() - t0, 1)}


__all__ = ["SET_NAME", "REGENERATED_ONLY", "build", "build_full", "LOCK_NAME", "KEEP", "ATTRIBUTION"]
