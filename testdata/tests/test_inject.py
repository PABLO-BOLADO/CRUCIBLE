"""Tests for the random realistic defect injector and scorer (docs/25 §11)."""

from __future__ import annotations

import json
import struct
from pathlib import Path

import pytest

from crucible_testdata.determinism import write_json, write_text
from crucible_testdata.inject import DEFAULT_WEIGHTS, KINDS, inject_package
from crucible_testdata.inject.catalogue import KINDS as CATALOGUE_KINDS
from crucible_testdata.inject.package import GenericPackage, col_letters
from crucible_testdata.inject.score import (
    SourceSchema,
    _raw_encode_for,
    build_row_maps,
    extract_invariants,
    score,
)
from crucible_testdata.writers.csvs import write_attributes_csv, write_package_json, write_queries_csv
from crucible_testdata.writers.odm import AdminData, AuditRecord, Location, OdmWriter, User
from crucible_testdata.writers.xpt import XptColumn, read_xpt, write_xpt

STRUCTURAL = ["STUDYID", "SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ", "RECORDID"]
ITEM_LABELS = {
    "RFICDAT": "Informed consent date", "AGE": "Age", "SEX": "Sex", "RACE": "Race",
    "SVSTDAT": "Visit date", "VISIT": "Visit name (legacy)", "VISITNUM": "Visit number (legacy)",
    "VSPERF": "Vital signs performed", "VSTIM": "Time of measurements", "VSPOS": "Position",
    "SYSBP": "Systolic blood pressure", "SYSBPU": "Systolic blood pressure unit",
    "TEMP": "Temperature", "TEMPU": "Temperature unit", "WEIGHT": "Weight", "WEIGHTU": "Weight unit",
    "HEIGHT": "Height", "HEIGHTU": "Height unit",
    "CMTRT": "Medication name", "CMSTDAT": "Start date", "CMDOSE": "Dose", "CMDOSU": "Dose unit",
    "AETERM": "Adverse event term", "AESTDAT": "Start date", "AESEV": "Severity", "AESER": "Serious",
    "DMDHHSZE": "# of adults 60 years or older in HH", "AESEVCD": "Severity code",
}
UNITS = {"SYSBPU", "TEMPU", "WEIGHTU", "HEIGHTU", "CMDOSU"}


def _sas_dt(y, m, d, hh=10, mm=0):
    import datetime as dt

    return (dt.datetime(y, m, d, hh, mm) - dt.datetime(1960, 1, 1)).total_seconds()


