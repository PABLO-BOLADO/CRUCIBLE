"""B_poor against docs/25 §4 and §8 (H-249, H-250, H-251, H-253), plus the vaultsim behaviour its expected
outcomes rely on."""

import json
import shutil
import sqlite3

import pytest

from crucible_testdata.manifest import build_manifest, compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT

CATALOGUE = {  # docs/25 §4.1, main package (BP-21 is "all such cells of site 003": checked apart)
    "BP-03": 4, "BP-04": 8, "BP-05": 2, "BP-06": 6, "BP-07": 2, "BP-08": 3, "BP-09": 2, "BP-10": 4, "BP-11": 1,
    "BP-12": 5, "BP-13": 3, "BP-14": 2, "BP-15": 14, "BP-16": 2, "BP-17": 14, "BP-18": 2, "BP-19": 2, "BP-20": 5,
    "BP-22": 5, "BP-23": 4, "BP-24": 28, "BP-25": 5, "BP-26": 6, "BP-27": 50, "BP-28": 13, "BP-29": 7,
    "BP-30": 2, "BP-31": 2, "BP-34": 6, "BP-35": 3, "BP-38": 1, "BP-39": 1, "BP-40": 1, "BP-41": 1,
}
T5_BY_DEFECT = {"BP-03": 4, "BP-05": 2, "BP-06": 6, "BP-07": 2, "BP-08": 3, "BP-09": 2, "BP-10": 4, "BP-12": 5,
                "BP-13": 3, "BP-14": 2, "BP-16": 2, "BP-18": 2, "BP-19": 2, "BP-22": 2, "BP-23": 4}
MANUAL = 45
# generic_odm closed-list columns without a seeded defect: RECORDID in 7 CRF datasets + ACCSNUM in LB (TECHNICAL)
TECH_EXTRA = 8


