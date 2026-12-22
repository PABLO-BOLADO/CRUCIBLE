#!/usr/bin/env python3
"""Build the OQ test inventory and the requirement traceability matrix (W11).

Static scan only: it reads the repository sources and documents and writes, under
``delivery/validation/``:

* ``TEST_INVENTORY.csv``      every Rust ``#[test]`` and pytest ``def test_*`` with its requirement IDs;
* ``TRACEABILITY_MATRIX.csv`` one row per requirement of ``docs/16`` §7–§9;
* ``TRACEABILITY_MATRIX.md``  the same matrix for reading;
* ``INVENTORY_SUMMARY.json``  counts and the mapping rules version.

It does **not** run cargo, pytest or the product. Every execution status it writes is
``to be executed``: only a formal OQ run on a freed build slot may change that, and its evidence is
kept outside this static matrix. Run from anywhere with any Python 3.11+:

    python delivery/validation/build_test_inventory.py
"""

from __future__ import annotations

import csv
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DOCS = ROOT / "docs"
STATUS = "to be executed"
MAPPING_VERSION = "W11-1"

# ---------------------------------------------------------------------------
# Requirements parsed from docs/16 §7–§9
# ---------------------------------------------------------------------------


def _cells(line: str) -> list[str]:
    raw = line.strip()
    if raw.startswith("|"):
        raw = raw[1:]
    if raw.endswith("|"):
        raw = raw[:-1]
    return [c.strip() for c in re.split(r"(?<!\\)\|", raw)]


def _test_numbers(text: str) -> list[int]:
    t = text.replace("`", "")
    low = t.lower()
    if "no dedicated" in low or t.strip().lower().startswith("phase"):
        return []
    t = re.sub(r"\([^)]*\)", "", t)
    nums: list[int] = []
    for m in re.finditer(r"(\d{1,3})\s*[–—−-]\s*(\d{1,3})", t):
        a, b = int(m.group(1)), int(m.group(2))
        if a <= b:
            nums.extend(range(a, b + 1))
    rest = re.sub(r"\d{1,3}\s*[–—−-]\s*\d{1,3}", " ", t)
    nums.extend(int(n) for n in re.findall(r"\b(\d{1,3})\b", rest))
    return sorted({n for n in nums if 1 <= n <= 200})


def load_requirements() -> list[dict]:
    text = (DOCS / "16-vision-traceability.md").read_text(encoding="utf-8")
    reqs: list[dict] = []
    seen: set[str] = set()
    for line in text.splitlines():
        if not line.startswith("| REQ-"):
            continue
        cells = _cells(line)
        if len(cells) < 4:
            continue
        ids = re.findall(r"REQ-[A-Z]+-\d+", cells[0])
        if not ids:
            continue
        rid = ids[0]
        if rid in seen:
            continue
        seen.add(rid)
        reqs.append({
            "id": rid,
            "urs": cells[1].replace("\\|", "|"),
            "fs": cells[2].replace("\\|", "|"),
            "tests_text": cells[3].replace("\\|", "|"),
            "docs15_tests": _test_numbers(cells[3]),
        })
    if len(reqs) < 50:
        raise SystemExit(f"only {len(reqs)} requirements parsed from docs/16; check the table format")
    return reqs


# ---------------------------------------------------------------------------
# Mapping: test file/module -> requirement IDs
# ---------------------------------------------------------------------------
# The per-file mapping is the stable fallback for tests whose name does not name a
# docs/15 numbered test. Numbered docs/15 tests found in a file or test name add the
# requirements that docs/16 itself lists for that test number.

CORE_REQS = ["REQ-ENG-1", "REQ-TRF-3", "REQ-EDC-20", "REQ-IDX-1"]
DATA_ALL = [f"REQ-DATA-{n}" for n in range(1, 7)]
EDC5 = ["REQ-EDC-5"]
RAVE = ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4", "REQ-EDC-5", "REQ-EDC-16"]


