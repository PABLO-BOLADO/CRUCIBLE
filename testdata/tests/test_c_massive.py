"""C_massive (study XP-301) against docs/25 §5.1 (binding figures), §5.3, §6 and §8.3.

Two layers:

- **model tests** run the generator's phase A (a few seconds) and check every binding figure plus the
  vaultsim ``reject`` behaviour on the rejected subjects;
- **output tests** read the generated set under ``testdata/C_massive/`` (``EXPECTED.json`` always;
  ``source/`` when it has been regenerated: it is not committed, docs/25 §6.1) and recount from the files.
"""

import csv
import json
import re
import sqlite3
from collections import Counter
from pathlib import Path

import pytest

from crucible_testdata.paths import TESTDATA_ROOT

CM_ROOT = TESTDATA_ROOT / "C_massive"
SRC = CM_ROOT / "source"

BINDING_ROWS = {"DM": 6000, "SV": 61_212, "VS": 61_212, "LB": 1_101_816, "LBLOC": 12_480, "AE": 14_950,
                "CM": 21_330}


@pytest.fixture(scope="module")
def cm_plan():
    from crucible_testdata.sets import c_massive

    return c_massive.plan()


def _load(p):
    with open(p, encoding="utf-8") as fh:
        return json.load(fh)


# ------------------------------------------------------------------------------------------------
# model (phase A)
# ------------------------------------------------------------------------------------------------
def test_binding_figures(cm_plan):
    from crucible_testdata.sets.c_massive import model as M

    _, p = cm_plan
    f = M.check_plan(p)
    assert f["sites"] == 48 and f["subjects"] == 6000 and f["min_subjects_per_site"] >= 40
    assert f["max_subject_number"] < 9000
    assert f["occurred"] == 61_212 and f["dno"] == 4_788 and f["occurred"] + f["dno"] == 6000 * 11
    assert f["rows"] == BINDING_ROWS and f["total_rows"] == 1_279_000
    assert f["orphans"] == 37 and f["orphan_decisions"] == {"ASSIGN_UNSCHEDULED": 35, "CORRECT": 2}
    assert f["uns_instances"] == 35
    assert f["p017"] == 4_104 and len(f["p024_sites"]) == 3 and f["p025"] == 9
    assert f["queries"] == 9_870 and f["queries_form"] == 312
    assert f["rejected"] == 6 and f["held"] == 23


def test_subject_ids_sites_and_events(cm_plan):
    from crucible_testdata import design as D
    from crucible_testdata.sets.c_massive import model as M

    _, p = cm_plan
    pat = re.compile(r"^XP301-(\d{3})-(\d{4})$")
    countries = {s: c for s, c, _ in D.site_plan()}
    for s in p.subjects:
        m = pat.match(s.sid)
        assert m and m.group(1) == s.site and int(m.group(2)) < 9000 and s.country == countries[s.site]
        assert set(s.occurred) <= set(M.SCHEDULED) and "SCR" in s.occurred and "BL" in s.occurred
        dates = [s.occurred[e] for e in s.events_in_order]
        assert dates == sorted(dates) and len(set(dates)) == len(dates)
        assert [r["EVENTOID"] for r in s.rows["SV"]] == s.events_in_order          # one SV row per occurred event
        assert [r["EVENTOID"] for r in s.rows["VS"]] == s.events_in_order          # one VS row per occurred event
    assert all(d <= M.SOURCE_FREEZE for s in p.subjects for d in s.occurred.values())
    # H-253: C_massive is migrated third into the same resident vault as A_control and B_poor, so its keys
    # must be disjoint from theirs and from V_vault's 20 pre-existing casebooks (subject numbers >= 9000).
    ids = {s.sid for s in p.subjects}
    assert len(ids) == len(p.subjects)
    # B_poor's subjects are XP301-00n-91nn and V_vault's are XP301-00n-900n: all >= 9000, checked above.
    assert not ids & {f"XP301-{site:03d}-{9000 + n:04d}" for site in (1, 2, 3, 4) for n in range(1, 6)}
    assert all(not sid.startswith("01-7") for sid in ids)      # A_control subject keys are 01-7nn-nnnn


