"""The ``vault.db`` schema (docs/25 §2.8) and low-level helpers.

One table per level of the casebook hierarchy; all keys as text, sequences as integers. It is the
readback target of the test double, not a model of the vendor's storage.

Additions to the §2.8 table (CRUCIBLE test-double bookkeeping, documented in vaultsim/README.md):

- ``load_no`` on hierarchy rows, attributes and queries: which load wrote the row (NULL = entered
  in the target, e.g. pre-existing casebooks). Lets rules and readback tell loaded from "only in V".
- ``attribute.object_key``: the level key as one string (``keys.make_key``), the table key.
- ``vault_audit.object_level``.
- ``load_log`` columns ``started``, ``finished``, ``rules``, ``inject_sha256``.
- table ``load_report``: the listings of each load (``Failed_Skipped``, ``Orphaned``,
  ``Failed-Parent``), read by ``vaultsim report``.
- ``meta`` keys ``cde_json`` (the design, so a load needs no ``--design``) and ``clock`` (the
  deterministic logical clock: every operation advances it by one minute).
"""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import sqlite3
from pathlib import Path
from typing import Iterable

from .keys import make_key

FIXED_TIME_ISO = "2026-01-01T00:00:00Z"
PROVENANCE = ("source_system", "source_id", "source_user", "source_type", "source_created")
MIGRATION_USER = "cdms.migration.user"
SYSTEM_USER = "system"
MAX_LOADS = 7
MAX_BYTES = 100 * 1024**3

_PROV = ", ".join(f"{c} TEXT" for c in PROVENANCE)
_K_SUBJ = "site TEXT NOT NULL, subject TEXT NOT NULL"
_K_EG = _K_SUBJ + ", event_group TEXT NOT NULL, event_group_seq INTEGER NOT NULL"
_K_EV = _K_EG + ", event TEXT NOT NULL"
_K_FORM = _K_EV + ", form TEXT NOT NULL, form_seq INTEGER NOT NULL"
_K_IG = _K_FORM + ", item_group TEXT NOT NULL, item_group_seq INTEGER NOT NULL"
_K_ITEM = _K_IG + ", item TEXT NOT NULL"
_KEYCOLS = ("site TEXT, subject TEXT, event_group TEXT, event_group_seq INTEGER, event TEXT, form TEXT, "
            "form_seq INTEGER, item_group TEXT, item_group_seq INTEGER, item TEXT")

SCHEMA = [
    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT)",
    "CREATE TABLE site (site TEXT PRIMARY KEY, name TEXT, country TEXT, tz TEXT)",
    f"CREATE TABLE subject ({_K_SUBJ}, status TEXT, {_PROV}, load_no INTEGER, PRIMARY KEY (site, subject))",
    f"CREATE TABLE event_group ({_K_EG}, load_no INTEGER, "
    "PRIMARY KEY (site, subject, event_group, event_group_seq))",
    f"CREATE TABLE event ({_K_EV}, event_date TEXT, did_not_occur INTEGER NOT NULL DEFAULT 0, dno_reason TEXT, "
    "load_no INTEGER, PRIMARY KEY (site, subject, event_group, event_group_seq, event))",
    f"CREATE TABLE form ({_K_FORM}, status TEXT, {_PROV}, load_no INTEGER, "
    "PRIMARY KEY (site, subject, event_group, event_group_seq, event, form, form_seq))",
    f"CREATE TABLE item_group ({_K_IG}, load_no INTEGER, PRIMARY KEY (site, subject, event_group, "
    "event_group_seq, event, form, form_seq, item_group, item_group_seq))",
    f"CREATE TABLE item ({_K_ITEM}, value TEXT, unit TEXT, written_by TEXT NOT NULL, {_PROV}, load_no INTEGER, "
    "PRIMARY KEY (site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
    "item_group_seq, item))",
    f"CREATE TABLE attribute (object_key TEXT NOT NULL, attribute TEXT NOT NULL, level TEXT NOT NULL, {_KEYCOLS}, "
    "value TEXT, load_no INTEGER, PRIMARY KEY (object_key, attribute))",
    f"CREATE TABLE query (query_id TEXT PRIMARY KEY, level TEXT NOT NULL, {_KEYCOLS}, status TEXT NOT NULL, "
    "origin TEXT NOT NULL, rule_id TEXT, load_no INTEGER)",
    "CREATE TABLE query_message (query_id TEXT NOT NULL, seq INTEGER NOT NULL, status TEXT NOT NULL, text TEXT, "
    "time_local TEXT, user TEXT, PRIMARY KEY (query_id, seq))",
    "CREATE TABLE vault_audit (seq INTEGER PRIMARY KEY, time TEXT NOT NULL, user TEXT NOT NULL, "
    "object_level TEXT NOT NULL, object_key TEXT NOT NULL, action TEXT NOT NULL, old TEXT, new TEXT, reason TEXT)",
    "CREATE TABLE load_log (load_no INTEGER PRIMARY KEY, package_hash TEXT NOT NULL, started TEXT, finished TEXT, "
    "rules TEXT, inject_sha256 TEXT, counts TEXT, bytes INTEGER)",
    "CREATE TABLE load_report (load_no INTEGER NOT NULL, sheet TEXT NOT NULL, seq INTEGER NOT NULL, "
    "object_level TEXT, object_key TEXT, reason TEXT, detail TEXT, PRIMARY KEY (load_no, sheet, seq))",
]


