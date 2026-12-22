"""Writer of the Rave-shaped ODM 1.3.2 snapshot of R_ist (shape: crates/crucible-pipeline/src/source/rave.rs).

Text is produced directly (no DOM) in a fixed order, so the file is byte-stable. ODM 1.3.2 elements in the default
namespace; the Medidata extension is used the way ``rwslib`` (``rwslib/builders/clinicaldata.py``) writes it:
``mdsol:SubjectKeyType`` on SubjectData, ``mdsol:RecordId`` on ItemGroupData, ``mdsol:SpecifyValue/Verify/Freeze/
Lock`` on ItemData and an ``mdsol:Query`` child with UNPREFIXED attributes. ``xml:lang`` is not written (the reader
refuses an undeclared prefix).
"""

from __future__ import annotations

from collections import Counter
from pathlib import Path
from typing import Iterable

from ...determinism import FIXED_TIME_ISO
from .common import (CODELISTS, COLUMN_DEF, DM_USER, EVENTS, FILE_OID, FORM_ORDER, FORMS, MDSOL_NS, MDV_OID,
                     ODM_NS, SIGNATURE_DEF_OID, SOURCE_SYSTEM, STUDY_OID, SYS_USER, item_oid)
from .shell import FormModel, site_of, user_of


def esc(s: str) -> str:
    return (s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")
            .replace("\n", "&#10;").replace("\r", "&#13;").replace("\t", "&#9;"))


def metadata_xml() -> str:
    out = [f'<MetaDataVersion OID="{MDV_OID}" Name="IST-1 CRF (derived from the published IST variables)">']
    out.append("<Protocol>")
    for n, (eoid, _name) in enumerate(EVENTS, 1):
        out.append(f'<StudyEventRef StudyEventOID="{eoid}" OrderNumber="{n}" Mandatory="No"/>')
    out.append("</Protocol>")
    for eoid, name in EVENTS:
        out.append(f'<StudyEventDef OID="{eoid}" Name="{esc(name)}" Repeating="No" Type="Scheduled">')
        refs = [f for f in FORMS if f[1] == eoid]
        for n, f in enumerate(refs, 1):
            out.append(f'<FormRef FormOID="{f[0]}" OrderNumber="{n}" Mandatory="No"/>')
        out.append("</StudyEventDef>")
    for f in FORMS:
        out.append(f'<FormDef OID="{f[0]}" Name="{esc(f[2])}" Repeating="No">'
                   f'<ItemGroupRef ItemGroupOID="{f[0]}" OrderNumber="1" Mandatory="Yes"/></FormDef>')
    for f in FORMS:
        out.append(f'<ItemGroupDef OID="{f[0]}" Name="{esc(f[2])}" Repeating="No">')
        for n, it in enumerate(f[4], 1):
            out.append(f'<ItemRef ItemOID="{item_oid(it[0])}" OrderNumber="{n}" Mandatory="No"/>')
        out.append("</ItemGroupDef>")
    for f in FORMS:
        for col, dtype, label, _cond, cl in f[4]:
            out.append(f'<ItemDef OID="{item_oid(col)}" Name="{col}" DataType="{dtype}">'
                       f"<Question><TranslatedText>{esc(label)}</TranslatedText></Question>"
                       + (f'<CodeListRef CodeListOID="CL.{cl}"/>' if cl else "") + "</ItemDef>")
    for key, (name, values) in CODELISTS.items():
        out.append(f'<CodeList OID="CL.{key}" Name="{esc(name)}" DataType="text">')
        for coded, decode in values:
            out.append(f'<CodeListItem CodedValue="{esc(coded)}"><Decode><TranslatedText>{esc(decode)}'
                       "</TranslatedText></Decode></CodeListItem>")
        out.append("</CodeList>")
    out.append("</MetaDataVersion>")
    return "\n".join(out)


def header_xml(hospitals: list[tuple[str, str]]) -> str:
    """Everything up to the first SubjectData. ``hospitals``: (HOSPNUM, country code) in ascending order."""
    out = ['<?xml version="1.0" encoding="UTF-8"?>',
           f'<ODM xmlns="{ODM_NS}" xmlns:mdsol="{MDSOL_NS}" ODMVersion="1.3.2" FileType="Snapshot" '
           f'Granularity="All" FileOID="{FILE_OID}" CreationDateTime="{FIXED_TIME_ISO}" '
           f'AsOfDateTime="{FIXED_TIME_ISO}" Originator="CRUCIBLE test data generator" '
           f'SourceSystem="{esc(SOURCE_SYSTEM)}" SourceSystemVersion="1.0">',
           f'<Study OID="{STUDY_OID}"><GlobalVariables><StudyName>IST</StudyName>'
           "<StudyDescription>International Stroke Trial (IST-1): real participant data, IST dataset version 2 "
           "(doi:10.7488/ds/104, ODC-By), in a synthetic Rave export shell</StudyDescription>"
           "<ProtocolName>IST-1</ProtocolName></GlobalVariables>",
           metadata_xml(),
           "</Study>",
           "<AdminData>"]
    for hosp, country in hospitals:
        for role, utype, full in (("crc", "Other", "Clinical research coordinator"),
                                  ("cra", "Sponsor", "Clinical research associate"),
                                  ("pi", "Investigator", "Principal investigator")):
            out.append(f'<User OID="{user_of(hosp, role)}" UserType="{utype}"><LoginName>{user_of(hosp, role)}'
                       f"</LoginName><FullName>{full}, hospital {hosp}</FullName>"
                       f'<LocationRef LocationOID="{site_of(hosp)}"/></User>')
    out.append(f'<User OID="{DM_USER}" UserType="Sponsor"><LoginName>{DM_USER}</LoginName>'
               "<FullName>Coordinating-centre data manager (dataset version 2 corrections)</FullName></User>")
    out.append(f'<User OID="{SYS_USER}" UserType="Other"><LoginName>{SYS_USER}</LoginName>'
               "<FullName>Derivation job (analysis variables)</FullName></User>")
    for hosp, country in hospitals:
        out.append(f'<Location OID="{site_of(hosp)}" Name="IST hospital {hosp} ({country})" LocationType="Site">'
                   f'<MetaDataVersionRef StudyOID="{STUDY_OID}" MetaDataVersionOID="{MDV_OID}" '
                   'EffectiveDate="1991-01-01"/></Location>')
    out.append(f'<SignatureDef OID="{SIGNATURE_DEF_OID}" Methodology="Electronic">'
               "<Meaning>Investigator approval of the form</Meaning>"
               "<LegalReason>I confirm that the data of this form are accurate and complete.</LegalReason>"
               "</SignatureDef>")
    out.append("</AdminData>")
    out.append(f'<ClinicalData StudyOID="{STUDY_OID}" MetaDataVersionOID="{MDV_OID}">')
    return "\n".join(out) + "\n"