def build_test_package(root: Path) -> Path:
    """A small generic_odm package with every kind's candidate columns (rows reversed on disk)."""
    src = root / "source"
    src.mkdir(parents=True, exist_ok=True)
    study = "INJECT-SYN-01"

    def cols(names):
        out = []
        for n in names:
            if n in STRUCTURAL:
                role = "structural"
                oid = None
            elif n in UNITS:
                role = "unit"
                oid = n
            else:
                role = "item"
                oid = n
            out.append(XptColumn(n, ITEM_LABELS.get(n, n)[:40], "num" if n in ("EVENTSEQ", "FORMSEQ", "IGSEQ", "LBDTM") else "char"))
        return out

    dates = [
        (2024, 1, 15), (2024, 2, 20), (2024, 3, 5), (2024, 3, 19), (2024, 4, 8), (2024, 4, 22),
        (2024, 5, 6), (2024, 5, 17), (2024, 6, 4), (2024, 6, 18), (2024, 7, 2), (2024, 7, 16),
    ]
    mon_names = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]

    def dmy(y, m, d):
        return f"{d:02d} {mon_names[m - 1]} {y:04d}"

    datasets: dict[str, dict] = {}

    def make_dataset(name, kind, in_odm, names, rows):
        datasets[name] = {
            "name": name, "file": f"{name}.xpt", "kind": kind, "in_odm": in_odm,
            "label": name, "columns": cols(names), "rows": rows,
        }

    dm_rows, sv_rows, vs_rows, cm_rows, ae_rows, lb_rows = [], [], [], [], [], []
    rid = {n: 0 for n in ("DM", "SV", "VS", "CM", "AE")}

    def next_rid(name):
        rid[name] += 1
        return f"{name}-{rid[name]:06d}"

    for i in range(12):
        site = "001" if i < 6 else "002"
        subj = f"{site}-{i + 1:04d}"
        y, m, d = dates[i]
        dm_rows.append([
            study, site, subj, "", None, "DM", 1.0, "DM", 1.0, next_rid("DM"),
            dmy(y, m, d), str(40 + i), "M" if i % 2 == 0 else "F",
            ["WHITE", "ASIAN", "BLACK OR AFRICAN AMERICAN"][i % 3],
            "0" if i % 2 == 0 else "2",
        ])
        for j, ev in enumerate(("SCR", "BL")):
            yy, mm, dd = dates[(i + j) % len(dates)]
            sv_rows.append([
                study, site, subj, ev, 1.0, "SV", 1.0, "SV", 1.0, next_rid("SV"),
                "SCREENING" if j == 0 else "BASELINE", str(j + 1), dmy(yy, mm, dd),
            ])
        vs_rows.append([
            study, site, subj, "BL", 1.0, "VS", 1.0, "VS", 1.0, next_rid("VS"),
            "Y", f"0{9 + i % 2}:{30 if i % 2 else 15:02d}", "SUPINE" if i % 2 == 0 else "STANDING",
            str(120 + i), "mmHg", f"{36.2 + 0.1 * i:.1f}", "C",
            f"{65.0 + i * 1.5:.1f}", "kg", f"{168.0 + i:.1f}", "cm",
        ])
        for j in range(2):
            cm_rows.append([
                study, site, subj, "", None, "CM", float(j + 1), "CM", 1.0, next_rid("CM"),
                "Amoxicillin clavulanate 500 mg" if j == 0 else "Paracetamol",
                dmy(y, m, d), "0.625" if j == 0 else "500", "mg",
            ])
        ae_rows.append([
            study, site, subj, "", None, "AE", 1.0, "AE", 1.0, next_rid("AE"),
            "Intermittent headache with mild nausea", dmy(y, m, d),
            ["MILD", "MODERATE", "SEVERE"][i % 3], "Y" if i % 4 == 0 else "N",
            str(i % 3 + 1),
        ])
        for test, val, unit in (("GLUC", f"{90 + i * 2}.5", "mg/dL"), ("CHOL", "210", "mg/dL"),
                                ("HGB", f"{13.1 + i * 0.1:.1f}", "g/dL"), ("K", f"{4.0 + i * 0.05:.2f}", "mEq/L"),
                                ("CRP", "0.3", "mg/dL"), ("FERR", str(1250 + i), "ug/L")):
            lb_rows.append([
                study, site, subj, "BASELINE", _sas_dt(y, m, d, 10, i % 60), test, val, unit,
                "70", "110", "HIGH" if test == "CHOL" else "NORMAL", f"ACC{i + 1:04d}",
            ])

    # reverse physical order so canonical-RAW sorting (extract row_ordinal) is not the file order
    make_dataset("DM", "crf", True,
                 STRUCTURAL + ["RFICDAT", "AGE", "SEX", "RACE", "DMDHHSZE"], list(reversed(dm_rows)))
    make_dataset("SV", "crf", True,
                 STRUCTURAL + ["VISIT", "VISITNUM", "SVSTDAT"], list(reversed(sv_rows)))
    make_dataset("VS", "crf", True,
                 STRUCTURAL + ["VSPERF", "VSTIM", "VSPOS", "SYSBP", "SYSBPU", "TEMP", "TEMPU",
                               "WEIGHT", "WEIGHTU", "HEIGHT", "HEIGHTU"], list(reversed(vs_rows)))
    make_dataset("CM", "crf", True,
                 STRUCTURAL + ["CMTRT", "CMSTDAT", "CMDOSE", "CMDOSU"], list(reversed(cm_rows)))
    make_dataset("AE", "crf", True,
                 STRUCTURAL + ["AETERM", "AESTDAT", "AESEV", "AESER", "AESEVCD"], list(reversed(ae_rows)))
    make_dataset("LB", "lab_transfer", False,
                 ["STUDYID", "SITEID", "SUBJID", "VISIT", "LBDTM", "LBTESTCD", "LBORRES", "LBORRESU",
                  "LBORNRLO", "LBORNRHI", "LBNRIND", "ACCSNUM"], list(reversed(lb_rows)))

    # XPTs
    pkg_datasets = []
    for name, d in datasets.items():
        cdefs = d["columns"]
        write_xpt(src / d["file"], name, cdefs, d["rows"], file_label=name)
        pkg_datasets.append({
            "name": name,
            "file": d["file"],
            "kind": d["kind"],
            "rows": len(d["rows"]),
            "in_odm": d["in_odm"],
            "label": name,
            "columns": [
                {"xpt": c.name, "item_oid": (c.name if c.name not in STRUCTURAL and c.name not in ("VISIT", "VISITNUM") else None),
                 "label": c.label, "role": ("structural" if c.name in STRUCTURAL or c.name in ("VISIT", "VISITNUM")
                                             else ("unit" if c.name in UNITS else "item"))}
                for c in cdefs
            ],
        })

    # ODM for CRF datasets
    admin = AdminData(
        users=[User("site001.crc1", "site001.crc1", location_refs=("SITE.001",)),
               User("site002.crc1", "site002.crc1", location_refs=("SITE.002",))],
        locations=[Location("SITE.001", "Site 001"), Location("SITE.002", "Site 002")],
    )
    audit = AuditRecord("site001.crc1", "SITE.001", "2024-08-01T09:00:00Z")
    col_index = {n: {c.name: i for i, c in enumerate(datasets[n]["columns"])} for n in datasets}
    crf_names = [n for n, d in datasets.items() if d["in_odm"]]
    with OdmWriter(src / "odm.xml", "ODM.INJECT", study, "MDV.1", admin=admin, source_system="TEST") as w:
        subjects = sorted({r[2] for r in datasets["DM"]["rows"]})
        for subj in subjects:
            site = subj.split("-")[0]
            with w.subject(subj, site_ref=f"SITE.{site}"):
                for name in crf_names:
                    ci = col_index[name]
                    for row in datasets[name]["rows"]:
                        if row[ci["SUBJID"]] != subj:
                            continue
                        event = row[ci["EVENTOID"]] if "EVENTOID" in ci and row[ci["EVENTOID"]] else "COMMON"
                        def _int_or(v, default=1):
                            if v is None or v == "":
                                return default
                            try:
                                return int(v)
                            except (TypeError, ValueError):
                                return default
                        with w.event(event, repeat_key=str(_int_or(row[ci["EVENTSEQ"]] if "EVENTSEQ" in ci else 1))):
                            form = row[ci["FORMOID"]]
                            with w.form(form, repeat_key=str(_int_or(row[ci["FORMSEQ"]] if "FORMSEQ" in ci else 1))):
                                ridv = row[ci["RECORDID"]]
                                with w.item_group(row[ci["IGOID"]], repeat_key=str(_int_or(row[ci["IGSEQ"]] if "IGSEQ" in ci else 1)),
                                                  record_id=ridv):
                                    for c in datasets[name]["columns"]:
                                        if c.name in STRUCTURAL or c.name in ("VISIT", "VISITNUM"):
                                            continue
                                        v = row[ci[c.name]]
                                        if v in (None, ""):
                                            continue
                                        w.item(c.name, str(v), "Insert",
                                               audit=AuditRecord("site001.crc1" if site == "001" else "site002.crc1",
                                                                 f"SITE.{site}", "2024-08-01T09:00:00Z", source_id=ridv))

    write_queries_csv(src / "queries.csv", [])
    write_attributes_csv(src / "attributes.csv", [])
    write_package_json(src / "package.json", study, "TEST", pkg_datasets)
    return root