def _load(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


@pytest.fixture(scope="session")
def bp_build(tmp_path_factory):
    from crucible_testdata.sets import b_poor

    out = tmp_path_factory.mktemp("bp")
    summary = b_poor.build(out)
    return out / "B_poor", summary


@pytest.fixture(scope="session")
def bp_study(tmp_path_factory, v_vault_build):
    """The B_poor study objects after classification, with the ideal packages."""
    from crucible_testdata.sets import b_poor
    from crucible_testdata.sets.b_poor.design_changes import build_changes
    from crucible_testdata.sets.b_poor.outcomes import classify, ideal_packages
    from crucible_testdata.sets.b_poor.source import write_package
    from crucible_testdata.provenance import Provenance

    vroot = v_vault_build[0]
    S = b_poor.make_study(b_poor.read_sites(vroot))
    src = tmp_path_factory.mktemp("bpsrc")
    write_package(S["st"], S["hist"], S["threads"], S["attrs"], src)
    classify(S["st"], S["inj"].instances)
    S["pk"] = ideal_packages(S["st"], S["threads"], S["attrs"], Provenance(src))
    S["changes"] = build_changes(S["st"])
    return S


# --------------------------------------------------------------------------------------------
# the set
# --------------------------------------------------------------------------------------------
def test_counts_and_catalogue(bp_build):
    root, summary = bp_build
    assert summary["manual_review_count"] == MANUAL
    exp = _load(root / "EXPECTED.json")
    d = _load(root / "defects.json")
    counts = d["counts"]
    for bp, n in CATALOGUE.items():
        assert counts.get(bp) == n, bp
    assert counts["BP-21"] > 0
    assert len(d["instances"]) == sum(counts.values())
    assert exp["source"]["subjects"] == 50 and exp["source"]["scheduled_events"] == 550
    assert exp["source"]["events_occurred"] == 530 and exp["source"]["events_dno"] == 20
    assert exp["source"]["base_rows"] == {"DM": 50, "SV": 530, "VS": 530, "LB": 9540, "LBLOC": 120, "AE": 150,
                                          "CM": 200, "SC": 50}
    assert exp["source"]["queries"]["threads"] == 120
    assert exp["queries"]["carried"] == 107 and exp["queries"]["not_transferable"] == 13
    assert exp["audit_archive"]["gaps"] == 7
    assert exp["gate1"]["duplicate_rows"] == 2


def test_bp21_covers_site_003_vs(bp_study):
    st = bp_study["st"]
    from crucible_testdata.sets.b_poor.study import CASCADE_SUBJECT

    rows = [r for r in st.rows["VS"] if r.site == "003" and r.subject != CASCADE_SUBJECT]
    assert rows and all("BP-21" in r.defects for r in rows)
    assert not any("BP-21" in r.defects for r in st.rows["VS"] if r.site != "003")


def test_one_defect_per_row(bp_study):
    # BP-21 (site-wide), BP-24 (labels), BP-11 cascade marker and BP-34 rule notes may share a row only with
    # nothing else that changes its profile; every other defect sits on its own row
    exclusive = set(CATALOGUE) - {"BP-21", "BP-24", "BP-11", "BP-12", "BP-34", "BP-27", "BP-31"}
    for rows in bp_study["st"].rows.values():
        for r in rows:
            own = [d for d in r.defects if d in exclusive]
            assert len(own) <= 1, (r, r.defects)


def test_manual_review_and_profiles(bp_build):
    root, _ = bp_build
    exp = _load(root / "EXPECTED.json")
    assert exp["manual_review_count"] == MANUAL
    assert exp["manual_review"]["by_defect"] == T5_BY_DEFECT
    for p in exp["pairs"]:
        assert sum(p["profile"].values()) + p["inherited"]["PARENT_QUARANTINED"] == p["rows"]
        assert sum(p["final_row_status"].values()) == p["rows"]
        assert p["final_row_status"]["HELD"] == 0 and p["final_row_status"]["DEST_REJECTED"] == 0
    assert exp["cascades"]["BP-10"]["children_following_placement"] == {"LB": 72, "VS": 4}
    assert exp["cascades"]["BP-10"]["rows_loaded"] == 80
    assert "BP-10" not in exp["exclusion_register"]["by_defect"]


def test_source_outcomes_h249_h250(bp_build):
    """docs/25 §4.1 'Source outcomes in the main package'."""
    root, _ = bp_build
    exp = _load(root / "EXPECTED.json")
    so = exp["source_outcomes"]
    assert {k: so["totals"][k] for k in ("NO_INFORMATION", "NEW_ITEM", "SPONSOR_DECLINED")} == \
        {"NO_INFORMATION": 3 + TECH_EXTRA, "NEW_ITEM": 4, "SPONSOR_DECLINED": 0}
    assert not any(c["outcome"] == "SPONSOR_DECLINED" for c in so["columns"]), \
        "H-265: no source column is declined in the main set"
    assert sum(so["totals"].values()) == so["item_columns"]
    cols = {(c["dataset"], c["column"]): (c["outcome"], c["triage"]) for c in so["columns"]
            if c.get("defect") or c["outcome"] != "NO_INFORMATION"}
    tech = {(c["dataset"], c["column"]) for c in so["columns"] if c.get("triage") == "TECHNICAL" and not c["defect"]}
    assert tech == {(ds, "RECORDID") for ds in ("DM", "SV", "SC", "VS", "LBLOC", "AE", "CM")} | {("LB", "ACCSNUM")}
    assert cols == {("CM", "CMDOSTXT"): ("NO_INFORMATION", "EMPTY"), ("AE", "AESERDEC"): ("NO_INFORMATION", "REDUNDANT"),
                    ("VS", "LSTCHGDT"): ("NO_INFORMATION", "TECHNICAL"), ("DM", "ETHOTH"): ("NEW_ITEM", "CLINICAL"),
                    ("AE", "AECONTRT"): ("NEW_ITEM", "CLINICAL"), ("SC", "SCEDU"): ("NEW_ITEM", "CLINICAL"),
                    ("SC", "SCHAND"): ("NEW_ITEM", "CLINICAL")}
    ethoth = next(c for c in so["columns"] if (c["dataset"], c["column"]) == ("DM", "ETHOTH"))
    assert ethoth["design_change"] == "DC-B_poor-04" and ethoth["form"] == "DMSUPP"
    assert ethoth["raw_exact"] is True and ethoth["non_empty_cells"] == 6
    rows = so["rows"]
    assert rows["assign_unscheduled"] == 82 and rows["NO_INFORMATION"] == 2
    assert rows["quarantined_at_signoff2"] == 0 and rows["skip_not_no_information"] == 0
    assert rows["SPONSOR_DECLINED"] == 0
    assert exp["load_holds"]["DEST_COLLISION"]["rows"] == 0
    assert so["codelist_values"][0]["code"] == "MMOL_L" and so["codelist_values"][0]["cells"] == 3
    assert "loss_register" not in exp and "mode_alone" not in exp
    reg = exp["exclusion_register"]
    assert reg["by_reason"] == {"INTENTIONAL_DROP": 3 + TECH_EXTRA, "DUPLICATE_ROW": 2, "SPONSOR_DECLINED": 0,
                                "QUERY_NOT_TRANSFERABLE": 13, "ORPHAN_REFERENCE": 2}
    assert reg["entries"] == 31
    assert not any(e["category"] == "data_item" and e["outcome"] == "ARCHIVED_ONLY" for e in reg["list"]), \
        "H-265: no source column stays only in the archive"
    dec = _load(root / "decisions.json")
    assert all(d["action"] != "SKIP" or d["source_outcome"] == "NO_INFORMATION" for d in dec["row_decisions"])
    assert {d["defect"] for d in dec["load_holds"]} == {"BP-31", "BP-32"}
    # H-265: the main set declines no column: no SPN-01, no SPONSOR_DECLINED column decision
    assert not any(x["id"] == "SPN-01" or x.get("defect") == "BP-26" for x in dec["sponsor_decisions"])
    assert [x["id"] for x in dec["sponsor_decisions"] if x["id"].startswith("SPN-DC-")] == [
        "SPN-DC-01", "SPN-DC-02", "SPN-DC-03", "SPN-DC-04", "SPN-DC-05"]
    assert any(d["action"] == "LOAD_SUPPLEMENTAL" for d in dec["row_decisions"])
    assert sum(1 for d in dec["row_decisions"] if d["action"] == "LOAD_SUPPLEMENTAL") == 462
    assert not any(x["action"] == "SPONSOR_DECLINED" for x in dec["column_decisions"])
    eth = next(x for x in dec["column_decisions"] if x.get("column") == "ETHOTH")
    assert eth["action"] == "MAP" and eth["target"]["form"] == "DMSUPP" and eth["design_change"] == "DC-B_poor-04"


def test_design_changes(bp_build, tmp_path, vault_copy):
    """DC-B_poor-01..05 apply in order (1 -> 6); DC-B_poor-04/05 add the supplemental forms (H-265, H-266)."""
    from vaultsim.design_change import apply_design_change

    root, _ = bp_build
    exp = _load(root / "EXPECTED.json")
    files = sorted((root / "design_changes").glob("DC-B_poor-*.json"))
    assert [f.stem for f in files] == ["DC-B_poor-01", "DC-B_poor-02", "DC-B_poor-03", "DC-B_poor-04",
                                       "DC-B_poor-05"]
    for f in files:
        assert f.read_text(encoding="utf-8") == json.dumps(_load(f), sort_keys=True, ensure_ascii=False,
                                                           indent=2) + "\n"
        apply_design_change(vault_copy, _load(f))
    assert exp["final_casebook_version"] == "6"
    assert [d["applied"] for d in exp["design_changes"]] == [True, True, True, True, True]
    assert exp["design_changes"][0]["items"][0]["item"] == "AECONTRT"
    assert exp["design_changes"][0]["rejected_self_approval"] == 1
    assert exp["design_changes"][3]["kind"] == "new_form"
    assert exp["design_changes"][3]["new_forms"] == [{"form": "DMSUPP", "event_groups": ["SCR"]}]
    assert exp["design_changes"][3]["items"][0]["item"] == "ETHOTH"
    assert exp["design_changes"][4]["kind"] == "new_form"
    assert {f["form"] for f in exp["design_changes"][4]["new_forms"]} == {
        "SVSUPP", "VSSUPP", "LBSUPP", "AESUPP", "CMSUPP", "SCSUPP"}
    assert exp["design_gap"] == {"proposed_items": 4, "max_new_items_per_study": 10, "blocked": False,
                                 "codelist_extensions": 1}


def test_lineage_and_close(bp_build):
    """H-250 final state and H-251 closures."""
    root, _ = bp_build
    exp = _load(root / "EXPECTED.json")
    lin = exp["lineage"]
    assert lin["unexplained_ab"] == 0 and lin["unexplained_abv"] == 0
    assert sum(lin["a_cells_by_outcome"].values()) == lin["a_cells_total"]
    assert lin["rule_effect_values"] == exp["readback"]["RULE_EFFECT"]
    rb = exp["readback"]
    assert rb["READBACK_MISMATCH"] == 0 and rb["HELD"] == 0 and rb["DEST_REJECTED"] == 0
    r2 = exp["readback_after_run2"]
    assert r2["DEST_REJECTED"] == 9 and r2["HELD"] == exp["package"]["values_held_after_run2"]
    assert exp["load_holds"]["at_close"] == {"QUARANTINED": 0, "HELD": 0, "DEST_REJECTED": 0}
    alone = exp["modes"]["standalone"]
    assert alone["casebooks_written"] == 50 and alone["casebooks_unchanged"] == 18
    assert alone["preexisting_changed"] == ["001|XP301-001-9001", "001|XP301-001-9002"]


def test_run_oracle_alone(bp_build, vault_copy):
    from crucible_testdata.sets import b_poor

    root, _ = bp_build
    out = b_poor.run_oracle(vault_copy, resident=False)
    alone = _load(root / "EXPECTED.json")["modes"]["standalone"]
    assert out["readback"] == alone["readback"]
    assert out["final_casebook_version"] == alone["final_casebook_version"]
    assert out["casebooks_written"] == alone["casebooks_written"]


def test_variants(bp_build):
    root, _ = bp_build
    exp = _load(root / "EXPECTED.json")
    v = exp["variants"]
    assert v["no_date_policy"]["manual_review_count"] == 59
    assert v["no_label_lookup"]["manual_review_count"] == 73
    assert v["design_gap"]["proposed_items"] == 12 and v["design_gap"]["study_state"] == "BLOCKED"
    assert v["design_gap"]["reason_code"] == "DESIGN_GAP_TOO_LARGE"
    assert v["no_sponsor_signoff"]["signoff2"] == "REFUSED"
    vs_dec = _load(root / "variants" / "no_sponsor_signoff" / "decisions.json")
    assert any(x["id"] == "SPN-01" for x in vs_dec["sponsor_decisions"])
    assert not any(x["id"] == "SPN-DC-04" for x in vs_dec["sponsor_decisions"])
    declined = next(x for x in vs_dec["column_decisions"] if x.get("column") == "ETHOTH")
    assert declined["action"] == "SPONSOR_DECLINED" and declined["sponsor_signoff"] is None
    vs_tpl = _load(root / "variants" / "no_sponsor_signoff" / "template" / "b_poor_generic_odm.json")
    assert "DC-B_poor-04" not in vs_tpl["design_changes"]
    assert not any(e["target"]["form"] == "DMSUPP" for e in vs_tpl["entries"])
    assert v["truncated_rows"]["odm_records_without_xpt_row"] == 5
    assert v["mutate"]["incidents"] == 3
    assert v["delta"]["extract_diff"]["CHANGED"] == 12 and v["delta"]["extract_diff"]["REMOVED"] == 1
    # each variant is a patch: variant.json hashes match the stored files, and nothing else is copied
    from crucible_testdata.determinism import sha256_file

    for name in v:
        doc = _load(root / "variants" / name / "variant.json")
        for e in doc["replaces"] + doc["adds"]:
            assert sha256_file(root / "variants" / name / e["path"]) == e["sha256"]
        for e in doc["replaces"]:
            assert sha256_file(root / e["path"]) == e["base_sha256"] != e["sha256"]
    tx = root / "variants" / "truncated_xpt" / "source" / "VS.xpt"
    assert tx.stat().st_size == (root / "source" / "VS.xpt").stat().st_size - 100


def test_raw_bytes_bp03(bp_build):
    root, _ = bp_build
    from crucible_testdata.sets.b_poor.source import xpt_layout

    path = root / "source" / "CM.xpt"
    data = path.read_bytes()
    start, reclen, cols = xpt_layout(path)
    off, ln = cols["CMTRT"]
    rows = [e["cells"][0]["xpt_row"] for e in _load(root / "defects.json")["instances"] if e["id"] == "BP-03"]
    assert len(rows) == 4
    for row in rows:
        at = start + (row - 1) * reclen + off
        cell = data[at:at + ln]
        assert b"\x96" in cell or b"\xe9" in cell
        with pytest.raises(UnicodeDecodeError):
            cell.decode("utf-8")


def test_inspect_db_has_defects(bp_build):
    root, _ = bp_build
    con = sqlite3.connect(root / "inspect.db")
    try:
        n = con.execute("SELECT COUNT(DISTINCT seq) FROM defects").fetchone()[0]
        lb = con.execute("SELECT COUNT(*) FROM LB").fetchone()[0]
    finally:
        con.close()
    assert n == len(_load(root / "defects.json")["instances"]) and lb == 9615


def test_subject_ids_disjoint(bp_study):
    """B_poor ids are XP301-<site>-8001 ... 8999 (docs/25 §2.7): not in C_massive's range (0001-7999) nor
    V_vault's 9001-9005, except the deliberate BP-31 collisions."""
    st = bp_study["st"]
    for _, subj in st.subjects:
        num = int(subj.split("-")[2])
        assert num in (9001, 9002) or 8000 < num < 9000


def test_determinism_and_committed(bp_build):
    root, _ = bp_build
    committed = TESTDATA_ROOT / "B_poor"
    if not (committed / "MANIFEST.json").exists():
        pytest.skip("B_poor not generated in testdata/")
    expected = load_manifest(committed)
    actual = build_manifest(root, "B_poor", expected["seed"], upstream=expected.get("upstream"))
    assert compare_manifests(expected, actual) == []


# --------------------------------------------------------------------------------------------
# vaultsim behaviour the expected outcomes rely on
# --------------------------------------------------------------------------------------------
def _run(tmp_path, vault_copy, design, name, events, forms, inject=None, rules=False):
    from vaultsim.loader import load_package
    from vaultsim.template import write_package

    p = tmp_path / name
    write_package(p, design, forms=forms, events=events or None)
    return load_package(vault_copy, p, rules=rules, inject=inject)


def _stored(db, subject):
    con = sqlite3.connect(db)
    try:
        return con.execute("SELECT COUNT(*) FROM item WHERE subject = ?", (subject,)).fetchone()[0]
    finally:
        con.close()


def _subject_events(pk, subj):
    return [e for e in pk["load1"]["events"] if e["subject"] == subj]


def test_partial_hierarchy_silently_orphaned(tmp_path, vault_copy, design, bp_study):
    """BP-10 (event WK06 not in the design) and BP-08 (event that did not occur), sent untreated, are
    dropped: only the Orphaned listing shows them; Failed_Skipped is empty and nothing is stored."""
    pk = bp_study["pk"]
    vs = pk["load1"]["forms"]["VS"][0]
    subj = vs["subject"]
    wk06 = dict(vs, event_group="WK06", event="WK06")
    dno = next(e for e in pk["load1"]["events"] if e["did_not_occur"] == "true")
    lb = dict(next(x for x in pk["load2"]["forms"]["LB"] if x["subject"] == dno["subject"]),
              event_group=dno["event"], event=dno["event"])
    events = _subject_events(pk, subj) + ([] if dno["subject"] == subj else _subject_events(pk, dno["subject"]))
    res = _run(tmp_path, vault_copy, design, "orph", events, {"VS": [wk06], "LB": [lb]})
    reasons = sorted((s, r) for s, _lvl, _k, r, _d in res.listings)
    assert reasons == [("Orphaned", "EVENT_DID_NOT_OCCUR"), ("Orphaned", "EVENT_NOT_FOUND")]
    assert _stored(vault_copy, subj) == 0


def test_bp32_failed_parent_only_own_item_groups(tmp_path, vault_copy, design, bp_study):
    """docs/25 says the 18 LB item groups are Failed-Parent; vaultsim lists only the VS form's own item
    group. The LB groups are held by CRUCIBLE's plan (PARENT_NOT_LOADED)."""
    from crucible_testdata.sets.b_poor.outcomes import rejected_form_key, run_loads

    pk = bp_study["pk"]
    work = tmp_path / "w"
    work.mkdir()
    db, results, _ = run_loads(vault_copy, work, design, pk, {"reject": [rejected_form_key()]},
                               changes=bp_study["changes"])
    listings = [x for res in results for x in res.listings
                if not (x[0] == "Failed_Skipped" and x[1] == "event" and x[3] == "ALREADY_EXISTS")]
    assert [(s, lvl) for s, lvl, *_ in listings] == [("Failed_Skipped", "form"), ("Failed-Parent", "item_group")]
    assert listings[1][2].startswith(rejected_form_key() + "|VS|")
    held = [h for h in pk["held_after_run2"].values() if h[1] == "PARENT_NOT_LOADED"]
    assert len({k.rsplit("|", 1)[0] for k, h in pk["held_after_run2"].items() if h[1] == "PARENT_NOT_LOADED"}) == 18
    assert results[2].listings == []  # the corrective child load 3 loads all 19
    assert held


def test_collision_already_exists(tmp_path, vault_copy, design, bp_study):
    vs = dict(bp_study["pk"]["load1"]["forms"]["VS"][0], subject="XP301-001-9001", site="001")
    res = _run(tmp_path, vault_copy, design, "col", [], {"VS": [vs]})
    assert res.listings[0][0] == "Failed_Skipped" and res.listings[0][3] == "ALREADY_EXISTS"


@pytest.mark.parametrize("change,detail", [
    ({"AETERM": "Head‐ache"}, "UNICODE_HYPHEN"),
    ({"VSORRES_TEMP__UNIT": "K"}, "UNIT_CODE_UNKNOWN"),
])
def test_untreated_values_rejected(tmp_path, vault_copy, design, bp_study, change, detail):
    """BP-04 without the rulepack rule and BP-22 without the decision: the target rejects the form."""
    pk = bp_study["pk"]
    form = "AE" if "AETERM" in change else "VS"
    row = dict(pk["load1"]["forms"][form][0], **change)
    row.pop("AECONTRT", None)  # added by DC-B_poor-01; this check runs on casebook version 1
    res = _run(tmp_path, vault_copy, design, "bad", _subject_events(pk, row["subject"]), {form: [row]})
    assert res.listings[0][3] == "VALUE_INVALID" and detail in res.listings[0][4]


def test_mutate_variant_readback(tmp_path, vault_copy, design, bp_study, bp_build):
    from crucible_testdata.sets.b_poor.outcomes import readback, run_loads

    root, _ = bp_build
    inject = _load(root / "variants" / "mutate" / "inject" / "mutate.json")
    pk = bp_study["pk"]
    work = tmp_path / "m"
    work.mkdir()
    db, results, _ = run_loads(vault_copy, work, design, pk, inject, changes=bp_study["changes"])
    rb = readback(db, pk, results)
    exp = _load(root / "EXPECTED.json")["variants"]["mutate"]
    assert rb["summary"] == exp["readback"]
    assert rb["summary"]["READBACK_MISMATCH"] == 2 + exp["readback_item_values"]["missing_not_reported"]
    assert not any(x[0] == "Orphaned"
                   or (x[3] not in ("REJECTED", "PARENT_FAILED")
                       and not (x[0] == "Failed_Skipped" and x[1] == "event" and x[3] == "ALREADY_EXISTS"))
                   for res in results for x in res.listings)


def test_main_readback_and_rules(bp_build):
    root, _ = bp_build
    exp = _load(root / "EXPECTED.json")
    rb = exp["readback"]
    assert rb["READBACK_MISMATCH"] == 0 and rb["system_queries"] == 3
    assert exp["rule_effects"]["R01"] == 3 and exp["rule_effects"]["R03_system_queries"] == 3
    reports = exp["readback_detail"]["vaultsim_reports"]
    assert exp["rule_effects"]["R02"] == sum(r["rule_effects"].get("R02", 0) for r in reports)  # loads 1 and 3
    assert exp["load_holds"]["PARENT_NOT_LOADED"]["lb_item_groups"] == 18
    assert exp["package"]["loads"] == 3
    assert exp["corrections_to_docs25"][0]["expected_here"]["Failed-Parent_item_groups"] == 1


def test_delta_edit_applies(tmp_path, vault_copy, design, bp_study, bp_build):
    """The delta variant's edit.json is a valid vaultsim edit on a value loaded by the main run."""
    from crucible_testdata.sets.b_poor.outcomes import rejected_form_key, run_loads
    from vaultsim.ops import edit_value

    root, _ = bp_build
    edit = _load(root / "variants" / "delta" / "edit.json")
    work = tmp_path / "d"
    work.mkdir()
    db, _, _ = run_loads(vault_copy, work, design, bp_study["pk"], {"reject": [rejected_form_key()]},
                         changes=bp_study["changes"])
    edit_value(db, edit["key"], edit["value"], unit=edit["unit"], user=edit["user"], reason=edit["reason"])
    shutil.rmtree(work / "load1")