FOOTER = "</ClinicalData>\n</ODM>\n"


def subject_xml(p: dict, forms: list[FormModel], audit_counter: list[int], stats: Counter) -> str:
    """One SubjectData; ``audit_counter`` is a one-element list holding the running AuditRecord ID."""
    hosp, key = p["hosp"], f"IST-{p['hosp']}-{p['record']:05d}"
    loc = site_of(hosp)
    out = [f'<SubjectData SubjectKey="{key}" mdsol:SubjectKeyType="SubjectName"><SiteRef LocationOID="{loc}"/>']
    stats["subjects"] += 1
    events: dict[str, list[FormModel]] = {}
    for f in sorted(forms, key=lambda f: FORM_ORDER[f.oid]):
        events.setdefault(f.event, []).append(f)
    for eoid, _n in EVENTS:
        if eoid not in events:
            continue
        stats[f"event:{eoid}"] += 1
        out.append(f'<StudyEventData StudyEventOID="{eoid}" StudyEventRepeatKey="1">')
        for f in events[eoid]:
            stats[f"form:{f.oid}"] += 1
            stats[f"item_group:{f.oid}"] += 1
            out.append(f'<FormData FormOID="{f.oid}" FormRepeatKey="1">')
            out.append(f'<ItemGroupData ItemGroupOID="{f.oid}" ItemGroupRepeatKey="1" '
                       f'mdsol:RecordId="{p["record"] * 16 + FORM_ORDER[f.oid] + 1}">')
            for item in f.items:
                last = len(item.txs) - 1
                for n, tx in enumerate(item.txs):
                    audit_counter[0] += 1
                    attrs = f'ItemOID="{item_oid(item.col)}" TransactionType="{tx.type}"'
                    if tx.value is None:
                        attrs += ' IsNull="Yes"'
                        stats["item_data_null"] += 1
                    else:
                        attrs += f' Value="{esc(tx.value)}"'
                    if n == last:
                        for flag, on in (("Verify", item.verify), ("Freeze", item.freeze), ("Lock", item.lock)):
                            if on:
                                attrs += f' mdsol:{flag}="Yes"'
                                stats[f"attr:{flag}"] += 1
                    stats["item_data"] += 1
                    stats[f"tx:{tx.type}"] += 1
                    stats["audit_records"] += 1
                    audit = (f'<AuditRecord ID="A{audit_counter[0]}"><UserRef UserOID="{tx.user}"/>'
                             f'<LocationRef LocationOID="{loc}"/><DateTimeStamp>{tx.ts}</DateTimeStamp>')
                    if tx.reason:
                        audit += f"<ReasonForChange>{esc(tx.reason)}</ReasonForChange>"
                    audit += "</AuditRecord>"
                    query = ""
                    if n == last and item.query:
                        q = item.query
                        query = "<mdsol:Query " + " ".join(f'{k}="{esc(q[k])}"' for k in
                                                           ("Value", "QueryRepeatKey", "Recipient", "Status",
                                                            "RequiresResponse", "Response") if k in q) + "/>"
                        stats["queries"] += 1
                        stats[f"query:{q['Status']}"] += 1
                    out.append(f"<ItemData {attrs}>{audit}{query}</ItemData>")
            out.append("</ItemGroupData>")
            if f.signature:
                user, ts = f.signature
                out.append(f'<Signature><UserRef UserOID="{user}"/><LocationRef LocationOID="{loc}"/>'
                           f'<SignatureRef SignatureOID="{SIGNATURE_DEF_OID}"/><DateTimeStamp>{ts}</DateTimeStamp>'
                           "</Signature>")
                stats["signatures"] += 1
                stats[f"signature:{f.oid}"] += 1
            out.append("</FormData>")
        out.append("</StudyEventData>")
    out.append("</SubjectData>")
    return "\n".join(out) + "\n"


def write_odm(path: Path, hospitals: list[tuple[str, str]], subjects: Iterable[tuple[dict, list[FormModel]]]) -> Counter:
    stats: Counter = Counter()
    counter = [0]
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(header_xml(hospitals))
        for p, forms in subjects:
            fh.write(subject_xml(p, forms, counter, stats))
        fh.write(FOOTER)
    return stats