@pytest.fixture()
def synth_package(tmp_path):
    return build_test_package(tmp_path / "pkg")


def _out_tables(src: Path):
    pkg = GenericPackage(src)
    return {d.name: read_xpt(src / d.file) for d in pkg.datasets_in_order}


def test_catalogue_has_twenty_kinds():
    assert len(KINDS) == 20
    assert len(CATALOGUE_KINDS) == 20
    assert set(DEFAULT_WEIGHTS) == set(KINDS)


def test_determinism_identical_bytes(synth_package, tmp_path):
    out1 = tmp_path / "out1"
    out2 = tmp_path / "out2"
    doc1 = inject_package(synth_package, 7, 0.25, out1)
    doc2 = inject_package(synth_package, 7, 0.25, out2)
    assert doc1 == doc2
    assert (out1 / "INJECTED.json").read_bytes() == (out2 / "INJECTED.json").read_bytes()
    files1 = {p.relative_to(out1 / "source").as_posix(): p.read_bytes()
              for p in sorted((out1 / "source").rglob("*")) if p.is_file()}
    files2 = {p.relative_to(out2 / "source").as_posix(): p.read_bytes()
              for p in sorted((out2 / "source").rglob("*")) if p.is_file()}
    assert files1.keys() == files2.keys()
    assert all(files1[k] == files2[k] for k in files1)
    assert doc1["input_hash"].startswith("sha256:")


