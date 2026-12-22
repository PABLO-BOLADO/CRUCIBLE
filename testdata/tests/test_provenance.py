"""Migration provenance: one rule for the three sets, and an order-independent double (docs/23 §6.4, H-263)."""

from __future__ import annotations

import json
import random

import pytest

from crucible_testdata.paths import ensure_vaultsim_importable, set_dir
from crucible_testdata.provenance import Provenance, audit_index
from crucible_testdata.writers.odm import iter_odm_item_data

ensure_vaultsim_importable()

NS = 'xmlns="http://www.cdisc.org/ns/odm/v1.3" xmlns:xcr="urn:crucible:testdata:legacy"'


def _audit(user, ts):
    return (f'<AuditRecord><UserRef UserOID="{user}"/><LocationRef LocationOID="L"/>'
            f"<DateTimeStamp>{ts}</DateTimeStamp></AuditRecord>")


def _source(tmp_path, groups: str):
    (tmp_path / "package.json").write_text(json.dumps({"source_system": "LEGACY"}), encoding="utf-8")
    (tmp_path / "odm.xml").write_text(
        f'<ODM {NS}><AdminData><User OID="U1"><LoginName>one</LoginName></User>'
        '<User OID="U2"><LoginName>two</LoginName></User></AdminData><ClinicalData>'
        f'<SubjectData SubjectKey="S"><StudyEventData><FormData>{groups}</FormData></StudyEventData></SubjectData>'
        "</ClinicalData></ODM>", encoding="utf-8")
    return tmp_path


def _group(rid, *audits):
    items = "".join(f'<ItemData ItemOID="I" Value="1">{_audit(*a)}</ItemData>' for a in audits) or '<ItemData/>'
    return f'<ItemGroupData ItemGroupOID="VS" xcr:RecordID="{rid}">{items}</ItemGroupData>'


def test_instants_are_compared_not_texts(tmp_path):
    # 23:00-05:00 is later than 02:00+02:00 of the next day, although its text is smaller
    p = Provenance(_source(tmp_path, _group("R1", ("U1", "2025-01-10T23:00:00-05:00"),
                                            ("U2", "2025-01-11T02:00:00+02:00"))))
    assert p.row("R1") == {"source_system": "LEGACY", "source_id": "R1", "source_user": "one",
                           "source_type": "migration", "source_created": "2025-01-11T02:00:00+02:00"}


def test_a_tie_takes_the_last_audit_record_and_no_audit_gives_null(tmp_path):
    p = Provenance(_source(tmp_path, _group("R1", ("U1", "2025-01-10T09:00:00Z"), ("U2", "2025-01-10T10:00:00+01:00"))
                           + _group("R2") + _group("R3", ("U1", "2025-01-09T09:00:00Z"))))
    assert p.row("R1")["source_user"] == "two" and p.row("R1")["source_created"] == "2025-01-10T09:00:00Z"
    assert p.row("R2")["source_user"] is None and p.row("R2")["source_created"] is None
    assert p.earliest(["R1", "R2", "R3"])["source_id"] == "R3"
    assert p.row(None, "ACC-1")["source_id"] == "ACC-1" and p.row(None)["source_id"] is None
    assert p.derived()["source_id"] is None and p.derived()["source_system"] == "LEGACY"


@pytest.mark.parametrize("name", ["A_control", "B_poor"])
def test_the_index_agrees_with_the_generic_odm_reader(name):
    src = set_dir(name) / "source"
    if not (src / "odm.xml").exists():
        pytest.skip("source package not generated")
    index = audit_index(src / "odm.xml")
    first: dict = {}
    for d in iter_odm_item_data(src / "odm.xml"):
        if d["audit"]:
            first[d["record_id"]] = min(first.get(d["record_id"], "9"), d["audit"]["datetime"])  # all in Z
    assert {k: v[0] for k, v in index.items()} == first


def test_subject_and_form_provenance_do_not_depend_on_the_order_of_the_rows(tmp_path):
    from vaultsim.loader import _earliest_prov

    rows = [{"source_system": "L", "source_type": "migration"},
            {"source_system": "L", "source_id": "B", "source_created": "2025-01-10T23:00:00-05:00"},
            {"source_system": "L", "source_id": "C", "source_created": "2025-01-11T02:00:00+02:00"},
            {"source_system": "L", "source_id": "A", "source_created": "2025-01-11T00:00:00Z"},
            {"source_system": "L", "source_id": "0"}]
    for seed in range(20):
        random.Random(seed).shuffle(rows)
        assert _earliest_prov(rows)[1] == "A"          # same instant as C: the smallest id
    assert _earliest_prov([{"source_id": "X"}, {"source_id": ""}])[1] == "X"
