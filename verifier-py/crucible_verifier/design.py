"""The study design (CDE-like file of docs/25 §2.8) and the neutral contract
view the transformation reads (docs/05 §1.6, docs/23 §3.2).

The reader accepts the documented subset and **refuses** a construct it does not
know, exactly like `crucible_load::cde`: an unknown key, an unknown item type, a
key that does not belong to the item's type, a reference to something that is
not in the design and a duplicate name are errors.

The view is a projection: one object per form, its fields are the items of every
item group of that form, and an item whose source column is dropped is derived
and read-only (IMPLEMENTATION_NOTES.md D-209).
"""

from __future__ import annotations

import json

__all__ = [
    "DesignError",
    "Item",
    "ItemGroup",
    "Form",
    "Event",
    "EventGroup",
    "Design",
    "ContractField",
    "ContractObject",
    "ContractView",
    "read_design_file",
    "view_of",
    "view_with_dropped",
    "item_groups_of",
]

CDE_FORMAT = "crucible-cde-like"
CDE_FORMAT_VERSION = 1


class DesignError(ValueError):
    """The design file is not a CDE-like file of the documented subset."""


def _err(path: str, what: str) -> DesignError:
    return DesignError("cde: %s: %s" % (path, what))


def _object(value, path: str) -> dict:
    if not isinstance(value, dict):
        raise _err(path, "an object was expected")
    return value


def _array(value, path: str) -> list:
    if not isinstance(value, list):
        raise _err(path, "an array was expected")
    return value


def _keys(entry: dict, allowed, path: str) -> None:
    for key in entry:
        if key not in allowed:
            raise _err(path, "an unknown key %r" % (key,))


def _required(entry: dict, key: str, path: str):
    if key not in entry:
        raise _err(path, "the key %r is missing" % (key,))
    return entry[key]


def _optional(entry: dict, key: str):
    """The value of an optional key; a JSON `null` is an absent key."""
    value = entry.get(key)
    return None if value is None else value


def _string(value, path: str) -> str:
    if not isinstance(value, str):
        raise _err(path, "a string was expected")
    return value


def _non_empty_string(value, path: str) -> str:
    text = _string(value, path)
    if not text:
        raise _err(path, "an empty string")
    return text


def _boolean(value, path: str) -> bool:
    if not isinstance(value, bool):
        raise _err(path, "a boolean was expected")
    return value


def _u32(value, path: str) -> int:
    if not isinstance(value, int) or isinstance(value, bool) or value < 0:
        raise _err(path, "an unsigned integer was expected")
    return value


def _string_list(value, path: str):
    return [_string(item, path) for item in _array(value, path)]


def _unique(seen: set, name: str, path: str, what: str) -> None:
    if name in seen:
        raise _err(path, "a duplicate %s %r" % (what, name))
    seen.add(name)


class Item:
    __slots__ = (
        "name",
        "label",
        "item_type",
        "required",
        "length",
        "precision",
        "codelist",
        "unit_codelist",
        "unknown_parts",
        "order",
        "derived_by",
    )

    def __init__(self, **fields):
        for key, value in fields.items():
            setattr(self, key, value)


class ItemGroup:
    __slots__ = ("name", "label", "repeating", "max_repeats", "order", "items")

    def __init__(self, name, label, repeating, order, items):
        self.name = name
        self.label = label
        self.repeating = repeating
        self.max_repeats = None
        self.order = order
        self.items = items


class Form:
    __slots__ = ("name", "label", "repeating", "max_repeats", "item_groups")

    def __init__(self, name, label, repeating, item_groups):
        self.name = name
        self.label = label
        self.repeating = repeating
        self.max_repeats = None
        self.item_groups = item_groups


class Event:
    __slots__ = ("name", "label", "order", "forms")

    def __init__(self, name, label, order, forms):
        self.name = name
        self.label = label
        self.order = order
        self.forms = forms


class EventGroup:
    __slots__ = ("name", "label", "repeating", "max_repeats", "order", "events")

    def __init__(self, name, label, repeating, order, events):
        self.name = name
        self.label = label
        self.repeating = repeating
        self.max_repeats = None
        self.order = order
        self.events = events


class Codelist:
    __slots__ = ("name", "codes")

    def __init__(self, name, codes):
        self.name = name
        self.codes = codes  # list of (code, label, order)


