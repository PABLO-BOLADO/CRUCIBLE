"""Determinism rules (docs/25 §7.3).

1. Fixed time: every timestamp a format requires is ``FIXED_TIME`` (2026-01-01T00:00:00Z).
2. Fixed order: callers pass rows/elements already in canonical order; JSON keys are written in
   the order given (dicts are ordered) or sorted for JCS.
3. SQLite: written once, then ``VACUUM``; hashed through ``sqlite_canonical_dump``.
4. Text: UTF-8 without BOM, LF line endings (``write_text``/``write_csv`` enforce it).
"""

from __future__ import annotations

import csv
import datetime as _dt
import hashlib
import io
import json
import sqlite3
from pathlib import Path
from typing import Any, Iterable, Sequence

FIXED_TIME = _dt.datetime(2026, 1, 1, 0, 0, 0, tzinfo=_dt.timezone.utc)
FIXED_TIME_ISO = "2026-01-01T00:00:00Z"
#: SAS XPT header form of FIXED_TIME (ddMMMyy:hh:mm:ss)
FIXED_TIME_SAS = "01JAN26:00:00:00"


# --------------------------------------------------------------------------------------------
# hashing
# --------------------------------------------------------------------------------------------
def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# --------------------------------------------------------------------------------------------
# text / JSON / CSV
# --------------------------------------------------------------------------------------------
def write_bytes(path: Path, data: bytes) -> None:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "wb") as fh:
        fh.write(data)


def write_text(path: Path, text: str) -> None:
    """UTF-8, no BOM, LF only."""
    if "\r" in text:
        text = text.replace("\r\n", "\n")
    write_bytes(path, text.encode("utf-8"))


def _check_no_float(obj: Any, where: str = "$") -> None:
    if isinstance(obj, float):
        raise TypeError(f"floating-point number at {where}; use an integer or a decimal string")
    if isinstance(obj, dict):
        for k, v in obj.items():
            _check_no_float(v, f"{where}.{k}")
    elif isinstance(obj, (list, tuple)):
        for i, v in enumerate(obj):
            _check_no_float(v, f"{where}[{i}]")


def json_text(obj: Any, allow_float: bool = False) -> str:
    """Pretty JSON in the key order given, 2-space indent, LF, trailing newline."""
    if not allow_float:
        _check_no_float(obj)
    return json.dumps(obj, ensure_ascii=False, indent=2, allow_nan=False) + "\n"


def write_json(path: Path, obj: Any, allow_float: bool = False) -> None:
    write_text(path, json_text(obj, allow_float=allow_float))


def jcs(obj: Any) -> bytes:
    """RFC 8785 JSON Canonicalization Scheme for documents made of strings, integers, booleans,
    nulls, arrays and objects (no floats: the design files carry none, so number serialisation
    is the integer form, which is what JCS prescribes for them)."""
    _check_no_float(obj)

    def key_utf16(k: str):
        return k.encode("utf-16-be")

    def enc(o: Any) -> str:
        if isinstance(o, dict):
            items = sorted(o.items(), key=lambda kv: key_utf16(kv[0]))
            return "{" + ",".join(json.dumps(k, ensure_ascii=False) + ":" + enc(v) for k, v in items) + "}"
        if isinstance(o, (list, tuple)):
            return "[" + ",".join(enc(v) for v in o) + "]"
        if isinstance(o, bool) or o is None:
            return json.dumps(o)
        if isinstance(o, int):
            if abs(o) > 2**53:
                raise ValueError("integer outside the IEEE-754 safe range")
            return str(o)
        if isinstance(o, str):
            return json.dumps(o, ensure_ascii=False)
        raise TypeError(f"unsupported type {type(o)!r}")

    return enc(obj).encode("utf-8")


def jcs_sha256(obj: Any) -> str:
    return sha256_bytes(jcs(obj))


def csv_text(header: Sequence[str], rows: Iterable[Sequence[Any]]) -> str:
    """RFC 4180 quoting (minimal), comma, LF line endings. ``None`` -> empty field."""
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n", quoting=csv.QUOTE_MINIMAL)
    w.writerow(header)
    for r in rows:
        w.writerow(["" if v is None else v for v in r])
    return buf.getvalue()


