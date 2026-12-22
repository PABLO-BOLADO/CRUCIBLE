"""The primitives the independent transformation is built from: the chain
runner, the wire format, the structural key, the sort values and the digests.

Everything here mirrors what `crucible_pipeline::gate3::transform` and
`crucible_pipeline::transform::ops` define, from the specification (docs/21
§0.2, §0.6, docs/23 §4.1) and against the pinned vectors. No Rust code is
called: the operations are `crucible_verifier.ops`, the digests are
`crucible_verifier.blake3` and the canonical form is `crucible_verifier.jcs`.
"""

from __future__ import annotations

import math
import struct

from . import blake3
from .canonical import Value, civil_from_days, cmp_form, composite_key, days_from_civil, raw_encode
from .decimal import DecimalError, decimal_text, parse_text
from .hashes import b3
from .jcs import jcs
from .ops import Context, Op, apply, apply_first, arity, accepts_float, initial_value
from .text import date_text

__all__ = [
    "Defect",
    "HYPHENS",
    "NULL_SORT",
    "PlainHasher",
    "SortValue",
    "as_entered_text",
    "b_row_digest",
    "component_value",
    "group_of_event",
    "group_repeats_of",
    "hex_bytes",
    "instant_wire_text",
    "is_canonical_number",
    "item_target_of",
    "legacy_identity_of_pair",
    "ops_with_date_rule",
    "parse_decimal",
    "raw_digest_of",
    "raw_text",
    "row_site_of",
    "run_chain_outputs",
    "run_mapping",
    "rust_float_str",
    "sort_value_of",
    "sort_value_of_float",
    "structural_components",
    "structural_ordinal",
    "violates_contract",
    "wire_encode",
]

# The reason codes the transformation records (docs/03 §5).
PLAN_INADEQUATE = "PLAN_INADEQUATE"
TYPE_MISMATCH = "TYPE_MISMATCH"
HIERARCHY_INCOMPLETE = "HIERARCHY_INCOMPLETE"
CODELIST_CODE_UNKNOWN = "CODELIST_CODE_UNKNOWN"
LENGTH_EXCEEDED = "LENGTH_EXCEEDED"
REQUIRED_MISSING = "REQUIRED_MISSING"
ENCODING_INVALID = "ENCODING_INVALID"
DUPLICATE_ROW = "DUPLICATE_ROW"
OUT_OF_RANGE = "OUT_OF_RANGE"
PRECONDITION_FAILED = "PRECONDITION_FAILED"
KEY_CONFLICT = "KEY_CONFLICT"
ORPHAN_REFERENCE = "ORPHAN_REFERENCE"

# The Unicode hyphens the wire format of an item never carries (docs/23 §4.1).
HYPHENS = frozenset(
    "\u2010\u2011\u2012\u2013\u2014\u2015\u2212\ufe58\ufe63\uff0d"
)

NAIVE_OFFSET = 0x7FFF


class Defect:
    """One defect of a row: a column, a target, a reason code."""

    __slots__ = ("column", "target", "reason")

    def __init__(self, column: str, target: str, reason: str):
        self.column = column
        self.target = target
        self.reason = reason

    def as_json(self) -> dict:
        return {"column": self.column, "target": self.target, "reason": self.reason}

    def __eq__(self, other):
        return (
            isinstance(other, Defect)
            and self.column == other.column
            and self.target == other.target
            and self.reason == other.reason
        )

    def __repr__(self):
        return "Defect(%r, %r, %r)" % (self.column, self.target, self.reason)


class PlainHasher:
    """Plain BLAKE3, streamed (docs/20 §1.2.1)."""

    __slots__ = ("_hasher",)

    def __init__(self):
        self._hasher = blake3.Hasher.new()

    def update(self, data: bytes) -> None:
        self._hasher.update(data)

    def finish(self) -> bytes:
        return self._hasher.finalize()

    def to_b3(self) -> str:
        return b3(self.finish())


def hex_bytes(data: bytes) -> str:
    """The lowercase hexadecimal form of a byte string."""
    return data.hex()