def test_orphans(cm_plan):
    from crucible_testdata.sets.c_massive import model as M

    _, p = cm_plan
    cats = Counter(o["_orphan"] for o in p.orphans)
    assert cats == {"EVENT_NOT_IN_SCHEDULE": 22, "EVENT_DID_NOT_OCCUR": 11, "UNSCHEDULED_EVENT_NO_SV": 4}
    for o in p.orphans:
        s = p.subjects[o["_s"]]
        assert o["_ds"] == "LBLOC" and o["EVENTOID"] not in s.occurred and not o.get("_p017")
        if o["_decision"] == "CORRECT":
            assert o["_correct_event"] in s.occurred
        else:
            assert o["_decision"] == "ASSIGN_UNSCHEDULED"      # H-250: never SKIP
    uns = M.uns_instances(p)
    assert sum(len(u["rows"]) for u in uns) == 35
    by_subject = Counter(u["subject"] for u in uns)
    for u in uns:
        assert u["event_group"] == "UNS" and 1 <= u["event_group_seq"] <= by_subject[u["subject"]]
        assert all(M.lbloc_date_iso(r["LBDAT"]) == u["event_date"] for r in u["rows"])
    # only LBLOC rows are orphans: every other CRF row sits on an occurred event (or is a log form)
    for ds in ("DM", "SV", "VS"):
        for r in p.rows[ds]:
            assert r["EVENTOID"] in p.subjects[r["_s"]].occurred
    for r in p.rows["LBLOC"]:
        if "_orphan" not in r:
            assert r["EVENTOID"] in p.subjects[r["_s"]].occurred
    assert sum(1 for r in p.rows["LBLOC"] if "_orphan" in r) == 37


def test_p017_p024_p025(cm_plan):
    from crucible_testdata.sets.c_massive import model as M

    _, p = cm_plan
    amb = 0
    for r in p.rows["LBLOC"]:
        v = r["LBDAT"]
        if "/" in v:
            d, m, _ = (int(x) for x in v.split("/"))
            amb += d <= 12 and m <= 12 and d != m
    assert amb == 4_104
    lb_sites = sorted({r["SITEID"] for r in p.rows["VS"] if r["WEIGHTU"] == "LB"})
    assert len(lb_sites) == 3 and lb_sites == p.roles["p024"]
    assert all(r["WEIGHTU"] == "LB" for r in p.rows["VS"] if r["SITEID"] in lb_sites)
    out = [r for r in p.rows["VS"] if r["WEIGHTU"] == "kg" and not 20 <= float(r["WEIGHT"]) <= 300]
    assert len(out) == 9
    # converted pound weights stay inside the soft range
    assert all(20 <= float(r["WEIGHT"]) * 0.45359237 <= 300 for r in p.rows["VS"] if r["WEIGHTU"] == "LB")


def test_rejected_and_held(cm_plan):
    from crucible_testdata.sets.c_massive import model as M

    _, p = cm_plan
    ks = sorted((s.rejected_k for s, _ in p.rejected), reverse=True)
    assert ks == [5, 4, 4, 4, 3, 3] and sum(ks) == 23
    for s, key in p.rejected:
        assert key == f"{s.site}|{s.sid}|BL|1|BL|VS|1"
        post = [e for e in M.POST_BL if e in s.occurred]
        assert post == M.POST_BL[:s.rejected_k]                     # left the study early
        assert not s.rows["LBLOC"] and not s.signed                 # no local CREAT; unsigned casebook
    rej = {s.idx for s, _ in p.rejected}
    assert not any(a["row"]["_s"] in rej for a in p.attributes)     # no frozen / SDV form
    assert not any(t["row"]["_s"] in rej and t["row"]["_ds"] == "VS" and t["row"]["EVENTOID"] == "BL"
                   for t in p.queries)
    held = [(s.sid, ev) for s, ev, _, _ in p.held]
    assert len(held) == len(set(held)) == 23 and all(ev in M.POST_BL for _, ev in held)


