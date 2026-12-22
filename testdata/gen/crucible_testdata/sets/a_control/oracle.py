"""Oracle of A_control (docs/25 §8.1): the golden outcomes, computed from the written files.

It reads the **written** source package (XPTs, ``queries.csv``, ``attributes.csv``, ``odm.xml``), the
**written** mapping template, bindings and rulepack seed, and the XP-301 design, and applies them on its own:
no code of CRUCIBLE and none of the converter's in-memory state is used. From that it derives

- per (source dataset, form) pair: rows, profile T1/T2/T5 (T3/T4 cannot occur: no ambiguous format and
  no soft rule in the rulepack seed), final row status;
- the ideal migrator package in vaultsim's template schema (events, forms, queries, attributes);
- the load of that package into a copy of the resident ``V_vault/vault.db`` (H-253) with vaultsim, rules on, and the read-back
  comparison (``READBACK_MISMATCH`` must be 0);
- the loss register, the audit archive and the query counts.

``docs/25`` §8.1 names the oracle ``gen/oracle_a.py``; it lives here, beside the set it checks.
"""

from __future__ import annotations

import csv
import datetime as dt
import json
import re
import shutil
import sqlite3
import xml.etree.ElementTree as ET
from collections import Counter, defaultdict
from decimal import ROUND_HALF_EVEN, Decimal, InvalidOperation
from pathlib import Path

from ... import design as D
from ...exactnum import float_text, float_to_int
from ...profiles import GENERIC_ODM_TECHNICAL, PROFILE
from ...provenance import FIELDS as PROVENANCE_FIELDS
from ...provenance import Provenance
from ...structkey import composite_key
from ...writers.xpt import read_xpt

SAS_EPOCH = dt.datetime(1960, 1, 1)
_DEC = re.compile(r"^-?(\d+)(?:\.(\d+))?$")
_TIME = re.compile(r"^([01]\d|2[0-3]):([0-5]\d)$")


class OracleError(RuntimeError):
    pass


# ------------------------------------------------------------------------------------------
# reading
# ------------------------------------------------------------------------------------------
def _xpt_dicts(path: Path) -> list[dict]:
    meta, rows = read_xpt(path)
    cols = meta["columns"]
    return [dict(zip(cols, r)) for r in rows]


def _txt(v) -> str:
    if v is None:
        return ""
    if isinstance(v, float):
        return float_text(v)  # exact binary64 value (docs/21 §0.5.1), never repr()
    return str(v).strip()