def rust_float_str(value: float) -> str:
    """The text Rust's `f64::to_string` writes: the shortest decimal that
    round-trips, in positional form."""
    if math.isnan(value):
        return "NaN"
    if math.isinf(value):
        return "inf" if value > 0 else "-inf"
    import decimal

    text = format(decimal.Decimal(repr(value)), "f")
    return text


def raw_text(cell) -> str:
    """The text of a RAW cell, for a legacy identity and for a filter."""
    kind = cell[0]
    if kind == "null":
        return ""
    if kind == "text":
        return cell[1]
    if kind == "int":
        return str(cell[1])
    if kind == "float":
        value = cell[1]
        if math.isfinite(value) and value == int(value) and abs(value) < 9223372036854775808.0:
            return str(int(value))
        return rust_float_str(value)
    if kind == "bool":
        return "true" if cell[1] else "false"
    try:
        return cmp_form(cell) or ""
    except Exception:  # noqa: BLE001 - a cell that has no comparison form has no text
        return ""


# ---------------------------------------------------------------------------
# The chain (docs/21 §0.2, docs/04 §2.11)
# ---------------------------------------------------------------------------


def _is_marker(initial) -> bool:
    """`true` when `initial_value` answered a marker, not an INTERP value."""
    return initial[0] == "needs_conversion" or (
        initial[0] == "error" and len(initial) == 2
    )


def run_chain_outputs(ops, raws, ctx: Context):
    """Runs a chain over the ordered source values of a mapping and returns
    **every** output it leaves: one, or the N parts of a `split`."""
    if not ops:
        if not raws:
            return [Value("error")], [PLAN_INADEQUATE]
        initial = initial_value(raws[0])
        if _is_marker(initial):
            if initial[0] == "needs_conversion":
                return [Value("error")], [TYPE_MISMATCH]
            return [Value("error")], [initial[1]]
        return [initial], []

    # The queue: an INTERP value, or a RAW value that still needs conversion.
    queue = [("raw", raw) for raw in raws]
    reasons = []
    for op in ops:
        low, high = arity(op)
        if not queue:
            reasons.append(PLAN_INADEQUATE)
            return [Value("error")], reasons
        take = 0 if high == 0 else min(len(queue), high if high is not None else len(queue))
        if take < low:
            reasons.append(PLAN_INADEQUATE)
            return [Value("error")], reasons
        taken = queue[:take]
        del queue[:take]
        values = []
        float_raw = None
        for kind, entry in taken:
            if kind == "value":
                values.append(entry)
                continue
            initial = initial_value(entry)
            if _is_marker(initial):
                if initial[0] == "needs_conversion":
                    if float_raw is None and accepts_float(op):
                        float_raw = entry
                    else:
                        reasons.append(TYPE_MISMATCH)
                        values.append(Value("error"))
                else:
                    reasons.append(initial[1])
                    values.append(Value("error"))
            else:
                values.append(initial)
        if float_raw is not None and not values:
            outcome = apply_first(op, float_raw, ctx)
        else:
            outcome = apply(op, values, ctx)
        reasons.extend(outcome.defects)
        produced = outcome.values
        if not produced:
            reasons.append(PLAN_INADEQUATE)
            return [Value("error")], reasons
        for index, value in enumerate(produced):
            queue.insert(index, ("value", value))

    out = [entry for kind, entry in queue if kind == "value"]
    if not out:
        out.append(Value("error"))
    return out, reasons


def run_mapping(ops, inputs, ctx: Context):
    """Runs a chain over the ordered source values of a mapping.

    A mapping with **no** source column is a `constant` (docs/21 §15): its
    chain takes no input, so the operations are applied to an empty input list
    instead of the queue runner, which requires at least one value.
    """
    if inputs:
        return run_chain_outputs(ops, inputs, ctx)
    value = Value("error")
    reasons = []
    for op in ops:
        low, _high = arity(op)
        op_inputs = [] if low == 0 else [value]
        outcome = apply(op, op_inputs, ctx)
        reasons.extend(outcome.defects)
        if not outcome.values:
            reasons.append(PLAN_INADEQUATE)
            return [Value("error")], reasons
        value = outcome.values[0]
    if not ops:
        return [Value("error")], [PLAN_INADEQUATE]
    return [value], reasons