class Design:
    """The normalised design: what the transformation reads."""

    __slots__ = (
        "study",
        "casebook_version",
        "event_groups",
        "forms",
        "codelists",
        "unit_codelists",
    )

    def __init__(self, study, casebook_version, event_groups, forms, codelists, unit_codelists):
        self.study = study
        self.casebook_version = casebook_version
        self.event_groups = event_groups
        self.forms = forms
        self.codelists = codelists
        self.unit_codelists = unit_codelists

    def event_group(self, name: str):
        for group in self.event_groups:
            if group.name == name:
                return group
        return None

    def form(self, name: str):
        for form in self.forms:
            if form.name == name:
                return form
        return None

    def group_of_event(self, event: str):
        """The event group an event of the design belongs to (docs/05 §1.6.2)."""
        for group in self.event_groups:
            for candidate in group.events:
                if candidate.name == event:
                    return group.name
        return None


def _item_type(text: str, path: str) -> str:
    if text in ("text", "date", "datetime", "time", "checkbox", "codelist"):
        return text
    if text in ("integer", "float"):
        return "number"
    if text == "unit":
        return "unit_codelist"
    raise _err(path + ".type", "an unknown item type")


def _read_forms(value) -> list:
    items = _array(value, "forms")
    seen = set()
    out = []
    for index, item in enumerate(items):
        path = "forms[%d]" % index
        entry = _object(item, path)
        _keys(entry, ["name", "label", "repeating", "item_groups"], path)
        name = _non_empty_string(_required(entry, "name", path), path + ".name")
        _unique(seen, name, path, "form")
        label = _string(_required(entry, "label", path), path + ".label")
        repeating = _boolean(_required(entry, "repeating", path), path + ".repeating")
        groups = _array(_required(entry, "item_groups", path), path + ".item_groups")
        if not groups:
            raise _err(path + ".item_groups", "a form without item groups")
        group_names = set()
        item_groups = []
        for gindex, group in enumerate(groups):
            gpath = "%s.item_groups[%d]" % (path, gindex)
            gmap = _object(group, gpath)
            _keys(gmap, ["name", "label", "repeating", "items"], gpath)
            gname = _non_empty_string(_required(gmap, "name", gpath), gpath + ".name")
            _unique(group_names, gname, gpath, "item group")
            glabel = _string(_required(gmap, "label", gpath), gpath + ".label")
            grepeating = _boolean(_required(gmap, "repeating", gpath), gpath + ".repeating")
            entries = _array(_required(gmap, "items", gpath), gpath + ".items")
            item_names = set()
            read_items = []
            for iindex, raw in enumerate(entries):
                ipath = "%s.items[%d]" % (gpath, iindex)
                imap = _object(raw, ipath)
                _keys(
                    imap,
                    [
                        "name",
                        "label",
                        "type",
                        "length",
                        "precision",
                        "codelist",
                        "unit_codelist",
                        "allow_unknown",
                        "required",
                        "derived_by",
                    ],
                    ipath,
                )
                iname = _non_empty_string(_required(imap, "name", ipath), ipath + ".name")
                _unique(item_names, iname, ipath, "item")
                ilabel = _string(_required(imap, "label", ipath), ipath + ".label")
                item_type = _item_type(
                    _non_empty_string(_required(imap, "type", ipath), ipath + ".type"), ipath
                )
                required = _boolean(_required(imap, "required", ipath), ipath + ".required")
                derived_by = None
                value = _optional(imap, "derived_by")
                if value is not None:
                    derived_by = _non_empty_string(value, ipath + ".derived_by")
                length = None
                value = _optional(imap, "length")
                if value is not None:
                    length = _u32(value, ipath + ".length")
                scale = None
                value = _optional(imap, "precision")
                if value is not None:
                    scale = _u32(value, ipath + ".precision")
                codelist = None
                value = _optional(imap, "codelist")
                if value is not None:
                    codelist = _non_empty_string(value, ipath + ".codelist")
                unit_codelist = None
                value = _optional(imap, "unit_codelist")
                if value is not None:
                    unit_codelist = _non_empty_string(value, ipath + ".unit_codelist")
                unknown_parts = False
                value = _optional(imap, "allow_unknown")
                if value is not None:
                    parts = _string_list(value, ipath + ".allow_unknown")
                    for part in parts:
                        if part not in ("day", "month"):
                            raise _err(
                                ipath + ".allow_unknown", "a part other than `day` or `month`"
                            )
                    unknown_parts = bool(parts)
                numeric = item_type in ("number", "unit_codelist")
                if codelist is not None and item_type != "codelist":
                    raise _err(ipath, "`codelist` on an item that is not a codelist")
                if unit_codelist is not None and item_type != "unit_codelist":
                    raise _err(ipath, "`unit_codelist` on an item that is not a unit codelist")
                if _optional(imap, "allow_unknown") is not None and item_type != "date":
                    raise _err(ipath, "`allow_unknown` on an item that is not a date")
                if item_type == "codelist" and codelist is None:
                    raise _err(ipath, "a codelist item without `codelist`")
                if item_type == "unit_codelist" and unit_codelist is None:
                    raise _err(ipath, "a unit codelist item without `unit_codelist`")
                if item_type == "text" and length is None:
                    raise _err(ipath, "a text item without `length`")
                if numeric and length is None:
                    raise _err(ipath, "a numeric item without `length`")
                if not numeric and item_type != "text" and length is not None:
                    raise _err(ipath, "`length` on an item that has no length")
                if not numeric and scale is not None:
                    raise _err(ipath, "`precision` on an item that is not numeric")
                if numeric:
                    digits = length if length is not None else 0
                    value_scale = scale if scale is not None else 0
                    if value_scale > digits:
                        raise _err(ipath, "a scale larger than the digits")
                    out_length = None
                    precision = (digits, value_scale)
                else:
                    out_length = length
                    precision = None
                read_items.append(
                    Item(
                        name=iname,
                        label=ilabel,
                        item_type=item_type,
                        required=required,
                        length=out_length,
                        precision=precision,
                        codelist=codelist,
                        unit_codelist=unit_codelist,
                        unknown_parts=unknown_parts,
                        order=iindex + 1,
                        derived_by=derived_by,
                    )
                )
            item_groups.append(ItemGroup(gname, glabel, grepeating, gindex + 1, read_items))
        out.append(Form(name, label, repeating, item_groups))
    if not out:
        raise _err("forms", "a design without forms")
    return out


