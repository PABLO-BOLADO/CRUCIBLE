"""V_ist: a Vault EDC target design of its own for the real IST-1 data (docs/25 §2B).

The design replaces, for R_ist only, the XP-301 design of V_vault: the same CDE-like and SDS-like formats, but its
own study (``IST-1``), schedule, nine forms, codelists, units and 25 sites, and an **empty** simulated vault (a new
Vault study that receives the migration). Everything is derived from R_ist's ODM metadata (``source/odm.xml``,
MetaData section) and from measurements on its data (decimals, text lengths, codes, the 25 hospitals); nothing is
invented that the source does not carry.

Output::

    V_ist/
      README  cde.json  sds/*.csv  sites.csv  vault.db (study IST-1, 0 casebooks)
      variants/no_sds/cde.json
      seed.json  EXPECTED.json  MANIFEST.json

The mapping of R_ist onto this design (template ``r_ist_rave`` and rulepack ``r_ist@1``) is written by
:func:`write_r_ist_mapping` into ``R_ist/template`` and ``R_ist/rulepack``. Run as a module to write both::

    python -m crucible_testdata.sets.v_ist [--out DIR]
"""

from __future__ import annotations

import functools
import hashlib
import re
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from .. import design as D
from ..determinism import (
    FIXED_TIME_ISO,
    jcs_sha256,
    json_text,
    remove_tree,
    sha256_file,
    write_csv,
    write_json,
    write_text,
)
from ..manifest import write_manifest
from ..paths import TESTDATA_ROOT, ensure_vaultsim_importable, set_dir
from ..seeds import Seeds
from .v_vault import SDS_SHEETS, build_sds

SET_NAME = "V_ist"
REGENERATED_ONLY: tuple[str, ...] = ()
#: master seed of the set (docs/25 §7.2). Nothing in the build is random; the seed only fills ``seed.json``.
MASTER_SEED = 2503

SOURCE_SET = "R_ist"
STUDY = "IST-1"
CASEBOOK_VERSION = "1"
STUDY_LABEL = ("International Stroke Trial (IST-1): Vault EDC target design "
               "(test data on the public IST-1 dataset)")

NS = "{http://www.cdisc.org/ns/odm/v1.3}"
KEY_COLUMNS = ["LocationOID", "SubjectKey", "StudyEventOID", "StudyEventRepeatKey", "FormOID", "FormRepeatKey",
               "ItemGroupOID", "ItemGroupRepeatKey"]

# --------------------------------------------------------------------------------------------
# decisions (docs/25 §2B)
# --------------------------------------------------------------------------------------------
#: event group = event, in the order of the R_ist ODM; ``has_date`` is false for all of them: the source has no
#: calendar dates, only the year-month of randomisation (ALLOC.RDATE, an item) and day offsets
EVENT_LABELS = {
    "RAND": "Randomisation",
    "D14": "Day 14 / discharge",
    "M6": "Six-month follow-up",
    "ANL": "Analysis variables",
}

#: IST abbreviated country code -> (ISO 3166-1 alpha-3, IANA zone of the capital). The 36 codes of the full dataset
COUNTRIES = {
    "ARGE": ("ARG", "America/Argentina/Buenos_Aires"), "AUSL": ("AUS", "Australia/Sydney"),
    "AUST": ("AUT", "Europe/Vienna"), "BELG": ("BEL", "Europe/Brussels"), "BRAS": ("BRA", "America/Sao_Paulo"),
    "CANA": ("CAN", "America/Toronto"), "CHIL": ("CHL", "America/Santiago"), "CZEC": ("CZE", "Europe/Prague"),
    "DENM": ("DNK", "Europe/Copenhagen"), "EIRE": ("IRL", "Europe/Dublin"), "FINL": ("FIN", "Europe/Helsinki"),
    "FRAN": ("FRA", "Europe/Paris"), "GREE": ("GRC", "Europe/Athens"), "HONG": ("HKG", "Asia/Hong_Kong"),
    "HUNG": ("HUN", "Europe/Budapest"), "INDI": ("IND", "Asia/Kolkata"), "ISRA": ("ISR", "Asia/Jerusalem"),
    "ITAL": ("ITA", "Europe/Rome"), "JAPA": ("JPN", "Asia/Tokyo"), "NETH": ("NLD", "Europe/Amsterdam"),
    "NEW": ("NZL", "Pacific/Auckland"), "NORW": ("NOR", "Europe/Oslo"), "POLA": ("POL", "Europe/Warsaw"),
    "PORT": ("PRT", "Europe/Lisbon"), "ROMA": ("ROU", "Europe/Bucharest"), "SING": ("SGP", "Asia/Singapore"),
    "SLOK": ("SVK", "Europe/Bratislava"), "SLOV": ("SVN", "Europe/Ljubljana"), "SOUT": ("ZAF", "Africa/Johannesburg"),
    "SPAI": ("ESP", "Europe/Madrid"), "SRI": ("LKA", "Asia/Colombo"), "SWED": ("SWE", "Europe/Stockholm"),
    "SWIT": ("CHE", "Europe/Zurich"), "TURK": ("TUR", "Europe/Istanbul"), "UK": ("GBR", "Europe/London"),
    "USA": ("USA", "America/New_York"),
}