def ops_with_date_rule(ops, rule):
    """The operations of a column with the rule of a date policy in force:
    every `parse_date` of the chain reads the date in the order the policy
    declares (docs/07 §9)."""
    if rule is None:
        return list(ops)
    out = []
    for op in ops:
        if op.name == "parse_date":
            spec = dict(op.spec)
            spec["rules"] = [rule]
            out.append(Op(spec))
        else:
            out.append(op)
    return out


# ---------------------------------------------------------------------------
# The wire format (docs/23 §4.1)
# ---------------------------------------------------------------------------


def instant_wire_text(secs: int, nanos: int) -> str:
    """`yyyy-MM-ddTHH:mm:ss[.fraction]Z`: the wire form of an instant is UTC.

    The seconds already are UTC; the offset of the local clock that recorded
    them never enters a text that ends in `Z`."""
    days = secs // 86_400
    second_of_day = secs - days * 86_400
    year, month, day = civil_from_days(days)
    hours = second_of_day // 3_600
    minutes = (second_of_day % 3_600) // 60
    seconds = second_of_day % 60
    fraction = ""
    if nanos != 0:
        fraction = "." + ("%09d" % nanos).rstrip("0")
    return "%04d-%02d-%02dT%02d:%02d:%02d%sZ" % (
        year,
        month,
        day,
        hours,
        minutes,
        seconds,
        fraction,
    )


def wire_encode(value, field, unit: bool):
    """The wire format of a value for its item type; `None` when the value is
    not sent at all."""
    if unit:
        return value[1] if value[0] == "text" else None
    kind = value[0]
    if kind == "text":
        text = value[1]
    elif kind == "integer":
        text = str(value[1])
    elif kind == "decimal":
        text = decimal_text(value[1], value[2])
    elif kind == "boolean":
        text = "true" if value[1] else "false"
    elif kind == "date":
        text = date_text(value[1])
    elif kind == "instant":
        text = instant_wire_text(value[1], value[2])
    elif kind in ("empty", "whitespace", "null", "sentinel", "error"):
        return None
    elif kind in ("reference", "list", "binary"):
        # No wire text: the transformation reports a defect instead.
        return None
    else:
        return None
    for ch in text:
        if ch in HYPHENS:
            return None
    return text


def _debug_value(value) -> str:
    """The `{:?}` form of an INTERP value the wire format has no text for."""
    kind = value[0]
    if kind == "binary":
        return "Binary([%s])" % ", ".join(str(byte) for byte in value[1])
    if kind == "list":
        return "List([%s])" % ", ".join(_debug_value(item) for item in value[1])
    if kind == "reference":
        return "Reference { parent: %s, field: %s, key: %s }" % (
            _debug_string(value[1]),
            _debug_string(value[2]),
            _debug_value(value[3]),
        )
    return "%s(%r)" % (kind.capitalize(), value[1] if len(value) > 1 else "")


def _debug_string(text: str) -> str:
    return '"%s"' % text.replace("\\", "\\\\").replace('"', '\\"')


def violates_contract(value, field, unit: bool):
    """The reason a value violates the contract, if it does (docs/04 §3.5)."""
    if not unit and value[0] == "text" and any(ch in HYPHENS for ch in value[1]):
        return ENCODING_INVALID
    if field is None:
        return None
    if unit or field.data_type == "codelist":
        if value[0] == "text":
            if field.allowed_names() and not field.allows(value[1]):
                return CODELIST_CODE_UNKNOWN
    if field.length is not None and value[0] == "text":
        if len(value[1]) > field.length:
            return LENGTH_EXCEEDED
    return None


def same_decimal(scale_a: int, value_a: int, scale_b: int, value_b: int) -> bool:
    """`true` when two decimals are the same number at different scales."""
    if scale_a == scale_b:
        return value_a == value_b
    if scale_a < scale_b:
        factor = 10 ** (scale_b - scale_a)
        return value_a * factor == value_b
    factor = 10 ** (scale_a - scale_b)
    return value_b * factor == value_a


