"""N_nhanes against docs/25 §5A and §6 (real NHANES 2017-2018 data, synthetic visit layer, seeded defects).

Most tests read the generated ``testdata/N_nhanes`` folder and are skipped when its regenerated-only parts
(``upstream/``, ``source/``) are absent (run ``python -m crucible_testdata N_nhanes`` first). The tests that
need no download (lock file, helpers, committed expectations) always run. ``test_rebuild_is_identical``
rebuilds the whole set into a temporary folder (about 10 s).
"""

import csv
import datetime as dt
import hashlib
import json
import re

import pytest

from crucible_testdata import sets
from crucible_testdata.manifest import compare_manifests, load_manifest
from crucible_testdata.paths import TESTDATA_ROOT
from crucible_testdata.writers.odm import iter_odm_item_data
from crucible_testdata.writers.xpt import read_xpt

ROOT = TESTDATA_ROOT / "N_nhanes"
SRC = ROOT / "source"
VAR = ROOT / "variants" / "seeded_defects"
FILES = {"DEMO_J": "DM", "BPX_J": "VS", "BMX_J": "VS", "CBC_J": "LB", "BIOPRO_J": "LB", "RXQ_RX_J": "CM",
         "MCQ_J": "MH"}
INPUT_ROWS = {"DEMO_J": 9254, "BPX_J": 8704, "BMX_J": 8704, "CBC_J": 8366, "BIOPRO_J": 6401, "RXQ_RX_J": 19643,
              "MCQ_J": 8897}

needs_build = pytest.mark.skipif(not (SRC / "odm.xml").exists() or not (VAR / "source" / "odm.xml").exists()
                                 or not (ROOT / "upstream").exists(), reason="N_nhanes not generated locally")


