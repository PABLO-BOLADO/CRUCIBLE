"""V_ist (the Vault design of the IST-1 trial) and the R_ist mapping onto it (docs/25 §2B)."""

import csv
import hashlib
import json
import re
import sqlite3
import tomllib
import xml.etree.ElementTree as ET
from zoneinfo import ZoneInfo

import pytest

from crucible_testdata.determinism import sqlite_dump_sha256
from crucible_testdata.manifest import compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT

NS = "{http://www.cdisc.org/ns/odm/v1.3}"
ODM = TESTDATA_ROOT / "R_ist" / "source" / "odm.xml"
KEY_COLUMNS = ["LocationOID", "SubjectKey", "StudyEventOID", "StudyEventRepeatKey", "FormOID", "FormRepeatKey",
               "ItemGroupOID", "ItemGroupRepeatKey"]
SDS = ("Study", "Schedule", "Forms", "ItemGroups", "Items", "Codelists", "UnitCodelists", "Rules")


def _json(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def _csv(path):
    with open(path, encoding="utf-8", newline="") as fh:
        return list(csv.DictReader(fh))


# --------------------------------------------------------------------------------------------
# an independent reading of R_ist (no code of the generator)
# --------------------------------------------------------------------------------------------
@pytest.fixture(scope="module")
def source():
    items, groups, codelists, events = {}, {}, {}, {}
    values: dict[str, set] = {}
    locations: set = set()
    for _, el in ET.iterparse(ODM, events=("end",)):
        if el.tag == NS + "ItemDef":
            cl = el.find(NS + "CodeListRef")
            items[el.get("OID")] = (el.get("DataType"), cl.get("CodeListOID").removeprefix("CL.") if cl is not None else None)
        elif el.tag == NS + "ItemGroupDef":
            groups[el.get("OID")] = [r.get("ItemOID") for r in el.findall(NS + "ItemRef")]
        elif el.tag == NS + "StudyEventDef":
            events[el.get("OID")] = [r.get("FormOID") for r in el.findall(NS + "FormRef")]
        elif el.tag == NS + "CodeList":
            codelists[el.get("OID").removeprefix("CL.")] = [c.get("CodedValue") for c in el.findall(NS + "CodeListItem")]
        elif el.tag == NS + "SubjectData":
            locations.add(el.find(NS + "SiteRef").get("LocationOID"))
            for d in el.iter(NS + "ItemData"):
                if d.get("IsNull") != "Yes" and d.get("TransactionType") != "Remove":
                    values.setdefault(d.get("ItemOID"), set()).add(d.get("Value"))
            el.clear()
    return {"items": items, "groups": groups, "codelists": codelists, "events": events, "values": values,
            "locations": locations}


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    """V_ist and the R_ist mapping built twice into temporary folders (never touches the committed sets)."""
    from crucible_testdata.sets import v_ist

    a, b = tmp_path_factory.mktemp("vi_a"), tmp_path_factory.mktemp("vi_b")
    for root in (a, b):
        v_ist.build(root)
        v_ist.write_r_ist_mapping(root)
    return a, b


@pytest.fixture(scope="module")
def vi(built):
    return built[0] / "V_ist"


@pytest.fixture(scope="module")
def cde(vi):
    return _json(vi / "cde.json")


def _items(cde):
    return {(f["name"], i["name"]): i for f in cde["forms"] for g in f["item_groups"] for i in g["items"]}


# --------------------------------------------------------------------------------------------
def test_design_shape_and_reader(vi, cde, source):
    from vaultsim.design import Design

    design = Design.from_file(vi / "cde.json")  # the strict reader of the double
    assert cde["study"]["name"] == "IST-1" and cde["study"]["casebook_version"] == "1"
    assert [g["name"] for g in cde["event_groups"]] == ["RAND", "D14", "M6", "ANL"]
    assert [g["label"] for g in cde["event_groups"]] == [
        "Randomisation", "Day 14 / discharge", "Six-month follow-up", "Analysis variables"]
    for g in cde["event_groups"]:
        assert not g["repeating"] and len(g["events"]) == 1
        e = g["events"][0]
        assert e["name"] == g["name"] and e["has_date"] is False and e["window"] is None
        assert e["forms"] == source["events"][g["name"]]
    assert [f["name"] for f in cde["forms"]] == ["DM", "RAND", "ALLOC", "TRT14", "EVT14", "DX14", "DISCH", "FU6", "DERIV"]
    for f in cde["forms"]:
        assert [g["name"] for g in f["item_groups"]] == [f["name"]]
    assert design.item_count() == 112 and len(cde["codelists"]) == 8 and len(cde["unit_codelists"]) == 4
    assert list(cde) == ["format", "format_version", "study", "event_groups", "forms", "codelists",
                         "unit_codelists", "rules"]


def test_design_covers_every_item_oid(cde, source):
    design = _items(cde)
    assert len(source["items"]) == 112
    for oid, (dtype, cl) in source["items"].items():
        form, name = oid.split(".", 1)
        assert (form, name) in design, oid
        it = design[(form, name)]
        if oid == "DERIV.NCCODE":  # the ODM says integer, the data carries 11A and 14F
            assert it["type"] == "text" and it["length"] >= 3
        elif dtype == "integer":
            assert it["type"] in ("integer", "unit"), oid
        elif dtype == "float":
            assert it["type"] == "float" and it["precision"] == 4, oid
        elif dtype == "partialDate":
            assert it["type"] == "date" and it["allow_unknown"] == ["day"], oid
        elif cl:
            assert it["type"] == "codelist" and it["codelist"] == cl, oid
        else:
            assert it["type"] == "text", oid
    assert len(design) == 112
    for oid, vals in source["values"].items():
        form, name = oid.split(".", 1)
        it = design[(form, name)]
        if it["type"] == "text":
            assert max(len(v) for v in vals) <= it["length"], oid
        if it["type"] in ("integer", "unit"):
            assert max(len(v.lstrip("-")) for v in vals) <= it["length"], oid
    assert all(not it["required"] and it["derived_by"] is None for it in design.values())


def test_codelists_hold_every_code_of_the_data(cde, source):
    cl = {c["name"]: [e["code"] for e in c["entries"]] for c in cde["codelists"]}
    for name, codes in source["codelists"].items():
        extra = [c for c in cl[name] if c not in codes]
        assert extra == (["U"] if name == "YN" else []), name  # the one extension: IST's U = unknown in Y/N
        assert cl[name][: len(codes)] == codes
    for c in cde["codelists"]:
        assert c["source"] == {"kind": "study"}
        assert [e["order"] for e in c["entries"]] == list(range(1, len(c["entries"]) + 1))
    labels = {c["name"]: {e["code"]: e["label"] for e in c["entries"]} for c in cde["codelists"]}
    assert labels["RXHEP"]["H"] == "Medium dose (pilot coding)"
    design = _items(cde)
    for oid, vals in source["values"].items():
        it = design[tuple(oid.split(".", 1))]
        if it["type"] == "codelist":
            assert vals <= set(cl[it["codelist"]]), (oid, vals - set(cl[it["codelist"]]))


def test_units(cde):
    ucl = {u["name"]: (u["units"], u["default"]) for u in cde["unit_codelists"]}
    assert ucl == {"UNIT_AGE": ([{"code": "YEARS", "label": "years"}], "YEARS"),
                   "UNIT_HOURS": ([{"code": "HOURS", "label": "hours"}], "HOURS"),
                   "UNIT_BP": ([{"code": "MMHG", "label": "mmHg"}], "MMHG"),
                   "UNIT_DAYS": ([{"code": "DAYS", "label": "days"}], "DAYS")}
    items = _items(cde)
    assert items[("DM", "AGE")]["unit_codelist"] == "UNIT_AGE"
    assert items[("RAND", "RDELAY")]["unit_codelist"] == "UNIT_HOURS"
    assert items[("RAND", "RSBP")]["unit_codelist"] == "UNIT_BP"
    assert items[("TRT14", "ONDRUG")]["unit_codelist"] == "UNIT_DAYS"
    days = {k for k, i in items.items() if i["type"] == "unit" and i["unit_codelist"] == "UNIT_DAYS"}
    assert len(days) == 15 and ("DISCH", "FU1_RECD") in days and ("FU6", "FU2_DONE") in days
    assert all(i["precision"] == 0 for i in items.values() if i["type"] == "unit")


def test_rules_and_sds(vi, cde):
    assert [r["function"] for r in cde["rules"]] == ["range_by_unit", "range_by_unit"]
    items = _items(cde)
    for r in cde["rules"]:
        assert r["kind"] == "edit_check" and (r["target"]["form"], r["target"]["item"]) in items
    assert [p.stem for p in sorted((vi / "sds").glob("*.csv"))] == sorted(SDS)
    assert len(_csv(vi / "sds" / "Rules.csv")) == 2
    assert len(_csv(vi / "sds" / "Items.csv")) == 112
    assert len(_csv(vi / "sds" / "Schedule.csv")) == 4
    assert (vi / "variants" / "no_sds" / "cde.json").read_bytes() == (vi / "cde.json").read_bytes()


def test_rules_do_not_fire_on_the_data(source, cde):
    for r in cde["rules"]:
        (_, (lo, hi)), = r["params"]["ranges"].items()
        oid = f"{r['target']['form']}.{r['target']['item']}"
        nums = [float(v) for v in source["values"][oid]]
        assert float(lo) <= min(nums) and max(nums) <= float(hi), oid


def test_sites(vi, source):
    rows = _csv(vi / "sites.csv")
    assert list(rows[0]) == ["site", "name", "country", "tz"]
    assert len(rows) == 25 == len(source["locations"])
    by_site = {r["site"]: r for r in rows}
    for loc in source["locations"]:
        hosp = loc.removeprefix("SITE.")
        assert loc.startswith("SITE.") and hosp in by_site, loc  # the template strips "SITE."
        assert by_site[hosp]["name"] == f"IST hospital {hosp}"
    for r in rows:
        assert re.fullmatch(r"[A-Z]{3}", r["country"])
        ZoneInfo(r["tz"])


def test_vault_db_is_a_new_study_with_no_casebooks(vi):
    con = sqlite3.connect(str(vi / "vault.db"))
    meta = dict(con.execute("SELECT key, value FROM meta"))
    assert meta["study"] == "IST-1" and meta["casebook_version"] == "1"
    assert meta["cde_json"] == (vi / "cde.json").read_text(encoding="utf-8")
    assert con.execute("SELECT COUNT(*) FROM site").fetchone()[0] == 25
    for table in ("subject", "event_group", "event", "form", "item_group", "item", "attribute", "query",
                  "query_message", "vault_audit", "load_log"):
        assert con.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0] == 0, table
    con.close()
    exp = _json(vi / "EXPECTED.json")
    assert exp["vault"]["casebooks"] == 0 and exp["vault"]["per_level"]["subjects"] == 0
    assert exp["design"]["items"] == 112 and exp["design"]["sites"] == 25
    assert _json(vi / "seed.json")["master_seed"] == 2503


