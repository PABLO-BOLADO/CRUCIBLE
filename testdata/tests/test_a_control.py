"""A_control against docs/25 §3, §6 and §8.3 (H-253: migrated into the resident V_vault vault).

Most tests read the generated ``testdata/A_control`` folder; they are skipped when the regenerated-only
parts (``upstream/``, ``source/``) are absent (run ``python -m crucible_testdata A_control`` first).
``test_rebuild_is_identical`` rebuilds the whole set into a temporary folder (about 1.5 min).
"""

import csv
import hashlib
import json

import pytest

from crucible_testdata import design as D
from crucible_testdata.manifest import compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT
from crucible_testdata.writers.xpt import read_xpt

ROOT = TESTDATA_ROOT / "A_control"
SRC = ROOT / "source"
PILOT_ROWS = {"DM": 306, "SV": 3559, "VS": 29643, "LB": 59580, "AE": 1191, "CM": 7510, "EX": 591, "MH": 1818,
              "DS": 596, "QS": 121749}
MEDDRA_WHODRUG = {"AELLT", "AELLTCD", "AEDECOD", "AEPTCD", "AEHLT", "AEHLTCD", "AEHLGT", "AEHLGTCD", "AEBODSYS",
                  "AEBDSYCD", "AESOC", "AESOCCD", "MHLLT", "MHDECOD", "MHHLT", "MHHLGT", "MHBODSYS", "CMDECOD",
                  "CMCLAS"}

needs_build = pytest.mark.skipif(not (SRC / "odm.xml").exists() or not (ROOT / "upstream").exists(),
                                 reason="A_control not generated locally")


