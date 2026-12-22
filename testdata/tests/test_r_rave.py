"""R_rave: synthetic Medidata Rave-shaped source set in the rwslib shape (W3, docs/25 §5B)."""

from __future__ import annotations

import json
import re
import xml.etree.ElementTree as ET

from crucible_testdata.manifest import build_manifest, compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT
from crucible_testdata.seeds import MASTER_SEEDS
from crucible_testdata.sets import r_rave

ROOT = TESTDATA_ROOT / "R_rave"
ODM = ROOT / "source" / "odm.xml"
NS = {"o": r_rave.ODM_NS, "m": r_rave.MDSOL_NS}
UNVERIFIED = "unverified against a real export"
MDSOL = f"{{{r_rave.MDSOL_NS}}}"


def _expected() -> dict:
    return json.loads((ROOT / "EXPECTED.json").read_text(encoding="utf-8"))


def _citations() -> dict:
    return json.loads((ROOT / "source" / "CITATIONS.json").read_text(encoding="utf-8"))


def test_files_are_committed_and_manifest_matches():
    for rel in ("source/odm.xml", "source/CITATIONS.json", "source/package.json",
                "EXPECTED.json", "seed.json", "MANIFEST.json", "README"):
        assert (ROOT / rel).is_file(), rel
    man = load_manifest(ROOT)
    assert man["set"] == "R_rave"
    actual = build_manifest(ROOT, "R_rave", man["seed"])
    assert compare_manifests(man, actual) == []


def test_rebuild_is_identical(tmp_path):
    man = load_manifest(ROOT)
    r_rave.build(tmp_path)
    actual = build_manifest(tmp_path / "R_rave", "R_rave", man["seed"])
    assert compare_manifests(man, actual) == []


def test_seed_is_fixed():
    seed = json.loads((ROOT / "seed.json").read_text(encoding="utf-8"))
    assert seed["master_seed"] == MASTER_SEEDS["R_rave"]
    assert r_rave.SET_NAME == "R_rave"