def test_queries_attributes_signatures(cm_plan):
    _, p = cm_plan
    lv = Counter(t["level"] for t in p.queries)
    assert lv == {"ITEM": 9_301, "EVENT": 257, "FORM": 312}
    fin = Counter(t["final"] for t in p.queries if t["level"] != "FORM")
    assert fin == {"OPEN": 412, "ANSWERED": 236, "CLOSED": 8_910}
    for t in p.queries:
        sts = [m[1] for m in t["msgs"]]
        assert sts[0] == "OPEN" and sts[-1] == t["final"] and 1 <= len(sts) <= 4
        assert not any(a == b == "ANSWERED" for a, b in zip(sts, sts[1:]))
        assert "_orphan" not in t["row"]
    assert sum(1 for s in p.subjects if s.signed) == 5_940
    assert {a["attr"] for a in p.attributes} == {"SDV", "FREEZE"}
    assert all(p.subjects[a["row"]["_s"]].signed for a in p.attributes if a["attr"] == "FREEZE")


def test_background_defects_and_ratio(cm_plan):
    from crucible_testdata.sets import c_massive as C
    from crucible_testdata.sets.c_massive import model as M

    _, p = cm_plan
    assert len(p.lb_synonym) == 11_018 and len(p.lb_sentinel) == 2_204 and not (p.lb_synonym & set(p.lb_sentinel))
    assert sum(1 for r in p.rows["LBLOC"] if r.get("_sentinel")) == 25
    assert sum(1 for r in p.rows["AE"] if r.get("_aesev_label")) == 299
    assert sum(1 for r in p.rows["AE"] if r.get("_partial")) == 449
    assert sum(1 for r in p.rows["CM"] if r.get("_partial")) == 640
    assert sum(1 for r in p.rows["AE"] if r.get("_hyphen")) == 75
    assert sum(1 for r in p.rows["CM"] if r.get("_hyphen")) == 107
    assert all(any(h in r["AETERM"] for h in M.UNICODE_HYPHENS) for r in p.rows["AE"] if r.get("_hyphen"))
    dm_label = sum(1 for r in p.rows["DM"] if r["SITEID"] in p.roles["labels"])
    assert 0.015 <= dm_label / 6000 <= 0.03 and len(p.roles["labels"]) == 2
    assert sum(1 for r in p.rows["DM"] if r["ETHOTH"]) == 214
    ratio = sum(C._defect_rows(p).values()) / 1_279_000
    assert 0.01 <= ratio <= 0.03


def test_template_covers_every_source_value(cm_plan):
    from crucible_testdata import design as D
    from crucible_testdata.sets.c_massive import model as M
    from crucible_testdata.sets.c_massive import target as T

    _, p = cm_plan
    E = T.ENUMS
    for r in p.rows["DM"]:
        assert r["SEX"] in E["sex_to_code"] and r["RACE"] in E["race_to_code"] and r["ETHNIC"] in E["ethnic_to_code"]
    for r in p.rows["VS"]:
        for c in ("SYSBPU", "DIABPU", "PULSEU", "TEMPU", "HEIGHTU"):
            assert r[c] in E["vs_unit_to_code"]
        assert r["WEIGHTU"] in ("kg", "LB")
    for r in p.rows["LBLOC"]:
        assert r["LBORRESU"] in E["lb_unit_to_code"]
    for r in p.rows["AE"]:
        assert r["AESEV"] in E["aesev_to_code"] and r["AEONGO"] in E["checkbox_yn"]
    for r in p.rows["CM"]:
        assert r["CMDOSU"] in E["cm_dose_unit_to_code"] and r["CMDOSFRQ"] in E["cm_frequency_to_code"]
        assert r["CMROUTE"] in E["route_to_code"]
    tpl = T.template()
    assert tpl["schema"] == "crucible.mapping_template.v1"
    # docs/20 §11.3 shape
    assert set(tpl) >= {"template", "version", "predecessor", "source_profile", "form_set", "rulepack_seed",
                        "structure", "study_bindings", "items", "unions", "codelist_maps", "approved_exclusions",
                        "design_additions_seen", "evidence"}
    assert [x["source"]["column"] for x in tpl["approved_exclusions"]] == ["AGE"]
    # the template never targets an item outside the base design (H-226, H-249); ETHOTH is a study entry
    design_items = {(f, i.name) for f, *_ in D.FORMS for i in D.items_of(f)}
    for e in tpl["items"]:
        t = e["target"]
        assert (t["form"], t["item"]) in design_items and t["item_group"] == t["form"]
    assert [e["target"]["item"] for e in tpl["study_entries"]] == ["ETHOTH"]
    assert ("DM", "ETHOTH") not in design_items


