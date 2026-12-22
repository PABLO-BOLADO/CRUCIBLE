"""The seventeen operations of docs/21.

Phase 5 delivered `identity`, `cast` and `parse_date`; Phase 6 added the other
fourteen. `apply` refuses an operation it does not know explicitly instead of
guessing.
"""

from __future__ import annotations

import functools
import math

from . import tz
from .canonical import (
    NAIVE_OFFSET,
    RawValue,
    Value,
    civil_from_days,
    days_from_civil,
    nfc,
)
from .decimal import (
    HALF_EVEN,
    HALF_UP,
    DecimalError,
    decimal_text,
    fits_i128,
    fits_i32,
    fits_i64,
    float_to_decimal,
    parse_text,
    rescale,
)
from .regex_dialect import Pattern
from .text import (
    NoText,
    date_text,
    escape_json,
    is_whitespace_only,
    text_of,
    trim,
)

__all__ = [
    "Op",
    "Outcome",
    "Context",
    "Tables",
    "apply",
    "apply_first",
    "explode_elements",
    "initial_value",
    "NotInPhase5",
]

# The seventeen operations of docs/21 1. Phase 5 delivered three of them and
# Phase 6 the other fourteen; the verifier now implements all of them.
ALL_OPS = (
    "identity",
    "trim",
    "cast",
    "parse_date",
    "parse_timestamp",
    "normalize_case",
    "map_enum",
    "null_map",
    "regex_extract",
    "split",
    "concat",
    "normalize_unit",
    "to_json",
    "coalesce",
    "constant",
    "resolve_ref",
    "explode",
)

_TIME_UNIT_NANOS = {"s": 1_000_000_000, "ms": 1_000_000, "us": 1_000, "ns": 1}

_HYPHENS = (
    "\u2010",
    "\u2011",
    "\u2012",
    "\u2013",
    "\u2014",
    "\u2015",
    "\u2212",
    "\ufe58",
    "\ufe63",
    "\uff0d",
)

_EN_UPPER_3 = ("JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC")
_EN_LOWER_3 = ("jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec")
_EN_UPPER_FULL = (
    "JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE",
    "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER",
)
_EN_TITLE_FULL = (
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
)


class NotInPhase5(NotImplementedError):
    """The operation belongs to the full verifier of Phase 6."""

    def __init__(self, name: str):
        super().__init__("%s is a Phase 6 operation" % name)
        self.name = name


class Outcome:
    """What one operation produced: its values and the defects it recorded."""

    __slots__ = ("values", "defects")

    def __init__(self, values, defects):
        self.values = values
        self.defects = defects

    @staticmethod
    def one(value):
        return Outcome([value], [])

    @staticmethod
    def error(reason: str):
        return Outcome([Value("error")], [reason])

    def __eq__(self, other):
        return (
            isinstance(other, Outcome)
            and self.values == other.values
            and self.defects == other.defects
        )


class Tables:
    """The tables an operation may read, assembled by the plan."""

    __slots__ = ("enums", "parents_in_b", "v_lookup")

    def __init__(self, enums=None, parents_in_b=None, v_lookup=None):
        self.enums = enums if enums is not None else {}
        self.parents_in_b = parents_in_b if parents_in_b is not None else {}
        self.v_lookup = v_lookup if v_lookup is not None else {}


class Context:
    """Everything an operation may read besides its inputs."""

    __slots__ = ("rulepack", "tables", "source_zone", "site_zones", "row_site")

    def __init__(
        self,
        rulepack,
        tables=None,
        source_zone: str = "UTC",
        site_zones=None,
        row_site=None,
    ):
        self.rulepack = rulepack
        self.tables = tables if tables is not None else Tables()
        self.source_zone = source_zone
        # `site -> IANA zone`, for `parse_timestamp` with `zone = site` (H-258).
        self.site_zones = site_zones
        self.row_site = row_site


class Op:
    """One operation of a plan, as `schemas/ops.v1.json` writes it."""

    __slots__ = ("name", "spec")

    def __init__(self, spec):
        self.name = spec["op"]
        self.spec = spec

    @property
    def to(self):
        return self.spec.get("to")

    def param(self, name, default=None):
        return self.spec.get(name, default)

    def __repr__(self):
        return "Op(%s)" % (self.name,)


@functools.lru_cache(maxsize=256)
def _compiled(source: str) -> Pattern:
    """A pattern of `regex_extract`, compiled once per text (a Pattern is immutable)."""
    return Pattern.compile(source)


def arity(op: Op):
    """The number of inputs the operation takes: `(minimum, maximum)`."""
    if op.name == "constant":
        return 0, 0
    if op.name in ("concat", "to_json", "coalesce"):
        return 1, None
    if op.name == "normalize_unit":
        analyte = op.param("analyte")
        if isinstance(analyte, dict) and "fixed" in analyte:
            return 2, 2
        return 3, 3
    return 1, 1


SERIAL_DATE_RULES = ("excel_serial_1900", "excel_serial_1904", "sas_date_1960")
SERIAL_TIMESTAMP_RULES = ("sas_datetime_1960",)


def accepts_float(op: Op) -> bool:
    """`true` when the operation may be the first one of a `RAW_FLOAT` column
    (docs/21 0.2, H-257): a cast, or one of the serial rules."""
    if op.name == "cast":
        return op.to in ("decimal", "int")
    if op.name == "parse_date":
        rules = op.param("rules") or []
        return bool(rules) and all(rule in SERIAL_DATE_RULES for rule in rules)
    if op.name == "parse_timestamp":
        rules = op.param("rules") or []
        return bool(rules) and all(rule in SERIAL_TIMESTAMP_RULES for rule in rules)
    return False


# ---------------------------------------------------------------------------
# The implicit conversion RAW -> INTERP (docs/21 0.2)
# ---------------------------------------------------------------------------


def _time_text(nanos: int) -> str:
    seconds = nanos // 1_000_000_000
    fraction = nanos % 1_000_000_000
    hour = seconds // 3600
    minute = (seconds % 3600) // 60
    second = seconds % 60
    out = "%02d:%02d:%02d" % (hour, minute, second)
    if fraction != 0:
        out += "." + ("%09d" % fraction).rstrip("0")
    return out


def _parse_bigdec(text: str):
    negative = text.startswith("-")
    body = text[1:] if negative else text
    if "." in body:
        integer, fraction = body.split(".", 1)
    else:
        integer, fraction = body, None
    if not integer or not all("0" <= ch <= "9" for ch in integer):
        return None
    if fraction is not None:
        if not fraction or not all("0" <= ch <= "9" for ch in fraction):
            return None
    scale = len(fraction) if fraction is not None else 0
    if scale > 38:
        return None
    digits = integer + (fraction or "")
    magnitude = int(digits)
    value = -magnitude if (negative and magnitude != 0) else magnitude
    return scale, value


def initial_value(raw):
    """The initial INTERP value of a RAW cell, or `("needs_conversion",)`."""
    kind = raw[0]
    if kind == "null":
        return Value("null")
    if kind == "text":
        text = raw[1]
        if text == "":
            return Value("empty")
        if is_whitespace_only(text):
            return Value("whitespace", text)
        return Value("text", nfc(text))
    if kind == "int":
        return Value("integer", raw[1])
    if kind == "decimal":
        return Value("decimal", raw[1], raw[2])
    if kind == "bigdec":
        parsed = _parse_bigdec(raw[1])
        if parsed is None:
            return ("error", "TYPE_MISMATCH")
        return Value("decimal", parsed[0], parsed[1])
    if kind in ("float", "float_bits"):
        return ("needs_conversion",)
    if kind == "date":
        return Value("date", raw[1])
    if kind == "timestamp":
        return Value("instant", raw[1], raw[2], raw[3])
    if kind == "time":
        return Value("text", _time_text(raw[1]))
    if kind == "bool":
        return Value("boolean", raw[1])
    if kind == "bytes":
        return Value("binary", raw[1])
    if kind == "error":
        return Value("error")
    raise ValueError("unknown RAW kind %r" % (kind,))