def rust_file_requirements(path: str) -> tuple[list[str], str]:
    p = "/" + path.lower()

    # explicit overrides
    if p.endswith("crates/crucible-core/tests/test_43_tz_vectors.rs"):
        return (["REQ-ENG-1", "REQ-IDX-3", "REQ-TRF-3", "REQ-EDC-20"],
                "file map: canonical timezone vectors (docs/15 test 40)")
    if p.endswith("crates/crucible-engine/tests/test_170_close_documents_against_their_schemas.rs"):
        return (["REQ-OPS-1", "REQ-OPS-6", "REQ-EDC-13", "REQ-ENG-5"],
                "file map: close/cutover schemas")
    if p.endswith("crates/crucible-engine/tests/record_ui.rs"):
        return (["REQ-UI-1", "REQ-UI-2"], "file map: UI recording")
    if p.endswith("crates/crucible-engine/tests/test_decisions_are_acts_of_a_person.rs"):
        return (["REQ-HUM-1", "REQ-HUM-2", "REQ-HUM-3", "REQ-ENG-4"],
                "file map: decisions are acts of a person")
    if p.endswith("crates/crucible-engine/tests/test_extract_host.rs"):
        return (["REQ-IDX-1", "REQ-IDX-2", "REQ-OPS-4", "REQ-OPS-5", "REQ-ENG-1"],
                "file map: extract through the host")
    if p.endswith("crates/crucible-engine/tests/test_n_nhanes_extract.rs"):
        return (["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-EDC-5"],
                "file map: N_nhanes extract")
    if p.endswith("crates/crucible-engine/tests/test_no_literal_hashes.rs"):
        return (["REQ-ENG-1", "REQ-ENG-5"], "file map: no literal hashes")
    if p.endswith("crates/crucible-core/tests/schemas_docs20.rs"):
        return (["REQ-ENG-5", "REQ-OPS-6", "REQ-EDC-13", "REQ-OPS-1"],
                "file map: schemas docs/20")
    if p.endswith("crates/crucible-core/tests/vectors_parquet_golden.rs"):
        return (["REQ-ENG-1", "REQ-TRF-2", "REQ-IDX-1", "REQ-EDC-20"],
                "file map: parquet golden vectors")
    if p.endswith("crates/crucible-pipeline/tests/test_80_pending_sets.rs"):
        return (["REQ-EDC-5", "REQ-ENG-1", "REQ-DATA-1"], "file map: pending source sets")
    if p.endswith("crates/crucible-pipeline/tests/test_80_source_adapter.rs"):
        return (["REQ-EDC-5", "REQ-IDX-1", "REQ-IDX-2", "REQ-TRF-4", "REQ-EDC-4", "REQ-EDC-19"],
                "file map: source adapter")
    if p.endswith("crates/crucible-pipeline/tests/test_113_verifier_lineage.rs"):
        return (["REQ-EDC-20", "REQ-TRF-3", "REQ-AUD-1", "REQ-AUD-2", "REQ-REC-3", "REQ-DATA-4"],
                "file map: verifier lineage closure")
    if p.endswith("crates/crucible-pipeline/tests/test_97_template_first.rs"):
        return (["REQ-PORT-6", "REQ-MAP-3", "REQ-HUM-1"], "file map: template first")
    if p.endswith("crates/crucible-pipeline/tests/test_gate1_b_poor.rs"):
        return (["REQ-IDX-1", "REQ-IDX-2", "REQ-IDX-3", "REQ-EDC-5", "REQ-ENG-1", "REQ-TRF-4"],
                "file map: GATE 1 B_poor")
    if p.endswith("crates/crucible-pipeline/tests/test_gate1_extract.rs"):
        return (["REQ-IDX-1", "REQ-IDX-2", "REQ-IDX-3", "REQ-OPS-4", "REQ-OPS-5", "REQ-ENG-1"],
                "file map: GATE 1 extract")
    if p.endswith("crates/crucible-pipeline/tests/test_gate2_b_poor.rs"):
        return (["REQ-MAP-1", "REQ-MAP-2", "REQ-MAP-3", "REQ-EDC-2", "REQ-EDC-18", "REQ-TRF-5",
                 "REQ-PORT-6"], "file map: GATE 2 B_poor")
    if p.endswith("crates/crucible-pipeline/tests/test_gate2_compile.rs"):
        return (["REQ-MAP-4", "REQ-TRF-1", "REQ-TRF-5", "REQ-EDC-2", "REQ-EDC-3", "REQ-EDC-18"],
                "file map: GATE 2 compile")
    if p.endswith("crates/crucible-pipeline/tests/test_gate3_b_poor.rs"):
        return (["REQ-TRF-1", "REQ-TRF-3", "REQ-TRF-4", "REQ-AUD-1", "REQ-AUD-2", "REQ-REC-1",
                 "REQ-REC-2", "REQ-EDC-13", "REQ-EDC-14", "REQ-EDC-18", "REQ-EDC-19", "REQ-EDC-20",
                 "REQ-LOAD-1", "REQ-LOAD-4"], "file map: GATE 3 B_poor")
    if "/crates/crucible-pipeline/tests/vectors_" in p:
        return (["REQ-TRF-1", "REQ-ENG-1", "REQ-IDX-3", "REQ-EDC-20"], "file map: shared vectors")

    if "/crates/crucible-core/src/" in p:
        f = p.rsplit("/", 1)[-1]
        if f in ("config.rs",):
            return (["REQ-ENG-4", "REQ-OPS-5", "REQ-VEEVA-5", "REQ-EDC-5", "REQ-HUM-3"], "crate map")
        if f in ("contract.rs",):
            return (["REQ-MAP-4", "REQ-EDC-2", "REQ-EDC-3", "REQ-VEEVA-6", "REQ-EDC-18"], "crate map")
        if f in ("close.rs", "cutover.rs", "portfolio.rs", "schema.rs", "ids.rs", "sink.rs", "source.rs",
                 "taxonomy.rs"):
            if f == "close.rs":
                return (["REQ-OPS-1", "REQ-EDC-13", "REQ-EDC-19"], "crate map")
            if f == "cutover.rs":
                return (["REQ-VEEVA-4", "REQ-PORT-7", "REQ-OPS-1"], "crate map")
            if f == "portfolio.rs":
                return (["REQ-PORT-1", "REQ-PORT-2", "REQ-PORT-4", "REQ-PORT-5", "REQ-PORT-9"],
                        "crate map")
            if f == "schema.rs":
                return (["REQ-ENG-5", "REQ-OPS-6", "REQ-EDC-13", "REQ-OPS-1"], "crate map")
            if f == "ids.rs":
                return (["REQ-IDX-2", "REQ-TRF-3", "REQ-EDC-1"], "crate map")
            return (["REQ-EDC-1", "REQ-EDC-3", "REQ-EDC-5", "REQ-EDC-8", "REQ-VEEVA-5"],
                    "crate map")
        if f in ("csv.rs", "parquet.rs"):
            return (["REQ-IDX-1", "REQ-TRF-2", "REQ-IDX-3", "REQ-ENG-1", "REQ-EDC-5"], "crate map")
        if f in ("error.rs", "log.rs"):
            return (["REQ-ENG-4", "REQ-ENG-1"], "crate map")
        return (CORE_REQS, "crate map: crucible-core canonical/value layer")

    if "/crates/crucible-engine/src/" in p:
        f = p.rsplit("/", 1)[-1]
        table = {
            "archive.rs": ["REQ-EDC-10", "REQ-EDC-13", "REQ-EDC-17"],
            "audit.rs": ["REQ-ENG-4", "REQ-OPS-1", "REQ-REC-3"],
            "auth.rs": ["REQ-HUM-3", "REQ-PORT-5"],
            "decisions.rs": ["REQ-HUM-1", "REQ-HUM-2", "REQ-HUM-3"],
            "evidence.rs": ["REQ-OPS-6", "REQ-REC-1", "REQ-OPS-1", "REQ-EDC-13"],
            "final_status.rs": ["REQ-OPS-1", "REQ-EDC-19", "REQ-EDC-18"],
            "gates.rs": ["REQ-REC-1", "REQ-OPS-5", "REQ-HUM-1", "REQ-EDC-20"],
            "host.rs": ["REQ-HUM-3", "REQ-ENG-4", "REQ-UI-1", "REQ-OPS-1", "REQ-OPS-5"],
            "install.rs": ["REQ-OPS-6", "REQ-OPS-7", "REQ-ENG-4"],
            "keys.rs": ["REQ-OPS-3", "REQ-ENG-4", "REQ-HUM-3"],
            "machine.rs": ["REQ-OPS-5", "REQ-ENG-4", "REQ-VEEVA-5", "REQ-HUM-3"],
            "open_items.rs": ["REQ-PORT-3", "REQ-HUM-1", "REQ-OPS-1"],
            "panic.rs": ["REQ-ENG-4"],
            "pipe.rs": ["REQ-HUM-3", "REQ-ENG-4"],
            "platform.rs": ["REQ-ENG-4", "REQ-ENG-2", "REQ-ENG-1"],
            "preflight.rs": ["REQ-OPS-5", "REQ-VEEVA-5", "REQ-HUM-3", "REQ-ENG-4"],
            "project.rs": ["REQ-OPS-1", "REQ-OPS-2", "REQ-OPS-4", "REQ-PORT-2", "REQ-PORT-6"],
            "rpc.rs": ["REQ-HUM-1", "REQ-HUM-2", "REQ-HUM-3", "REQ-UI-1", "REQ-OPS-1"],
            "run.rs": ["REQ-PORT-2", "REQ-REC-1", "REQ-LOAD-2", "REQ-OPS-1"],
            "sidestreams.rs": ["REQ-UI-1", "REQ-HUM-1"],
            "state.rs": ["REQ-PORT-2", "REQ-PORT-9", "REQ-OPS-1"],
        }
        return (table.get(f, ["REQ-OPS-6", "REQ-HUM-3", "REQ-OPS-1"]), "crate map: engine host")
    if "/crates/crucible-engine/tests/" in p:
        return (["REQ-OPS-6", "REQ-HUM-3", "REQ-OPS-5", "REQ-OPS-1", "REQ-ENG-4"],
                "crate map: engine integration")

    if "/crates/crucible-ledger/" in p:
        if "/chain.rs" in p or "/anchor.rs" in p or "/sign.rs" in p or "/manifest.rs" in p:
            return (["REQ-OPS-1", "REQ-OPS-2", "REQ-OPS-3", "REQ-LOAD-4", "REQ-ENG-4", "REQ-HUM-3",
                     "REQ-EDC-20"], "crate map: ledger chain/sign/anchors")
        return (["REQ-OPS-1", "REQ-OPS-2", "REQ-OPS-3", "REQ-LOAD-3", "REQ-LOAD-4", "REQ-VEEVA-9",
                 "REQ-VEEVA-10", "REQ-ENG-4"], "crate map: ledger")

    if "/crates/crucible-load/" in p:
        if "/broker/" in p:
            return (["REQ-LOAD-1", "REQ-VEEVA-8", "REQ-VEEVA-3", "REQ-ENG-4"], "crate map: broker")
        if p.endswith("edc_api.rs"):
            return (["REQ-EDC-7", "REQ-VEEVA-7", "REQ-VEEVA-8", "REQ-EDC-12", "REQ-EDC-13",
                     "REQ-LOAD-1"], "crate map: edc_api")
        if p.endswith("vault_objects.rs"):
            return (["REQ-EDC-9", "REQ-VEEVA-1", "REQ-VEEVA-3", "REQ-VEEVA-5", "REQ-VEEVA-7",
                     "REQ-VEEVA-8", "REQ-VEEVA-9", "REQ-VEEVA-10"], "crate map: vault_objects")
        if "/gate5/" in p:
            return (["REQ-LOAD-1", "REQ-LOAD-2", "REQ-LOAD-3", "REQ-LOAD-4", "REQ-VEEVA-1",
                     "REQ-VEEVA-2", "REQ-VEEVA-7", "REQ-VEEVA-8", "REQ-VEEVA-10"], "crate map: gate5")
        if "/gate55/" in p:
            return (["REQ-LOAD-4", "REQ-VEEVA-7", "REQ-EDC-14", "REQ-EDC-20", "REQ-REC-1"],
                    "crate map: gate55")
        if "/ledger/" in p:
            return (["REQ-LOAD-4", "REQ-LOAD-3", "REQ-VEEVA-9", "REQ-OPS-1"], "crate map: ledger")
        if p.endswith("/edc.rs"):
            return (["REQ-EDC-6", "REQ-EDC-7", "REQ-EDC-8", "REQ-EDC-9", "REQ-LOAD-1", "REQ-LOAD-2"],
                    "crate map: edc sinks")
        if p.endswith("/internal.rs"):
            return (["REQ-EDC-8"], "crate map: internal sink")
        if p.endswith("/sinks.rs"):
            return (["REQ-EDC-6", "REQ-EDC-7", "REQ-EDC-8", "REQ-EDC-9", "REQ-VEEVA-5"],
                    "crate map: sinks")
        if p.endswith("test_79_edc_design_contract.rs"):
            return (["REQ-EDC-2", "REQ-MAP-4", "REQ-EDC-1", "REQ-EDC-3", "REQ-VEEVA-6"],
                    "file map: EDC design contract")
        return (["REQ-LOAD-1", "REQ-LOAD-2", "REQ-LOAD-3", "REQ-EDC-5", "REQ-VEEVA-1"],
                "crate map: load library")

    if "/crates/crucible-pipeline/" in p:
        if "/src/extract/" in p:
            return (["REQ-IDX-1", "REQ-OPS-4", "REQ-OPS-5", "REQ-TRF-2", "REQ-EDC-19",
                     "REQ-EDC-20"], "crate map: extract")
        if "/src/gate2/" in p:
            if p.endswith("design_change.rs"):
                return (["REQ-EDC-2", "REQ-EDC-18", "REQ-HUM-3", "REQ-OPS-1", "REQ-EDC-13",
                         "REQ-EDC-17"], "crate map: design change")
            if p.endswith("design_sink.rs"):
                return (["REQ-EDC-2", "REQ-EDC-6", "REQ-EDC-7", "REQ-EDC-8", "REQ-EDC-9",
                         "REQ-EDC-18"], "crate map: design sink")
            if p.endswith("triage.rs"):
                return (["REQ-EDC-18", "REQ-EDC-2", "REQ-EDC-13", "REQ-TRF-5"],
                        "crate map: triage")
            if p.endswith("template.rs"):
                return (["REQ-PORT-6", "REQ-MAP-3", "REQ-EDC-2", "REQ-HUM-1"], "crate map: template")
            if p.endswith("propose.rs") or p.endswith("search.rs") or p.endswith("dryrun.rs"):
                return (["REQ-EDC-2", "REQ-EDC-18", "REQ-MAP-4", "REQ-TRF-1", "REQ-EDC-3"],
                        "crate map: design-change proposal")
            if p.endswith("build.rs"):
                return (["REQ-MAP-1", "REQ-MAP-2", "REQ-MAP-3", "REQ-MAP-4", "REQ-TRF-5",
                         "REQ-EDC-2", "REQ-EDC-18", "REQ-PORT-6"], "crate map: GATE 2 build")
            return (["REQ-MAP-1", "REQ-MAP-2", "REQ-MAP-3", "REQ-MAP-4", "REQ-HUM-1", "REQ-TRF-5",
                     "REQ-EDC-2", "REQ-EDC-18"], "crate map: GATE 2")
        if "/src/gate3/" in p:
            table = {
                "audit.rs": ["REQ-AUD-1", "REQ-AUD-2", "REQ-EDC-20", "REQ-REC-3"],
                "coverage.rs": ["REQ-IDX-1", "REQ-TRF-3", "REQ-EDC-20", "REQ-EDC-19"],
                "row_outcome.rs": ["REQ-EDC-19", "REQ-EDC-18", "REQ-EDC-13", "REQ-TRF-4"],
                "tranche.rs": ["REQ-TRF-2", "REQ-ENG-1", "REQ-TRF-4"],
                "transform.rs": ["REQ-TRF-1", "REQ-TRF-2", "REQ-TRF-3", "REQ-TRF-4", "REQ-TRF-5",
                                 "REQ-EDC-3", "REQ-EDC-18", "REQ-EDC-19"],
                "writer.rs": ["REQ-TRF-2", "REQ-TRF-3", "REQ-TRF-4", "REQ-EDC-1"],
            }
            return (table.get(p.rsplit("/", 1)[-1], ["REQ-TRF-1", "REQ-TRF-3", "REQ-AUD-1"]),
                    "crate map: GATE 3")
        if "/src/gate4/" in p:
            f = p.rsplit("/", 1)[-1]
            table = {
                "checks.rs": ["REQ-REC-1", "REQ-REC-2", "REQ-VEEVA-3", "REQ-VEEVA-4",
                              "REQ-VEEVA-10", "REQ-EDC-14"],
                "lineage.rs": ["REQ-TRF-3", "REQ-REC-3", "REQ-EDC-20", "REQ-EDC-18", "REQ-EDC-19"],
                "package.rs": ["REQ-EDC-6", "REQ-REC-1", "REQ-VEEVA-3", "REQ-LOAD-2"],
                "provenance.rs": ["REQ-EDC-6", "REQ-EDC-10", "REQ-EDC-11", "REQ-EDC-12",
                                  "REQ-EDC-13", "REQ-EDC-17", "REQ-ENG-4"],
                "readback.rs": ["REQ-REC-1", "REQ-EDC-14", "REQ-EDC-15", "REQ-VEEVA-7",
                                "REQ-EDC-20"],
                "report.rs": ["REQ-REC-1", "REQ-OPS-6", "REQ-ENG-1", "REQ-OPS-1"],
            }
            return (table.get(f, ["REQ-REC-1", "REQ-REC-2", "REQ-REC-3"]), "crate map: GATE 4")
        if "/src/source/" in p:
            if p.endswith("odm.rs"):
                return (["REQ-EDC-5", "REQ-EDC-10", "REQ-EDC-11", "REQ-EDC-12", "REQ-EDC-13"],
                        "crate map: source ODM")
            return (["REQ-EDC-5", "REQ-IDX-1", "REQ-IDX-2", "REQ-IDX-3", "REQ-TRF-1", "REQ-TRF-2",
                     "REQ-EDC-3", "REQ-OPS-5"], "crate map: source adapters")
        if "/src/transform/" in p:
            if p.endswith("rulepack.rs"):
                return (["REQ-TRF-5", "REQ-ENG-1", "REQ-MAP-3", "REQ-EDC-2"],
                        "crate map: rulepack")
            if p.endswith("regex_dialect.rs"):
                return (["REQ-TRF-1", "REQ-TRF-5", "REQ-ENG-1"], "crate map: regex dialect")
            return (["REQ-TRF-1", "REQ-TRF-2", "REQ-TRF-3", "REQ-TRF-4", "REQ-TRF-5", "REQ-EDC-3"],
                    "crate map: transform")
        if p.endswith("consistency.rs"):
            return (["REQ-AUD-1", "REQ-AUD-2", "REQ-EDC-20", "REQ-REC-1"], "crate map: consistency")
        if p.endswith("decisions.rs"):
            return (["REQ-HUM-1", "REQ-HUM-2", "REQ-HUM-3", "REQ-EDC-18"], "crate map: decisions")
        if "/materialize/" in p:
            return (["REQ-UI-2", "REQ-ENG-1", "REQ-TRF-3"], "crate map: materialize")
        if p.endswith("package.rs"):
            return (["REQ-EDC-6", "REQ-EDC-13", "REQ-LOAD-2", "REQ-VEEVA-3"], "crate map: package")
        if p.endswith("plan/view.rs"):
            return (["REQ-MAP-3", "REQ-HUM-1", "REQ-UI-1", "REQ-EDC-18"], "crate map: plan view")
        if p.endswith("scheduler.rs"):
            return (["REQ-TRF-2", "REQ-LOAD-1", "REQ-PORT-1", "REQ-PORT-9", "REQ-ENG-1"],
                    "crate map: scheduler")
        return (["REQ-ENG-1", "REQ-OPS-1", "REQ-EDC-1"], "crate map: pipeline")

    if "/crates/xtask/" in p:
        if "test_262_ui_audited_apart.rs" in p:
            return (["REQ-UI-2", "REQ-ENG-5", "REQ-ENG-4"], "file map: UI audited apart")
        if "test_118_delivery_package.rs" in p or "bundle.rs" in p or "test_bundle.rs" in p:
            return (["REQ-OPS-7", "REQ-OPS-6", "REQ-ENG-5"], "file map: delivery package/bundle")
        return (["REQ-OPS-6", "REQ-OPS-7", "REQ-ENG-5"], "crate map: xtask")

    if "/ui/" in p:
        return (["REQ-UI-1", "REQ-UI-2", "REQ-PORT-3", "REQ-HUM-1", "REQ-HUM-2", "REQ-HUM-3",
                 "REQ-OPS-1", "REQ-OPS-2"], "crate map: interface core")

    return (["REQ-ENG-1", "REQ-ENG-5"], "fallback")