def test_structure_assign_sequence(cm_plan):
    """docs/21 §0.6 rules 2-4 (H-225, H-257): the template never copies a legacy repeat key (EVENTSEQ,
    FORMSEQ, IGSEQ) as a sequence; repeating levels are numbered by assign_sequence over order_by, then
    design_order, natural key and union_tag; package B's LB item groups follow that order, 1..n per
    partition, with the central and local rows of one event in one partition."""
    from crucible_testdata import design as D
    from crucible_testdata.sets.c_massive import model as M
    from crucible_testdata.sets.c_massive import target as T
    from crucible_testdata.structkey import composite_key

    seeds, p = cm_plan
    legacy = {"EVENTSEQ", "FORMSEQ", "IGSEQ"}
    tpl = T.template()
    for name, st in tpl["structure"].items():
        for k, v in st.items():
            if k.endswith("_seq"):
                pytest.fail(f"{name}: {k} given directly ({v}); sequences come from assign_sequence")
        for q in st.get("sequences", []):
            assert "source" not in q and q["derivation"] == "assign_sequence" and q["order_by"], (name, q)
            assert q["tie_break"] == ["order_by", "design_order", "natural_key", "union_tag"], (name, q)
        if "legacy_repeat_key" in st:
            lk = st["legacy_repeat_key"]
            assert lk["copied_as_sequence"] is False and lk["kept_in"] == ["raw_shadow", "audit_archive_join_key"]
            assert {c.split(".")[1] for c in lk["columns"]} <= legacy
        # what the structure reads is what column_outcomes counts as MAPPED via structure
        ds = name.split("→")[0]
        if ds in T.STRUCTURE_READS:
            text = json.dumps(st, ensure_ascii=False)
            reads = {c for c in T.STRUCTURE_READS[ds] if f'"{ds}.{c}"' in text}
            assert reads == T.STRUCTURE_READS[ds], (name, T.STRUCTURE_READS[ds] - reads)
    # the LB partition: subjects with local rows, including the 2 CORRECTed orphans and UNS placements
    corr = {o["_s"] for o in p.orphans}
    first = [s.idx for s in p.subjects if s.rows["LBLOC"]][:40]
    subs = [p.subjects[i] for i in sorted(set(first) | corr)]
    pkg = T.package_rows(p, seeds, subs, only={"LB", "AE", "CM"})
    pos = {c: i for i, c in enumerate(D.codelist_codes("LBTESTCD"))}
    parts: dict = {}
    for r in pkg["forms"]["LB"]:
        parts.setdefault((r["subject"], r["event_group_seq"], r["event"]), []).append(r)
    moved = 0
    for (sid, _, ev), rows in parts.items():
        seqs = sorted(int(r["item_group_seq"]) for r in rows)
        assert seqs == list(range(1, len(rows) + 1)), (sid, ev)

        def nk(r):
            if r["LBSRC"] == "CENTRAL":
                return composite_key(M.central_natural_key(sid, ev, r["LBTESTCD"]))
            return composite_key([r["source_id"]])

        want = sorted(rows, key=lambda r: (r["LBDAT"], pos[r["LBTESTCD"]], nk(r),
                                           "LB" if r["LBSRC"] == "CENTRAL" else "LBLOC"))
        assert [int(r["item_group_seq"]) for r in want] == seqs, (sid, ev)
        moved += sum(1 for r in rows if r["LBSRC"] == "CENTRAL"
                     and int(r["item_group_seq"]) != D.CENTRAL_LAB_CODES.index(r["LBTESTCD"]) + 1)
    assert moved > 0     # local rows interleave with the central ones (not appended after the 18)
    for f in ("AE", "CM"):
        per: dict = {}
        for r in pkg["forms"][f]:
            per.setdefault(r["subject"], []).append(int(r["form_seq"]))
        assert all(sorted(v) == list(range(1, len(v) + 1)) for v in per.values())


