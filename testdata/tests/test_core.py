"""Shared building blocks: seeds, determinism helpers, XPT, ODM, CSV writers, inspect.db, manifest."""

import sqlite3
import xml.etree.ElementTree as ET

import pytest

from crucible_testdata import determinism as det
from crucible_testdata.manifest import build_manifest, compare_manifests
from crucible_testdata.seeds import Seeds, derive_seed
from crucible_testdata.writers import (
    AdminData,
    AuditRecord,
    LegacyAttribute,
    Location,
    OdmWriter,
    QueryMessage,
    Signature,
    SignatureDef,
    User,
    XptColumn,
    XptLimitError,
    read_xpt,
    write_attributes_csv,
    write_queries_csv,
    write_xpt,
)
from crucible_testdata.writers.inspect_db import build_inspect_db
from crucible_testdata.writers.odm import ODM_NS, XCR_NS, iter_odm_item_data, iter_odm_signatures
from crucible_testdata.writers.xpt import xpt_row_count


# --- seeds ----------------------------------------------------------------------------------
def test_derive_seed_is_sha256_prefix():
    import hashlib

    want = int.from_bytes(hashlib.sha256(b"2501:V_vault:sites").digest()[:8], "big")
    assert derive_seed(2501, "V_vault", "sites") == want


def test_streams_are_independent_and_stable():
    a1 = Seeds("B_poor").stream("VS/values")
    a2 = Seeds("B_poor").stream("VS/values")
    b = Seeds("B_poor").stream("LB/values")
    xs = [a1.randint(0, 10**9) for _ in range(50)]
    assert xs == [a2.randint(0, 10**9) for _ in range(50)]
    assert xs != [b.randint(0, 10**9) for _ in range(50)]


def test_stream_helpers():
    s = Seeds("V_vault").stream("t")
    assert all(3 <= s.randint(3, 7) <= 7 for _ in range(200))
    smp = s.sample(list(range(20)), 5)
    assert len(set(smp)) == 5
    lst = list(range(10))
    s.shuffle(lst)
    assert sorted(lst) == list(range(10))
    with pytest.raises(ValueError):
        s.sample([1, 2], 3)


def test_faker_seeded_per_stream():
    f1 = Seeds("V_vault").faker("sites/001")
    f2 = Seeds("V_vault").faker("sites/001")
    assert f1.city() == f2.city()


# --- determinism helpers --------------------------------------------------------------------
def test_jcs_sorts_keys_and_rejects_floats():
    assert det.jcs({"b": 1, "a": [True, None, "é"]}) == '{"a":[true,null,"é"],"b":1}'.encode()
    with pytest.raises(TypeError):
        det.jcs({"x": 1.5})
    with pytest.raises(TypeError):
        det.json_text({"x": 0.1})


def test_write_text_is_lf_utf8_no_bom(tmp_path):
    p = tmp_path / "a.txt"
    det.write_text(p, "a\r\nb\n")
    assert p.read_bytes() == b"a\nb\n"


def test_csv_rfc4180_lf(tmp_path):
    p = tmp_path / "a.csv"
    det.write_csv(p, ["a", "b"], [["x,y", None], ['q"', "z"]])
    assert p.read_bytes() == b'a,b\n"x,y",\n"q""",z\n'


def test_sqlite_canonical_dump_ignores_insert_order(tmp_path):
    dumps = []
    for i, order in enumerate(([1, 2, 3], [3, 1, 2])):
        p = tmp_path / f"{i}.db"
        con = det.sqlite_connect_new(p)
        con.execute("CREATE TABLE t (k INTEGER PRIMARY KEY, v TEXT)")
        con.executemany("INSERT INTO t VALUES (?, ?)", [(k, None if k == 2 else f"v{k}") for k in order])
        det.sqlite_finalize(con)
        dumps.append(det.sqlite_canonical_dump(p))
    assert dumps[0] == dumps[1]
    assert b'["2", null]' in dumps[0]


# --- XPT --------------------------------------------------------------------------------------
COLS = [XptColumn("STUDYID", "Study"), XptColumn("SUBJID", "Subject"), XptColumn("EVENTSEQ", "Event repeat", "num"),
        XptColumn("ETHOTH", "ETHNIC_OTHER_TEXT")]