def _load(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


@pytest.fixture(scope="module")
def expected():
    return _load(ROOT / "EXPECTED.json")


def test_lock_file_is_pinned():
    lock = _load(ROOT / "UPSTREAM.lock.json")
    assert len(lock["commit"]) == 40
    names = sorted(f["dataset"] for f in lock["files"])
    assert names == sorted(PILOT_ROWS)
    for f in lock["files"]:
        assert lock["commit"] in f["url"] and len(f["sha256"]) == 64


@needs_build
def test_upstream_hashes_match_lock():
    lock = _load(ROOT / "UPSTREAM.lock.json")
    for f in lock["files"]:
        p = ROOT / "upstream" / f["url"].rsplit("/", 1)[1]
        assert hashlib.sha256(p.read_bytes()).hexdigest() == f["sha256"], p.name


def test_input_counts_match_docs(expected):
    assert expected["source"]["input_rows"] == PILOT_ROWS
    assert expected["source"]["input_total"] == 226543
    out = {k: v["rows"] for k, v in expected["source"]["datasets"].items()}
    for k, n in PILOT_ROWS.items():
        assert out[k] == (n if k != "VS" else out["VS"])
    assert out["VS"] < PILOT_ROWS["VS"]  # pivoted


def test_known_findings_only(expected):
    """§3.6: no finding other than A-F1..A-F10; no T5; read-back clean (§8.3)."""
    assert [f["id"] for f in expected["findings"]] == [f"A-F{i}" for i in range(1, 11)]
    assert expected["t5_cells"] == [] and expected["hierarchy_incomplete"] == []
    assert expected["manual_review_count"] == 0
    for p in expected["pairs"]:
        assert p["profile"]["T3"] == p["profile"]["T4"] == p["profile"]["T5"] == 0
        fin = p["final_row_status"]
        assert fin["LOADED_CREATED"] == p["rows"] and fin["ARCHIVED_ONLY"] == 0
    assert next(p for p in expected["pairs"] if p["source"] == "QS")["rows"] == 121749
    t2 = {p["source"]: p["profile"]["T2"] for p in expected["pairs"]}
    assert set(k for k, v in t2.items() if v) == {"VS", "LB"}  # unit conversion (A-F5), NO UNITS (A-F4)
    rb = expected["readback"]
    assert rb["READBACK_MISMATCH"] == 0 and rb["DEST_REJECTED"] == 0 and rb["HELD"] == 0
    assert rb["equal"] == expected["package"]["per_level"]["item_values"]
    load = expected["vaultsim_load"]
    assert load["listings"] == {}
    for task, st in load["task_type_status"].items():
        assert st["Failed"] == st["Orphaned"] == st["Failed-Parent"] == 0, task


def test_queries_and_exclusion_register(expected):
    assert expected["source"]["queries"]["threads"] == 400
    assert expected["queries"]["carried"] == 388 and expected["queries"]["not_transferable"] == 12
    assert expected["queries"]["orphaned"] == 0
    assert "loss_register" not in expected
    er = expected["exclusion_register"]
    assert er["sponsor_declined"] == [] and er["archived_only"] == 0
    items = {x["item"]: x for x in er["non_data_archived"]}
    assert set(items) == {"form_level_queries", "pre_migration_audit_trail", "original_signatures",
                          "query_authorship"}
    assert items["original_signatures"]["count"] == expected["source"]["odm"]["signatures"] == 306
    assert items["form_level_queries"]["count"] == 12
    dth = [x for x in er["no_information"] if x["source"] == {"dataset": "DM", "column": "DTHFL"}]
    assert expected["triage"]["DM.DTHFL"]["triage_class"] in ("REDUNDANT", "CLINICAL")
    if expected["triage"]["DM.DTHFL"]["triage_class"] == "REDUNDANT":
        assert dth and dth[0]["class"] == "REDUNDANT" and dth[0]["proof"]["counter_examples"] == 0
    for x in er["no_information"]:
        assert x["proof"]["kind"] == x["class"]
    assert expected["audit_archive"]["audit_records"] == expected["source"]["odm"]["audit_records"]
    assert expected["source"]["odm"]["updates"] == 3000


def test_design_change_and_outcomes(expected):
    """H-249: QS carried through new-form design change DC-A-01 (verification EXACT, casebook version 2)."""
    dc = expected["design_changes"]
    assert dc["verification"] == "EXACT" and dc["base_casebook_version"] == "1"
    ch = dc["changes"][0]
    assert ch["change_id"] == "DC-A-01" and ch["kind"] == "new_form" and ch["dataset"] == "QS"
    assert [i["item"] for i in ch["items"]] == ["QSCAT", "QSTESTCD", "QSORRES"]
    # QS.QSDAT equals the visit date on every row: REDUNDANT, never a new item (H-255)
    t = expected["triage"]["QS.QSDAT"]
    assert t["triage_class"] == "REDUNDANT" and t["counter_examples"] == 0 and t["rows_checked"] == 121749
    reg = {(x["source"]["dataset"], x["source"]["column"]): x for x in expected["exclusion_register"]["no_information"]}
    assert reg[("QS", "QSDAT")]["class"] == "REDUNDANT" and reg[("QS", "QSDAT")]["decision"] == "A-D01"
    # one closed TECHNICAL list (generic_odm profile, crucible_testdata.profiles)
    from crucible_testdata.profiles import TECHNICAL_LIST
    assert all(c in TECHNICAL_LIST for (_, c), x in reg.items() if x["class"] == "TECHNICAL")
    assert reg[("DM", "RECORDID")]["class"] == "TECHNICAL" and reg[("DM", "STUDYID")]["class"] == "REDUNDANT"
    assert all(i["decision"] == "APPROVED" and i["approver"] != i["proposer"] for i in ch["items"])
    assert "UNS" in ch["new_forms"][0]["event_groups"]
    n_items = sum(len(c["items"]) for c in dc["changes"])
    assert dc["final_casebook_version"] == str(1 + len(dc["changes"]))
    assert expected["design_gap"]["proposed_items"] == n_items <= 10
    change = _load(ROOT / "design_changes" / "DC-A-01.json")
    assert change["schema"] == "crucible.design_change.v1" and change["base_casebook_version"] == 1
    oc = expected["outcomes"]
    assert oc["columns"]["counts"]["NEW_ITEM"] == n_items and oc["columns"]["counts"]["SPONSOR_DECLINED"] == 0
    assert sum(oc["columns"]["counts"].values()) == oc["columns"]["total"] == len(oc["columns"]["list"])
    for ds, r in oc["rows"].items():
        assert r["LOADED"] == r["rows"] and r["unresolved"] == 0 and r["SPONSOR_DECLINED"] == 0, ds
    ln = expected["lineage"]
    assert ln["unexplained_ab"] == 0 and ln["unexplained_abv"] == 0
    assert sum(ln["a_cells_by_outcome"].values()) == ln["a_cells_total"]
    m = expected["modes"]
    assert "mode_alone" not in m
    assert m["standalone"]["casebooks_unchanged"] == m["standalone"]["casebooks_before"] == 20
    assert m["resident"]["step"] == 1 and m["resident"]["final_casebook_version"] == dc["final_casebook_version"]


def test_odm_last_transaction_equals_xpt(expected):
    assert expected["source"]["odm"]["last_transaction_differs_from_xpt"] == 0


def test_resident_vault_no_collision(expected):
    """H-253: no vault of its own; sites and subjects never collide with V_vault."""
    assert not (ROOT / "vault_a.db").exists()
    man = load_manifest(ROOT)
    assert not any("vault_a" in f["path"] for f in man["files"])
    with open(ROOT / "sites.csv", encoding="utf-8", newline="") as f:
        a_sites = {r["site"] for r in csv.DictReader(f)}
    with open(TESTDATA_ROOT / "V_vault" / "sites.csv", encoding="utf-8", newline="") as f:
        v_sites = {r["site"] for r in csv.DictReader(f)}
    assert a_sites == {str(s) for s in range(701, 719)} and not a_sites & v_sites
    rv = expected["resident_vault"]
    assert rv["site_collisions"] == rv["subject_collisions"] == 0 and rv["load_no"] == 1


@needs_build
def test_no_dictionary_columns_and_values_as_entered():
    pkg = _load(SRC / "package.json")
    for d in pkg["datasets"]:
        cols = {c["xpt"] for c in d["columns"]}
        assert not cols & MEDDRA_WHODRUG, d["name"]
        meta, rows = read_xpt(SRC / d["file"])
        assert set(meta["columns"]) == cols and len(rows) == d["rows"]
    meta, rows = read_xpt(SRC / "DM.xpt")
    race = {r[meta["columns"].index("RACE")] for r in rows}
    assert "BLACK OR AFRICAN AMERICAN" in race  # CT submission value, not a design code
    meta, rows = read_xpt(SRC / "MH.xpt")
    k = meta["columns"].index("MHSTDAT")
    assert any(r[k].startswith("UN ") for r in rows)  # partial dates as entered


@needs_build
def test_query_file_rules():
    with open(SRC / "queries.csv", encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f))
    threads = {}
    for r in rows:
        threads.setdefault(r["QUERYID"], []).append(r)
    assert len(threads) == 400
    assert sum(1 for t in threads.values() if t[0]["LEVEL"] == "FORM") == 12
    for t in threads.values():
        t.sort(key=lambda r: int(r["MSGSEQ"]))
        assert t[0]["STATUS"] == "OPEN" and 1 <= len(t) <= 4


