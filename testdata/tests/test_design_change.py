"""vaultsim apply-design-change, add-sites, snapshot and UNS loads (docs/25 §2.9, H-249, H-250, H-253)."""

import copy
import json
import sqlite3

import pytest

from vaultsim.cli import main as vaultsim_main
from vaultsim.design import Design, apply_design_change
from vaultsim.design_change import DesignChangeRefused
from vaultsim.loader import load_package
from vaultsim.ops import EditError, add_sites
from vaultsim.snapshot import compare, snapshot
from vaultsim.template import write_package

SIGN = {"decision": "APPROVED", "approver_role": "Supervisor", "external_signoff_role": "sponsor_data_owner"}
PROV = {"source_system": "LEGACY", "source_user": "u", "source_type": "migration", "source_created": "2024-01-01T00:00:00Z"}


def item(form, ig, name, typ="text", length=200, codelist=None, decision=SIGN, **kw):
    return {"source": {"dataset": form, "column": name}, "triage_class": "CLINICAL",
            "search_evidence": [{"item": f"{form}.X", "rejected_because": "meaning"}],
            "proposal": {"form": form, "item_group": ig, "item": name, "label": f"{name} label", "type": typ,
                         "length": length, "precision": None, "codelist": codelist, "required": False, **kw},
            "new_codelist": None, "review": dict(decision)}


def change(cid="DC-T-01", base=1, items=(), new_forms=(), ext=(), study="XP-301", dataset="DM"):
    return {"schema": "crucible.design_change.v1", "change_id": cid, "study": study, "base_casebook_version": base,
            "source_dataset": dataset, "items": list(items), "new_forms": list(new_forms),
            "codelist_extensions": list(ext)}


def cde_of(db):
    con = sqlite3.connect(db)
    try:
        return json.loads(con.execute("SELECT value FROM meta WHERE key = 'cde_json'").fetchone()[0])
    finally:
        con.close()


def meta(db, key):
    con = sqlite3.connect(db)
    try:
        r = con.execute("SELECT value FROM meta WHERE key = ?", (key,)).fetchone()
        return None if r is None else r[0]
    finally:
        con.close()


def test_add_item_new_version_values_untouched(vault_copy):
    before = snapshot(vault_copy)
    v = apply_design_change(vault_copy, change(items=[item("DM", "DM", "ETHOTH")]))
    assert v == 2 and meta(vault_copy, "casebook_version") == "2"
    d = Design.from_json_text(meta(vault_copy, "cde_json"))
    assert d.casebook_version == "2"
    it = d.form("DM").item_group("DM").item("ETHOTH")
    assert it and it.type == "text" and it.length == 200 and not it.required and it.derived_by is None
    after = snapshot(vault_copy)
    assert after["hashes"] == before["hashes"] and after["casebook_version"] == "2"
    con = sqlite3.connect(vault_copy)
    row = con.execute("SELECT change_id, base_version, new_version, casebooks_moved, items_added "
                      "FROM design_changes").fetchall()
    assert row == [("DC-T-01", "1", "2", 20, '["DM.DM.ETHOTH"]')]


