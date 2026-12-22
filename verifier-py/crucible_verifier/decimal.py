"""Exact decimals (docs/21 0.5, 0.5.1, 3.1).

* Arithmetic is exact, in unscaled values with a scale of 0-38.
* Rounding is `HALF_EVEN` (default) or `HALF_UP`, on the magnitude.
* The binary64 -> decimal conversion follows the exact algorithm of 0.5.1: it
  never goes through text or through another floating-point operation.
"""

from __future__ import annotations

import math
import struct

__all__ = [
    "Rounding",
    "HALF_EVEN",
    "HALF_UP",
    "MAX_SCALE",
    "float_to_decimal",
    "rescale",
    "decimal_text",
    "parse_text",
    "I128_MIN",
    "I128_MAX",
    "I64_MIN",
    "I64_MAX",
    "I32_MIN",
    "I32_MAX",
    "fits_i128",
    "fits_i64",
    "fits_i32",
]

MAX_SCALE = 38

I128_MIN = -(1 << 127)
I128_MAX = (1 << 127) - 1
I64_MIN = -(1 << 63)
I64_MAX = (1 << 63) - 1
I32_MIN = -(1 << 31)
I32_MAX = (1 << 31) - 1

HALF_EVEN = "HALF_EVEN"
HALF_UP = "HALF_UP"


class Rounding:
    """The two rounding modes the operations may declare (docs/21 0.5)."""

    HALF_EVEN = HALF_EVEN
    HALF_UP = HALF_UP

    @staticmethod
    def parse(text):
        if text in (HALF_EVEN, HALF_UP):
            return text
        return None


def fits_i128(value: int) -> bool:
    return I128_MIN <= value <= I128_MAX


def fits_i64(value: int) -> bool:
    return I64_MIN <= value <= I64_MAX


def fits_i32(value: int) -> bool:
    return I32_MIN <= value <= I32_MAX


class DecimalError(Exception):
    """A reason code of docs/03 section 5."""

    def __init__(self, reason: str):
        super().__init__(reason)
        self.reason = reason


def float_to_decimal(x: float, scale: int, rounding: str):
    """Binary64 -> decimal with the exact algorithm of docs/21 0.5.1.

    Returns `(scale, unscaled)`.
    """
    if scale > MAX_SCALE:
        raise DecimalError("LENGTH_EXCEEDED")
    if not math.isfinite(x):
        raise DecimalError("TYPE_MISMATCH")
    bits = struct.unpack(">Q", struct.pack(">d", x))[0]
    negative = (bits >> 63) == 1
    exponent = (bits >> 52) & 0x7FF
    fraction = bits & 0x000FFFFFFFFFFFFF
    if exponent == 0:
        mantissa, power = fraction, -1074
    else:
        mantissa, power = (1 << 52) | fraction, exponent - 1075
    if mantissa == 0:
        # +-0 -> 0 (rule 6).
        return scale, 0

    numerator = mantissa * (10**scale)
    denominator = 1
    if power >= 0:
        numerator <<= power
    else:
        denominator <<= -power
    quotient, remainder = divmod(numerator, denominator)
    twice = remainder << 1
    if twice > denominator:
        quotient += 1
    elif twice == denominator:
        if rounding == HALF_UP or quotient % 2 == 1:
            quotient += 1
    if quotient >= 10**38:
        raise DecimalError("LENGTH_EXCEEDED")
    magnitude = quotient
    if not fits_i128(magnitude):
        raise DecimalError("LENGTH_EXCEEDED")
    return scale, (-magnitude if negative else magnitude)


def rescale(value: int, from_scale: int, to_scale: int, rounding: str) -> int:
    """Changes the scale of an unscaled value, rounding when precision is lost."""
    if to_scale > MAX_SCALE or from_scale > MAX_SCALE:
        raise DecimalError("LENGTH_EXCEEDED")
    if to_scale >= from_scale:
        factor = 10 ** (to_scale - from_scale)
        result = value * factor
        if not fits_i128(result):
            raise DecimalError("LENGTH_EXCEEDED")
        return result
    divisor = 10 ** (from_scale - to_scale)
    magnitude = abs(value)
    quotient = magnitude // divisor
    remainder = magnitude % divisor
    if remainder * 2 > divisor:
        rounded = quotient + 1
    elif remainder * 2 == divisor:
        rounded = quotient + 1 if (rounding == HALF_UP or quotient % 2 == 1) else quotient
    else:
        rounded = quotient
    if not fits_i128(rounded):
        raise DecimalError("LENGTH_EXCEEDED")
    return -rounded if value < 0 else rounded


def decimal_text(scale: int, value: int) -> str:
    """The canonical text of a decimal (docs/21 3.1)."""
    negative = value < 0
    digits = str(abs(value))
    out = "-" if negative else ""
    if scale == 0:
        return out + digits
    if len(digits) > scale:
        return out + digits[: len(digits) - scale] + "." + digits[len(digits) - scale :]
    return out + "0." + "0" * (scale - len(digits)) + digits


def _grouped_digits(text: str, group_sep):
    if group_sep is None:
        if not text or not all("0" <= ch <= "9" for ch in text):
            raise DecimalError("TYPE_MISMATCH")
        return text
    groups = text.split(group_sep)
    for group in groups:
        if not group or not all("0" <= ch <= "9" for ch in group):
            raise DecimalError("TYPE_MISMATCH")
    # The first group has 1 to 3 digits; the others have exactly 3.
    if len(groups[0]) > 3 or any(len(group) != 3 for group in groups[1:]):
        raise DecimalError("TYPE_MISMATCH")
    return "".join(groups)


def parse_text(text: str, decimal_sep: str, group_sep):
    """Parses a text into `(scale, unscaled)` with the grammar of docs/21 3."""
    if text.startswith("-"):
        negative, body = True, text[1:]
    else:
        negative, body = False, (text[1:] if text.startswith("+") else text)
    if not body:
        raise DecimalError("TYPE_MISMATCH")
    if decimal_sep in body:
        integer_part, fraction_part = body.split(decimal_sep, 1)
        if not fraction_part or not all("0" <= ch <= "9" for ch in fraction_part):
            raise DecimalError("TYPE_MISMATCH")
    else:
        integer_part, fraction_part = body, None
    digits = _grouped_digits(integer_part, group_sep)
    if not digits:
        raise DecimalError("TYPE_MISMATCH")
    scale = len(fraction_part) if fraction_part is not None else 0
    if scale > MAX_SCALE:
        raise DecimalError("LENGTH_EXCEEDED")
    if fraction_part is not None:
        digits += fraction_part
    magnitude = int(digits)
    if not fits_i128(magnitude):
        raise DecimalError("LENGTH_EXCEEDED")
    value = -magnitude if (negative and magnitude != 0) else magnitude
    return scale, value