def _read_csv(path: Path) -> list[dict]:
    with open(path, encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def odm_counts(path: Path) -> dict:
    """Count CRF history in ``odm.xml`` (streaming)."""
    c = Counter()
    last: dict[tuple, str] = {}
    stack: list[str] = []
    keys: dict[str, str] = {}
    for ev, el in ET.iterparse(path, events=("start", "end")):
        tag = el.tag.rsplit("}", 1)[-1]
        if ev == "start":
            if tag == "SubjectData":
                keys = {"subject": el.get("SubjectKey")}
            elif tag == "ItemGroupData":
                keys["record"] = el.get("{urn:crucible:testdata:legacy}RecordID")
            continue
        if tag == "ItemData":
            c["item_data"] += 1
            c["tx_" + (el.get("TransactionType") or "")] += 1
            last[(keys.get("record"), el.get("ItemOID"))] = el.get("Value")
        elif tag == "AuditRecord":
            c["audit_records"] += 1
        elif tag == "Signature":
            c["signatures"] += 1
        elif tag == "SubjectData":
            c["subjects"] += 1
        elif tag == "StudyEventData":
            c["study_events"] += 1
        elif tag == "FormData":
            c["forms"] += 1
        elif tag == "ItemGroupData":
            c["item_groups"] += 1
        if tag in ("ItemData", "ItemGroupData", "FormData", "StudyEventData", "SubjectData"):
            el.clear()
    return {"counts": dict(sorted(c.items())), "last_values": last}


# ------------------------------------------------------------------------------------------
# value operations (the template's ops, applied independently)
# ------------------------------------------------------------------------------------------
class Cell:
    """Result of mapping one source cell: target value, unit, policy used, error code."""

    __slots__ = ("value", "unit", "policy", "error")

    def __init__(self, value=None, unit=None, policy=None, error=None):
        self.value, self.unit, self.policy, self.error = value, unit, policy, error


def parse_crf_date(text: str, months: list[str], allow_unknown: bool) -> Cell:
    m = re.fullmatch(r"(\d{2}|UN) ([A-Z]{3}) (\d{4})", text)
    if not m:
        return Cell(error="DATE_FORMAT")
    d, mon, y = m.groups()
    if mon == "UNK":
        mo = "UN"
    elif mon in months:
        mo = f"{months.index(mon) + 1:02d}"
    else:
        return Cell(error="DATE_FORMAT")
    if mo == "UN" and d != "UN":
        return Cell(error="DATE_FORMAT")
    if (d == "UN" or mo == "UN") and not allow_unknown:
        return Cell(error="PARTIAL_DATE_NOT_ALLOWED")
    if d != "UN":
        try:
            dt.date(int(y), int(mo), int(d))
        except ValueError:
            return Cell(error="DATE_INVALID")
    return Cell(f"{y}-{mo}-{d}")


def _check_decimal(v: str, length, precision) -> str | None:
    m = _DEC.match(v)
    if not m:
        return "NOT_A_NUMBER"
    ip, fp = m.group(1), m.group(2) or ""
    if precision is not None and len(fp) > precision:
        return "PRECISION_EXCEEDED"
    if length is not None and len(ip.lstrip("0") or "0") + len(fp) > length:
        return "LENGTH_EXCEEDED"
    return None


class Mapper:
    def __init__(self, template: dict, rulepack: dict, extra_items: dict | None = None,
                 extra_codelists: dict | None = None):
        """``extra_items`` / ``extra_codelists``: items and codelists added by the approved design changes
        (read from the change files, H-249), ``{(form, item): ItemDef}`` and ``{name: [codes]}``."""
        self.extra_items = extra_items or {}
        self.extra_codelists = extra_codelists or {}
        self.t = template
        self.enums = template["enums"]
        self.months = rulepack["date_rules"][0]["months"]
        self.units = rulepack["units"]
        self.sentinels = {s["column"]: set(s["values"]) for s in rulepack["sentinels"]}
        self.items = {}
        for e in template["items"]:
            self.items[e["entry"]] = e
        self.unit_codes = {n: {c for c, _ in units} for n, units, _ in D.UNIT_CODELISTS}

    def item_def(self, form: str, item: str):
        if (form, item) in self.extra_items:
            return self.extra_items[(form, item)]
        return D.item_def(form, item)

    def codelist_codes(self, name: str) -> list[str]:
        if name in self.extra_codelists:
            return self.extra_codelists[name]
        return D.codelist_codes(name)

    def ops(self, entry: str) -> list[dict]:
        return self.items[entry]["ops"]

    def map_cell(self, entry: str, form: str, item: str, raw: str, unit_raw: str | None = None) -> Cell:
        """Apply the entry's ops to a non-empty trimmed value."""
        it = self.item_def(form, item)
        v = raw.strip()
        if not v:
            return Cell()
        policy = None
        for op in self.ops(entry):
            k = op["op"]
            if k == "trim":
                v = v.strip()
            elif k == "null_map":
                if v in self.sentinels[op["sentinels"]]:
                    return Cell(None, policy="SENTINEL_NULL")
            elif k == "map_enum":
                tab = self.enums[op["table"]]
                if v not in tab:
                    return Cell(error="CODELIST_CODE_UNKNOWN")
                v = tab[v]
            elif k == "regex_extract":
                m = re.fullmatch(op["pattern"], v)
                if not m:
                    return Cell(error="PATTERN_MISMATCH")
                v = m.group(op["group"])
            elif k == "cast":
                if op["to"] == "int":
                    if not re.fullmatch(r"-?\d+", v):
                        return Cell(error="NOT_AN_INTEGER")
                    v = str(int(v))
                else:
                    # text -> decimal at the item's scale (docs/21 §3). The source is char (RAW_TEXT), so no
                    # binary float is involved: no rounding is declared, and a text with more decimals than
                    # the scale stays as it is so that _final reports PRECISION_EXCEEDED (no silent rounding).
                    if not isinstance(op.get("scale"), int):
                        raise OracleError(f"cast without an integer scale in {entry}")
                    try:
                        Decimal(v)
                    except InvalidOperation:
                        return Cell(error="NOT_A_NUMBER")
            elif k == "parse_date":
                c = parse_crf_date(v, self.months, op["partial"] == "un")
                if c.error:
                    return c
                v = c.value
            elif k == "normalize_unit":
                spec = self.units[op["analyte"]]
                u = (unit_raw or "").strip()
                if u not in spec["from"]:
                    return Cell(error="UNIT_CODE_UNKNOWN")
                f = Decimal(spec["from"][u])
                if f != 1:
                    q = Decimal(1).scaleb(-int(spec["scale"]))
                    v = str((Decimal(v) * f).quantize(q, rounding=ROUND_HALF_EVEN))
                    policy = "UNIT_CONVERTED"
                return self._final(it, v, spec["canonical"], policy)
            else:
                raise OracleError(f"unsupported op {k} in {entry}")
        unit = None
        if it.type == "unit":
            ue = self.items[entry]["unit"]
            u = (unit_raw or "").strip()
            for op in ue["ops"]:
                if op["op"] == "map_enum":
                    if u not in self.enums[op["table"]]:
                        return Cell(error="UNIT_CODE_UNKNOWN")
                    u = self.enums[op["table"]][u]
            unit = u or None
        return self._final(it, v, unit, policy)

    def _final(self, it, v, unit, policy) -> Cell:
        err = None
        if it.type == "text":
            err = "LENGTH_EXCEEDED" if it.length and len(v) > it.length else None
        elif it.type == "integer":
            err = "LENGTH_EXCEEDED" if it.length and len(v.lstrip("-")) > it.length else None
        elif it.type in ("float", "unit"):
            err = _check_decimal(v, it.length, it.precision)
            if not err and it.type == "unit":
                ucl = dict((n, (codes, dflt)) for n, codes, dflt in
                           [(n, {c for c, _ in u}, d) for n, u, d in D.UNIT_CODELISTS])[it.unit_codelist]
                u = unit or ucl[1]
                err = "UNIT_MISSING" if not u else (None if u in ucl[0] else "UNIT_CODE_UNKNOWN")
        elif it.type == "codelist":
            err = None if v in self.codelist_codes(it.codelist) else "CODELIST_CODE_UNKNOWN"
        elif it.type == "checkbox":
            err = None if v in ("true", "false") else "CHECKBOX_VALUE"
        elif it.type == "time":
            err = None if _TIME.match(v) else "TIME_FORMAT"
        return Cell(None if err else v, unit, policy, err)


# ------------------------------------------------------------------------------------------
# the oracle
# ------------------------------------------------------------------------------------------
LOG_FORMS = ("AE", "CM", "EX", "MH")
FORM_PAIRS = ("DM", "VS", "LB", "AE", "CM", "EX", "MH", "DS", "QS")


def read_changes(changes_dir: Path) -> list[dict]:
    """The scripted design changes (``crucible.design_change.v1``) in application order (by change id)."""
    return [json.loads(p.read_text(encoding="utf-8")) for p in sorted(Path(changes_dir).glob("DC-*.json"))]


def _change_items(changes: list[dict]) -> tuple[dict, dict]:
    """Approved items and new codelists of the changes, as the oracle's own item definitions."""
    items, cls = {}, {}
    for ch in changes:
        for x in ch["items"]:
            if x["review"]["decision"] != "APPROVED":
                continue
            p = x["proposal"]
            if x.get("new_codelist"):
                cls[x["new_codelist"]["name"]] = [e["code"] for e in x["new_codelist"]["entries"]]
            allow = ()
            for nf in ch.get("new_forms", []):
                for q in nf["items"]:
                    if q["item"] == p["item"] and nf["form"] == p["form"]:
                        allow = tuple(q.get("allow_unknown") or ())
            items[(p["form"], p["item"])] = D.ItemDef(p["item"], p["label"], p["type"], length=p.get("length"),
                                                      precision=p.get("precision"), codelist=p.get("codelist"),
                                                      allow_unknown=allow)
    return items, cls


def evaluate_triage(data: dict) -> dict:
    """The declared triage rules (docs/25 §3.6 A-F2), evaluated on the written XPTs."""
    death = {r["SUBJID"] for r in data["DS"] if _txt(r.get("DSDECOD")) == "DEATH"}
    bad = sum(1 for r in data["DM"] if _txt(r.get("DTHFL")) != ("Y" if r["SUBJID"] in death else ""))
    sv = {(r["SUBJID"], r["EVENTOID"], _txt(r["EVENTSEQ"])): _txt(r["SVSTDAT"]) for r in data["SV"]}
    qs_bad = sum(1 for r in data["QS"] if _txt(r.get("QSDAT")) != sv.get((r["SUBJID"], r["EVENTOID"],
                                                                          _txt(r["EVENTSEQ"])), None))
    return {"DM.DTHFL": {"triage_class": "REDUNDANT" if bad == 0 else "CLINICAL", "rows_checked": len(data["DM"]),
                         "counter_examples": bad, "non_empty": sum(1 for r in data["DM"] if _txt(r.get("DTHFL"))),
                         "proof": "DTHFL = 'Y' iff the subject has DS.DSDECOD = 'DEATH', empty otherwise"},
            "QS.QSDAT": {"triage_class": "REDUNDANT" if qs_bad == 0 else "CLINICAL", "rows_checked": len(data["QS"]),
                         "counter_examples": qs_bad, "non_empty": sum(1 for r in data["QS"] if _txt(r.get("QSDAT"))),
                         "proof": "QSDAT = SV.SVSTDAT of the same subject and legacy event (EVENTOID, EVENTSEQ); "
                                  "SV.SVSTDAT is MAPPED to the event date"}}


def run(source: Path, template_dir: Path, vault_db: Path, sites_csv: Path, work: Path,
        changes_dir: Path | None = None) -> dict:
    """``vault_db`` is the resident vault (``V_vault/vault.db``, H-253): the oracle loads into a fresh copy
    of it after registering A_control's sites from ``sites_csv`` and applying the approved design changes of
    ``changes_dir`` with ``vaultsim apply-design-change`` (H-249)."""
    source, template_dir, work = Path(source), Path(template_dir), Path(work)
    changes = read_changes(changes_dir) if changes_dir else []
    template = json.loads((template_dir / "mapping_template.json").read_text(encoding="utf-8"))
    bindings = json.loads((template_dir / "study_bindings.json").read_text(encoding="utf-8"))
    rulepack = json.loads((template_dir / "rulepack_seed.json").read_text(encoding="utf-8"))
    package = json.loads((source / "package.json").read_text(encoding="utf-8"))
    extra_items, extra_cls = _change_items(changes)
    mp = Mapper(template, rulepack, extra_items, extra_cls)
    data = {d["name"]: _xpt_dicts(source / d["file"]) for d in package["datasets"]}
    triage = evaluate_triage(data)
    if not any(f == "QS" for f, _ in extra_items):
        raise OracleError("no approved design change adds form QS (A-F1)")
    proposed = {(x["source"]["dataset"], x["source"]["column"]) for ch in changes for x in ch["items"]}
    for key, t in triage.items():
        ds, col = key.split(".")
        if (t["triage_class"] == "CLINICAL") != ((ds, col) in proposed):
            raise OracleError(f"triage of {key} is {t['triage_class']} but the design changes "
                              f"{'do not propose' if t['triage_class'] == 'CLINICAL' else 'propose'} it")
    visit_event = {r["legacy_event_oid"]: r["event"] for r in bindings["visit_to_event"]}
    name_event = {r["pilot_visit"]: r["event"] for r in bindings["visit_name_to_event"]}
    name_oid = {r["pilot_visit"]: r["legacy_event_oid"] for r in bindings["visit_to_event"]}

    errors: list[dict] = []  # T5 cells
    used: dict[tuple, str] = {}  # (dataset, row index, column) -> value | sentinel | error (H-251 lineage)
    prov = Provenance(source)
    subjects = {(r["SITEID"], r["SUBJID"]) for r in data["DM"]}
    site_of = {s: site for site, s in subjects}

    # ---------------- events ----------------
    events: dict[tuple, dict] = {}            # (subj, eg, egseq, ev) -> row
    legacy_event: dict[tuple, tuple] = {}     # (subj, legacy oid, legacy seq) -> (eg, egseq, ev)
    uns: dict[str, list] = defaultdict(list)
    sv_dates: dict[tuple, str] = {}
    for i, r in enumerate(data["SV"]):
        subj, oid, seq = r["SUBJID"], r["EVENTOID"], _txt(r["EVENTSEQ"])
        ev = visit_event.get(oid)
        if ev is None:
            raise OracleError(f"SV row {i + 1}: visit {oid} not in the visit map")
        c = mp.map_cell("SV.SVSTDAT", "DS", "DSSTDAT", r["SVSTDAT"]) if r["SVSTDAT"] else Cell(error="DATE_MISSING")
        if c.error:
            errors.append({"dataset": "SV", "xpt_row": i + 1, "column": "SVSTDAT", "reason_code": c.error})
            continue
        sv_dates[(subj, oid, seq)] = c.value
        used[("SV", i, "SVSTDAT")] = "value"
        if ev == "UNS":
            uns[subj].append((c.value, float(r["VISITNUM"]), int(seq), oid, seq, r["RECORDID"]))
            continue
        k = (subj, ev, 1, ev)
        if k in events:
            raise OracleError(f"two SV visits map to {k}")
        events[k] = {"date": c.value, "origin": "SV", "record": r["RECORDID"]}
        legacy_event[(subj, oid, seq)] = (ev, 1, ev)
    for subj, lst in uns.items():
        for n, (date, _, _, oid, seq, rid) in enumerate(sorted(lst), start=1):
            events[(subj, "UNS", n, "UNS")] = {"date": date, "origin": "SV", "record": rid}
            legacy_event[(subj, oid, seq)] = ("UNS", n, "UNS")
    n_sv_events = len(events)
    eot_from_ds = 0
    ds_by_subj = defaultdict(list)
    for i, r in enumerate(data["DS"]):
        ds_by_subj[r["SUBJID"]].append((i, r))
    for subj in sorted(ds_by_subj):
        if (subj, "EOT", 1, "EOT") in events:
            continue
        disp = [r for _, r in ds_by_subj[subj] if r["DSCAT"] == "DISPOSITION EVENT"]
        if len(disp) != 1:
            raise OracleError(f"{subj}: {len(disp)} DISPOSITION EVENT records")
        c = mp.map_cell("DS.DSSTDAT", "DS", "DSSTDAT", disp[0]["DSSTDAT"])
        if c.error:
            raise OracleError(f"{subj}: DS date {c.error}")
        events[(subj, "EOT", 1, "EOT")] = {"date": c.value, "origin": "DS", "record": disp[0]["RECORDID"]}
        eot_from_ds += 1
    logs_subjects = sorted({r["SUBJID"] for f in LOG_FORMS for r in data[f]})
    for subj in logs_subjects:
        events[(subj, "LOGS", 1, "LOGS")] = {"date": None, "origin": "LOGS", "record": None}

    # ---------------- forms ----------------
    forms: dict[str, list[dict]] = defaultdict(list)
    pairs: dict[str, dict] = {}
    hierarchy_missing: list[dict] = []
    patterns = Counter()
    value_index: dict[tuple, str] = {}        # (dataset, recordid|row, column) -> target key for queries
    record_key: dict[tuple, tuple] = {}       # (subj, form oid, form seq, ig seq / None) -> target igkey

    def add_row(ds: str, i: int, form: str, key: tuple, mapped: dict, prov_id: str | None) -> None:
        site, subj, eg, egseq, ev, fseq, igseq = key
        row = {"site": site, "subject": subj, "event_group": eg, "event_group_seq": str(egseq), "event": ev,
               "form": form, "form_seq": str(fseq), "item_group": form, "item_group_seq": str(igseq),
               **{k: v or "" for k, v in prov.row(prov_id).items()}}
        for item, c in mapped.items():
            if c.value is not None:
                row[item] = c.value
                if mp.item_def(form, item).type == "unit" and c.unit:
                    row[item + "__UNIT"] = c.unit
        forms[form].append(row)

    def map_row(ds: str, form: str, i: int, r: dict) -> tuple[dict, str]:
        mapped, profile = {}, "T1"
        for entry, e in mp.items.items():
            if e["source"].get("dataset") != ds or ds == "LB" and e["entry"].startswith("LB.LBDTM"):
                continue
            tgt = e["target"]
            if "columns" in e["source"]:
                vcol, ucol = e["source"]["columns"]
                raw, uraw = _txt(r.get(vcol)), _txt(r.get(ucol))
                col = vcol
            else:
                col = e["source"]["column"]
                raw, uraw = _txt(r.get(col)), None
            if not raw:
                continue
            c = mp.map_cell(entry, form, tgt["item"], raw, uraw)
            used[(ds, i, col)] = "error" if c.error else ("sentinel" if c.value is None else "value")
            if uraw and "columns" in e["source"] and not c.error:
                used[(ds, i, e["source"]["columns"][1])] = "value"
            if c.error:
                errors.append({"dataset": ds, "xpt_row": i + 1, "column": col, "reason_code": c.error})
                profile = "T5"
            elif c.policy:
                patterns[(ds, col, c.policy, raw if c.policy == "SENTINEL_NULL" else uraw)] += 1
                if profile == "T1":
                    profile = "T2"
            mapped[tgt["item"]] = c
        return mapped, profile

    def new_pair(ds, form):
        pairs[ds] = {"source": ds, "form": form, "rows": 0, "profile": Counter(), "final": Counter()}
        return pairs[ds]

    # DM -> SCR
    p = new_pair("DM", "DM")
    for i, r in enumerate(data["DM"]):
        subj = r["SUBJID"]
        p["rows"] += 1
        if (subj, "SCR", 1, "SCR") not in events:
            hierarchy_missing.append({"dataset": "DM", "xpt_row": i + 1, "reason_code": "HIERARCHY_INCOMPLETE"})
            p["profile"]["T5"] += 1
            continue
        mapped, prof = map_row("DM", "DM", i, r)
        p["profile"][prof] += 1
        key = (r["SITEID"], subj, "SCR", 1, "SCR", 1, 1)
        add_row("DM", i, "DM", key, mapped, r["RECORDID"])
        record_key[(subj, "DM", _txt(r["FORMSEQ"]), _txt(r["IGSEQ"]))] = key
        record_key[(subj, "DM", _txt(r["FORMSEQ"]), None)] = key

    # VS -> event of the legacy visit; item group sequence by legacy IGSEQ within the event
    p = new_pair("VS", "VS")
    vs_groups = defaultdict(list)
    for i, r in enumerate(data["VS"]):
        p["rows"] += 1
        tgt = legacy_event.get((r["SUBJID"], r["EVENTOID"], _txt(r["EVENTSEQ"])))
        if tgt is None:
            hierarchy_missing.append({"dataset": "VS", "xpt_row": i + 1, "reason_code": "HIERARCHY_INCOMPLETE"})
            p["profile"]["T5"] += 1
            continue
        vs_groups[(r["SITEID"], r["SUBJID"], *tgt)].append((int(r["IGSEQ"]), i, r))
    for (site, subj, eg, egseq, ev), lst in sorted(vs_groups.items()):
        for n, (_, i, r) in enumerate(sorted(lst), start=1):
            mapped, prof = map_row("VS", "VS", i, r)
            p["profile"][prof] += 1
            key = (site, subj, eg, egseq, ev, 1, n)
            add_row("VS", i, "VS", key, mapped, r["RECORDID"])
            record_key[(subj, "VS", r["EVENTOID"], _txt(r["EVENTSEQ"]), _txt(r["FORMSEQ"]), _txt(r["IGSEQ"]))] = key

    # LB -> event by visit name; LBDAT/LBTIM from the SAS datetime
    p = new_pair("LB", "LB")
    lb_groups = defaultdict(list)
    test_order = {c: k for k, c in enumerate(D.codelist_codes("LBTESTCD"))}
    for i, r in enumerate(data["LB"]):
        p["rows"] += 1
        subj, visit = r["SUBJID"], r["VISIT"]
        oid = name_oid.get(visit)
        tgt = None
        if oid is not None and name_event[visit] != "UNS":
            tgt = (name_event[visit], 1, name_event[visit])
            if (subj, *tgt) not in events:
                tgt = None
        elif oid is not None:
            cands = [v for (s, o, _), v in legacy_event.items() if s == subj and o == oid]
            tgt = cands[0] if len(cands) == 1 else None
        if tgt is None:
            hierarchy_missing.append({"dataset": "LB", "xpt_row": i + 1, "reason_code": "HIERARCHY_INCOMPLETE"})
            p["profile"]["T5"] += 1
            continue
        if r["LBDTM"] is None:
            errors.append({"dataset": "LB", "xpt_row": i + 1, "column": "LBDTM", "reason_code": "DATE_MISSING"})
            p["profile"]["T5"] += 1
            continue
        t = SAS_EPOCH + dt.timedelta(seconds=float_to_int(r["LBDTM"]))  # whole seconds; a fraction is an error
        assert t.second == 0, (i, t)  # cast to time HH:mm without seconds=truncate (docs/21 §3, H-257)
        lbdat, lbtim = t.date().isoformat(), t.strftime("%H:%M")
        lb_groups[(r["SITEID"], subj, *tgt)].append(
            ((lbdat, lbtim, test_order.get(r["LBTESTCD"], 10**6),
              composite_key([r["SUBJID"], r["VISIT"], r["LBTESTCD"]])), i, r, lbdat, lbtim))  # docs/21 §0.6 rule 3
    for (site, subj, eg, egseq, ev), lst in sorted(lb_groups.items()):
        for n, (_, i, r, lbdat, lbtim) in enumerate(sorted(lst), start=1):
            mapped, prof = map_row("LB", "LB", i, r)
            used[("LB", i, "LBDTM")] = "value"
            mapped["LBDAT"] = Cell(lbdat)
            mapped["LBTIM"] = Cell(lbtim)
            mapped["LBSRC"] = Cell("CENTRAL")
            p["profile"][prof] += 1
            add_row("LB", i, "LB", (site, subj, eg, egseq, ev, 1, n), mapped, None)

    # logs -> LOGS, form sequence by legacy FORMSEQ
    for f in LOG_FORMS:
        p = new_pair(f, f)
        by_subj = defaultdict(list)
        for i, r in enumerate(data[f]):
            p["rows"] += 1
            by_subj[(r["SITEID"], r["SUBJID"])].append((int(r["FORMSEQ"]), i, r))
        for (site, subj), lst in sorted(by_subj.items()):
            for n, (_, i, r) in enumerate(sorted(lst), start=1):
                mapped, prof = map_row(f, f, i, r)
                p["profile"][prof] += 1
                key = (site, subj, "LOGS", 1, "LOGS", n, 1)
                add_row(f, i, f, key, mapped, r["RECORDID"])
                record_key[(subj, f, _txt(r["FORMSEQ"]), _txt(r["IGSEQ"]))] = key
                record_key[(subj, f, _txt(r["FORMSEQ"]), None)] = key

    # DS -> EOT, item group sequence by (date, legacy IGSEQ)
    p = new_pair("DS", "DS")
    for subj, lst in sorted(ds_by_subj.items()):
        ordered = []
        for i, r in lst:
            p["rows"] += 1
            c = mp.map_cell("DS.DSSTDAT", "DS", "DSSTDAT", r["DSSTDAT"])
            ordered.append(((c.value is None, c.value or "", int(r["IGSEQ"])), i, r))  # NULL last (§0.6 rule 3)
        for n, (_, i, r) in enumerate(sorted(ordered), start=1):
            mapped, prof = map_row("DS", "DS", i, r)
            p["profile"][prof] += 1
            key = (r["SITEID"], subj, "EOT", 1, "EOT", 1, n)
            add_row("DS", i, "DS", key, mapped, r["RECORDID"])
            record_key[(subj, "DS", r["EVENTOID"], _txt(r["EVENTSEQ"]), _txt(r["FORMSEQ"]), _txt(r["IGSEQ"]))] = key

    # QS -> form QS of DC-A-01: event of the legacy visit; item group sequence by legacy IGSEQ within the event
    p = new_pair("QS", "QS")
    qs_groups = defaultdict(list)
    for i, r in enumerate(data["QS"]):
        p["rows"] += 1
        tgt = legacy_event.get((r["SUBJID"], r["EVENTOID"], _txt(r["EVENTSEQ"])))
        if tgt is None:
            hierarchy_missing.append({"dataset": "QS", "xpt_row": i + 1, "reason_code": "HIERARCHY_INCOMPLETE"})
            p["profile"]["T5"] += 1
            continue
        qs_groups[(r["SITEID"], r["SUBJID"], *tgt)].append((int(r["IGSEQ"]), i, r))
    for (site, subj, eg, egseq, ev), lst in sorted(qs_groups.items()):
        for n, (_, i, r) in enumerate(sorted(lst), start=1):
            mapped, prof = map_row("QS", "QS", i, r)
            p["profile"][prof] += 1
            add_row("QS", i, "QS", (site, subj, eg, egseq, ev, 1, n), mapped, r["RECORDID"])

    for ds, pr in pairs.items():
        loaded = pr["rows"] - pr["profile"]["T5"]
        pr["final"]["LOADED_CREATED"] = loaded
        pr["final"]["HELD"] = pr["profile"]["T5"]
    sv_pair = {"source": "SV", "form": None, "rows": len(data["SV"]), "profile": Counter(T1=len(data["SV"])),
               "final": Counter(LOADED_CREATED=len(data["SV"]))}

    # ---------------- queries ----------------
    qrows = _read_csv(source / "queries.csv")
    threads: dict[str, list] = defaultdict(list)
    for m in qrows:
        threads[m["QUERYID"]].append(m)
    status = template["enums"]["query_status"]
    vs_items = {e["source"]["columns"][0]: e["target"]["item"] for e in template["items"]
                if e["source"].get("dataset") == "VS" and "columns" in e["source"]}
    item_of = {(e["source"]["dataset"], e["source"].get("column")): e["target"]["item"] for e in template["items"]
               if isinstance(e["target"], dict) and "dataset" in e["source"]
               and not e["entry"].startswith("LB.LBDTM")}  # one column, two items (LBDAT, LBTIM)
    q_out, not_transferable, q_orphan = [], [], []
    form_rows_by_key = {}
    for f, rows in forms.items():
        for row in rows:
            form_rows_by_key[(row["site"], row["subject"], row["event_group"], row["event_group_seq"], row["event"],
                              f, row["form_seq"], f, row["item_group_seq"])] = row
    for qid in sorted(threads):
        msgs = sorted(threads[qid], key=lambda m: int(m["MSGSEQ"]))
        m0 = msgs[0]
        if m0["LEVEL"] != "ITEM":
            not_transferable.append(qid)
            continue
        subj, f = m0["SUBJID"], m0["FORMOID"]
        if f in ("VS", "DS"):
            key = record_key.get((subj, f, m0["EVENTOID"], m0["EVENTSEQ"], m0["FORMSEQ"], m0["IGSEQ"]))
            item = vs_items.get(m0["ITEMOID"]) or item_of.get((f, m0["ITEMOID"]))
        else:
            key = record_key.get((subj, f, m0["FORMSEQ"], m0["IGSEQ"]))
            item = item_of.get((f, m0["ITEMOID"]))
        row = form_rows_by_key.get((key[0], key[1], key[2], str(key[3]), key[4], f, str(key[5]), f, str(key[6]))) \
            if key else None
        if row is None or item is None or not row.get(item):
            q_orphan.append(qid)
            continue
        for m in msgs:
            q_out.append({"query_id": qid, "level": "item", "site": key[0], "subject": key[1],
                          "event_group": key[2], "event_group_seq": str(key[3]), "event": key[4], "form": f,
                          "form_seq": str(key[5]), "item_group": f, "item_group_seq": str(key[6]), "item": item,
                          "msg_seq": m["MSGSEQ"], "status": status[m["STATUS"]], "text": m["MSGTEXT"],
                          "time_local": m["DATETIME_LOCAL"]})

    # ---------------- attributes ----------------
    arows = _read_csv(source / "attributes.csv")
    a_out = []
    for a in arows:
        if a["LEVEL"] == "SUBJECT":
            a_out.append({"level": "subject", "site": a["SITEID"], "subject": a["SUBJID"],
                          "attribute": a["ATTRIBUTE"], "value": "true" if a["VALUE"] == "Y" else a["VALUE"]})
        elif a["LEVEL"] == "FORM":
            key = record_key[(a["SUBJID"], a["FORMOID"], a["FORMSEQ"], None)]
            a_out.append({"level": "form", "site": key[0], "subject": key[1], "event_group": key[2],
                          "event_group_seq": str(key[3]), "event": key[4], "form": a["FORMOID"],
                          "form_seq": str(key[5]), "attribute": a["ATTRIBUTE"],
                          "value": "true" if a["VALUE"] == "Y" else a["VALUE"]})
        else:
            raise OracleError(f"unexpected attribute level {a['LEVEL']}")
    odm = odm_counts(source / "odm.xml")
    oc = odm["counts"]
    # ESIG: one per signed subject (signatures are at subject level in the legacy ODM)
    signed = _signed_subjects(source / "odm.xml")
    for subj in sorted(signed):
        a_out.append({"level": "subject", "site": site_of[subj], "subject": subj, "attribute": "ESIG",
                      "value": "true"})

    # last ODM transaction = XPT value (docs/25 §6.2)
    odm_mismatch = 0
    for ds in ("DM", "VS", "AE", "CM", "EX", "MH", "DS", "SV", "QS"):
        items = [c["xpt"] for c in next(d for d in package["datasets"] if d["name"] == ds)["columns"]
                 if c["role"] in ("item", "unit")]
        for r in data[ds]:
            for col in items:
                v = _txt(r.get(col))
                if v and odm["last_values"].get((r["RECORDID"], col)) != v:
                    odm_mismatch += 1

    # ---------------- events.csv ----------------
    ev_out = []
    for (subj, eg, egseq, ev), e in sorted(events.items()):
        ev_out.append({"site": site_of[subj], "subject": subj, "event_group": eg, "event_group_seq": str(egseq),
                       "event": ev, "event_date": e["date"] or "", "did_not_occur": "false",
                       **(prov.row(e["record"]) if e["record"] else prov.derived())})

    # ---------------- vaultsim load + read-back ----------------
    load = _load_and_read_back(vault_db, sites_csv, work, forms, ev_out, q_out, a_out, changes)

    # ---------------- source outcomes and A -> B lineage (H-249, H-250, H-251) ----------------
    outcomes, lineage = _outcomes(package, data, template, triage, changes, used, forms, ev_out, pairs, sv_pair,
                                  load)

    # ---------------- assemble ----------------
    def pair_json(pr):
        prof = {k: int(pr["profile"].get(k, 0)) for k in ("T1", "T2", "T3", "T4", "T5")}
        fin = {k: int(pr["final"].get(k, 0)) for k in ("LOADED_CREATED", "HELD", "DEST_REJECTED", "NOT_SENT",
                                                       "ARCHIVED_ONLY")}
        return {"source": pr["source"], "form": pr["form"], "rows": pr["rows"], "profile": prof, "t6": 0,
                "final_row_status": fin}

    pair_list = [pair_json(pairs[ds]) for ds in FORM_PAIRS] + [pair_json(sv_pair)]
    pair_list[-1]["target"] = "events (SV.SVSTDAT -> event date)"
    pair_list[FORM_PAIRS.index("QS")]["design_change"] = "DC-A-01"
    n_item_values = sum(1 for f, rows in forms.items() for row in rows for k, v in row.items()
                        if v and k not in ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                           "form_seq", "item_group", "item_group_seq", *PROVENANCE_FIELDS)
                        and not k.endswith("__UNIT"))
    dthfl = sum(1 for r in data["DM"] if _txt(r.get("DTHFL")))
    pattern_list = [{"dataset": ds, "column": col, "policy": pol, "value_as_entered": val, "cells": n}
                    for (ds, col, pol, val), n in sorted(patterns.items())]
    return {
        "events": ev_out,
        "forms": forms,
        "queries": q_out,
        "attributes": a_out,
        "result": {
            "pairs": pair_list,
            "t5_cells": sorted(errors, key=lambda e: (e["dataset"], e["xpt_row"], e["column"])),
            "hierarchy_incomplete": hierarchy_missing,
            "patterns": pattern_list,
            "events": {"from_sv": n_sv_events, "eot_from_ds": eot_from_ds, "logs": len(logs_subjects),
                       "uns": sum(1 for k in events if k[1] == "UNS"), "total": len(events)},
            "package_per_level": {"subjects": len({(r["site"], r["subject"]) for r in ev_out}),
                                  "events_occurred": len(ev_out), "events_dno": 0,
                                  "forms": len({(r["site"], r["subject"], r["event_group"], r["event_group_seq"],
                                                 r["event"], f, r["form_seq"]) for f, rows in forms.items()
                                                for r in rows}),
                                  "item_groups": sum(len(v) for v in forms.values()),
                                  "item_values": n_item_values},
            "forms_by_name": {f: len({(r["subject"], r["event_group"], r["event_group_seq"], r["form_seq"])
                                      for r in rows}) for f, rows in sorted(forms.items())},
            "item_groups_by_name": {f: len(rows) for f, rows in sorted(forms.items())},
            "queries": {"threads": len(threads), "messages": len(qrows), "carried": len({q["query_id"] for q in q_out}),
                        "carried_messages": len(q_out), "not_transferable": len(not_transferable),
                        "orphaned": len(q_orphan)},
            "attributes": {"legacy_rows": len(arows), "package_rows": len(a_out),
                           "by_name": dict(sorted(Counter(a["attribute"] for a in a_out).items()))},
            "odm": oc,
            "odm_last_transaction_mismatches": odm_mismatch,
            "signed_subjects": len(signed),
            "dthfl_non_empty": dthfl,
            "triage": triage,
            "changes": changes,
            "outcomes": outcomes,
            "lineage": lineage,
            "load": load,
        },
    }