def test_new_form_in_event_groups_and_load(tmp_path, vault_copy):
    qs = {"form": "QS", "label": "Questionnaire", "item_group": "QS", "repeating": True,
          "event_groups": ["BL", "UNS"],
          "items": [{"item": "QSTESTCD", "label": "Test code", "type": "text", "length": 8, "precision": None,
                     "codelist": None, "required": False},
                    {"item": "QSORRES", "label": "Result", "type": "text", "length": 20, "precision": None,
                     "codelist": None, "required": False},
                    {"item": "QSDAT", "label": "Date", "type": "date", "length": None, "precision": None,
                     "codelist": None, "required": False}]}
    items = [item("QS", "QS", n, length=None) for n in ("QSTESTCD", "QSORRES", "QSDAT")]
    for x in items:  # proposals as in new_forms
        x["proposal"].update(next(i for i in qs["items"] if i["item"] == x["proposal"]["item"]))
    out = tmp_path / "cde_v2.json"
    assert apply_design_change(vault_copy, change(items=items, new_forms=[qs], dataset="QS"), out_design=out) == 2
    d = Design.from_file(out)
    f = d.form("QS")
    assert f.repeating and f.item_groups[0].repeating
    assert [i.name for i in f.item_groups[0].items] == ["QSTESTCD", "QSORRES", "QSDAT"]
    assert "QS" in d.event_group("BL").event("BL").forms and "QS" in d.event_group("UNS").event("UNS").forms
    assert "QS" not in d.event_group("SCR").event("SCR").forms
    # a load into the new form in UNS (assign_unscheduled, H-250)
    subj = "XP301-005-0001"
    k = {"site": "005", "subject": subj, "event_group": "UNS", "event_group_seq": "2", "event": "UNS",
         "form": "QS", "form_seq": "1", "item_group": "QS", **PROV}
    p = tmp_path / "pkg"
    write_package(p, d, events=[{"site": "005", "subject": subj, "event_group": "UNS", "event_group_seq": "2",
                                 "event": "UNS", "event_date": "2024-04-02", "did_not_occur": "false", **PROV}],
                  forms={"QS": [{**k, "item_group_seq": "1", "QSTESTCD": "ACITM01", "QSORRES": "1",
                                 "QSDAT": "2024-04-02"},
                                {**k, "item_group_seq": "2", "QSTESTCD": "ACITM02", "QSORRES": "3"}]})
    res = load_package(vault_copy, p)
    assert res.counts["Form"]["Success"] == 1 and res.counts["ItemGroup"]["Success"] == 2
    assert res.counts["Item"]["Success"] == 5


def test_lb_load_into_uns(tmp_path, vault_copy, design):
    subj = "XP301-005-0002"
    ev = {"site": "005", "subject": subj, "event_group": "UNS", "event_group_seq": "3", "event": "UNS",
          "event_date": "2024-06-02", "did_not_occur": "false", **PROV}
    lb = {"site": "005", "subject": subj, "event_group": "UNS", "event_group_seq": "3", "event": "UNS",
          "form": "LB", "form_seq": "1", "item_group": "LB", "item_group_seq": "1", "LBSRC": "LOCAL",
          "LBDAT": "2024-06-02", "LBTESTCD": "GLUC", "LBORRES": "5.1", **PROV}
    p = tmp_path / "pkg"
    write_package(p, design, events=[ev], forms={"LB": [lb]})
    res = load_package(vault_copy, p)
    assert res.counts["Form"]["Success"] == 1, res.listings
    assert res.counts["Form"]["Orphaned"] == 0


def test_codelist_extension(vault_copy):
    ext = {"codelist": "LBUNIT", "code": "MMOL_L", "decode": "mmol/L", "nci_code": "C64387",
           "source_values": ["mmol/L"]}
    assert apply_design_change(vault_copy, change(ext=[ext], dataset="LB")) == 2
    d = Design.from_json_text(meta(vault_copy, "cde_json"))
    assert d.codelists["LBUNIT"][-1] == "MMOL_L"
    # the same code again is an alteration
    with pytest.raises(DesignChangeRefused):
        apply_design_change(vault_copy, change(cid="DC-T-02", base=2, ext=[ext]))


def test_only_approved_added(vault_copy):
    rej = dict(SIGN, decision="REJECTED_TO_ITEM", destination_item="DM.ETHNIC")
    dec = dict(SIGN, decision="SPONSOR_DECLINED")
    v = apply_design_change(vault_copy, change(items=[item("DM", "DM", "ETHOTH"), item("DM", "DM", "XX1", decision=rej),
                                                      item("DM", "DM", "XX2", decision=dec)]))
    d = Design.from_json_text(meta(vault_copy, "cde_json"))
    names = [i.name for i in d.form("DM").item_groups[0].items]
    assert v == 2 and "ETHOTH" in names and "XX1" not in names and "XX2" not in names
    con = sqlite3.connect(vault_copy)
    skipped = json.loads(con.execute("SELECT skipped FROM design_changes").fetchone()[0])
    assert {s["decision"] for s in skipped} == {"REJECTED_TO_ITEM", "SPONSOR_DECLINED"}