# ---------------------------------------------------------------------------
# Application
# ---------------------------------------------------------------------------


def apply(op: Op, inputs, ctx: Context) -> Outcome:
    """Applies an operation to INTERP inputs."""
    if op.name not in ALL_OPS:
        raise NotInPhase5(op.name)
    low, high = arity(op)
    if len(inputs) < low or (high is not None and len(inputs) > high):
        return Outcome.error("PLAN_INADEQUATE")
    name = op.name
    if name == "identity":
        return Outcome.one(inputs[0])
    if name == "trim":
        return op_trim(inputs[0], op)
    if name == "cast":
        return op_cast(inputs[0], op)
    if name == "parse_date":
        return op_parse_date(inputs[0], op, ctx)
    if name == "parse_timestamp":
        return op_parse_timestamp(inputs[0], op, ctx)
    if name == "normalize_case":
        return op_normalize_case(inputs[0], op)
    if name == "map_enum":
        return op_map_enum(inputs[0], op, ctx)
    if name == "null_map":
        return op_null_map(inputs[0], op, ctx)
    if name == "regex_extract":
        return op_regex_extract(inputs[0], op)
    if name == "split":
        return op_split(inputs[0], op)
    if name == "concat":
        return op_concat(inputs, op)
    if name == "normalize_unit":
        return op_normalize_unit(inputs, op, ctx)
    if name == "to_json":
        return op_to_json(inputs, op)
    if name == "coalesce":
        return op_coalesce(inputs, op)
    if name == "constant":
        return Outcome.one(const_value(op.param("value")))
    if name == "resolve_ref":
        return op_resolve_ref(inputs[0], op, ctx)
    if name == "explode":
        # `explode` produces rows, not fields: the batch level calls
        # `explode_elements`.
        return Outcome.error("PLAN_INADEQUATE")
    raise NotInPhase5(name)


def apply_first(op: Op, raw, ctx: Context) -> Outcome:
    """Applies the **first** operation of a column to a RAW value (docs/21 0.2)."""
    if op.name not in ALL_OPS:
        raise NotInPhase5(op.name)
    initial = initial_value(raw)
    if isinstance(initial, tuple) and initial[0] == "error":
        return Outcome.error(initial[1])
    if isinstance(initial, tuple) and initial[0] == "needs_conversion":
        if not accepts_float(op):
            return Outcome.error("TYPE_MISMATCH")
        if raw[0] != "float":
            return Outcome.error("TYPE_MISMATCH")
        x = raw[1]
        if op.name == "cast" and op.to == "decimal":
            # docs/21 0.2: the first operation of a `RAW_FLOAT` column is a cast
            # "with scale and rounding".
            scale = op.param("scale")
            rounding = op.param("rounding")
            if scale is None or rounding is None:
                return Outcome.error("PLAN_INADEQUATE")
            try:
                decimal_scale, value = float_to_decimal(x, scale, rounding)
            except DecimalError as err:
                return Outcome.error(err.reason)
            return Outcome.one(Value("decimal", decimal_scale, value))
        if op.name == "cast" and op.to == "int":
            # docs/21 3 (H-257): the exact binary64 value must be integral; it
            # is never truncated and no rounding is invented for it.
            if not math.isfinite(x) or x != int(x):
                return Outcome.error("TYPE_MISMATCH")
            if abs(x) >= 9223372036854775808.0:
                return Outcome.error("OUT_OF_RANGE")
            return Outcome.one(Value("integer", int(x)))
        if op.name in ("parse_date", "parse_timestamp"):
            # A serial: the exact value of the binary64, at nanosecond
            # resolution, decides whether there is a fraction.
            try:
                decimal_scale, value = float_to_decimal(x, 9, HALF_EVEN)
            except DecimalError as err:
                return Outcome.error(err.reason)
            return apply(op, [Value("decimal", decimal_scale, value)], ctx)
        return Outcome.error("TYPE_MISMATCH")
    return apply(op, [initial], ctx)


# ---------------------------------------------------------------------------
# 3: cast (docs/21 3)
# ---------------------------------------------------------------------------


def _exact_rescale(value: int, from_scale: int, to_scale: int) -> bool:
    if to_scale >= from_scale:
        return True
    return value % (10 ** (from_scale - to_scale)) == 0


def _to_hyphen_minus(text: str) -> str:
    return "".join("-" if ch in _HYPHENS else ch for ch in text)


def _local_secs(secs: int, offset_min: int) -> int:
    if offset_min == NAIVE_OFFSET:
        return secs
    return secs + offset_min * 60


def _is_hh_mm(text: str) -> bool:
    if len(text) != 5 or text[2] != ":":
        return False
    for index in (0, 1, 3, 4):
        if not ("0" <= text[index] <= "9"):
            return False
    first, second = text[0], text[1]
    if not (first == "0" or first == "1" or (first == "2" and second <= "3")):
        return False
    return text[3] <= "5"


def _group_sep(op: Op):
    raw = op.param("group_sep")
    if raw is None:
        return None
    if raw == "none":
        return None
    if len(raw) != 1:
        raise ValueError("group_sep is `none` or exactly one character")
    return raw


