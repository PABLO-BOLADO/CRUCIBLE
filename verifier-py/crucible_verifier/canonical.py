"""The canonical cell encoding of docs/02: the RAW layer (A.3) and the INTERP
layer (A.4), the comparison form and the composite key (A.9).

This is the independent implementation of what `crucible_core::canonical`
defines; the vectors of `tests/vectors/canonical.jsonl`, `digest.jsonl` and
`keymap.jsonl` are the arbiter between the two.
"""

from __future__ import annotations

import math
import struct
import unicodedata

__all__ = [
    "RawValue",
    "Value",
    "raw_encode",
    "raw_decode",
    "interp_encode",
    "cmp_form",
    "composite_key",
    "lp",
    "nfc",
    "UNICODE_VERSION",
    "check_unicode_version",
    "UnicodeVersionMismatch",
    "raw_from_spec",
    "value_from_spec",
    "days_from_civil",
    "civil_from_days",
    "parse_date_days",
    "parse_time_nanos",
    "parse_decimal_unscaled",
    "NAIVE_OFFSET",
]

NAIVE_OFFSET = 0x7FFF

# The version of the tables this interpreter ships (docs/02 A.5b).
UNICODE_VERSION = unicodedata.unidata_version


class UnicodeVersionMismatch(RuntimeError):
    """The interpreter does not ship the Unicode version the evidence declares."""


def check_unicode_version(expected: str) -> None:
    """Refuses to run when the tables are not the declared ones (docs/02 A.5b).

    The verifier never uses the interpreter's `unicodedata` without checking
    `unidata_version`: a digest must not depend on which Unicode version an
    implementation happens to ship.
    """
    if expected != UNICODE_VERSION:
        raise UnicodeVersionMismatch(
            "the evidence declares Unicode %s and this interpreter ships %s; "
            "vendored tables of the declared version are required"
            % (expected, UNICODE_VERSION)
        )


def nfc(text: str) -> str:
    """NFC of `text` (docs/02 A.4.1 rule 4)."""
    return unicodedata.normalize("NFC", text)


# ---------------------------------------------------------------------------
# Values
# ---------------------------------------------------------------------------


def RawValue(kind, *payload):  # noqa: N802 - a constructor, not a class
    """A RAW value: `("text", s)`, `("int", n)`, ..."""
    return (kind,) + payload


def Value(kind, *payload):  # noqa: N802 - a constructor, not a class
    """An INTERP value: `("text", s)`, `("decimal", scale, n)`, ..."""
    return (kind,) + payload


def _u8(n: int) -> bytes:
    return bytes((n,))


def _u16(n: int) -> bytes:
    return struct.pack(">H", n)


def _u32(n: int) -> bytes:
    return struct.pack(">I", n)


def _u64(n: int) -> bytes:
    return struct.pack(">Q", n)


def _i16(n: int) -> bytes:
    return struct.pack(">h", n)


def _i32(n: int) -> bytes:
    return struct.pack(">i", n)


def _i64(n: int) -> bytes:
    return struct.pack(">q", n)


def _i128(n: int) -> bytes:
    return n.to_bytes(16, "big", signed=True)


def _float_bits(value: float) -> bytes:
    return struct.pack(">d", value)


# ---------------------------------------------------------------------------
# RAW (docs/02 A.3)
# ---------------------------------------------------------------------------


def raw_encode(value) -> bytes:
    """`RAW value -> prefix (1 byte) || payload`, lossless, no normalization."""
    kind = value[0]
    if kind == "null":
        return b"\x10"
    if kind == "text":
        body = value[1].encode("utf-8")
        return b"\x11" + _u32(len(body)) + body
    if kind == "int":
        return b"\x12" + _i64(value[1])
    if kind == "decimal":
        return b"\x13" + _u8(value[1]) + _i128(value[2])
    if kind == "float":
        return b"\x14" + _float_bits(value[1])
    if kind == "float_bits":
        return b"\x14" + value[1]
    if kind == "date":
        return b"\x15" + _i32(value[1])
    if kind == "timestamp":
        return b"\x16" + _i64(value[1]) + _u32(value[2]) + _i16(value[3])
    if kind == "bool":
        return b"\x17" + _u8(1 if value[1] else 0)
    if kind == "bytes":
        return b"\x18" + _u32(len(value[1])) + value[1]
    if kind == "error":
        return b"\x19" + _u16(value[1]) + _u32(len(value[2])) + value[2]
    if kind == "time":
        return b"\x1a" + _u64(value[1])
    if kind == "bigdec":
        body = value[1].encode("utf-8")
        return b"\x1b" + _u32(len(body)) + body
    raise ValueError("unknown RAW kind %r" % (kind,))