def as_entered_text(ops, inputs, ctx: Context, value):
    """The text a chain had when its **first** numeric cast received it, when
    that text already denotes the number the whole chain produced
    (IMPLEMENTATION_NOTES.md D-184)."""
    if value[0] != "decimal":
        return None
    final_scale, final_unscaled = value[1], value[2]
    cast_at = None
    for index, op in enumerate(ops):
        if op.name == "cast" and op.to in ("decimal", "int"):
            cast_at = index
            break
    if cast_at is None:
        return None
    cast = ops[cast_at]
    decimal_sep = cast.param("decimal_sep")
    if decimal_sep is None:
        return None
    group_param = cast.param("group_sep")
    if group_param is None:
        return None
    group_sep = None if group_param == "none" else group_param
    if cast_at == 0:
        if not inputs or inputs[0][0] != "text":
            return None
        text = inputs[0][1]
    else:
        before, _ = run_mapping(ops[:cast_at], inputs, ctx)
        if not before or before[0][0] != "text":
            return None
        text = before[0][1]
    through, _ = run_mapping(ops[: cast_at + 1], inputs, ctx)
    if not through or through[0][0] != "decimal":
        return None
    cast_scale, cast_unscaled = through[0][1], through[0][2]
    if not same_decimal(cast_scale, cast_unscaled, final_scale, final_unscaled):
        return None
    try:
        text_scale, text_value = parse_text(text, decimal_sep, group_sep)
    except DecimalError:
        return None
    if text_scale > cast_scale:
        return None
    if text_value * (10 ** (cast_scale - text_scale)) != cast_unscaled:
        return None
    for ch in text:
        if ch in HYPHENS:
            return None
    return text


# ---------------------------------------------------------------------------
# The structural key (docs/04 §2.17.3, docs/21 §0.6)
# ---------------------------------------------------------------------------


def _bare(qualified: str) -> str:
    return qualified.rsplit(".", 1)[-1]


def _as_op(entry) -> Op:
    """A component's operations are plan specs, or already-built operations
    after a date policy rewrote them."""
    return entry if isinstance(entry, Op) else Op(entry)


def component_value(component, row, names, ctx: Context):
    """The value of one component of the structural key."""
    ops = component.get("ops") or []
    if not ops:
        return None
    inputs = []
    for source in component.get("source") or []:
        bare = _bare(source)
        if bare in names:
            ordinal = names.index(bare)
            if ordinal < len(row.cells):
                inputs.append(row.cells[ordinal])
    values, _ = run_mapping([_as_op(entry) for entry in ops], inputs, ctx)
    if not values:
        return None
    value = values[0]
    if value[0] == "error":
        return None
    return value


def structural_components(pair, row, object_, ctx: Context):
    """The components of the structural key of a row, and the ones that have no
    value: `(name, the source column, the reason)`."""
    key = {"site": "", "subject": "", "event_group": "", "event": "", "item_group": ""}
    missing = []
    structure = pair.structure
    if structure is None:
        return key, missing
    names = object_.names
    for name, slot in (
        ("site", "site"),
        ("subject", "subject"),
        ("event_group", "event_group"),
        ("event", "event"),
        ("item_group", "item_group"),
    ):
        component = structure.get(name) or {}
        source = (component.get("source") or [""])[0] if component.get("source") else ""
        value = component_value(component, row, names, ctx)
        if value is None or value[0] == "null":
            missing.append((name, source, HIERARCHY_INCOMPLETE))
            continue
        if value[0] == "text":
            text = value[1]
        elif value[0] == "integer":
            text = str(value[1])
        else:
            missing.append((name, source, TYPE_MISMATCH))
            continue
        key[slot] = text
    return key, missing


def row_site_of(pair, row, object_, ctx: Context):
    """The site of a row, from the structural key's `site` component."""
    structure = pair.structure
    if structure is None:
        return None
    value = component_value(structure.get("site") or {}, row, object_.names, ctx)
    if value is None:
        return None
    if value[0] == "text":
        return value[1]
    if value[0] == "integer":
        return str(value[1])
    return None


