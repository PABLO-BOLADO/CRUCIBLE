"""V_vault against docs/25 §2 and §8.3."""

import copy
import json
import sqlite3

import pytest

from crucible_testdata import design as D
from crucible_testdata.determinism import jcs_sha256, sqlite_dump_sha256
from crucible_testdata.manifest import compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT


def _load(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def test_design_counts(v_vault_build, design):
    root, _ = v_vault_build
    cde = _load(root / "cde.json")
    assert cde["format"] == "crucible-cde-like"
    assert len(cde["event_groups"]) == 13 and sum(len(g["events"]) for g in cde["event_groups"]) == 13
    assert len(cde["forms"]) == 8 and design.item_count() == 75
    assert len(cde["codelists"]) == 29 and len(cde["unit_codelists"]) == 5 and len(cde["rules"]) == 6
    assert [g["name"] for g in cde["event_groups"] if g["repeating"]] == ["UNS"]
    sizes = {c["name"]: len(c["entries"]) for c in cde["codelists"]}
    assert sizes["LBTESTCD"] == 43 and sizes["CMDOSU"] == 20 and sizes["FREQ"] == 18 and sizes["ROUTE"] == 13
    assert sizes["LBUNIT"] == 11 and "MMOL_L" not in D.codelist_codes("LBUNIT")
    for c in cde["codelists"]:
        for e in c["entries"]:
            assert len(e["code"]) <= 12 and e["code"].replace("_", "").isalnum() and e["code"].upper() == e["code"]
    # every codelist is used by an item, or by the event level (DNOREASON)
    used = {i.codelist for f in design.forms for g in f.item_groups for i in g.items if i.codelist} | {"DNOREASON"}
    assert used == set(sizes)


def test_cde_has_no_floats_and_hash(v_vault_build):
    root, _ = v_vault_build
    cde = _load(root / "cde.json")
    exp = _load(root / "EXPECTED.json")
    assert exp["design_sha256"] == jcs_sha256(cde)  # raises on floats


def test_reader_is_strict(v_vault_build):
    from vaultsim.design import Design, DesignError

    cde = _load(v_vault_build[0] / "cde.json")
    bad = copy.deepcopy(cde)
    bad["forms"][0]["item_groups"][0]["items"][0]["format"] = "x"
    with pytest.raises(DesignError):
        Design.from_dict(bad)
    bad = copy.deepcopy(cde)
    bad["extra"] = 1
    with pytest.raises(DesignError):
        Design.from_dict(bad)


def test_sds_and_sites(v_vault_build):
    root, _ = v_vault_build
    for name in ("Study", "Schedule", "Forms", "ItemGroups", "Items", "Codelists", "UnitCodelists", "Rules"):
        assert (root / "sds" / f"{name}.csv").exists()
    items = (root / "sds" / "Items.csv").read_text(encoding="utf-8").splitlines()
    assert len(items) == 76
    sites = (root / "sites.csv").read_text(encoding="utf-8").splitlines()[1:]
    assert len(sites) == 48
    from collections import Counter

    assert Counter(s.split(",")[2] for s in sites) == {"USA": 16, "CAN": 4, "GBR": 6, "DEU": 8, "ESP": 8, "POL": 6}


def test_vault_casebooks(v_vault_build):
    root, _ = v_vault_build
    con = sqlite3.connect(root / "vault.db")
    q = lambda s, *a: con.execute(s, a).fetchall()  # noqa: E731
    assert q("SELECT COUNT(*) FROM subject")[0][0] == 20
    assert q("SELECT form, COUNT(*) FROM form GROUP BY form ORDER BY form") == [("DM", 20), ("LB", 40), ("VS", 40)]
    assert q("SELECT COUNT(*) FROM event")[0][0] == 40
    assert q("SELECT COUNT(*) FROM item_group WHERE form = 'LB'")[0][0] == 720
    subs = [r[0] for r in q("SELECT subject FROM subject ORDER BY subject")]
    assert subs[0] == "XP301-001-9001" and subs[-1] == "XP301-004-9005"
    assert all(int(s[-4:]) >= 9001 for s in subs)
    # no migration provenance: entered by site users
    assert q("SELECT COUNT(*) FROM item WHERE written_by NOT IN ('site', 'rule:R02')")[0][0] == 0
    assert q("SELECT COUNT(*) FROM item WHERE source_system IS NOT NULL OR load_no IS NOT NULL")[0][0] == 0
    # attributes on SCR forms of 8 casebooks of sites 003-004, 2 LOCK
    rows = q("SELECT DISTINCT subject FROM attribute")
    assert len(rows) == 8 and all(r[0].split("-")[1] in ("003", "004") for r in rows)
    assert q("SELECT COUNT(DISTINCT subject) FROM attribute WHERE attribute = 'LOCK'")[0][0] == 2
    assert q("SELECT COUNT(*) FROM attribute WHERE event <> 'SCR'")[0][0] == 0
    # one open site query on VS.VSORRES_PULSE at BL of XP301-002-9003
    assert q("SELECT subject, event, item, status, origin FROM query") == [
        ("XP301-002-9003", "BL", "VSORRES_PULSE", "open", "site")]
    # AGE consistent with dates; BMI consistent with R02
    from vaultsim.rules import age_years, bmi
    import datetime as dt
    from decimal import Decimal

    for subj, in q("SELECT subject FROM subject"):
        v = dict(q("SELECT item, value FROM item WHERE subject = ? AND form = 'DM'", subj))
        assert int(v["AGE"]) == age_years(dt.date.fromisoformat(v["BRTHDAT"]), dt.date.fromisoformat(v["RFICDAT"]))
        vs = dict(q("SELECT item, value FROM item WHERE subject = ? AND form = 'VS' AND event = 'SCR'", subj))
        assert vs["VSORRES_BMI"] == str(bmi(Decimal(vs["VSORRES_WEIGHT"]), Decimal(vs["VSORRES_HEIGHT"])))
        assert int(vs["VSORRES_SYSBP"]) > int(vs["VSORRES_DIABP"])


def test_values_valid_for_design(v_vault_build, design):
    from vaultsim.values import check_value

    con = sqlite3.connect(v_vault_build[0] / "vault.db")
    for form, ig, item, value, unit in con.execute("SELECT form, item_group, item, value, unit FROM item"):
        it = design.form(form).item_group(ig).item(item)
        assert check_value(design, it, value, unit) is None, (form, item, value, unit)


def test_no_sds_variant(v_vault_build):
    root, _ = v_vault_build
    files = sorted(p.relative_to(root / "variants" / "no_sds").as_posix()
                   for p in (root / "variants" / "no_sds").rglob("*") if p.is_file())
    assert files == ["cde.json"]
    assert (root / "variants" / "no_sds" / "cde.json").read_bytes() == (root / "cde.json").read_bytes()


def test_expected_matches_vault(v_vault_build):
    root, _ = v_vault_build
    exp = _load(root / "EXPECTED.json")
    assert exp["vault"]["per_level"]["subjects"] == 20
    assert exp["vault"]["item_groups_by_name"]["LB"] == 720
    assert exp["vault"]["collision_subjects"] == ["XP301-001-9001", "XP301-001-9002"]
    man = _load(root / "MANIFEST.json")
    paths = [f["path"] for f in man["files"]]
    assert paths == sorted(paths, key=lambda p: p.encode()) and "MANIFEST.json" not in paths
    db = next(f for f in man["files"] if f["path"] == "vault.db")
    assert db["sha256_canonical_dump"] == sqlite_dump_sha256(root / "vault.db") and "sha256" not in db


def test_determinism_two_builds(v_vault_build, tmp_path):
    """Same seed -> byte-identical files (and identical canonical dumps)."""
    from crucible_testdata.sets import v_vault

    v_vault.build(tmp_path)
    a, b = v_vault_build[0], tmp_path / "V_vault"
    fa = sorted(p.relative_to(a).as_posix() for p in a.rglob("*") if p.is_file())
    fb = sorted(p.relative_to(b).as_posix() for p in b.rglob("*") if p.is_file())
    assert fa == fb
    for rel in fa:
        if rel.endswith(".db"):
            assert sqlite_dump_sha256(a / rel) == sqlite_dump_sha256(b / rel)
        else:
            assert (a / rel).read_bytes() == (b / rel).read_bytes(), rel


def test_committed_set_matches_generator(v_vault_build):
    """The committed testdata/V_vault equals what the generator produces now (= `verify`)."""
    committed = TESTDATA_ROOT / "V_vault"
    if not (committed / "MANIFEST.json").exists():
        pytest.skip("V_vault not generated in the repository")
    assert compare_manifests(load_manifest(committed), load_manifest(v_vault_build[0])) == []