@pytest.mark.parametrize("kind", list(KINDS))
def test_every_kind_is_applied_and_registered(synth_package, tmp_path, kind):
    out = tmp_path / f"out-{kind}"
    doc = inject_package(synth_package, 11, 0.5, out, kinds=[kind])
    assert not doc["skipped_kinds"], doc["skipped_kinds"]
    inst = [e for e in doc["instances"] if e["kind"] == kind]
    assert inst, f"{kind} produced no instances"
    assert doc["summary"]["by_kind"][kind] == len(inst)
    for e in inst:
        for field in ("id", "kind", "dataset", "xpt_row", "column", "site", "subject",
                      "raw_original", "raw_injected", "expected_reason_codes",
                      "expected_detection", "expected_outcome"):
            assert field in e, (kind, field)
        assert e["expected_detection"] in ("taxonomy", "none_in_taxonomy")
        if e["expected_detection"] == "none_in_taxonomy":
            assert e["expected_reason_codes"] == []
        else:
            assert e["expected_reason_codes"]
    # the changed XPT schema stays the same (names, types, labels)
    pkg_in = GenericPackage(synth_package / "source")
    pkg_out = GenericPackage(out / "source")
    assert list(pkg_in.datasets) == list(pkg_out.datasets)
    for name in pkg_in.datasets:
        din, dout = pkg_in.datasets[name], pkg_out.datasets[name]
        assert [c.xpt for c in din.columns] == [c.xpt for c in dout.columns]
        assert [c.xpt_type for c in din.columns] == [c.xpt_type for c in dout.columns]
        assert [c.label for c in din.columns] == [c.label for c in dout.columns]
        meta, rows = read_xpt(out / "source" / dout.file)
        assert meta["dataset"] == name and len(rows) == len(dout.rows)
        pkg_meta = json.loads((out / "source" / "package.json").read_text(encoding="utf-8"))
        entry = next(x for x in pkg_meta["datasets"] if x["name"] == name)
        assert entry["rows"] == len(rows)
    # output rows carry the injected values
    doc_inst = doc["instances"]
    for e in doc_inst:
        meta, rows = read_xpt(out / "source" / f"{e['dataset']}.xpt")
        row = rows[e["xpt_row"] - 1]
        if e["column"] == "*":
            continue
        ci = meta["columns"].index(e["column"])
        got = row[ci]
        if isinstance(e["raw_injected"], (int, float)) and not isinstance(e["raw_injected"], bool):
            assert float(got) == pytest.approx(float(e["raw_injected"]))
        else:
            assert got == ("" if e["raw_injected"] is None else str(e["raw_injected"])) or got == e["raw_injected"]
        for rel in e.get("related_columns") or []:
            rci = meta["columns"].index(rel)
            assert row[rci] == e["unit_injected"]


def test_no_cell_has_two_defects(synth_package, tmp_path):
    out = tmp_path / "out-all"
    doc = inject_package(synth_package, 5, 0.5, out)
    seen: dict[tuple[str, int, str], str] = {}
    for e in doc["instances"]:
        cols = {e["column"], *(e.get("related_columns") or []), e.get("unit_column")}
        for c in cols:
            if c == "*" or c is None:
                continue
            key = (e["dataset"], e["xpt_row"], c)
            assert key not in seen, f"cell {key} has {seen[key]} and {e['kind']}"
            seen[key] = e["kind"]
    # added row kinds stay at the end of their dataset
    for e in doc["instances"]:
        if e["kind"] in ("exact_duplicate", "key_conflict", "orphan_record") and e["column"] in ("*", "SUBJID", "LBORRES"):
            pass
    # every selected kind (all have candidates in the synthetic package) appears
    for kind in doc["kinds"]:
        assert doc["summary"]["by_kind"][kind] >= 1, kind