def test_size_is_small_and_expected_counts_match_xml():
    exp = _expected()
    src = exp["source"]
    assert src["subjects"] <= 60 and src["subjects"] == 12
    tree = ET.parse(ODM)
    root = tree.getroot()
    assert root.tag == f"{{{r_rave.ODM_NS}}}ODM"
    item_data = root.findall(".//o:ItemData", NS)
    queries = root.findall(".//m:Query", NS)
    counts = {
        "subjects": len(root.findall(".//o:SubjectData", NS)),
        "study_events": len(root.findall(".//o:StudyEventData", NS)),
        "forms": len(root.findall(".//o:FormData", NS)),
        "item_groups": len(root.findall(".//o:ItemGroupData", NS)),
        "item_data": len(item_data),
        "item_data_is_null": sum(1 for el in item_data if el.get("IsNull") == "Yes"),
        "audit_records": len(root.findall(".//o:AuditRecord", NS)),
        "audit_records_standard": len(root.findall(".//o:AuditRecord", NS)),
        "signatures": len(root.findall(".//o:Signature", NS)),
        "queries": len(queries),
        "query_responses": sum(1 for el in queries if el.get("Response") is not None),
        "query_messages": len(queries) + sum(1 for el in queries if el.get("Response") is not None),
        "meta_data_versions": len(root.findall(".//o:MetaDataVersion", NS)),
        "item_group_defs": len(root.findall(".//o:ItemGroupDef", NS)),
        "item_refs": len(root.findall(".//o:ItemRef", NS)),
        "verify_yes": sum(1 for el in item_data if el.get(MDSOL + "Verify") == "Yes"),
        "freeze_yes": sum(1 for el in item_data if el.get(MDSOL + "Freeze") == "Yes"),
        "lock_yes": sum(1 for el in item_data if el.get(MDSOL + "Lock") == "Yes"),
        "specify_values": sum(1 for el in item_data if el.get(MDSOL + "SpecifyValue") is not None),
    }
    assert counts == {k: v for k, v in src["xml_counts"].items() if k != "lines"}
    assert src["xml_counts"]["lines"] > 0
    assert counts["subjects"] == src["subjects"] == 12
    assert counts["study_events"] == src["events"]
    assert counts["forms"] == src["forms"]
    assert counts["item_groups"] == src["item_groups"]
    assert counts["item_data"] == 232
    assert src["item_data_by_transaction"] == {"Insert": 228, "Update": 4}
    assert counts["item_data_is_null"] == src["item_data_is_null"] == 1
    assert src["item_values"] == 228
    assert src["item_values_non_null"] == 227
    assert counts["audit_records"] == src["audit_records"] == counts["item_data"]
    assert counts["audit_records_standard"] == src["audit_records_standard"] == counts["item_data"]
    assert counts["queries"] == src["queries"] == 6
    assert counts["query_responses"] == src["query_responses"] == 2
    assert src["query_messages"] == 8
    assert counts["signatures"] == src["signatures"] == 12
    assert src["signature_level"] == "FORM"
    assert src["queries_by_level"] == {"ITEM": 6}
    assert src["query_statuses"] == {"Answered": 1, "Cancelled": 1, "Closed": 1, "Forwarded": 1, "Open": 2}
    assert src["subjects_by_site"] == {"101": 6, "102": 6}
    assert src["events_by_type"]["SCR"] == 12
    assert src["events_by_type"]["WK02"] == 12
    assert 1 <= src["events_by_type"]["EOT"] <= 12  # EOT exists when the AE form has rows
    assert src["events"] == sum(src["events_by_type"].values())
    assert src["metadata"] == {"meta_data_versions": 1, "item_group_defs": 3, "item_refs": 15}
    assert src["attributes_side_stream"] == {"SDV": 36, "FREEZE": 12, "LOCK": 12, "ESIG": 12}
    assert counts["verify_yes"] == src["attributes_side_stream"]["SDV"] == 36
    assert counts["freeze_yes"] == src["attributes_side_stream"]["FREEZE"] == 12
    assert counts["lock_yes"] == src["attributes_side_stream"]["LOCK"] == 12
    assert counts["specify_values"] == src["specify_values"] >= 1
    assert src["specify_items"] == {"DM.RACE": src["specify_values"]}
    assert src["item_oids"]["DM"] == ["DM.SEX", "DM.AGE", "DM.RACE", "DM.ETHNIC", "DM.ARM", "DM.RFICDAT"]


