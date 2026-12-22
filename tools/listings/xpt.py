"""Self-contained reader for single-member SAS XPORT v5 (.xpt) files.

Only the Python standard library is used.  The reader is independent of the
CRUCIBLE test-data writer and of the migration engine.

Design notes
------------
* Character cells are padded with spaces (0x20) in XPT v5.  Trailing spaces
  are stripped and the remaining bytes are decoded with ``latin-1`` so that
  every byte maps to exactly one code point and no information is lost.  For
  each character cell we also test whether the raw bytes are valid UTF-8; cells
  that are not are reported separately (``XptTable.invalid_utf8``) so callers
  can surface encoding defects without corrupting the displayed value.
* Numeric cells hold IBM System/360 hexadecimal floating point.  The value is
  converted exactly through ``Decimal`` and then rounded to 15 significant
  digits (enough for the 56-bit mantissa of XPT v5 and for the usual shortest
  visible representation, e.g. ``85.9`` instead of ``85.899999999999999``).
  SAS missing values (first byte ``.``, ``_`` or ``A``-``Z`` and the remaining
  seven bytes zero) become ``None``.
* XPT v5 has no row count.  Trailing all-blank rows that fall inside the final
  80-byte record padding are indistinguishable from padding and are dropped.

CLI: ``python xpt.py path\\to\\file.xpt`` prints a short summary (dataset,
columns and rows).
"""

from __future__ import annotations

import struct
import sys
from dataclasses import dataclass, field
from decimal import Decimal, localcontext
from pathlib import Path
from typing import Any

_LIBRARY_HEADER = b"HEADER RECORD*******LIBRARY HEADER RECORD!!!!!!!"
_MEMBER_HEADER = b"HEADER RECORD*******MEMBER  HEADER RECORD"
_NAMESTR_HEADER = b"HEADER RECORD*******NAMESTR HEADER RECORD"
_OBS_HEADER = b"HEADER RECORD*******OBS     HEADER RECORD!!!!!!!"


@dataclass(frozen=True)
class XptColumn:
    name: str
    label: str
    type: str  # "char" or "num"
    length: int
    offset: int


@dataclass
class XptTable:
    dataset: str
    label: str
    columns: list[XptColumn]
    rows: list[list[Any]]
    # (xpt_row 1-based, column name, raw bytes hex, latin-1 decoded value)
    invalid_utf8: list[tuple[int, str, str, str]] = field(default_factory=list)


def ibm_to_decimal(raw: bytes) -> Decimal | None:
    """Convert one IBM hexadecimal floating-point field to a Decimal.

    Returns ``None`` for SAS numeric missing values.  The returned Decimal is
    the exact binary value (a dyadic rational, which terminates in base 10).
    """
    b = raw.ljust(8, b"\x00")[:8]
    # SAS missing: '.', '_' or 'A'-'Z' followed by seven zero bytes.
    if b[1:] == b"\x00" * 7 and (b[0:1] in (b".", b"_") or 65 <= b[0] <= 90):
        return None
    hi, lo = struct.unpack(">II", b)
    sign = -1 if (hi & 0x80000000) else 1
    exponent = (hi >> 24) & 0x7F
    mantissa = ((hi & 0x00FFFFFF) << 32) | lo
    if mantissa == 0:
        return Decimal(0)
    # value = sign * mantissa/2^56 * 16^(exponent-64)
    #       = sign * mantissa * 2^(4*(exponent-64) - 56)
    shift = 4 * (exponent - 64) - 56
    with localcontext() as ctx:
        ctx.prec = 140
        value = Decimal(mantissa) * (Decimal(2) ** shift)
    return value if sign > 0 else -value


def format_numeric(value: Decimal | None) -> str | None:
    """Format an IBM numeric value as the shortest clean decimal string.

    Rounds to 15 significant digits (IBM/XPT v5 has a 56-bit fraction, so the
    binary value of a short decimal such as 85.9 can sit slightly below it),
    removes trailing zeros and avoids scientific notation for ordinary values.
    """
    if value is None:
        return None
    if value == 0:
        return "0"
    with localcontext() as ctx:
        ctx.prec = 15
        rounded = +value  # round to context precision (ROUND_HALF_EVEN)
    rounded = rounded.normalize()
    text = format(rounded, "f")
    if text == "-0":
        text = "0"
    return text


def _decode_char(raw: bytes) -> tuple[str, bool]:
    """Strip trailing spaces, decode latin-1 and report UTF-8 validity."""
    trimmed = raw.rstrip(b" ")
    text = trimmed.decode("latin-1")
    try:
        trimmed.decode("utf-8")
        valid = True
    except UnicodeDecodeError:
        valid = False
    return text, valid