def test_template_covers_design():
    tpl = _load(ROOT / "template" / "mapping_template.json")
    assert tpl["schema"] == "crucible.mapping_template.v1" and tpl["source_profile"] == "generic_odm"
    mapped = set()
    for e in tpl["items"]:
        tg = e["target"]
        for t in (tg if isinstance(tg, list) else [tg]):
            if "form" in t:
                mapped.add(f"{t['form']}.{t['item']}")
    for f in D.FORMS:
        for it in f[4]:
            if it.derived_by:
                continue
            name = f"{f[0]}.{it.name}"
            assert (name in mapped) != (name in tpl["not_mapped_design_items"]), name
    # every map_enum target of a codelist item is a design code
    for cm in tpl["codelist_maps"]:
        form, item = cm["item"].split(".")
        if form not in D.FORM_NAMES:  # added by a design change (H-249): checked against its codelist
            change = _load(ROOT / "design_changes" / f"{cm['design_change']}.json")
            codes = {e["code"] for x in change["items"] if x.get("new_codelist")
                     for e in x["new_codelist"]["entries"]}
            assert set(tpl["enums"][cm["table"]].values()) <= codes, cm
            continue
        it = D.item_def(form, item)
        targets = set(tpl["enums"][cm["table"]].values())
        allowed = {"true", "false"} if it.type == "checkbox" else set(D.codelist_codes(it.codelist))
        assert targets <= allowed, cm


def test_decisions_have_roles():
    dec = _load(ROOT / "decisions.json")
    assert {d["role"] for d in dec["decisions"]} <= {"Operator", "Supervisor", "Auditor", "Release"}
    assert dec["row_decisions"] == []
    for r in dec["design_change_reviews"]:
        assert r["proposed_by"] == "Operator" and r["approved_by"] == "Supervisor" and r["external_signoff_ref"]


@needs_build
def test_manifest_matches_files():
    from crucible_testdata.manifest import build_manifest

    man = load_manifest(ROOT)
    actual = build_manifest(ROOT, "A_control", man["seed"], upstream=man["upstream"], exclude=("upstream",))
    assert compare_manifests(man, actual) == []
    assert man["upstream"]["commit"] == _load(ROOT / "UPSTREAM.lock.json")["commit"]


@needs_build
def test_rebuild_is_identical(tmp_path):
    from crucible_testdata.manifest import build_manifest
    from crucible_testdata.sets import a_control

    man = load_manifest(ROOT)
    a_control.build(tmp_path)
    actual = build_manifest(tmp_path / "A_control", "A_control", man["seed"], upstream=man["upstream"])
    assert compare_manifests(man, actual) == []
