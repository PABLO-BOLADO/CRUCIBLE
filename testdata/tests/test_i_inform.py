"""I_inform: synthetic Oracle InForm-style export (W3, docs/25 §5C)."""

from __future__ import annotations

import csv
import json
import re
import xml.etree.ElementTree as ET

from crucible_testdata.manifest import build_manifest, compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT
from crucible_testdata.seeds import MASTER_SEEDS
from crucible_testdata.sets import i_inform

ROOT = TESTDATA_ROOT / "I_inform"
ODM = ROOT / "source" / "odm.xml"
NS = {"o": i_inform.ODM_NS}
UNVERIFIED = "unverified against a real export"


def _expected() -> dict:
    return json.loads((ROOT / "EXPECTED.json").read_text(encoding="utf-8"))


def _citations() -> dict:
    return json.loads((ROOT / "source" / "CITATIONS.json").read_text(encoding="utf-8"))


def _read_csv(path) -> list[dict]:
    with open(path, "r", encoding="utf-8", newline="") as fh:
        return list(csv.DictReader(fh))


def test_files_are_committed_and_manifest_matches():
    for rel in ("source/odm.xml", "source/CITATIONS.json", "source/package.json",
                "source/dictionary.csv", "source/codelists.csv",
                "source/data/DM.csv", "source/data/VS.csv", "source/data/AE.csv",
                "EXPECTED.json", "seed.json", "MANIFEST.json", "README"):
        assert (ROOT / rel).is_file(), rel
    man = load_manifest(ROOT)
    assert man["set"] == "I_inform"
    actual = build_manifest(ROOT, "I_inform", man["seed"])
    assert compare_manifests(man, actual) == []


def test_rebuild_is_identical(tmp_path):
    man = load_manifest(ROOT)
    i_inform.build(tmp_path)
    actual = build_manifest(tmp_path / "I_inform", "I_inform", man["seed"])
    assert compare_manifests(man, actual) == []


def test_seed_is_fixed():
    seed = json.loads((ROOT / "seed.json").read_text(encoding="utf-8"))
    assert seed["master_seed"] == MASTER_SEEDS["I_inform"]
    assert i_inform.SET_NAME == "I_inform"


def test_size_is_small_and_expected_counts_match_xml_and_csv():
    exp = _expected()
    src = exp["source"]
    assert src["subjects"] <= 60 and src["subjects"] == 10
    root = ET.parse(ODM).getroot()
    counts = {
        "subjects": len(root.findall(".//o:SubjectData", NS)),
        "study_events": len(root.findall(".//o:StudyEventData", NS)),
        "forms": len(root.findall(".//o:FormData", NS)),
        "item_groups": len(root.findall(".//o:ItemGroupData", NS)),
        "item_data": len(root.findall(".//o:ItemData", NS)),
        "audit_records": len(root.findall(".//o:AuditRecord", NS)),
    }
    assert counts == {k: v for k, v in src["xml_counts"].items() if k != "lines"}
    assert src["xml_counts"]["lines"] > 0
    assert counts["subjects"] == src["subjects"] == 10
    assert counts["forms"] == src["forms"]
    assert counts["item_data"] == src["item_values"]
    assert counts["audit_records"] == counts["item_data"]
    assert src["subjects_by_site"] == {"201": 5, "202": 5}
    for ds in ("DM", "VS", "AE"):
        rows = _read_csv(ROOT / "source" / "data" / f"{ds}.csv")
        assert len(rows) == src["datasets"][ds]["rows"]
        assert len(rows[0]) == src["datasets"][ds]["columns"]
    assert src["dataset_rows"] == exp["source"]["dataset_rows"]