def test_xpt_roundtrip_fixed_header_and_bytes(tmp_path):
    rows = [["XP-301", "XP301-001-0001", 1, "café"], ["XP-301", "XP301-001-0002", None, None]]
    p1, p2 = tmp_path / "a.xpt", tmp_path / "b.xpt"
    assert write_xpt(p1, "DM", COLS, rows) == 2
    write_xpt(p2, "DM", COLS, rows)
    assert p1.read_bytes() == p2.read_bytes()
    head = p1.read_bytes()[:800]
    assert b"01JAN26:00:00:00" in head
    meta, back = read_xpt(p1)
    assert meta["dataset"] == "DM" and meta["columns"] == ["STUDYID", "SUBJID", "EVENTSEQ", "ETHOTH"]
    assert meta["labels"][3] == "ETHNIC_OTHER_TEXT"
    assert back[0] == ["XP-301", "XP301-001-0001", 1.0, "café"]
    assert back[1][2] is None and back[1][3] == ""
    assert xpt_row_count(p1) == 2


def test_xpt_zero_rows(tmp_path):
    p = tmp_path / "z.xpt"
    assert write_xpt(p, "SC", COLS, []) == 0
    assert read_xpt(p)[1] == [] and xpt_row_count(p) == 0


@pytest.mark.parametrize("cols,rows,ds", [
    ([XptColumn("TOOLONGNAME")], [["x"]], "DM"),
    ([XptColumn("A", "x" * 41)], [["x"]], "DM"),
    ([XptColumn("A")], [["é" * 101]], "DM"),
    ([XptColumn("A")], [["x"]], "DATASET99"),
])
def test_xpt_v5_limits(tmp_path, cols, rows, ds):
    with pytest.raises(XptLimitError):
        write_xpt(tmp_path / "x.xpt", ds, cols, rows)


# --- ODM ----------------------------------------------------------------------------------------
def _write_odm(path):
    admin = AdminData(
        users=[User("U.site001.crc1", "site001.crc1", location_refs=("L.001",))],
        locations=[Location("L.001", "Site 001")],
        signature_defs=[SignatureDef("SD.PI", "Investigator signature", "I approve the data")],
    )
    with OdmWriter(path, "ODM.TEST", "XP-301", "MDV.1", admin) as w:
        with w.subject("XP301-001-0001", site_ref="L.001"):
            with w.event("SCR", "1"):
                sig = Signature("U.site001.crc1", "L.001", "SD.PI", "2024-05-01T10:00:00Z")
                with w.form("VS", "1", signature=sig):
                    with w.item_group("VS", "1", record_id="VS-000001", ext={"Origin": "CRF & <test>"}):
                        w.item("PULSE", "70", "Insert",
                               AuditRecord("U.site001.crc1", "L.001", "2024-05-01T09:00:00Z", source_id="VS-000001"))
                        w.item("PULSE", "72", "Update",
                               AuditRecord("U.site001.crc1", "L.001", "2024-05-01T09:30:00Z",
                                           reason_for_change="Transcription error", source_id="VS-000001"))
                        w.item("TEMP", None, "Remove",
                               AuditRecord("U.site001.crc1", "L.001", "2024-05-01T09:31:00Z", source_id="VS-000001"))
    return w.counts


def test_odm_structure_and_counts(tmp_path):
    p = tmp_path / "odm.xml"
    counts = _write_odm(p)
    assert counts.item_data == 3 and counts.audit_records == 3 and counts.signatures == 1
    root = ET.parse(p).getroot()
    assert root.tag == f"{{{ODM_NS}}}ODM"
    for k, v in (("FileType", "Transactional"), ("Granularity", "All"), ("ODMVersion", "1.3.2"),
                 ("CreationDateTime", "2026-01-01T00:00:00Z")):
        assert root.get(k) == v
    igd = root.find(f".//{{{ODM_NS}}}ItemGroupData")
    assert igd.get(f"{{{XCR_NS}}}RecordID") == "VS-000001"
    assert igd.get(f"{{{XCR_NS}}}Origin") == "CRF & <test>"
    loc = root.find(f".//{{{ODM_NS}}}Location/{{{ODM_NS}}}MetaDataVersionRef")
    assert loc is not None
    items = list(iter_odm_item_data(p))
    assert [(i["item"], i["value"], i["transaction_type"]) for i in items] == [
        ("PULSE", "70", "Insert"), ("PULSE", "72", "Update"), ("TEMP", None, "Remove")]
    assert items[1]["audit"]["reason"] == "Transcription error"
    sigs = list(iter_odm_signatures(p))
    assert sigs[0]["level"] == "FORM" and sigs[0]["FormOID"] == "VS"


