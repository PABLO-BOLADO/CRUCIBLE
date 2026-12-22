"""Public sources for the elements of the R_rave package (W3, regenerated in the rwslib shape).

The package is a **synthetic** ODM 1.3.2 snapshot in the shape Medidata's public open-source
``rwslib`` builders produce (``rwslib/builders/clinicaldata.py``): standard ODM elements
(``MetaDataVersion``/``ItemGroupDef``/``ItemRef``, ``AuditRecord``, ``Signature``, ``IsNull``,
``TransactionType``) plus the public ``mdsol:`` extension namespace
(``http://www.mdsol.com/ns/odm/metadata``) for ``mdsol:Verify``/``Freeze``/``Lock``,
``mdsol:SpecifyValue``, ``mdsol:RecordId``, ``mdsol:SubjectKeyType`` and ``mdsol:Query``.

Every entry names the public source it comes from and is marked
``unverified against a real export``: no real Rave export was available to check the spelling,
the attribute set or the nesting. The test set exists so that a Rave reader can be written from
public specifications; a real customer export may differ and must be checked before a migration.
"""

from __future__ import annotations

UNVERIFIED = "unverified against a real export"

RWSLIB = {
    "title": "Medidata rwslib — public open-source library (MIT), rwslib/builders/clinicaldata.py "
             "(ClinicalData, MdsolQuery, ItemData, ODM Signature, AuditRecord builders)",
    "url": "https://github.com/mdsol/rwslib",
}
RWSLIB_FILE = {
    "title": "rwslib/builders/clinicaldata.py",
    "url": "https://github.com/mdsol/rwslib/blob/master/rwslib/builders/clinicaldata.py",
}
ODM_SPEC = {
    "title": "CDISC ODM XML v1.3.2 specification",
    "url": "https://www.cdisc.org/standards/data-exchange/odm-xml/odm-xml-v1-3-2",
}


def _entry(element: str, where: str, description: str, source: dict, spec: str | None = None) -> dict:
    e = {
        "element": element,
        "where": where,
        "description": description,
        "source": source,
        "status": UNVERIFIED,
    }
    if spec is not None:
        e["spec"] = spec
    return e


#: One entry per element or attribute the R_rave source package uses.
ELEMENT_SOURCES = [
    _entry("ODM", "root",
           "ODM 1.3.2 document element (ODMVersion 1.3.2, FileType Snapshot, Granularity All).",
           ODM_SPEC, spec="CDISC ODM 1.3.2"),
    _entry("Study / MetaDataVersion / ItemGroupDef / ItemRef", "ODM metadata",
           "ODM study metadata: ItemGroupDef OID and the ItemRef ItemOID list in CRF order; item "
           "OIDs are FORM.FIELD (for example DM.SEX).",
           RWSLIB_FILE, spec="CDISC ODM 1.3.2"),
    _entry("AdminData / User / Location / SignatureDef", "ODM header",
           "ODM administrative metadata: users, sites and the signature definition.",
           ODM_SPEC, spec="CDISC ODM 1.3.2"),
    _entry("ClinicalData / SubjectData / StudyEventData / FormData / ItemGroupData / ItemData",
           "ODM body", "ODM casebook hierarchy carrying the clinical data.",
           ODM_SPEC, spec="CDISC ODM 1.3.2"),
    _entry("AuditRecord / UserRef / LocationRef / DateTimeStamp / ReasonForChange", "ItemData",
           "Standard ODM audit record of each ItemData transaction (the only audit record in a "
           "Rave ODM export).",
           RWSLIB_FILE, spec="CDISC ODM 1.3.2"),
    _entry("TransactionType / IsNull", "ItemData attributes",
           "ODM ItemData transaction type (Insert, Update, ...) and IsNull=\"Yes\" for an item "
           "cleared or explicitly null (no Value); the snapshot carries the final state.",
           ODM_SPEC, spec="CDISC ODM 1.3.2"),
    _entry("Signature / UserRef / LocationRef / SignatureRef / DateTimeStamp", "FormData/Signature",
           "Standard ODM electronic signature on the form, naming the signer (UserRef), the site "
           "(LocationRef), the SignatureDef (SignatureRef) and the signing time (DateTimeStamp).",
           RWSLIB_FILE, spec="CDISC ODM 1.3.2"),
    _entry("xmlns:mdsol", "ODM root",
           "Medidata Rave ODM extension namespace, prefix mdsol "
           "(http://www.mdsol.com/ns/odm/metadata).",
           RWSLIB_FILE),
    _entry("mdsol:SubjectKeyType", "SubjectData/@mdsol:SubjectKeyType",
           "Rave subject key type attribute (SubjectName).", RWSLIB_FILE),
    _entry("mdsol:RecordId", "ItemGroupData/@mdsol:RecordId",
           "Rave record identifier of the item group (one legacy record).", RWSLIB_FILE),
    _entry("mdsol:Verify", "ItemData/@mdsol:Verify",
           "SDV flag of the item (Yes/No; Yes in the set is carried as SDV = Y).", RWSLIB_FILE),
    _entry("mdsol:Freeze", "ItemData/@mdsol:Freeze",
           "Freeze flag of the item (Yes/No; Yes in the set is carried as FREEZE = Y).", RWSLIB_FILE),
    _entry("mdsol:Lock", "ItemData/@mdsol:Lock",
           "Lock flag of the item (Yes/No; Yes in the set is carried as LOCK = Y).", RWSLIB_FILE),
    _entry("mdsol:SpecifyValue", "ItemData/@mdsol:SpecifyValue",
           "\"If other, specify\" free text of a codelisted item (for example DM.RACE = OTHER); "
           "carried in its own column <ItemOID>__SPECIFY.",
           RWSLIB_FILE),
    _entry("mdsol:Query",
           "ItemData/mdsol:Query with unprefixed attributes Value, QueryRepeatKey, Recipient, "
           "Status, RequiresResponse, Response",
           "Rave query thread (rwslib MdsolQuery): unprefixed attributes Value (the query text), "
           "QueryRepeatKey, Recipient, Status (Open|Answered|Closed|Cancelled|Forwarded), "
           "RequiresResponse and Response (the site's answer when present); no child elements.",
           RWSLIB_FILE),
]
