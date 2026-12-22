"""The rulepack: ordered rules (docs/13).

Phase 5 reads the **rules** (a date rule's `detect` and `parse` are what
`parse_date` needs). The sentinels, units, ranges and enum tables belong to
the operations of Phase 6 and are not read here.
"""

from __future__ import annotations

import json
import os

from .regex_dialect import Pattern

__all__ = ["Rule", "Rulepack", "RulepackError", "Sentinels", "UnitEntry", "load"]

DATE = "date"
TIMESTAMP = "timestamp"
TEXT = "text"
NUMBER = "number"

DMY = "dmy"
MDY = "mdy"
YMD = "ymd"

DAY = "day"
MONTH = "month"
YEAR = "year"


class RulepackError(ValueError):
    """The rulepack directory does not conform to docs/13."""


class Detect:
    __slots__ = ("kind", "pattern")

    def __init__(self, kind, pattern=None):
        self.kind = kind  # "regex" or "numeric"
        self.pattern = pattern


class Parse:
    __slots__ = ("kind", "order", "month_names", "unknown_tokens", "unknown_parts", "epoch", "unit", "zone")

    def __init__(self, kind, **fields):
        self.kind = kind
        for name in self.__slots__[1:]:
            setattr(self, name, fields.get(name))


class Rule:
    __slots__ = (
        "id",
        "version",
        "class_",
        "priority",
        "detect",
        "parse",
        "conflicts_with",
        "replace",
        "locale",
        "shape_total",
    )

    def __init__(self, **fields):
        for name in self.__slots__:
            setattr(self, name, fields.get(name))


class Sentinels:
    """The approved sentinel lists (docs/13 4)."""

    __slots__ = ("global_", "global_pending", "per_column")

    def __init__(self, global_=None, global_pending=None, per_column=None):
        self.global_ = list(global_ or [])
        self.global_pending = list(global_pending or [])
        self.per_column = dict(per_column or {})

    def of(self, column: str):
        """The approved sentinels of a column: its own list when it has one,
        the global list otherwise."""
        return self.per_column.get(column, self.global_)


class UnitEntry:
    """One exact unit conversion (docs/13 5.1)."""

    __slots__ = ("canonical", "from_", "analyte", "factor", "scale", "rounding")

    def __init__(self, entry):
        self.canonical = entry.get("canonical", "")
        self.from_ = entry.get("from", "")
        self.analyte = entry.get("analyte", "")
        self.factor = entry.get("factor", "1")
        self.scale = int(entry.get("scale", 0))
        self.rounding = entry.get("rounding", "HALF_EVEN")


class Rulepack:
    __slots__ = ("name", "version", "rules", "sentinels", "units", "ranges", "enums", "required",
               "subject_shapes")

    def __init__(self, name, version, rules, sentinels=None, units=None, ranges=None, enums=None,
                 required=None, subject_shapes=None):
        self.name = name
        self.version = version
        self.rules = rules
        self.sentinels = sentinels or Sentinels()
        self.units = units or []
        self.ranges = ranges or []
        self.enums = enums or {}
        self.required = list(required or [])
        self.subject_shapes = list(subject_shapes or [])

    def rule(self, rule_id: str):
        for rule in self.rules:
            if rule.id == rule_id:
                return rule
        return None

    def unit(self, from_unit: str, analyte: str):
        for entry in self.units:
            if entry.from_ == from_unit and entry.analyte == analyte:
                return entry
        return None