#: codelist label overrides (code -> label) over the ODM decode; the codes are always the ODM's
CODELIST_LABELS = {
    "YN": {"Y": "Yes", "N": "No", "U": "Unknown"},
    "STYPE": {"TACS": "Total anterior circulation syndrome", "PACS": "Partial anterior circulation syndrome",
              "POCS": "Posterior circulation syndrome", "LACS": "Lacunar syndrome", "OTH": "Other"},
    "RXHEP": {"H": "Medium dose (pilot coding)"},
}
#: codes the data carries that the ODM does not declare (IST codes "U" = unknown in 30 Y/N columns), per codelist
CODELIST_EXTRA = {"YN": [("U", "Unknown")]}
#: lower-case spellings the full IST file carries for a few Y/N cells (the template maps them to the code)
LOWER_CASE_ALIASES = {"YN": "ynu", "YNC": "ync"}

UNIT_CODELISTS = [
    ("UNIT_AGE", [("YEARS", "years")], "YEARS"),
    ("UNIT_HOURS", [("HOURS", "hours")], "HOURS"),
    ("UNIT_BP", [("MMHG", "mmHg")], "MMHG"),
    ("UNIT_DAYS", [("DAYS", "days")], "DAYS"),
]
UNIT_OF = {"DM.AGE": "UNIT_AGE", "RAND.RDELAY": "UNIT_HOURS", "RAND.RSBP": "UNIT_BP", "TRT14.ONDRUG": "UNIT_DAYS",
           "DERIV.TD": "UNIT_DAYS"}
UNIT_VALUE = {"UNIT_AGE": "YEARS", "UNIT_HOURS": "HOURS", "UNIT_BP": "MMHG", "UNIT_DAYS": "DAYS"}

#: integer lengths where "measured digits + 1" is not the intent (clock parts and one-digit codes/indicators)
INTEGER_LENGTH = {"ALLOC.HOURLOCAL": 2, "ALLOC.MINLOCAL": 2, "ALLOC.DAYLOCAL": 1, "DERIV.OCCODE": 1,
                  "DM.AGE": 3, "RAND.RDELAY": 3, "RAND.RSBP": 3, "TRT14.ONDRUG": 3}
DAYS_ELAPSED_LENGTH = 4
TEXT_LENGTH = {"DM.COUNTRY": 10, "DERIV.NCCODE": 10}
COMMENT_LENGTH = 100
FLOAT_PRECISION_SPARE = 1

RULES = [
    {"id": "R01", "kind": "edit_check", "target": {"form": "RAND", "item_group": "RAND", "item": "RSBP"},
     "function": "range_by_unit",
     "params": {"item": "RSBP", "ranges": {"MMHG": ["40", "300"]}},
     "message": "Systolic blood pressure outside the plausible range for its unit"},
    {"id": "R02", "kind": "edit_check", "target": {"form": "DM", "item_group": "DM", "item": "AGE"},
     "function": "range_by_unit",
     "params": {"item": "AGE", "ranges": {"YEARS": ["0", "120"]}},
     "message": "Age outside the plausible range for its unit"},
]


# --------------------------------------------------------------------------------------------
# reading R_ist
# --------------------------------------------------------------------------------------------
def odm_path(root: Path | None = None) -> Path:
    return (root or TESTDATA_ROOT) / SOURCE_SET / "source" / "odm.xml"


