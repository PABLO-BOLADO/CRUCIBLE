"""Resident run (docs/25 §1 rule 2, §8.4; H-253): RESIDENT_EXPECTED.json and the harness on step 1."""

import json

import pytest

from crucible_testdata.paths import TESTDATA_ROOT

OUT = TESTDATA_ROOT / "RESIDENT_EXPECTED.json"


@pytest.mark.skipif(not OUT.exists(), reason="RESIDENT_EXPECTED.json not generated yet")
def test_resident_expected_consistent():
    r = json.loads(OUT.read_text(encoding="utf-8"))
    assert r["resident_base"]["casebooks"] == 20 and r["resident_base"]["casebook_version"] == "1"
    assert [s["set"] for s in r["steps"]] == ["A_control", "B_poor", "C_massive"]
    prev_total, prev_version = 20, 1
    loads = []
    for s in r["steps"]:
        cb = s["casebooks"]
        assert s["non_regression"] == "PASS"
        assert cb["before"] == prev_total and cb["total_after"] == cb["before"] + cb["written_new"]
        assert cb["unchanged"] + cb["written_existing"] + cb["touched_unchanged"] == cb["before"]
        v0, v1 = int(s["design"]["casebook_version_before"]), int(s["design"]["casebook_version_after"])
        assert v0 == prev_version and v1 == v0 + len(s["design"]["design_changes"])
        assert s["state_after"]["casebooks"] == cb["total_after"]
        loads += s["loads"]
        prev_total, prev_version = cb["total_after"], v1
    assert loads == list(range(1, len(loads) + 1))
    for s in r["steps"]:
        assert 1 <= s["loads_this_migration"] <= 7  # S11, per study migration
        assert s["state_after"]["loads_by_migration"][s["migration_id"]] == s["loads_this_migration"]
    assert r["steps"][0]["sites_added"] == [str(s) for s in range(701, 719)]
    assert r["steps"][-1]["design"]["casebook_version_after"] == r["steps"][-1]["state_after"]["casebook_version"]


@pytest.mark.skipif(not OUT.exists(), reason="RESIDENT_EXPECTED.json not generated yet")
def test_sets_state_the_resident_versions():
    """Each set's EXPECTED.json modes.resident agrees with RESIDENT_EXPECTED.json (one key naming, H-255)."""
    r = json.loads(OUT.read_text(encoding="utf-8"))
    for s in r["steps"]:
        exp = json.loads((TESTDATA_ROOT / s["set"] / "EXPECTED.json").read_text(encoding="utf-8"))
        assert "mode_alone" not in exp and "mode_alone" not in exp["modes"] and "loss_register" not in exp
        assert "standalone" in exp["modes"] and "exclusion_register" in exp
        res = exp["modes"]["resident"]
        assert res["step"] == s["step"]
        if "final_casebook_version" in res:
            assert res["base_casebook_version"] == s["design"]["casebook_version_before"]
            assert res["final_casebook_version"] == s["design"]["casebook_version_after"]
    c = r["steps"][2]
    assert c["set"] == "C_massive" and c["loads_this_migration"] == 4  # plan mode, as when alone


@pytest.mark.skipif(not (TESTDATA_ROOT / "A_control" / "source" / "package.json").exists(),
                    reason="A_control/source not built")
def test_harness_step_a(tmp_path):
    from crucible_testdata import resident

    r = resident.run(work=tmp_path, sets=("A_control",))
    s = r["steps"][0]
    exp = json.loads((TESTDATA_ROOT / "A_control" / "EXPECTED.json").read_text(encoding="utf-8"))
    assert s["design"]["casebook_version_after"] == exp["design_changes"]["final_casebook_version"]
    assert s["casebooks"]["unchanged"] == 20 and s["non_regression"] == "PASS"
    assert s["snapshot_root_after"] == exp["modes"]["standalone"]["snapshot_root_after"]