def read_xpt(path: str | Path) -> XptTable:
    """Read a single-member XPORT v5 file into an :class:`XptTable`."""
    path = Path(path)
    data = path.read_bytes()
    if not data.startswith(_LIBRARY_HEADER):
        raise ValueError(f"{path}: not a SAS XPORT v5 file (library header missing)")

    # Record 1 (0-79): library header.  Records before the member header are
    # padded/version records; the member header starts at record 4 (offset 240).
    pos = 80 * 3
    if len(data) < pos + 80:
        raise ValueError(f"{path}: truncated file (member header missing)")
    member = data[pos:pos + 80]
    if not member.startswith(_MEMBER_HEADER):
        raise ValueError(f"{path}: member header not found at offset {pos}")
    try:
        namestr_len = int(member[74:78].decode("ascii").strip())
    except ValueError as exc:
        raise ValueError(f"{path}: bad NAMESTR record length in member header") from exc
    if namestr_len < 88:
        raise ValueError(f"{path}: invalid NAMESTR record length {namestr_len}")

    # Member header + member descriptor header.
    pos += 80 * 2
    if len(data) < pos + 160:
        raise ValueError(f"{path}: truncated member records")
    dsname = data[pos + 8:pos + 16].decode("ascii", "replace").strip()
    pos += 80
    dslabel = data[pos + 32:pos + 72].decode("utf-8", "backslashreplace").rstrip()
    pos += 80

    nhdr = data[pos:pos + 80]
    if not nhdr.startswith(_NAMESTR_HEADER):
        raise ValueError(f"{path}: NAMESTR header not found at offset {pos}")
    try:
        nvars = int(nhdr[54:58].decode("ascii").strip())
    except ValueError as exc:
        raise ValueError(f"{path}: bad variable count in NAMESTR header") from exc
    pos += 80

    columns: list[XptColumn] = []
    for k in range(nvars):
        ns = data[pos + k * namestr_len: pos + (k + 1) * namestr_len]
        if len(ns) < 88:
            raise ValueError(f"{path}: truncated NAMESTR record {k + 1}")
        ntype, _nhfun, nlng, _nvar0 = struct.unpack(">hhhh", ns[0:8])
        name = ns[8:16].decode("ascii", "replace").strip()
        label = ns[16:56].decode("utf-8", "backslashreplace").rstrip()
        npos = struct.unpack(">i", ns[84:88])[0]
        ctype = "num" if ntype == 1 else "char"
        columns.append(XptColumn(name=name, label=label, type=ctype, length=nlng, offset=npos))

    nbytes = nvars * namestr_len
    pos += nbytes + ((80 - (nbytes % 80)) % 80)
    if not data[pos:pos + 80].startswith(_OBS_HEADER):
        raise ValueError(f"{path}: OBS header not found at expected offset {pos}")
    pos += 80
    obs = data[pos:]
    obs_len = sum(c.length for c in columns)
    rows: list[list[Any]] = []
    invalid_utf8: list[tuple[int, str, str, str]] = []
    if obs_len > 0 and obs:
        n = len(obs) // obs_len
        total = len(obs)
        # Drop trailing all-blank rows that belong to the final 80-byte padding.
        while n > 0 and (n - 1) * obs_len > total - 80:
            last = obs[(n - 1) * obs_len: n * obs_len]
            if last.strip(b" ") != b"":
                break
            n -= 1
        for r in range(n):
            rec = obs[r * obs_len: (r + 1) * obs_len]
            row: list[Any] = []
            xpt_row = r + 1
            for col in columns:
                cell = rec[col.offset: col.offset + col.length]
                if col.type == "num":
                    row.append(format_numeric(ibm_to_decimal(cell)))
                else:
                    text, valid = _decode_char(cell)
                    row.append(text)
                    if not valid:
                        raw_trimmed = cell.rstrip(b" ")
                        invalid_utf8.append((xpt_row, col.name, raw_trimmed.hex(), text))
            rows.append(row)

    return XptTable(
        dataset=dsname,
        label=dslabel,
        columns=columns,
        rows=rows,
        invalid_utf8=invalid_utf8,
    )


def read_xpt_rows(path: str | Path) -> tuple[list[str], list[list[Any]]]:
    """Convenience wrapper: return ``(column_names, rows)``."""
    table = read_xpt(path)
    return [c.name for c in table.columns], table.rows


def _main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: python xpt.py <file.xpt>", file=sys.stderr)
        return 2
    table = read_xpt(argv[1])
    print(f"dataset={table.dataset} rows={len(table.rows)} columns={len(table.columns)}")
    print("columns: " + ", ".join(f"{c.name}:{c.type}({c.length})" for c in table.columns))
    if table.invalid_utf8:
        print(f"invalid UTF-8 cells: {len(table.invalid_utf8)}")
        for item in table.invalid_utf8[:10]:
            print("  ", item)
    return 0


if __name__ == "__main__":
    raise SystemExit(_main(sys.argv))