@functools.lru_cache(maxsize=4)
def _read_odm(path: str) -> tuple[dict, dict]:
    """(metadata, data facts) of an R_ist ODM file: one pass, cached per process."""
    events: list = []
    forms: dict[str, dict] = {}
    groups: dict[str, list[str]] = {}
    items: dict[str, dict] = {}
    codelists: dict[str, dict] = {}
    facts: dict[str, dict] = {}
    sites: dict[str, dict] = {}
    for _, el in ET.iterparse(path, events=("end",)):
        tag = el.tag
        if tag == NS + "StudyEventDef":
            events.append({"oid": el.get("OID"), "name": el.get("Name"),
                           "forms": [r.get("FormOID") for r in el.findall(NS + "FormRef")]})
        elif tag == NS + "FormDef":
            forms[el.get("OID")] = {"name": el.get("Name"),
                                    "groups": [r.get("ItemGroupOID") for r in el.findall(NS + "ItemGroupRef")]}
        elif tag == NS + "ItemGroupDef":
            groups[el.get("OID")] = [r.get("ItemOID") for r in el.findall(NS + "ItemRef")]
        elif tag == NS + "ItemDef":
            q = el.find(NS + "Question/" + NS + "TranslatedText")
            cl = el.find(NS + "CodeListRef")
            items[el.get("OID")] = {"oid": el.get("OID"), "name": el.get("Name"), "datatype": el.get("DataType"),
                                    "label": q.text if q is not None else el.get("Name"),
                                    "codelist": cl.get("CodeListOID") if cl is not None else None}
        elif tag == NS + "CodeList":
            codelists[el.get("OID")] = {
                "name": el.get("Name"),
                "items": [(c.get("CodedValue"),
                           c.findtext(NS + "Decode/" + NS + "TranslatedText")) for c in el.findall(NS + "CodeListItem")]}
        elif tag == NS + "MetaDataVersion":
            el.clear()
        elif tag == NS + "SubjectData":
            loc = el.find(NS + "SiteRef").get("LocationOID")
            final: dict[str, str | None] = {}
            for d in el.iter(NS + "ItemData"):
                oid = d.get("ItemOID")
                if d.get("TransactionType") == "Remove":
                    final.pop(oid, None)
                else:
                    final[oid] = None if d.get("IsNull") == "Yes" else d.get("Value")
            site = sites.setdefault(loc, {"patients": 0, "hosp": set(), "country": set(), "cntrynum": set()})
            site["patients"] += 1
            site["hosp"].add(final.get("DM.HOSPNUM"))
            site["country"].add(final.get("DM.COUNTRY"))
            site["cntrynum"].add(final.get("DM.CNTRYNUM"))
            for oid, v in final.items():
                if v is None:
                    continue
                f = facts.setdefault(oid, {"n": 0, "max_len": 0, "max_int_digits": 0, "max_dec": 0, "max_digits": 0,
                                           "non_numeric": set(), "values": {}})
                f["n"] += 1
                f["max_len"] = max(f["max_len"], len(v))
                if len(f["values"]) < 64:
                    f["values"][v] = f["values"].get(v, 0) + 1
                m = re.fullmatch(r"-?(\d+)(?:\.(\d+))?", v)
                if m:
                    ip, fp = m.group(1), m.group(2) or ""
                    f["max_int_digits"] = max(f["max_int_digits"], len(ip))
                    f["max_dec"] = max(f["max_dec"], len(fp))
                    f["max_digits"] = max(f["max_digits"], len(ip.lstrip("0") or "0") + len(fp))
                else:
                    f["non_numeric"].add(v)
            el.clear()
    meta = {"events": events, "forms": forms, "groups": groups, "items": items, "codelists": codelists}
    return meta, {"items": facts, "sites": sites}


def read_source(root: Path | None = None) -> tuple[dict, dict]:
    p = odm_path(root)
    if not p.exists():
        raise FileNotFoundError(f"{p} is missing: build R_ist first (python -m crucible_testdata R_ist)")
    return _read_odm(str(p))


# --------------------------------------------------------------------------------------------
# the design
# --------------------------------------------------------------------------------------------
def _is_days_elapsed(item: dict) -> bool:
    return "days elapsed from randomisation" in (item["label"] or "")


def design_items(meta: dict, data: dict) -> list[dict]:
    """Every item of the design, in CRF order, with its target definition (``D.ItemDef``) and source OID."""
    out = []
    facts = data["items"]
    for ev in meta["events"]:
        for form_oid in ev["forms"]:
            form = meta["forms"][form_oid]
            prev_label = None
            for ig_oid in form["groups"]:
                for oid in meta["groups"][ig_oid]:
                    it = meta["items"][oid]
                    f = facts.get(oid, {"max_len": 0, "max_digits": 0, "max_int_digits": 0, "max_dec": 0,
                                        "non_numeric": set(), "values": {}})
                    name = it["name"]
                    label = it["label"]
                    if label.startswith("Date of the above"):
                        label = f"{prev_label} - date (days elapsed from randomisation)"
                    elif label.startswith("Comment on the above"):
                        label = f"{prev_label} - comment"
                    kind = it["datatype"]
                    override = None
                    if kind == "integer" and f["non_numeric"]:
                        kind, override = "text", f"ODM integer, designed as text: the data carries non-numeric values {sorted(f['non_numeric'])}"
                    unit = UNIT_OF.get(oid) or ("UNIT_DAYS" if _is_days_elapsed(it) else None)
                    if kind == "integer":
                        length = INTEGER_LENGTH.get(oid) or (
                            DAYS_ELAPSED_LENGTH if unit == "UNIT_DAYS"
                            else (1 if oid.startswith("DERIV.") and oid not in ("DERIV.TD",) else
                                  f["max_int_digits"] + 1))
                        if unit:
                            d = D.ItemDef(name, label, "unit", length=length, precision=0, unit_codelist=unit)
                        else:
                            d = D.ItemDef(name, label, "integer", length=length)
                    elif kind == "float":
                        prec = f["max_dec"]
                        d = D.ItemDef(name, label, "float", length=f["max_digits"] + FLOAT_PRECISION_SPARE,
                                      precision=prec)
                    elif kind == "partialDate":
                        d = D.ItemDef(name, label, "date", allow_unknown=("day",))
                    elif it["codelist"]:
                        d = D.ItemDef(name, label, "codelist", codelist=it["codelist"].removeprefix("CL."))
                    else:
                        length = TEXT_LENGTH.get(oid) or COMMENT_LENGTH
                        d = D.ItemDef(name, label, "text", length=length)
                    out.append({"oid": oid, "form": form_oid, "item_group": ig_oid, "event": ev["oid"], "def": d,
                                "unit": unit, "override": override, "odm_type": it["datatype"]})
                    prev_label = label
    return out