def write_csv(path: Path, header: Sequence[str], rows: Iterable[Sequence[Any]]) -> int:
    """Write a CSV and return the number of data rows."""
    rows = list(rows)
    write_text(path, csv_text(header, rows))
    return len(rows)


def count_csv_rows(path: Path) -> int:
    with open(path, "r", encoding="utf-8", newline="") as fh:
        return max(0, sum(1 for _ in csv.reader(fh)) - 1)


# --------------------------------------------------------------------------------------------
# SQLite
# --------------------------------------------------------------------------------------------
def sqlite_connect_new(path: Path) -> sqlite3.Connection:
    """Create a fresh SQLite file with fixed settings (page size, no WAL)."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        path.unlink()
    con = sqlite3.connect(str(path))
    con.execute("PRAGMA page_size=4096")
    con.execute("PRAGMA journal_mode=DELETE")
    con.execute("PRAGMA encoding='UTF-8'")
    return con


def sqlite_finalize(con: sqlite3.Connection) -> None:
    """Commit, VACUUM and close (§7.3 rule 3)."""
    con.commit()
    con.execute("VACUUM")
    con.close()


def _canon_value(v: Any) -> Any:
    if v is None:
        return None
    if isinstance(v, bytes):
        return "x'" + v.hex() + "'"
    if isinstance(v, float):
        return repr(v)
    return str(v)


def iter_sqlite_canonical_dump(path: Path):
    """Lines (``str``, LF-terminated) of the canonical dump, streamed: schema objects sorted by
    (type, name); tables in name order; rows in primary-key order (all columns when there is no
    declared key); every value as UTF-8 text, ``NULL`` as JSON null. One JSON array per line."""
    con = sqlite3.connect(f"file:{Path(path).as_posix()}?mode=ro", uri=True)
    try:
        objs = con.execute(
            "SELECT type, name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' "
            "AND sql IS NOT NULL ORDER BY type, name"
        ).fetchall()
        for typ, name, sql in objs:
            yield json.dumps(["schema", typ, name, " ".join(sql.split())], ensure_ascii=False) + "\n"
        tables = [n for t, n, _ in objs if t == "table"]
        for t in sorted(tables):
            info = con.execute(f'PRAGMA table_info("{t}")').fetchall()
            cols = [r[1] for r in info]
            pk = [r[1] for r in sorted((r for r in info if r[5] > 0), key=lambda r: r[5])]
            order = pk or cols
            yield json.dumps(["table", t, cols], ensure_ascii=False) + "\n"
            q = 'SELECT {} FROM "{}" ORDER BY {}'.format(
                ", ".join(f'"{c}"' for c in cols), t, ", ".join(f'"{c}"' for c in order)
            )
            for row in con.execute(q):
                yield json.dumps([_canon_value(v) for v in row], ensure_ascii=False) + "\n"
    finally:
        con.close()


def sqlite_canonical_dump(path: Path) -> bytes:
    """The canonical dump as bytes (see :func:`iter_sqlite_canonical_dump`)."""
    out = io.StringIO()
    for line in iter_sqlite_canonical_dump(path):
        out.write(line)
    return out.getvalue().encode("utf-8")


def sqlite_dump_sha256(path: Path) -> str:
    """SHA-256 of the canonical dump, hashed while streaming (large files, e.g. C_massive's inspect.db)."""
    h = hashlib.sha256()
    buf: list[str] = []
    size = 0
    for line in iter_sqlite_canonical_dump(path):
        buf.append(line)
        size += len(line)
        if size >= 1 << 20:
            h.update("".join(buf).encode("utf-8"))
            buf, size = [], 0
    h.update("".join(buf).encode("utf-8"))
    return h.hexdigest()


def remove_tree(path: Path) -> None:
    """Delete a folder tree (used before regenerating a set)."""
    import shutil
    import time

    path = Path(path)
    for _ in range(5):
        if not path.exists():
            return
        try:
            shutil.rmtree(path)
            return
        except PermissionError:  # sync clients (OneDrive) hold folders briefly
            time.sleep(0.5)
    # last resort: delete every file and keep the (empty) folders; manifests list files only
    for p in sorted(path.rglob("*"), reverse=True):
        if p.is_file():
            p.unlink()
        else:
            try:
                p.rmdir()
            except OSError:
                pass
