"""Public sources for the elements of the I_inform package (W3).

``I_inform`` is a **synthetic** source in the shape of an Oracle InForm data export: CDISC ODM
1.3.2 plus CSV datasets and a data dictionary with codelists. No real patient data and no real
InForm export exist here. Every element and file is marked ``unverified against a real export``.
"""

from __future__ import annotations

UNVERIFIED = "unverified against a real export"

INFORM_DOCS = {
    "title": "Oracle Health Sciences InForm — public documentation (Data Import and Export / "
             "Exporting Data / ODM and data dictionary)",
    "url": "https://docs.oracle.com/en/industries/health-sciences/clinical-one/inform/",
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


ELEMENT_SOURCES = [
    _entry("ODM / AdminData / ClinicalData / SubjectData / StudyEventData / FormData / "
           "ItemGroupData / ItemData", "source/odm.xml",
           "CDISC ODM 1.3.2 snapshot of the casebook data, the format Oracle InForm exports "
           "for CDISC ODM interchange.", INFORM_DOCS, spec="CDISC ODM 1.3.2"),
    _entry("AuditRecord / UserRef / LocationRef / DateTimeStamp / ReasonForChange",
           "source/odm.xml item data",
           "Standard ODM audit record of each ItemData transaction (synthetic history).",
           INFORM_DOCS, spec="CDISC ODM 1.3.2"),
    _entry("data/DM.csv, data/VS.csv, data/AE.csv", "source/data/*.csv",
           "InForm-style datasets: one comma-separated file per form, one row per form instance, "
           "structural keys followed by the item columns of the form.",
           INFORM_DOCS),
    _entry("dictionary.csv", "source/dictionary.csv",
           "The data dictionary of the export: one row per dataset variable with label, type, "
           "length, codelist and role.",
           INFORM_DOCS),
    _entry("codelists.csv", "source/codelists.csv",
           "The codelists referenced by dictionary.csv (codes and decodes).", INFORM_DOCS),
    _entry("package.json", "source/package.json",
           "CRUCIBLE's own package description (not an Oracle file): it names the profile, the "
           "files and the citations.", INFORM_DOCS),
]