def codelists(meta: dict) -> list[dict]:
    out = []
    for oid, cl in meta["codelists"].items():
        name = oid.removeprefix("CL.")
        labels = CODELIST_LABELS.get(name, {})
        entries = [(code, labels.get(code, decode)) for code, decode in cl["items"]]
        entries += [(c, labels.get(c, l)) for c, l in CODELIST_EXTRA.get(name, [])]
        out.append({
            "name": name, "source": {"kind": "study"},
            "entries": [{"code": c, "label": l, "ct_submission_value": None, "nci_code": None, "order": i}
                        for i, (c, l) in enumerate(entries, start=1)]})
    return out


def build_cde(meta: dict, data: dict) -> dict:
    items = design_items(meta, data)
    event_groups = []
    for order, ev in enumerate(meta["events"], start=1):
        label = EVENT_LABELS[ev["oid"]]
        event_groups.append({"name": ev["oid"], "label": label, "order": order, "repeating": False,
                             "events": [{"name": ev["oid"], "label": label, "order": 1, "has_date": False,
                                         "window": None, "forms": list(ev["forms"])}]})
    forms = []
    for ev in meta["events"]:
        for form_oid in ev["forms"]:
            label = meta["forms"][form_oid]["name"]
            forms.append({"name": form_oid, "label": label, "repeating": False,
                          "item_groups": [{"name": form_oid, "label": label, "repeating": False,
                                           "items": [D._item_json(i["def"]) for i in items
                                                     if i["form"] == form_oid]}]})
    return {
        "format": "crucible-cde-like",
        "format_version": 1,
        "study": {"name": STUDY, "casebook_version": CASEBOOK_VERSION, "label": STUDY_LABEL},
        "event_groups": event_groups,
        "forms": forms,
        "codelists": codelists(meta),
        "unit_codelists": [{"name": n, "units": [{"code": c, "label": l} for c, l in units], "default": d}
                           for n, units, d in UNIT_CODELISTS],
        "rules": [dict(r) for r in RULES],
    }


def build_sites(data: dict) -> list[dict]:
    """One site per R_ist LocationOID ``SITE.<HOSPNUM>``; the site id is the hospital number."""
    out = []
    for loc, s in data["sites"].items():
        m = re.fullmatch(r"SITE\.(\d+)", loc)
        assert m, loc
        hosp = m.group(1)
        assert s["hosp"] == {hosp} and len(s["country"]) == 1, (loc, s)
        ist = next(iter(s["country"]))
        iso, tz = COUNTRIES[ist]
        out.append({"site": hosp, "name": f"IST hospital {hosp}", "country": iso, "tz": tz, "ist_country": ist,
                    "patients": s["patients"]})
    return sorted(out, key=lambda x: int(x["site"]))


def check_data_fits(items: list[dict], data: dict, cde: dict) -> dict:
    """Facts about how the data meets the design (asserts the hard fits; returns the soft findings)."""
    cl = {c["name"]: {e["code"] for e in c["entries"]} for c in cde["codelists"]}
    findings = {"codes_not_in_codelist": {}, "lengths_exceeded": []}
    rng = {(r["target"]["item"]): r["params"]["ranges"] for r in cde["rules"]}
    for it in items:
        d, f = it["def"], data["items"].get(it["oid"])
        if f is None:
            continue
        if d.type == "codelist":
            bad = {v: n for v, n in f["values"].items() if v not in cl[d.codelist]}
            if bad:
                findings["codes_not_in_codelist"][it["oid"]] = bad
        elif d.type in ("text",):
            assert f["max_len"] <= d.length, (it["oid"], f["max_len"], d.length)
        elif d.type in ("integer", "unit"):
            assert f["max_int_digits"] <= d.length, (it["oid"], f["max_int_digits"], d.length)
        elif d.type == "float":
            assert f["max_dec"] <= d.precision and f["max_digits"] <= d.length, it["oid"]
        if it["def"].name in rng:  # an edit check the data must not trip
            (unit, (lo, hi)), = rng[it["def"].name].items()
            vals = [float(v) for v in f["values"]]
            assert min(vals) >= float(lo) and max(vals) <= float(hi), it["oid"]
    return findings