def connect(path: Path) -> sqlite3.Connection:
    con = sqlite3.connect(str(path))
    con.row_factory = sqlite3.Row
    return con


def create_vault(path: Path, design_json_text: str, sites: Iterable[dict], study: str,
                 casebook_version: str, generated_at: str = FIXED_TIME_ISO, label: str | None = None
                 ) -> sqlite3.Connection:
    """Create an empty vault instance (``vaultsim init``). Returns an open connection; callers
    finish with :func:`finalize`."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        path.unlink()
    con = connect(path)
    con.execute("PRAGMA page_size=4096")
    con.execute("PRAGMA journal_mode=DELETE")
    for ddl in SCHEMA:
        con.execute(ddl)
    cde_sha = hashlib.sha256(design_json_text.encode("utf-8")).hexdigest()
    meta = {
        "study": study,
        "study_label": label or study,
        "casebook_version": casebook_version,
        "cde_sha256": cde_sha,
        "cde_json": design_json_text,
        "generated_at": generated_at,
        "clock": generated_at,
        "vaultsim_schema": "1",
    }
    con.executemany("INSERT INTO meta (key, value) VALUES (?, ?)", sorted(meta.items()))
    con.executemany("INSERT INTO site (site, name, country, tz) VALUES (:site, :name, :country, :tz)",
                    [dict(s) for s in sorted(sites, key=lambda s: s["site"])])
    return con


def finalize(con: sqlite3.Connection) -> None:
    con.commit()
    con.execute("VACUUM")
    con.close()


def meta_get(con, key: str) -> str | None:
    r = con.execute("SELECT value FROM meta WHERE key = ?", (key,)).fetchone()
    return None if r is None else r[0]


def meta_set(con, key: str, value: str) -> None:
    con.execute("INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                (key, value))


def tick(con, minutes: int = 1) -> str:
    """Advance the logical clock and return the new UTC time (ISO, Z)."""
    cur = dt.datetime.strptime(meta_get(con, "clock"), "%Y-%m-%dT%H:%M:%SZ")
    new = (cur + dt.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%SZ")
    meta_set(con, "clock", new)
    return new


def local_time(con, site: str, utc_iso: str) -> str:
    """UTC ISO time -> local time of the site's time zone, ISO without offset (docs/23 §4.1)."""
    from zoneinfo import ZoneInfo

    tz = con.execute("SELECT tz FROM site WHERE site = ?", (site,)).fetchone()
    t = dt.datetime.strptime(utc_iso, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=dt.timezone.utc)
    if tz is None or not tz[0]:
        return t.strftime("%Y-%m-%dT%H:%M:%S")
    return t.astimezone(ZoneInfo(tz[0])).strftime("%Y-%m-%dT%H:%M:%S")


def audit(con, time: str, user: str, parts: tuple, action: str, old=None, new=None, reason=None) -> None:
    from .keys import level_of

    n = con.execute("SELECT COALESCE(MAX(seq), 0) + 1 FROM vault_audit").fetchone()[0]
    con.execute(
        "INSERT INTO vault_audit (seq, time, user, object_level, object_key, action, old, new, reason) "
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        (n, time, user, level_of(parts), make_key(*parts), action, old, new, reason),
    )


def design_json(con) -> str:
    return meta_get(con, "cde_json")


def counts(con) -> dict:
    """Row counts per hierarchy level and per kind (used by EXPECTED.json and tests)."""
    q = lambda sql, *a: con.execute(sql, a).fetchone()[0]  # noqa: E731
    return {
        "sites": q("SELECT COUNT(*) FROM site"),
        "subjects": q("SELECT COUNT(*) FROM subject"),
        "event_groups": q("SELECT COUNT(*) FROM event_group"),
        "events": q("SELECT COUNT(*) FROM event"),
        "events_occurred": q("SELECT COUNT(*) FROM event WHERE did_not_occur = 0"),
        "events_dno": q("SELECT COUNT(*) FROM event WHERE did_not_occur = 1"),
        "forms": q("SELECT COUNT(*) FROM form"),
        "item_groups": q("SELECT COUNT(*) FROM item_group"),
        "item_values": q("SELECT COUNT(*) FROM item"),
        "forms_by_name": {r[0]: r[1] for r in con.execute(
            "SELECT form, COUNT(*) FROM form GROUP BY form ORDER BY form")},
        "item_groups_by_name": {r[0]: r[1] for r in con.execute(
            "SELECT item_group, COUNT(*) FROM item_group GROUP BY item_group ORDER BY item_group")},
        "item_values_by_written_by": {r[0]: r[1] for r in con.execute(
            "SELECT written_by, COUNT(*) FROM item GROUP BY written_by ORDER BY written_by")},
        "attributes": {r[0]: r[1] for r in con.execute(
            "SELECT attribute, COUNT(*) FROM attribute GROUP BY attribute ORDER BY attribute")},
        "queries_by_origin": {r[0]: r[1] for r in con.execute(
            "SELECT origin, COUNT(*) FROM query GROUP BY origin ORDER BY origin")},
        "query_messages": q("SELECT COUNT(*) FROM query_message"),
        "audit_entries": q("SELECT COUNT(*) FROM vault_audit"),
        "loads": q("SELECT COUNT(*) FROM load_log"),
    }


def canonical_counts_json(con) -> str:
    return json.dumps(counts(con), sort_keys=True)