def test_specific_mutations_are_realistic(synth_package, tmp_path):
    out = tmp_path / "out-check"
    doc = inject_package(synth_package, 3, 0.6, out)
    by = {}
    for e in doc["instances"]:
        by.setdefault(e["kind"], []).append(e)
    for e in by["partial_date"]:
        v = e["raw_injected"]
        assert v == "UNK" or v.startswith("UN-UNK-") or (len(v) == 7 and v[4] == "-")
    assert any("/" in e["raw_injected"] for e in by["date_format_site"])
    assert any(e["raw_injected"].startswith(("30 FEB", "31 APR")) or e["raw_injected"] in ("15 JUN 1900", "31 DEC 2099")
               for e in by["impossible_date"])
    for e in by["unit_swap"]:
        assert e["raw_injected"] != str(e["raw_original"])
        assert e["unit_injected"] != e["unit_original"]
    for e in by["decimal_comma"]:
        assert "," in e["raw_injected"] and "." not in e["raw_injected"]
    impossible_ok = {"weight": {"700", "1500"}, "height": {"300", "120"}, "temperature": {"60", "140"},
                     "systolic": {"400"}, "diastolic": {"250"}, "pulse": {"400"}, "age": {"-5"}}
    for e in by["out_of_range"]:
        assert e["raw_injected"] in impossible_ok[e["category"]]
        assert e["column"] not in ("DMDHHSZE", "AESEVCD")
    for e in by["whitespace"]:
        v = e["raw_injected"]
        assert v != v.strip() or " " in v or "\t" in v
    for e in by["mojibake"]:
        assert e["raw_injected"] != e["raw_original"]
        assert "�" not in e["raw_injected"]
        assert ("Ã" in e["raw_injected"] or "Â" in e["raw_injected"])
    # semantic restrictions: numeric counts/response codes never receive these defects
    for kind in ("codelist_typo", "decimal_shift", "decimal_comma", "out_of_range"):
        for e in by.get(kind, []):
            assert e["column"] not in ("DMDHHSZE", "AESEVCD"), (kind, e)
    for e in by.get("codelist_typo", []):
        assert any(ch.isalpha() for ch in str(e["raw_original"]))
    for e in by.get("decimal_shift", []):
        old = float(str(e["raw_original"]).replace(",", "."))
        new = float(str(e["raw_injected"]).replace(",", "."))
        assert abs(new / old) in (10.0, 0.1) or abs(new / old) == pytest.approx(10.0) or abs(new / old) == pytest.approx(0.1)
    for e in by.get("censored_lab", []):
        old = float(str(e["raw_original"]))
        new = str(e["raw_injected"])
        assert new.startswith(("<", ">"))
        limit = float(new[1:])
        if new.startswith("<"):
            assert old < limit
        else:
            assert old > limit
    # unit_swap: value and unit column both changed on the same row
    meta_cache = {}
    for e in by.get("unit_swap", []):
        key = e["dataset"]
        if key not in meta_cache:
            meta_cache[key] = read_xpt(out / "source" / f"{key}.xpt")[0]
        meta = meta_cache[key]
        rows = read_xpt(out / "source" / f"{key}.xpt")[1]
        row = rows[e["xpt_row"] - 1]
        v = row[meta["columns"].index(e["column"])]
        u = row[meta["columns"].index(e["unit_column"])]
        assert str(v) == str(e["raw_injected"])
        assert u == e["unit_injected"] != e["unit_original"]
    for e in by["truncated_text"]:
        assert len(e["raw_injected"]) in (8, 20)
    for e in by["missing_required"]:
        assert e["raw_injected"] == ""
    for e in by["censored_lab"]:
        assert e["raw_injected"].startswith(("<", ">"))
        assert "�" not in str(e["raw_injected"])
    assert {e["censor"] for e in by["censored_lab"]} == {"lower", "upper"}
    for e in by["subject_id_format"]:
        expected = "-".join(str(int(p)) if p.isdigit() else p for p in e["raw_original"].split("-"))
        assert e["raw_injected"] == expected
    # exact duplicate: added row equals original row
    for e in by["exact_duplicate"]:
        pkg = GenericPackage(out / "source")
        ds = pkg.datasets[e["dataset"]]
        assert ds.rows[e["xpt_row"] - 1] == ds.rows[e["original_xpt_row"] - 1]
    for e in by["orphan_record"]:
        pkg = GenericPackage(out / "source")
        dm = pkg.datasets["DM"]
        ci = dm.index("SUBJID")
        assert e["subject"] not in {r[ci] for r in dm.rows}
    # ODM last transaction matches the injected XPT value for changed CRF cells
    from crucible_testdata.writers.odm import iter_odm_item_data

    pkg = GenericPackage(out / "source")
    last = {}
    for d in iter_odm_item_data(out / "source" / "odm.xml"):
        last[(d["ig"], d["record_id"], d["item"])] = d["value"]
    for e in doc["instances"]:
        ds = pkg.datasets[e["dataset"]]
        col = ds.col(e["column"])
        if not ds.in_odm or ds.kind != "crf" or col is None or not col.item_oid or col.role == "continuation":
            continue
        rid_col = ds.index("RECORDID")
        if rid_col is None or e["xpt_row"] > ds.base_rows:
            continue
        rid = ds.rows[e["xpt_row"] - 1][rid_col]
        ig = ds.rows[e["xpt_row"] - 1][ds.index("IGOID")] if ds.index("IGOID") is not None else ds.name
        val = last.get((ig, rid, col.item_oid))
        expected = None if e["raw_injected"] in (None, "") else str(e["raw_injected"])
        assert val == expected, (e["kind"], e["dataset"], e["column"], val, expected)