def test_odm_byte_identical(tmp_path):
    _write_odm(tmp_path / "a.xml")
    _write_odm(tmp_path / "b.xml")
    assert (tmp_path / "a.xml").read_bytes() == (tmp_path / "b.xml").read_bytes()
    assert b"\r" not in (tmp_path / "a.xml").read_bytes()


# --- legacy CSVs, inspect.db, manifest ----------------------------------------------------------
def _small_package(src):
    write_xpt(src / "DM.xpt", "DM", COLS, [["XP-301", "XP301-001-0001", 1, ""]])
    _write_odm(src / "odm.xml")
    write_queries_csv(src / "queries.csv", [
        QueryMessage("Q1", "001", "XP301-001-0001", "SCR", 1, "VS", 1, "VS", 1, "PULSE", "ITEM", 1, "OPEN",
                     "Please check", "site001.crc1", "2024-05-02T10:00:00", "America/New_York")])
    write_attributes_csv(src / "attributes.csv", [
        LegacyAttribute("001", "XP301-001-0001", "SCR", 1, "VS", 1, None, None, None, "FORM", "SDV", "Y", None,
                        "cra.monitor1", "2024-05-03T10:00:00")])


def test_queries_attributes_csv(tmp_path):
    _small_package(tmp_path)
    q = (tmp_path / "queries.csv").read_text(encoding="utf-8").splitlines()
    assert q[0].startswith("QUERYID,SITEID,SUBJID,EVENTOID,EVENTSEQ,FORMOID,FORMSEQ,IGOID,IGSEQ,ITEMOID,LEVEL")
    with pytest.raises(ValueError):
        write_queries_csv(tmp_path / "bad.csv", [QueryMessage("Q", "1", "S", None, None, None, None, None, None,
                                                              None, "SITE", 1, "OPEN", "t", "u", "t", "z")])


def test_inspect_db(tmp_path):
    src = tmp_path / "source"
    src.mkdir()
    _small_package(src)
    counts = build_inspect_db(src, tmp_path / "inspect.db", {"defects": (["id", "dataset"], [["BP-01", "VS"]])})
    assert counts["DM"] == 1 and counts["odm_itemdata"] == 3 and counts["odm_audit"] == 3
    assert counts["odm_signature"] == 1 and counts["queries"] == 1 and counts["defects"] == 1
    con = sqlite3.connect(tmp_path / "inspect.db")
    assert con.execute("SELECT EVENTSEQ, xpt_row FROM DM").fetchone() == ("1", 1)


def test_manifest_detects_changes(tmp_path):
    root = tmp_path / "S"
    root.mkdir()
    det.write_csv(root / "a.csv", ["x"], [["1"], ["2"]])
    m1 = build_manifest(root, "S", 1)
    assert m1["files"][0]["rows"] == 2 and m1["generated_at"] == "2026-01-01T00:00:00Z"
    det.write_csv(root / "a.csv", ["x"], [["1"], ["3"]])
    m2 = build_manifest(root, "S", 1)
    assert compare_manifests(m1, m2) and not compare_manifests(m1, m1)


def test_single_technical_list():
    """docs/25 §6.2: one closed TECHNICAL list for the generic_odm profile, read by every set."""
    from crucible_testdata import profiles
    from crucible_testdata.sets.a_control import oracle as a_oracle
    from crucible_testdata.sets.b_poor import source as b_source
    from crucible_testdata.sets.c_massive import target as c_target

    assert profiles.TECHNICAL_LIST == ("LSTCHGDT", "LSTCHGBY", "FRMSTAT", "SIGNFL", "LOCKFL", "RECORDID", "ACCSNUM")
    assert a_oracle.GENERIC_ODM_TECHNICAL is profiles.GENERIC_ODM_TECHNICAL
    assert b_source.TECHNICAL_LIST is profiles.TECHNICAL_LIST
    assert c_target.TECHNICAL_LIST is profiles.GENERIC_ODM_TECHNICAL