def test_values_match_the_model_and_codelists():
    exp = _expected()
    tree = ET.parse(ODM)
    root = tree.getroot()
    final_values: dict[tuple, str | None] = {}
    for subj in root.findall(".//o:SubjectData", NS):
        subject = subj.get("SubjectKey")
        for ev in subj.findall("o:StudyEventData", NS):
            event = ev.get("StudyEventOID")
            for form in ev.findall("o:FormData", NS):
                form_oid = form.get("FormOID")
                form_seq = form.get("FormRepeatKey")
                for item in form.findall(".//o:ItemData", NS):
                    key = (subject, event, form_seq, form_oid, item.get("ItemOID"))
                    if item.get("IsNull") == "Yes":
                        final_values[key] = None
                    else:
                        final_values[key] = item.get("Value")
    non_null = {k: v for k, v in final_values.items() if v is not None}
    assert len(final_values) == exp["source"]["item_values"] == 228
    assert len(non_null) == exp["source"]["item_values_non_null"] == 227
    # item OIDs are FORM.FIELD and belong to the declared forms
    for (subject, event, form_seq, form_oid, item_oid) in final_values:
        assert "." in item_oid, item_oid
        form, field = item_oid.split(".", 1)
        assert form == form_oid
        assert field in r_rave.FORMS[form_oid]
    # codelisted items only use codes of the declared codelists
    codelists = exp["source"]["codelists"]
    for (subject, event, form_seq, form_oid, item_oid), value in non_null.items():
        field = item_oid.split(".", 1)[1]
        if field == "SEX":
            assert value in codelists["SEX"]
        if field == "RACE":
            assert value in codelists["RACE"]
        if field == "ARM":
            assert value in codelists["ARM"]
        if field == "AESEV":
            assert value in codelists["AESEV"]
        if field == "AESER":
            assert value in codelists["NY"]
        if field in ("RFICDAT", "VSDAT", "AESTDAT"):
            assert re.fullmatch(r"2024-\d\d-\d\d", value)
    # at least one update exists and its audit record carries a reason (the only audit record)
    updates = [i for i in root.findall(".//o:ItemData", NS) if i.get("TransactionType") == "Update"]
    assert len(updates) == 4
    for item in updates:
        assert item.find("o:AuditRecord/o:ReasonForChange", NS) is not None
    # exactly one IsNull item without a Value, and one SpecifyValue on DM.RACE
    nulls = [i for i in root.findall(".//o:ItemData", NS) if i.get("IsNull") == "Yes"]
    assert len(nulls) == 1 and nulls[0].get("Value") is None
    specifies = [i for i in root.findall(".//o:ItemData", NS) if i.get(MDSOL + "SpecifyValue") is not None]
    assert specifies and all(i.get("ItemOID") == "DM.RACE" for i in specifies)
    assert all(i.get("Value") == "OTHER" for i in specifies)


def test_rwslib_shapes_queries_signatures_audit_and_metadata():
    root = ET.parse(ODM).getroot()
    xml_text = ODM.read_text(encoding="utf-8")
    assert f'xmlns:mdsol="{r_rave.MDSOL_NS}"' in xml_text
    # ODM metadata: Study / MetaDataVersion / ItemGroupDef / ItemRef with FORM.FIELD OIDs
    metadata = root.find("o:Study/o:MetaDataVersion", NS)
    assert metadata is not None and metadata.get("OID") == r_rave.MDV_OID
    defs = metadata.findall("o:ItemGroupDef", NS)
    assert [d.get("OID") for d in defs] == ["DM", "VS", "AE"]
    for d in defs:
        refs = [r.get("ItemOID") for r in d.findall("o:ItemRef", NS)]
        assert refs == [f"{d.get('OID')}.{item}" for item in r_rave.FORMS[d.get("OID")]]
        for r in refs:
            assert "." in r and r.split(".", 1)[0] == d.get("OID")
    # only ODM AuditRecord: no mdsol:AuditRecord, no mdsol:Signature, no mdsol:QueryMessage
    assert root.findall(".//m:AuditRecord", NS) == []
    assert root.findall(".//m:Signature", NS) == []
    assert root.findall(".//m:QueryMessage", NS) == []
    assert "mdsol:AuditRecord" not in xml_text and "mdsol:QueryMessage" not in xml_text
    # ODM Signature on the form: UserRef, LocationRef, SignatureRef, DateTimeStamp
    signatures = root.findall(".//o:Signature", NS)
    assert len(signatures) == 12
    for sig in signatures:
        assert sig.find("o:UserRef", NS).get("UserOID", "").startswith("site")
        assert sig.find("o:LocationRef", NS).get("LocationOID", "").startswith("SITE.")
        assert sig.find("o:SignatureRef", NS).get("SignatureOID") == r_rave.SIGNATURE_OID
        stamp = sig.find("o:DateTimeStamp", NS)
        assert stamp is not None and re.fullmatch(r"2024-\d\d-\d\dT\d\d:\d\d:\d\dZ", stamp.text)
    # mdsol:Query: unprefixed Value/QueryRepeatKey/Recipient/Status/RequiresResponse/Response
    queries = root.findall(".//m:Query", NS)
    assert len(queries) == 6
    assert not root.findall(".//m:Query/*", NS), "mdsol:Query has no child elements (MdsolQuery)"
    for q in queries:
        assert q.get("Value")
        assert q.get("QueryRepeatKey")
        assert q.get("Recipient") in r_rave.RECIPIENTS
        assert q.get("Status") in r_rave.QUERY_STATUSES
        assert q.get("RequiresResponse") in ("Yes", "No")
        assert q.get(MDSOL + "Status") is None
        assert q.get(MDSOL + "Value") is None
        if q.get("Status") in ("Answered", "Closed"):
            assert q.get("Response")
        else:
            assert q.get("Response") is None
    # mdsol:Verify/Freeze/Lock and mdsol:SpecifyValue on ItemData; IsNull present
    for flag in ("Verify", "Freeze", "Lock"):
        values = [el.get(MDSOL + flag) for el in root.findall(".//o:ItemData", NS)
                  if el.get(MDSOL + flag) is not None]
        assert values and set(values) == {"Yes"}
    assert any(el.get(MDSOL + "Verify") == "Yes" for el in root.findall(".//o:ItemData", NS))
    # mdsol:RecordId and mdsol:SubjectKeyType are unique where they identify
    for attr in ("RecordId",):
        values = [el.get(MDSOL + attr) for el in root.iter() if el.get(MDSOL + attr) is not None]
        assert values and len(values) == len(set(values)), attr
    subject_types = [el.get(MDSOL + "SubjectKeyType") for el in root.findall(".//o:SubjectData", NS)]
    assert subject_types == ["SubjectName"] * 12
    # the AuditRecord is the ODM one with UserRef / LocationRef / DateTimeStamp
    for aud in root.findall(".//o:AuditRecord", NS):
        assert aud.find("o:UserRef", NS) is not None
        assert aud.find("o:LocationRef", NS) is not None
        assert aud.find("o:DateTimeStamp", NS) is not None