def test_dictionary_covers_every_csv_column_and_types_hold():
    dict_rows = _read_csv(ROOT / "source" / "dictionary.csv")
    assert len(dict_rows) == _expected()["source"]["dictionary_variables"]
    by_ds: dict[str, dict[str, dict]] = {}
    for row in dict_rows:
        by_ds.setdefault(row["dataset"], {})[row["variable"]] = row
    codelists: dict[str, set[str]] = {}
    for row in _read_csv(ROOT / "source" / "codelists.csv"):
        codelists.setdefault(row["codelist"], set()).add(row["code"])
    assert set(codelists) == set(_expected()["source"]["codelists"])
    for ds in ("DM", "VS", "AE"):
        csv_path = ROOT / "source" / "data" / f"{ds}.csv"
        with open(csv_path, "r", encoding="utf-8", newline="") as fh:
            header = next(csv.reader(fh))
        assert set(header) == set(by_ds[ds]), ds
        rows = _read_csv(csv_path)
        for row in rows:
            for col, var in by_ds[ds].items():
                value = row[col]
                if not value:
                    continue
                if var["type"] == "integer":
                    assert re.fullmatch(r"-?\d+", value), (ds, col, value)
                elif var["type"] == "decimal":
                    assert re.fullmatch(r"-?\d+\.\d", value), (ds, col, value)
                elif var["type"] == "date":
                    assert re.fullmatch(r"\d{4}-\d\d-\d\d", value), (ds, col, value)
                elif var["type"] == "codelist":
                    assert value in codelists[var["codelist"]], (ds, col, value)
    # every codelisted dictionary variable names an existing codelist
    for row in dict_rows:
        if row["type"] == "codelist":
            assert row["codelist"] in codelists
        else:
            assert row["codelist"] == ""
        assert row["role"] in ("key", "item")


def test_csv_and_odm_carry_the_same_values():
    root = ET.parse(ODM).getroot()
    odm: dict[tuple, dict[str, str]] = {}
    for subj in root.findall(".//o:SubjectData", NS):
        subject = subj.get("SubjectKey")
        for ev in subj.findall("o:StudyEventData", NS):
            event = ev.get("StudyEventOID")
            for form in ev.findall("o:FormData", NS):
                form_oid = form.get("FormOID")
                form_seq = form.get("FormRepeatKey")
                key = (subject, event, "1", form_oid, form_seq)
                odm[key] = {}
                for item in form.findall(".//o:ItemData", NS):
                    odm[key][item.get("ItemOID")] = item.get("Value")
    seen = set()
    for ds in ("DM", "VS", "AE"):
        items = [item for item, *_ in i_inform.DATASETS[ds]["items"]]
        for row in _read_csv(ROOT / "source" / "data" / f"{ds}.csv"):
            # structural key columns: SITE, SUBJECT, EVENTOID, EVENTSEQ, FORMOID, FORMSEQ, IGOID, IGSEQ, RECORDID
            key = (row["SUBJECT"], row["EVENTOID"], row["EVENTSEQ"], row["FORMOID"], row["FORMSEQ"])
            assert key in odm, (ds, key)
            seen.add(key)
            for item in items:
                assert row[item] == odm[key].get(item, "")
    assert len(seen) == len(odm)


def test_citations_cover_every_element_and_mark_unverified():
    cit = _citations()
    assert cit["unverified_against_real_export"] is True
    assert cit["status_note"]
    assert cit["profile"] == "inform"
    assert len(cit["elements"]) == len(i_inform.ELEMENT_SOURCES)
    for e in cit["elements"]:
        assert e["status"] == UNVERIFIED
        assert e["source"]["title"] and e["source"]["url"].startswith("https://")
    cited = " ".join(e["element"] + " " + e["where"] for e in cit["elements"])
    for rel in ("DM", "VS", "AE"):
        assert f"data/{rel}.csv" in cited
    for name in ("dictionary.csv", "codelists.csv", "package.json", "AuditRecord", "ODM"):
        assert name in cited, name
    exp = _expected()
    assert exp["synthetic"] is True and exp["unverified_against_real_export"] is True
    assert exp["profile"] == "inform"
    assert exp["citations"]["status"] == UNVERIFIED
    assert exp["citations"]["elements"] == len(cit["elements"])
    readme = (ROOT / "README").read_text(encoding="utf-8")
    assert "unverified against a real export" in readme and "synthetic" in readme.lower()


def test_expected_document_has_no_invented_engine_result():
    exp = _expected()
    assert exp["design_sha256"] is None
    assert exp["pairs"] == [] and exp["variants"] == {}
    assert exp["gate1"] == {"stops": [], "duplicate_rows": 0}
    assert "to be executed" in exp["profile_status"]
    assert exp["package"]["per_level"]["item_values"] == 0