def _load(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


@pytest.fixture(scope="module")
def expected():
    return _load(ROOT / "EXPECTED.json")


@pytest.fixture(scope="module")
def defects():
    return _load(VAR / "defects.json")


@pytest.fixture(scope="module")
def raw():
    from crucible_testdata.sets.n_nhanes.convert import read_raw
    from crucible_testdata.sets.n_nhanes.upstream import ensure_files

    return read_raw(ensure_files(fetch=False))


def _table(src, name):
    meta, rows = read_xpt(src / f"{name}.xpt")
    cols = meta["columns"]
    return cols, [dict(zip(cols, r)) for r in rows]


# ---------------------------------------------------------------------------------------------------------
# no download needed
# ---------------------------------------------------------------------------------------------------------
def test_set_is_registered():
    assert sets.SETS["N_nhanes"] == "crucible_testdata.sets.n_nhanes"
    assert "N_nhanes" in sets.available()
    mod = sets.get("N_nhanes")
    assert mod.SET_NAME == "N_nhanes" and "upstream" in mod.REGENERATED_ONLY and "source" in mod.REGENERATED_ONLY


def test_lock_file_is_pinned():
    lock = _load(ROOT / "UPSTREAM.lock.json")
    assert lock["format"] == "crucible-upstream-lock" and lock["set"] == "N_nhanes" and lock["cycle"] == "2017-2018"
    assert lock["source"] == "https://wwwn.cdc.gov/nchs/nhanes/"
    assert lock["data_user_agreement"] == "https://www.cdc.gov/nchs/policy/data-user-agreement.html"
    assert {f["name"]: f["dataset"] for f in lock["files"]} == FILES
    for f in lock["files"]:
        assert f["url"] == f"{lock['base_url']}/{f['name']}.xpt" and f["url"].startswith("https://wwwn.cdc.gov/")
        assert re.fullmatch(r"[0-9a-f]{64}", f["sha256"]) and f["bytes"] > 0


def test_lock_matches_upstream_module():
    from crucible_testdata.sets.n_nhanes import upstream

    lock = _load(ROOT / "UPSTREAM.lock.json")
    assert tuple((f["name"], f["dataset"]) for f in lock["files"]) == upstream.FILES
    assert upstream.lock_path() == ROOT / "UPSTREAM.lock.json"
    entry = upstream.upstream_manifest_entry()
    assert [f["sha256"] for f in entry["files"]] == [f["sha256"] for f in lock["files"]]


def test_helpers():
    from crucible_testdata.sets.n_nhanes.convert import split_label
    from crucible_testdata.sets.n_nhanes.defects import _nudge, _times_ten, _transposed

    assert split_label("Albumin, refrigerated serum (g/dL)") == ("Albumin, refrigerated serum", "g/dL")
    assert split_label("ALT Comment Code") == ("ALT Comment Code", "")
    assert split_label("Lymphocyte percent (%)") == ("Lymphocyte percent", "%")
    assert _times_ten("13.9") == "139" and _times_ten("0.5") == "5" and _times_ten("33") == "330"
    assert _nudge("0.4") == "0.6" and _nudge("75") == "77"
    assert _transposed("93719", {"93719"}) == "93791"
    assert _transposed("93719", {"93719", "93791"}) == "93179"
    assert _transposed("90000", set()) == "09000"


def test_visit_dates_are_seeded_and_in_the_period():
    from crucible_testdata.seeds import Seeds
    from crucible_testdata.sets.n_nhanes.common import MASTER_SEED, SET_NAME
    from crucible_testdata.sets.n_nhanes.history import WINDOWS, visit_dates

    demo = {93703: {"RIDEXMON": 2.0}, 93704: {"RIDEXMON": 1.0}, 93705: {"RIDEXMON": None}}
    a = visit_dates(demo, Seeds(SET_NAME, master=MASTER_SEED))
    assert a == visit_dates(demo, Seeds(SET_NAME, master=MASTER_SEED))
    for seqn, (d0, d1) in a.items():
        assert 1 <= (d1 - d0).days <= 28
        lo, hi = WINDOWS[2] if demo[seqn]["RIDEXMON"] == 2.0 else WINDOWS[1] if demo[seqn]["RIDEXMON"] == 1.0 \
            else (min(w[0] for w in WINDOWS.values()), max(w[1] for w in WINDOWS.values()))
        assert lo <= d0 <= hi


def test_committed_expectations(expected):
    assert expected["set"] == "N_nhanes" and "design_sha256" not in expected
    assert expected["study"]["subjects"] == expected["subjects"]["count"] == 300
    assert expected["subjects"]["sites"] == len(expected["subjects"]["per_site"]) == 30
    assert sum(expected["subjects"]["per_site"].values()) == 300
    assert expected["source"]["input_rows"] == INPUT_ROWS
    rows = {k: v["rows"] for k, v in expected["source"]["datasets"].items()}
    assert set(rows) == {"DM", "SV", "VS", "LB", "CM", "MH"}
    assert rows["DM"] == rows["VS"] == rows["MH"] == 300 and rows["SV"] == 600
    assert expected["gate1"] == {"stops": [], "duplicate_rows": 0}
    odm = expected["source"]["odm"]
    assert odm["subjects"] == 300 and odm["updates"] == 500 and odm["item_data"] == odm["audit_records"]
    assert expected["source"]["queries"]["threads"] == 60
    syn = expected["synthetic_additions"]
    assert "no calendar date" in syn["what"] and syn["audit_updates"] == 500
    mess = expected["real_mess"]
    assert mess["age_top_coded"]["max"] == 80 and mess["age_top_coded"]["cells_at_max"] > 0
    assert all(v for v in mess["sentinel_codes"].values())
    assert set(mess["wide_repeated_readings"]) == {f"BPX{k}{n}" for k in ("SY", "DI") for n in "1234"}
    assert "public domain" in expected["attribution"] and "Data User Agreement" in expected["attribution"]


def test_defects_document_is_consistent(expected, defects):
    assert [c["id"] for c in defects["catalogue"]] == [f"NN-0{i}" for i in range(1, 7)]
    v = expected["variants"]["seeded_defects"]
    assert v["defect_ids"] == [c["id"] for c in defects["catalogue"]]
    assert v["instances"] == len(defects["instances"]) and v["cells"] == sum(len(x["cells"]) for x in defects["instances"])
    # every injected defect sits on a different cell
    seen = set()
    for x in defects["instances"]:
        for c in x["cells"]:
            key = (c["dataset"], c["xpt_row"], c["column"])
            assert key not in seen, key
            seen.add(key)
    assert set(defects["totals"]) == {c["id"] for c in defects["catalogue"]}
    vocab = {"DUPLICATE_ROW", "AMBIGUOUS_FORMAT", "ORPHAN_REFERENCE", "KEY_CONFLICT", None}
    assert {x["reason_code"] for x in defects["instances"]} <= vocab
    by = {i: [x for x in defects["instances"] if x["id"] == i] for i in defects["totals"]}
    assert len(by["NN-01"]) == 4 and len(by["NN-04"]) == 2 and len(by["NN-06"]) == 2
    assert by["NN-02"][0]["site"] != by["NN-03"][0]["site"]
    assert by["NN-02"][0]["ambiguous_cells"] + by["NN-02"][0]["unambiguous_cells"] == len(by["NN-02"][0]["cells"])


def test_readme_says_what_is_synthetic():
    text = (ROOT / "README").read_text(encoding="utf-8")
    for needle in ("SYNTHETIC", "NO calendar date", "public domain", "NCHS Data User Agreement",
                   "https://wwwn.cdc.gov/nchs/nhanes/", "https://www.cdc.gov/nchs/policy/data-user-agreement.html",
                   "Never committed"):
        assert needle in text, needle


# ---------------------------------------------------------------------------------------------------------
# the generated package
# ---------------------------------------------------------------------------------------------------------
@needs_build
def test_upstream_hashes_match_lock():
    lock = _load(ROOT / "UPSTREAM.lock.json")
    for f in lock["files"]:
        p = ROOT / "upstream" / f["name"] / f"{f['name']}.xpt"
        data = p.read_bytes()
        assert hashlib.sha256(data).hexdigest() == f["sha256"] and len(data) == f["bytes"], f["name"]


@needs_build
def test_subjects_are_the_first_300_seqn_in_demo_bpx_cbc(raw):
    common = sorted({int(r["SEQN"]) for r in raw["DEMO_J"].rows} & {int(r["SEQN"]) for r in raw["BPX_J"].rows}
                    & {int(r["SEQN"]) for r in raw["CBC_J"].rows})[:300]
    _, dm = _table(SRC, "DM")
    assert [int(r["SUBJID"]) for r in sorted(dm, key=lambda r: int(r["SUBJID"]))] == common
    assert all(re.fullmatch(r"\d{3}-[12]", r["SITEID"]) for r in dm)
    demo = {int(r["SEQN"]): r for r in raw["DEMO_J"].rows}
    for r in dm:
        d = demo[int(r["SUBJID"])]
        assert r["SITEID"] == f"{int(d['SDMVSTRA'])}-{int(d['SDMVPSU'])}"


@needs_build
def test_measured_values_are_the_published_ones(raw):
    """Every item of DM, VS, CM and MH equals the NHANES value as text; LB has one row per non-missing value."""
    def text(f, row, c):
        return raw[f].text(row, c)

    _, dm = _table(SRC, "DM")
    demo = {int(r["SEQN"]): r for r in raw["DEMO_J"].rows}
    for r in dm:
        d = demo[int(r["SUBJID"])]
        for c in raw["DEMO_J"].columns[1:]:
            assert r[c] == text("DEMO_J", d, c), (r["SUBJID"], c)
    _, vs = _table(SRC, "VS")
    bpx = {int(r["SEQN"]): r for r in raw["BPX_J"].rows}
    bmx = {int(r["SEQN"]): r for r in raw["BMX_J"].rows}
    for r in vs:
        s = int(r["SUBJID"])
        for f, src in (("BPX_J", bpx), ("BMX_J", bmx)):
            for c in raw[f].columns[1:]:
                assert r[c] == (text(f, src[s], c) if s in src else ""), (s, c)
    _, mh = _table(SRC, "MH")
    mcq = {int(r["SEQN"]): r for r in raw["MCQ_J"].rows}
    for r in mh:
        for c in raw["MCQ_J"].columns[1:]:
            assert r[c] == text("MCQ_J", mcq[int(r["SUBJID"])], c)
    _, cm = _table(SRC, "CM")
    want = sorted((int(r["SEQN"]), tuple(text("RXQ_RX_J", r, c) for c in raw["RXQ_RX_J"].columns[1:]))
                  for r in raw["RXQ_RX_J"].rows if int(r["SEQN"]) in demo and int(r["SEQN"]) in {int(x["SUBJID"]) for x in dm})
    got = sorted((int(r["SUBJID"]), tuple(r[c] for c in raw["RXQ_RX_J"].columns[1:])) for r in cm)
    assert got == want
    _, lb = _table(SRC, "LB")
    subj = {int(r["SUBJID"]) for r in dm}
    n = 0
    for f in ("CBC_J", "BIOPRO_J"):
        for r in raw[f].rows:
            if int(r["SEQN"]) in subj:
                n += sum(1 for c in raw[f].columns[1:] if r[c] is not None)
    assert len(lb) == n
    by = {(r["SUBJID"], r["LBTESTCD"]): r for r in lb}
    cbc = {int(r["SEQN"]): r for r in raw["CBC_J"].rows}
    checked = 0
    for s in sorted(subj):
        v = cbc[s]["LBXHGB"]
        assert ((str(s), "LBXHGB") in by) == (v is not None)       # a missing value is a missing row
        if v is not None:
            assert by[(str(s), "LBXHGB")]["LBORRES"] == text("CBC_J", cbc[s], "LBXHGB")
            assert by[(str(s), "LBXHGB")]["LBORRESU"] == "g/dL"
            checked += 1
    assert checked > 200


@needs_build
def test_age_is_top_coded_and_sentinels_are_kept(expected):
    _, dm = _table(SRC, "DM")
    ages = [int(r["RIDAGEYR"]) for r in dm if r["RIDAGEYR"]]
    assert max(ages) == 80 and sum(1 for a in ages if a == 80) == expected["real_mess"]["age_top_coded"]["cells_at_max"]
    sent = expected["real_mess"]["sentinel_codes"]
    assert sent["DM.INDHHIN2"]["77"] == sum(1 for r in dm if r["INDHHIN2"] == "77") > 0
    _, cm = _table(SRC, "CM")
    assert sent["CM.RXDDAYS"]["99999"] == sum(1 for r in cm if r["RXDDAYS"] == "99999") > 0
    assert {r["RIAGENDR"] for r in dm} == {"1", "2"}                 # numeric-coded categorical, no labels
    _, vs = _table(SRC, "VS")
    assert sum(1 for r in vs if r["BPXSY4"]) == expected["real_mess"]["wide_repeated_readings"]["BPXSY4"]


@needs_build
@pytest.mark.parametrize("src", [SRC, VAR / "source"], ids=["real", "seeded_defects"])
def test_package_is_well_formed(src):
    pkg = _load(src / "package.json")
    assert pkg["profile"] == "generic_odm" and pkg["format"] == "crucible-generic-odm-package"
    assert [d["name"] for d in pkg["datasets"]] == ["DM", "SV", "VS", "LB", "CM", "MH"]
    for d in pkg["datasets"]:
        meta, rows = read_xpt(src / d["file"])
        assert meta["dataset"] == d["name"] and meta["columns"] == [c["xpt"] for c in d["columns"]]
        assert len(rows) == d["rows"]
        assert (d["kind"] == "crf") == d["in_odm"]
        assert all(len(c) <= 8 and len(l) <= 40 for c, l in zip(meta["columns"], meta["labels"]))
    with open(src / "queries.csv", encoding="utf-8", newline="") as f:
        q = list(csv.DictReader(f))
    threads = {}
    for r in q:
        threads.setdefault(r["QUERYID"], []).append(r)
    assert len(threads) == 60 and sum(1 for t in threads.values() if t[0]["LEVEL"] == "FORM") == 3
    for t in threads.values():
        t.sort(key=lambda r: int(r["MSGSEQ"]))
        assert t[0]["STATUS"] == "OPEN" and 1 <= len(t) <= 4


@needs_build
@pytest.mark.parametrize("src", [SRC, VAR / "source"], ids=["real", "seeded_defects"])
def test_odm_last_transaction_equals_xpt(src):
    """The ODM holds each record once; its last transaction of every item equals the XPT value (no BP-29-like gap)."""
    xpt = {}
    for name in ("DM", "SV", "VS", "CM", "MH"):
        cols, rows = _table(src, name)
        meta, _ = read_xpt(src / f"{name}.xpt")
        for r in rows:
            xpt[(name, r["RECORDID"])] = r
    last, n_ins, n_upd, record_ids = {}, 0, 0, set()
    for d in iter_odm_item_data(src / "odm.xml"):
        key = (d["ig"], d["record_id"])
        record_ids.add(key)
        last[(key, d["item"])] = d["value"]
        n_ins += d["transaction_type"] == "Insert"
        n_upd += d["transaction_type"] == "Update"
        assert d["audit"] is not None
    assert {k for k in record_ids} == set(xpt)
    for ((ig, rid), item), value in last.items():
        assert xpt[(ig, rid)][item] == value, (ig, rid, item)
    non_empty = sum(1 for (ig, rid), row in xpt.items() for c, v in row.items()
                    if v != "" and c not in ("STUDYID", "SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ",
                                             "IGOID", "IGSEQ", "RECORDID", "VISIT", "VISITNUM"))
    assert len(last) == non_empty and n_upd == 500


@needs_build
def test_dates_follow_the_real_exam_period(raw):
    _, dm = _table(SRC, "DM")
    _, sv = _table(SRC, "SV")
    demo = {int(r["SEQN"]): r for r in raw["DEMO_J"].rows}
    months = {m: i for i, m in enumerate(("JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"), 1)}

    def date(t):
        d, m, y = t.split(" ")
        return dt.date(int(y), months[m], int(d))

    scr = {r["SUBJID"]: date(r["SVSTDAT"]) for r in sv if r["VISIT"] == "SCREENING"}
    exam = {r["SUBJID"]: date(r["SVSTDAT"]) for r in sv if r["VISIT"] == "EXAM"}
    for r in dm:
        assert date(r["RFICDAT"]) == scr[r["SUBJID"]]
        assert 1 <= (exam[r["SUBJID"]] - scr[r["SUBJID"]]).days <= 28
        first, last = ((dt.date(2017, 11, 1), dt.date(2018, 4, 30)) if demo[int(r["SUBJID"])]["RIDEXMON"] == 1.0
                       else (dt.date(2018, 5, 1), dt.date(2018, 10, 31)))
        assert first <= scr[r["SUBJID"]] <= last


@needs_build
def test_seeded_defects_are_where_the_document_says(defects):
    rcols, real = {}, {}
    vcols, var = {}, {}
    for name in ("DM", "SV", "VS", "LB", "CM"):
        rcols[name], real[name] = _table(SRC, name)
        vcols[name], var[name] = _table(VAR / "source", name)
    # nothing but the defects differs: the real rows of every dataset are still there, unchanged, except cells listed
    touched = {(c["dataset"], c["xpt_row"], c["column"]) for x in defects["instances"] for c in x["cells"]}
    for name in ("DM", "SV", "VS", "LB", "CM"):
        for i, r in enumerate(real[name], start=1):
            for c, v in r.items():
                if var[name][i - 1][c] != v:
                    assert (name, i, c) in touched, (name, i, c)
    by = {}
    for x in defects["instances"]:
        by.setdefault(x["id"], []).append(x)
    for x in by["NN-01"]:                                   # exact duplicate of an earlier row, same RECORDID
        c = x["cells"][0]
        assert var[c["dataset"]][c["xpt_row"] - 1] == var[c["dataset"]][x["original_xpt_row"] - 1]
    mmddyyyy = re.compile(r"\d{2}/\d{2}/\d{4}")
    n02 = by["NN-02"][0]
    assert all(mmddyyyy.fullmatch(var[c["dataset"]][c["xpt_row"] - 1][c["column"]]) for c in n02["cells"])
    changed_site = {var[c["dataset"]][c["xpt_row"] - 1]["SITEID"] for c in n02["cells"]}
    assert changed_site == {n02["site"]}
    for name, col in (("DM", "RFICDAT"), ("SV", "SVSTDAT")):
        for r in var[name]:
            assert bool(mmddyyyy.fullmatch(r[col])) == (r["SITEID"] == n02["site"]), (name, r["SUBJID"])
    n03 = by["NN-03"][0]
    for c in n03["cells"]:
        row = var["LB"][c["xpt_row"] - 1]
        assert row["SITEID"] == n03["site"] and row["LBORRESU"] == "g/L" and row["LBTESTCD"] in ("LBXHGB", "LBXMC")
        if c["column"] == "LBORRES":
            from decimal import Decimal
            assert Decimal(row["LBORRES"]) == Decimal(real["LB"][c["xpt_row"] - 1]["LBORRES"]) * 10
    dm_subjects = {r["SUBJID"] for r in var["DM"]}
    for x in by["NN-04"]:
        c = x["cells"][0]
        row = var["CM"][c["xpt_row"] - 1]
        assert row["SUBJID"] == x["subject"] and x["subject"] not in dm_subjects
        assert x["true_subject"] in dm_subjects and sorted(x["subject"]) == sorted(x["true_subject"])
    n05 = by["NN-05"][0]
    for c in n05["cells"]:
        v = var["CM"][c["xpt_row"] - 1][c["column"]]
        assert v != v.strip() and (v.endswith("\t") if c["kind"] == "trailing" else v.startswith("  "))
    for x in by["NN-06"]:
        a, b = (var["LB"][c["xpt_row"] - 1] for c in x["cells"])
        assert (a["SUBJID"], a["VISIT"], a["LBTESTCD"]) == (b["SUBJID"], b["VISIT"], b["LBTESTCD"])
        assert a["LBORRES"] != b["LBORRES"]


@needs_build
def test_manifest_matches_files():
    man = load_manifest(ROOT)
    listed = {f["path"] for f in man["files"]}
    assert "source/odm.xml" in listed and "variants/seeded_defects/defects.json" in listed
    assert not any(p.startswith("upstream/") for p in listed) and "README" in listed
    assert man["upstream"]["cycle"] == "2017-2018"
    for f in man["files"]:
        if "sha256" in f:
            assert hashlib.sha256((ROOT / f["path"]).read_bytes()).hexdigest() == f["sha256"], f["path"]


@needs_build
def test_rebuild_is_identical(tmp_path):
    """Same generator + same seed + same files: byte-identical (SQLite by canonical dump)."""
    from crucible_testdata.manifest import build_manifest

    sets.get("N_nhanes").build(tmp_path)
    expected = load_manifest(ROOT)
    actual = build_manifest(tmp_path / "N_nhanes", "N_nhanes", expected["seed"], upstream=expected.get("upstream"),
                            exclude=("upstream",))
    assert compare_manifests(expected, actual) == []
    assert (tmp_path / "N_nhanes" / "EXPECTED.json").read_bytes() == (ROOT / "EXPECTED.json").read_bytes()