def group_repeats_of(design, group: str):
    """Does the event group repeat in the design, and how many times at most?"""
    entry = design.event_group(group)
    if entry is None:
        return False, None
    return entry.repeating, entry.max_repeats


def group_of_event(design, event: str):
    """The event group an event of the design belongs to (docs/05 §1.6.2)."""
    return design.group_of_event(event)


def legacy_identity_of_pair(pair) -> dict:
    """The legacy identity of a form pair: the `generic_odm` visit key
    `EVENTOID`/`EVENTSEQ`, when the dataset has those columns."""
    return {
        "pair": pair.pair,
        "dataset": pair.table,
        "legacy_identity": ["%s.EVENTOID" % pair.table, "%s.EVENTSEQ" % pair.table],
    }


def item_target_of(pair, key: str):
    """The target of a pair a signed decision names: an item, a unit component
    (`<ITEM>__UNIT`) or the source column that feeds one."""
    unit = None
    if key.endswith("__UNIT"):
        unit = key[: -len("__UNIT")] + ":unit"
    for column in pair.columns:
        for target in column.targets:
            if target == key or (unit is not None and target == unit):
                return target
    for column in pair.columns:
        if any(_bare(source) == key for source in column.sources):
            return column.targets[0] if column.targets else None
    return None


def corrected_columns_of(pair, decision) -> set:
    """The source columns of a pair whose value a signed `CORRECT` replaces:
    the columns it names, and the columns that feed only an item it names."""
    out = set()
    if decision is None:
        return out
    for key, value in decision.value.items():
        if str(value).strip() == "":
            continue
        target = item_target_of(pair, key)
        if target is None:
            continue
        for column in pair.columns:
            sources = [_bare(source) for source in column.sources]
            if key in sources or all(item == target for item in column.targets):
                out.update(sources)
    return out


def structural_ordinal(pair, object_, key: str):
    """The source column of a component of the structural key a signed decision
    names (`site`, `subject`, `event_group`, `event`)."""
    structure = pair.structure
    if structure is None:
        return None
    component = structure.get(key)
    if component is None:
        return None
    sources = component.get("source") or []
    if not sources:
        return None
    bare = _bare(sources[0])
    names = object_.names
    if bare in names:
        return names.index(bare)
    return None


# ---------------------------------------------------------------------------
# The sort values of `assign_sequence` (docs/21 §0.6 rule 3)
# ---------------------------------------------------------------------------

# A value that is not null orders before a null: `NULL` sorts last.
NULL_SORT = (1, b"")
SortValue = tuple


def parse_decimal(text: str):
    """Parses a decimal text into `(negative, digits)`."""
    trimmed = text.strip()
    if trimmed.startswith("-"):
        negative, rest = True, trimmed[1:]
    elif trimmed.startswith("+"):
        negative, rest = False, trimmed[1:]
    else:
        negative, rest = False, trimmed
    if not rest:
        return None
    digits = ""
    seen_point = False
    for ch in rest:
        if "0" <= ch <= "9":
            digits += ch
        elif ch == "." and not seen_point:
            seen_point = True
            digits += "."
        else:
            return None
    return negative, digits


def is_canonical_number(text: str) -> bool:
    """`true` when `text` is the canonical text of a number."""
    body = text[1:] if text.startswith("-") else text
    if "." in body:
        integer, fraction = body.split(".", 1)
        fraction = fraction
    else:
        integer, fraction = body, None
    if not integer or not all("0" <= ch <= "9" for ch in integer):
        return False
    if len(integer) > 1 and integer.startswith("0"):
        return False
    if fraction is None:
        return True
    return (
        bool(fraction)
        and all("0" <= ch <= "9" for ch in fraction)
        and not fraction.endswith("0")
    )


