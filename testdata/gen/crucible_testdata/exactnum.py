"""Exact binary64 -> decimal conversion for the oracles (docs/21 §0.5.1, H-131).

A SAS XPT numeric is captured as ``RAW_FLOAT`` (docs/02 §A.3.1 rule 4f). Any expected value derived from
one is computed here, by integer arithmetic on the bits of the binary64, never through ``repr``/``str`` of
the float, 17-digit text or another floating-point operation (the ways that disagree on ``2.675``).

- ``float_to_decimal(x, scale, rounding)``: steps 1-7 of §0.5.1.
- ``float_to_int(x)``: a numeric that must hold an integer (repeat keys, SAS datetimes in whole seconds).
  A non-zero fractional part is an error, never a silent truncation.
- ``float_text(x)``: the exact decimal text of a binary64 (for a JSON-safe echo of a source value).
"""

from __future__ import annotations

import math
import struct
from decimal import Decimal

ROUNDINGS = ("HALF_EVEN", "HALF_UP")


class ExactNumError(ValueError):
    """A float that the operation cannot convert (``reason_code`` as in docs/21)."""

    def __init__(self, reason_code: str, msg: str):
        super().__init__(f"{reason_code}: {msg}")
        self.reason_code = reason_code


def _split(x: float) -> tuple[int, int, int]:
    """(sign, m, E) with value = (-1)^sign * m * 2^E (step 2)."""
    bits = struct.unpack(">Q", struct.pack(">d", x))[0]
    s, e, f = bits >> 63, (bits >> 52) & 0x7FF, bits & ((1 << 52) - 1)
    if e == 0:
        return s, f, -1074
    return s, (1 << 52) + f, e - 1075


def float_to_decimal(x: float, scale: int, rounding: str = "HALF_EVEN") -> Decimal:
    """docs/21 §0.5.1: the binary64 ``x`` at ``scale`` decimals with ``rounding``."""
    if rounding not in ROUNDINGS:
        raise ValueError(f"rounding {rounding!r}")
    if not 0 <= scale <= 38:
        raise ValueError(f"scale {scale}")
    if math.isnan(x) or math.isinf(x):
        raise ExactNumError("TYPE_MISMATCH", f"{x!r} is not a finite number")
    s, m, E = _split(x)
    if E >= 0:
        num, den = m * (1 << E) * 10 ** scale, 1
    else:
        num, den = m * 10 ** scale, 1 << (-E)
    q, r = divmod(num, den)
    if 2 * r > den or (2 * r == den and (rounding == "HALF_UP" or q % 2 == 1)):
        q += 1
    if q >= 10 ** 38:
        raise ExactNumError("LENGTH_EXCEEDED", f"{x!r} does not fit in 38 digits")
    return Decimal((s if q else 0, tuple(int(c) for c in str(q)), -scale))


def float_to_int(x: float) -> int:
    """An integral binary64 as ``int``; a fractional part, NaN or infinity is an error."""
    if math.isnan(x) or math.isinf(x):
        raise ExactNumError("TYPE_MISMATCH", f"{x!r} is not a finite number")
    s, m, E = _split(x)
    if E >= 0:
        q = m << E
    else:
        q, r = divmod(m, 1 << (-E))
        if r:
            raise ExactNumError("TYPE_MISMATCH", f"{Decimal(x)} has a fractional part")
    return -q if s else q


def float_text(x: float) -> str:
    """Exact decimal text of a binary64: ``54.0`` -> ``54``; never the shortest round-trip text."""
    s, m, E = _split(x)
    if E >= 0 or m % (1 << (-E)) == 0:
        return str(float_to_int(x))
    return format(Decimal(x), "f")  # Decimal(float) is the exact value of the binary64
