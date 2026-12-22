"""``DOCS10_SYNC.md``: every XP-301 figure that docs/10 §0.3 states, next to the value the generator
produces (``EXPECTED.json``), so that docs/10 can be aligned without guessing (docs/25 §8.2: test 100
compares them; the generator is the authority for figures it computes).

The docs values below are copied from docs/10 §0.3 as it stood when this table was written; a row whose
two values agree is marked ``=``.
"""

from __future__ import annotations

from . import model as M
from . import target as T


def _letter(i: int) -> str:
    s = ""
    i += 1
    while i:
        i, r = divmod(i - 1, 26)
        s = chr(65 + r) + s
    return s


def _cols(ds: str) -> list[str]:
    if ds == "LB":
        return [c for c, _, _ in M.LB_COLUMNS]
    return [c for c, _, _ in M.STRUCT] + [c for c, _ in M.ITEMS[ds]]


def _col_ref(ds: str, col: str) -> str:
    return f"{_letter(_cols(ds).index(col))} `{col}`"


def _n(v) -> str:
    return f"{v:,}" if isinstance(v, int) else str(v)


def rows(e: dict) -> list[tuple]:
    """(section, figure, docs/10 value, generated value, note)."""
    src = e["source"]["datasets"]
    pk = e["package"]
    per = pk["per_level"]
    out = []
    add = out.append
    docs_cols = {"DM": 12, "SV": 5, "VS": 11, "LB": 12, "LBLOC": 12, "AE": 12, "CM": 12}
    docs_cells = {"DM": 72_000, "SV": 306_060, "VS": 673_332, "LB": 13_221_792, "LBLOC": 149_760, "AE": 179_400,
                  "CM": 255_960}
    for ds in ("DM", "SV", "VS", "LB", "LBLOC", "AE", "CM"):
        add(("0.3.1", f"`{ds}` columns", docs_cols[ds], src[ds]["columns"], "generated XPT layout (docs/25 §6.2)"))
        add(("0.3.1", f"`{ds}` cells", docs_cells[ds], src[ds]["cells"], "rows x columns"))
    add(("0.3.1", "Total columns", 76, sum(v["columns"] for v in src.values()), ""))
    add(("0.3.1", "Total cells", 14_858_304, e["source"]["total_cells"], "= lineage.a_cells_total"))
    for ds, col, doc in (("DM", "SUBJID", "C"), ("DM", "BRTHDAT", "D"), ("DM", "AGE", "E"), ("DM", "ETHOTH", "I"),
                         ("VS", "WEIGHT", "F"), ("VS", "WEIGHTU", "G"), ("VS", "TEMP", "K"), ("LB", "LBORRES", "H"),
                         ("LBLOC", "RECORDID", "A (`LBREFID`)"), ("LBLOC", "EVENTOID", "D (`VISIT`)"),
                         ("LBLOC", "LBDAT", "F")):
        add(("0.3.1", f"Column letter of `{ds}.{col}`", doc, _letter(_cols(ds).index(col)), "XPT order"))
    add(("0.3.1", "Natural key of `LBLOC`", "A `LBREFID`", _col_ref("LBLOC", "RECORDID"), "legacy record id"))
    add(("0.3.1", "Natural key of `SV`/`VS`/`LB`", "C `SUBJID` + D `VISITNUM`",
         "C `SUBJID` + D `EVENTOID` (`LB`: C `SUBJID` + D `VISIT` + F `LBTESTCD`)", "no VISITNUM column"))
    add(("0.3.1", "Natural key of `AE` / `CM`", "C `SUBJID` + D `AESEQ` / `CMSEQ`",
         "C `SUBJID` + G `FORMSEQ` (also `AESPID` for AE)", "no AESEQ/CMSEQ column"))
    dc = e["design_changes"]["changes"][0]
    add(("0.3.1", "Design change id", "`dc_1`", f"`{dc['change_id']}`", "id fixed by the integration brief"))
    add(("0.3.1", "`ETHOTH` length (from the data)", "from EXPECTED", dc["items"][0]["length"], "max observed length"))
    add(("0.3.1", "`ETHOTH` non-empty / distinct / sites", "214 / — / —",
         f"{dc['observed']['non_empty']} / {dc['observed']['distinct']} / {dc['observed']['sites']}", ""))
    add(("0.3.1", "Items in casebook version 2", 76, dc["items_after"], ""))
    add(("0.3.1", "`cde.json` hash of version 2", "from EXPECTED", dc["design_sha256_after"][:16] + "…",
         "JCS SHA-256 (design_changes.changes[0].design_sha256_after)"))
    targets = {(x["target"]["form"], x["target"]["item"]) for x in T.template()["items"]
               if x["target"]["form"] != "event"} | {("DM", "ETHOTH")}
    add(("0.3.1", "Items fed by XP-301 (5 forms)", 37, len(targets), "distinct target items of the template + ETHOTH"))
    add(("0.3.1", "`DM` items per row", "8 (with `ETHOTH`)", len(T.DM_ITEMS), "RFICDAT, BRTHDAT, AGEU, SEX, RACE, "
                                                                            "ETHNIC, COUNTRY, ARMCD + ETHOTH"))
    add(("0.3.1", "`LB`/`LBLOC` items per row", "7 / 7", "9 / 8",
         "incl. constant LBSRC (and LBTIM for LB); LBNRIND carried"))
    vb = pk["item_values_by_pair"]
    for pair, doc in (("DM->DM", 48_000), ("VS->VS", 367_272), ("LB->LB", 7_712_712), ("LBLOC->LB", 87_360),
                      ("AE->AE", 119_600), ("CM->CM", 170_640)):
        add(("0.3.1", f"Item values `{pair}`", doc, vb[pair], "non-empty values sent in B"))
    add(("0.3.1", "Item values total", 8_505_584, per["item_values"],
         "docs: items x rows (nominal); generator: non-empty values in B (item_values_by_pair)"))
    add(("0.3.1", "Item values total, mapped source cells", 8_505_584, pk["item_values_mapped_source_cells"]["total"],
         "alternative definition: no constant LBSRC, LBDTM once"))
    add(("0.3.1", "`UNS` event instances (P-026)", "from EXPECTED", per["events_unscheduled"], ""))
    add(("0.3.1", "Forms (scheduled + `UNS`)", "164,704 + `UNS`", per["forms"], f"164,704 + {per['events_unscheduled']}"))
    add(("0.3.1", "`LB` item groups", 1_114_296, pk["item_groups_by_form"]["LB"], ""))
    add(("0.3.1", "Event records occurred + did not occur", 66_000, per["events_occurred"] + per["events_dno"], ""))
    od = e["source"]["odm"]
    add(("0.3.1", "Casebook signatures / unsigned casebooks", "5,940 / 60",
         f"{_n(od['signed_casebooks'])} / {_n(od['unsigned_casebooks'])}", ""))
    dc_ = e["lbloc_date_census"]
    add(("0.3.2", "`LBDAT` sentinel `ND`", 98, dc_["sentinel"], "generator puts sentinels in LBORRES, not LBDAT "
                                                                f"({e['background_defects']['LBLOC_sentinel']['rows']} rows)"))
    add(("0.3.2", "ISO dates", 1_012, dc_["iso"], ""))
    add(("0.3.2", "dd/mm with day > 12", 6_892, dc_["dmy_day_gt_12"], ""))
    add(("0.3.2", "dd/mm with day = month", 374, dc_["dmy_day_eq_month"], ""))
    add(("0.3.2", "Ambiguous (P-017)", 4_104, dc_["dmy_ambiguous"], ""))
    dmy = dc_["dmy_day_gt_12"] + dc_["dmy_day_eq_month"] + dc_["dmy_ambiguous"]
    add(("0.3.2", "dd/mm/yyyy values", 11_370, dmy, ""))
    add(("0.3.2", "dd/mm with day ≤ 12", "4,478 (39.38 %)",
         f"{_n(dc_['dmy_ambiguous'] + dc_['dmy_day_eq_month'])} "
         f"({100 * (dc_['dmy_ambiguous'] + dc_['dmy_day_eq_month']) / dmy:.2f} %)", ""))
    add(("0.3.2", "Ambiguous with effect, share of dd/mm", "36.09 %", f"{100 * dc_['dmy_ambiguous'] / dmy:.2f} %", ""))
    add(("0.3.2", "Coverage without policies", "8,376 (67.12 %)",
         f"{_n(12_480 - dc_['dmy_ambiguous'])} ({100 * (12_480 - dc_['dmy_ambiguous']) / 12_480:.2f} %)", ""))
    pat = {x["id"]: x for x in e["patterns"]}
    add(("0.3.3", "P-024 sites", "`005`, `038`, `041`", ", ".join(f"`{s}`" for s in pat["P-024"]["sites"]), ""))
    add(("0.3.3", "P-024 cells", 3_861, pat["P-024"]["cells"], "VS rows at the 3 sites"))
    add(("0.3.3", "Cells in patterns (P-017 + P-024 + P-025)", 7_974, e["patterns_cells_total"], ""))
    add(("0.3.3", "P-026 rows / `UNS` instances", "35 / from EXPECTED",
         f"{pat['P-026']['rows']} / {pat['P-026']['unscheduled_instances']}", ""))
    corr = sorted((c for c in e["defects"][0]["cells"] if c["decision"] == "CORRECT"),
                  key=lambda c: c["category"] != "EVENT_NOT_IN_SCHEDULE")
    for c, doc, note in zip(corr, ("`LBLOC!D3318`, `LL-118204`, `XP301-012-0044`, `W14` → `WK12`",
                                   "`LBLOC!D10452`, `LL-125377`, `XP301-038-0021`, `W20` → `WK16`"),
                            ("legacy code not in the schedule",
                             "event marked not done: the row carries the scheduled code (`WK20`), not `W20`")):
        add(("0.3.3", "CORRECT row (letter D = `EVENTOID`)", doc,
             f"`LBLOC!D{c['xpt_row']}`, `{c['record_id']}`, `{c['subject']}`, `{c['value']}` → "
             f"`{c['corrected_event']}`", note))
    q = e["source"]["queries"]
    add(("0.3.4", "Queries item / event / form", "9,301 / 257 / 312",
         " / ".join(_n(q["by_level"][k]) for k in ("ITEM", "EVENT", "FORM")), ""))
    add(("0.3.4", "Carried Open / Answered / Closed", "412 / 236 / 8,910",
         " / ".join(_n(q["carried_by_final_status"].get(k, 0)) for k in ("OPEN", "ANSWERED", "CLOSED")), ""))
    ab = e["source"]["attributes_by_kind"]
    add(("0.3.4", "Frozen forms", 131_764, ab["FREEZE"], ""))
    add(("0.3.4", "SDV forms", 98_820, ab["SDV"], ""))
    add(("0.3.4", "Attribute rows (signatures + frozen + SDV)", 236_524, od["signed_casebooks"] + ab["FREEZE"] + ab["SDV"],
         f"attributes.csv itself holds {_n(e['source']['attributes'])} rows (signatures are in odm.xml)"))
    docs_audit = {"DM": 41_880, "SV": 183_636, "VS": 402_117, "LB": 1_895_214, "LBLOC": 38_940, "AE": 140_512,
                  "CM": 201_819}
    for ds, doc in docs_audit.items():
        add(("0.3.4", f"Audit records `{ds}`", doc, od["audit_records_by_dataset"].get(ds, 0),
             "the central-lab transfer is not in odm.xml, so it has no audit records" if ds == "LB" else ""))
    add(("0.3.4", "Audit records total", 2_904_118, od["audit_records"], ""))
    aa = e["audit_archive"]
    add(("0.3.4", "Join-key index records", 1_283_788, aa["join_key_index_with_dno"], ""))
    add(("0.3.4", "Without Vault identity after run_2 / run_3", "29 / 0",
         f"{aa['without_vault_identity_after_run_2']} / {aa['without_vault_identity_after_run_3']}", ""))
    xr = e["exclusion_register"]
    add(("0.3.4", "Register entries", 4, xr["entries"],
         f"{xr['by_category']}: every NO_INFORMATION column is an entry (docs/23 §3.5, docs/20 §11.1) plus "
         "query authorship"))
    oc = e["outcomes"]["columns"]
    add(("0.3.4", "Source columns MAPPED / NO_INFORMATION / NEW_ITEM / SPONSOR_DECLINED", "from EXPECTED",
         f"{oc['counts']['MAPPED']} / {oc['counts']['NO_INFORMATION:EMPTY'] + oc['counts']['NO_INFORMATION:REDUNDANT'] + oc['counts']['NO_INFORMATION:TECHNICAL']}"
         f" (EMPTY {oc['counts']['NO_INFORMATION:EMPTY']}, REDUNDANT {oc['counts']['NO_INFORMATION:REDUNDANT']}, "
         f"TECHNICAL {oc['counts']['NO_INFORMATION:TECHNICAL']}) / {oc['counts']['NEW_ITEM']} / "
         f"{oc['counts']['SPONSOR_DECLINED']}", f"{oc['total']} columns"))
    add(("0.3.4", "`DM.AGE` REDUNDANT counter-examples", 0,
         next(c for c in oc["list"] if c["dataset"] == "DM" and c["column"] == "AGE")["proof"]["counter_examples"], ""))
    st = {p["source"]: p["final_row_status"] for p in e["pairs"]}
    add(("0.3.5", "run_2 `VS` LOADED_CREATED / DEST_REJECTED", "61,206 / 6",
         f"{_n(st['VS']['LOADED_CREATED'])} / {st['VS']['DEST_REJECTED']}", ""))
    add(("0.3.5", "run_2 `LB` LOADED_CREATED / HELD", "1,101,793 / 23",
         f"{_n(st['LB']['LOADED_CREATED'])} / {st['LB']['HELD']}", ""))
    add(("0.3.5", "run_2 total LOADED_CREATED", 1_278_971, e["final_row_status_total"]["LOADED_CREATED"], ""))
    r2 = pk["run_2_loaded"]
    add(("0.3.5", "Item values loaded by run_2", 8_505_387, r2["item_values"], "non-empty values"))
    add(("0.3.5", "Item values of the 6 rejected `VS` / 23 held `LB`", "36 / 161",
         f"{r2['rejected_vs_values']} / {r2['held_lb_values']}", ""))
    add(("0.3.5", "Readback equal (run_2)", 8_505_387, e["readback"]["equal"], ""))
    add(("0.3.5", "Forms after run_2", "164,698 + `UNS`", r2["forms"], ""))
    add(("0.3.5", "`LB` item groups after run_2", 1_114_273, r2["lb_item_groups"], ""))
    re_ = e["readback"]["rule_effects"]
    add(("0.3.5", "R01 AGE equal / differ", "5,988 / 12", f"{_n(re_['R01_AGE_equal_legacy'])} / {re_['R01_AGE_differs']}", ""))
    add(("0.3.5", "R02 BMI (run_2)", 61_206, re_["R02_BMI"], ""))
    add(("0.3.5", "System queries R03 / R05", "9 / 3", f"{re_['R03_system_queries']} / {re_['R05_system_queries']}", ""))
    add(("0.3.5", "Queries in V after the load", 9_570, e["readback"]["queries_in_v_after_load"], ""))
    r3 = pk["run_3_loaded"]
    add(("0.3.5", "run_3 sent / not resent", "29 / 1,278,971", f"{r3['rows_sent']} / {_n(r3['not_resent'])}", ""))
    add(("0.3.5", "Item values in Vault at close", 8_505_584, pk["at_close"]["item_values"], ""))
    add(("0.3.5", "Rows LOADED at close", 1_279_000, e["final_row_status_after_run_3"]["LOADED_CREATED"], ""))
    return out


def markdown(e: dict) -> str:
    lines = [
        "# docs/10 §0.3 ↔ C_massive EXPECTED.json (XP-301)",
        "",
        "Generated by `crucible_testdata` (C_massive build). Every figure docs/10 §0.3 states for XP-301, with "
        "the value the generator produces. `=` marks agreement; `≠` a value docs/10 should take from this table "
        "(the generator is the authority, docs/25 §8.2); `fill` a docs/10 placeholder (\"from EXPECTED\"). Item values: docs/10 "
        "counts items x rows (nominal, empty cells included); the generator counts non-empty values sent in B.",
        "",
        "| § | Figure | docs/10 (old) | Generated (new) | | Note |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for sec, fig, doc, gen, note in rows(e):
        same = "=" if _n(doc) == _n(gen) else ("fill" if "from EXPECTED" in _n(doc) else "≠")
        lines.append(f"| {sec} | {fig} | {_n(doc)} | {_n(gen)} | {same} | {note} |")
    lines.append("")
    return "\n".join(lines)
