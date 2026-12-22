"""``vaultsim snapshot``: per-casebook hash snapshot of a vault (docs/25 §2.9, H-253).

One SHA-256 per casebook (site, subject) over its canonical dump: the subject row, its event groups,
events, forms, item groups, items, attributes, queries and query messages, every column, rows in key order
(docs/25 §7.3: text as UTF-8, NULL as JSON null, integers as integers). The design version is reported
next to the hashes, not inside them: a design change moves every casebook to the new version without
changing any stored value (docs/23 §3.6), so it must not change a casebook hash.

``root`` = SHA-256 over the sorted lines ``<site>|<subject> <hash>\\n``.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from . import db as vdb

_TABLES = ("subject", "event_group", "event", "form", "item_group", "item")


def _cols(con, table: str) -> list[str]:
    return [r[1] for r in con.execute(f"PRAGMA table_info({table})")]


def casebook_hashes(con) -> dict[str, str]:
    """``{"<site>|<subject>": sha256}`` for every casebook of the vault."""
    hashers: dict[tuple, "hashlib._Hash"] = {}
    for site, subj in con.execute("SELECT site, subject FROM subject ORDER BY site, subject"):
        hashers[(site, subj)] = hashlib.sha256()

    def feed(table: str, sql: str, key_idx=(0, 1)) -> None:
        for row in con.execute(sql):
            k = (row[key_idx[0]], row[key_idx[1]])
            h = hashers.get(k)
            if h is None:  # rows of a subject without a subject row (never written by vaultsim)
                h = hashers[k] = hashlib.sha256()
            h.update(table.encode() + b"\t" + json.dumps(list(row), ensure_ascii=False).encode("utf-8") + b"\n")

    for t in _TABLES:
        cols = _cols(con, t)
        key = [c for c in ("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                           "item_group", "item_group_seq", "item") if c in cols]
        feed(t, f"SELECT {', '.join(cols)} FROM {t} ORDER BY {', '.join(key)}")
    acols = _cols(con, "attribute")
    order = ["site", "subject"] + [c for c in acols if c not in ("site", "subject")]
    feed("attribute", f"SELECT {', '.join(order)} FROM attribute WHERE subject IS NOT NULL "
                      "ORDER BY site, subject, object_key, attribute")
    qcols = _cols(con, "query")
    order = ["site", "subject"] + [c for c in qcols if c not in ("site", "subject")]
    feed("query", f"SELECT {', '.join(order)} FROM query WHERE subject IS NOT NULL ORDER BY site, subject, query_id")
    mcols = ["q.site", "q.subject"] + [f"m.{c}" for c in _cols(con, "query_message")]
    feed("query_message", f"SELECT {', '.join(mcols)} FROM query_message m JOIN query q ON q.query_id = m.query_id "
                          "WHERE q.subject IS NOT NULL ORDER BY q.site, q.subject, m.query_id, m.seq")
    return {f"{s}|{u}": h.hexdigest() for (s, u), h in sorted(hashers.items())}


def root_of(hashes: dict[str, str]) -> str:
    text = "".join(f"{k} {v}\n" for k, v in sorted(hashes.items()))
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def snapshot(db_path: Path) -> dict:
    con = vdb.connect(Path(db_path))
    try:
        hashes = casebook_hashes(con)
        return {"study": vdb.meta_get(con, "study"), "casebook_version": vdb.meta_get(con, "casebook_version"),
                "casebooks": len(hashes), "root": root_of(hashes), "hashes": hashes}
    finally:
        con.close()


def compare(before: dict, after: dict) -> dict:
    """Casebooks added, changed and unchanged between two snapshots (removed ones are listed too)."""
    b, a = before["hashes"], after["hashes"]
    return {"added": sorted(set(a) - set(b)), "removed": sorted(set(b) - set(a)),
            "changed": sorted(k for k in set(a) & set(b) if a[k] != b[k]),
            "unchanged": sorted(k for k in set(a) & set(b) if a[k] == b[k])}