# --------------------------------------------------------------------------------------------
# README
# --------------------------------------------------------------------------------------------
def readme_text(cde: dict, items: list[dict], sites: list[dict], findings: dict, odm_sha: str,
                u_columns: int) -> str:
    n_items = len(items)
    by_type: dict[str, int] = {}
    for i in items:
        by_type[i["def"].type] = by_type.get(i["def"].type, 0) + 1
    types = ", ".join(f"{k} {v}" for k, v in sorted(by_type.items()))
    countries = sorted({s["country"] for s in sites})
    overrides = [f"{i['oid']}: {i['override']}" for i in items if i["override"]]
    return f"""V_ist - the Vault EDC target design of the International Stroke Trial (IST-1)
====================================================================================

A target study design of its own for the real IST-1 data packaged as R_ist (a Medidata Rave ODM export). It replaces,
for R_ist only, the XP-301 design of V_vault. Normative text: docs/25-test-datasets.md section 2B.
Generator: testdata/gen/crucible_testdata/sets/v_ist.py (python -m crucible_testdata V_ist).

What it is
----------
  * study {STUDY}, casebook version {CASEBOOK_VERSION}: "{STUDY_LABEL}".
  * {len(cde['event_groups'])} event groups, one event each, in the order of the R_ist ODM: RAND "Randomisation" (forms DM, RAND, ALLOC),
    D14 "Day 14 / discharge" (TRT14, EVT14, DX14, DISCH), M6 "Six-month follow-up" (FU6), ANL "Analysis variables"
    (DERIV, a non-visit form for the derived and analysis-only variables). No event repeats. has_date is false for
    all four: the source carries no calendar date, only the year-month of randomisation (item ALLOC.RDATE) and day
    offsets from randomisation (items).
  * {len(cde['forms'])} forms named like the R_ist forms, one item group per form named like the form, {n_items} items:
    one item per ItemDef of the R_ist ODM, none is dropped (HOSPNUM, COUNTRY and CNTRYNUM stay items of DM). Item
    names are the R_ist item names without the form prefix (source DM.SEX -> item SEX of form DM). Types: {types}.
  * {len(cde['codelists'])} codelists, one per R_ist ODM CodeList (YN, YNC, SEX, CONSC, STYPE, RXHEP, PLACE, DCAUSE),
    with the codes the ODM declares and Vault-style labels; pilot codes are kept (RXHEP H "Medium dose (pilot coding)").
    Source kind "study": they are IST's own codelists, not CDISC CT.
  * {len(cde['unit_codelists'])} unit codelists (UNIT_AGE years, UNIT_HOURS hours, UNIT_BP mmHg, UNIT_DAYS days) used by
    AGE, RDELAY, RSBP, ONDRUG, TD and every "days elapsed from randomisation" item.
  * {len(cde['rules'])} rules in the design and in sds/Rules.csv: two edit checks that vaultsim evaluates (range_by_unit
    on RSBP and AGE). The wide ranges are checked against the R_ist data: no rule opens a query on it. The XP-301
    derivations (age, BMI) have no counterpart here.
  * {len(sites)} sites, one per R_ist LocationOID SITE.<HOSPNUM>; the site id is the hospital number ("77"), the
    template strips the SITE. prefix. Names "IST hospital <HOSPNUM>"; country ISO 3166-1 alpha-3 from the IST
    country code ({', '.join(countries)}); tz = IANA zone of the capital.
  * vault.db: the vaultsim vault of study {STUDY} with {len(sites)} sites and ZERO casebooks (a new Vault study that
    receives the migration).

Decisions that deviate from a straight reading of the ODM (each is checked against the data)
-------------------------------------------------------------------------------------------
  * YN has a third code U "Unknown": IST carries U in 31 of its Y/N columns in the full file (for example DASPLT, FOAC, FDEAD),
    {u_columns} of them in the committed subset; the ODM CodeList only declares Y and N. Without U the design would reject real values. YNC keeps Y, N, C.
{chr(10).join('  * ' + o for o in overrides) if overrides else ''}
  * Units: TD ("time of death or censoring in days") is also a days item.

Findings that stay in the data (not hidden by the design)
---------------------------------------------------------
  * RDATE is the year-month only: a date item with the day allowed to be unknown (allow_unknown "day"); a value
    reads 1993-03-UN.
  * TRT14.DHH14 (conditional, pilot coding) has no value in the committed subset: it is a design item with no source column
    in the extract; the template keeps its entry for the full file.
  * Codes of the committed data outside a codelist after the decisions above: {findings['codes_not_in_codelist'] or 'none'}.

Provenance and attribution (required)
-------------------------------------
The design is derived from the metadata of R_ist (source/odm.xml, sha256 {odm_sha}) and measured on its data.
Contains the International Stroke Trial database (IST-1), version 2: Sandercock PAG, Niewada M, Czlonkowska A,
et al. (International Stroke Trial Collaborative Group), University of Edinburgh, Edinburgh DataShare,
doi:10.7488/ds/104, made available under the Open Data Commons Attribution License (ODC-By) v1.0
(https://opendatacommons.org/licenses/by/1-0/). Keep this notice with any redistribution of the design or of
the sites list. See testdata/R_ist/README for the full provenance of the data.

Files
-----
README, cde.json, sds/{{Study,Schedule,Forms,ItemGroups,Items,Codelists,UnitCodelists,Rules}}.csv, sites.csv, vault.db,
variants/no_sds/cde.json, seed.json (master {MASTER_SEED}), EXPECTED.json (facts only), MANIFEST.json.
"""