def test_vaultsim_reject_holds_23(cm_plan, vault_copy, tmp_path):
    """6 VS forms rejected through the inject file; vaultsim lists only their own item groups as
    Failed-Parent; the plan's declared dependency holds exactly 23 LB item groups."""
    from vaultsim.loader import load_package
    from vaultsim.template import write_package
    from vaultsim.design import Design

    from crucible_testdata.sets import c_massive as C
    from crucible_testdata.sets.c_massive import target as T

    from vaultsim.design_change import apply_design_change

    seeds, p = cm_plan
    assert apply_design_change(vault_copy, T.design_change(p, 1)) == 2      # DC-C-01 -> casebook version 2
    subs = [s for s, _ in p.rejected]
    pkg = T.package_rows(p, seeds, subs)
    held = T.held_item_groups(p, pkg)
    assert len(held) == 23
    assert Counter(r["subject"] for r in held) == {s.sid: s.rejected_k for s in subs}
    held_keys = {(r["subject"], r["event"], r["item_group_seq"]) for r in held}
    pkg["forms"]["LB"] = [r for r in pkg["forms"]["LB"]
                          if (r["subject"], r["event"], r["item_group_seq"]) not in held_keys]
    con = sqlite3.connect(vault_copy)
    design = Design.from_json_text(con.execute("SELECT value FROM meta WHERE key = 'cde_json'").fetchone()[0])
    con.close()
    write_package(tmp_path / "pkg", design, forms=pkg["forms"], events=pkg["events"])
    C.write_side_files(tmp_path / "side", p, b"{}")
    reject_file = tmp_path / "side" / "inject" / "reject.json"
    assert _load(reject_file)["reject"] == [k for _, k in p.rejected]
    res = load_package(vault_copy, tmp_path / "pkg", inject=reject_file)
    assert res.counts["Form"]["Failed"] == 6
    failed = [x for x in res.listings if x[0] == "Failed_Skipped"]
    assert sorted(x[2] for x in failed) == sorted(k for _, k in p.rejected)
    assert all(x[3] == "REJECTED" for x in failed)
    fp = [x for x in res.listings if x[0] == "Failed-Parent"]
    assert len(fp) == 6 and all("|VS|1|VS|" in x[2] for x in fp)     # only the rejected forms' own groups
    assert res.counts["Event"]["Failed"] == 0 and res.counts["Event"]["Orphaned"] == 0
    assert res.counts["ItemGroup"]["Orphaned"] == 0
    n_lb = len(pkg["forms"]["LB"])
    con = sqlite3.connect(vault_copy)
    got = con.execute("SELECT COUNT(*) FROM item_group WHERE form = 'LB' AND load_no = 1").fetchone()
    con.close()
    if got is not None and got[0] is not None:
        assert got[0] == n_lb


