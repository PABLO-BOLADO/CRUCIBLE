"""Streaming CDISC ODM 1.3.2 writer for legacy-EDC export packages (docs/25 §6.2).

Writes ``FileType="Transactional"``, ``Granularity="All"`` files with ``AdminData`` and one
``ClinicalData`` holding CRF data and its history. Text is produced directly (no DOM), so
C_massive can stream gigabytes; attribute order, indentation (2 spaces) and line endings (LF) are
fixed, which makes the output byte-stable.

Element order follows the ODM 1.3.2 schema:

- ``SubjectData``: AuditRecord?, Signature?, SiteRef?, Annotation*, StudyEventData*
- ``StudyEventData`` / ``FormData`` / ``ItemGroupData``: AuditRecord?, Signature?, children
- ``ItemData``: AuditRecord?, Signature?, MeasurementUnitRef?

History: each value change is one ``ItemData`` with ``TransactionType`` (``Insert``, ``Update``,
``Remove``) and one ``AuditRecord`` (UserRef, LocationRef, DateTimeStamp, ReasonForChange,
SourceID). Several ``ItemData`` with the same ``ItemOID`` in one ``ItemGroupData`` are the history
of that item, in time order.

Extensions use the namespace ``urn:crucible:testdata:legacy`` (prefix ``xcr``). The only
extension the spec defines is ``xcr:RecordID`` on ``ItemGroupData`` (joins the row to its XPT
``RECORDID``). Callers may add further ``xcr:*`` attributes through ``ext={...}``; they are
written in sorted name order after the standard attributes.

Usage::

    with OdmWriter(path, file_oid="ODM.B_POOR", study_oid="XP-301", mdv_oid="MDV.1",
                   admin=AdminData(users=[...], locations=[...], signature_defs=[...])) as w:
        with w.subject("XP301-001-0001", site_ref="001"):
            with w.event("SCR", repeat_key="1"):
                with w.form("VS", repeat_key="1", signature=Signature(...)):
                    with w.item_group("VS", repeat_key="1", record_id="VS-000001"):
                        w.item("PULSE", "72", "Insert", AuditRecord(...))
    w.counts  # {"subjects":.., "item_data":.., "audit_records":.., "signatures":..}
"""

from __future__ import annotations

import io
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterator, Mapping, Sequence

from ..determinism import FIXED_TIME_ISO

ODM_NS = "http://www.cdisc.org/ns/odm/v1.3"
XCR_NS = "urn:crucible:testdata:legacy"
XCR_PREFIX = "xcr"
TRANSACTION_TYPES = ("Insert", "Update", "Remove", "Upsert", "Context")


def xml_escape(s: str, attr: bool = True) -> str:
    s = s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    if attr:
        s = s.replace('"', "&quot;").replace("\n", "&#10;").replace("\r", "&#13;").replace("\t", "&#9;")
    return s


@dataclass(frozen=True)
class User:
    oid: str
    login_name: str
    display_name: str | None = None
    organization: str | None = None
    location_refs: tuple[str, ...] = ()


@dataclass(frozen=True)
class Location:
    oid: str
    name: str
    location_type: str = "Site"  # Sponsor | Site | CRO | Lab | Other
    study_oid: str = ""
    mdv_oid: str = ""
    effective_date: str = "2024-01-01"


@dataclass(frozen=True)
class SignatureDef:
    oid: str
    meaning: str
    legal_reason: str
    methodology: str = "Electronic"  # Digital | Electronic


@dataclass(frozen=True)
class AdminData:
    users: Sequence[User] = ()
    locations: Sequence[Location] = ()
    signature_defs: Sequence[SignatureDef] = ()


@dataclass(frozen=True)
class AuditRecord:
    user_ref: str
    location_ref: str
    datetime: str  # ISO 8601, e.g. 2024-03-01T09:12:00+01:00 or ...Z
    reason_for_change: str | None = None
    source_id: str | None = None
    edit_point: str | None = None  # Monitoring | DataManagement | DBAudit


@dataclass(frozen=True)
class Signature:
    user_ref: str
    location_ref: str
    signature_ref: str
    datetime: str


@dataclass
class OdmCounts:
    subjects: int = 0
    study_events: int = 0
    forms: int = 0
    item_groups: int = 0
    item_data: int = 0
    audit_records: int = 0
    signatures: int = 0
    by_transaction: dict = field(default_factory=dict)

    def as_dict(self) -> dict:
        return {
            "subjects": self.subjects,
            "study_events": self.study_events,
            "forms": self.forms,
            "item_groups": self.item_groups,
            "item_data": self.item_data,
            "audit_records": self.audit_records,
            "signatures": self.signatures,
            "by_transaction": dict(sorted(self.by_transaction.items())),
        }


