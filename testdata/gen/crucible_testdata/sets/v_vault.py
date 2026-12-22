"""V_vault: the target study design and a simulated vault with 20 casebooks (docs/25 §2).

Output (§2.8)::

    V_vault/
      cde.json            CRUCIBLE's CDE-like design ("format": "crucible-cde-like")
      sds/*.csv           SDS-like sheets (CRUCIBLE's own layout)
      sites.csv           site, name, country, tz
      vault.db            SQLite vault (vaultsim schema): XP-301 with the 20 pre-existing casebooks
      variants/no_sds/    cde.json only
      MANIFEST.json  EXPECTED.json  seed.json
"""

from __future__ import annotations

import datetime as dt
import time
from decimal import Decimal
from pathlib import Path
from zoneinfo import ZoneInfo

from .. import design as D
from ..ct import resolve as ct_resolve
from ..determinism import (
    FIXED_TIME_ISO,
    jcs_sha256,
    json_text,
    remove_tree,
    write_csv,
    write_json,
    write_text,
)
from ..manifest import write_manifest
from ..paths import ensure_vaultsim_importable, set_dir
from ..seeds import Seeds

SET_NAME = "V_vault"
REGENERATED_ONLY: tuple[str, ...] = ()

SDS_SHEETS = ("Study", "Schedule", "Forms", "ItemGroups", "Items", "Codelists", "UnitCodelists", "Rules")
PREEXISTING_SITES = ("001", "002", "003", "004")
PREEXISTING_NUMBERS = range(9001, 9006)
COLLISION_SUBJECTS = ("XP301-001-9001", "XP301-001-9002")
SITE_QUERY_SUBJECT = "XP301-002-9003"


def subject_id(site: str, number: int) -> str:
    return f"XP301-{site}-{number:04d}"


# --------------------------------------------------------------------------------------------
# design files
# --------------------------------------------------------------------------------------------
def build_sds(cde: dict) -> dict[str, tuple[list[str], list[list]]]:
    """SDS-like sheets (CRUCIBLE's own layout, ⚠️ the vendor's SDS workbook layout is not public)."""
    st = cde["study"]
    sheets: dict[str, tuple[list[str], list[list]]] = {}
    sheets["Study"] = (["key", "value"], [
        ["format", "crucible-sds-like"], ["format_version", "1"], ["study", st["name"]],
        ["casebook_version", st["casebook_version"]], ["label", st["label"]],
        ["note", "CRUCIBLE's own SDS-like layout (test data); not the vendor's workbook"],
    ])
    rows = []
    for g in cde["event_groups"]:
        for e in g["events"]:
            w = e["window"] or {}
            rows.append([g["order"], g["name"], g["label"], "Y" if g["repeating"] else "N", e["name"], e["label"],
                         "Y" if e["has_date"] else "N", w.get("anchor"), w.get("target_day"), w.get("minus"),
                         w.get("plus"), " ".join(e["forms"])])
    sheets["Schedule"] = (["order", "event_group", "event_group_label", "repeating", "event", "event_label",
                           "has_date", "window_anchor", "window_target_day", "window_minus", "window_plus",
                           "forms"], rows)
    sheets["Forms"] = (["order", "form", "label", "repeating", "item_groups"],
                       [[i, f["name"], f["label"], "Y" if f["repeating"] else "N",
                         " ".join(g["name"] for g in f["item_groups"])]
                        for i, f in enumerate(cde["forms"], start=1)])
    sheets["ItemGroups"] = (["form", "order", "item_group", "label", "repeating"],
                            [[f["name"], j, g["name"], g["label"], "Y" if g["repeating"] else "N"]
                             for f in cde["forms"] for j, g in enumerate(f["item_groups"], start=1)])
    rows, n = [], 0
    for f in cde["forms"]:
        for g in f["item_groups"]:
            for it in g["items"]:
                n += 1
                rows.append([n, f["name"], g["name"], it["name"], it["label"], it["type"], it.get("length"),
                             it.get("precision"), it.get("codelist"), it.get("unit_codelist"),
                             " ".join(it.get("allow_unknown", [])), "Y" if it["required"] else "N",
                             it["derived_by"]])
    sheets["Items"] = (["order", "form", "item_group", "item", "label", "type", "length", "precision", "codelist",
                        "unit_codelist", "allow_unknown", "required", "derived_by"], rows)
    sheets["Codelists"] = (["codelist", "source_kind", "ct_codelist_code", "ct_release", "order", "code", "label",
                            "ct_submission_value", "nci_code"],
                           [[c["name"], c["source"]["kind"], c["source"].get("codelist_code"),
                             c["source"].get("release"), e["order"], e["code"], e["label"],
                             e["ct_submission_value"], e["nci_code"]]
                            for c in cde["codelists"] for e in c["entries"]])
    sheets["UnitCodelists"] = (["unit_codelist", "order", "code", "label", "default"],
                               [[u["name"], i, x["code"], x["label"], "Y" if u["default"] == x["code"] else "N"]
                                for u in cde["unit_codelists"] for i, x in enumerate(u["units"], start=1)])
    import json as _json

    sheets["Rules"] = (["rule_id", "kind", "form", "item_group", "item", "function", "params", "message"],
                       [[r["id"], r["kind"], r["target"]["form"], r["target"]["item_group"], r["target"]["item"],
                         r["function"], _json.dumps(r["params"], sort_keys=True, ensure_ascii=False),
                         r["message"]] for r in cde["rules"]])
    return sheets