def _rule_from_file(path: str) -> Rule:
    import tomllib

    with open(path, "rb") as handle:
        raw = tomllib.load(handle)
    rule_id = raw.get("id")
    if not isinstance(rule_id, str):
        raise RulepackError("rulepack: a rule has no id")
    class_name = raw.get("class")
    if class_name not in (DATE, TIMESTAMP, TEXT, NUMBER):
        raise RulepackError("rulepack: rule %s: unknown class" % rule_id)
    detect_raw = raw.get("detect") or {}
    kind = detect_raw.get("kind")
    if kind == "regex":
        pattern_text = detect_raw.get("pattern")
        if not isinstance(pattern_text, str):
            raise RulepackError("rulepack: rule %s: detect.pattern is missing" % rule_id)
        try:
            detect = Detect("regex", Pattern.compile_detect(pattern_text))
        except Exception as err:  # noqa: BLE001 - the message never carries a value
            raise RulepackError("rulepack: rule %s: %s" % (rule_id, err)) from err
    elif kind in ("numeric", "sas_numeric"):
        detect = Detect("numeric")
    else:
        raise RulepackError("rulepack: rule %s: detect.kind is neither regex nor numeric" % rule_id)

    parse = None
    replace = None
    parse_raw = raw.get("parse")
    if isinstance(parse_raw, dict):
        parse_kind = parse_raw.get("kind")
        if parse_kind == "replace":
            to = parse_raw.get("to")
            if isinstance(to, str):
                replace = {"with": to, "report": parse_raw.get("report") or "each"}
        elif parse_kind == "date":
            order = parse_raw.get("order") or ""
            if order not in (DMY, MDY, YMD):
                raise RulepackError("rulepack: rule %s: parse.order is not dmy, mdy or ymd" % rule_id)
            unknown_parts = [
                part
                for part in (parse_raw.get("unknown_parts") or [])
                if part in (DAY, MONTH, YEAR)
            ]
            parse = Parse(
                "date",
                order=order,
                month_names=parse_raw.get("month_names") or parse_raw.get("month"),
                unknown_tokens=list(parse_raw.get("unknown_tokens") or []),
                unknown_parts=unknown_parts,
            )
        elif parse_kind == "sas_date":
            epoch = parse_raw.get("epoch")
            if not isinstance(epoch, str):
                raise RulepackError("rulepack: rule %s: parse.epoch is missing" % rule_id)
            parse = Parse("sas_date", epoch=epoch)
        elif parse_kind == "sas_datetime":
            epoch = parse_raw.get("epoch")
            if not isinstance(epoch, str):
                raise RulepackError("rulepack: rule %s: parse.epoch is missing" % rule_id)
            parse = Parse(
                "sas_datetime",
                epoch=epoch,
                unit=parse_raw.get("unit") or "seconds",
                zone=parse_raw.get("zone") or "site",
            )
        else:
            raise RulepackError(
                "rulepack: rule %s: parse.kind is not date, sas_date or sas_datetime" % rule_id
            )

    replace_raw = raw.get("replace")
    if isinstance(replace_raw, dict) and "with" in replace_raw:
        replace = {"with": replace_raw["with"], "report": replace_raw.get("report") or ""}

    ambiguity = raw.get("ambiguity") or {}
    return Rule(
        id=rule_id,
        version=raw.get("version", 1),
        class_=class_name,
        priority=raw.get("priority", 0),
        detect=detect,
        parse=parse,
        conflicts_with=list(ambiguity.get("conflicts_with") or []),
        replace=replace,
        locale=raw.get("locale"),
        shape_total=bool(raw.get("shape_total", False)),
    )


def load(directory: str) -> Rulepack:
    """Loads `manifest.json` and the rule files it lists."""
    manifest_path = os.path.join(directory, "manifest.json")
    with open(manifest_path, "r", encoding="utf-8") as handle:
        manifest = json.load(handle)
    rules = []
    for entry in manifest.get("rules", []):
        # The manifest writes `rules/<file>.toml` with a forward slash, which
        # an extended-length path (`\\?\`) does not accept.
        relative = entry["file"].replace("/", os.sep)
        rules.append(_rule_from_file(os.path.join(directory, relative)))
    # Order is ascending `priority`, ties broken by `id` in byte order
    # (docs/13 3.1): without it the rulepack is not deterministic.
    rules.sort(key=lambda rule: (rule.priority, rule.id.encode("utf-8")))
    sentinels = _read_sentinels(directory)
    units = [UnitEntry(entry) for entry in _read_table(directory, "units.toml", "unit")]
    ranges = _read_table(directory, "ranges.toml", "range")
    enums = _read_table(directory, "enums.toml", "table")
    required_data = _read_toml(directory, "required.toml")
    required = (required_data or {}).get("columns", [])
    shapes_data = _read_toml(directory, "subject_shapes.toml")
    subject_shapes = (shapes_data or {}).get("shapes", [])
    return Rulepack(
        manifest.get("name", ""),
        manifest.get("version", 0),
        rules,
        sentinels,
        units,
        ranges,
        enums,
        required,
        subject_shapes,
    )


def _read_toml(directory: str, name: str):
    path = os.path.join(directory, name)
    if not os.path.exists(path):
        return None
    import tomllib

    with open(path, "rb") as handle:
        return tomllib.load(handle)


def _read_table(directory: str, name: str, key: str):
    data = _read_toml(directory, name)
    if data is None:
        return []
    return data.get(key, [])


def _read_sentinels(directory: str) -> Sentinels:
    data = _read_toml(directory, "sentinels.toml")
    if data is None:
        return Sentinels()
    return Sentinels(
        (data.get("global") or {}).get("values", []),
        (data.get("global_pending") or {}).get("values", []),
        data.get("per_column") or {},
    )