def _attrs(pairs: Sequence[tuple[str, str | None]], ext: Mapping[str, str] | None = None) -> str:
    out = []
    for k, v in pairs:
        if v is not None:
            out.append(f' {k}="{xml_escape(str(v))}"')
    for k in sorted(ext or {}):
        v = ext[k]
        if v is not None:
            out.append(f' {XCR_PREFIX}:{k}="{xml_escape(str(v))}"')
    return "".join(out)


class OdmWriter:
    def __init__(
        self,
        path: Path,
        file_oid: str,
        study_oid: str,
        mdv_oid: str,
        admin: AdminData | None = None,
        creation_datetime: str = FIXED_TIME_ISO,
        source_system: str = "CRUCIBLE-TESTDATA-LEGACY-EDC",
        source_system_version: str = "1.0",
        buffer_size: int = 1 << 20,
    ):
        self.path = Path(path)
        self.file_oid = file_oid
        self.study_oid = study_oid
        self.mdv_oid = mdv_oid
        self.admin = admin or AdminData()
        self.creation_datetime = creation_datetime
        self.source_system = source_system
        self.source_system_version = source_system_version
        self.counts = OdmCounts()
        self._buffer_size = buffer_size
        self._fh: io.BufferedWriter | None = None
        self._depth = 0
        self._stack: list[str] = []

    # --- low level ---------------------------------------------------------------------
    def _w(self, line: str) -> None:
        assert self._fh is not None
        self._fh.write(("  " * self._depth + line + "\n").encode("utf-8"))

    def __enter__(self) -> "OdmWriter":
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self._fh = open(self.path, "wb", buffering=self._buffer_size)
        self._fh.write(b'<?xml version="1.0" encoding="UTF-8"?>\n')
        self._w(
            f'<ODM xmlns="{ODM_NS}" xmlns:{XCR_PREFIX}="{XCR_NS}"'
            + _attrs([
                ("ODMVersion", "1.3.2"),
                ("FileType", "Transactional"),
                ("Granularity", "All"),
                ("FileOID", self.file_oid),
                ("CreationDateTime", self.creation_datetime),
                ("SourceSystem", self.source_system),
                ("SourceSystemVersion", self.source_system_version),
            ])
            + ">"
        )
        self._depth += 1
        self._write_admin()
        self._w(f'<ClinicalData{_attrs([("StudyOID", self.study_oid), ("MetaDataVersionOID", self.mdv_oid)])}>')
        self._depth += 1
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        if exc_type is None:
            self._depth -= 1
            self._w("</ClinicalData>")
            self._depth -= 1
            self._w("</ODM>")
        assert self._fh is not None
        self._fh.close()
        self._fh = None

    def _write_admin(self) -> None:
        a = self.admin
        if not (a.users or a.locations or a.signature_defs):
            return
        self._w("<AdminData>")
        self._depth += 1
        for u in a.users:
            self._w(f'<User{_attrs([("OID", u.oid)])}>')
            self._depth += 1
            self._w(f"<LoginName>{xml_escape(u.login_name, False)}</LoginName>")
            if u.display_name:
                self._w(f"<DisplayName>{xml_escape(u.display_name, False)}</DisplayName>")
            if u.organization:
                self._w(f"<Organization>{xml_escape(u.organization, False)}</Organization>")
            for ref in u.location_refs:
                self._w(f'<LocationRef{_attrs([("LocationOID", ref)])}/>')
            self._depth -= 1
            self._w("</User>")
        for loc in a.locations:
            self._w(f'<Location{_attrs([("OID", loc.oid), ("Name", loc.name), ("LocationType", loc.location_type)])}>')
            self._depth += 1
            self._w(
                "<MetaDataVersionRef"
                + _attrs([
                    ("StudyOID", loc.study_oid or self.study_oid),
                    ("MetaDataVersionOID", loc.mdv_oid or self.mdv_oid),
                    ("EffectiveDate", loc.effective_date),
                ])
                + "/>"
            )
            self._depth -= 1
            self._w("</Location>")
        for sd in a.signature_defs:
            self._w(f'<SignatureDef{_attrs([("OID", sd.oid), ("Methodology", sd.methodology)])}>')
            self._depth += 1
            self._w(f"<Meaning>{xml_escape(sd.meaning, False)}</Meaning>")
            self._w(f"<LegalReason>{xml_escape(sd.legal_reason, False)}</LegalReason>")
            self._depth -= 1
            self._w("</SignatureDef>")
        self._depth -= 1
        self._w("</AdminData>")

    def _audit(self, ar: AuditRecord) -> None:
        self._w(f'<AuditRecord{_attrs([("EditPoint", ar.edit_point)])}>')
        self._depth += 1
        self._w(f'<UserRef{_attrs([("UserOID", ar.user_ref)])}/>')
        self._w(f'<LocationRef{_attrs([("LocationOID", ar.location_ref)])}/>')
        self._w(f"<DateTimeStamp>{xml_escape(ar.datetime, False)}</DateTimeStamp>")
        if ar.reason_for_change is not None:
            self._w(f"<ReasonForChange>{xml_escape(ar.reason_for_change, False)}</ReasonForChange>")
        if ar.source_id is not None:
            self._w(f"<SourceID>{xml_escape(ar.source_id, False)}</SourceID>")
        self._depth -= 1
        self._w("</AuditRecord>")
        self.counts.audit_records += 1

    def _signature(self, sg: Signature) -> None:
        self._w("<Signature>")
        self._depth += 1
        self._w(f'<UserRef{_attrs([("UserOID", sg.user_ref)])}/>')
        self._w(f'<LocationRef{_attrs([("LocationOID", sg.location_ref)])}/>')
        self._w(f'<SignatureRef{_attrs([("SignatureOID", sg.signature_ref)])}/>')
        self._w(f"<DateTimeStamp>{xml_escape(sg.datetime, False)}</DateTimeStamp>")
        self._depth -= 1
        self._w("</Signature>")
        self.counts.signatures += 1

    @contextmanager
    def _element(self, tag: str, attrs, ext, audit, signature) -> Iterator["OdmWriter"]:
        self._w(f"<{tag}{_attrs(attrs, ext)}>")
        self._depth += 1
        self._stack.append(tag)
        if audit is not None:
            self._audit(audit)
        if signature is not None:
            self._signature(signature)
        yield self
        self._stack.pop()
        self._depth -= 1
        self._w(f"</{tag}>")

    # --- clinical data -----------------------------------------------------------------
    @contextmanager
    def subject(self, subject_key: str, site_ref: str | None = None, transaction_type: str | None = None,
                audit: AuditRecord | None = None, signature: Signature | None = None,
                ext: Mapping[str, str] | None = None):
        self.counts.subjects += 1
        with self._element("SubjectData", [("SubjectKey", subject_key), ("TransactionType", transaction_type)],
                           ext, audit, signature):
            if site_ref is not None:
                self._w(f'<SiteRef{_attrs([("LocationOID", site_ref)])}/>')
            yield self

    @contextmanager
    def event(self, oid: str, repeat_key: str | None = None, transaction_type: str | None = None,
              audit: AuditRecord | None = None, signature: Signature | None = None,
              ext: Mapping[str, str] | None = None):
        self.counts.study_events += 1
        with self._element("StudyEventData", [("StudyEventOID", oid), ("StudyEventRepeatKey", repeat_key),
                                              ("TransactionType", transaction_type)], ext, audit, signature):
            yield self

    @contextmanager
    def form(self, oid: str, repeat_key: str | None = None, transaction_type: str | None = None,
             audit: AuditRecord | None = None, signature: Signature | None = None,
             ext: Mapping[str, str] | None = None):
        self.counts.forms += 1
        with self._element("FormData", [("FormOID", oid), ("FormRepeatKey", repeat_key),
                                        ("TransactionType", transaction_type)], ext, audit, signature):
            yield self

    @contextmanager
    def item_group(self, oid: str, repeat_key: str | None = None, record_id: str | None = None,
                   transaction_type: str | None = None, audit: AuditRecord | None = None,
                   signature: Signature | None = None, ext: Mapping[str, str] | None = None):
        self.counts.item_groups += 1
        e = dict(ext or {})
        if record_id is not None:
            e["RecordID"] = record_id
        with self._element("ItemGroupData", [("ItemGroupOID", oid), ("ItemGroupRepeatKey", repeat_key),
                                             ("TransactionType", transaction_type)], e, audit, signature):
            yield self

    def item(self, oid: str, value: str | None, transaction_type: str | None = None,
             audit: AuditRecord | None = None, signature: Signature | None = None,
             unit_ref: str | None = None, is_null: bool = False,
             ext: Mapping[str, str] | None = None) -> None:
        """One ItemData. ``value=None`` with ``transaction_type="Remove"`` (or ``is_null``)
        writes ``IsNull="Yes"`` and no Value."""
        if transaction_type is not None and transaction_type not in TRANSACTION_TYPES:
            raise ValueError(f"bad TransactionType {transaction_type!r}")
        null = is_null or value is None
        attrs = [("ItemOID", oid), ("TransactionType", transaction_type)]
        if null:
            attrs.append(("IsNull", "Yes"))
        else:
            attrs.append(("Value", value))
        self.counts.item_data += 1
        if transaction_type:
            self.counts.by_transaction[transaction_type] = self.counts.by_transaction.get(transaction_type, 0) + 1
        children = audit is not None or signature is not None or unit_ref is not None
        if not children:
            self._w(f"<ItemData{_attrs(attrs, ext)}/>")
            return
        self._w(f"<ItemData{_attrs(attrs, ext)}>")
        self._depth += 1
        if audit is not None:
            self._audit(audit)
        if signature is not None:
            self._signature(signature)
        if unit_ref is not None:
            self._w(f'<MeasurementUnitRef{_attrs([("MeasurementUnitOID", unit_ref)])}/>')
        self._depth -= 1
        self._w("</ItemData>")