def sort_value_of(text: str, numeric: bool):
    """The sort value of a wire text, numeric when the field is numeric."""
    if text == "":
        return NULL_SORT
    if numeric:
        parsed = parse_decimal(text)
        if parsed is not None:
            negative, digits = parsed
            if "." in digits:
                integer, fraction = digits.split(".", 1)
            else:
                integer, fraction = digits, ""
            out = bytearray()
            out.append(0 if negative else 1)
            out += integer.rjust(40, "0").encode("utf-8")
            out += fraction.ljust(20, "0").encode("utf-8")
            if negative:
                # The larger magnitude is the smaller number.
                out[1:] = bytes(255 - byte for byte in out[1:])
            return (0, bytes(out))
    return (0, text.encode("utf-8"))


def sort_value_of_float(value: float):
    """The sort value of a `RAW_FLOAT` used only as a structural key: the exact
    binary64 value, with no cast and no decimal conversion (H-257)."""
    if math.isnan(value):
        return NULL_SORT
    bits = struct.unpack(">Q", struct.pack(">d", value))[0]
    raw = bits.to_bytes(8, "big")
    if math.copysign(1.0, value) < 0:
        out = bytes([0]) + bytes(255 - byte for byte in raw)
    else:
        out = bytes([1]) + raw
    return (0, out)


# ---------------------------------------------------------------------------
# The digests of a row (docs/04 §3.2, §3.6)
# ---------------------------------------------------------------------------


def b_row_digest(row: dict) -> str:
    """The digest of one row of B, over its canonical form."""
    return b3(blake3.hash(jcs(row)))


def raw_digest_of(row) -> str:
    """The digest of the RAW cells of a row of A."""
    parts = [struct.pack(">Q", row.row_ordinal)]
    for cell in row.cells:
        parts.append(raw_encode(cell))
    return b3(blake3.hash(b"".join(parts)))


def content_digest_of(row) -> str:
    """The digest of the RAW cells of a row without its ordinal: two rows with
    the same digest are exact duplicates."""
    return b3(blake3.hash(b"".join(raw_encode(cell) for cell in row.cells)))


def parse_iso_date_days(text: str):
    """Strict `YYYY-MM-DD` into days since 1970-01-01, or None."""
    text = text.strip()
    parts = text.split("-")
    if len(parts) != 3:
        return None
    try:
        year, month, day = int(parts[0]), int(parts[1]), int(parts[2])
    except ValueError:
        return None
    if not 1 <= month <= 12 or not 1 <= day <= 31:
        return None
    days = days_from_civil(year, month, day)
    if civil_from_days(days) != (year, month, day):
        return None
    return days


def parse_bound_decimal(text: str):
    """Parses an exact decimal bound as `(scale, unscaled)` or None."""
    text = text.strip()
    if not text:
        return None
    sign = 1
    if text.startswith("-"):
        sign = -1
        rest = text[1:]
    elif text.startswith("+"):
        rest = text[1:]
    else:
        rest = text
    if "." in rest:
        integer, fraction = rest.split(".", 1)
    else:
        integer, fraction = rest, ""
    if not integer and not fraction:
        return None
    if not all("0" <= ch <= "9" for ch in integer) or not all("0" <= ch <= "9" for ch in fraction):
        return None
    try:
        scale = len(fraction)
        unscaled = int(integer + fraction)
    except ValueError:
        return None
    return scale, sign * unscaled


def _compare_decimals(left_scale: int, left: int, right_scale: int, right: int) -> int:
    scale = max(left_scale, right_scale)
    l = left * (10 ** (scale - left_scale))
    r = right * (10 ** (scale - right_scale))
    return (l > r) - (l < r)


def value_as_decimal(value):
    kind = value[0]
    if kind == "integer":
        return 0, int(value[1])
    if kind == "decimal":
        return value[1], value[2]
    if kind == "text":
        try:
            return parse_text(value[1].strip(), ".", None)
        except (DecimalError, ValueError):
            return None
    return None


def date_bounds(range_entry):
    """`(low, high)` days when the declared bounds are ISO dates, else None."""
    any_date = False
    low = None
    high = None
    if range_entry.get("min") is not None:
        value = parse_iso_date_days(str(range_entry.get("min")))
        if value is None:
            return None
        low = value
        any_date = True
    if range_entry.get("max") is not None:
        value = parse_iso_date_days(str(range_entry.get("max")))
        if value is None:
            return None
        high = value
        any_date = True
    if any_date:
        return low, high
    return None


