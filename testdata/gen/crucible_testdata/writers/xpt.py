"""SAS XPORT v5 writer (via pyreadstat) and a small reader (docs/25 §6.2, §7.3 rule 1).

Writer rules:

- XPT v5 limits are enforced, never silently fixed: dataset and variable names 1-8 characters
  (``[A-Z_][A-Z0-9_]*``), labels <= 40 characters, character values <= 200 bytes (UTF-8).
- Character values are written as UTF-8 bytes. ``None`` is written as an empty value.
- Numeric values are floats or ``None`` (SAS missing ``.``).
- After pyreadstat writes the file, every header date-time (``ddMMMyy:hh:mm:ss``) is overwritten
  with ``FIXED_TIME_SAS`` and the file is re-read with :func:`read_xpt` to check the round trip.

Reader: :func:`read_xpt` parses a single-member v5 file without pyreadstat, so that it can return
raw bytes (``raw=True``) for files that carry deliberate encoding defects (B_poor ``BP-03``).
Note the v5 format has no row count: trailing all-blank rows that fall in the final 80-byte padding
are indistinguishable from padding and are dropped (the same rule as other readers).
"""

from __future__ import annotations

import re
import struct
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable, Sequence

from ..determinism import FIXED_TIME_SAS

NAME_RE = re.compile(r"^[A-Z_][A-Z0-9_]{0,7}$")
MAX_LABEL = 40
MAX_CHAR_BYTES = 200
_SAS_DT_RE = re.compile(rb"\d{2}[A-Z]{3}\d{2}:\d{2}:\d{2}:\d{2}")
_OBS_HEADER = b"HEADER RECORD*******OBS     HEADER RECORD!!!!!!!"


class XptLimitError(ValueError):
    """A value breaks an XPT v5 limit."""


@dataclass(frozen=True)
class XptColumn:
    name: str
    label: str = ""
    type: str = "char"  # "char" | "num"

    def check(self) -> None:
        if not NAME_RE.match(self.name):
            raise XptLimitError(f"XPT v5 variable name {self.name!r} must match {NAME_RE.pattern}")
        if len(self.label) > MAX_LABEL:
            raise XptLimitError(f"XPT v5 label of {self.name} is {len(self.label)} > {MAX_LABEL} chars")
        if self.type not in ("char", "num"):
            raise XptLimitError(f"unknown column type {self.type!r}")


def check_dataset_name(name: str) -> None:
    if not NAME_RE.match(name):
        raise XptLimitError(f"XPT v5 dataset name {name!r} must match {NAME_RE.pattern}")


def write_xpt(
    path: Path,
    dataset: str,
    columns: Sequence[XptColumn],
    rows: Iterable[Sequence[Any]],
    file_label: str = "",
) -> int:
    """Write one dataset as XPT v5. Returns the number of rows written."""
    import numpy as np
    import pandas as pd
    import pyreadstat

    check_dataset_name(dataset)
    if len(file_label) > MAX_LABEL:
        raise XptLimitError("dataset label longer than 40 characters")
    names = [c.name for c in columns]
    if len(set(names)) != len(names):
        raise XptLimitError("duplicate column names")
    for c in columns:
        c.check()

    data: dict[str, list] = {c.name: [] for c in columns}
    n = 0
    for r in rows:
        if len(r) != len(columns):
            raise ValueError(f"row {n} has {len(r)} values, expected {len(columns)}")
        for c, v in zip(columns, r):
            if c.type == "char":
                s = "" if v is None else str(v)
                if len(s.encode("utf-8")) > MAX_CHAR_BYTES:
                    raise XptLimitError(f"{dataset}.{c.name} row {n}: value longer than 200 bytes")
                data[c.name].append(s)
            else:
                data[c.name].append(np.nan if v is None else float(v))
        n += 1

    df = pd.DataFrame(
        {
            c.name: pd.Series(data[c.name], dtype=object if c.type == "char" else "float64")
            for c in columns
        }
    )
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    if n == 0:
        # pyreadstat cannot infer a character width from zero rows: write one blank row and cut it.
        _write_zero_rows(path, dataset, columns, file_label)
    else:
        pyreadstat.write_xport(
            df,
            str(path),
            file_label=file_label,
            column_labels=[c.label for c in columns],
            table_name=dataset,
            file_format_version=5,
        )
    fix_header_times(path)
    meta, back = read_xpt(path)
    if meta["dataset"] != dataset or len(back) != n or meta["columns"] != names:
        raise RuntimeError(f"XPT round trip failed for {path}")
    return n


def _write_zero_rows(path: Path, dataset: str, columns: Sequence[XptColumn], file_label: str) -> None:
    import numpy as np
    import pandas as pd
    import pyreadstat

    df = pd.DataFrame(
        {c.name: pd.Series([" " if c.type == "char" else np.nan], dtype=object if c.type == "char" else "float64") for c in columns}
    )
    pyreadstat.write_xport(df, str(path), file_label=file_label, column_labels=[c.label for c in columns],
                           table_name=dataset, file_format_version=5)
    raw = path.read_bytes()
    i = raw.index(_OBS_HEADER) + 80
    path.write_bytes(raw[:i])