def iter_odm_item_data(path: Path):
    """Stream the ``ItemData`` of an ODM file written by :class:`OdmWriter` (or any ODM 1.3.2
    file). Yields dicts with the path keys, the value, the transaction type and the audit record
    (if any). Used by ``inspect.db`` and by tests; standard-library ``iterparse``."""
    import xml.etree.ElementTree as ET

    ns = "{" + ODM_NS + "}"
    xr = "{" + XCR_NS + "}"
    ctx = {"subject": None, "site": None, "event": None, "event_rk": None, "form": None, "form_rk": None,
           "ig": None, "ig_rk": None, "record_id": None}
    for ev, el in ET.iterparse(str(path), events=("start", "end")):
        tag = el.tag
        if ev == "start":
            if tag == ns + "SubjectData":
                ctx.update(subject=el.get("SubjectKey"), site=None)
            elif tag == ns + "SiteRef":
                ctx["site"] = el.get("LocationOID")
            elif tag == ns + "StudyEventData":
                ctx.update(event=el.get("StudyEventOID"), event_rk=el.get("StudyEventRepeatKey"))
            elif tag == ns + "FormData":
                ctx.update(form=el.get("FormOID"), form_rk=el.get("FormRepeatKey"))
            elif tag == ns + "ItemGroupData":
                ctx.update(ig=el.get("ItemGroupOID"), ig_rk=el.get("ItemGroupRepeatKey"),
                           record_id=el.get(xr + "RecordID"))
            continue
        if tag == ns + "ItemData":
            ar = el.find(ns + "AuditRecord")
            audit = None
            if ar is not None:
                audit = {
                    "user": (ar.find(ns + "UserRef").get("UserOID") if ar.find(ns + "UserRef") is not None else None),
                    "location": (ar.find(ns + "LocationRef").get("LocationOID") if ar.find(ns + "LocationRef") is not None else None),
                    "datetime": ar.findtext(ns + "DateTimeStamp"),
                    "reason": ar.findtext(ns + "ReasonForChange"),
                    "source_id": ar.findtext(ns + "SourceID"),
                }
            yield {**ctx, "item": el.get("ItemOID"), "value": el.get("Value"),
                   "is_null": el.get("IsNull") == "Yes", "transaction_type": el.get("TransactionType"),
                   "audit": audit}
            el.clear()
        elif tag in (ns + "ItemGroupData", ns + "FormData", ns + "StudyEventData", ns + "SubjectData"):
            el.clear()