def _signed_subjects(path: Path) -> set[str]:
    out, subj = set(), None
    for ev, el in ET.iterparse(path, events=("start", "end")):
        tag = el.tag.rsplit("}", 1)[-1]
        if ev == "start" and tag == "SubjectData":
            subj = el.get("SubjectKey")
        elif ev == "end" and tag == "Signature":
            out.add(subj)
        elif ev == "end" and tag in ("ItemData", "ItemGroupData", "FormData", "StudyEventData", "SubjectData"):
            el.clear()
    return out


def _load_and_read_back(vault_db: Path, sites_csv: Path, work: Path, forms, events, queries, attributes,
                        changes: list[dict]) -> dict:
    from vaultsim import db as vdb
    from vaultsim.design import Design, apply_design_change
    from vaultsim.loader import load_package
    from vaultsim.ops import add_sites
    from vaultsim.template import write_package
    from vaultsim.snapshot import compare, snapshot

    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    db = work / "vault.db"
    shutil.copyfile(vault_db, db)
    con = vdb.connect(db)
    sites = _read_csv(sites_csv)
    clash = [s["site"] for s in sites
             if con.execute("SELECT 1 FROM site WHERE site = ?", (s["site"],)).fetchone() is not None]
    before_design = json.loads(vdb.design_json(con))
    con.close()
    if clash:
        raise OracleError(f"A_control sites already in the resident vault: {clash}")
    added_sites = add_sites(db, sites_csv)["added"]
    snap0 = snapshot(db)
    applied = []
    for ch in changes:
        v = apply_design_change(db, ch)
        applied.append({"change_id": ch["change_id"], "casebook_version": str(v)})
    con = vdb.connect(db)
    design = Design.from_json_text(vdb.design_json(con))
    after_design = json.loads(vdb.design_json(con))
    con.close()
    verification = _verify_design(before_design, after_design, changes)
    snap1 = snapshot(db)
    if snap1["hashes"] != snap0["hashes"]:
        raise OracleError("a design change altered a stored casebook")
    pkg = work / "package"
    write_package(pkg, design, forms=forms, events=events, queries=queries, attributes=attributes)
    res = load_package(db, pkg, rules=True)
    counts = {t: {s: n for s, n in sorted(v.items())} for t, v in sorted(res.counts.items())}
    listings = Counter((sheet, reason) for sheet, _, _, reason, _ in res.listings)

    con = sqlite3.connect(db)
    vault = {}
    for row in con.execute("SELECT site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
                           "item_group_seq, item, value, unit, written_by FROM item WHERE load_no = ?",
                           (res.load_no,)):
        vault[tuple(str(x) for x in row[:10])] = (row[10], row[11], row[12])
    sys_q = con.execute("SELECT COUNT(*) FROM query WHERE origin = 'system' AND load_no = ?",
                        (res.load_no,)).fetchone()[0]
    sys_q_by_rule = dict(con.execute("SELECT rule_id, COUNT(*) FROM query WHERE origin = 'system' AND load_no = ? "
                                     "GROUP BY rule_id ORDER BY rule_id", (res.load_no,)).fetchall())
    migrated_q = con.execute("SELECT COUNT(*) FROM query WHERE origin = 'migrated' AND load_no = ?",
                             (res.load_no,)).fetchone()[0]
    untouched = {
        "preexisting_item_values": con.execute("SELECT COUNT(*) FROM item WHERE load_no IS NULL").fetchone()[0],
        "subjects_total": con.execute("SELECT COUNT(*) FROM subject").fetchone()[0],
    }
    con.close()
    equal = mismatch = rule_effect = missing = 0
    seen = set()
    unit_items = {(f, it.name) for f in D.FORM_NAMES for it in D.items_of(f) if it.type == "unit"}
    for f, rows in forms.items():
        for r in rows:
            base = tuple(r[c] for c in ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                        "form_seq", "item_group", "item_group_seq"))
            for k, v in r.items():
                if not v or k in ("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                                  "item_group", "item_group_seq", *PROVENANCE_FIELDS) or k.endswith("__UNIT"):
                    continue
                key = (*base, k)
                seen.add(key)
                got = vault.get(key)
                if got is None:
                    missing += 1
                    continue
                unit_ok = (f, k) not in unit_items or got[1] == (r.get(k + "__UNIT") or got[1])
                if got[0] == v and unit_ok:
                    equal += 1
                elif got[2].startswith("rule:"):
                    rule_effect += 1
                else:
                    mismatch += 1
    only_in_v = Counter(v[2] for k, v in vault.items() if k not in seen)
    snap2 = snapshot(db)
    diff = compare(snap1, snap2)
    written = {f"{r['site']}|{r['subject']}" for r in events}
    regress = [k for k in diff["changed"] + diff["removed"] if k not in written]
    if regress:
        raise OracleError(f"casebooks not written by A_control changed: {regress[:5]}")
    return {
        "design": {"base_casebook_version": before_design["study"]["casebook_version"],
                   "final_casebook_version": after_design["study"]["casebook_version"], "applied": applied,
                   "verification": verification},
        "sites_added": added_sites,
        "snapshots": {"before": snap0["root"], "after_design": snap1["root"], "after_load": snap2["root"],
                      "casebooks_before": snap0["casebooks"], "casebooks_after": snap2["casebooks"],
                      "written": len(diff["added"]) + len(diff["changed"]), "unchanged": len(diff["unchanged"])},
        "unexplained_abv": mismatch + missing + only_in_v.get("migration", 0),
        "task_type_status": counts,
        "listings": {f"{s}:{r}": n for (s, r), n in sorted(listings.items())},
        "rule_effects": dict(sorted(res.rule_effects.items())),
        "readback": {"equal": equal, "READBACK_MISMATCH": mismatch, "RULE_EFFECT": rule_effect,
                     "DEST_REJECTED": missing, "HELD": 0, "only_in_v": sum(only_in_v.values()),
                     "system_queries": sys_q},
        "only_in_v_by_writer": dict(sorted(only_in_v.items())),
        "system_queries_by_rule": sys_q_by_rule,
        "migrated_queries": migrated_q,
        "load_no": res.load_no,
        "resident_vault_after_load": untouched,
    }


def _design_elements(cde: dict) -> set:
    out = set()
    for f in cde["forms"]:
        out.add(("form", f["name"]))
        for g in f["item_groups"]:
            for it in g["items"]:
                out.add(("item", f"{f['name']}.{g['name']}.{it['name']}"))
    for c in cde["codelists"]:
        for e in c["entries"]:
            out.add(("code", f"{c['name']}.{e['code']}"))
    for g in cde["event_groups"]:
        for e in g["events"]:
            for fn in e["forms"]:
                out.add(("placement", f"{e['name']}.{fn}"))
    return out


def _verify_design(before: dict, after: dict, changes: list[dict]) -> dict:
    """``EXACT`` when the new design holds the old one plus exactly the approved additions (docs/23 §3.6)."""
    want = set()
    for ch in changes:
        for x in ch["items"]:
            if x["review"]["decision"] != "APPROVED":
                continue
            p = x["proposal"]
            want.add(("item", f"{p['form']}.{p['item_group']}.{p['item']}"))
            if x.get("new_codelist"):
                for e in x["new_codelist"]["entries"]:
                    want.add(("code", f"{x['new_codelist']['name']}.{e['code']}"))
        for nf in ch.get("new_forms", []):
            want.add(("form", nf["form"]))
            for gname in nf["event_groups"]:
                g = next(g for g in before["event_groups"] if g["name"] == gname)
                for e in g["events"]:
                    want.add(("placement", f"{e['name']}.{nf['form']}"))
        for x in ch.get("codelist_extensions", []):
            want.add(("code", f"{x['codelist']}.{x['code']}"))
    b, a = _design_elements(before), _design_elements(after)
    added, removed = a - b, b - a
    exact = not removed and added == want
    return {"result": "EXACT" if exact else "DIFFERENT", "added": len(added), "expected_additions": len(want),
            "removed": len(removed), "unexpected": sorted(map(list, added - want))[:20],
            "missing": sorted(map(list, want - added))[:20]}


OUTCOMES = ("MAPPED", "NO_INFORMATION:EMPTY", "NO_INFORMATION:REDUNDANT", "NO_INFORMATION:TECHNICAL", "NEW_ITEM",
            "SPONSOR_DECLINED")
#: TECHNICAL = the generic_odm profile's closed list (``crucible_testdata.profiles``, docs/23 §3.5), nothing else.
#: Structural columns that are constant on every row: REDUNDANT, proven against the package's declared value.
CONSTANT_COLUMNS = {"STUDYID": ("study", "the legacy study of the package (package.json 'study'; kept in "
                                         "the archive)")}


def _outcomes(package, data, template, triage, changes, used, forms, events, pairs, sv_pair, load) -> tuple:
    """Every source column and row ends in exactly one outcome (D16, H-249, H-250); A -> B -> V lineage (H-251).

    Cells of A = every non-empty cell of every column of every dataset of the written package. A structural
    cell is consumed by the structural key (or provenance) of the B row its row produced; an item or unit
    cell by the B value its template entry produced (``used``)."""
    mapped_cols = set()
    for e in template["items"]:
        src = e["source"]
        if "columns" in src:
            mapped_cols.update((src["dataset"], c) for c in src["columns"])
        elif "column" in src:
            mapped_cols.add((src["dataset"], src["column"]))
    new_cols = {(x["source"]["dataset"], x["source"]["column"]) for ch in changes for x in ch["items"]
                if x["review"]["decision"] == "APPROVED"}
    change_of = {(x["source"]["dataset"], x["source"]["column"]): ch["change_id"] for ch in changes
                 for x in ch["items"]}
    redundant = {tuple(k.split(".")): t for k, t in triage.items() if t["triage_class"] == "REDUNDANT"}
    loaded_rows = {pr["source"]: pr["rows"] - pr["profile"]["T5"] for pr in pairs.values()}
    loaded_rows["SV"] = sv_pair["rows"]
    columns, cells = [], Counter()
    unexplained_ab = 0
    for d in package["datasets"]:
        ds = d["name"]
        rows = data[ds]
        for c in d["columns"]:
            col, role = c["xpt"], c["role"]
            non_empty = [i for i, r in enumerate(rows) if _txt(r.get(col))]
            proof = None
            if not non_empty:
                outcome = "NO_INFORMATION:EMPTY"
                proof = {"kind": "EMPTY", "rows_checked": len(rows), "counter_examples": 0}
            elif col in GENERIC_ODM_TECHNICAL:
                outcome = "NO_INFORMATION:TECHNICAL"
                proof = {"kind": "TECHNICAL", "profile": PROFILE, "profile_entry": col,
                         "text": GENERIC_ODM_TECHNICAL[col], "rows_checked": len(rows)}
            elif role == "structural" and col in CONSTANT_COLUMNS:
                key, why = CONSTANT_COLUMNS[col]
                bad = sum(1 for r in rows if _txt(r.get(col)) != package[key])
                if bad:
                    raise OracleError(f"{ds}.{col}: {bad} rows differ from the declared constant {package[key]!r}")
                outcome = "NO_INFORMATION:REDUNDANT"
                proof = {"kind": "REDUNDANT", "function": f"constant {package[key]!r} ({why})",
                         "rows_checked": len(rows), "counter_examples": 0}
            elif role == "structural":
                outcome = "MAPPED"
            elif (ds, col) in redundant:
                t = redundant[(ds, col)]
                outcome = "NO_INFORMATION:REDUNDANT"
                proof = {"kind": "REDUNDANT", "function": t["proof"], "rows_checked": t["rows_checked"],
                         "counter_examples": t["counter_examples"]}
            elif (ds, col) in new_cols:
                outcome = "NEW_ITEM"
            elif (ds, col) in mapped_cols:
                outcome = "MAPPED"
            else:
                raise OracleError(f"{ds}.{col}: no outcome (D16)")
            n_used = Counter(used.get((ds, i, col), "none") for i in non_empty)
            if role != "structural" and outcome in ("MAPPED", "NEW_ITEM"):
                # every non-empty cell consumed by a B value, a declared sentinel, or listed as T5
                unexplained_ab += n_used.get("none", 0)
            cells[outcome] += len(non_empty)
            entry = {"dataset": ds, "column": col, "role": role, "outcome": outcome, "non_empty_cells": len(non_empty)}
            if proof:
                entry["proof"] = proof
            if outcome == "NEW_ITEM":
                entry["design_change"] = change_of[(ds, col)]
            if n_used.get("sentinel"):
                entry["sentinel_null_cells"] = n_used["sentinel"]
            columns.append(entry)
    counts = Counter(c["outcome"] for c in columns)
    row_outcomes = {}
    for d in package["datasets"]:
        ds = d["name"]
        n = len(data[ds])
        row_outcomes[ds] = {"rows": n, "LOADED": loaded_rows.get(ds, 0), "NO_INFORMATION": {},
                            "SPONSOR_DECLINED": 0, "unresolved": n - loaded_rows.get(ds, 0)}
    b_values = sum(1 for rows in forms.values() for r in rows for k, v in r.items()
                   if v and k not in ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                      "form_seq", "item_group", "item_group_seq", *PROVENANCE_FIELDS))
    b_from_constants = sum(1 for r in forms.get("LB", []) if r.get("LBSRC"))
    rb = load["readback"]
    outcomes = {
        "columns": {"counts": {k: counts.get(k, 0) for k in OUTCOMES}, "total": len(columns), "list": columns},
        "rows": row_outcomes,
    }
    lineage = {
        "a_cells_total": sum(cells.values()),
        "a_cells_by_outcome": {k: cells.get(k, 0) for k in OUTCOMES},
        "b_value_cells": b_values + sum(1 for e in events if e["event_date"]),
        "b_cells_from_template_constants": b_from_constants,
        "b_event_dates": sum(1 for e in events if e["event_date"]),
        "unexplained_ab": unexplained_ab,
        "unexplained_abv": load["unexplained_abv"],
        "rule_effect_values": {"overwritten": rb["RULE_EFFECT"],
                               "derived_only_in_v": load["only_in_v_by_writer"]},
        "note": "a_cells_total counts every non-empty cell of the written package (structural columns included). "
                "unexplained_ab: non-empty item/unit cells of MAPPED or NEW_ITEM columns consumed by no B value, "
                "no declared sentinel and no T5 listing. unexplained_abv: B values not read back equal from V "
                "(differences explained by a design rule are RULE_EFFECT) plus migration values of V not in B.",
    }
    if unexplained_ab or lineage["unexplained_abv"]:
        raise OracleError(f"lineage not closed: unexplained_ab={unexplained_ab}, "
                          f"unexplained_abv={lineage['unexplained_abv']}")
    return outcomes, lineage