def test_readme_carries_the_attribution(vi):
    text = (vi / "README").read_text(encoding="utf-8")
    assert "Open Data Commons Attribution License" in text and "doi:10.7488/ds/104" in text


# --------------------------------------------------------------------------------------------
# the mapping: template r_ist_rave and rulepack r_ist@1
# --------------------------------------------------------------------------------------------
@pytest.fixture(scope="module")
def template(built):
    return _json(built[0] / "R_ist" / "template" / "r_ist_rave.json")


def test_template_header_and_structure(template, source):
    assert template["schema"] == "crucible.mapping_template.v1" and template["template"] == "r_ist_rave"
    assert template["version"] == 1 and template["source_profile"] == "rave"
    assert template["form_set"] == "IST-1" and template["rulepack"] == "r_ist@1"
    assert template["source_profile_technical_list"] == KEY_COLUMNS
    assert [s["dataset"] for s in template["structure"]] == list(source["groups"])
    for s in template["structure"]:
        assert s["form"] == s["item_group"] == s["dataset"]
        assert s["site"]["column"] == "LocationOID" and s["subject"]["column"] == "SubjectKey"
        assert s["event"] == {"column": "StudyEventOID"}
        (op,) = s["site"]["ops"]
        assert op["op"] == "regex_extract" and re.fullmatch(op["pattern"], "SITE.77")
        assert re.fullmatch(op["pattern"], "77") is None