PYTEST_MAP = {
    "test_core.py": ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-ENG-1", "REQ-ENG-5"],
    "test_v_vault.py": ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4", "REQ-DATA-5",
                        "REQ-DATA-6", "REQ-EDC-1", "REQ-EDC-2", "REQ-EDC-3", "REQ-EDC-4",
                        "REQ-EDC-6", "REQ-EDC-14", "REQ-EDC-15", "REQ-VEEVA-5", "REQ-VEEVA-7"],
    "test_a_control.py": ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4", "REQ-DATA-5",
                          "REQ-DATA-6", "REQ-EDC-2", "REQ-EDC-5", "REQ-EDC-6", "REQ-EDC-10",
                          "REQ-EDC-11", "REQ-EDC-12", "REQ-EDC-13", "REQ-EDC-18", "REQ-EDC-19",
                          "REQ-EDC-20", "REQ-MAP-4", "REQ-REC-3"],
    "test_b_poor.py": ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4", "REQ-DATA-5",
                       "REQ-EDC-2", "REQ-EDC-3", "REQ-EDC-4", "REQ-EDC-5", "REQ-EDC-11",
                       "REQ-EDC-12", "REQ-EDC-13", "REQ-EDC-18", "REQ-EDC-19", "REQ-TRF-4",
                       "REQ-TRF-5", "REQ-LOAD-3"],
    "test_c_massive.py": ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4", "REQ-DATA-5",
                          "REQ-DATA-6", "REQ-EDC-1", "REQ-EDC-2", "REQ-EDC-3", "REQ-EDC-4",
                          "REQ-EDC-5", "REQ-EDC-6", "REQ-EDC-10", "REQ-EDC-11", "REQ-EDC-13",
                          "REQ-EDC-14", "REQ-EDC-20", "REQ-TRF-2", "REQ-LOAD-1", "REQ-PORT-1",
                          "REQ-PORT-8", "REQ-ENG-1"],
    "test_n_nhanes.py": ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4", "REQ-DATA-5",
                         "REQ-DATA-6", "REQ-EDC-2", "REQ-EDC-3", "REQ-EDC-4", "REQ-EDC-5",
                         "REQ-EDC-13", "REQ-EDC-18", "REQ-EDC-19", "REQ-EDC-20", "REQ-MAP-4",
                         "REQ-TRF-4"],
    "test_design_change.py": ["REQ-EDC-2", "REQ-EDC-18", "REQ-EDC-19", "REQ-EDC-6", "REQ-OPS-1"],
    "test_provenance.py": ["REQ-EDC-6", "REQ-EDC-13", "REQ-EDC-17", "REQ-ENG-4"],
    "test_resident.py": ["REQ-DATA-6", "REQ-EDC-20", "REQ-PORT-1", "REQ-PORT-7"],
    "test_template_casts.py": ["REQ-MAP-4", "REQ-TRF-1", "REQ-EDC-2", "REQ-EDC-3"],
    "test_vaultsim.py": ["REQ-DATA-1", "REQ-DATA-4", "REQ-DATA-6", "REQ-EDC-1", "REQ-EDC-2",
                         "REQ-EDC-3", "REQ-EDC-4", "REQ-EDC-6", "REQ-EDC-7", "REQ-EDC-9",
                         "REQ-EDC-11", "REQ-EDC-12", "REQ-EDC-14", "REQ-EDC-15", "REQ-EDC-19",
                         "REQ-EDC-20", "REQ-VEEVA-1", "REQ-VEEVA-7", "REQ-VEEVA-9",
                         "REQ-VEEVA-10", "REQ-LOAD-1", "REQ-LOAD-3", "REQ-LOAD-4"],
    "test_r_rave.py": RAVE,
    "test_i_inform.py": RAVE,
    "test_vaultsim_http.py": ["REQ-EDC-7", "REQ-EDC-9", "REQ-VEEVA-7", "REQ-VEEVA-8",
                              "REQ-VEEVA-9", "REQ-LOAD-1", "REQ-LOAD-4"],
}


