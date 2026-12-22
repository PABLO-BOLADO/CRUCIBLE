"""vaultsim: documented behaviour only (docs/25 §2.9)."""

import csv
import json
import sqlite3

import pytest

from vaultsim.cli import main as vaultsim_main
from vaultsim.extract import extract
from vaultsim.loader import PackageRejected, load_package
from vaultsim.ops import EditError, edit_value, init_vault
from vaultsim.report import write_report
from vaultsim.template import write_package

SITE = "005"
SUBJ = "XP301-005-0001"
PROV = {"source_system": "LEGACY-EDC", "source_user": "site005.crc1", "source_type": "migration",
        "source_created": "2024-04-02T09:00:00Z"}


def ev(event, date="2024-04-02", subject=SUBJ, site=SITE, **kw):
    r = {"site": site, "subject": subject, "event_group": event, "event_group_seq": "1", "event": event,
         "event_date": date, "did_not_occur": "false", **PROV, "source_id": f"{subject}/{event}"}
    r.update(kw)
    return r


def key(event, form, igseq="1", subject=SUBJ, site=SITE, form_seq="1", eg=None):
    return {"site": site, "subject": subject, "event_group": eg or event, "event_group_seq": "1", "event": event,
            "form": form, "form_seq": form_seq, "item_group": form, "item_group_seq": str(igseq), **PROV}


def dm(**kw):
    r = {**key("SCR", "DM"), "RFICDAT": "2024-04-01", "BRTHDAT": "1970-06-15", "AGE": "50", "AGEU": "YEARS",
         "SEX": "F", "RACE": "WHITE", "COUNTRY": "USA"}
    r.update(kw)
    return r


def vs(event="SCR", **kw):
    r = {**key(event, "VS"), "VSPERF": "Y", "VSORRES_SYSBP": "120", "VSORRES_SYSBP__UNIT": "MMHG",
         "VSORRES_DIABP": "80", "VSORRES_DIABP__UNIT": "MMHG", "VSORRES_TEMP": "36.8", "VSORRES_TEMP__UNIT": "C",
         "VSORRES_WEIGHT": "80.0", "VSORRES_WEIGHT__UNIT": "KG", "VSORRES_HEIGHT": "175.0",
         "VSORRES_HEIGHT__UNIT": "CM"}
    r.update(kw)
    return r


def lb(event, igseq, test="ALB", **kw):
    r = {**key(event, "LB", igseq), "LBSRC": "CENTRAL", "LBDAT": "2024-04-02", "LBTESTCD": test, "LBORRES": "4.1",
         "LBORRESU": "G_DL"}
    r.update(kw)
    return r


def pkg(tmp_path, design, name="pkg", **kw):
    p = tmp_path / name
    write_package(p, design, **kw)
    return p


def rows(con, sql, *a):
    return con.execute(sql, a).fetchall()


def test_load_ok_and_extract(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, events=[ev("SCR"), ev("BL", "2024-04-20"), ev("LOGS", None)],
            forms={"DM": [dm()], "VS": [vs(), vs("BL", VSORRES_HEIGHT="", VSORRES_HEIGHT__UNIT="")],
                   "LB": [lb("SCR", 1), lb("SCR", 2, "ALP", LBORRES="80", LBORRESU="U_L")],
                   "AE": [{**key("LOGS", "AE"), "AETERM": "Headache", "AESTDAT": "2024-05-UN", "AESER": "N"}]})
    res = load_package(vault_copy, p)
    assert res.load_no == 1
    assert res.counts["Form"] == {"Success": 5, "Failed": 0, "Orphaned": 0, "Failed-Parent": 0}
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT COUNT(*) FROM subject WHERE load_no = 1")[0][0] == 1
    assert rows(con, "SELECT value, written_by, source_system, source_user FROM item WHERE subject = ? AND item = 'AGE'",
                SUBJ) == [("50", "migration", "LEGACY-EDC", "site005.crc1")]
    assert rows(con, "SELECT value FROM item WHERE item = 'AESTDAT'") == [("2024-05-UN",)]
    # rules off by default: no BMI
    assert rows(con, "SELECT COUNT(*) FROM item WHERE subject = ? AND item = 'VSORRES_BMI'", SUBJ)[0][0] == 0
    out = extract(vault_copy, tmp_path / "ext")
    assert out["DM.csv"] == 21 and out["events.csv"] == 43
    with open(tmp_path / "ext" / "VS.csv", encoding="utf-8") as fh:
        r = [x for x in csv.DictReader(fh) if x["subject"] == SUBJ]
    assert r[0]["VSORRES_WEIGHT"] == "80.0" and r[0]["VSORRES_WEIGHT__UNIT"] == "KG"
    with open(tmp_path / "ext" / "audit_export.csv", encoding="utf-8") as fh:
        au = [x for x in csv.DictReader(fh) if x["object_key"].endswith("|AGE") and SUBJ in x["object_key"]]
    assert au[0]["user"] == "cdms.migration.user" and au[0]["source_system"] == "LEGACY-EDC"