def test_template_maps_every_source_column_once_onto_an_item(template, cde, source):
    items = _items(cde)
    columns = {ig: list(oids) for ig, oids in source["groups"].items()}
    seen: dict[tuple, int] = {}
    for e in template["entries"]:
        if e["source"].get("constant"):
            continue
        ds, col = e["source"]["dataset"], e["source"]["column"]
        # The rave reader names the column by its field OID; the full ItemOID rides beside it.
        oid = e["source"]["item_oid"]
        assert oid in columns[ds], (ds, oid)
        assert col not in KEY_COLUMNS and "." not in col and oid == f"{ds}.{col}"
        t = e["target"]
        assert (t["form"], t["item"]) in items and t["form"] == t["item_group"] == ds
        assert col == t["item"]
        col = oid
        assert "component" not in t
        seen[(ds, col)] = seen.get((ds, col), 0) + 1
    expected = {(ds, c) for ds, cols in columns.items() for c in cols}
    assert set(seen) == expected and set(seen.values()) == {1}
    assert len(expected) == 112


def test_template_ops_follow_the_design(template, cde):
    items = _items(cde)
    enums = template["enums"]
    cl = {c["name"]: {e["code"] for e in c["entries"]} for c in cde["codelists"]}
    units = {}
    for e in template["entries"]:
        t = e["target"]
        it = items[(t["form"], t["item"])]
        names = [o["op"] for o in e["ops"]]
        if e["source"].get("constant"):
            assert t["component"] == "unit" and names == ["constant"] and it["type"] == "unit"
            units[(t["form"], t["item"])] = e["ops"][0]["value"]["v"]
            continue
        assert names[0] == "trim"
        if it["type"] == "codelist":
            assert names == ["trim", "map_enum"]
            table = enums[e["ops"][1]["table"]]
            assert set(table.values()) <= cl[it["codelist"]], it["name"]
            assert set(cl[it["codelist"]]) <= set(table), it["name"]
        elif it["type"] == "date":
            assert names == ["trim", "parse_date"] and e["ops"][1]["partial"] == "un"
        elif it["type"] in ("unit", "float"):
            assert e["ops"][1]["to"] == "decimal" and e["ops"][1]["scale"] == it["precision"]
        elif it["type"] == "integer":
            assert e["ops"][1]["to"] == "int"
    unit_items = {k for k, i in items.items() if i["type"] == "unit"}
    assert set(units) == unit_items and len(unit_items) == 18
    default = {u["name"]: u["default"] for u in cde["unit_codelists"]}
    for k, v in units.items():
        assert v == default[items[k]["unit_codelist"]]
    for e in template["entries"]:  # the unit entries carry no source column
        assert not (e["source"].get("constant") and "column" in e["source"])


