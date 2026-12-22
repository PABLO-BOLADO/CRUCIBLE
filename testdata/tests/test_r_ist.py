"""R_ist against docs/25 §5D: real IST-1 (v2) participant data as a Medidata Rave ODM 1.3.2 snapshot.

The tests that read ``source/odm.xml`` always run (it is committed). The tests that compare with the published CSVs
or rebuild the set need ``R_ist/upstream/`` (downloaded by ``python -m crucible_testdata R_ist``) and are skipped
without it.
"""

import json
import re
import tempfile
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

import pytest

from crucible_testdata import sets
from crucible_testdata.manifest import compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT
from crucible_testdata.sets.r_ist import common

ROOT = TESTDATA_ROOT / "R_ist"
ODM = ROOT / "source" / "odm.xml"
O = "{http://www.cdisc.org/ns/odm/v1.3}"
M = "{http://www.mdsol.com/ns/odm/metadata}"
needs_upstream = pytest.mark.skipif(not (ROOT / "upstream" / "corrected" / "IST_corrected.csv").exists(),
                                    reason="R_ist/upstream not downloaded")


def _load(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


@pytest.fixture(scope="module")
def expected():
    return _load(ROOT / "EXPECTED.json")


@pytest.fixture(scope="module")
def parsed():
    """One pass over odm.xml: facts and per-subject final values / histories."""
    f = Counter()
    subjects = {}
    admin = {"users": set(), "locations": set(), "signature_defs": set()}
    ref_users, ref_locs, item_groups_meta = set(), set(), {}
    for _ev, el in ET.iterparse(ODM, events=("end",)):
        tag = el.tag
        if tag == O + "User":
            admin["users"].add(el.get("OID"))
        elif tag == O + "Location":
            admin["locations"].add(el.get("OID"))
        elif tag == O + "SignatureDef":
            admin["signature_defs"].add(el.get("OID"))
        elif tag == O + "ItemGroupDef":
            item_groups_meta[el.get("OID")] = [r.get("ItemOID") for r in el.findall(O + "ItemRef")]
        elif tag == O + "SubjectData":
            key = el.get("SubjectKey")
            f["subjects"] += 1
            site = el.find(O + "SiteRef").get("LocationOID")
            hist = {}
            for ev in el.findall(O + "StudyEventData"):
                f[f"event:{ev.get('StudyEventOID')}"] += 1
                f["events"] += 1
                for fd in ev.findall(O + "FormData"):
                    f[f"form:{fd.get('FormOID')}"] += 1
                    f["forms"] += 1
                    for ig in fd.findall(O + "ItemGroupData"):
                        f[f"item_group:{ig.get('ItemGroupOID')}"] += 1
                        f["item_groups"] += 1
                        assert ig.get(M + "RecordId")
                        for it in ig.findall(O + "ItemData"):
                            oid = it.get("ItemOID")
                            assert oid.split(".")[0] == ig.get("ItemGroupOID") == fd.get("FormOID")
                            f["item_data"] += 1
                            f[f"tx:{it.get('TransactionType')}"] += 1
                            null = it.get("IsNull") == "Yes"
                            f["null"] += null
                            audits = it.findall(O + "AuditRecord")
                            assert len(audits) == 1, "an AuditRecord on every ItemData"
                            f["audit_records"] += 1
                            a = audits[0]
                            assert a.get("ID")
                            assert a.find(O + "LocationRef").get("LocationOID") == site
                            ref_users.add(a.find(O + "UserRef").get("UserOID"))
                            ts = a.find(O + "DateTimeStamp").text
                            reason = a.find(O + "ReasonForChange")
                            for flag in ("Verify", "Freeze", "Lock"):
                                if it.get(M + flag) is not None:
                                    assert it.get(M + flag) == "Yes"
                                    f[f"attr:{flag}"] += 1
                            for q in it.findall(M + "Query"):
                                assert {k for k in q.attrib} <= {"Value", "QueryRepeatKey", "Recipient", "Status",
                                                                 "RequiresResponse", "Response"}, "unprefixed"
                                f["queries"] += 1
                                f[f"query:{q.get('Status')}"] += 1
                                assert q.get("Status") in ("Open", "Answered", "Closed", "Cancelled", "Forwarded")
                            hist.setdefault(oid, []).append(
                                (it.get("TransactionType"), None if null else it.get("Value"), ts,
                                 reason.text if reason is not None else None))
                    for sg in fd.findall(O + "Signature"):
                        f["signatures"] += 1
                        f[f"signature:{fd.get('FormOID')}"] += 1
                        ref_users.add(sg.find(O + "UserRef").get("UserOID"))
                        assert sg.find(O + "SignatureRef").get("SignatureOID") in admin["signature_defs"]
            subjects[key] = {"site": site, "hist": hist, "mdsol_type": el.get(M + "SubjectKeyType")}
            el.clear()
    return {"facts": f, "subjects": subjects, "admin": admin, "users": ref_users, "meta": item_groups_meta}


def test_set_is_registered():
    assert sets.SETS["R_ist"] == "crucible_testdata.sets.r_ist"
    assert "R_ist" in sets.available()
    assert sets.get("R_ist").SET_NAME == "R_ist" and "upstream" in sets.get("R_ist").REGENERATED_ONLY


def test_package_json_is_what_the_reader_requires():
    pkg = _load(ROOT / "source" / "package.json")
    assert set(pkg) == {"format", "source_profile", "study", "odm", "namespace", "synthetic",
                        "unverified_against_real_export", "citations", "files"}, "the reader denies unknown fields"
    assert pkg["format"] == "crucible.rave_like_odm.v1" and pkg["source_profile"] == "rave"
    assert pkg["namespace"] == "http://www.mdsol.com/ns/odm/metadata" and pkg["odm"] == "odm.xml"
    assert pkg["study"] == common.STUDY_OID and pkg["odm"] in pkg["files"]
    assert pkg["synthetic"] is True and pkg["unverified_against_real_export"] is True
    for name in pkg["files"]:
        assert (ROOT / "source" / name).is_file()


def test_odm_size_and_prolog():
    assert ODM.stat().st_size < 20_000_000
    head = ODM.read_bytes()[:2000].decode("utf-8")
    assert head.startswith('<?xml version="1.0" encoding="UTF-8"?>')
    root_tag = re.search(r"<ODM [^>]*>", head).group(0)
    for part in ('xmlns="http://www.cdisc.org/ns/odm/v1.3"', 'xmlns:mdsol="http://www.mdsol.com/ns/odm/metadata"',
                 'ODMVersion="1.3.2"', 'FileType="Snapshot"'):
        assert part in root_tag
    assert b"\r" not in ODM.read_bytes()


def test_lock_file_pins_the_four_files():
    lock = _load(ROOT / "UPSTREAM.lock.json")
    assert lock["doi"] == "10.7488/ds/104"
    assert {f["name"] for f in lock["files"]} == {"corrected", "original", "variables", "commentary"}
    from crucible_testdata.sets.r_ist.upstream import FILES

    assert {f["name"]: f["sha256"] for f in lock["files"]} == {f[0]: f[5] for f in FILES}
    assert all(re.fullmatch(r"[0-9a-f]{64}", f["sha256"]) for f in lock["files"])


def test_metadata_matches_the_form_table(parsed):
    expected_meta = {f[0]: [f"{f[0]}.{i[0]}" for i in f[4]] for f in common.FORMS}
    assert parsed["meta"] == expected_meta, "ItemRef order = CRF order = the reader's column order"
    assert len(common.CSV_COLUMNS) == 112 == sum(len(v) for v in expected_meta.values())


def test_admin_data_and_references(parsed):
    admin, subj = parsed["admin"], parsed["subjects"]
    sites = {s["site"] for s in subj.values()}
    assert sites == admin["locations"]
    assert parsed["users"] <= admin["users"], "every referenced user is declared"
    for loc in sites:
        h = loc.split(".")[1]
        assert {f"H{h}.crc", f"H{h}.cra", f"H{h}.pi"} <= admin["users"]
    assert {common.DM_USER, common.SYS_USER} <= admin["users"]
    for key, s in subj.items():
        m = re.fullmatch(r"IST-(\d+)-(\d{5})", key)
        assert m and s["site"] == f"SITE.{m.group(1)}" and s["mdsol_type"] == "SubjectName"


def test_expected_facts_recomputed_from_the_xml(parsed, expected):
    f, src = parsed["facts"], expected["source"]
    assert f["subjects"] == src["subjects"] == len(parsed["subjects"])
    assert dict(Counter(s["site"].split(".")[1] for s in parsed["subjects"].values())) == \
        {k: v for k, v in src["subjects_by_site"].items()}
    assert len(parsed["admin"]["locations"]) == src["sites"] == len(expected["selection"]["hospitals"])
    assert {e: f[f"event:{e}"] for e, _ in common.EVENTS} == src["events_by_type"]
    assert f["events"] == src["events"]
    assert {fm[0]: f[f"form:{fm[0]}"] for fm in common.FORMS} == src["forms_by_name"]
    assert f["forms"] == src["forms"] and f["item_groups"] == src["item_groups"]
    assert {fm[0]: f[f"item_group:{fm[0]}"] for fm in common.FORMS} == src["item_groups_by_form"]
    assert f["item_data"] == src["item_data"] and f["null"] == src["item_data_null"]
    assert {t: f[f"tx:{t}"] for t in ("Insert", "Update")} == src["item_data_by_transaction"]
    assert f["tx:Insert"] + f["tx:Update"] == f["item_data"] and f["audit_records"] == src["audit_records"]
    assert f["queries"] == src["queries"]
    assert {s: f[f"query:{s}"] for s in ("Open", "Answered", "Closed", "Cancelled", "Forwarded")} == \
        src["queries_by_status"]
    assert f["query:Closed"] == src["queries_v2_correction"] == expected["real_audit_trail"]["corrections"]
    assert f["signatures"] == src["signatures"]
    assert {k: f[f"signature:{k}"] for k in ("RAND", "DISCH", "FU6")} == src["signatures_by_form"]
    assert {"SDV": f["attr:Verify"], "FREEZE": f["attr:Freeze"], "LOCK": f["attr:Lock"]} == src["attributes"]
    assert f["tx:Update"] == expected["real_audit_trail"]["corrections"]
    assert sum(expected["real_audit_trail"]["by_kind"].values()) == f["tx:Update"]
    assert sum(expected["real_audit_trail"]["by_column"].values()) == f["tx:Update"]
    by_country = Counter(s["hist"]["DM.COUNTRY"][-1][1] for s in parsed["subjects"].values())
    assert dict(sorted(by_country.items())) == src["subjects_by_country"]


def test_history_shape_and_timing(parsed):
    for key, s in parsed["subjects"].items():
        for oid, tx in s["hist"].items():
            kinds = [t[0] for t in tx]
            assert kinds in (["Insert"], ["Insert", "Update"]), (key, oid, kinds)
            if len(tx) == 2:
                assert tx[1][2] > tx[0][2] and tx[1][3] and tx[1][3].startswith("IST v2 correction")
                assert tx[1][2].startswith("2011-04-")
            else:
                assert tx[0][3] is None
        rd = s["hist"]["ALLOC.RDATE"][-1][1]
        visit = rd + "-01"
        for oid, tx in s["hist"].items():
            assert tx[0][2][:10] >= visit, "entry timestamps are after the visit (month of randomisation)"


# ---------------------------------------------------------------------------------------------------------
# against the published files
# ---------------------------------------------------------------------------------------------------------
@pytest.fixture(scope="module")
def patients():
    from crucible_testdata.sets.r_ist.convert import read_patients
    from crucible_testdata.sets.r_ist.upstream import ensure_files

    return {p["record"]: p for p in read_patients(ensure_files(fetch=False))}


@needs_upstream
def test_every_corrected_value_is_the_final_item_data(parsed, patients):
    checked = 0
    for key, s in parsed["subjects"].items():
        hosp, rec = re.fullmatch(r"IST-(\d+)-(\d{5})", key).groups()
        p = patients[int(rec)]
        assert p["hosp"] == hosp, "the SubjectKey is traceable to the published row"
        for col in common.CSV_COLUMNS:
            c = p["cv"][col]
            tx = s["hist"].get(f"{common.COLUMN_FORM[col]}.{col}")
            if c == "":
                assert tx is None or tx[-1][1] is None, (key, col)
                continue
            assert tx is not None and tx[-1][1] == c, (key, col, tx, c)
            checked += 1
    assert checked > 50_000


@needs_upstream
def test_every_differing_original_value_is_the_insert_before_it(parsed, patients):
    n = 0
    for key, s in parsed["subjects"].items():
        p = patients[int(key.rsplit("-", 1)[1])]
        for col in common.CSV_COLUMNS:
            c, o = p["cv"][col], p["ov"][col]
            tx = s["hist"].get(f"{common.COLUMN_FORM[col]}.{col}")
            if c == o:
                if tx is not None:
                    assert len(tx) == 1
                continue
            n += 1
            assert [t[0] for t in tx] == ["Insert", "Update"]
            assert tx[0][1] == (o or None) and tx[1][1] == (c or None), (key, col)
    assert n == _load(ROOT / "EXPECTED.json")["real_audit_trail"]["corrections"] > 1000


@needs_upstream
def test_committed_patients_are_whole_hospitals(parsed, patients, expected):
    from collections import Counter as C

    committed = {int(k.rsplit("-", 1)[1]) for k in parsed["subjects"]}
    hosps = set(expected["selection"]["hospitals"])
    assert {p["hosp"] for r, p in patients.items() if r in committed} == hosps
    assert {r for r, p in patients.items() if p["hosp"] in hosps} == committed, "no hospital is cut"
    from crucible_testdata.sets.r_ist.convert import select_hospitals

    assert select_hospitals(list(patients.values())) == sorted(hosps, key=int)
    assert len(C(p["country"] for p in patients.values())) == 36
    assert len(patients) == common.N_PATIENTS_FULL


@needs_upstream
def test_upstream_files_match_the_lock():
    from crucible_testdata.determinism import sha256_file
    from crucible_testdata.sets.r_ist.upstream import FILES, upstream_dir

    for _n, rel, _role, _url, size, digest in FILES:
        path = upstream_dir() / rel
        assert path.stat().st_size == size and sha256_file(path) == digest


@needs_upstream
def test_rebuild_is_byte_identical():
    before = ODM.read_bytes()
    with tempfile.TemporaryDirectory(prefix="r_ist_verify_") as tmp:
        sets.get("R_ist").build(Path(tmp))
        assert (Path(tmp) / "R_ist" / "source" / "odm.xml").read_bytes() == before
        expected = load_manifest(ROOT)
        actual = load_manifest(Path(tmp) / "R_ist")
        assert compare_manifests(expected, actual) == []