def test_partial_hierarchy_dropped_silently(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, events=[ev("SCR")],
            forms={"VS": [vs("SCR"), vs("WK02")],          # WK02 has no event -> Orphaned
                   "DS": [{**key("SCR", "DS"), "DSCAT": "DISP", "DSDECOD": "COMP", "DSSTDAT": "2024-05-01"}],
                   "LB": [{**lb("SCR", 1), "item_group_seq": ""}]})  # key part missing
    res = load_package(vault_copy, p)
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT event FROM form WHERE subject = ?", SUBJ) == [("SCR",)]
    orph = [(lvl, reason) for s, lvl, k, reason, d in res.listings if s == "Orphaned"]
    assert sorted(orph) == [("item_group", "EVENT_NOT_FOUND"), ("item_group", "FORM_NOT_IN_EVENT"),
                            ("item_group", "KEY_INCOMPLETE")]
    assert not [x for x in res.listings if x[0] == "Failed_Skipped"]
    out = write_report(vault_copy, 1, tmp_path / "rep")
    assert out["listing_totals"]["Orphaned"] == 3
    for sheet in ("Completion_Times", "Task_Type_Status_Count", "Attributes", "Failed_Skipped", "Orphaned",
                  "Failed-Parent", "Repaired_Objects", "Error Stats"):
        assert (tmp_path / "rep" / f"{sheet}.csv").exists()


def test_invalid_value_rejects_form_and_children(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, events=[ev("SCR")],
            forms={"LB": [lb("SCR", 1), lb("SCR", 2, "ALP", LBORRESU="MMOL_L"), lb("SCR", 3, "ALT")],
                   "DM": [dm(SEX="Male")], "VS": [vs(VSORRES_TEMP="37.25")]})
    res = load_package(vault_copy, p)
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT COUNT(*) FROM form WHERE subject = ?", SUBJ)[0][0] == 0
    failed = {k.split("|")[5]: (r, d) for s, lvl, k, r, d in res.listings if s == "Failed_Skipped"}
    assert set(failed) == {"DM", "VS", "LB"}
    assert "CODELIST_CODE_UNKNOWN" in failed["LB"][1] and "PRECISION_EXCEEDED" in failed["VS"][1]
    fp = [k for s, lvl, k, r, d in res.listings if s == "Failed-Parent"]
    assert len(fp) == 5 and res.counts["ItemGroup"]["Failed-Parent"] == 5


@pytest.mark.parametrize("bad,reason", [
    ({"AETERM": "Head–ache"}, "UNICODE_HYPHEN"),
    ({"AETERM": "x" * 201}, "LENGTH_EXCEEDED"),
    ({"AESTDAT": "2025-02-31"}, "DATE_INVALID"),
    ({"AESDTH": "Y"}, "CHECKBOX_VALUE"),
    ({"AESPID": "12345"}, "LENGTH_EXCEEDED"),
])
def test_value_formats(tmp_path, vault_copy, design, bad, reason):
    ae = {**key("LOGS", "AE"), "AETERM": "Rash", "AESTDAT": "2024-05-01", "AESER": "N", **bad}
    res = load_package(vault_copy, pkg(tmp_path, design, events=[ev("LOGS", None)], forms={"AE": [ae]}))
    assert any(reason in d for s, lvl, k, r, d in res.listings if s == "Failed_Skipped")


def test_partial_date_not_allowed(tmp_path, vault_copy, design):
    res = load_package(vault_copy, pkg(tmp_path, design, events=[ev("SCR")], forms={"DM": [dm(RFICDAT="2025-03-UN")]}))
    assert "PARTIAL_DATE_NOT_ALLOWED" in res.listings[0][4]