def iter_odm_signatures(path: Path):
    """Yield every Signature with the level and path of the element that carries it."""
    import xml.etree.ElementTree as ET

    ns = "{" + ODM_NS + "}"
    levels = {ns + "SubjectData": "SUBJECT", ns + "StudyEventData": "EVENT", ns + "FormData": "FORM",
              ns + "ItemGroupData": "ITEMGROUP", ns + "ItemData": "ITEM"}
    stack: list = []
    for ev, el in ET.iterparse(str(path), events=("start", "end")):
        if ev == "start":
            if el.tag in levels:
                stack.append(el)
            continue
        if el.tag == ns + "Signature":
            parent = stack[-1] if stack else None
            path_keys = {}
            for s in stack:
                for a in ("SubjectKey", "StudyEventOID", "StudyEventRepeatKey", "FormOID", "FormRepeatKey",
                          "ItemGroupOID", "ItemGroupRepeatKey", "ItemOID"):
                    if s.get(a) is not None:
                        path_keys[a] = s.get(a)
            yield {
                "level": levels.get(parent.tag) if parent is not None else None,
                **path_keys,
                "user": el.find(ns + "UserRef").get("UserOID"),
                "location": el.find(ns + "LocationRef").get("LocationOID"),
                "signature_ref": el.find(ns + "SignatureRef").get("SignatureOID"),
                "datetime": el.findtext(ns + "DateTimeStamp"),
            }
        elif el.tag in levels:
            stack.pop()
            el.clear()