def test_rulepack(built, template):
    rp = built[0] / "R_ist" / "rulepack"
    manifest = _json(rp / "manifest.json")
    assert manifest["name"] == "r_ist" and manifest["version"] == 1
    assert manifest["order"] == [r["id"] for r in manifest["rules"]] == ["date-ym-un", "text-trim"]
    for r in manifest["rules"]:
        assert hashlib.sha256((rp / r["file"]).read_bytes()).hexdigest() == r["sha256"]
        assert tomllib.loads((rp / r["file"]).read_text(encoding="utf-8"))["id"] == r["id"]
    for name, digest in manifest["files"].items():
        assert hashlib.sha256((rp / name).read_bytes()).hexdigest() == digest
        tomllib.loads((rp / name).read_text(encoding="utf-8"))
    # every date rule the template names exists in the rulepack, and the year-month rule reads RDATE as three parts
    rule = tomllib.loads((rp / "rules" / "001-date-ym-un.toml").read_text(encoding="utf-8"))
    used = {r for e in template["entries"] for o in e["ops"] if o["op"] == "parse_date" for r in o["rules"]}
    assert used == {rule["id"]}
    m = re.fullmatch(rule["detect"]["pattern"].replace(r"\d{0}", ""), "1993-03")  # the empty group matches nothing
    assert m and m.groups()[:2] == ("1993", "03")
    assert rule["parse"]["unknown_parts"] == ["day"] and rule["parse"]["unknown_tokens"] == [""]


# --------------------------------------------------------------------------------------------
# determinism and the committed copy
# --------------------------------------------------------------------------------------------
def test_rebuild_is_byte_identical(built):
    a, b = built
    for rel in ["V_ist/cde.json", "V_ist/sites.csv", "V_ist/README", "V_ist/EXPECTED.json", "V_ist/seed.json",
                "V_ist/variants/no_sds/cde.json", "R_ist/template/r_ist_rave.json",
                "R_ist/rulepack/manifest.json", "R_ist/rulepack/rules/001-date-ym-un.toml"] + [
                f"V_ist/sds/{n}.csv" for n in SDS]:
        assert (a / rel).read_bytes() == (b / rel).read_bytes(), rel
    assert sqlite_dump_sha256(a / "V_ist" / "vault.db") == sqlite_dump_sha256(b / "V_ist" / "vault.db")
    assert not compare_manifests(load_manifest(a / "V_ist"),
                                 load_manifest(b / "V_ist"))


def test_committed_copy_matches_a_fresh_build(built):
    committed = TESTDATA_ROOT / "V_ist"
    if not committed.exists():
        pytest.skip("V_ist is not generated yet")
    diffs = compare_manifests(load_manifest(committed),
                              load_manifest(built[0] / "V_ist"))
    assert not diffs, diffs
    for rel in ("template/r_ist_rave.json", "rulepack/manifest.json"):
        assert (TESTDATA_ROOT / "R_ist" / rel).read_bytes() == (built[0] / "R_ist" / rel).read_bytes(), rel
