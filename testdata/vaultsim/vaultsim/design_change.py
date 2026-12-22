"""``vaultsim apply-design-change``: the design sink of the test sets (docs/25 §2.9, H-249).

Reads a ``crucible.design_change.v1`` document (docs/20 §11.7) and publishes a **new casebook version** of
the vault's design (``meta.cde_json``):

- adds exactly the **approved** additions: items on existing item groups, new forms (one item group each,
  placed in the events of the listed event groups) and codelist codes (``codelist_extensions``); an item is
  added only when its review decision is ``APPROVED`` with an external sign-off role; ``REJECTED_TO_ITEM``
  and ``SPONSOR_DECLINED`` items are recorded as skipped;
- **refuses** (:class:`DesignChangeRefused`, CLI exit code 2, nothing written) a change whose schema or
  study is wrong, whose base version is not the current one, which was already applied, which names an
  unknown form, item group, event group or codelist, or which would **remove or alter** an existing event,
  form, item group, item, codelist code or unit (a name that already exists is an alteration); added items
  must have ``required = false`` and are never derived (no rules, H-249);
- records the change in table ``design_changes`` and in ``meta`` (``casebook_version``, ``cde_json``,
  ``cde_sha256``, ``design_changes``); the existing casebooks are moved to the new version without any
  stored value changing (only the version label changes, docs/23 §3.6).

This is **CRUCIBLE's own model** (fidelity matrix, docs/25 §2.10): the vendor applies a design change in its
design tool under the sponsor's change control.
"""

from __future__ import annotations

import copy
import hashlib
import json
from pathlib import Path

from . import db as vdb
from .design import ITEM_TYPES, Design, DesignError

SCHEMA_ID = "crucible.design_change.v1"
DECISIONS = ("APPROVED", "REJECTED_TO_ITEM", "SPONSOR_DECLINED")
_PROPOSAL_KEYS = {"form", "item_group", "item", "label", "type", "length", "precision", "codelist", "required",
                  "unit_codelist", "allow_unknown", "review"}

DDL = ("CREATE TABLE IF NOT EXISTS design_changes (seq INTEGER PRIMARY KEY, change_id TEXT NOT NULL UNIQUE, "
       "study TEXT NOT NULL, source_dataset TEXT, base_version TEXT NOT NULL, new_version TEXT NOT NULL, "
       "change_sha256 TEXT NOT NULL, applied_at TEXT NOT NULL, items_added TEXT NOT NULL, "
       "forms_added TEXT NOT NULL, codes_added TEXT NOT NULL, skipped TEXT NOT NULL, "
       "casebooks_moved INTEGER NOT NULL, cde_sha256 TEXT NOT NULL)")


class DesignChangeRefused(ValueError):
    """The change is refused as a whole; nothing was written (CLI exit code 2)."""