# --------------------------------------------------------------------------------------------
# build
# --------------------------------------------------------------------------------------------
def build(out_root: Path | None = None, source_root: Path | None = None) -> dict:
    t0 = time.perf_counter()
    ensure_vaultsim_importable()
    from vaultsim import db as vdb
    from vaultsim.design import Design
    from vaultsim.template import TEMPLATE_VERSION, template_hash

    meta, data = read_source(source_root)
    seeds = Seeds(SET_NAME, MASTER_SEED)
    root = set_dir(SET_NAME, out_root)
    remove_tree(root)
    root.mkdir(parents=True, exist_ok=True)

    items = design_items(meta, data)
    cde = build_cde(meta, data)
    findings = check_data_fits(items, data, cde)
    cde_text = json_text(cde)
    write_text(root / "cde.json", cde_text)
    design = Design.from_json_text(cde_text)  # strict read-back: the reader must accept it

    sheets = build_sds(cde)
    sds_rows = {}
    for name in SDS_SHEETS:
        header, rows = sheets[name]
        sds_rows[name] = write_csv(root / "sds" / f"{name}.csv", header, rows)

    sites = build_sites(data)
    write_csv(root / "sites.csv", ["site", "name", "country", "tz"],
              [[s["site"], s["name"], s["country"], s["tz"]] for s in sites])

    con = vdb.create_vault(root / "vault.db", cde_text, [{k: s[k] for k in ("site", "name", "country", "tz")}
                                                         for s in sites],
                           study=STUDY, casebook_version=CASEBOOK_VERSION, generated_at=FIXED_TIME_ISO,
                           label=STUDY_LABEL)
    con.commit()
    vault_counts = vdb.counts(con)
    vdb.finalize(con)

    write_text(root / "variants" / "no_sds" / "cde.json", cde_text)
    write_json(root / "seed.json", seeds.seed_json())
    odm_sha = sha256_file(odm_path(source_root))
    u_columns = sum(1 for i in items if i["def"].codelist == "YN"
                    and "U" in data["items"].get(i["oid"], {"values": {}})["values"])
    write_text(root / "README", readme_text(cde, items, sites, findings, odm_sha, u_columns))

    items_by_form = {f["name"]: sum(len(g["items"]) for g in f["item_groups"]) for f in cde["forms"]}
    expected = {
        "set": SET_NAME,
        "design_sha256": jcs_sha256(cde),
        "derived_from": {"set": SOURCE_SET, "odm_sha256": odm_sha},
        "design": {
            "format": cde["format"],
            "format_version": cde["format_version"],
            "study": STUDY,
            "casebook_version": CASEBOOK_VERSION,
            "event_groups": len(cde["event_groups"]),
            "events": sum(len(g["events"]) for g in cde["event_groups"]),
            "events_with_date": sum(1 for g in cde["event_groups"] for e in g["events"] if e["has_date"]),
            "repeating_event_groups": [g["name"] for g in cde["event_groups"] if g["repeating"]],
            "forms": len(cde["forms"]),
            "item_groups": sum(len(f["item_groups"]) for f in cde["forms"]),
            "items": design.item_count(),
            "items_by_form": items_by_form,
            "items_by_type": {t: sum(1 for i in items if i["def"].type == t)
                              for t in sorted({i["def"].type for i in items})},
            "type_overrides": {i["oid"]: i["override"] for i in items if i["override"]},
            "derived_items": [],
            "codelists": len(cde["codelists"]),
            "codelist_entries": sum(len(c["entries"]) for c in cde["codelists"]),
            "codelist_sizes": {c["name"]: len(c["entries"]) for c in cde["codelists"]},
            "unit_codelists": len(cde["unit_codelists"]),
            "unit_items": {i["oid"]: i["unit"] for i in items if i["unit"]},
            "rules": len(cde["rules"]),
            "rules_by_kind": {k: sum(1 for r in cde["rules"] if r["kind"] == k) for k in ("derivation", "edit_check")},
            "sites": len(sites),
            "sites_by_country": {c: sum(1 for s in sites if s["country"] == c)
                                 for c in sorted({s["country"] for s in sites})},
        },
        "sds": {"sheets": list(SDS_SHEETS), "rows": sds_rows},
        "template_schema": {"version": TEMPLATE_VERSION, "sha256": template_hash(design)},
        "data_findings": {"codes_not_in_codelist": findings["codes_not_in_codelist"]},
        "vault": {
            "study": STUDY,
            "casebooks": 0,
            "per_level": {k: vault_counts[k] for k in ("sites", "subjects", "event_groups", "events",
                                                       "events_occurred", "events_dno", "forms", "item_groups",
                                                       "item_values")},
            "audit_entries": vault_counts["audit_entries"],
            "loads": vault_counts["loads"],
        },
        "readback": {"only_in_v": {"subjects": 0, "item_values": 0}},
        "inject_files": [],
        "variants": {"no_sds": {"files": ["cde.json"], "cde_identical": True, "sds": False,
                                "rule_effects": "flag_for_review"}},
    }
    write_json(root / "EXPECTED.json", expected)
    manifest = write_manifest(root, SET_NAME, seeds.master)
    return {
        "set": SET_NAME,
        "path": str(root),
        "files": len(manifest["files"]),
        "bytes": sum(f["bytes"] for f in manifest["files"]),
        "casebooks": 0,
        "item_values": vault_counts["item_values"],
        "seconds": round(time.perf_counter() - t0, 2),
    }