def test_existing_casebook_collision(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, events=[ev("SCR", subject="XP301-001-9001", site="001")])
    res = load_package(vault_copy, p)
    assert [(s, r) for s, lvl, k, r, d in res.listings] == [("Failed_Skipped", "ALREADY_EXISTS")]


def test_inject_reject_mutate_drop(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, events=[ev("SCR"), ev("WK08", "2024-06-01")],
            forms={"VS": [vs("SCR"), vs("WK08")], "LB": [lb("SCR", 1), lb("SCR", 2, "ALP", LBORRES="80",
                                                                              LBORRESU="U_L")]})
    inj = tmp_path / "inject.json"
    inj.write_text(json.dumps({
        "reject": [f"{SITE}|{SUBJ}|WK08|1|WK08|VS|1"],
        "mutate": [{"key": f"{SITE}|{SUBJ}|SCR|1|SCR|VS|1|VS|1|VSORRES_SYSBP", "value": "121"}],
        "drop_unlisted": [f"{SITE}|{SUBJ}|SCR|1|SCR|LB|1|LB|2"],
    }), encoding="utf-8")
    res = load_package(vault_copy, p, inject=inj)
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT event FROM form WHERE subject = ? AND form = 'VS'", SUBJ) == [("SCR",)]
    assert [(s, r) for s, lvl, k, r, d in res.listings] == [("Failed_Skipped", "REJECTED"),
                                                            ("Failed-Parent", "PARENT_FAILED")]
    assert rows(con, "SELECT value FROM item WHERE subject = ? AND item = 'VSORRES_SYSBP'", SUBJ) == [("121",)]
    assert rows(con, "SELECT item_group_seq FROM item_group WHERE subject = ? AND form = 'LB'", SUBJ) == [(1,)]
    assert res.counts["ItemGroup"]["Success"] == 3  # the dropped group is reported as loaded
    assert rows(con, "SELECT inject_sha256 IS NOT NULL FROM load_log")[0][0] == 1


def test_rules_after_load(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, events=[ev("SCR"), ev("EOT", "2024-09-01"), ev("LOGS", None)],
            forms={"DM": [dm(AGE="40")],  # R01 -> 53
                   "VS": [vs(VSORRES_SYSBP="80", VSORRES_TEMP="99.0", VSORRES_TEMP__UNIT="C")],  # R02, R03, R05
                   "AE": [{**key("LOGS", "AE"), "AETERM": "Rash", "AESTDAT": "2024-05-10", "AEENDAT": "2024-05-01",
                           "AESER": "N"}],  # R04
                   "DS": [{**key("EOT", "DS"), "DSCAT": "DISP", "DSDECOD": "COMP", "DSSTDAT": "2024-03-01"}]})  # R06
    res = load_package(vault_copy, p, rules=True)
    assert res.rule_effects == {"R01": 1, "R02": 1, "R03": 1, "R04": 1, "R05": 1, "R06": 1}
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT value, written_by FROM item WHERE subject = ? AND item = 'AGE'", SUBJ) == [("53", "rule:R01")]
    assert rows(con, "SELECT value, written_by FROM item WHERE subject = ? AND item = 'VSORRES_BMI'", SUBJ) == [
        ("26.1", "rule:R02")]
    qs = rows(con, "SELECT rule_id, item, origin, status FROM query WHERE origin = 'system' ORDER BY rule_id")
    assert qs == [("R03", "VSORRES_SYSBP", "system", "open"), ("R04", "AEENDAT", "system", "open"),
                  ("R05", "VSORRES_TEMP", "system", "open"), ("R06", "DSSTDAT", "system", "open")]
    msg = rows(con, "SELECT m.text FROM query q JOIN query_message m USING (query_id) WHERE q.rule_id = 'R03'")
    assert msg == [("SYSBP must be greater than DIABP",)]
    # pre-existing (site-entered) data is never touched by rules
    assert rows(con, "SELECT COUNT(*) FROM item WHERE load_no IS NULL AND written_by = 'rule:R01'")[0][0] == 0


def test_bmi_half_up():
    from decimal import Decimal

    from vaultsim.rules import bmi

    assert str(bmi(Decimal("72.9"), Decimal("170.0"))) == "25.2"  # 25.2249...
    assert str(bmi(Decimal("81"), Decimal("200"))) == "20.3"      # 20.25 -> HALF_UP