# ---------------------------------------------------------------------------
# Inventory scan
# ---------------------------------------------------------------------------

RUST_TEST_RE = re.compile(
    r"#\[\s*(?:[\w:]+::)?test(?:\([^\]]*\))?\s*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub\s+)?"
    r"(?:async\s+)?fn\s+([A-Za-z0-9_]+)"
)
PYTEST_RE = re.compile(r"(?m)^(\s*)def\s+(test_[A-Za-z0-9_]+)\s*\(")


def scan_rust() -> list[dict]:
    out: list[dict] = []
    for base in ("crates", "ui"):
        for p in sorted((ROOT / base).rglob("*.rs")):
            if "target" in p.parts:
                continue
            text = p.read_text(encoding="utf-8", errors="replace")
            for m in RUST_TEST_RE.finditer(text):
                line = text[:m.start()].count("\n") + 1
                rel = p.relative_to(ROOT).as_posix()
                out.append({"kind": "cargo", "path": rel, "line": line, "name": m.group(1)})
    out.sort(key=lambda t: (t["path"], t["line"], t["name"]))
    return out


def scan_pytest() -> list[dict]:
    out: list[dict] = []
    for p in sorted((ROOT / "testdata" / "tests").glob("test_*.py")):
        text = p.read_text(encoding="utf-8", errors="replace")
        for m in PYTEST_RE.finditer(text):
            line = text[:m.start()].count("\n") + 1
            out.append({"kind": "pytest", "path": p.relative_to(ROOT).as_posix(), "line": line,
                        "name": m.group(2)})
    out.sort(key=lambda t: (t["path"], t["line"], t["name"]))
    return out