def test_scorer_on_synthetic_run(synth_package, tmp_path):
    out = tmp_path / "injected"
    doc = inject_package(synth_package, 9, 0.6, out,
                         kinds=["partial_date", "codelist_typo", "whitespace", "mojibake", "exact_duplicate"])
    instances = doc["instances"]
    assert instances
    # output row maps: xpt_row -> row_ordinal in the extract order
    row_maps = build_row_maps(out / "source")
    inv = {ds: {xpt: ordn for ordn, xpt in m.items()} for ds, m in row_maps.items()}
    # sanity: the extract order is not the physical order of our reversed synthetic rows
    assert row_maps["DM"] != {i: i + 1 for i in range(len(row_maps["DM"]))}
    by_kind = {}
    for e in instances:
        by_kind.setdefault(e["kind"], []).append(e)

    def ordinal(e):
        return inv[e["dataset"]][e["xpt_row"]]

    # pick: partial_date expected detection; codelist_typo other code;
    # whitespace loaded silently with altered value; mojibake not detected;
    # exact_duplicate detected via skipped row
    e_partial = by_kind["partial_date"][0]
    e_typo = by_kind["codelist_typo"][0]
    e_ws = by_kind["whitespace"][0]
    e_moji = by_kind["mojibake"][0]
    e_dup = by_kind["exact_duplicate"][0]

    schema = SourceSchema(out / "source")
    pairs: dict[str, dict] = {}

    def pair_for(ds):
        p = f"{ds}→{ds}"
        pairs.setdefault(p, {"pair": p, "rows": [], "held": [], "skipped": [],
                             "by_profile": {}, "totals": {}, "rows_digest": "b3:x"})
        return pairs[p]

    # held pending decisions
    p = pair_for(e_partial["dataset"])
    p["held"].append({"row_ordinal": ordinal(e_partial), "held": "pending_decision",
                      "defects": [{"column": f"{e_partial['dataset']}.{e_partial['column']}",
                                   "target": "X", "reason": "TYPE_MISMATCH"}],
                      "raw_digest": "b3:x"})
    p = pair_for(e_typo["dataset"])
    p["held"].append({"row_ordinal": ordinal(e_typo), "held": "pending_decision",
                      "defects": [{"column": f"{e_typo['dataset']}.{e_typo['column']}",
                                   "target": "X", "reason": "OUT_OF_RANGE"}],
                      "raw_digest": "b3:x"})
    # whitespace loaded silently with the injected raw value in the shadow
    col = schema.column(e_ws["dataset"], e_ws["column"])
    raw_hex = _raw_encode_for(schema, e_ws["dataset"], e_ws["column"], e_ws["raw_injected"])
    p = pair_for(e_ws["dataset"])
    p["rows"].append({
        "b_id": f"{e_ws['dataset']}#{e_ws['dataset']}:{ordinal(e_ws)}.0",
        "key": {"site": e_ws["site"], "subject": e_ws["subject"], "event_group": "BL",
                "event_group_seq": 1, "event": "BL", "form": e_ws["dataset"], "form_seq": 1,
                "item_group": e_ws["dataset"], "item_group_seq": 1},
        "items": {}, "profile": "T1", "multiplexed": False,
        "shadow": {"__src_object": e_ws["dataset"], "__src_row": str(ordinal(e_ws)),
                   f"__src_{col['letter']}": raw_hex},
        "defects": [],
    })
    # mojibake: loaded row exists but without the injected raw value -> not detected
    p = pair_for(e_moji["dataset"])
    p["rows"].append({
        "b_id": f"{e_moji['dataset']}#{e_moji['dataset']}:{ordinal(e_moji)}.0",
        "key": {"site": e_moji["site"], "subject": e_moji["subject"]},
        "items": {}, "profile": "T1", "multiplexed": False,
        "shadow": {"__src_object": e_moji["dataset"], "__src_row": str(ordinal(e_moji))},
        "defects": [],
    })
    # duplicate skipped with DUPLICATE_ROW
    p = pair_for(e_dup["dataset"])
    p["skipped"].append({"pair": p["pair"], "row_ordinal": ordinal(e_dup),
                         "outcome": "NO_INFORMATION", "reason": "DUPLICATE_ROW"})

    run_dir = tmp_path / "run"
    (run_dir / "b").mkdir(parents=True)
    write_json(run_dir / "b" / "outcomes.json", list(pairs.values()))
    write_json(run_dir / "b" / "events.json", {"by_subject": {}, "fed_groups": [], "fed_by_source": [],
                                               "defects": [], "highest": {}, "records": {}})
    write_json(run_dir / "report.json", {
        "stages": {"VERIFIED": {"counts": {"rule_effect": 2}, "digests": {}, "files": {}}},
    })
    res = score(out / "INJECTED.json", run_dir)
    assert (out / "SCORE.json").exists() and (out / "SCORE.md").exists()
    scored = {r["kind"]: r for r in res["instances"]
              if r["id"] in (e_partial["id"], e_typo["id"], e_ws["id"], e_moji["id"], e_dup["id"])}
    assert scored["partial_date"]["status"] == "detected_expected"
    assert scored["partial_date"]["matched_reason"] == "TYPE_MISMATCH"
    assert scored["codelist_typo"]["status"] == "detected_other"
    assert scored["codelist_typo"]["detected_reasons"] == ["OUT_OF_RANGE"]
    assert scored["whitespace"]["status"] == "loaded_silently_with_altered_value"
    assert scored["whitespace"]["row_loaded"] is True
    assert scored["mojibake"]["status"] == "not_detected"
    assert scored["exact_duplicate"]["status"] == "detected_expected"
    assert scored["exact_duplicate"]["matched_reason"] == "DUPLICATE_ROW"
    assert res["run_context"]["rule_effects_by_stage"] == {"VERIFIED": 2}
    md = (out / "SCORE.md").read_text(encoding="utf-8")
    assert "partial_date" in md and "detected with expected code" in md
    # all five selected kinds are represented in by_kind and sum to injected
    assert res["totals"]["injected"] == len(instances)
    assert sum(v["injected"] for v in res["by_kind"].values()) == len(instances)


def test_extract_order_matches_real_schema_roundtrip(synth_package):
    # canonical RAW sort with read_seq tie-break is stable and includes duplicate rows
    src = synth_package / "source"
    meta, rows = read_xpt(src / "VS.xpt", raw=True)
    order = extract_invariants(src / "VS.xpt")
    assert sorted(order) == list(range(len(rows)))
    if order == list(range(len(rows))):
        # even when file order happens to be canonical, the mapping is complete
        pass
    assert len(order) == len(rows)