def test_marginals_and_learn(tmp_path):
    from crucible_testdata.determinism import json_text
    from crucible_testdata.sets.c_massive import marginals as MG

    committed = CM_ROOT / "marginals.json"
    m, raw = MG.load_marginals(committed if committed.exists() else None)
    assert m["format"] == MG.FORMAT
    json_text(m)  # no floats
    assert set(m["provenance"]) >= {"dm", "attendance", "vitals", "labs_central", "ae", "cm"}
    # learn from a tiny A_control-like inspect.db
    db = tmp_path / "inspect.db"
    con = sqlite3.connect(db)
    con.execute("CREATE TABLE DM (SUBJID, AGE, SEX, RACE, ETHNIC, ARMCD)")
    races = ["WHITE", "BLACK OR AFRICAN AMERICAN", "WHITE", "ASIAN"]
    con.executemany("INSERT INTO DM VALUES (?,?,?,?,?,?)",
                    [(f"S{i:03d}", str(60 + i % 25), "MF"[i % 2], races[i % 4], "NOT HISPANIC OR LATINO",
                      ["Pbo", "Xan_Lo", "Xan_Hi"][i % 3]) for i in range(60)])
    con.execute("CREATE TABLE AE (SUBJID, AESEV, AESER, AEREL, AEOUT)")
    con.executemany("INSERT INTO AE VALUES (?,?,?,?,?)",
                    [(f"S{i % 40:03d}", ["MILD", "MODERATE", "SEVERE"][i % 3], "N", "POSSIBLE",
                      "RECOVERED/RESOLVED") for i in range(90)])
    con.commit()
    con.close()
    out = tmp_path / "marginals.json"
    assert MG.learn_marginals(db, out) == 0
    learned = _load(out)
    assert learned["provenance"]["dm"] == "learned:A_control" and learned["provenance"]["ae"] == "learned:A_control"
    assert learned["provenance"]["vitals"] == "hand-set"
    assert learned["dm"]["arm"] == {"PBO": 20, "XANH": 20, "XANL": 20}
    assert MG.learn_marginals(tmp_path / "missing.db", out) == 1


# ------------------------------------------------------------------------------------------------
# outputs (testdata/C_massive)
# ------------------------------------------------------------------------------------------------
needs_expected = pytest.mark.skipif(not (CM_ROOT / "EXPECTED.json").exists(), reason="C_massive not generated")
needs_source = pytest.mark.skipif(not (SRC / "odm.xml").exists(), reason="C_massive/source not regenerated")


@needs_expected
def test_expected_figures():
    e = _load(CM_ROOT / "EXPECTED.json")
    assert {k: v["rows"] for k, v in e["source"]["datasets"].items()} == BINDING_ROWS
    assert e["source"]["total_rows"] == 1_279_000
    assert e["source"]["odm"]["audit_records"] == 2_904_118
    assert e["source"]["queries"]["threads"] == 9_870 and e["queries"]["not_transferable"] == 312
    assert e["queries"]["carried"] == 9_558
    assert e["package"]["per_level"]["events_occurred"] == 61_212 and e["package"]["per_level"]["events_dno"] == 4_788
    assert e["manual_review_count"] == 37
    pat = {x["id"]: x for x in e["patterns"]}
    assert pat["P-017"]["cells"] == 4_104 and pat["P-025"]["cells"] == 9 and len(pat["P-024"]["sites"]) == 3
    assert e["load"]["dest_rejected"] == 6 and e["load"]["held_parent_not_loaded"] == 23
    assert e["readback"]["READBACK_MISMATCH"] == 0 and e["readback"]["DEST_REJECTED"] == 6 and e["readback"]["HELD"] == 23
    st = {p["source"]: p["final_row_status"] for p in e["pairs"]}
    assert st["VS"]["DEST_REJECTED"] == 6 and st["LB"]["HELD"] == 23 and st["LBLOC"]["NOT_SENT"] == 0
    assert st["LBLOC"]["LOADED_CREATED"] == 12_480
    assert sum(sum(v.values()) for v in st.values()) == 1_279_000
    # H-250: every row LOADED at close (run_3 loads the 6 + 23)
    assert e["final_row_status_after_run_3"]["LOADED_CREATED"] == 1_279_000
    assert all(p["final_row_status_after_run_3"]["LOADED_CREATED"] == p["rows"] for p in e["pairs"])
    assert e["load"]["at_close"] == {"dest_rejected": 0, "held": 0, "quarantined": 0}
    rows = e["outcomes"]["rows"]
    assert rows["total"] == {"LOADED": 1_279_000, "NO_INFORMATION": 0, "SPONSOR_DECLINED": 0}
    assert rows["loaded_by"] == {"direct": 1_279_000 - 37, "CORRECT": 2, "assign_unscheduled": 35}
    assert rows["skip"] == 0
    assert e["package"]["per_level"]["events_unscheduled"] == e["package"]["unscheduled"]["instances"] == 35
    assert e["inject_files"] == ["inject/reject.json"]
    rej = _load(CM_ROOT / "inject" / "reject.json")
    assert len(rej["reject"]) == 6
    ratio = e["background_defects"]["rows_with_any_defect"] / 1_279_000
    assert 0.01 <= ratio <= 0.03