def _read_event_groups(value, form_names: set) -> list:
    items = _array(value, "event_groups")
    seen = set()
    out = []
    for index, item in enumerate(items):
        path = "event_groups[%d]" % index
        entry = _object(item, path)
        _keys(entry, ["name", "label", "order", "repeating", "events"], path)
        name = _non_empty_string(_required(entry, "name", path), path + ".name")
        _unique(seen, name, path, "event group")
        label = _string(_required(entry, "label", path), path + ".label")
        order = _u32(_required(entry, "order", path), path + ".order")
        repeating = _boolean(_required(entry, "repeating", path), path + ".repeating")
        entries = _array(_required(entry, "events", path), path + ".events")
        if not entries:
            raise _err(path + ".events", "an event group without events")
        event_names = set()
        events = []
        for eindex, event in enumerate(entries):
            epath = "%s.events[%d]" % (path, eindex)
            emap = _object(event, epath)
            _keys(emap, ["name", "label", "order", "has_date", "window", "forms"], epath)
            ename = _non_empty_string(_required(emap, "name", epath), epath + ".name")
            _unique(event_names, ename, epath, "event")
            elabel = _string(_required(emap, "label", epath), epath + ".label")
            eorder = _u32(_required(emap, "order", epath), epath + ".order")
            if _optional(emap, "has_date") is not None:
                _boolean(emap["has_date"], epath + ".has_date")
            if _optional(emap, "window") is not None:
                wmap = _object(emap["window"], epath + ".window")
                _keys(wmap, ["anchor", "target_day", "minus", "plus"], epath + ".window")
            forms = _string_list(_required(emap, "forms", epath), epath + ".forms")
            for form in forms:
                if form not in form_names:
                    raise _err(epath + ".forms", "the event names a form that is not in the design")
            events.append(Event(ename, elabel, eorder, forms))
        out.append(EventGroup(name, label, repeating, order, events))
    if not out:
        raise _err("event_groups", "a design without event groups")
    return out