def test_citations_cover_every_mdsol_name_and_mark_unverified():
    cit = _citations()
    assert cit["unverified_against_real_export"] is True
    assert cit["status_note"]
    assert cit["profile"] == "rave"
    assert len(cit["elements"]) == len(r_rave.ELEMENT_SOURCES)
    cited = json.dumps(cit["elements"])
    for e in cit["elements"]:
        assert e["status"] == UNVERIFIED
        assert e["source"]["title"] and e["source"]["url"].startswith("https://")
    assert "github.com/mdsol/rwslib" in cited
    xml_text = ODM.read_text(encoding="utf-8")
    names = set(re.findall(r"mdsol:([A-Za-z]+)", xml_text)) - {"http"}
    # every mdsol: extension used is in the citation list
    for name in sorted(names):
        assert re.search(rf"(?<![A-Za-z]){re.escape(name)}(?![A-Za-z])", cited), name
    # every query attribute of the rwslib MdsolQuery is cited
    for attr in ("Value", "QueryRepeatKey", "Recipient", "Status", "RequiresResponse", "Response"):
        assert attr in cited, attr
    exp = _expected()
    assert exp["synthetic"] is True and exp["unverified_against_real_export"] is True
    assert exp["profile"] == "rave"
    assert exp["citations"]["status"] == UNVERIFIED
    assert exp["citations"]["elements"] == len(cit["elements"])
    assert "unverified against a real export" in (ROOT / "README").read_text(encoding="utf-8")
    assert "rwslib" in (ROOT / "README").read_text(encoding="utf-8")
    assert "synthetic" in (ROOT / "README").read_text(encoding="utf-8").lower()


def test_expected_document_has_no_invented_engine_result():
    exp = _expected()
    assert exp["design_sha256"] is None
    assert exp["pairs"] == [] and exp["variants"] == {}
    assert exp["gate1"] == {"stops": [], "duplicate_rows": 0}
    assert "to be executed" in exp["profile_status"]
    assert exp["package"]["per_level"]["item_values"] == 0