def op_cast(input_value, op: Op) -> Outcome:
    """`cast` (docs/21 3)."""
    kind = input_value[0]
    # The special values are propagated (docs/21 0.1).
    if kind in ("null", "sentinel", "error"):
        return Outcome.one(input_value)
    if kind == "empty":
        return Outcome.one(Value("empty"))

    declared_rounding = op.param("rounding") is not None
    # The engine never supplies a rounding the plan did not declare
    # (docs/21 3, H-257): without one, a value that would lose digits is an
    # error.
    rounding = op.param("rounding") or HALF_EVEN
    to = op.to

    if to == "text":
        try:
            text = text_of(input_value)
        except NoText as err:
            if err.kind == "not_convertible":
                return Outcome.error("TYPE_MISMATCH")
            return Outcome.one(input_value)
        if op.param("hyphens") == "to_hyphen_minus":
            text = _to_hyphen_minus(text)
        if kind == "whitespace":
            return Outcome.one(Value("whitespace", text))
        if text == "":
            return Outcome.one(Value("empty"))
        if is_whitespace_only(text):
            return Outcome.one(Value("whitespace", text))
        return Outcome.one(Value("text", nfc(text)))

    if to == "int":
        if kind == "integer":
            return Outcome.one(input_value)
        if kind == "decimal":
            source_scale, value = input_value[1], input_value[2]
            if not _exact_rescale(value, source_scale, 0) and not declared_rounding:
                # Precision would be lost and the plan declares no rounding
                # (docs/21 3, H-257).
                return Outcome.error("OUT_OF_RANGE")
            try:
                rescaled = rescale(value, source_scale, 0, rounding)
            except DecimalError as err:
                return Outcome.error(err.reason)
            if not fits_i64(rescaled):
                return Outcome.error("OUT_OF_RANGE")
            return Outcome.one(Value("integer", rescaled))
        if kind == "boolean":
            return Outcome.one(Value("integer", 1 if input_value[1] else 0))
        if kind == "text":
            decimal_sep = op.param("decimal_sep")
            if decimal_sep is None or op.param("group_sep") is None:
                return Outcome.error("TYPE_MISMATCH")
            try:
                scale, value = parse_text(input_value[1], decimal_sep, _group_sep(op))
            except DecimalError as err:
                return Outcome.error(err.reason)
            if not _exact_rescale(value, scale, 0) and not declared_rounding:
                # No declared rounding: refused, never rounded silently
                # (docs/21 3, H-257).
                return Outcome.error("OUT_OF_RANGE")
            try:
                rescaled = rescale(value, scale, 0, rounding)
            except DecimalError as err:
                return Outcome.error(err.reason)
            if not fits_i64(rescaled):
                return Outcome.error("OUT_OF_RANGE")
            return Outcome.one(Value("integer", rescaled))
        return Outcome.error("TYPE_MISMATCH")

    if to == "decimal":
        target = op.param("scale")
        if kind == "decimal":
            source_scale, value = input_value[1], input_value[2]
            if target is None:
                return Outcome.one(Value("decimal", source_scale, value))
            if not _exact_rescale(value, source_scale, target) and not declared_rounding:
                # No declared rounding: refused, never rounded silently
                # (docs/21 3, H-257).
                return Outcome.error("OUT_OF_RANGE")
            try:
                rescaled = rescale(value, source_scale, target, rounding)
            except DecimalError as err:
                return Outcome.error(err.reason)
            return Outcome.one(Value("decimal", target, rescaled))
        if kind == "integer":
            target = target if target is not None else 0
            try:
                rescaled = rescale(input_value[1], 0, target, rounding)
            except DecimalError as err:
                return Outcome.error(err.reason)
            return Outcome.one(Value("decimal", target, rescaled))
        if kind == "text":
            decimal_sep = op.param("decimal_sep")
            if decimal_sep is None or op.param("group_sep") is None:
                return Outcome.error("TYPE_MISMATCH")
            try:
                scale, value = parse_text(input_value[1], decimal_sep, _group_sep(op))
            except DecimalError as err:
                return Outcome.error(err.reason)
            if target is None:
                return Outcome.one(Value("decimal", scale, value))
            if not _exact_rescale(value, scale, target) and not declared_rounding:
                # B_poor BP-19: `37.25` into a scale-1 item is an error, never
                # `37.3` (docs/21 3, H-257).
                return Outcome.error("OUT_OF_RANGE")
            try:
                rescaled = rescale(value, scale, target, rounding)
            except DecimalError as err:
                return Outcome.error(err.reason)
            return Outcome.one(Value("decimal", target, rescaled))
        return Outcome.error("TYPE_MISMATCH")

    if to == "bool":
        if kind == "boolean":
            return Outcome.one(input_value)
        if kind == "integer":
            if input_value[1] == 0:
                return Outcome.one(Value("boolean", False))
            if input_value[1] == 1:
                return Outcome.one(Value("boolean", True))
            return Outcome.error("TYPE_MISMATCH")
        if kind == "text":
            trues = op.param("true_values")
            falses = op.param("false_values")
            if trues is None or falses is None:
                return Outcome.error("TYPE_MISMATCH")
            text = input_value[1]
            if any(value == text for value in trues):
                return Outcome.one(Value("boolean", True))
            if any(value == text for value in falses):
                return Outcome.one(Value("boolean", False))
            return Outcome.error("TYPE_MISMATCH")
        return Outcome.error("TYPE_MISMATCH")

    if to == "instant":
        if kind != "instant":
            return Outcome.error("TYPE_MISMATCH")
        unit = op.param("time_unit")
        if unit is None:
            return Outcome.error("TYPE_MISMATCH")
        step = _TIME_UNIT_NANOS[unit]
        secs, nanos, offset_min = input_value[1], input_value[2], input_value[3]
        whole = nanos // step
        remainder = nanos % step
        rounded = whole
        if remainder * 2 > step or (
            remainder * 2 == step and (rounding == HALF_UP or whole % 2 == 1)
        ):
            rounded += 1
        total_nanos = secs * 1_000_000_000 + rounded * step
        new_secs, new_nanos = divmod(total_nanos, 1_000_000_000)
        if new_nanos >= 1_000_000_000:
            new_secs += 1
            new_nanos -= 1_000_000_000
        offset = 0 if op.param("utc") else offset_min
        year = civil_from_days(new_secs // 86_400)[0]
        if not 1 <= year <= 9999:
            return Outcome.error("OUT_OF_RANGE")
        return Outcome.one(Value("instant", new_secs, new_nanos, offset))

    if to == "date":
        if kind != "instant":
            return Outcome.error("TYPE_MISMATCH")
        secs, offset_min = input_value[1], input_value[3]
        local = _local_secs(secs, offset_min)
        days = local // 86_400
        if days < days_from_civil(1, 1, 1) or days > days_from_civil(9999, 12, 31):
            return Outcome.error("OUT_OF_RANGE")
        if not fits_i32(days):
            return Outcome.error("OUT_OF_RANGE")
        return Outcome.one(Value("date", days))

    if to == "time":
        # docs/21 3 (H-257): `format` is mandatory and the only wire form is
        # `HH:mm`.
        if op.param("format") != "HH:mm":
            return Outcome.error("PLAN_INADEQUATE")
        if kind == "instant":
            secs, nanos, offset_min = input_value[1], input_value[2], input_value[3]
            local = _local_secs(secs, offset_min)
            second_of_day = local % 86_400
            whole_seconds = second_of_day % 60
            if (whole_seconds != 0 or nanos != 0) and op.param("seconds") != "truncate":
                # Non-zero seconds or a fraction are an error unless
                # `seconds = truncate` is declared (lossy).
                return Outcome.error("OUT_OF_RANGE")
            hours = second_of_day // 3_600
            minutes = (second_of_day % 3_600) // 60
            return Outcome.one(Value("text", "%02d:%02d" % (hours, minutes)))
        if kind == "text":
            # A text that already holds the wire form of a `Time` item
            # (docs/21 2.3) is validated, not converted: `HH:mm`, 24-hour.
            if _is_hh_mm(input_value[1]):
                return Outcome.one(input_value)
            return Outcome.error("TYPE_MISMATCH")
        return Outcome.error("TYPE_MISMATCH")

    raise ValueError("unknown cast target %r" % (to,))


# ---------------------------------------------------------------------------
# 4: parse_date (docs/21 4)
# ---------------------------------------------------------------------------


class _ParsedDate:
    __slots__ = ("year", "month", "day")

    def __init__(self):
        self.year = None
        self.month = None
        self.day = None

    def is_complete(self) -> bool:
        return self.year is not None and self.month is not None and self.day is not None

    def to_value(self):
        """The INTERP date, when every part is known."""
        if not self.is_complete():
            return None
        year, month, day = self.year, self.month, self.day
        if not (1 <= year <= 9999) or not (1 <= month <= 12) or day < 1:
            return None
        days = days_from_civil(year, month, day)
        # The proleptic Gregorian calendar rejects 31/02 and 29/02/1900.
        if civil_from_days(days) != (year, month, day):
            return None
        if not fits_i32(days):
            return None
        return Value("date", days)

    def to_partial_text(self):
        """The partial-date text of docs/21 4.1: unknown parts must be
        trailing. A known part that does not exist is an error."""
        if self.year is None:
            return None
        year = self.year
        if self.month is not None and self.day is not None:
            month, day = self.month, self.day
            if not (1 <= year <= 9999) or not (1 <= month <= 12) or day < 1:
                return None
            days = days_from_civil(year, month, day)
            if civil_from_days(days) != (year, month, day):
                return None
            return "%04d-%02d-%02d" % (year, month, day)
        if self.month is not None and self.day is None:
            if not (1 <= year <= 9999) or not (1 <= self.month <= 12):
                return None
            return "%04d-%02d-UN" % (year, self.month)
        if self.month is None and self.day is None:
            if not (1 <= year <= 9999):
                return None
            return "%04d-UN-UN" % (year,)
        # An unknown month with a known day is an error.
        return None


def _parse_u32(text: str):
    """`text.parse::<u32>()`: an optional `+`, ASCII digits, no overflow."""
    if not text or not text.isascii():
        return None
    body = text[1:] if text.startswith("+") else text
    if not body or not all("0" <= ch <= "9" for ch in body):
        return None
    value = int(body)
    return value if value <= 0xFFFFFFFF else None


def _month_of(name: str, table: str):
    """The month a name stands for, by the table the rule names (docs/13 §3).

    A rule names its table by locale (`en-upper-3`, `en-lower-3`) or by the
    month **format** token of the source (`MON` is a three-letter upper-case
    month name, `Month` a capitalised full name). The seeded rulepacks write
    `en-upper-3`; C_massive's hand-written rule writes `month = "MON"`, and both
    name the same table (IMPLEMENTATION_NOTES.md D-208). An unknown table is
    `None`: the rule does not resolve and the date does not parse.
    """
    names = {
        "en-upper-3": _EN_UPPER_3,
        "MON": _EN_UPPER_3,
        "en-lower-3": _EN_LOWER_3,
        "mon": _EN_LOWER_3,
        "MONTH": _EN_UPPER_FULL,
        "Month": _EN_TITLE_FULL,
    }.get(table)
    if names is None:
        return None
    if name in names:
        return names.index(name) + 1
    return None


def _parsed_date(captures, order, month_names, unknown_tokens, unknown_parts, century_pivot):
    if len(captures) < 3:
        raise ValueError("PLAN_INADEQUATE")
    parsed = _ParsedDate()
    mapping = {
        "dmy": ("day", "month", "year"),
        "mdy": ("month", "day", "year"),
        "ymd": ("year", "month", "day"),
    }[order]
    for index, part in enumerate(mapping):
        text = captures[index] if index < len(captures) else None
        if text is None:
            raise ValueError("PLAN_INADEQUATE")
        if text in unknown_tokens and part in unknown_parts:
            continue  # the part stays unknown
        if part == "month" and month_names is not None:
            number = _month_of(text, month_names)
        else:
            number = _parse_u32(text)
        if number is None:
            raise ValueError("TYPE_MISMATCH")
        if part == "day":
            parsed.day = number
        elif part == "month":
            parsed.month = number
        else:
            if len(text) == 2:
                if century_pivot is None:
                    raise ValueError("PLAN_INADEQUATE")
                pivot = century_pivot
                two = number
                if two > 99:
                    raise ValueError("OUT_OF_RANGE")
                year = 1900 + two if two >= pivot else 2000 + two
            else:
                year = number
            parsed.year = year
    return parsed


def _serial_of(input_value):
    kind = input_value[0]
    if kind == "integer":
        return input_value[1], False
    if kind == "decimal":
        scale, value = input_value[1], input_value[2]
        if scale == 0:
            if not fits_i64(value):
                raise ValueError("OUT_OF_RANGE")
            return value, False
        divisor = 10**scale
        whole = value // divisor if value >= 0 else -((-value) // divisor)
        if not fits_i64(whole):
            raise ValueError("OUT_OF_RANGE")
        return whole, (value % divisor) != 0
    raise ValueError("TYPE_MISMATCH")


def _serial_value(kind: str, days: int, epoch_days=None):
    if kind == "epoch":
        total = epoch_days + days
    elif kind == "excel1900":
        if days < 0:
            raise ValueError("OUT_OF_RANGE")
        if days == 60:
            # The non-existent 29-02-1900.
            raise ValueError("OUT_OF_RANGE")
        base = days_from_civil(1899, 12, 31)
        total = base + days - 1 if days > 60 else base + days
    elif kind == "excel1904":
        if days < 0:
            raise ValueError("OUT_OF_RANGE")
        total = days_from_civil(1904, 1, 1) + days
    else:
        raise ValueError("PLAN_INADEQUATE")
    year = civil_from_days(total)[0]
    if not 1 <= year <= 9999:
        raise ValueError("OUT_OF_RANGE")
    if not fits_i32(total):
        raise ValueError("OUT_OF_RANGE")
    return Value("date", total)


def _detect_applies(detect, input_value) -> bool:
    if detect.kind == "numeric":
        return input_value[0] in ("integer", "decimal")
    try:
        text = text_of(input_value)
    except NoText:
        return False
    return detect.pattern.is_match(text)


def _epoch_days_of(text: str) -> int:
    parts = text.split("-")
    if len(parts) != 3 or not all(p.isdigit() for p in parts):
        raise ValueError("PLAN_INADEQUATE")
    return days_from_civil(int(parts[0]), int(parts[1]), int(parts[2]))


def _date_candidate_of_rule(rule, input_value, century_pivot):
    """What a rule of the rulepack produces for `parse_date`, when it applies."""
    parse = rule.parse
    if parse is None:
        raise ValueError("PLAN_INADEQUATE")
    if parse.kind == "date":
        if rule.detect.kind != "regex":
            return None
        try:
            text = text_of(input_value)
        except NoText:
            raise ValueError("TYPE_MISMATCH") from None
        captures = rule.detect.pattern.full_match(text)
        if captures is None:
            return None
        parsed = _parsed_date(
            captures,
            parse.order,
            parse.month_names,
            parse.unknown_tokens,
            parse.unknown_parts,
            century_pivot,
        )
        return ("calendar", parsed)
    if parse.kind == "sas_date":
        if not _detect_applies(rule.detect, input_value):
            return None
        epoch_days = _epoch_days_of(parse.epoch)
        days, fraction = _serial_of(input_value)
        return ("serial", "epoch", epoch_days, days, fraction)
    # A timestamp rule is not a date rule.
    raise ValueError("PLAN_INADEQUATE")


def _candidate_value(candidate, partial: str):
    """The INTERP value of a candidate, or a reason code."""
    if candidate[0] == "calendar":
        parsed = candidate[1]
        if partial == "error":
            if not parsed.is_complete():
                raise ValueError("TYPE_MISMATCH")
            value = parsed.to_value()
            if value is None:
                raise ValueError("OUT_OF_RANGE")
            return value
        text = parsed.to_partial_text()
        if text is None:
            raise ValueError("OUT_OF_RANGE")
        return Value("text", text)
    _, kind, epoch_days, days, fraction = candidate
    if fraction:
        raise ValueError("TYPE_MISMATCH")
    return _serial_value(kind, days, epoch_days)


def _rules_conflict(ctx: Context, a: str, b: str) -> bool:
    rule_a = ctx.rulepack.rule(a)
    rule_b = ctx.rulepack.rule(b)
    if rule_a is not None and b in rule_a.conflicts_with:
        return True
    return rule_b is not None and a in rule_b.conflicts_with


def op_parse_date(input_value, op: Op, ctx: Context) -> Outcome:
    """`parse_date` (docs/21 4)."""
    kind = input_value[0]
    if kind in ("null", "empty", "sentinel", "error"):
        return Outcome.one(input_value)
    partial = op.param("partial") or "error"
    century_pivot = op.param("century_pivot")
    rules = op.param("rules") or []

    candidates = []
    for rule_id in rules:
        rule = ctx.rulepack.rule(rule_id)
        if rule is not None:
            try:
                candidate = _date_candidate_of_rule(rule, input_value, century_pivot)
            except ValueError as err:
                return Outcome.error(str(err))
        elif rule_id in ("excel_serial_1900", "excel_serial_1904", "sas_date_1960"):
            if kind not in ("integer", "decimal"):
                candidate = None
            else:
                try:
                    days, fraction = _serial_of(input_value)
                except ValueError as err:
                    return Outcome.error(str(err))
                if rule_id == "excel_serial_1900":
                    candidate = ("serial", "excel1900", None, days, fraction)
                elif rule_id == "excel_serial_1904":
                    candidate = ("serial", "excel1904", None, days, fraction)
                else:
                    candidate = (
                        "serial",
                        "epoch",
                        days_from_civil(1960, 1, 1),
                        days,
                        fraction,
                    )
        else:
            return Outcome.error("PLAN_INADEQUATE")
        if candidate is not None:
            candidates.append((rule_id, candidate))

    if not candidates:
        return Outcome.error("TYPE_MISMATCH")
    winner_id, winner = candidates[0]
    try:
        winner_value = _candidate_value(winner, partial)
    except ValueError as err:
        return Outcome.error(str(err))
    for other_id, other in candidates[1:]:
        try:
            other_value = _candidate_value(other, partial)
        except ValueError as err:
            return Outcome.error(str(err))
        if _rules_conflict(ctx, winner_id, other_id) and other_value != winner_value:
            return Outcome.error("AMBIGUOUS_FORMAT")
    return Outcome.one(winner_value)


# ---------------------------------------------------------------------------
# 2: trim (docs/21 2)
# ---------------------------------------------------------------------------


def op_trim(input_value, op: Op) -> Outcome:
    kind = input_value[0]
    if kind == "text":
        trimmed = trim(input_value[1], op.param("side", "both"))
        if trimmed == "":
            return Outcome.one(Value("empty"))
        return Outcome.one(Value("text", nfc(trimmed)))
    if kind == "whitespace":
        return Outcome.one(Value("empty"))
    return Outcome.one(input_value)


# ---------------------------------------------------------------------------
# 5: parse_timestamp (docs/21 5)
# ---------------------------------------------------------------------------


def _parse_iso_date(text: str):
    parts = text.split("-")
    if len(parts) != 3:
        return None
    try:
        year = int(parts[0])
        month = int(parts[1])
        day = int(parts[2])
    except ValueError:
        return None
    if not all(part.isascii() and (part.isdigit() or part[0] == "-") for part in parts):
        return None
    if not 1 <= month <= 12 or day < 1:
        return None
    days = days_from_civil(year, month, day)
    if civil_from_days(days) != (year, month, day):
        return None
    return year, month, day


def _parse_iso_time(text: str):
    if "." in text:
        clock, fraction = text.split(".", 1)
    else:
        clock, fraction = text, None
    parts = clock.split(":")
    if len(parts) != 3:
        return None
    try:
        hour, minute, second = int(parts[0]), int(parts[1]), int(parts[2])
    except ValueError:
        return None
    if not all(part.isascii() and part.isdigit() for part in parts):
        return None
    if hour > 23 or minute > 59 or second > 60:
        return None
    nanos = 0
    if fraction is not None:
        if not fraction or not all("0" <= ch <= "9" for ch in fraction):
            return None
        # An instant holds nanoseconds: a finer fraction is refused, never cut.
        if fraction[9:].strip("0"):
            return None
        digits = (fraction + "0" * 9)[:9]
        nanos = int(digits)
    return hour, minute, second, nanos


def _parse_offset(text: str):
    if text.startswith("+"):
        sign, rest = 1, text[1:]
    elif text.startswith("-"):
        sign, rest = -1, text[1:]
    else:
        return None
    if ":" not in rest:
        return None
    hours_text, minutes_text = rest.split(":", 1)
    try:
        hours, minutes = int(hours_text), int(minutes_text)
    except ValueError:
        return None
    if hours > 23 or minutes > 59:
        return None
    return sign * (hours * 60 + minutes)


def _epoch_secs_of(text: str) -> int:
    for separator in ("T", " "):
        if separator in text:
            date_part, time_part = text.split(separator, 1)
            break
    else:
        raise ValueError("PLAN_INADEQUATE")
    date = _parse_iso_date(date_part)
    if date is None:
        raise ValueError("PLAN_INADEQUATE")
    parts = time_part.split(":")
    if len(parts) != 3:
        raise ValueError("PLAN_INADEQUATE")
    try:
        hour, minute, second = int(parts[0]), int(parts[1]), int(parts[2])
    except ValueError:
        raise ValueError("PLAN_INADEQUATE") from None
    if hour > 23 or minute > 59 or second > 59:
        raise ValueError("PLAN_INADEQUATE")
    return days_from_civil(date[0], date[1], date[2]) * 86_400 + hour * 3600 + minute * 60 + second


def _time_unit_of(text: str) -> str:
    if text in ("seconds", "s"):
        return "s"
    if text in ("milliseconds", "ms"):
        return "ms"
    if text in ("microseconds", "us"):
        return "us"
    if text in ("nanoseconds", "ns"):
        return "ns"
    raise ValueError("PLAN_INADEQUATE")


def _site_zone_of(ctx: Context) -> str:
    """The zone of the row's site, from the study's site table (H-258).

    A row whose site is unknown, or whose site declares no zone, has no zone:
    `ERROR` (`OUT_OF_RANGE`), never a silent fallback to the source zone.
    """
    site = ctx.row_site
    if site is None:
        raise ValueError("OUT_OF_RANGE")
    zone = ((ctx.site_zones or {}).get(site) or "").strip()
    if not zone:
        raise ValueError("OUT_OF_RANGE")
    return zone


def _resolve_zone(declared: str, op_zone, ctx: Context) -> str:
    """The zone a rule declares, resolved against the pinned database
    (docs/21 0.4.2, 5)."""
    from_site = declared == "site"
    effective = _site_zone_of(ctx) if from_site else declared
    if op_zone is not None:
        # The zone of the plan, resolved the same way: `site` in the plan is
        # the zone of the row's site too.
        of_plan = _site_zone_of(ctx) if op_zone == "site" else op_zone
        if of_plan != effective:
            # The plan and the rule declare two different zones.
            raise ValueError("PLAN_INADEQUATE")
    if tz.is_known(effective):
        return effective
    raise ValueError("OUT_OF_RANGE" if from_site else "PLAN_INADEQUATE")


def _local_to_instant(zone: str, local: int, on_gap: str, on_fold: str):
    """The instant and the offset of a local wall-clock time in a zone."""
    try:
        return tz.resolve_local(zone, local, on_gap, on_fold)
    except tz.ZoneError as err:
        if err.kind == "unknown":
            raise ValueError("PLAN_INADEQUATE") from None
        if err.kind == "before_rules":
            raise ValueError("OUT_OF_RANGE") from None
        # A time the zone does not have, or has twice, is a pattern (docs/21 5).
        raise ValueError("AMBIGUOUS_FORMAT") from None


def _sas_instant(input_value, epoch_secs: int, unit: str, zone: str, on_gap: str, on_fold: str):
    kind = input_value[0]
    if kind == "integer":
        unscaled, scale = input_value[1], 0
    elif kind == "decimal":
        unscaled, scale = input_value[2], input_value[1]
    else:
        raise ValueError("TYPE_MISMATCH")
    unit_nanos = _TIME_UNIT_NANOS[unit]
    divisor = 10**scale
    total = unscaled * unit_nanos
    if not fits_i128(total):
        raise ValueError("OUT_OF_RANGE")
    if total % divisor != 0:
        # Sub-nanosecond precision has no declared rounding: it is refused
        # (IMPLEMENTATION_NOTES.md D-71).
        raise ValueError("OUT_OF_RANGE")
    total //= divisor
    seconds, nanos = divmod(total, 1_000_000_000)
    if not fits_i64(seconds):
        raise ValueError("OUT_OF_RANGE")
    local = epoch_secs + seconds
    if not fits_i64(local):
        raise ValueError("OUT_OF_RANGE")
    # The number counts seconds of the **local** clock of the zone
    # (docs/21 5: "interpreted in `zone`").
    secs, offset_min = _local_to_instant(zone, local, on_gap, on_fold)
    year = civil_from_days(secs // 86_400)[0]
    if not 1 <= year <= 9999:
        raise ValueError("OUT_OF_RANGE")
    return Value("instant", secs, nanos, offset_min)


def _iso8601(input_value, zone: str, on_gap: str, on_fold: str):
    try:
        text = text_of(input_value)
    except NoText:
        raise ValueError("TYPE_MISMATCH") from None
    for separator in ("T", " "):
        if separator in text:
            date_part, rest = text.split(separator, 1)
            break
    else:
        raise ValueError("TYPE_MISMATCH")
    date = _parse_iso_date(date_part)
    if date is None:
        raise ValueError("TYPE_MISMATCH")
    if rest.endswith("Z"):
        time_part, offset_min = rest[:-1], 0
    else:
        position = max(rest.rfind("+"), rest.rfind("-"))
        if position >= 0:
            time_part = rest[:position]
            offset = _parse_offset(rest[position:])
            if offset is None:
                raise ValueError("TYPE_MISMATCH")
            offset_min = offset
        else:
            time_part, offset_min = rest, None
    parsed = _parse_iso_time(time_part)
    if parsed is None:
        raise ValueError("TYPE_MISMATCH")
    hour, minute, second, nanos = parsed
    if second == 60:
        # A leap second is an error (docs/21 5).
        raise ValueError("OUT_OF_RANGE")
    days = days_from_civil(date[0], date[1], date[2])
    local = days * 86_400 + hour * 3600 + minute * 60 + second
    if offset_min is None:
        secs, offset_min = _local_to_instant(zone, local, on_gap, on_fold)
    else:
        # An explicit offset is kept as it is written (docs/21 5).
        secs = local - offset_min * 60
    year = civil_from_days(secs // 86_400)[0]
    if not 1 <= year <= 9999:
        raise ValueError("OUT_OF_RANGE")
    return Value("instant", secs, nanos, offset_min)


def _instant_candidate_of_rule(rule, input_value, zone, ctx: Context):
    parse = rule.parse
    if parse is None or parse.kind != "sas_datetime":
        raise ValueError("PLAN_INADEQUATE")
    if not _detect_applies(rule.detect, input_value):
        return None
    resolved = _resolve_zone(parse.zone, zone, ctx)
    return ("sas", _epoch_secs_of(parse.epoch), _time_unit_of(parse.unit), resolved)


def _builtin_instant_candidate(rule_id: str, zone, ctx: Context):
    if rule_id == "sas_datetime_1960":
        resolved = _resolve_zone(zone if zone is not None else ctx.source_zone, None, ctx)
        return ("sas", _epoch_secs_of("1960-01-01T00:00:00"), "s", resolved)
    if rule_id == "iso8601":
        resolved = _resolve_zone(zone if zone is not None else ctx.source_zone, None, ctx)
        return ("iso", resolved)
    return None


def _instant_applies(candidate, input_value) -> bool:
    if candidate[0] == "sas":
        return input_value[0] in ("integer", "decimal")
    return input_value[0] in ("text", "whitespace")


def _instant_value(candidate, input_value, on_gap: str, on_fold: str):
    if candidate[0] == "sas":
        return _sas_instant(
            input_value, candidate[1], candidate[2], candidate[3], on_gap, on_fold
        )
    return _iso8601(input_value, candidate[1], on_gap, on_fold)


def op_parse_timestamp(input_value, op: Op, ctx: Context) -> Outcome:
    """`parse_timestamp` (docs/21 5)."""
    if input_value[0] in ("null", "empty", "sentinel", "error"):
        return Outcome.one(input_value)
    rules = op.param("rules") or []
    zone = op.param("zone")
    on_gap = op.param("on_gap", "error")
    on_fold = op.param("on_fold", "error")
    candidates = []
    for rule_id in rules:
        rule = ctx.rulepack.rule(rule_id)
        try:
            if rule is not None:
                candidate = _instant_candidate_of_rule(rule, input_value, zone, ctx)
            else:
                candidate = _builtin_instant_candidate(rule_id, zone, ctx)
                if candidate is None:
                    return Outcome.error("PLAN_INADEQUATE")
        except ValueError as err:
            return Outcome.error(str(err))
        if candidate is not None and _instant_applies(candidate, input_value):
            candidates.append((rule_id, candidate))
    if not candidates:
        return Outcome.error("TYPE_MISMATCH")
    winner_id, winner = candidates[0]
    try:
        winner_value = _instant_value(winner, input_value, on_gap, on_fold)
    except ValueError as err:
        return Outcome.error(str(err))
    for other_id, other in candidates[1:]:
        try:
            other_value = _instant_value(other, input_value, on_gap, on_fold)
        except ValueError as err:
            return Outcome.error(str(err))
        if _rules_conflict(ctx, winner_id, other_id) and other_value != winner_value:
            return Outcome.error("AMBIGUOUS_FORMAT")
    return Outcome.one(winner_value)


# ---------------------------------------------------------------------------
# 6-9: normalize_case, map_enum, null_map, regex_extract
# ---------------------------------------------------------------------------


def op_normalize_case(input_value, op: Op) -> Outcome:
    kind = input_value[0]
    if kind in ("null", "empty", "sentinel", "error"):
        return Outcome.one(input_value)
    if kind not in ("text", "whitespace"):
        return Outcome.error("TYPE_MISMATCH")
    text = input_value[1]
    mode = op.param("mode", "ascii")
    to = op.param("to")
    out = []
    for ch in text:
        if mode == "ascii":
            if to == "upper" and "a" <= ch <= "z":
                out.append(chr(ord(ch) - 32))
            elif to == "lower" and "A" <= ch <= "Z":
                out.append(chr(ord(ch) + 32))
            else:
                out.append(ch)
        else:
            converted = ch.upper() if to == "upper" else ch.lower()
            # Rust keeps the code point only when the mapping is one to one.
            out.append(converted if len(converted) == 1 else ch)
    converted = nfc("".join(out))
    if kind == "whitespace":
        return Outcome.one(Value("whitespace", converted))
    if converted == "":
        return Outcome.one(Value("empty"))
    if is_whitespace_only(converted):
        return Outcome.one(Value("whitespace", converted))
    return Outcome.one(Value("text", converted))


def op_map_enum(input_value, op: Op, ctx: Context) -> Outcome:
    if input_value[0] in ("null", "empty", "sentinel", "error"):
        return Outcome.one(input_value)
    try:
        text = nfc(text_of(input_value))
    except NoText:
        return Outcome.error("TYPE_MISMATCH")
    table = op.param("table")
    entries = ctx.tables.enums.get(table)
    found = entries.get(text) if entries is not None else None
    if found is None:
        rule_entries = ctx.rulepack.enums.get(table)
        found = rule_entries.get(text) if rule_entries is not None else None
    if found is not None:
        return Outcome.one(Value("text", nfc(found)))
    on_missing = op.param("on_missing", "error")
    if on_missing == "null":
        return Outcome.one(Value("null"))
    if on_missing == "passthrough":
        return Outcome.one(Value("text", text))
    target = op.param("target", "picklist")
    return Outcome.error(
        "CODELIST_CODE_UNKNOWN" if target == "codelist" else "PICKLIST_VALUE_ABSENT"
    )


def op_null_map(input_value, op: Op, ctx: Context) -> Outcome:
    kind = input_value[0]
    if kind in ("null", "sentinel", "error"):
        return Outcome.one(input_value)
    if kind == "empty":
        return Outcome.one(
            Value("null") if op.param("empty_as", "keep") == "null" else Value("empty")
        )
    if kind == "whitespace":
        space_as = op.param("space_as", "keep")
        if space_as == "empty":
            return Outcome.one(Value("empty"))
        if space_as == "null":
            return Outcome.one(Value("null"))
        return Outcome.one(input_value)
    # The comparison form of docs/02 A.9.
    if kind == "text":
        form = input_value[1]
    elif kind == "integer":
        form = str(input_value[1])
    elif kind == "decimal":
        form = decimal_text(input_value[1], input_value[2])
    elif kind == "date":
        form = date_text(input_value[1])
    elif kind == "boolean":
        form = "true" if input_value[1] else "false"
    else:
        return Outcome.error("TYPE_MISMATCH")
    sentinels = op.param("sentinels")
    if sentinels == "global":
        values = ctx.rulepack.sentinels.global_
    else:
        values = ctx.rulepack.sentinels.of(sentinels)
    if form in values:
        return Outcome.one(
            Value("sentinel") if op.param("to", "null") == "sentinel" else Value("null")
        )
    return Outcome.one(input_value)


def op_regex_extract(input_value, op: Op) -> Outcome:
    if input_value[0] in ("null", "empty", "sentinel", "error"):
        return Outcome.one(input_value)
    group = op.param("group", 0)
    if group == 0:
        return Outcome.error("PLAN_INADEQUATE")
    try:
        text = text_of(input_value)
    except NoText:
        return Outcome.error("TYPE_MISMATCH")
    pattern = _compiled(op.param("pattern"))
    captures = pattern.full_match(text)
    if captures is None:
        if op.param("on_no_match", "error") == "null":
            return Outcome.one(Value("null"))
        return Outcome.error("TYPE_MISMATCH")
    if group - 1 >= len(captures):
        return Outcome.error("PLAN_INADEQUATE")
    value = captures[group - 1]
    if value is None:
        # A group that did not participate is `EMPTY` (docs/21 9).
        return Outcome.one(Value("empty"))
    return Outcome.one(Value("text", nfc(value)))


# ---------------------------------------------------------------------------
# 10-14: split, concat, normalize_unit, to_json, coalesce
# ---------------------------------------------------------------------------


def _part_value(piece: str):
    return Value("empty") if piece == "" else Value("text", piece)


def _classify_text(text: str):
    if text == "":
        return Value("empty")
    if is_whitespace_only(text):
        return Value("whitespace", text)
    return Value("text", nfc(text))


def op_split(input_value, op: Op) -> Outcome:
    separator = op.param("separator", "")
    count = int(op.param("parts", 0))
    if separator == "" or count == 0:
        return Outcome.error("PLAN_INADEQUATE")
    kind = input_value[0]
    if kind == "null":
        return Outcome([Value("null")] * count, [])
    if kind == "sentinel":
        return Outcome([Value("sentinel")] * count, [])
    if kind == "error":
        return Outcome([Value("error")] * count, ["TYPE_MISMATCH"])
    if kind == "empty":
        # One `EMPTY` part, and `on_fewer` applies.
        if op.param("on_fewer", "error") == "error":
            return Outcome([Value("error")] * count, ["TYPE_MISMATCH"])
        values = [Value("empty")]
        values.extend([Value("null")] * (count - 1))
        return Outcome(values, [])
    try:
        text = text_of(input_value)
    except NoText:
        return Outcome([Value("error")] * count, ["TYPE_MISMATCH"])
    pieces = text.split(separator)
    if len(pieces) < count:
        if op.param("on_fewer", "error") == "error":
            return Outcome([Value("error")] * count, ["TYPE_MISMATCH"])
        values = [_part_value(piece) for piece in pieces]
        values.extend([Value("null")] * (count - len(values)))
        return Outcome(values, [])
    if len(pieces) > count:
        if op.param("on_more", "error") == "error":
            return Outcome([Value("error")] * count, ["TYPE_MISMATCH"])
        values = [_part_value(piece) for piece in pieces[: count - 1]]
        values.append(_part_value(separator.join(pieces[count - 1 :])))
        return Outcome(values, [])
    return Outcome([_part_value(piece) for piece in pieces], [])


def op_concat(inputs, op: Op) -> Outcome:
    separator = op.param("separator", "")
    policy = op.param("null_policy")
    if any(value[0] == "error" for value in inputs):
        return Outcome.error("TYPE_MISMATCH")
    if policy == "propagate" and any(value[0] in ("null", "sentinel") for value in inputs):
        return Outcome.one(Value("null"))
    pieces = []
    for value in inputs:
        kind = value[0]
        if kind in ("null", "sentinel"):
            if policy in ("skip", "propagate"):
                continue
            pieces.append("")
        elif kind == "empty":
            pieces.append("")
        else:
            try:
                pieces.append(text_of(value))
            except NoText:
                return Outcome.error("TYPE_MISMATCH")
    if policy == "skip" and not pieces:
        return Outcome.one(Value("null"))
    return Outcome.one(_classify_text(separator.join(pieces)))


def op_normalize_unit(inputs, op: Op, ctx: Context) -> Outcome:
    value, unit = inputs[0], inputs[1]
    if value[0] in ("null", "sentinel", "error"):
        return Outcome.one(value)
    unit_kind = unit[0]
    if unit_kind == "text":
        unit_text = unit[1]
    elif unit_kind in ("null", "empty", "whitespace"):
        # A missing unit is an error and forms a pattern (docs/21 12).
        return Outcome.error("AMBIGUOUS_FORMAT")
    elif unit_kind in ("sentinel", "error"):
        return Outcome.error("TYPE_MISMATCH")
    else:
        try:
            unit_text = text_of(unit)
        except NoText:
            return Outcome.error("TYPE_MISMATCH")
    analyte = op.param("analyte")
    # `when_unit` names the **only** unit that is converted: a row in another
    # unit is already canonical and is written unchanged (D-207). The engine
    # checks it before the analyte and the type of the value, so a row that is
    # not converted never raises for its analyte or its value.
    when_unit = op.param("when_unit")
    if when_unit is not None and unit_text != when_unit:
        return Outcome.one(value)
    if isinstance(analyte, dict) and "fixed" in analyte:
        analyte_name = analyte["fixed"]
    else:
        third = inputs[2]
        if third[0] != "text":
            return Outcome.error("AMBIGUOUS_FORMAT")
        analyte_name = third[1]
    if value[0] == "integer":
        value_scale, value_unscaled = 0, value[1]
    elif value[0] == "decimal":
        value_scale, value_unscaled = value[1], value[2]
    else:
        return Outcome.error("TYPE_MISMATCH")
    # The factor is an exact decimal text, never a float. It comes from the
    # operation when the template carries it (`factor`, D-207), else from the
    # `units.toml` entry of `from` or of the unit itself.
    factor_text = op.param("factor")
    if factor_text is None:
        lookup = op.param("from") or unit_text
        entry = ctx.rulepack.unit(lookup, analyte_name)
        if entry is None:
            return Outcome.error("AMBIGUOUS_FORMAT")
        factor_text = entry.factor
    # The factor is an exact decimal text, never a float.
    try:
        factor_scale, factor_unscaled = parse_text(factor_text, ".", None)
    except DecimalError as err:
        return Outcome.error(err.reason)
    product_scale = value_scale + factor_scale
    magnitude = abs(value_unscaled) * abs(factor_unscaled)
    scale = int(op.param("scale", 0))
    rounding = op.param("rounding", HALF_EVEN)
    if scale >= product_scale:
        out = magnitude * 10 ** (scale - product_scale)
    else:
        divisor = 10 ** (product_scale - scale)
        quotient, remainder = divmod(magnitude, divisor)
        twice = remainder * 2
        if twice > divisor:
            out = quotient + 1
        elif twice == divisor:
            out = quotient + 1 if (rounding == HALF_UP or quotient % 2 == 1) else quotient
        else:
            out = quotient
    if out >= 10**38 or not fits_i128(out):
        return Outcome.error("LENGTH_EXCEEDED")
    negative = (value_unscaled < 0) != (factor_unscaled < 0)
    signed = -out if (negative and out != 0) else out
    return Outcome.one(Value("decimal", scale, signed))


def op_to_json(inputs, op: Op) -> Outcome:
    keys = op.param("keys") or []
    policy = op.param("null_policy", "omit")
    if len(keys) != len(inputs):
        return Outcome.error("PLAN_INADEQUATE")
    if any(value[0] == "error" for value in inputs):
        return Outcome.error("TYPE_MISMATCH")
    # JCS: the keys are sorted by their UTF-8 bytes.
    pairs = {}
    for key, value in zip(keys, inputs):
        if not key.isascii() or key == "":
            return Outcome.error("PLAN_INADEQUATE")
        kind = value[0]
        if kind in ("null", "sentinel"):
            if policy == "omit":
                continue
            pairs[key] = "null"
        elif kind == "empty":
            pairs[key] = '""'
        elif kind == "boolean":
            pairs[key] = "true" if value[1] else "false"
        elif kind in ("text", "whitespace"):
            pairs[key] = '"%s"' % escape_json(value[1])
        elif kind in ("integer", "decimal", "date", "instant"):
            # Numbers as canonical strings, dates in ISO 8601.
            try:
                pairs[key] = '"%s"' % escape_json(text_of(value))
            except NoText:
                return Outcome.error("TYPE_MISMATCH")
        elif kind == "list":
            try:
                pairs[key] = text_of(value)
            except NoText:
                return Outcome.error("TYPE_MISMATCH")
        else:
            return Outcome.error("TYPE_MISMATCH")
    body = ",".join(
        '"%s":%s' % (escape_json(key), pairs[key])
        for key in sorted(pairs, key=lambda k: k.encode("utf-8"))
    )
    return Outcome.one(_classify_text("{%s}" % body))


def op_coalesce(inputs, op: Op) -> Outcome:
    skip = op.param("skip")
    if skip is None:
        skip = {"null", "sentinel"}
    else:
        skip = set(skip)
    for value in inputs:
        kind = value[0]
        # An error is never skipped to find a value (docs/21 14).
        if kind == "error":
            return Outcome.error("TYPE_MISMATCH")
        if kind == "null" and "null" in skip:
            continue
        if kind == "sentinel" and "sentinel" in skip:
            continue
        if kind == "empty" and "empty" in skip:
            continue
        if kind == "whitespace" and "space" in skip:
            continue
        return Outcome.one(value)
    return Outcome.one(Value("null"))


# ---------------------------------------------------------------------------
# 15: constant (docs/21 15)
# ---------------------------------------------------------------------------


def const_value(spec):
    """The INTERP value of a `constant` (docs/21 15)."""
    kind = spec["kind"]
    if kind == "text":
        text = spec["v"]
        if text == "":
            return Value("empty")
        if is_whitespace_only(text):
            return Value("whitespace", text)
        return Value("text", nfc(text))
    if kind == "integer":
        return Value("integer", int(spec["v"]))
    if kind == "decimal":
        return Value("decimal", int(spec["scale"]), int(spec["v"]))
    if kind == "boolean":
        return Value("boolean", bool(spec["v"]))
    if kind == "date":
        return Value("date", int(spec["v"]))
    raise ValueError("unknown constant kind %r" % (kind,))


# ---------------------------------------------------------------------------
# 16: resolve_ref (docs/21 16)
# ---------------------------------------------------------------------------


def _comparison_form(value):
    kind = value[0]
    if kind == "text":
        return value[1]
    if kind == "integer":
        return str(value[1])
    if kind == "decimal":
        return decimal_text(value[1], value[2])
    if kind == "date":
        return date_text(value[1])
    if kind == "boolean":
        return "true" if value[1] else "false"
    if kind == "empty":
        return ""
    return None


def op_resolve_ref(input_value, op: Op, ctx: Context) -> Outcome:
    kind = input_value[0]
    if kind == "error":
        return Outcome.one(Value("error"))
    if kind == "null":
        if op.param("required", False):
            return Outcome.error("REQUIRED_MISSING")
        return Outcome.one(Value("null"))
    if kind == "sentinel":
        return Outcome.one(Value("sentinel"))
    # The prior operations on the FK make the forms equal (docs/21 16).
    key = input_value
    for spec in op.param("key_ops") or []:
        outcome = apply(Op(spec), [key], ctx)
        if len(outcome.values) != 1:
            return Outcome.error("PLAN_INADEQUATE")
        key = outcome.values[0]
        if key[0] == "error":
            return Outcome.error("TYPE_MISMATCH")
    form = _comparison_form(key)
    if form is None:
        return Outcome.error("TYPE_MISMATCH")
    parent_object = op.param("parent_object", "")
    match_field = op.param("match_field")
    lookup_field = match_field or ""
    in_b = form in ctx.tables.parents_in_b.get(parent_object, set())

    def in_v():
        if match_field is None:
            return None
        entries = ctx.tables.v_lookup.get((parent_object, match_field))
        if entries is None:
            return None
        return entries.get(form)

    match_kind = op.param("match")
    found = False
    if match_kind == "in_b":
        found = in_b
    elif match_kind == "in_v":
        count = in_v()
        if count == 1:
            found = True
        elif count is not None:
            return Outcome.error("KEY_CONFLICT")
    else:  # b_then_v
        if in_b:
            found = True
        else:
            count = in_v()
            if count == 1:
                found = True
            elif count is not None:
                return Outcome.error("KEY_CONFLICT")
    if not found:
        return Outcome.error("ORPHAN_REFERENCE")
    return Outcome.one(Value("reference", parent_object, lookup_field, key))


# ---------------------------------------------------------------------------
# 17: explode (docs/21 17)
# ---------------------------------------------------------------------------


def split_elements(text: str, separator: str):
    return [_part_value(part) for part in text.split(separator)]


def explode_elements(op: Op, input_value):
    """The elements `explode` produces for one value (docs/21 17)."""
    separator = op.param("separator", "")
    if separator == "":
        return [Value("error")], "PLAN_INADEQUATE"
    policy = op.param("on_empty", "one_null_row")
    kind = input_value[0]
    if kind in ("null", "empty"):
        elements = [Value("null")] if policy == "one_null_row" else []
    elif kind == "sentinel":
        elements = [Value("sentinel")]
    elif kind == "error":
        return [Value("error")], None
    elif kind in ("text", "whitespace"):
        elements = split_elements(input_value[1], separator)
    else:
        elements = [input_value]
    if op.param("dedupe", False):
        seen = set()
        kept = []
        for value in elements:
            if value[0] == "text":
                if value[1] in seen:
                    continue
                seen.add(value[1])
            kept.append(value)
        elements = kept
    return elements, None