def _read_codelists(value):
    if value is None:
        return []
    items = _array(value, "codelists")
    seen = set()
    out = []
    for index, item in enumerate(items):
        path = "codelists[%d]" % index
        entry = _object(item, path)
        _keys(entry, ["name", "source", "entries"], path)
        name = _non_empty_string(_required(entry, "name", path), path + ".name")
        _unique(seen, name, path, "codelist")
        if _optional(entry, "source") is not None:
            smap = _object(entry["source"], path + ".source")
            _keys(smap, ["kind", "codelist_code", "release"], path + ".source")
        entries = _array(_required(entry, "entries", path), path + ".entries")
        codes = set()
        read_entries = []
        for eindex, raw in enumerate(entries):
            epath = "%s.entries[%d]" % (path, eindex)
            emap = _object(raw, epath)
            _keys(
                emap,
                ["code", "label", "ct_submission_value", "nci_code", "order"],
                epath,
            )
            code = _non_empty_string(_required(emap, "code", epath), epath + ".code")
            _unique(codes, code, epath, "code")
            label = _string(_required(emap, "label", epath), epath + ".label")
            order = _u32(_required(emap, "order", epath), epath + ".order")
            read_entries.append((code, label, order))
        if not read_entries:
            raise _err(path + ".entries", "a codelist without codes")
        out.append(Codelist(name, read_entries))
    return out


def _read_unit_codelists(value):
    if value is None:
        return []
    items = _array(value, "unit_codelists")
    seen = set()
    out = []
    for index, item in enumerate(items):
        path = "unit_codelists[%d]" % index
        entry = _object(item, path)
        _keys(entry, ["name", "units", "default"], path)
        name = _non_empty_string(_required(entry, "name", path), path + ".name")
        _unique(seen, name, path, "unit codelist")
        units = _array(_required(entry, "units", path), path + ".units")
        codes = set()
        read_units = []
        for uindex, unit in enumerate(units):
            upath = "%s.units[%d]" % (path, uindex)
            umap = _object(unit, upath)
            _keys(umap, ["code", "label"], upath)
            code = _non_empty_string(_required(umap, "code", upath), upath + ".code")
            _unique(codes, code, upath, "unit code")
            label = _string(_required(umap, "label", upath), upath + ".label")
            read_units.append((code, label, uindex + 1))
        if not read_units:
            raise _err(path + ".units", "a unit codelist without units")
        out.append(Codelist(name, read_units))
    return out


def _read_rule_ids(value):
    ids = set()
    if value is None:
        return ids
    for item in _array(value, "rules"):
        entry = _object(item, "rules")
        if "id" in entry and isinstance(entry["id"], str):
            ids.add(entry["id"])
    return ids


def read_design(document) -> Design:
    """The normalised design of a CDE-like document."""
    if isinstance(document, (bytes, bytearray)):
        document = json.loads(document.decode("utf-8"))
    root = _object(document, "")
    _keys(
        root,
        [
            "format",
            "format_version",
            "study",
            "event_groups",
            "forms",
            "codelists",
            "unit_codelists",
            "rules",
        ],
        "",
    )
    if _non_empty_string(_required(root, "format", ""), "format") != CDE_FORMAT:
        raise _err("format", "an unsupported format tag")
    version = _required(root, "format_version", "format_version")
    if not isinstance(version, int) or version != CDE_FORMAT_VERSION:
        raise _err("format_version", "an unsupported format version")
    study = _object(_required(root, "study", "study"), "study")
    _keys(study, ["name", "casebook_version", "label"], "study")
    study_name = _non_empty_string(_required(study, "name", "study"), "study.name")
    casebook_version = _non_empty_string(
        _required(study, "casebook_version", "study"), "study.casebook_version"
    )
    forms = _read_forms(_required(root, "forms", "forms"))
    form_names = {form.name for form in forms}
    event_groups = _read_event_groups(_required(root, "event_groups", "event_groups"), form_names)
    codelists = _read_codelists(root.get("codelists"))
    unit_codelists = _read_unit_codelists(root.get("unit_codelists"))
    rule_ids = _read_rule_ids(root.get("rules"))
    codelist_names = {codelist.name for codelist in codelists}
    unit_names = {codelist.name for codelist in unit_codelists}
    for form in forms:
        for group in form.item_groups:
            for item in group.items:
                if item.codelist is not None and item.codelist not in codelist_names:
                    raise _err(
                        "forms/%s/items/%s" % (form.name, item.name),
                        "the codelist is not in the design",
                    )
                if item.unit_codelist is not None and item.unit_codelist not in unit_names:
                    raise _err(
                        "forms/%s/items/%s" % (form.name, item.name),
                        "the unit codelist is not in the design",
                    )
                if item.derived_by is not None and item.derived_by not in rule_ids:
                    raise _err(
                        "forms/%s/items/%s" % (form.name, item.name),
                        "derived_by names a rule that is not in the design",
                    )
    return Design(study_name, casebook_version, event_groups, forms, codelists, unit_codelists)


def read_design_file(path: str) -> Design:
    with open(path, "rb") as handle:
        return read_design(handle.read())


