"""Source profiles shared by every test set (docs/23 §3.5, docs/25 §6.2).

``GENERIC_ODM_TECHNICAL`` is the **closed list** of system-metadata columns of the ``generic_odm`` source
profile. A source column is triaged ``TECHNICAL`` (-> ``NO_INFORMATION``) only if its name is on this list;
every set (A_control, B_poor, C_massive) reads it from here. A set's layout may use only some of the
entries. Columns that are not on the list (for example a constant ``STUDYID``) need a ``REDUNDANT`` proof
or a mapping; they are never ``TECHNICAL`` by hand.
"""

from __future__ import annotations

PROFILE = "generic_odm"

#: column -> the other path that carries it (legacy audit archive, provenance fields, attributes)
GENERIC_ODM_TECHNICAL = {
    "LSTCHGDT": "last change date of the record (legacy audit trail; certified audit archive)",
    "LSTCHGBY": "last change user of the record (legacy audit trail; certified audit archive)",
    "FRMSTAT": "legacy form status (attributes and certified audit archive)",
    "SIGNFL": "legacy signature flag (ESIG attribute and certified audit archive)",
    "LOCKFL": "legacy lock flag (attributes and certified audit archive)",
    "RECORDID": "legacy record identifier (provenance source_id, archive join key)",
    "ACCSNUM": "central-lab accession number (provenance source_id of the LB item group)",
}
TECHNICAL_LIST = tuple(GENERIC_ODM_TECHNICAL)


def is_technical(column: str) -> bool:
    return column in GENERIC_ODM_TECHNICAL