def map_tests(reqs: list[dict]) -> tuple[list[dict], dict[int, list[str]]]:
    valid = {r["id"] for r in reqs}
    by_testno: dict[int, list[str]] = defaultdict(list)
    for r in reqs:
        for n in r["docs15_tests"]:
            by_testno[n].append(r["id"])
    by_testno = {n: sorted(set(ids)) for n, ids in by_testno.items()}

    tests = scan_rust() + scan_pytest()
    for t in tests:
        if t["kind"] == "cargo":
            reqids, basis = rust_file_requirements(t["path"])
            reqids = list(reqids)
            numbered = []
            for candidate in (Path(t["path"]).name, t["name"]):
                m = re.match(r"^test_(\d+)_", candidate)
                if m:
                    n = int(m.group(1))
                    if n in by_testno:
                        numbered.append(n)
                        reqids = list(set(reqids) | set(by_testno[n]))
            if numbered:
                t["numbered_test"] = ",".join(str(n) for n in sorted(set(numbered)))
                basis = f"{basis}; docs/15 numbered test " + ",".join(str(n) for n in sorted(set(numbered)))
            else:
                t["numbered_test"] = ""
            t["requirements"] = sorted({r for r in reqids if r in valid})
            t["mapping_basis"] = basis
        else:
            fname = Path(t["path"]).name
            reqids = PYTEST_MAP.get(fname, ["REQ-DATA-1", "REQ-DATA-2", "REQ-DATA-3", "REQ-DATA-4"])
            t["requirements"] = sorted({r for r in reqids if r in valid})
            t["numbered_test"] = ""
            t["mapping_basis"] = f"pytest file map: {fname}"
        t["docs15_test_numbers"] = sorted({n for n in t["requirements"] for r in reqs
                                           if r["id"] in t["requirements"] for n in r["docs15_tests"]})
        t["execution_status"] = STATUS
    missing = [t for t in tests if not t["requirements"]]
    if missing:
        sample = [(t["kind"], t["path"], t["name"]) for t in missing[:10]]
        raise SystemExit(f"{len(missing)} tests have no requirement mapping, e.g. {sample}")
    bad = sorted({r for t in tests for r in t["requirements"]} - valid)
    if bad:
        raise SystemExit(f"unknown requirement IDs in mapping: {bad}")
    return tests, dict(sorted(by_testno.items()))


