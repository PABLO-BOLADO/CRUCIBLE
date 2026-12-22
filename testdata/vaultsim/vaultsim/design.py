"""Reader of CRUCIBLE's CDE-like design format (``cde.json``, ``"format": "crucible-cde-like"``).

The reader is strict like the CDE reader of docs/23 §3.1: an unknown key is an error.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path

FORMAT = "crucible-cde-like"
FORMAT_VERSION = 1
ITEM_TYPES = ("text", "integer", "float", "unit", "date", "datetime", "time", "checkbox", "codelist")

_TOP = ["format", "format_version", "study", "event_groups", "forms", "codelists", "unit_codelists", "rules"]
_STUDY = {"name", "casebook_version", "label"}
_EG = {"name", "label", "order", "repeating", "events"}
_EV = {"name", "label", "order", "has_date", "window", "forms"}
_WINDOW = {"anchor", "target_day", "minus", "plus"}
_FORM = {"name", "label", "repeating", "item_groups"}
_IG = {"name", "label", "repeating", "items"}
_ITEM = {"name", "label", "type", "length", "precision", "codelist", "unit_codelist", "allow_unknown",
         "required", "derived_by"}
_CL = {"name", "source", "entries"}
_CL_SOURCE = {"kind", "codelist_code", "release"}
_CL_ENTRY = {"code", "label", "ct_submission_value", "nci_code", "order"}
_UCL = {"name", "units", "default"}
_UNIT = {"code", "label"}
_RULE = {"id", "kind", "target", "function", "params", "message"}
_TARGET = {"form", "item_group", "item"}


class DesignError(ValueError):
    pass


def _keys(obj: dict, allowed: set, where: str, required: set | None = None) -> None:
    if not isinstance(obj, dict):
        raise DesignError(f"{where}: expected an object")
    unknown = set(obj) - allowed
    if unknown:
        raise DesignError(f"{where}: unknown key(s) {sorted(unknown)}")
    missing = (required if required is not None else allowed) - set(obj)
    if missing:
        raise DesignError(f"{where}: missing key(s) {sorted(missing)}")


@dataclass(frozen=True)
class Item:
    name: str
    label: str
    type: str
    length: int | None = None
    precision: int | None = None
    codelist: str | None = None
    unit_codelist: str | None = None
    allow_unknown: tuple = ()
    required: bool = False
    derived_by: str | None = None


@dataclass
class ItemGroup:
    name: str
    label: str
    repeating: bool
    items: list[Item]

    def item(self, name: str) -> Item | None:
        for it in self.items:
            if it.name == name:
                return it
        return None


@dataclass
class Form:
    name: str
    label: str
    repeating: bool
    item_groups: list[ItemGroup]

    def item_group(self, name: str) -> ItemGroup | None:
        for ig in self.item_groups:
            if ig.name == name:
                return ig
        return None


@dataclass
class Event:
    name: str
    label: str
    order: int
    has_date: bool
    forms: tuple
    window: dict | None


@dataclass
class EventGroup:
    name: str
    label: str
    order: int
    repeating: bool
    events: list[Event]

    def event(self, name: str) -> Event | None:
        for e in self.events:
            if e.name == name:
                return e
        return None


@dataclass
class Design:
    raw: dict
    study: str
    casebook_version: str
    event_groups: list[EventGroup]
    forms: list[Form]
    codelists: dict = field(default_factory=dict)       # name -> [codes in order]
    codelist_labels: dict = field(default_factory=dict)  # name -> {code: label}
    unit_codelists: dict = field(default_factory=dict)   # name -> {"codes": [...], "default": code|None}
    rules: list = field(default_factory=list)

    # --- lookups ---------------------------------------------------------------------
    def event_group(self, name: str) -> EventGroup | None:
        for g in self.event_groups:
            if g.name == name:
                return g
        return None

    def form(self, name: str) -> Form | None:
        for f in self.forms:
            if f.name == name:
                return f
        return None

    def item_count(self) -> int:
        return sum(len(ig.items) for f in self.forms for ig in f.item_groups)

    @classmethod
    def from_json_text(cls, text: str) -> "Design":
        return cls.from_dict(json.loads(text))

    @classmethod
    def from_file(cls, path: Path) -> "Design":
        with open(path, "r", encoding="utf-8") as fh:
            return cls.from_dict(json.load(fh))

    @classmethod
    def from_dict(cls, d: dict) -> "Design":
        _keys(d, set(_TOP), "$")
        if list(d) != _TOP:
            raise DesignError(f"$: keys must be in the order {_TOP}")
        if d["format"] != FORMAT or d["format_version"] != FORMAT_VERSION:
            raise DesignError(f"$: not a {FORMAT} v{FORMAT_VERSION} document")
        _keys(d["study"], _STUDY, "$.study")
        egs = []
        for i, g in enumerate(d["event_groups"]):
            w = f"$.event_groups[{i}]"
            _keys(g, _EG, w)
            evs = []
            for j, e in enumerate(g["events"]):
                _keys(e, _EV, f"{w}.events[{j}]")
                if e["window"] is not None:
                    _keys(e["window"], _WINDOW, f"{w}.events[{j}].window")
                evs.append(Event(e["name"], e["label"], e["order"], bool(e["has_date"]), tuple(e["forms"]),
                                 e["window"]))
            egs.append(EventGroup(g["name"], g["label"], g["order"], bool(g["repeating"]), evs))
        forms = []
        for i, f in enumerate(d["forms"]):
            w = f"$.forms[{i}]"
            _keys(f, _FORM, w)
            igs = []
            for j, g in enumerate(f["item_groups"]):
                _keys(g, _IG, f"{w}.item_groups[{j}]")
                items = []
                for k, it in enumerate(g["items"]):
                    wi = f"{w}.item_groups[{j}].items[{k}]"
                    _keys(it, _ITEM, wi, required={"name", "label", "type", "required", "derived_by"})
                    if it["type"] not in ITEM_TYPES:
                        raise DesignError(f"{wi}: unknown type {it['type']!r}")
                    items.append(Item(it["name"], it["label"], it["type"], it.get("length"), it.get("precision"),
                                      it.get("codelist"), it.get("unit_codelist"),
                                      tuple(it.get("allow_unknown", ())), bool(it["required"]), it["derived_by"]))
                igs.append(ItemGroup(g["name"], g["label"], bool(g["repeating"]), items))
            forms.append(Form(f["name"], f["label"], bool(f["repeating"]), igs))
        cls_, labels = {}, {}
        for i, c in enumerate(d["codelists"]):
            _keys(c, _CL, f"$.codelists[{i}]")
            _keys(c["source"], _CL_SOURCE, f"$.codelists[{i}].source", required={"kind"})
            for j, e in enumerate(c["entries"]):
                _keys(e, _CL_ENTRY, f"$.codelists[{i}].entries[{j}]")
            cls_[c["name"]] = [e["code"] for e in c["entries"]]
            labels[c["name"]] = {e["code"]: e["label"] for e in c["entries"]}
        ucls = {}
        for i, u in enumerate(d["unit_codelists"]):
            _keys(u, _UCL, f"$.unit_codelists[{i}]")
            for j, un in enumerate(u["units"]):
                _keys(un, _UNIT, f"$.unit_codelists[{i}].units[{j}]")
            ucls[u["name"]] = {"codes": [un["code"] for un in u["units"]], "default": u["default"]}
        for i, r in enumerate(d["rules"]):
            _keys(r, _RULE, f"$.rules[{i}]")
            _keys(r["target"], _TARGET, f"$.rules[{i}].target")
        design = cls(d, d["study"]["name"], d["study"]["casebook_version"], egs, forms, cls_, labels, ucls,
                     list(d["rules"]))
        design._check_refs()
        return design

    def _check_refs(self) -> None:
        names = {f.name for f in self.forms}
        for g in self.event_groups:
            for e in g.events:
                for fn in e.forms:
                    if fn not in names:
                        raise DesignError(f"event {e.name}: unknown form {fn}")
        for f in self.forms:
            for ig in f.item_groups:
                for it in ig.items:
                    if it.type == "codelist" and it.codelist not in self.codelists:
                        raise DesignError(f"item {it.name}: unknown codelist {it.codelist}")
                    if it.type == "unit" and it.unit_codelist not in self.unit_codelists:
                        raise DesignError(f"item {it.name}: unknown unit codelist {it.unit_codelist}")


def apply_design_change(db_path, change: dict, out_design=None) -> int:
    """Apply an approved ``crucible.design_change.v1`` to a vault (docs/25 §2.9, H-249).

    Returns the new casebook version; raises ``design_change.DesignChangeRefused`` (nothing written) on a
    removal, an alteration, a wrong base version or a malformed change. See :mod:`vaultsim.design_change`."""
    from .design_change import apply_design_change as _apply

    return _apply(db_path, change, out_design=out_design)
