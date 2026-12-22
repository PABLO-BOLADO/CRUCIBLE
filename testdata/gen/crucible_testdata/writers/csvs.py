"""Legacy ``queries.csv`` and ``attributes.csv`` of a source package (docs/25 §6.2), and the
``package.json`` description.

Both CSVs: UTF-8, comma, RFC 4180 minimal quoting, LF. Rows are written in the order given;
callers pass them in canonical order (use :func:`query_sort_key` / :func:`attribute_sort_key`).
"""

from __future__ import annotations

from dataclasses import astuple, dataclass, fields
from pathlib import Path
from typing import Iterable, Sequence

from ..determinism import write_csv, write_json

QUERY_LEVELS = ("SUBJECT", "EVENT", "FORM", "ITEMGROUP", "ITEM")
QUERY_STATUSES = ("OPEN", "ANSWERED", "CLOSED", "CANCELLED", "DELETED")
ATTRIBUTES = ("SDV", "FREEZE", "LOCK", "ESIG", "DMR", "ILB")
ATTRIBUTE_LEVELS = ("SUBJECT", "EVENT", "FORM", "ITEMGROUP", "ITEM")


@dataclass(frozen=True)
class QueryMessage:
    """One row of ``queries.csv`` (one message of a thread)."""

    QUERYID: str
    SITEID: str
    SUBJID: str
    EVENTOID: str | None
    EVENTSEQ: int | None
    FORMOID: str | None
    FORMSEQ: int | None
    IGOID: str | None
    IGSEQ: int | None
    ITEMOID: str | None
    LEVEL: str
    MSGSEQ: int
    STATUS: str
    MSGTEXT: str
    USER: str
    DATETIME_LOCAL: str  # ISO local time without offset, e.g. 2024-05-02T14:31:00
    TZ: str  # IANA zone of the site

    def check(self) -> None:
        if self.LEVEL not in QUERY_LEVELS:
            raise ValueError(f"query {self.QUERYID}: bad LEVEL {self.LEVEL!r}")
        if self.STATUS not in QUERY_STATUSES:
            raise ValueError(f"query {self.QUERYID}: bad STATUS {self.STATUS!r}")


QUERY_COLUMNS = [f.name for f in fields(QueryMessage)]


@dataclass(frozen=True)
class LegacyAttribute:
    """One row of ``attributes.csv``. Key columns below the attribute's level are empty."""

    SITEID: str
    SUBJID: str
    EVENTOID: str | None
    EVENTSEQ: int | None
    FORMOID: str | None
    FORMSEQ: int | None
    IGOID: str | None
    IGSEQ: int | None
    ITEMOID: str | None
    LEVEL: str
    ATTRIBUTE: str
    VALUE: str
    REASON: str | None
    USER: str
    DATETIME_LOCAL: str

    def check(self) -> None:
        if self.ATTRIBUTE not in ATTRIBUTES:
            raise ValueError(f"bad ATTRIBUTE {self.ATTRIBUTE!r}")
        if self.LEVEL not in ATTRIBUTE_LEVELS:
            raise ValueError(f"bad LEVEL {self.LEVEL!r}")


ATTRIBUTE_COLUMNS = [f.name for f in fields(LegacyAttribute)]


def _n(v):
    return "" if v is None else v


def query_sort_key(q: QueryMessage):
    return (q.SITEID, q.SUBJID, q.QUERYID, q.MSGSEQ)


def attribute_sort_key(a: LegacyAttribute):
    return (a.SITEID, a.SUBJID, _n(a.EVENTOID), _n(a.EVENTSEQ) if a.EVENTSEQ is not None else -1,
            _n(a.FORMOID), a.FORMSEQ if a.FORMSEQ is not None else -1, _n(a.IGOID),
            a.IGSEQ if a.IGSEQ is not None else -1, _n(a.ITEMOID), a.ATTRIBUTE)


def write_queries_csv(path: Path, messages: Iterable[QueryMessage], check: bool = True) -> int:
    """Write ``queries.csv``. ``check=False`` lets a generator inject invalid rows on purpose."""
    msgs = list(messages)
    if check:
        for m in msgs:
            m.check()
    return write_csv(path, QUERY_COLUMNS, (astuple(m) for m in msgs))


def write_attributes_csv(path: Path, attrs: Iterable[LegacyAttribute], check: bool = True) -> int:
    rows = list(attrs)
    if check:
        for a in rows:
            a.check()
    return write_csv(path, ATTRIBUTE_COLUMNS, (astuple(a) for a in rows))


def write_package_json(
    path: Path,
    study: str,
    source_system: str,
    datasets: Sequence[dict],
    odm_file: str | None = "odm.xml",
    queries_file: str | None = "queries.csv",
    attributes_file: str | None = "attributes.csv",
    profile: str = "generic_odm",
) -> None:
    """``package.json`` (CRUCIBLE's own description of a ``generic_odm`` package).

    Each dataset dict: ``{"name": "DM", "file": "DM.xpt", "kind": "crf" | "lab_transfer",
    "rows": n, "in_odm": bool, "columns": [{"xpt": "ETHOTH", "item_oid": "ETHNIC_OTHER_TEXT",
    "label": "...", "role": "structural" | "item" | "unit"}]}``.
    """
    write_json(
        path,
        {
            "format": "crucible-generic-odm-package",
            "format_version": 1,
            "profile": profile,
            "study": study,
            "source_system": source_system,
            "encoding": "UTF-8",
            "datasets": list(datasets),
            "odm": odm_file,
            "queries": queries_file,
            "attributes": attributes_file,
        },
    )