# ---------------------------------------------------------------------------
# INTERP (docs/02 A.4)
# ---------------------------------------------------------------------------


def interp_encode(value) -> bytes:
    """`B cell value -> type prefix (1 byte) || payload`."""
    kind = value[0]
    if kind == "null":
        return b"\x00"
    if kind == "empty":
        return b"\x01"
    if kind == "whitespace":
        # The content is carried: "  " and "    " are different (docs/02 A.4).
        return b"\x02" + value[1].encode("utf-8")
    if kind == "sentinel":
        return b"\x03"
    if kind == "text":
        return b"\x04" + nfc(value[1]).encode("utf-8")
    if kind == "integer":
        return b"\x05" + _i64(value[1])
    if kind == "decimal":
        return b"\x06" + _u8(value[1]) + _i128(value[2])
    if kind == "date":
        return b"\x07" + _i32(value[1])
    if kind == "instant":
        return b"\x08" + _i64(value[1]) + _u32(value[2]) + _i16(value[3])
    if kind == "boolean":
        return b"\x09" + _u8(1 if value[1] else 0)
    if kind == "binary":
        return b"\x0a" + _u32(len(value[1])) + value[1]
    if kind == "error":
        return b"\x0b"
    if kind == "list":
        # Sorted by bytes, without duplicates; the destination's order does not
        # matter (docs/02 A.4).
        items = sorted({nfc(item) for item in value[1]}, key=lambda s: s.encode("utf-8"))
        out = b"\x0c" + _u32(len(items))
        for item in items:
            body = item.encode("utf-8")
            out += _u32(len(body)) + body
        return out
    if kind == "reference":
        parent = value[1].encode("utf-8")
        field = value[2].encode("utf-8")
        return (
            b"\x0d"
            + _u32(len(parent))
            + parent
            + _u32(len(field))
            + field
            + interp_encode(value[3])
        )
    raise ValueError("unknown INTERP kind %r" % (kind,))


def raw_decode(data: bytes):
    """`prefix (1 byte) || payload -> RAW value`, the inverse of `raw_encode`.

    The extract stores every cell of A as its canonical RAW encoding
    (`snapshot/<object>/b<n>.parquet`), so the independent transformation reads
    A through this function and nothing else (docs/02 A.3).
    """
    if not data:
        raise ValueError("an empty RAW encoding")
    tag = data[0]
    body = memoryview(data)[1:]

    def take(n: int) -> memoryview:
        if len(body) < n:
            raise ValueError("a RAW encoding that ends inside its payload")
        return body[:n]

    if tag == 0x10:
        return RawValue("null")
    if tag == 0x11:
        length = struct.unpack(">I", take(4))[0]
        return RawValue("text", bytes(take(4 + length)[4:]).decode("utf-8"))
    if tag == 0x12:
        return RawValue("int", struct.unpack(">q", take(8))[0])
    if tag == 0x13:
        scale = take(1)[0]
        value = int.from_bytes(bytes(take(17)[1:]), "big", signed=True)
        return RawValue("decimal", scale, value)
    if tag == 0x14:
        return RawValue("float", struct.unpack(">d", take(8))[0])
    if tag == 0x15:
        return RawValue("date", struct.unpack(">i", take(4))[0])
    if tag == 0x16:
        secs, nanos, offset = struct.unpack(">qIh", take(14))
        return RawValue("timestamp", secs, nanos, offset)
    if tag == 0x17:
        return RawValue("bool", take(1)[0] != 0)
    if tag == 0x18:
        length = struct.unpack(">I", take(4))[0]
        return RawValue("bytes", bytes(take(4 + length)[4:]))
    if tag == 0x19:
        code = struct.unpack(">H", take(2))[0]
        length = struct.unpack(">I", take(4))[0]
        return RawValue("error", code, bytes(take(4 + length)[4:]))
    if tag == 0x1A:
        return RawValue("time", struct.unpack(">Q", take(8))[0])
    if tag == 0x1B:
        length = struct.unpack(">I", take(4))[0]
        return RawValue("bigdec", bytes(take(4 + length)[4:]).decode("utf-8"))
    raise ValueError("unknown RAW prefix 0x%02x" % tag)


# ---------------------------------------------------------------------------
# Comparison form and composite key (docs/02 A.9)
# ---------------------------------------------------------------------------