def fix_header_times(path: Path) -> None:
    """Overwrite every header date-time with FIXED_TIME_SAS (in place)."""
    raw = Path(path).read_bytes()
    i = raw.find(_OBS_HEADER)
    if i < 0:
        raise ValueError(f"{path}: no OBS header record")
    head = _SAS_DT_RE.sub(FIXED_TIME_SAS.encode("ascii"), raw[:i])
    Path(path).write_bytes(head + raw[i:])


# --------------------------------------------------------------------------------------------
# reader
# --------------------------------------------------------------------------------------------
def _ibm_to_float(b: bytes) -> float | None:
    b = b.ljust(8, b"\x00")
    if b[1:] == b"\x00" * 7 and (b[0:1] in (b".", b"_") or 65 <= b[0] <= 90):
        return None  # SAS missing value
    hi, lo = struct.unpack(">II", b)
    sign = -1.0 if hi & 0x80000000 else 1.0
    exponent = (hi >> 24) & 0x7F
    mantissa = ((hi & 0x00FFFFFF) << 32) | lo
    if mantissa == 0:
        return 0.0
    return sign * (mantissa / float(1 << 56)) * (16.0 ** (exponent - 64))


def xpt_row_count(path: Path) -> int:
    """Row count of a single-member XPT v5 file without reading the observations into memory."""
    import os

    with open(path, "rb") as fh:
        head = fh.read(80 * 8)
        namestr_len = int(head[240 + 74:240 + 78])
        nvars = int(head[80 * 7 + 54:80 * 7 + 58])
        fh.seek(80 * 8)
        ns = fh.read(nvars * namestr_len)
        obs_len = sum(struct.unpack(">h", ns[k * namestr_len + 4:k * namestr_len + 6])[0] for k in range(nvars))
        nbytes = nvars * namestr_len
        start = 80 * 8 + nbytes + ((80 - nbytes % 80) % 80) + 80
        total = os.path.getsize(path) - start
        if obs_len <= 0 or total <= 0:
            return 0
        n = total // obs_len
        while n > 0 and (n - 1) * obs_len > total - 80:
            fh.seek(start + (n - 1) * obs_len)
            if fh.read(obs_len).strip(b" ") != b"":
                break
            n -= 1
        return n


def read_xpt(path: Path, raw: bool = False) -> tuple[dict, list[list]]:
    """Read a single-member XPT v5 file.

    Returns ``(meta, rows)``; ``meta`` has ``dataset``, ``label``, ``columns``, ``labels``,
    ``types``. Character values are ``bytes`` (right-trimmed) when ``raw`` is true, otherwise
    UTF-8 text (undecodable bytes shown with backslash escapes)."""
    data = Path(path).read_bytes()
    if not data.startswith(b"HEADER RECORD*******LIBRARY HEADER RECORD!!!!!!!"):
        raise ValueError(f"{path}: not an XPT v5 file")
    pos = 80 * 3
    member = data[pos:pos + 80]
    if not member.startswith(b"HEADER RECORD*******MEMBER  HEADER RECORD"):
        raise ValueError(f"{path}: no member header")
    namestr_len = int(member[74:78])
    pos += 80 * 2  # member header + descriptor header
    dsname = data[pos + 8:pos + 16].decode("ascii").strip()
    pos += 80
    dslabel = data[pos + 32:pos + 72].decode("utf-8", "backslashreplace").rstrip()
    pos += 80
    nhdr = data[pos:pos + 80]
    if not nhdr.startswith(b"HEADER RECORD*******NAMESTR HEADER RECORD"):
        raise ValueError(f"{path}: no NAMESTR header")
    nvars = int(nhdr[54:58])
    pos += 80
    cols, labels, types, lens, offs = [], [], [], [], []
    for k in range(nvars):
        ns = data[pos + k * namestr_len: pos + (k + 1) * namestr_len]
        ntype, _, nlng, _ = struct.unpack(">hhhh", ns[0:8])
        cols.append(ns[8:16].decode("ascii").strip())
        labels.append(ns[16:56].decode("utf-8", "backslashreplace").rstrip())
        npos = struct.unpack(">i", ns[84:88])[0]
        types.append("num" if ntype == 1 else "char")
        lens.append(nlng)
        offs.append(npos)
    nbytes = nvars * namestr_len
    pos += nbytes + ((80 - nbytes % 80) % 80)
    if not data[pos:pos + 80].startswith(_OBS_HEADER):
        raise ValueError(f"{path}: no OBS header at the expected position (truncated?)")
    pos += 80
    obs = data[pos:]
    obs_len = sum(lens)
    rows: list[list] = []
    if obs_len > 0:
        n = len(obs) // obs_len
        total = len(obs)
        while n > 0 and (n - 1) * obs_len > total - 80 and obs[(n - 1) * obs_len:n * obs_len].strip(b" ") == b"":
            n -= 1
        for r in range(n):
            rec = obs[r * obs_len:(r + 1) * obs_len]
            row = []
            for t, ln, off in zip(types, lens, offs):
                cell = rec[off:off + ln]
                if t == "num":
                    row.append(_ibm_to_float(cell))
                else:
                    b = cell.rstrip(b" ")
                    row.append(b if raw else b.decode("utf-8", "backslashreplace"))
            rows.append(row)
    meta = {"dataset": dsname, "label": dslabel, "columns": cols, "labels": labels, "types": types}
    return meta, rows