def build_sites(seeds: Seeds) -> list[dict]:
    out = []
    for site, country, tz in D.site_plan():
        fk = seeds.faker(f"sites/{site}", D.FAKER_LOCALE[country])
        out.append({"site": site, "name": f"{fk.city()} Clinical Research Site", "country": country, "tz": tz})
    return out


# --------------------------------------------------------------------------------------------
# pre-existing casebooks
# --------------------------------------------------------------------------------------------
def _fmt(x: float, decimals: int) -> str:
    return f"{x:.{decimals}f}"


def _utc(local_date: dt.date, minutes: int, tz: str) -> str:
    t = dt.datetime.combine(local_date, dt.time(9, 0)) + dt.timedelta(minutes=minutes)
    return t.replace(tzinfo=ZoneInfo(tz)).astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _local(local_date: dt.date, minutes: int) -> str:
    t = dt.datetime.combine(local_date, dt.time(9, 0)) + dt.timedelta(minutes=minutes)
    return t.strftime("%Y-%m-%dT%H:%M:%S")


class _VaultWriter:
    """Direct writes of site-entered data (no migration provenance, ``written_by = 'site'``)."""

    def __init__(self, con):
        self.con = con
        self.audit_seq = 0
        self.audit_rows: list = []
        self.items: list = []

    def audit(self, time_utc, user, level, key, action, old=None, new=None, reason=None):
        self.audit_seq += 1
        self.audit_rows.append((self.audit_seq, time_utc, user, level, key, action, old, new, reason))

    def flush(self):
        self.con.executemany("INSERT INTO vault_audit VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", self.audit_rows)
        self.con.executemany(
            "INSERT INTO item (site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
            "item_group_seq, item, value, unit, written_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            self.items)


def build_casebooks(con, sites: list[dict], seeds: Seeds) -> dict:
    from vaultsim.keys import make_key
    from vaultsim.rules import age_years, bmi

    tz_of = {s["site"]: s["tz"] for s in sites}
    country_of = {s["site"]: s["country"] for s in sites}
    w = _VaultWriter(con)
    info = {"subjects": []}
    for site in PREEXISTING_SITES:
        users = D.site_users(site)
        tz = tz_of[site]
        for num in PREEXISTING_NUMBERS:
            subj = subject_id(site, num)
            info["subjects"].append(subj)
            s = seeds.stream(f"casebooks/{subj}")
            scr = dt.date(2024, 3, 1) + dt.timedelta(days=s.randint(0, 364))
            rfic = scr - dt.timedelta(days=s.randint(0, 5))
            bl = scr + dt.timedelta(days=s.randint(7, 27))
            age_target = s.randint(18, 80)
            birth = dt.date(rfic.year - age_target, rfic.month, min(rfic.day, 28)) - dt.timedelta(
                days=s.randint(0, 364))
            con.execute("INSERT INTO subject (site, subject, status) VALUES (?, ?, 'enrolled')", (site, subj))
            w.audit(_utc(scr, 0, tz), users["crc1"], "subject", make_key(site, subj), "create")
            minute = 1
            dm = {
                "RFICDAT": rfic.isoformat(),
                "BRTHDAT": birth.isoformat(),
                "AGE": str(age_years(birth, rfic)),
                "AGEU": "YEARS",
                "SEX": s.choice(["M", "F"]),
                "RACE": s.weighted_choice(["WHITE", "BLACK", "ASIAN", "AIAN", "NHPI", "NOTREP"],
                                          [70, 12, 10, 3, 2, 3]),
                "ETHNIC": s.weighted_choice(["NOTHISP", "HISP", "NOTREP"], [85, 12, 3]),
                "COUNTRY": country_of[site],
                "ARMCD": s.choice(["PBO", "XANL", "XANH"]),
            }
            weight0 = max(45.0, min(140.0, s.gauss(*D.VITALS["VSORRES_WEIGHT"][:2])))
            height = max(150.0, min(200.0, s.gauss(*D.VITALS["VSORRES_HEIGHT"][:2])))
            for ev, edate in (("SCR", scr), ("BL", bl)):
                ekey = (site, subj, ev, 1, ev)
                con.execute("INSERT INTO event_group (site, subject, event_group, event_group_seq) VALUES (?, ?, ?, 1)",
                            (site, subj, ev))
                con.execute("INSERT INTO event (site, subject, event_group, event_group_seq, event, event_date, "
                            "did_not_occur) VALUES (?, ?, ?, 1, ?, ?, 0)", (site, subj, ev, ev, edate.isoformat()))
                w.audit(_utc(edate, minute, tz), users["crc1"], "event", make_key(*ekey), "set_event_date",
                        None, edate.isoformat())
                minute += 1
                vtime = dt.time(s.randint(8, 10), s.randint(0, 59))
                forms = ["DM", "VS", "LB"] if ev == "SCR" else ["VS", "LB"]
                for form in forms:
                    fkey = (*ekey, form, 1)
                    con.execute("INSERT INTO form (site, subject, event_group, event_group_seq, event, form, form_seq, "
                                "status) VALUES (?, ?, ?, 1, ?, ?, 1, 'submitted')", (site, subj, ev, ev, form))
                    w.audit(_utc(edate, minute, tz), users["crc1"], "form", make_key(*fkey), "create")
                    records: list[dict] = []
                    if form == "DM":
                        records = [dict((k, (v, None)) for k, v in dm.items())]
                    elif form == "VS":
                        sys_ = round(max(100.0, min(165.0, s.gauss(*D.VITALS["VSORRES_SYSBP"][:2]))))
                        dia = round(max(55.0, min(sys_ - 20, s.gauss(*D.VITALS["VSORRES_DIABP"][:2]))))
                        weight = weight0 + (0.0 if ev == "SCR" else s.uniform(-1.5, 1.5))
                        rec = {
                            "VSPERF": ("Y", None),
                            "VSTIM": (vtime.strftime("%H:%M"), None),
                            "VSPOS": ("SIT", None),
                            "VSORRES_SYSBP": (str(sys_), "MMHG"),
                            "VSORRES_DIABP": (str(dia), "MMHG"),
                            "VSORRES_PULSE": (str(round(max(50.0, min(100.0, s.gauss(72.0, 9.0))))), "BPM"),
                            "VSORRES_TEMP": (_fmt(max(36.0, min(37.5, s.gauss(36.7, 0.3))), 1), "C"),
                            "VSORRES_WEIGHT": (_fmt(weight, 1), "KG"),
                        }
                        if ev == "SCR":
                            rec["VSORRES_HEIGHT"] = (_fmt(height, 1), "CM")
                        records = [rec]
                    else:
                        lbtime = (dt.datetime.combine(edate, vtime) + dt.timedelta(minutes=10)).strftime("%H:%M")
                        for t in D.CENTRAL_LAB_TESTS:
                            x = max(t.mean * 0.2, s.gauss(t.mean, t.sd))
                            val = _fmt(x, t.decimals)
                            d = Decimal(val)
                            nrind = "L" if d < Decimal(t.low) else ("H" if d > Decimal(t.high) else "N")
                            records.append({
                                "LBSRC": ("CENTRAL", None), "LBDAT": (edate.isoformat(), None),
                                "LBTIM": (lbtime, None), "LBCAT": (t.category, None), "LBTESTCD": (t.code, None),
                                "LBORRES": (val, None), "LBORRESU": (t.unit, None), "LBORNRLO": (t.low, None),
                                "LBORNRHI": (t.high, None), "LBNRIND": (nrind, None),
                            })
                    for igseq, rec in enumerate(records, start=1):
                        igkey = (*fkey, form, igseq)
                        con.execute("INSERT INTO item_group (site, subject, event_group, event_group_seq, event, form, "
                                    "form_seq, item_group, item_group_seq) VALUES (?, ?, ?, 1, ?, ?, 1, ?, ?)",
                                    (site, subj, ev, ev, form, form, igseq))
                        for it in D.items_of(form):
                            if it.name not in rec:
                                continue
                            v, u = rec[it.name]
                            w.items.append((*igkey, it.name, v, u, "site"))
                            w.audit(_utc(edate, minute, tz), users["crc1"], "item", make_key(*igkey, it.name),
                                    "insert", None, v)
                        if form == "VS" and "VSORRES_HEIGHT" in rec:
                            b = str(bmi(Decimal(rec["VSORRES_WEIGHT"][0]), Decimal(rec["VSORRES_HEIGHT"][0])))
                            w.items.append((*igkey, "VSORRES_BMI", b, None, "rule:R02"))
                            w.audit(_utc(edate, minute, tz), "system", "item", make_key(*igkey, "VSORRES_BMI"),
                                    "rule_update", None, b, "R02")
                    minute += 1

    # attributes: 8 casebooks of sites 003-004 get SDV and FREEZE on SCR forms; 2 of them LOCK
    pool = [subject_id(site, n) for site in ("003", "004") for n in PREEXISTING_NUMBERS]
    st = seeds.stream("attributes")
    chosen = sorted(st.sample(pool, 8))
    locked = sorted(st.sample(chosen, 2))
    attr_rows = []
    for subj in chosen:
        site = subj.split("-")[1]
        scr_date = con.execute("SELECT event_date FROM event WHERE subject = ? AND event = 'SCR'", (subj,)).fetchone()[0]
        when = dt.date.fromisoformat(scr_date) + dt.timedelta(days=14)
        for form in ("DM", "VS", "LB"):
            fparts = (site, subj, "SCR", 1, "SCR", form, 1)
            kinds = [("SDV", D.CRA_MONITOR), ("FREEZE", D.DM_REVIEWER)]
            if subj in locked:
                kinds.append(("LOCK", D.DM_REVIEWER))
            for attr, user in kinds:
                key = make_key(*fparts)
                attr_rows.append((key, attr, "form", *fparts, None, None, None, "true"))
                w.audit(_utc(when, 0, tz_of[site]), user, "form", key, f"attribute:{attr}", None, "true")
    con.executemany(
        "INSERT INTO attribute (object_key, attribute, level, site, subject, event_group, event_group_seq, event, "
        "form, form_seq, item_group, item_group_seq, item, value) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        attr_rows)

    # one open site query on VS.VSORRES_PULSE at BL of XP301-002-9003
    site = "002"
    bl_date = con.execute("SELECT event_date FROM event WHERE subject = ? AND event = 'BL'",
                          (SITE_QUERY_SUBJECT,)).fetchone()[0]
    qdate = dt.date.fromisoformat(bl_date) + dt.timedelta(days=3)
    qparts = (site, SITE_QUERY_SUBJECT, "BL", 1, "BL", "VS", 1, "VS", 1, "VSORRES_PULSE")
    qid = "SQ-002-9003-0001"
    con.execute("INSERT INTO query (query_id, level, site, subject, event_group, event_group_seq, event, form, "
                "form_seq, item_group, item_group_seq, item, status, origin) VALUES (?, 'item', ?, ?, ?, ?, ?, ?, ?, "
                "?, ?, ?, 'open', 'site')", (qid, *qparts))
    con.execute("INSERT INTO query_message (query_id, seq, status, text, time_local, user) VALUES (?, 1, 'open', ?, ?, ?)",
                (qid, "Please confirm the pulse rate against the source document.", _local(qdate, 300),
                 D.CRA_MONITOR))
    w.audit(_utc(qdate, 300, tz_of[site]), D.CRA_MONITOR, "item", make_key(*qparts), "site_query", None, qid)

    # audit rows must be ordered by time then key for a readable trail; seq is assigned after sorting
    w.audit_rows.sort(key=lambda r: (r[1], r[4], r[5]))
    w.audit_rows = [(i, *r[1:]) for i, r in enumerate(w.audit_rows, start=1)]
    w.flush()
    info.update(attribute_casebooks=chosen, lock_casebooks=locked, site_query=qid)
    return info


# --------------------------------------------------------------------------------------------
# build
# --------------------------------------------------------------------------------------------
def build(out_root: Path | None = None) -> dict:
    t0 = time.perf_counter()
    ensure_vaultsim_importable()
    from vaultsim import db as vdb
    from vaultsim.design import Design
    from vaultsim.template import TEMPLATE_VERSION, template_hash

    seeds = Seeds(SET_NAME)
    root = set_dir(SET_NAME, out_root)
    remove_tree(root)
    root.mkdir(parents=True, exist_ok=True)

    release, nci = ct_resolve(D.CODELISTS)
    cde = D.cde(ct_release=release, nci_codes=nci)
    cde_text = json_text(cde)
    write_text(root / "cde.json", cde_text)
    design = Design.from_json_text(cde_text)  # strict read-back: the reader must accept it

    sheets = build_sds(cde)
    sds_rows = {}
    for name in SDS_SHEETS:
        header, rows = sheets[name]
        sds_rows[name] = write_csv(root / "sds" / f"{name}.csv", header, rows)

    sites = build_sites(seeds)
    write_csv(root / "sites.csv", ["site", "name", "country", "tz"],
              [[s["site"], s["name"], s["country"], s["tz"]] for s in sites])

    con = vdb.create_vault(root / "vault.db", cde_text, sites, study=D.STUDY,
                           casebook_version=D.CASEBOOK_VERSION, generated_at=FIXED_TIME_ISO, label=D.STUDY_LABEL)
    info = build_casebooks(con, sites, seeds)
    con.commit()
    vault_counts = vdb.counts(con)
    vdb.finalize(con)

    write_text(root / "variants" / "no_sds" / "cde.json", cde_text)
    write_json(root / "seed.json", seeds.seed_json())

    n_items = design.item_count()
    expected = {
        "set": SET_NAME,
        "design_sha256": jcs_sha256(cde),
        "design": {
            "format": cde["format"],
            "format_version": cde["format_version"],
            "study": D.STUDY,
            "casebook_version": D.CASEBOOK_VERSION,
            "event_groups": len(cde["event_groups"]),
            "events": sum(len(g["events"]) for g in cde["event_groups"]),
            "scheduled_events": len(D.SCHEDULED_EVENTS),
            "repeating_event_groups": [g["name"] for g in cde["event_groups"] if g["repeating"]],
            "forms": len(cde["forms"]),
            "item_groups": sum(len(f["item_groups"]) for f in cde["forms"]),
            "items": n_items,
            "items_by_form": {f["name"]: sum(len(g["items"]) for g in f["item_groups"]) for f in cde["forms"]},
            "derived_items": [f"{f['name']}.{i['name']}" for f in cde["forms"] for g in f["item_groups"]
                              for i in g["items"] if i["derived_by"]],
            "codelists": len(cde["codelists"]),
            "codelist_entries": sum(len(c["entries"]) for c in cde["codelists"]),
            "unit_codelists": len(cde["unit_codelists"]),
            "rules": len(cde["rules"]),
            "rules_by_kind": {k: sum(1 for r in cde["rules"] if r["kind"] == k) for k in ("derivation", "edit_check")},
            "ct_release": release,
            "nci_codes_filled": len(nci),
            "sites": len(sites),
            "sites_by_country": {c: sum(1 for s in sites if s["country"] == c)
                                 for c in ("USA", "CAN", "GBR", "DEU", "ESP", "POL")},
        },
        "sds": {"sheets": list(SDS_SHEETS), "rows": sds_rows},
        "template_schema": {"version": TEMPLATE_VERSION, "sha256": template_hash(design)},
        "vault": {
            "study": D.STUDY,
            "casebooks": len(info["subjects"]),
            "subjects": info["subjects"],
            "per_level": {k: vault_counts[k] for k in ("sites", "subjects", "event_groups", "events",
                                                       "events_occurred", "events_dno", "forms", "item_groups",
                                                       "item_values")},
            "forms_by_name": vault_counts["forms_by_name"],
            "item_groups_by_name": vault_counts["item_groups_by_name"],
            "item_values_by_written_by": vault_counts["item_values_by_written_by"],
            "attributes": vault_counts["attributes"],
            "attribute_casebooks": info["attribute_casebooks"],
            "lock_casebooks": info["lock_casebooks"],
            "queries_by_origin": vault_counts["queries_by_origin"],
            "site_query": {"query_id": info["site_query"], "subject": SITE_QUERY_SUBJECT,
                           "key": "002|XP301-002-9003|BL|1|BL|VS|1|VS|1|VSORRES_PULSE", "status": "open"},
            "collision_subjects": list(COLLISION_SUBJECTS),
            "audit_entries": vault_counts["audit_entries"],
            "loads": vault_counts["loads"],
        },
        "readback": {"only_in_v": {"subjects": len(info["subjects"]),
                                   "item_values": vault_counts["item_values"]}},
        "inject_files": [],
        "variants": {
            "no_sds": {"files": ["cde.json"], "cde_identical": True, "sds": False,
                       "rule_effects": "flag_for_review"},
        },
    }
    write_json(root / "EXPECTED.json", expected)
    manifest = write_manifest(root, SET_NAME, seeds.master)
    return {
        "set": SET_NAME,
        "path": str(root),
        "files": len(manifest["files"]),
        "bytes": sum(f["bytes"] for f in manifest["files"]),
        "casebooks": len(info["subjects"]),
        "item_values": vault_counts["item_values"],
        "seconds": round(time.perf_counter() - t0, 2),
    }
