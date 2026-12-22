"""Migration provenance of the package rows (docs/23 §6.4, H-263): one rule for the three sets.

The five fields are read from the **written source package** (``package.json`` and ``odm.xml``), never from the
generator's own state, so a migration engine that receives only the package can produce the same values:

- ``source_system``: ``source_system`` of ``package.json``, verbatim;
- ``source_id``: the legacy record id of the row; without one, the accession number; without both, null;
- ``source_user``: ``LoginName`` of the user of the **latest** ``AuditRecord`` of the record (greatest instant;
  on a tie, the last in document order); null without audit records;
- ``source_type``: declared by the project (``migration`` in the test projects);
- ``source_created``: ``DateTimeStamp`` of the **earliest** ``AuditRecord`` of the record, text unchanged.

Instants are compared, not texts: the time stamps of C_massive carry the offset of each site.
"""

from __future__ import annotations

import datetime as dt
import json
import xml.etree.ElementTree as ET
from functools import lru_cache
from pathlib import Path

from .writers.odm import ODM_NS, XCR_NS

FIELDS = ("source_system", "source_id", "source_user", "source_type", "source_created")
SOURCE_TYPE = "migration"


class ProvenanceError(RuntimeError):
    pass


def instant(text: str) -> dt.datetime:
    t = dt.datetime.fromisoformat(text)
    if t.tzinfo is None:
        raise ProvenanceError(f"time stamp without an offset: {text}")
    return t


def audit_index(odm: Path) -> dict[str, tuple[str, str]]:
    """``{record id: (earliest DateTimeStamp, login of the latest AuditRecord)}``, streamed."""
    ns = "{" + ODM_NS + "}"
    logins: dict[str, str] = {}
    out: dict[str, tuple[str, str]] = {}
    groups: dict[str, str] = {}            # record id -> item group
    record = None
    audits: list[tuple[dt.datetime, str, str]] = []
    for ev, el in ET.iterparse(str(odm), events=("start", "end")):
        tag = el.tag
        if ev == "start":
            if tag == ns + "ItemGroupData":
                record, audits = el.get("{" + XCR_NS + "}RecordID"), []
            continue
        if tag == ns + "User":
            logins[el.get("OID")] = el.findtext(ns + "LoginName") or el.get("OID")
        elif tag == ns + "ItemData":
            for ar in el.iter(ns + "AuditRecord"):
                ts, user = ar.findtext(ns + "DateTimeStamp"), ar.find(ns + "UserRef").get("UserOID")
                audits.append((instant(ts), ts, user))
            el.clear()
        elif tag == ns + "ItemGroupData":
            if record is None or record in groups:
                raise ProvenanceError(f"item group without a record id, or a record id used twice: {record}")
            groups[record] = el.get("ItemGroupOID")
            if audits:
                first = min(audits, key=lambda a: a[0])
                last = max(enumerate(audits), key=lambda x: (x[1][0], x[0]))[1]
                out[record] = (first[1], logins[last[2]])
            record = None
            el.clear()
        elif tag in (ns + "FormData", ns + "StudyEventData", ns + "SubjectData"):
            el.clear()
    return out


class Provenance:
    """Provenance of the rows of one source package (the ``source/`` folder of a set)."""

    def __init__(self, source: Path, source_type: str = SOURCE_TYPE):
        self.system = json.loads((source / "package.json").read_text(encoding="utf-8"))["source_system"]
        self.source_type = source_type
        self.audits = audit_index(source / "odm.xml")

    def row(self, record_id: str | None, accession: str | None = None) -> dict:
        """One item group of a form (or the event dated by the record)."""
        created, user = self.audits.get(record_id, (None, None)) if record_id else (None, None)
        return {"source_system": self.system, "source_id": record_id or accession or None, "source_user": user,
                "source_type": self.source_type, "source_created": created}

    def earliest(self, record_ids) -> dict:
        """An event no visit record dates: the earliest created record placed in it, then the smallest id."""
        dated = [r for r in record_ids if r in self.audits]
        if not dated:
            return self.row(min(record_ids))
        return self.row(min(dated, key=lambda r: (instant(self.audits[r][0]), r)))

    def derived(self) -> dict:
        """An event no source record created (did not occur, ``LOGS``): the system and the type only."""
        return {"source_system": self.system, "source_id": None, "source_user": None,
                "source_type": self.source_type, "source_created": None}


@lru_cache(maxsize=4)
def of_source(source: Path) -> Provenance:
    return Provenance(Path(source))