def test_queries_s10(tmp_path, vault_copy, design):
    base = {"level": "ITEM", "site": SITE, "subject": SUBJ, "event_group": "SCR", "event_group_seq": "1",
            "event": "SCR", "form": "DM", "form_seq": "1", "item_group": "DM", "item_group_seq": "1", "item": "AGE",
            "time_local": "2024-04-03T10:00:00"}

    def q(qid, *msgs, **kw):
        return [{**base, **kw, "query_id": qid, "msg_seq": str(i), "status": s, "text": t}
                for i, (s, t) in enumerate(msgs, start=1)]

    queries = (q("Q-OK", ("1", "Check age"), ("2", "Confirmed"), ("3", "Closed"))
               + q("Q-FORM", ("1", "x"), level="FORM")
               + q("Q-FIRST", ("2", "x"))
               + q("Q-DEL", ("1", "x"), ("4", "x"))
               + q("Q-2ANS", ("1", "x"), ("2", "a"), ("2", "b"))
               + q("Q-LONG", ("1", "x" * 501))
               + q("Q" * 51, ("1", "x"))
               + q("Q-ORPH", ("1", "x"), subject="XP301-005-0999"))
    res = load_package(vault_copy, pkg(tmp_path, design, events=[ev("SCR")], forms={"DM": [dm()]}, queries=queries))
    reasons = {k: r for s, lvl, k, r, d in res.listings if lvl == "query"}
    assert reasons == {"Q-FORM": "QUERY_LEVEL_NOT_SUPPORTED", "Q-FIRST": "FIRST_MESSAGE_NOT_OPEN",
                       "Q-DEL": "QUERY_STATUS_NOT_SUPPORTED", "Q-2ANS": "TWO_ANSWERED_IN_A_ROW",
                       "Q-LONG": "MESSAGE_TOO_LONG", "Q" * 51: "QUERY_ID_LENGTH", "Q-ORPH": "TARGET_NOT_FOUND"}
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT query_id, status, origin FROM query WHERE load_no = 1") == [("Q-OK", "closed", "migrated")]
    assert rows(con, "SELECT DISTINCT user FROM query_message WHERE query_id = 'Q-OK'") == [("cdms.migration.user",)]


def test_attributes_and_esig(tmp_path, vault_copy, design):
    fk = {"site": SITE, "subject": SUBJ, "event_group": "SCR", "event_group_seq": "1", "event": "SCR", "form": "DM",
          "form_seq": "1"}
    attrs = [{**fk, "level": "form", "attribute": "SDV", "value": "true"},
             {"level": "subject", "site": SITE, "subject": SUBJ, "attribute": "ESIG", "value": "true"},
             {**fk, "form": "VS", "level": "form", "attribute": "LOCK", "value": "true"}]  # VS not loaded
    res = load_package(vault_copy, pkg(tmp_path, design, events=[ev("SCR")], forms={"DM": [dm()]}, attributes=attrs))
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT attribute FROM attribute WHERE load_no = 1 ORDER BY attribute") == [("ESIG",), ("SDV",)]
    assert rows(con, "SELECT status FROM form WHERE subject = ?", SUBJ) == [("submitted",)]
    assert [(s, r) for s, lvl, k, r, d in res.listings] == [("Orphaned", "TARGET_NOT_FOUND")]


def test_report_listing_cap(tmp_path, vault_copy, design):
    p = pkg(tmp_path, design, forms={"VS": [vs("WK02", subject=f"XP301-005-{i:04d}") for i in range(1, 26)]})
    load_package(vault_copy, p)
    out = write_report(vault_copy, 1, tmp_path / "rep", cap=10)
    assert out["listing_totals"]["Orphaned"] == 25 and out["truncated"]["Orphaned"]
    with open(tmp_path / "rep" / "Orphaned.csv", encoding="utf-8") as fh:
        assert len(list(csv.reader(fh))) == 11
    with open(tmp_path / "rep" / "Task_Type_Status_Count.csv", encoding="utf-8") as fh:
        counts = {(r["task_type"], r["status"]): r["count"] for r in csv.DictReader(fh)}
    assert counts[("ItemGroup", "Orphaned")] == "25"