def evidence_for(rid: str) -> str:
    area = rid.split("-")[1]
    if rid == "REQ-OPS-6":
        return "IQ/OQ/PQ protocols, iq_verify.ps1 and this matrix; signed run evidence to be archived"
    if rid == "REQ-OPS-7":
        return "W8 WiX MSI source + delivery package checks (test 118, xtask/bundle tests); to be executed"
    if area == "DATA":
        return "testdata/<set>/{EXPECTED,MANIFEST}.json + pytest OQ log + PQ_PROTOCOL.md record; to be executed"
    if rid in ("REQ-EDC-5", "REQ-EDC-16"):
        return "R_rave/I_inform packages and CITATIONS.json (unverified); profile reader tests/review; to be executed"
    if rid in ("REQ-EDC-7", "REQ-EDC-9"):
        return "vaultsim HTTP double tests + load library tests + OQ log; to be executed"
    if rid == "REQ-OPS-1":
        return "close/cutover/final_status tests + OQ log + close evidence; to be executed"
    return "OQ test log per TEST_INVENTORY.csv (evidence/OQ/<run>/<REQ-ID>.log); to be executed"


def build() -> dict:
    reqs = load_requirements()
    tests, by_testno = map_tests(reqs)
    cargo = [t for t in tests if t["kind"] == "cargo"]
    pytest_ = [t for t in tests if t["kind"] == "pytest"]
    by_req_cargo: dict[str, list[dict]] = defaultdict(list)
    by_req_pytest: dict[str, list[dict]] = defaultdict(list)
    for t in cargo:
        for rid in t["requirements"]:
            by_req_cargo[rid].append(t)
    for t in pytest_:
        for rid in t["requirements"]:
            by_req_pytest[rid].append(t)

    # --- TEST_INVENTORY.csv --------------------------------------------------
    inv_path = HERE / "TEST_INVENTORY.csv"
    with open(inv_path, "w", encoding="utf-8", newline="") as fh:
        w = csv.writer(fh, lineterminator="\n")
        w.writerow(["kind", "path", "line", "name", "numbered_test", "docs15_test_numbers",
                    "requirement_ids", "mapping_basis", "execution_status"])
        for t in tests:
            w.writerow([t["kind"], t["path"], t["line"], t["name"], t["numbered_test"],
                        ";".join(str(n) for n in t["docs15_test_numbers"]),
                        ";".join(t["requirements"]), t["mapping_basis"], t["execution_status"]])

    # --- TRACEABILITY_MATRIX.csv / .md --------------------------------------
    def sample(ts: list[dict], n: int = 4) -> str:
        names = [f"{Path(t['path']).name}::{t['name']}" for t in ts[:n]]
        return "; ".join(names) + (f"; … (+{len(ts) - n} more)" if len(ts) > n else "")

    rows = []
    for r in reqs:
        cr = by_req_cargo.get(r["id"], [])
        py = by_req_pytest.get(r["id"], [])
        no_test = not r["docs15_tests"] and not cr and not py
        status = "to be executed"
        if no_test:
            status = "no dedicated test — documentation review; to be executed"
        rows.append({
            "req_id": r["id"],
            "urs": r["urs"],
            "fs": r["fs"],
            "docs15_tests": ";".join(str(n) for n in r["docs15_tests"]),
            "cargo_test_count": len(cr),
            "cargo_tests_sample": sample(cr),
            "pytest_test_count": len(py),
            "pytest_tests_sample": sample(py),
            "evidence": evidence_for(r["id"]),
            "execution_status": status,
        })
    csv_path = HERE / "TRACEABILITY_MATRIX.csv"
    fields = ["req_id", "urs", "fs", "docs15_tests", "cargo_test_count", "cargo_tests_sample",
              "pytest_test_count", "pytest_tests_sample", "evidence", "execution_status"]
    with open(csv_path, "w", encoding="utf-8", newline="") as fh:
        w = csv.DictWriter(fh, fieldnames=fields, lineterminator="\n")
        w.writeheader()
        for row in rows:
            w.writerow(row)

    md = []
    md.append("# Traceability matrix — requirement → test → evidence (W11)\n")
    md.append("> Generated by `build_test_inventory.py` (mapping version `" + MAPPING_VERSION + "`) from "
              "`docs/16-vision-traceability.md` §7–§9 and a static scan of the sources. "
              "**Every execution status is `to be executed`**: no formal OQ or PQ run is recorded here "
              "and no result is invented. The per-test table is `TEST_INVENTORY.csv`; the protocol is "
              "`OQ_PROTOCOL.md`; IQ and PQ are `IQ_PROTOCOL.md` and `PQ_PROTOCOL.md`.\n")
    md.append(f"Static inventory: **{len(cargo)} cargo tests** (crates + ui workspace) and "
              f"**{len(pytest_)} pytest tests** (testdata/tests); **{len(reqs)} requirements** in "
              f"docs/16 §7–§9; **{sum(1 for t in tests if not t['requirements'])}** tests without a "
              f"requirement (must be 0). Static scan counts are not a test run: the last recorded run "
              f"figures are in `VALIDATION_PACKAGE.md` §1, and the formal OQ run on the freed build "
              f"slot is to be executed.\n")
    md.append("| Requirement | URS (summary) | FS | docs/15 tests | cargo tests | pytest tests | "
              "Evidence to produce | Status |")
    md.append("| --- | --- | --- | --- | --- | --- | --- | --- |")
    for row in rows:
        urs = row["urs"].replace("|", "\\|")
        fs = row["fs"].replace("|", "\\|")
        ev = row["evidence"].replace("|", "\\|")
        cargo_cell = f"{row['cargo_test_count']} — {row['cargo_tests_sample']}" if row["cargo_test_count"] else "0"
        py_cell = f"{row['pytest_test_count']} — {row['pytest_tests_sample']}" if row["pytest_test_count"] else "0"
        cargo_cell = cargo_cell.replace("|", "\\|")
        py_cell = py_cell.replace("|", "\\|")
        md.append(f"| `{row['req_id']}` | {urs} | {fs} | {row['docs15_tests'].replace(';', ', ') or '—'} | "
                  f"{cargo_cell} | {py_cell} | {ev} | {row['execution_status']} |")
    md.append("\n## Docs/15 numbered tests → requirement IDs\n")
    md.append("Derived from the Tests column of `docs/16` §7–§9. Test numbers that no requirement row "
              "cites are omitted; a mapped file/test that names `test_<N>_` inherits these IDs in "
              "`TEST_INVENTORY.csv`.\n")
    md.append("| docs/15 test | Requirement IDs |")
    md.append("| --- | --- |")
    for n, ids in sorted(by_testno.items()):
        md.append(f"| {n} | " + ", ".join(f"`{i}`" for i in ids) + " |")
    (HERE / "TRACEABILITY_MATRIX.md").write_text("\n".join(md) + "\n", encoding="utf-8", newline="\n")

    summary = {
        "mapping_version": MAPPING_VERSION,
        "execution_status": STATUS,
        "requirements": len(reqs),
        "cargo_tests": len(cargo),
        "pytest_tests": len(pytest_),
        "tests_without_requirement": 0,
        "cargo_by_area": dict(sorted(Counter(t["path"].split("/")[1] if t["path"].startswith("crates/")
                                             else t["path"].split("/")[0] for t in cargo).items())),
        "cargo_by_numbered_test_file": sum(1 for t in cargo if t["numbered_test"]),
        "pytest_by_file": dict(sorted(Counter(Path(t["path"]).name for t in pytest_).items())),
        "requirements_with_cargo_tests": sum(1 for r in reqs if by_req_cargo.get(r["id"])),
        "requirements_with_pytest_tests": sum(1 for r in reqs if by_req_pytest.get(r["id"])),
        "requirements_without_any_mapped_test": [r["id"] for r in reqs
                                                if not by_req_cargo.get(r["id"]) and not by_req_pytest.get(r["id"])],
        "numbered_tests_mapped": len(by_testno),
    }
    (HERE / "INVENTORY_SUMMARY.json").write_text(json.dumps(summary, indent=2) + "\n",
                                                 encoding="utf-8", newline="\n")
    return summary


if __name__ == "__main__":
    print(json.dumps(build(), indent=2))