@needs_expected
def test_expected_outcomes_design_change_and_lineage():
    """H-249 (outcomes, DC-C-01), H-251 (lineage), exclusion register."""
    e = _load(CM_ROOT / "EXPECTED.json")
    oc = e["outcomes"]["columns"]
    assert sum(oc["counts"].values()) == oc["total"] == sum(v["columns"] for v in e["source"]["datasets"].values())
    assert oc["counts"]["NEW_ITEM"] == 1 and oc["counts"]["SPONSOR_DECLINED"] == 0
    listed = {(c["dataset"], c["column"]): c for c in oc["list"]}
    assert listed[("DM", "ETHOTH")]["outcome"] == "NEW_ITEM" and listed[("DM", "ETHOTH")]["triage"] == "CLINICAL"
    age = listed[("DM", "AGE")]
    assert age["triage"] == "REDUNDANT" and age["proof"]["counter_examples"] == 0
    assert age["proof"]["rows_checked"] == 6000
    for c in oc["list"]:
        if c["outcome"] == "NO_INFORMATION":
            assert c["triage"] in ("EMPTY", "REDUNDANT", "TECHNICAL")
            assert c["proof"].get("counter_examples", 0) == 0
    assert all(listed[(ds, "RECORDID")]["triage"] == "TECHNICAL" for ds in ("DM", "SV", "VS", "LBLOC", "AE", "CM"))
    from crucible_testdata.profiles import TECHNICAL_LIST
    assert all(c["column"] in TECHNICAL_LIST for c in oc["list"] if c.get("triage") == "TECHNICAL")
    dc = e["design_changes"]["changes"]
    assert [d["change_id"] for d in dc] == ["DC-C-01"] and dc[0]["applied_casebook_version"] == "2"
    assert dc[0]["items"][0]["item"] == "ETHOTH" and dc[0]["items"][0]["length"] == dc[0]["observed"]["max_length"]
    assert dc[0]["items_after"] == 76 and dc[0]["verification"] == "EXACT"
    change = _load(CM_ROOT / "design_changes" / "DC-C-01.json")
    assert change["schema"] == "crucible.design_change.v1" and change["base_casebook_version"] == 1
    assert change["items"][0]["review"]["decision"] == "APPROVED"
    lin = e["lineage"]
    assert lin["a_cells_total"] == e["source"]["total_cells"] == sum(lin["a_cells_by_outcome"].values())
    assert lin["unexplained_ab"] == 0 and lin["unexplained_abv"] == 0
    assert lin["a_cells_consumed_by_b"] + lin["a_cells_no_information"] == lin["a_cells_total"]
    xr = e["exclusion_register"]
    assert "loss_register" not in e
    assert xr["by_source_outcome"]["SPONSOR_DECLINED"] == 0 and xr["archived_only_data"] == 0
    assert xr["by_category"]["data_item"] == xr["by_source_outcome"]["NO_INFORMATION"]
    assert {"query", "audit_trail", "signature", "query_authorship"} <= set(xr["by_category"])
    assert not any(d["category"] == "data_row" for d in xr["detail"])
    assert "mode_alone" not in e
    assert e["modes"]["standalone"]["final_casebook_version"] == "2" and e["modes"]["resident"]["step"] == 3
    assert e["modes"]["standalone"]["loads_this_migration"] == e["modes"]["resident"]["loads_this_migration"] == 4
    assert (CM_ROOT / "DOCS10_SYNC.md").exists()