def test_edit(tmp_path, vault_copy, design):
    load_package(vault_copy, pkg(tmp_path, design, events=[ev("SCR")], forms={"DM": [dm()]}))
    k = f"{SITE}|{SUBJ}|SCR|1|SCR|DM|1|DM|1|SEX"
    out = edit_value(vault_copy, k, "M")
    assert out["old"] == "F" and out["new"] == "M"
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT value, written_by FROM item WHERE subject = ? AND item = 'SEX'", SUBJ) == [("M", "site")]
    assert rows(con, "SELECT action, old, new FROM vault_audit WHERE object_key = ? ORDER BY seq", k)[-1] == (
        "update", "F", "M")
    with pytest.raises(EditError):
        edit_value(vault_copy, k, "Male")
    with pytest.raises(EditError):
        edit_value(vault_copy, f"{SITE}|{SUBJ}|SCR|1|SCR|VS|1|VS|1|VSORRES_BMI", "20.0")


def test_package_refused_and_load_limit(tmp_path, vault_copy, design):
    bad = tmp_path / "bad"
    (bad / "data").mkdir(parents=True)
    (bad / "data" / "DM.csv").write_text("site,subject\n001,X\n", encoding="utf-8")
    with pytest.raises(PackageRejected):
        load_package(vault_copy, bad)
    (bad / "data" / "DM.csv").unlink()
    (bad / "data" / "ZZ.csv").write_text("a\n", encoding="utf-8")
    with pytest.raises(PackageRejected):
        load_package(vault_copy, bad)
    con = sqlite3.connect(vault_copy)
    assert rows(con, "SELECT COUNT(*) FROM load_log")[0][0] == 0
    con.close()
    for i in range(7):
        load_package(vault_copy, pkg(tmp_path, design, name=f"p{i}", events=[ev("SCR", subject=f"XP301-005-{i:04d}")]))
    with pytest.raises(PackageRejected, match="7 loads"):
        load_package(vault_copy, pkg(tmp_path, design, name="p8", events=[ev("SCR", subject="XP301-005-0100")]))


def test_cli_roundtrip(tmp_path, v_vault_build, design, capsys):
    root = v_vault_build[0]
    db = tmp_path / "v.db"
    assert vaultsim_main(["init", "--design", str(root / "cde.json"), "--sites", str(root / "sites.csv"),
                          "--study", "XP-301", "--out", str(db)]) == 0
    p = pkg(tmp_path, design, events=[ev("SCR")], forms={"DM": [dm()]})
    assert vaultsim_main(["load-package", str(p), "--db", str(db), "--rules", "on"]) == 0
    assert vaultsim_main(["report", str(db), "--load", "1", "--out", str(tmp_path / "r")]) == 0
    assert vaultsim_main(["extract", str(db), "--out", str(tmp_path / "x")]) == 0
    assert vaultsim_main(["edit", str(db), "--key", f"{SITE}|{SUBJ}|SCR|1|SCR|DM|1|DM|1|RACE", "--value",
                          "ASIAN"]) == 0
    assert vaultsim_main(["edit", str(db), "--key", f"{SITE}|{SUBJ}|SCR|1|SCR|DM|1|DM|1|RACE", "--value",
                          "Asian"]) == 2
    con = sqlite3.connect(db)
    assert rows(con, "SELECT COUNT(*) FROM subject")[0][0] == 1  # empty vault + 1 loaded
    assert rows(con, "SELECT value FROM item WHERE item = 'AGE'") == [("53",)]  # R01 ran


def test_init_vault_filter(tmp_path, v_vault_build):
    root = v_vault_build[0]
    init_vault(root / "cde.json", root / "sites.csv", "CDISCPILOT01-MIG", tmp_path / "a.db", sites_filter={"001"})
    con = sqlite3.connect(tmp_path / "a.db")
    assert rows(con, "SELECT site FROM site") == [("001",)]
    assert rows(con, "SELECT value FROM meta WHERE key = 'study'") == [("CDISCPILOT01-MIG",)]


def test_loads_are_deterministic(tmp_path, v_vault_build, design):
    from crucible_testdata.determinism import sqlite_dump_sha256
    import shutil

    hashes = []
    for i in range(2):
        db = tmp_path / f"v{i}.db"
        shutil.copyfile(v_vault_build[0] / "vault.db", db)
        p = pkg(tmp_path, design, name=f"pk{i}", events=[ev("SCR")], forms={"DM": [dm()], "VS": [vs()]})
        load_package(db, p, rules=True)
        hashes.append(sqlite_dump_sha256(db))
    assert hashes[0] == hashes[1]