def canonical_sha256(change: dict) -> str:
    text = json.dumps(change, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _review_ok(review: dict | None, where: str) -> bool | None:
    """True = approved, False = not approved (skip), None = no review given."""
    if review is None:
        return None
    if not isinstance(review, dict):
        raise DesignChangeRefused(f"{where}: review must be an object")
    dec = review.get("decision")
    if dec not in DECISIONS:
        raise DesignChangeRefused(f"{where}: review.decision {dec!r} is not one of {DECISIONS}")
    if dec != "APPROVED":
        return False
    if not review.get("external_signoff_role"):
        raise DesignChangeRefused(f"{where}: approved without the sponsor's external sign-off "
                                  "(review.external_signoff_role)")
    return True


def _item_dict(p: dict, where: str, design_codelists: set, unit_codelists: set) -> dict:
    unknown = set(p) - _PROPOSAL_KEYS
    if unknown:
        raise DesignChangeRefused(f"{where}: unknown key(s) {sorted(unknown)}")
    for k in ("form", "item_group", "item", "label", "type"):
        if not p.get(k):
            raise DesignChangeRefused(f"{where}: missing {k}")
    t = p["type"]
    if t not in ITEM_TYPES:
        raise DesignChangeRefused(f"{where}: unknown type {t!r}")
    if p.get("required", False) is not False:
        raise DesignChangeRefused(f"{where}: an added item must have required = false (H-249)")
    d = {"name": p["item"], "label": p["label"], "type": t}
    if p.get("length") is not None:
        d["length"] = int(p["length"])
    if p.get("precision") is not None:
        d["precision"] = int(p["precision"])
    if t == "codelist":
        if not p.get("codelist") or p["codelist"] not in design_codelists:
            raise DesignChangeRefused(f"{where}: codelist {p.get('codelist')!r} is not in the design")
        d["codelist"] = p["codelist"]
    elif p.get("codelist"):
        raise DesignChangeRefused(f"{where}: codelist given for a {t} item")
    if t == "unit":
        if not p.get("unit_codelist") or p["unit_codelist"] not in unit_codelists:
            raise DesignChangeRefused(f"{where}: unit codelist {p.get('unit_codelist')!r} is not in the design")
        d["unit_codelist"] = p["unit_codelist"]
    if t in ("date", "datetime"):
        d["allow_unknown"] = list(p.get("allow_unknown") or [])
    d["required"] = False
    d["derived_by"] = None
    return d


def _new_codelist(nc: dict, where: str) -> dict:
    if not isinstance(nc, dict) or not nc.get("name") or not nc.get("entries"):
        raise DesignChangeRefused(f"{where}: new_codelist needs a name and entries")
    src = dict(nc.get("source") or {"kind": "study"})
    entries = []
    for i, e in enumerate(nc["entries"], 1):
        code = e.get("code")
        if not code:
            raise DesignChangeRefused(f"{where}: new_codelist entry {i} has no code")
        entries.append({"code": code, "label": e.get("label", e.get("decode", code)),
                        "ct_submission_value": e.get("ct_submission_value", code),
                        "nci_code": e.get("nci_code"), "order": e.get("order", i)})
    return {"name": nc["name"], "source": src, "entries": entries}


def plan_change(cde: dict, change: dict, current_version: str, applied_ids: set) -> tuple[dict, dict]:
    """Pure function: the new design document and a summary, or :class:`DesignChangeRefused`."""
    if not isinstance(change, dict) or change.get("schema") != SCHEMA_ID:
        raise DesignChangeRefused(f"not a {SCHEMA_ID} document")
    cid = change.get("change_id")
    if not cid:
        raise DesignChangeRefused("change_id missing")
    if cid in applied_ids:
        raise DesignChangeRefused(f"{cid} was already applied")
    if change.get("study") != cde["study"]["name"]:
        raise DesignChangeRefused(f"change is for study {change.get('study')!r}, vault holds {cde['study']['name']!r}")
    if str(change.get("base_casebook_version")) != str(current_version):
        raise DesignChangeRefused(f"base casebook version {change.get('base_casebook_version')!r} is not the current "
                                  f"version {current_version!r}")
    new = copy.deepcopy(cde)
    forms = {f["name"]: f for f in new["forms"]}
    codelists = {c["name"]: c for c in new["codelists"]}
    ucls = {u["name"]: u for u in new["unit_codelists"]}
    egs = {g["name"]: g for g in new["event_groups"]}
    added_items: list[str] = []
    added_forms: list[str] = []
    added_codes: list[str] = []
    skipped: list[dict] = []

    # 1. codelists first (new_codelist of items, codelist_extensions), so that items can name them
    for i, x in enumerate(change.get("items") or []):
        nc = x.get("new_codelist")
        if nc is not None and _review_ok(x.get("review"), f"items[{i}]"):
            c = _new_codelist(nc, f"items[{i}]")
            if c["name"] in codelists or c["name"] in ucls:
                raise DesignChangeRefused(f"items[{i}]: codelist {c['name']} already exists (alteration)")
            new["codelists"].append(c)
            codelists[c["name"]] = c
            added_codes.extend(f"{c['name']}.{e['code']}" for e in c["entries"])
    for i, x in enumerate(change.get("codelist_extensions") or []):
        w = f"codelist_extensions[{i}]"
        ok = _review_ok(x.get("review"), w)
        if ok is False:
            skipped.append({"codelist_extension": f"{x.get('codelist')}.{x.get('code')}",
                            "decision": x["review"]["decision"]})
            continue
        name, code = x.get("codelist"), x.get("code")
        if not code:
            raise DesignChangeRefused(f"{w}: code missing")
        if name in codelists:
            c = codelists[name]
            if any(e["code"] == code for e in c["entries"]):
                raise DesignChangeRefused(f"{w}: code {code} already in {name} (alteration)")
            c["entries"].append({"code": code, "label": x.get("decode") or code, "ct_submission_value": code,
                                 "nci_code": x.get("nci_code"),
                                 "order": max((e["order"] for e in c["entries"]), default=0) + 1})
        elif name in ucls:
            u = ucls[name]
            if any(un["code"] == code for un in u["units"]):
                raise DesignChangeRefused(f"{w}: unit {code} already in {name} (alteration)")
            u["units"].append({"code": code, "label": x.get("decode") or code})
        else:
            raise DesignChangeRefused(f"{w}: no codelist or unit codelist {name!r} in the design")
        added_codes.append(f"{name}.{code}")

    # 2. which item proposals are approved
    approved: dict[tuple, dict] = {}
    for i, x in enumerate(change.get("items") or []):
        w = f"items[{i}]"
        p = x.get("proposal")
        review = x.get("review")
        if review is None:
            raise DesignChangeRefused(f"{w}: no review (items are reviewed one by one, H-249)")
        ok = _review_ok(review, w)
        if not ok:
            skipped.append({"item": f"{(p or {}).get('form')}.{(p or {}).get('item')}",
                            "source": x.get("source"), "decision": review["decision"],
                            "destination_item": review.get("destination_item")})
            continue
        if not isinstance(p, dict):
            raise DesignChangeRefused(f"{w}: approved without a proposal")
        k = (p.get("form"), p.get("item_group"), p.get("item"))
        if k in approved:
            raise DesignChangeRefused(f"{w}: item {'.'.join(map(str, k))} proposed twice")
        approved[k] = p

    # 3. new forms
    new_form_names = set()
    for i, nf in enumerate(change.get("new_forms") or []):
        w = f"new_forms[{i}]"
        fname, igname = nf.get("form"), nf.get("item_group") or nf.get("form")
        if not fname or not nf.get("label"):
            raise DesignChangeRefused(f"{w}: form and label are required")
        if fname in forms:
            raise DesignChangeRefused(f"{w}: form {fname} already exists (alteration)")
        rep = bool(nf.get("repeating", False))
        items = []
        for j, p in enumerate(nf.get("items") or []):
            pw = f"{w}.items[{j}]"
            p = dict(p)
            p.setdefault("form", fname)
            p.setdefault("item_group", igname)
            if (p["form"], p["item_group"]) != (fname, igname):
                raise DesignChangeRefused(f"{pw}: item is not on {fname}.{igname}")
            k = (fname, igname, p.get("item"))
            own = _review_ok(p.pop("review", None), pw)
            if k in approved:
                approved.pop(k)
            elif own is not True:
                if own is False:
                    skipped.append({"item": f"{fname}.{p.get('item')}", "decision": "not approved"})
                    continue
                raise DesignChangeRefused(f"{pw}: item {fname}.{p.get('item')} has no approved review")
            items.append(_item_dict(p, pw, set(codelists), set(ucls)))
        # approved items[] entries on the new form that new_forms[].items did not list
        for k in [k for k in approved if k[0] == fname]:
            if k[1] != igname:
                raise DesignChangeRefused(f"{w}: item {k[2]} names item group {k[1]}, the new form has {igname}")
            items.append(_item_dict(approved.pop(k), f"{w}.{k[2]}", set(codelists), set(ucls)))
        if not items:
            skipped.append({"form": fname, "decision": "no approved item"})
            continue
        names = [it["name"] for it in items]
        if len(set(names)) != len(names):
            raise DesignChangeRefused(f"{w}: duplicate item names")
        form = {"name": fname, "label": nf["label"], "repeating": bool(nf.get("form_repeating", rep)),
                "item_groups": [{"name": igname, "label": nf.get("item_group_label") or nf["label"],
                                 "repeating": bool(nf.get("item_group_repeating", rep)), "items": items}]}
        groups = nf.get("event_groups") or []
        if not groups:
            raise DesignChangeRefused(f"{w}: the new form must be placed in at least one event group")
        for gname in groups:
            g = egs.get(gname)
            if g is None:
                raise DesignChangeRefused(f"{w}: no event group {gname!r} in the design")
            for e in g["events"]:
                if fname not in e["forms"]:
                    e["forms"].append(fname)
        new["forms"].append(form)
        forms[fname] = form
        new_form_names.add(fname)
        added_forms.append(fname)
        added_items.extend(f"{fname}.{igname}.{n}" for n in names)

    # 4. items on existing forms
    for k, p in approved.items():
        fname, igname, iname = k
        w = f"item {fname}.{igname}.{iname}"
        f = forms.get(fname)
        if f is None:
            raise DesignChangeRefused(f"{w}: no form {fname!r} (a new form must be in new_forms)")
        ig = next((g for g in f["item_groups"] if g["name"] == igname), None)
        if ig is None:
            raise DesignChangeRefused(f"{w}: no item group {igname!r} on form {fname}")
        if any(it["name"] == iname for g in f["item_groups"] for it in g["items"]):
            raise DesignChangeRefused(f"{w}: item already exists on form {fname} (alteration)")
        ig["items"].append(_item_dict(p, w, set(codelists), set(ucls)))
        added_items.append(f"{fname}.{igname}.{iname}")

    if not (added_items or added_forms or added_codes):
        raise DesignChangeRefused(f"{cid}: no approved addition")
    new_version = str(int(current_version) + 1)
    new["study"]["casebook_version"] = new_version
    _check_superset(cde, new)
    try:
        Design.from_dict(new)
    except DesignError as e:
        raise DesignChangeRefused(f"the changed design is not valid: {e}") from e
    summary = {"change_id": cid, "base_version": str(current_version), "new_version": new_version,
               "items_added": added_items, "forms_added": added_forms, "codes_added": added_codes,
               "skipped": skipped}
    return new, summary


def _check_superset(old: dict, new: dict) -> None:
    """Every element of the old design is in the new one, unchanged (defence in depth)."""
    nf = {f["name"]: f for f in new["forms"]}
    for f in old["forms"]:
        g = nf.get(f["name"])
        if g is None or (f["label"], f["repeating"]) != (g["label"], g["repeating"]):
            raise DesignChangeRefused(f"form {f['name']} altered")
        nig = {x["name"]: x for x in g["item_groups"]}
        for ig in f["item_groups"]:
            x = nig.get(ig["name"])
            if x is None or x["items"][:len(ig["items"])] != ig["items"]:
                raise DesignChangeRefused(f"item group {f['name']}.{ig['name']} altered")
    ncl = {c["name"]: c for c in new["codelists"]}
    for c in old["codelists"]:
        if ncl.get(c["name"], {}).get("entries", [])[:len(c["entries"])] != c["entries"]:
            raise DesignChangeRefused(f"codelist {c['name']} altered")
    nu = {u["name"]: u for u in new["unit_codelists"]}
    for u in old["unit_codelists"]:
        if nu.get(u["name"], {}).get("units", [])[:len(u["units"])] != u["units"]:
            raise DesignChangeRefused(f"unit codelist {u['name']} altered")
    neg = {g["name"]: g for g in new["event_groups"]}
    for g in old["event_groups"]:
        h = neg.get(g["name"])
        if h is None or len(h["events"]) != len(g["events"]):
            raise DesignChangeRefused(f"event group {g['name']} altered")
        for e, e2 in zip(g["events"], h["events"]):
            if {k: v for k, v in e.items() if k != "forms"} != {k: v for k, v in e2.items() if k != "forms"} \
                    or e2["forms"][:len(e["forms"])] != e["forms"]:
                raise DesignChangeRefused(f"event {e['name']} altered")
    if new["rules"] != old["rules"]:
        raise DesignChangeRefused("rules altered")


def applied_changes(con) -> list[dict]:
    if con.execute("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'design_changes'").fetchone() is None:
        return []
    return [dict(r) for r in con.execute("SELECT * FROM design_changes ORDER BY seq")]


def apply_design_change(db_path: Path, change: dict, out_design: Path | None = None,
                        design_path: Path | None = None) -> int:
    """Apply an approved ``crucible.design_change.v1`` to the vault at ``db_path`` (in place).

    Returns the new casebook version (int). Raises :class:`DesignChangeRefused` with nothing written."""
    con = vdb.connect(Path(db_path))
    try:
        cde_text = vdb.design_json(con)
        cde = json.loads(cde_text)
        if design_path is not None:
            given = json.loads(Path(design_path).read_text(encoding="utf-8"))
            if given != cde:
                raise DesignChangeRefused(f"{design_path} is not the vault's current design")
        current = vdb.meta_get(con, "casebook_version")
        done = applied_changes(con)
        new, summary = plan_change(cde, change, current, {d["change_id"] for d in done})
        new_text = json.dumps(new, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
        new_sha = hashlib.sha256(new_text.encode("utf-8")).hexdigest()
        ch_sha = canonical_sha256(change)
        t = vdb.tick(con)
        moved = con.execute("SELECT COUNT(*) FROM subject").fetchone()[0]
        con.execute(DDL)
        con.execute(
            "INSERT INTO design_changes (seq, change_id, study, source_dataset, base_version, new_version, "
            "change_sha256, applied_at, items_added, forms_added, codes_added, skipped, casebooks_moved, cde_sha256) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            (len(done) + 1, summary["change_id"], change["study"], change.get("source_dataset"),
             summary["base_version"], summary["new_version"], ch_sha, t, json.dumps(summary["items_added"]),
             json.dumps(summary["forms_added"]), json.dumps(summary["codes_added"]),
             json.dumps(summary["skipped"], sort_keys=True), moved, new_sha))
        vdb.meta_set(con, "casebook_version", summary["new_version"])
        vdb.meta_set(con, "cde_json", new_text)
        vdb.meta_set(con, "cde_sha256", new_sha)
        hist = json.loads(vdb.meta_get(con, "design_changes") or "[]")
        hist.append({"change_id": summary["change_id"], "sha256": ch_sha, "version": summary["new_version"]})
        vdb.meta_set(con, "design_changes", json.dumps(hist, sort_keys=True))
        n = con.execute("SELECT COALESCE(MAX(seq), 0) + 1 FROM vault_audit").fetchone()[0]
        con.execute("INSERT INTO vault_audit (seq, time, user, object_level, object_key, action, old, new, reason) "
                    "VALUES (?, ?, ?, 'study', ?, 'design_change', ?, ?, ?)",
                    (n, t, "design.sink", cde["study"]["name"], summary["base_version"], summary["new_version"],
                     summary["change_id"]))
        con.commit()
        if out_design is not None:
            Path(out_design).parent.mkdir(parents=True, exist_ok=True)
            Path(out_design).write_bytes(new_text.encode("utf-8"))
        return int(summary["new_version"])
    except Exception:
        con.rollback()
        raise
    finally:
        con.close()


def load_change(path: Path) -> dict:
    return json.loads(Path(path).read_text(encoding="utf-8"))
