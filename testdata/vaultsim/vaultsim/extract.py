"""``vaultsim extract``: study-data-extract double (S15 job type; layout ⚠️ CRUCIBLE's own).

Writes into ``out_dir``:

- ``<FORM>.csv`` for every form of the design: the full structural key, then one column per item
  (derived items included) in design order, ``<ITEM>__UNIT`` after each unit item. One row per
  item-group record; rows in key order (sequences numeric).
- ``events.csv``: key to the event, ``event_date``, ``did_not_occur``, ``dno_reason``.
- ``queries.csv``: one row per message, with ``origin`` (migrated, system, site) and ``rule_id``.
- ``attributes.csv``: level, key, attribute, value.
- ``audit_export.csv``: the vault audit trail (audit-trail-export double), with the provenance
  fields of the object when it has them (S13).

Everything the vault holds is exported, including "only in V" data (pre-existing casebooks);
the ``load_no`` column is **not** exported (a real extract has no such column).
"""

from __future__ import annotations

import csv
import io
from collections import OrderedDict
from pathlib import Path

from . import db as vdb
from .design import Design
from .keys import KEY_FIELDS, parse_key
from .template import UNIT_SUFFIX

_KEY9 = list(KEY_FIELDS[:9])


def _csv_bytes(header, rows) -> tuple[bytes, int]:
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(header)
    n = 0
    for r in rows:
        w.writerow(["" if v is None else v for v in r])
        n += 1
    return buf.getvalue().encode("utf-8"), n


def extract_filestream(db_path: Path) -> tuple[OrderedDict[str, bytes], dict]:
    """Build the study-data extract in memory: ``({name: bytes}, counts)``.

    Same names, order and bytes as the legacy file mode (``extract``); nothing is written
    to disk. Used by ``extract --stdout`` and by the HTTP front of the test double.
    """
    con = vdb.connect(db_path)
    files: "OrderedDict[str, bytes]" = OrderedDict()
    counts = {}
    try:
        design = Design.from_json_text(vdb.design_json(con))
        order = ("site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq")
        for f in design.forms:
            cols = []
            for ig in f.item_groups:
                for it in ig.items:
                    cols.append(it.name)
                    if it.type == "unit":
                        cols.append(it.name + UNIT_SUFFIX)
            igs = con.execute(f"SELECT {order} FROM item_group WHERE form = ? ORDER BY {order}", (f.name,)).fetchall()
            values: dict = {}
            for r in con.execute(f"SELECT {order}, item, value, unit FROM item WHERE form = ?", (f.name,)):
                k = tuple(r[:9])
                values.setdefault(k, {})[r[9]] = (r[10], r[11])
            rows = []
            for ig in igs:
                k = tuple(ig)
                v = values.get(k, {})
                row = list(k)
                for c in cols:
                    if c.endswith(UNIT_SUFFIX):
                        row.append(v.get(c[:-len(UNIT_SUFFIX)], (None, None))[1])
                    else:
                        row.append(v.get(c, (None, None))[0])
                rows.append(row)
            data, n = _csv_bytes(_KEY9 + cols, rows)
            files[f"{f.name}.csv"] = data
            counts[f"{f.name}.csv"] = n
        ev = con.execute("SELECT site, subject, event_group, event_group_seq, event, event_date, "
                         "CASE did_not_occur WHEN 1 THEN 'true' ELSE 'false' END, dno_reason FROM event "
                         "ORDER BY site, subject, event_group, event_group_seq, event").fetchall()
        data, n = _csv_bytes(
            ["site", "subject", "event_group", "event_group_seq", "event", "event_date",
             "did_not_occur", "dno_reason"], [tuple(r) for r in ev])
        files["events.csv"] = data
        counts["events.csv"] = n
        q = con.execute(
            "SELECT q.query_id, q.origin, q.rule_id, q.level, q.site, q.subject, q.event_group, q.event_group_seq, "
            "q.event, q.form, q.form_seq, q.item_group, q.item_group_seq, q.item, q.status, m.seq, m.status, m.text, "
            "m.time_local, m.user FROM query q JOIN query_message m ON m.query_id = q.query_id "
            "ORDER BY q.query_id, m.seq").fetchall()
        data, n = _csv_bytes(
            ["query_id", "origin", "rule_id", "level", *KEY_FIELDS, "query_status", "msg_seq", "msg_status", "text",
             "time_local", "user"], [tuple(r) for r in q])
        files["queries.csv"] = data
        counts["queries.csv"] = n
        a = con.execute(f"SELECT level, {', '.join(KEY_FIELDS)}, attribute, value FROM attribute "
                        "ORDER BY object_key, attribute").fetchall()
        data, n = _csv_bytes(["level", *KEY_FIELDS, "attribute", "value"], [tuple(r) for r in a])
        files["attributes.csv"] = data
        counts["attributes.csv"] = n

        prov_cache: dict = {}

        def prov(level: str, key: str):
            if level not in ("subject", "form", "item"):
                return (None,) * 5
            if (level, key) not in prov_cache:
                parts = parse_key(key)
                cols = KEY_FIELDS[:len(parts)]
                r = con.execute(f"SELECT {', '.join(vdb.PROVENANCE)} FROM {level} WHERE " +
                                " AND ".join(f"{c} = ?" for c in cols), parts).fetchone()
                prov_cache[(level, key)] = tuple(r) if r else (None,) * 5
            return prov_cache[(level, key)]

        au = con.execute("SELECT seq, time, user, object_level, object_key, action, old, new, reason FROM vault_audit "
                         "ORDER BY seq").fetchall()
        data, n = _csv_bytes(
            ["seq", "time", "user", "object_level", "object_key", "action", "old", "new", "reason",
             *vdb.PROVENANCE], (tuple(r) + prov(r[3], r[4]) for r in au))
        files["audit_export.csv"] = data
        counts["audit_export.csv"] = n
        return files, counts
    finally:
        con.close()


def extract_files(db_path: Path) -> OrderedDict[str, bytes]:
    """The study-data extract in memory: ``{name: bytes}`` in the order of the design."""
    files, _ = extract_filestream(db_path)
    return files


def extract(db_path: Path, out_dir: Path) -> dict:
    """[legacy] Write the study-data extract as CSV files into ``out_dir``."""
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    files, counts = extract_filestream(db_path)
    for name, data in files.items():
        (out_dir / name).write_bytes(data)
    return counts