class NotComparable(ValueError):
    """The RAW type cannot be a key, a sentinel or an FK."""


class MalformedDecimal(ValueError):
    """The decimal is not in canonical ASCII form."""


def _decimal_cmp_form(value: int, scale: int) -> str:
    negative = value < 0
    digits = str(abs(value))
    if scale == 0:
        text = digits
    elif len(digits) > scale:
        split = len(digits) - scale
        text = "%s.%s" % (digits[:split], digits[split:])
    else:
        text = "0.%s%s" % ("0" * (scale - len(digits)), digits)
    if "." in text:
        text = text.rstrip("0")
        if text.endswith("."):
            text = text[:-1]
    if text == "0":
        return text
    return "-" + text if negative else text


def _canonical_decimal_text(text: str) -> str:
    negative = text.startswith("-")
    body = text[1:] if negative else text
    if not body or not all(ch.isdigit() or ch == "." for ch in body):
        raise MalformedDecimal("decimal is not canonical")
    if not body.isascii():
        raise MalformedDecimal("decimal is not canonical")
    parts = body.split(".")
    if len(parts) > 2 or not parts[0]:
        raise MalformedDecimal("decimal is not canonical")
    int_part = parts[0].lstrip("0") or "0"
    out = int_part
    if len(parts) == 2:
        frac = parts[1].rstrip("0")
        if frac:
            out += "." + frac
    if out == "0":
        return out
    return "-" + out if negative else out


def _integral_float_cmp_form(value: float) -> str:
    """H-258: an integral binary64 compares as `RAW_INT` (`3`, not `3.0`)."""
    two_pow_63 = 9223372036854775808.0
    if math.isfinite(value) and value.is_integer() and abs(value) < two_pow_63:
        return str(int(value))
    raise NotComparable("value type has no comparison form")


def cmp_form(value) -> str:
    """The comparison form of a RAW value (docs/02 A.9)."""
    kind = value[0]
    if kind == "text":
        return value[1]
    if kind == "int":
        return str(value[1])
    if kind == "decimal":
        return _decimal_cmp_form(value[2], value[1])
    if kind == "bigdec":
        return _canonical_decimal_text(value[1])
    if kind == "date":
        year, month, day = civil_from_days(value[1])
        return "%04d-%02d-%02d" % (year, month, day)
    if kind == "bool":
        return "true" if value[1] else "false"
    if kind == "float":
        return _integral_float_cmp_form(value[1])
    if kind == "float_bits":
        return _integral_float_cmp_form(struct.unpack(">d", value[1])[0])
    raise NotComparable("value type has no comparison form")


def composite_key(components) -> bytes:
    """`u32(n) || (u32(len) || cmp_form)` per component, in the declared order."""
    out = _u32(len(components))
    for component in components:
        form = cmp_form(component).encode("utf-8")
        out += _u32(len(form)) + form
    return out


def lp(text: str) -> bytes:
    """`lp(x) = u32 BE(length) || x` (docs/20 1.2.2, docs/04 5.3)."""
    body = text.encode("utf-8")
    return _u32(len(body)) + body


# ---------------------------------------------------------------------------
# Civil dates (proleptic Gregorian, days since 1970-01-01)
# ---------------------------------------------------------------------------


def _tdiv(a: int, b: int) -> int:
    """Truncating division, as Rust's `/` on integers."""
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b >= 0) else -q


def days_from_civil(year: int, month: int, day: int) -> int:
    y = year - 1 if month <= 2 else year
    era = _tdiv(y if y >= 0 else y - 399, 400)
    yoe = y - era * 400
    m = month
    doy = _tdiv(153 * (m + (-3 if m > 2 else 9)) + 2, 5) + day - 1
    doe = yoe * 365 + _tdiv(yoe, 4) - _tdiv(yoe, 100) + doy
    return era * 146097 + doe - 719468


def civil_from_days(days: int):
    z = days + 719468
    era = _tdiv(z if z >= 0 else z - 146096, 146097)
    doe = z - era * 146097
    yoe = _tdiv(doe - _tdiv(doe, 1460) + _tdiv(doe, 36524) - _tdiv(doe, 146096), 365)
    y = yoe + era * 400
    doy = doe - (365 * yoe + _tdiv(yoe, 4) - _tdiv(yoe, 100))
    mp = _tdiv(5 * doy + 2, 153)
    d = doy - _tdiv(153 * mp + 2, 5) + 1
    m = mp + 3 if mp < 10 else mp - 9
    return (y + 1 if m <= 2 else y), m, d