@pytest.mark.parametrize("bad", [
    lambda: change(items=[item("DM", "DM", "AGE", typ="integer", length=3)]),          # alters an existing item
    lambda: change(base=2, items=[item("DM", "DM", "ETHOTH")]),                          # wrong base version
    lambda: change(study="ZZ-1", items=[item("DM", "DM", "ETHOTH")]),                    # wrong study
    lambda: change(items=[item("ZZ", "ZZ", "X1")]),                                      # unknown form
    lambda: change(items=[item("DM", "NOIG", "X1")]),                                    # unknown item group
    lambda: change(items=[item("DM", "DM", "X1", typ="codelist", length=None, codelist="NOPE")]),
    lambda: change(items=[item("DM", "DM", "X1", required=True)]),                       # required must be false
    lambda: change(items=[item("DM", "DM", "X1", decision={"decision": "APPROVED"})]),   # no sponsor sign-off
    lambda: change(new_forms=[{"form": "DM", "label": "x", "item_group": "DM", "repeating": False,
                               "event_groups": ["SCR"], "items": []}]),                # existing form
    lambda: change(ext=[{"codelist": "SEX", "code": "M", "decode": "Male", "nci_code": None, "source_values": []}]),
    lambda: change(items=[item("DM", "DM", "X1", decision={"decision": "REJECTED_TO_ITEM",
                                                            "destination_item": "DM.AGE"})]),  # nothing approved
    lambda: {**change(items=[item("DM", "DM", "X1")]), "schema": "other"},
])
def test_refused_nothing_written(vault_copy, bad):
    before = (meta(vault_copy, "cde_json"), meta(vault_copy, "casebook_version"), snapshot(vault_copy)["root"])
    with pytest.raises(DesignChangeRefused):
        apply_design_change(vault_copy, bad())
    assert (meta(vault_copy, "cde_json"), meta(vault_copy, "casebook_version"), snapshot(vault_copy)["root"]) == before
    con = sqlite3.connect(vault_copy)
    assert con.execute("SELECT name FROM sqlite_master WHERE name = 'design_changes'").fetchall() == []


def test_cli_exit_codes_and_sequence(tmp_path, vault_copy):
    ok = tmp_path / "ok.json"
    ok.write_text(json.dumps(change(items=[item("DM", "DM", "ETHOTH")])), encoding="utf-8")
    assert vaultsim_main(["apply-design-change", str(ok), "--db", str(vault_copy)]) == 0
    assert vaultsim_main(["apply-design-change", str(ok), "--db", str(vault_copy)]) == 2   # applied already
    nxt = tmp_path / "next.json"
    nxt.write_text(json.dumps(change(cid="DC-T-02", base=2, items=[item("AE", "AE", "AECONTRT", typ="codelist",
                                                                         length=None, codelist="NY")])),
                   encoding="utf-8")
    out = tmp_path / "cde3.json"
    assert vaultsim_main(["apply-design-change", str(nxt), "--db", str(vault_copy), "--out-design", str(out)]) == 0
    assert Design.from_file(out).casebook_version == "3"
    con = sqlite3.connect(vault_copy)
    assert [r[0] for r in con.execute("SELECT change_id FROM design_changes ORDER BY seq")] == ["DC-T-01", "DC-T-02"]


def test_add_sites_and_snapshot(tmp_path, vault_copy):
    s = tmp_path / "sites.csv"
    s.write_text("site,name,country,tz\n701,Pilot site 701,USA,America/New_York\n", encoding="utf-8")
    assert add_sites(vault_copy, s)["added"] == ["701"]
    assert add_sites(vault_copy, s)["added"] == []
    s.write_text("site,name,country,tz\n701,Other,USA,America/New_York\n", encoding="utf-8")
    with pytest.raises(EditError):
        add_sites(vault_copy, s)
    snap = snapshot(vault_copy)
    assert snap["casebooks"] == 20 and len(snap["root"]) == 64
    out = tmp_path / "snap.json"
    assert vaultsim_main(["snapshot", str(vault_copy), "--out", str(out)]) == 0
    assert json.loads(out.read_text(encoding="utf-8"))["root"] == snap["root"]
    # a site edit changes exactly one casebook hash
    vaultsim_main(["edit", str(vault_copy), "--key", "001|XP301-001-9001|SCR|1|SCR|DM|1|DM|1|AGE", "--value", "51"])
    diff = compare(snap, snapshot(vault_copy))
    assert diff["changed"] == ["001|XP301-001-9001"] and len(diff["unchanged"]) == 19


