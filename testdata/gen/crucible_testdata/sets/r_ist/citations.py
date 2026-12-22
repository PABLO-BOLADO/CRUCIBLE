"""Sources of R_ist: the data (real) and the shapes of the export (public, unverified against a customer export)."""

from __future__ import annotations

from .common import SET_NAME

UNVERIFIED = "unverified against a real export"

DATA = {
    "title": "The International Stroke Trial database (IST-1), version 2",
    "authors": "Sandercock PAG, Niewada M, Czlonkowska A, et al. (International Stroke Trial Collaborative Group)",
    "doi": "10.7488/ds/104",
    "url": "https://doi.org/10.7488/ds/104",
    "publisher": "University of Edinburgh. Edinburgh DataShare",
    "licence": "Open Data Commons Attribution License (ODC-By) v1.0",
    "licence_url": "https://opendatacommons.org/licenses/by/1-0/",
    "paper": {"title": "The International Stroke Trial database", "journal": "Trials 2011;12:101",
              "doi": "10.1186/1745-6215-12-101", "licence": "CC BY 2.0 (the first-release supplementary file)"},
}
RWSLIB = {
    "title": "rwslib: Python client for Medidata Rave Web Services (open source), builders/clinicaldata.py",
    "url": "https://github.com/mdsol/rwslib",
    "file": "rwslib/builders/clinicaldata.py",
}
ODM_SPEC = {"title": "CDISC ODM XML v1.3.2 specification",
            "url": "https://www.cdisc.org/standards/data-exchange/odm-xml/odm-xml-v1-3-2"}


def _entry(element, where, description, source, spec=None):
    e = {"element": element, "where": where, "description": description, "source": source, "status": UNVERIFIED}
    if spec:
        e["spec"] = spec
    return e


ELEMENT_SOURCES = [
    _entry("ODM / Study / MetaDataVersion / AdminData / ClinicalData / SubjectData / StudyEventData / FormData / "
           "ItemGroupData / ItemData / AuditRecord / Signature", "ODM 1.3.2 document",
           "The standard ODM 1.3.2 elements: metadata, users, locations, signature definition and the casebook "
           "hierarchy with its audit records and signatures.", ODM_SPEC, "CDISC ODM 1.3.2"),
    _entry("mdsol:SubjectKeyType", "SubjectData/@mdsol:SubjectKeyType",
           "How the SubjectKey is to be read (SubjectName).", RWSLIB),
    _entry("mdsol:RecordId", "ItemGroupData/@mdsol:RecordId", "Rave record identifier of the item group.", RWSLIB),
    _entry("mdsol:SpecifyValue", "ItemData/@mdsol:SpecifyValue",
           "The text of an 'other, specify' answer (not used here: IST has no such text).", RWSLIB),
    _entry("mdsol:Verify / mdsol:Freeze / mdsol:Lock", "ItemData/@mdsol:Verify|Freeze|Lock",
           "Source-data-verification, freeze and lock flags of a data point (Yes).", RWSLIB),
    _entry("mdsol:Query", "ItemData/mdsol:Query",
           "A query on a data point; unprefixed attributes Value, QueryRepeatKey, Recipient, Status "
           "(Open|Answered|Closed|Cancelled|Forwarded), RequiresResponse, Response.", RWSLIB),
]


def source_documents() -> dict:
    return {
        "set": SET_NAME,
        "synthetic_shell": True,
        "note": "The participant data are REAL (Edinburgh DataShare, ODC-By). Everything that makes the file look "
                "like an EDC export (calendar dates, users, entry timestamps, SDV/freeze/lock flags, signatures, "
                "the extra queries) is synthetic, from a fixed seed. The only real audit trail is the "
                "first-release -> version 2 correction of the date-of-event columns. The export shapes follow "
                "the public rwslib builders and the CDISC ODM 1.3.2 specification and were not checked against a "
                "customer export.",
        "data": DATA,
        "shapes": {"rwslib": RWSLIB, "odm": ODM_SPEC},
        "elements": ELEMENT_SOURCES,
        "status": UNVERIFIED,
    }