# ---------------------------------------------------------------------------
# The neutral contract view (docs/05 §1.6, docs/23 §3.2)
# ---------------------------------------------------------------------------

_FIELD_TYPES = {
    "text": "text",
    "number": "decimal",
    "date": "date",
    "datetime": "datetime",
    "time": "time",
    "codelist": "codelist",
    "unit_codelist": "unit_codelist",
    "checkbox": "boolean",
}


class ContractField:
    __slots__ = (
        "name",
        "data_type",
        "length",
        "precision",
        "required",
        "required_in_initial_state",
        "read_only",
        "derived",
        "allowed_values",
        "unit_codelist",
        "unit_field",
        "reference",
        "unique",
        "tz_semantics",
        "unknown_parts",
        "case_sensitive",
        "distinguishes_empty",
        "depends_on",
    )

    def __init__(self, **fields):
        for key, value in fields.items():
            setattr(self, key, value)

    def allowed_names(self):
        return [value[0] for value in (self.allowed_values or [])]

    def allows(self, name: str) -> bool:
        """Whether `name` is an **active** allowed value."""
        for value in self.allowed_values or []:
            if value[0] == name and value[2]:
                return True
        return False


class ContractObject:
    __slots__ = ("name", "repeating", "fields", "object_types", "assigned_type", "parent")

    def __init__(self, name, repeating, fields):
        self.name = name
        self.repeating = repeating
        self.fields = fields
        self.object_types = []
        self.assigned_type = None
        self.parent = None


class ContractView:
    __slots__ = ("objects", "load_modes", "edc", "casebook_version")

    def __init__(self, objects, casebook_version):
        self.objects = objects
        self.load_modes = {}
        self.edc = True
        self.casebook_version = casebook_version

    def object(self, name: str):
        return self.objects.get(name)

    def field(self, object_name: str, field: str):
        entry = self.objects.get(object_name)
        if entry is None:
            return None
        return entry.fields.get(field)


def view_of(design: Design) -> ContractView:
    """The contract view of a study design.

    One object per **form**; its fields are the items of every item group of
    that form, keyed by item name. The codelists and unit codelists of the
    design become the allowed values, in the order the design declares them.
    """
    codelists = {
        codelist.name: [(code, label, True) for code, label, _ in codelist.codes]
        for codelist in design.codelists
    }
    unit_codelists = {
        codelist.name: [(code, label, True) for code, label, _ in codelist.codes]
        for codelist in design.unit_codelists
    }
    objects = {}
    for form in design.forms:
        fields = {}
        for group in form.item_groups:
            for item in group.items:
                allowed_values = None
                if item.item_type == "codelist" and item.codelist in codelists:
                    allowed_values = codelists[item.codelist]
                elif item.item_type == "unit_codelist" and item.unit_codelist in unit_codelists:
                    allowed_values = unit_codelists[item.unit_codelist]
                fields[item.name] = ContractField(
                    name=item.name,
                    data_type=_FIELD_TYPES.get(item.item_type, "binary"),
                    length=item.length,
                    precision=item.precision[1] if item.precision else None,
                    required=item.required,
                    required_in_initial_state=item.required,
                    read_only=item.derived_by is not None,
                    derived=item.derived_by is not None,
                    allowed_values=allowed_values,
                    unit_codelist=item.unit_codelist,
                    unit_field=None,
                    reference=None,
                    unique=False,
                    tz_semantics=None,
                    unknown_parts=item.unknown_parts,
                    case_sensitive=True,
                    distinguishes_empty=False,
                    depends_on=[],
                )
        objects[form.name] = ContractObject(form.name, form.repeating, fields)
    return ContractView(objects, design.casebook_version)


def view_with_dropped(design: Design, dropped) -> ContractView:
    """The view with the items whose source column is dropped marked derived."""
    view = view_of(design)
    if not dropped:
        return view
    for form in design.forms:
        entry = view.objects.get(form.name)
        if entry is None:
            continue
        for group in form.item_groups:
            for item in group.items:
                if "%s.%s" % (form.name, item.name) in dropped:
                    field = entry.fields.get(item.name)
                    if field is not None:
                        field.derived = True
                        field.read_only = True
    return view


def item_groups_of(design: Design) -> dict:
    """`<form>.<item>` -> `<item group>`."""
    out = {}
    for form in design.forms:
        for group in form.item_groups:
            for item in group.items:
                out["%s.%s" % (form.name, item.name)] = group.name
    return out