def test_load_budget_per_migration(tmp_path, vault_copy, design):
    """S11 (7 loads per study migration) is counted per migration id in a resident vault (H-253)."""
    from vaultsim.loader import PackageRejected
    from vaultsim.ops import set_migration

    def one(n, subj):
        p = tmp_path / f"p{n}"
        write_package(p, design, events=[{"site": "005", "subject": subj, "event_group": "SCR",
                                          "event_group_seq": "1", "event": "SCR", "event_date": "2024-04-02",
                                          "did_not_occur": "false", **PROV}])
        return p

    set_migration(vault_copy, "MIG-A")
    for n in range(7):
        load_package(vault_copy, one(n, f"XP301-005-70{n:02d}"))
    with pytest.raises(PackageRejected):
        load_package(vault_copy, one(7, "XP301-005-7007"))
    res = load_package(vault_copy, one(8, "XP301-005-7008"), migration="MIG-B")
    assert res.load_no == 8
    con = sqlite3.connect(vault_copy)
    assert dict(con.execute("SELECT migration, COUNT(*) FROM load_log GROUP BY migration")) == {"MIG-A": 7,
                                                                                               "MIG-B": 1}


def test_load_budget_without_migration_is_global(tmp_path, vault_copy, design):
    con = sqlite3.connect(vault_copy)
    cols = [r[1] for r in con.execute("PRAGMA table_info(load_log)")]
    assert "migration" not in cols  # schema unchanged until a migration id is used


def test_corrective_load_adds_item_groups_to_existing_form(tmp_path, vault_copy, design):
    """A corrective load adds new item-group records to a form already in the vault; only an existing
    (form, item group, sequence) key is refused (ALREADY_EXISTS)."""
    subj = "XP301-005-0003"
    ev = {"site": "005", "subject": subj, "event_group": "BL", "event_group_seq": "1", "event": "BL",
          "event_date": "2024-06-02", "did_not_occur": "false", **PROV}

    def lb(seq, test):
        return {"site": "005", "subject": subj, "event_group": "BL", "event_group_seq": "1", "event": "BL",
                "form": "LB", "form_seq": "1", "item_group": "LB", "item_group_seq": str(seq), "LBSRC": "CENTRAL",
                "LBDAT": "2024-06-02", "LBTESTCD": test, "LBORRES": "1.0", **PROV}

    p1 = tmp_path / "p1"
    write_package(p1, design, events=[ev], forms={"LB": [lb(1, "ALB"), lb(2, "ALT")]})
    load_package(vault_copy, p1)
    p2 = tmp_path / "p2"
    write_package(p2, design, forms={"LB": [lb(2, "ALT"), lb(3, "CREAT")]})
    res = load_package(vault_copy, p2)
    assert res.counts["ItemGroup"]["Success"] == 1 and res.counts["ItemGroup"]["Failed"] == 1
    assert res.counts["Form"]["Success"] == 0 and res.counts["Form"]["Failed"] == 0
    assert [(s, lvl, r) for s, lvl, k, r, d in res.listings] == [("Failed_Skipped", "item_group", "ALREADY_EXISTS")]
    con = sqlite3.connect(vault_copy)
    rows = con.execute("SELECT item_group_seq, load_no FROM item_group WHERE subject = ? ORDER BY 1", (subj,)).fetchall()
    assert rows == [(1, 1), (2, 1), (3, 2)]
    assert con.execute("SELECT COUNT(*) FROM form WHERE subject = ?", (subj,)).fetchone()[0] == 1