# --------------------------------------------------------------------------------------------
# the mapping of R_ist onto V_ist: template r_ist_rave and rulepack r_ist@1
# --------------------------------------------------------------------------------------------
RULEPACK_NAME = "r_ist"
TEMPLATE_NAME = "r_ist_rave"

_RULE_YM = '''id          = "date-ym-un"
version     = 1
class       = "date"
priority    = 100
# R_ist ALLOC.RDATE is a year-month ("1993-03", ODM partialDate). The date reader needs three captured parts, so the
# rule captures an empty third group for the day and declares the empty token as an unknown day: the result with
# partial = "un" is 1993-03-UN (docs/21 section 4.1). Nothing is imputed.
detect      = { kind = "regex", pattern = "^(\\\\d{4})-(0[1-9]|1[0-2])(\\\\d{0})$" }
parse       = { kind = "date", order = "ymd", unknown_tokens = [""], unknown_parts = ["day"] }
shape_total = true
'''
_RULE_TRIM = '''id          = "text-trim"
version     = 1
class       = "text"
priority    = 400
# R_ist: whitespace around the free-text comments of the IST file (capitals, hand-keyed) is reported and removed.
detect      = { kind = "regex", pattern = "^[\\\\s]+|[\\\\s]+$" }
replace     = { with = "", report = "each" }
shape_total = true
'''
_ENUMS_TOML = "# R_ist declares its enum tables in the mapping template (template/r_ist_rave.json).\n"
_SENTINELS_TOML = ("# R_ist: no sentinel list is approved. IST writes 99 for an unknown local time (ALLOC.HOURLOCAL,\n"
                   "# ALLOC.MINLOCAL): that is a human decision of the study team and is left to GATE 2 triage.\n"
                   "[global]\nvalues = []\n\n[global_pending]\nvalues = []\n\n[per_column]\n")
_UNITS_TOML = "# R_ist: no unit conversion is declared (the units are constants of the design's unit codelists).\n"
_RANGES_TOML = "# Soft ranges: none declared by the R_ist template (the design's two edit checks carry the ranges).\n"
_SUBJECT_SHAPES_TOML = (
    "# R_ist: the accepted shapes of the subject key (SubjectKey = IST-<HOSPNUM>-<row of IST_corrected.csv>),\n"
    "# every digit replaced by '#'. The IST hospital numbers have two digits (hospital 77) or three digits (712\n"
    "# of the 759 committed patients): both shapes are the study's own keys, not a format defect.\n"
    "shapes = [\"IST-###-#####\", \"IST-##-#####\"]\n"
)


def _enum_tables(cde: dict) -> dict:
    tables = {}
    for c in cde["codelists"]:
        table = {}
        for e in c["entries"]:
            table[e["code"]] = e["code"]
        for ch in LOWER_CASE_ALIASES.get(c["name"], ""):
            if ch.upper() in table:
                table[ch] = ch.upper()
        tables[f"ist_{c['name'].lower()}_to_code"] = table
    return dict(sorted(tables.items()))


