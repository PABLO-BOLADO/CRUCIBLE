"""``inspect.db``: a SQLite copy of a source package for people (docs/25 §6.3).

Tables: one per XPT dataset (all columns as text, plus ``xpt_row`` = 1-based row number in the
XPT), ``odm_itemdata``, ``odm_audit``, ``odm_signature``, ``queries``, ``attributes``, plus any
``extra_tables`` the set adds (B_poor ``defects``, C_massive ``injections``).

It is never the input of an expected outcome.
"""

from __future__ import annotations

import csv
from pathlib import Path
from typing import Mapping, Sequence

from ..determinism import sqlite_connect_new, sqlite_finalize
from .odm import iter_odm_item_data, iter_odm_signatures
from .xpt import read_xpt


def _num_text(v):
    if v is None:
        return None
    if isinstance(v, float) and v.is_integer():
        return str(int(v))
    return repr(v) if isinstance(v, float) else str(v)


def _create(con, name: str, cols: Sequence[str], pk: Sequence[str] | None = None) -> None:
    coldefs = ", ".join(f'"{c}" TEXT' if c not in ("xpt_row", "seq", "itemdata_seq", "row_no") else f'"{c}" INTEGER'
                        for c in cols)
    pkdef = f", PRIMARY KEY ({', '.join(chr(34) + c + chr(34) for c in pk)})" if pk else ""
    con.execute(f'CREATE TABLE "{name}" ({coldefs}{pkdef})')


def _insert(con, name: str, cols: Sequence[str], rows) -> None:
    q = f'INSERT INTO "{name}" ({", ".join(chr(34) + c + chr(34) for c in cols)}) VALUES ({", ".join("?" for _ in cols)})'
    con.executemany(q, rows)


def build_inspect_db(
    source_dir: Path,
    out_path: Path,
    extra_tables: Mapping[str, tuple[Sequence[str], Sequence[Sequence]]] | None = None,
) -> dict:
    """Build ``inspect.db`` from ``source_dir`` (``*.xpt``, ``odm.xml``, ``queries.csv``,
    ``attributes.csv``). Returns row counts per table."""
    source_dir = Path(source_dir)
    con = sqlite_connect_new(out_path)
    counts: dict[str, int] = {}
    for xpt in sorted(source_dir.glob("*.xpt")):
        meta, rows = read_xpt(xpt)
        name = meta["dataset"]
        cols = ["xpt_row"] + meta["columns"]
        _create(con, name, cols, pk=["xpt_row"])
        _insert(con, name, cols, (
            [i + 1] + [(_num_text(v) if t == "num" else v) for v, t in zip(r, meta["types"])]
            for i, r in enumerate(rows)
        ))
        counts[name] = len(rows)

    odm = source_dir / "odm.xml"
    item_cols = ["seq", "subject", "site", "event_oid", "event_rk", "form_oid", "form_rk", "ig_oid", "ig_rk",
                 "record_id", "item_oid", "transaction_type", "value", "is_null"]
    audit_cols = ["itemdata_seq", "user", "location", "datetime", "reason", "source_id"]
    sig_cols = ["seq", "level", "subject", "event_oid", "event_rk", "form_oid", "form_rk", "ig_oid", "ig_rk",
                "item_oid", "user", "location", "signature_ref", "datetime"]
    _create(con, "odm_itemdata", item_cols, pk=["seq"])
    _create(con, "odm_audit", audit_cols, pk=["itemdata_seq"])
    _create(con, "odm_signature", sig_cols, pk=["seq"])
    n_items = n_audit = n_sig = 0
    if odm.exists():
        batch_i, batch_a = [], []
        for d in iter_odm_item_data(odm):
            n_items += 1
            batch_i.append([n_items, d["subject"], d["site"], d["event"], d["event_rk"], d["form"], d["form_rk"],
                            d["ig"], d["ig_rk"], d["record_id"], d["item"], d["transaction_type"], d["value"],
                            "Y" if d["is_null"] else None])
            a = d["audit"]
            if a is not None:
                n_audit += 1
                batch_a.append([n_items, a["user"], a["location"], a["datetime"], a["reason"], a["source_id"]])
            if len(batch_i) >= 50000:
                _insert(con, "odm_itemdata", item_cols, batch_i)
                _insert(con, "odm_audit", audit_cols, batch_a)
                batch_i, batch_a = [], []
        _insert(con, "odm_itemdata", item_cols, batch_i)
        _insert(con, "odm_audit", audit_cols, batch_a)
        sigs = []
        for s in iter_odm_signatures(odm):
            n_sig += 1
            sigs.append([n_sig, s["level"], s.get("SubjectKey"), s.get("StudyEventOID"), s.get("StudyEventRepeatKey"),
                         s.get("FormOID"), s.get("FormRepeatKey"), s.get("ItemGroupOID"), s.get("ItemGroupRepeatKey"),
                         s.get("ItemOID"), s["user"], s["location"], s["signature_ref"], s["datetime"]])
        _insert(con, "odm_signature", sig_cols, sigs)
    counts.update(odm_itemdata=n_items, odm_audit=n_audit, odm_signature=n_sig)

    for name in ("queries", "attributes"):
        path = source_dir / f"{name}.csv"
        if not path.exists():
            continue
        with open(path, "r", encoding="utf-8", errors="backslashreplace", newline="") as fh:
            rdr = csv.reader(fh)
            header = next(rdr)
            rows = [[i + 1] + r for i, r in enumerate(rdr)]
        cols = ["row_no"] + header
        _create(con, name, cols, pk=["row_no"])
        _insert(con, name, cols, rows)
        counts[name] = len(rows)

    for name, (cols, rows) in sorted((extra_tables or {}).items()):
        _create(con, name, list(cols))
        _insert(con, name, list(cols), [list(r) for r in rows])
        counts[name] = len(rows)

    sqlite_finalize(con)
    return counts