def range_violation(ranges, qualified: str, bare: str, value, unit_code=None, row=None):
    """The reason a value breaks a declared range (docs/13 5), if it does."""
    for range_entry in ranges or []:
        column = range_entry.get("column") or ""
        column_matches = column == qualified if "." in column else column == bare
        if not column_matches:
            continue
        when = range_entry.get("when") or {}
        if when:
            if row is None:
                continue
            names, cells = row
            holds = True
            for key, expected in when.items():
                if key not in names:
                    holds = False
                    break
                ordinal = names.index(key)
                if ordinal >= len(cells) or raw_text(cells[ordinal]) != expected:
                    holds = False
                    break
            if not holds:
                continue
        unit = range_entry.get("unit")
        if unit is not None and unit_code is not None and unit_code.lower() != unit.lower():
            continue
        bounds = date_bounds(range_entry)
        if bounds is not None:
            low, high = bounds
            days = None
            if value[0] == "date":
                days = value[1]
            elif value[0] == "text":
                days = parse_iso_date_days(value[1])
            if days is not None and (
                (low is not None and days < low) or (high is not None and days > high)
            ):
                return OUT_OF_RANGE
            continue
        low = parse_bound_decimal(range_entry["min"]) if range_entry.get("min") is not None else None
        high = parse_bound_decimal(range_entry["max"]) if range_entry.get("max") is not None else None
        if low is None and high is None:
            continue
        dec = value_as_decimal(value)
        if dec is None:
            continue
        scale, unscaled = dec
        if low is not None and _compare_decimals(scale, unscaled, low[0], low[1]) < 0:
            return OUT_OF_RANGE
        if high is not None and _compare_decimals(scale, unscaled, high[0], high[1]) > 0:
            return OUT_OF_RANGE
    return None


def is_decimal_comma(text: str) -> bool:
    body = text[1:] if text[:1] in ("-", "+") else text
    if "," not in body:
        return False
    integer, fraction = body.split(",", 1)
    return (
        bool(integer)
        and all("0" <= ch <= "9" for ch in integer)
        and bool(fraction)
        and all("0" <= ch <= "9" for ch in fraction)
    )


# What Windows-1252 shows for the bytes 0x80-0x9F.
_CP1252_HIGH = frozenset(
    "\u20ac\u201a\u0192\u201e\u2026\u2020\u2021\u02c6\u2030\u0160\u2039\u0152\u017d\u2018\u2019"
    "\u201c\u201d\u2022\u2013\u2014\u02dc\u2122\u0161\u203a\u0153\u017e\u0178"
)


def is_mojibake(text: str) -> bool:
    """UTF-8 read as Windows-1252, or a replacement character. A-tilde and
    A-circumflex are letters of real names: they mark a wrong reading only
    before the second byte of a UTF-8 pair."""
    if "\ufffd" in text or "\u00e2\u20ac" in text:
        return True
    return any(
        lead in "\u00c3\u00c2" and ("\u0080" <= ch <= "\u00bf" or ch in _CP1252_HIGH)
        for lead, ch in zip(text, text[1:])
    )


def syntactic_reason(text: str):
    """Common syntactic defects of a text cell: whitespace, mojibake, decimal
    comma."""
    if text != text.strip() or any(
        ch in "\u00a0\t" or ord(ch) < 0x20 or 0x7F <= ord(ch) <= 0x9F for ch in text
    ):
        return TYPE_MISMATCH
    if is_mojibake(text):
        return ENCODING_INVALID
    if is_decimal_comma(text):
        return TYPE_MISMATCH
    return None


def subject_shape(text: str) -> str:
    return "".join("#" if "0" <= ch <= "9" else ch for ch in text)


def natural_key_of(cells):
    """The natural key of A, as `composite_key` bytes (docs/02 §A.9)."""
    try:
        return composite_key(cells)
    except Exception:  # noqa: BLE001 - a cell that cannot be a key falls back
        out = bytearray()
        for cell in cells:
            out += raw_encode(cell)
        return bytes(out)