def parse_date_days(text: str) -> int:
    """`YYYY-MM-DD` to days since 1970-01-01."""
    parts = text.split("-")
    if len(parts) != 3:
        raise ValueError("a date must be YYYY-MM-DD")
    return days_from_civil(int(parts[0]), int(parts[1]), int(parts[2]))


def parse_time_nanos(text: str) -> int:
    """`HH:MM:SS` to nanoseconds since midnight."""
    parts = text.split(":")
    if len(parts) != 3:
        raise ValueError("a time must be HH:MM:SS")
    hours, minutes, seconds = int(parts[0]), int(parts[1]), int(parts[2])
    return (hours * 3600 + minutes * 60 + seconds) * 1_000_000_000


def parse_decimal_unscaled(text: str, scale: int) -> int:
    """The unscaled value of a canonical decimal at `scale`."""
    negative = text.startswith("-")
    body = text[1:] if negative else text
    int_part, _, frac_part = body.partition(".")
    if len(frac_part) > scale:
        raise ValueError("%s has more digits than its scale" % text)
    digits = int_part + frac_part + "0" * (scale - len(frac_part))
    value = int(digits)
    return -value if negative else value


# ---------------------------------------------------------------------------
# The shapes of the vector files
# ---------------------------------------------------------------------------


def raw_from_spec(spec):
    """A RAW value from the `in` object of `canonical.jsonl` / `keymap.jsonl`."""
    kind = spec["kind"]
    if kind == "null":
        return RawValue("null")
    if kind == "text":
        return RawValue("text", spec["v"])
    if kind == "int":
        return RawValue("int", int(spec["v"]))
    if kind == "float":
        if "bits" in spec:
            return RawValue("float_bits", bytes.fromhex(spec["bits"]))
        return RawValue("float", float(spec["v"]))
    if kind == "date":
        if "days" in spec:
            return RawValue("date", int(spec["days"]))
        return RawValue("date", parse_date_days(spec["v"]))
    if kind == "time":
        if "nanos" in spec:
            return RawValue("time", int(spec["nanos"]))
        return RawValue("time", parse_time_nanos(spec["v"]))
    if kind == "bigdec":
        return RawValue("bigdec", spec["v"])
    if kind == "bool":
        return RawValue("bool", bool(spec["v"]))
    if kind == "decimal":
        scale = int(spec["scale"])
        if "value" in spec:
            return RawValue("decimal", scale, int(spec["value"]))
        return RawValue("decimal", scale, parse_decimal_unscaled(spec["v"], scale))
    if kind == "timestamp":
        return RawValue(
            "timestamp", int(spec["secs"]), int(spec["nanos"]), int(spec["offset_min"])
        )
    if kind == "bytes":
        return RawValue("bytes", bytes.fromhex(spec["hex"]))
    if kind == "error":
        return RawValue("error", int(spec["code"]), bytes.fromhex(spec["hex"]))
    raise ValueError("unknown RAW kind %r" % (kind,))


def value_from_spec(spec):
    """An INTERP value from the `in` object of `canonical.jsonl`."""
    kind = spec["kind"]
    if kind == "null":
        return Value("null")
    if kind == "empty":
        return Value("empty")
    if kind == "space" or kind == "whitespace":
        return Value("whitespace", spec["v"])
    if kind == "sentinel":
        return Value("sentinel")
    if kind == "text":
        return Value("text", spec["v"])
    if kind in ("int", "integer"):
        return Value("integer", int(spec["v"]))
    if kind == "decimal":
        scale = int(spec["scale"])
        if "value" in spec:
            value = int(spec["value"])
        else:
            value = parse_decimal_unscaled(spec["v"], scale)
        return Value("decimal", scale, value)
    if kind == "date":
        if "days" in spec:
            return Value("date", int(spec["days"]))
        return Value("date", parse_date_days(spec["v"]))
    if kind == "instant":
        return Value(
            "instant", int(spec["secs"]), int(spec["nanos"]), int(spec["offset_min"])
        )
    if kind in ("bool", "boolean"):
        return Value("boolean", bool(spec["v"]))
    if kind == "binary":
        return Value("binary", bytes.fromhex(spec["hex"]))
    if kind == "error":
        return Value("error")
    if kind == "list":
        return Value("list", list(spec["v"]))
    if kind == "reference":
        return Value(
            "reference", spec["parent_object"], spec["lookup_field"],
            value_from_spec(spec["key"]),
        )
    raise ValueError("unknown INTERP kind %r" % (kind,))