def build_template(meta: dict, data: dict, cde: dict) -> dict:
    items = design_items(meta, data)
    structure = []
    for form in cde["forms"]:
        structure.append({
            "dataset": form["name"], "form": form["name"], "item_group": form["name"],
            "site": {"column": "LocationOID",
                     "ops": [{"op": "regex_extract", "pattern": "^SITE\\.(\\d+)$", "group": 1,
                              "on_no_match": "error"}]},
            "subject": {"column": "SubjectKey"},
            "event": {"column": "StudyEventOID"},
        })
    entries, unit_entries = [], []
    cast_int = {"op": "cast", "to": "int", "decimal_sep": ".", "group_sep": "none"}
    for it in items:
        d = it["def"]
        if d.type == "text":
            ops = [{"op": "trim"}]
        elif d.type == "integer":
            ops = [{"op": "trim"}, dict(cast_int)]
        elif d.type == "unit":
            ops = [{"op": "trim"}, {"op": "cast", "to": "decimal", "scale": d.precision, "decimal_sep": ".",
                                    "group_sep": "none"}]
        elif d.type == "float":
            ops = [{"op": "trim"}, {"op": "cast", "to": "decimal", "scale": d.precision, "decimal_sep": ".",
                                    "group_sep": "none"}]
        elif d.type == "codelist":
            ops = [{"op": "trim"}, {"op": "map_enum", "table": f"ist_{d.codelist.lower()}_to_code",
                                    "on_missing": "error", "target": "codelist"}]
        elif d.type == "date":
            ops = [{"op": "trim"}, {"op": "parse_date", "rules": ["date-ym-un"], "partial": "un"}]
        else:  # pragma: no cover
            raise AssertionError(d.type)
        entries.append({
            # The rave reader names a column by its field OID (`DM.SEX` -> `SEX`): the engine addresses a column
            # as `<object>.<column>`, so a column name carries no `.`; the full ItemOID is kept beside it.
            "source": {"dataset": it["form"], "column": it["oid"].rsplit(".", 1)[-1], "item_oid": it["oid"]},
            "target": {"form": it["form"], "item_group": it["form"], "item": d.name},
            "ops": ops,
        })
        if d.type == "unit":
            unit_entries.append({
                "source": {"constant": True},
                "target": {"form": it["form"], "item_group": it["form"], "item": d.name, "component": "unit"},
                "ops": [{"op": "constant", "value": {"kind": "text", "v": UNIT_VALUE[it["unit"]]}}],
            })
    return {
        "schema": "crucible.mapping_template.v1",
        "template": TEMPLATE_NAME,
        "version": 1,
        "source_profile": "rave",
        "form_set": STUDY,
        "rulepack": f"{RULEPACK_NAME}@1",
        "note": ("R_ist test template (docs/25 section 2B and 5D): the IST-1 Rave ODM package mapped onto its own "
                 "Vault design V_ist. Every item column of the nine objects maps to the item of the same name "
                 "without the form prefix; the unit of an item with a unit codelist is a constant; the site is the "
                 "hospital number of the LocationOID (SITE.<HOSPNUM>); RDATE is a year-month and stays partial "
                 "(1993-03-UN)."),
        "source_profile_technical_list": list(KEY_COLUMNS),
        "structure": structure,
        "entries": entries + unit_entries,
        "enums": _enum_tables(cde),
        "not_mapped": [],
        "not_mapped_design_items": [],
    }


def write_r_ist_mapping(out_root: Path | None = None, source_root: Path | None = None) -> dict:
    """Write ``R_ist/template/r_ist_rave.json`` and ``R_ist/rulepack/`` (not part of any set's MANIFEST)."""
    meta, data = read_source(source_root)
    cde = build_cde(meta, data)
    base = set_dir(SOURCE_SET, out_root)
    write_json(base / "template" / "r_ist_rave.json", build_template(meta, data, cde))
    rp = base / "rulepack"
    remove_tree(rp)
    files = {"rules/001-date-ym-un.toml": _RULE_YM, "rules/030-text-trim.toml": _RULE_TRIM}
    declared = {"units.toml": _UNITS_TOML, "sentinels.toml": _SENTINELS_TOML, "ranges.toml": _RANGES_TOML,
                "enums.toml": _ENUMS_TOML, "subject_shapes.toml": _SUBJECT_SHAPES_TOML}
    for rel, text in {**files, **declared}.items():
        write_text(rp / rel, text)
    sha = lambda t: hashlib.sha256(t.encode("utf-8")).hexdigest()  # noqa: E731
    manifest = {
        "name": RULEPACK_NAME,
        "version": 1,
        "digest_note": "sha256 stands in for the BLAKE3 digest of docs/13 §2.2 (no BLAKE3 in the pinned "
                       "environment)",
        "rules": [{"id": "date-ym-un", "file": "rules/001-date-ym-un.toml", "sha256": sha(_RULE_YM)},
                  {"id": "text-trim", "file": "rules/030-text-trim.toml", "sha256": sha(_RULE_TRIM)}],
        "order": ["date-ym-un", "text-trim"],
        "files": {k: sha(v) for k, v in declared.items()},
    }
    write_json(rp / "manifest.json", manifest)
    return {"template": str(base / "template" / "r_ist_rave.json"), "rulepack": str(rp)}


def main(argv: list[str]) -> int:
    out = Path(argv[1]) if len(argv) >= 2 and argv[0] == "--out" else None
    import json

    print(json.dumps(build(out), indent=2))
    print(json.dumps(write_r_ist_mapping(out), indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