def test_rulepack_layout():
    import tomllib

    from crucible_testdata.sets import c_massive as C

    for _, rid, _, text in C.RULES:
        r = tomllib.loads(text)
        assert r["id"] == rid and {"version", "class", "priority", "detect", "locale", "shape_total"} <= set(r)
    tomllib.loads(C.enums_toml())
    for t in (C.SENTINELS_TOML, C.UNITS_TOML, C.RANGES_TOML):
        tomllib.loads(t)


@needs_source
def test_source_files_recount():
    from crucible_testdata.writers.xpt import read_xpt, xpt_row_count

    for ds, n in BINDING_ROWS.items():
        assert xpt_row_count(SRC / f"{ds}.xpt") == n, ds
    meta, dm = read_xpt(SRC / "DM.xpt")
    i = meta["columns"].index("ETHOTH")
    assert meta["labels"][i] == "ETHNIC_OTHER_TEXT"
    pkg = _load(SRC / "package.json")
    dmcols = next(d for d in pkg["datasets"] if d["name"] == "DM")["columns"]
    assert {"xpt": "ETHOTH", "item_oid": "ETHNIC_OTHER_TEXT"}.items() <= next(
        c for c in dmcols if c["xpt"] == "ETHOTH").items()
    # orphans: LBLOC rows whose (subject, event) has no SV row
    sm, sv = read_xpt(SRC / "SV.xpt")
    c = {n: k for k, n in enumerate(sm["columns"])}
    visits = {(r[c["SUBJID"]], r[c["EVENTOID"]]) for r in sv}
    lm, lb = read_xpt(SRC / "LBLOC.xpt")
    lc = {n: k for k, n in enumerate(lm["columns"])}
    assert sum(1 for r in lb if (r[lc["SUBJID"]], r[lc["EVENTOID"]]) not in visits) == 37
    amb = 0
    for r in lb:
        v = r[lc["LBDAT"]]
        if "/" in v:
            d, m, _ = (int(x) for x in v.split("/"))
            amb += d <= 12 and m <= 12 and d != m
    assert amb == 4_104
    vm, vs = read_xpt(SRC / "VS.xpt")
    vc = {n: k for k, n in enumerate(vm["columns"])}
    assert len({r[vc["SITEID"]] for r in vs if r[vc["WEIGHTU"]] == "LB"}) == 3
    assert sum(1 for r in vs if r[vc["WEIGHTU"]] == "kg" and not 20 <= float(r[vc["WEIGHT"]]) <= 300) == 9
    with open(SRC / "queries.csv", encoding="utf-8", newline="") as fh:
        rows = list(csv.DictReader(fh))
    threads = {}
    for r in rows:
        threads.setdefault(r["QUERYID"], r["LEVEL"])
    assert len(threads) == 9_870 and Counter(threads.values())["FORM"] == 312


@needs_source
def test_odm_audit_records_streamed():
    n = 0
    tail = b""
    with open(SRC / "odm.xml", "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 24), b""):
            buf = tail + chunk
            n += buf.count(b"<AuditRecord>")
            tail = buf[-16:]
            n -= tail.count(b"<AuditRecord>")
    assert n == 2_904_118
    e = _load(CM_ROOT / "EXPECTED.json")
    assert e["source"]["odm"]["audit_records"] == n


@needs_source
def test_manifest_hashes_match_files():
    from crucible_testdata.determinism import sha256_file

    man = _load(CM_ROOT / "MANIFEST.json")
    for f in man["files"]:
        p = CM_ROOT / f["path"]
        assert p.exists(), f["path"]
        assert p.stat().st_size == f["bytes"], f["path"]
        if "sha256" in f and f["bytes"] < 50_000_000:
            assert sha256_file(p) == f["sha256"], f["path"]
