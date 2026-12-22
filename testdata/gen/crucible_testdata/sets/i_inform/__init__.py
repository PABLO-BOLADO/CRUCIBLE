"""I_inform: a small **synthetic** source set in the shape of an Oracle InForm data export (W3).

No real patient data and no real InForm export: every site, subject, value, user and audit
record is invented from the set's fixed seed (docs/25 §7.2). The export has:

* ``source/odm.xml`` — CDISC ODM 1.3.2 snapshot with the casebook hierarchy and audit records;
* ``source/data/{DM,VS,AE}.csv`` — one dataset per form, one row per form instance;
* ``source/dictionary.csv`` and ``source/codelists.csv`` — the data dictionary and codelists;
* ``source/CITATIONS.json`` — the public source of every element and file, each marked
  **unverified against a real export** (see citations.py).

Size: 10 subjects, 2 sites, 4 events per subject, forms DM, VS and AE. ``EXPECTED.json`` states
the facts of the generated package; the set has no target mapping and no oracle load.
"""

from __future__ import annotations

from pathlib import Path

from ...determinism import FIXED_TIME_ISO, write_csv, write_json, write_text
from ...seeds import Seeds
from ...writers.odm import xml_escape
from .citations import ELEMENT_SOURCES, UNVERIFIED

SET_NAME = "I_inform"
REGENERATED_ONLY: tuple[str, ...] = ()

STUDY_OID = "XP-INFORM-SYN-01"
MDV_OID = "MDV.1"
FILE_OID = "ODM.I_INFORM.SYNTHETIC"
ODM_NS = "http://www.cdisc.org/ns/odm/v1.3"
SITES = (
    {"site": "201", "name": "Synthetic InForm site 201", "country": "USA", "tz": "America/New_York"},
    {"site": "202", "name": "Synthetic InForm site 202", "country": "USA", "tz": "America/Los_Angeles"},
)
SUBJECTS_PER_SITE = 5  # 10 subjects in all (<= 60)

CODELISTS = {
    "SEX": (("M", "Male"), ("F", "Female")),
    "RACE": (("WHITE", "White"), ("BLACK", "Black or African American"), ("ASIAN", "Asian"),
             ("OTHER", "Other"), ("UNK", "Unknown")),
    "ETHNIC": (("HISP", "Hispanic or Latino"), ("NOTHISP", "Not Hispanic or Latino"), ("UNK", "Unknown")),
    "COUNTRY": (("USA", "United States"), ("CAN", "Canada"), ("GBR", "United Kingdom"),
                ("DEU", "Germany"), ("ESP", "Spain"), ("POL", "Poland")),
    "AESEV": (("MILD", "Mild"), ("MOD", "Moderate"), ("SEV", "Severe")),
    "NY": (("Y", "Yes"), ("N", "No")),
}
AE_TERMS = ("Headache", "Nausea", "Dizziness", "Fatigue", "Rash")

#: Datasets of the export: (name, form, event, items [(name, label, type, length, codelist)])
DATASETS = {
    "DM": {
        "form": "DM", "event": "SCR",
        "items": [
            ("SEX", "Sex", "codelist", 10, "SEX"),
            ("AGE", "Age in years", "integer", 3, ""),
            ("RACE", "Race", "codelist", 20, "RACE"),
            ("ETHNIC", "Ethnicity", "codelist", 20, "ETHNIC"),
            ("COUNTRY", "Country", "codelist", 10, "COUNTRY"),
            ("RFICDAT", "Date of informed consent", "date", 10, ""),
        ],
        "key": ["SITE", "SUBJECT", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ", "RECORDID"],
    },
    "VS": {
        "form": "VS", "event": "BL",
        "items": [
            ("VSDAT", "Vital signs date", "date", 10, ""),
            ("SYSBP", "Systolic blood pressure", "integer", 3, ""),
            ("DIABP", "Diastolic blood pressure", "integer", 3, ""),
            ("PULSE", "Pulse", "integer", 3, ""),
            ("TEMP", "Temperature", "decimal", 4, ""),
            ("WEIGHT", "Weight", "decimal", 5, ""),
            ("HEIGHT", "Height", "decimal", 5, ""),
        ],
        "key": ["SITE", "SUBJECT", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ", "RECORDID"],
    },
    "AE": {
        "form": "AE", "event": "EOT",
        "items": [
            ("AETERM", "Adverse event term", "text", 100, ""),
            ("AESEV", "Severity", "codelist", 10, "AESEV"),
            ("AESER", "Serious", "codelist", 10, "NY"),
            ("AESTDAT", "Start date", "date", 10, ""),
        ],
        "key": ["SITE", "SUBJECT", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ", "RECORDID"],
    },
}
EVENT_SEQUENCE = ("SCR", "BL", "WK4", "EOT")


def _date(day_offset: int) -> str:
    import datetime as dt

    return (dt.date(2024, 4, 1) + dt.timedelta(days=day_offset)).isoformat()


def _stamp(minute_offset: int) -> str:
    import datetime as dt

    t = dt.datetime(2024, 4, 1, 9, 0, 0) + dt.timedelta(minutes=minute_offset)
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def build_model(seeds: Seeds) -> dict:
    """Build the whole set in memory (deterministic order: site, subject, event, form, item)."""
    v = seeds.stream("values")
    subjects = []
    for site in SITES:
        for n in range(1, SUBJECTS_PER_SITE + 1):
            subjects.append({"site": site["site"], "subject": f"INF-{site['site']}-{n:03d}",
                             "tz": site["tz"], "seq": len(subjects) + 1})

    forms = []
    transactions = []
    audit_minute = 0
    record_counter = 0

    def add_form(subj: dict, event_oid: str, form_oid: str, form_seq: int,
                 values: list[tuple[str, str]]) -> None:
        nonlocal audit_minute, record_counter
        record_counter += 1
        record_id = f"IG-{record_counter:05d}"
        form = {
            "site": subj["site"], "subject": subj["subject"], "event_oid": event_oid,
            "event_seq": 1, "form_oid": form_oid, "form_seq": form_seq,
            "item_group_oid": form_oid, "item_group_seq": 1, "record_id": record_id,
            "values": dict(values),
        }
        forms.append(form)
        for item, value in values:
            audit_minute += 1
            transactions.append({
                "site": subj["site"], "subject": subj["subject"], "event_oid": event_oid,
                "event_seq": 1, "form_oid": form_oid, "form_seq": form_seq,
                "item_group_oid": form_oid, "item_group_seq": 1, "record_id": record_id,
                "item": item, "value": value,
                "audit": {
                    "user_oid": f"site{subj['site']}.crc1",
                    "location_oid": f"SITE.{subj['site']}",
                    "datetime": _stamp(audit_minute),
                    "source_id": record_id,
                },
            })

    for subj in subjects:
        base = subj["seq"] * 4
        add_form(subj, "SCR", "DM", 1, [
            ("SEX", v.choice([c for c, _ in CODELISTS["SEX"]])),
            ("AGE", str(v.randint(22, 75))),
            ("RACE", v.choice([c for c, _ in CODELISTS["RACE"]])),
            ("ETHNIC", v.choice([c for c, _ in CODELISTS["ETHNIC"]])),
            ("COUNTRY", "USA"),
            ("RFICDAT", _date(base)),
        ])
        for event_oid, day in (("BL", base + 7), ("WK4", base + 35)):
            add_form(subj, event_oid, "VS", 1, [
                ("VSDAT", _date(day)),
                ("SYSBP", str(v.randint(100, 155))),
                ("DIABP", str(v.randint(60, 96))),
                ("PULSE", str(v.randint(55, 95))),
                ("TEMP", f"{v.uniform(36.2, 37.4):.1f}"),
                ("WEIGHT", f"{v.uniform(55.0, 95.0):.1f}"),
                ("HEIGHT", f"{v.uniform(155.0, 190.0):.1f}"),
            ])
        n_ae = v.weighted_choice([0, 1, 2], [25, 50, 25])
        for k in range(1, n_ae + 1):
            add_form(subj, "EOT", "AE", k, [
                ("AETERM", v.choice(AE_TERMS)),
                ("AESEV", v.choice([c for c, _ in CODELISTS["AESEV"]])),
                ("AESER", v.choice([c for c, _ in CODELISTS["NY"]])),
                ("AESTDAT", _date(base + 50 + k)),
            ])
    return {"subjects": subjects, "forms": forms, "transactions": transactions}


def _attrs(items) -> str:
    return "".join(f' {k}="{xml_escape(str(v))}"' for k, v in items if v is not None)


def write_odm(model: dict, path: Path) -> int:
    """Write the InForm-shaped ODM 1.3.2 snapshot (standard ODM, fixed indentation, LF, UTF-8)."""
    lines: list[str] = []
    depth = 0

    def w(line: str) -> None:
        lines.append("  " * depth + line)

    w('<?xml version="1.0" encoding="UTF-8"?>')
    w(f'<ODM xmlns="{ODM_NS}"' + _attrs([
        ("ODMVersion", "1.3.2"), ("FileType", "Snapshot"), ("Granularity", "All"),
        ("FileOID", FILE_OID), ("CreationDateTime", FIXED_TIME_ISO),
        ("SourceSystem", "ORACLE-INFORM"), ("SourceSystemVersion", "6.x-SYNTHETIC"),
    ]) + ">")
    depth += 1
    w("<AdminData>")
    depth += 1
    for s in SITES:
        s_ = s["site"]
        for role in ("crc1", "pi"):
            oid = f"site{s_}.{role}"
            w(f'<User{_attrs([("OID", oid)])}>')
            depth += 1
            w(f"<LoginName>{xml_escape(oid, False)}</LoginName>")
            w(f"<DisplayName>{xml_escape(oid, False)}</DisplayName>")
            w(f'<LocationRef{_attrs([("LocationOID", f"SITE.{s_}")])}/>')
            depth -= 1
            w("</User>")
    for s in SITES:
        w(f'<Location{_attrs([("OID", f"SITE.{s["site"]}"), ("Name", s["name"]), ("LocationType", "Site")])}>')
        depth += 1
        w(f'<MetaDataVersionRef{_attrs([("StudyOID", STUDY_OID), ("MetaDataVersionOID", MDV_OID), ("EffectiveDate", "2024-01-01")])}/>')
        depth -= 1
        w("</Location>")
    w(f'<SignatureDef{_attrs([("OID", "SD.PI"), ("Methodology", "Electronic")])}>')
    depth += 1
    w("<Meaning>Investigator approval of the casebook</Meaning>")
    w("<LegalReason>I approve the data of this casebook as accurate and complete.</LegalReason>")
    depth -= 1
    w("</SignatureDef>")
    depth -= 1
    w("</AdminData>")

    forms_by_subject: dict[str, list[dict]] = {}
    for f in model["forms"]:
        forms_by_subject.setdefault(f["subject"], []).append(f)
    trans_by_form: dict[tuple, list[dict]] = {}
    for t in model["transactions"]:
        trans_by_form.setdefault((t["subject"], t["event_oid"], t["event_seq"], t["form_oid"],
                                  t["form_seq"]), []).append(t)
    items_of = {name: d["items"] for name, d in DATASETS.items()}

    w(f'<ClinicalData{_attrs([("StudyOID", STUDY_OID), ("MetaDataVersionOID", MDV_OID)])}>')
    depth += 1
    for subj in model["subjects"]:
        w(f'<SubjectData{_attrs([("SubjectKey", subj["subject"])])}>')
        depth += 1
        w(f'<SiteRef{_attrs([("LocationOID", f"SITE.{subj["site"]}")])}/>')
        events = {}
        for f in forms_by_subject.get(subj["subject"], []):
            events.setdefault((f["event_oid"], f["event_seq"]), []).append(f)
        for (event_oid, event_seq), forms in events.items():
            w(f'<StudyEventData{_attrs([("StudyEventOID", event_oid), ("StudyEventRepeatKey", str(event_seq))])}>')
            depth += 1
            for form in forms:
                w(f'<FormData{_attrs([("FormOID", form["form_oid"]), ("FormRepeatKey", str(form["form_seq"]))])}>')
                depth += 1
                w(f'<ItemGroupData{_attrs([("ItemGroupOID", form["item_group_oid"]), ("ItemGroupRepeatKey", str(form["item_group_seq"]))])}>')
                depth += 1
                key = (form["subject"], form["event_oid"], form["event_seq"], form["form_oid"],
                       form["form_seq"])
                rows = {t["item"]: t for t in trans_by_form.get(key, [])}
                for item_name, _label, _type, _length, _codelist in items_of[form["form_oid"]]:
                    t = rows.get(item_name)
                    if t is None:
                        continue
                    w(f'<ItemData{_attrs([("ItemOID", item_name), ("Value", t["value"])])}>')
                    depth += 1
                    aud = t["audit"]
                    w("<AuditRecord>")
                    depth += 1
                    w(f'<UserRef{_attrs([("UserOID", aud["user_oid"])])}/>')
                    w(f'<LocationRef{_attrs([("LocationOID", aud["location_oid"])])}/>')
                    w(f'<DateTimeStamp>{xml_escape(aud["datetime"], False)}</DateTimeStamp>')
                    w(f'<SourceID>{xml_escape(aud["source_id"], False)}</SourceID>')
                    depth -= 1
                    w("</AuditRecord>")
                    depth -= 1
                    w("</ItemData>")
                depth -= 1
                w("</ItemGroupData>")
                depth -= 1
                w("</FormData>")
            depth -= 1
            w("</StudyEventData>")
        depth -= 1
        w("</SubjectData>")
    depth -= 1
    w("</ClinicalData>")
    depth -= 1
    w("</ODM>")
    write_text(path, "\n".join(lines) + "\n")
    return len(lines)


def write_tables(model: dict, data_dir: Path) -> dict:
    """Write one CSV per form (``data/<DS>.csv``) in the InForm-style row-per-form layout."""
    rows_by_ds: dict[str, list[list[str]]] = {name: [] for name in DATASETS}
    for f in model["forms"]:
        ds = f["form_oid"]
        spec = DATASETS[ds]
        row = [f["site"], f["subject"], f["event_oid"], str(f["event_seq"]), f["form_oid"],
               str(f["form_seq"]), f["item_group_oid"], str(f["item_group_seq"]), f["record_id"]]
        row += [f["values"].get(item, "") for item, *_ in spec["items"]]
        rows_by_ds[ds].append(row)
    counts = {}
    for ds in sorted(DATASETS):
        spec = DATASETS[ds]
        header = list(spec["key"]) + [item for item, *_ in spec["items"]]
        counts[ds] = write_csv(data_dir / f"{ds}.csv", header, rows_by_ds[ds])
    return counts


def dictionary_rows() -> list[list[str]]:
    """Rows of ``dictionary.csv``: one per variable of every dataset (structural then items)."""
    out = []
    for ds in sorted(DATASETS):
        spec = DATASETS[ds]
        structural_labels = {
            "SITE": "Site identifier", "SUBJECT": "Subject identifier", "EVENTOID": "Visit OID",
            "EVENTSEQ": "Visit repeat key", "FORMOID": "Form OID", "FORMSEQ": "Form repeat key",
            "IGOID": "Item group OID", "IGSEQ": "Item group repeat key", "RECORDID": "Record identifier",
        }
        for col in spec["key"]:
            out.append([ds, col, structural_labels.get(col, col), "text", "40", "", "key", "system",
                        "citations:in_form_export"])
        for item, label, type_, length, codelist in spec["items"]:
            out.append([ds, item, label, type_, str(length), codelist, "item", "CRF",
                        "citations:in_form_dictionary"])
    return out


def codelist_rows() -> list[list[str]]:
    out = []
    for name in sorted(CODELISTS):
        for code, decode in CODELISTS[name]:
            out.append([name, code, decode])
    return out


def expected_document(model: dict, table_counts: dict, xml_counts: dict) -> dict:
    subjects_by_site: dict[str, int] = {}
    for s in model["subjects"]:
        subjects_by_site[s["site"]] = subjects_by_site.get(s["site"], 0) + 1
    forms_by_name: dict[str, int] = {}
    for f in model["forms"]:
        forms_by_name[f["form_oid"]] = forms_by_name.get(f["form_oid"], 0) + 1
    dict_rows = dictionary_rows()
    codelist_rows_ = codelist_rows()
    return {
        "set": SET_NAME,
        "profile": "inform",
        "synthetic": True,
        "unverified_against_real_export": True,
        "design_sha256": None,
        "note": (
            "Synthetic source set in the shape of an Oracle InForm data export: ODM 1.3.2 plus CSV "
            "datasets with a data dictionary and codelists. No real patient data and no real InForm "
            "export. EXPECTED.json states only the facts of the generated package; the set has no "
            "target mapping and no oracle load."
        ),
        "source": {
            "package": "source/package.json",
            "format": "Oracle InForm-style export (ODM 1.3.2 + CSV datasets + data dictionary)",
            "odm": "source/odm.xml",
            "study_oid": STUDY_OID,
            "mdv_oid": MDV_OID,
            "file_oid": FILE_OID,
            "sites": len(SITES),
            "subjects": len(model["subjects"]),
            "subjects_by_site": dict(sorted(subjects_by_site.items())),
            "events": len(model["subjects"]) * len(EVENT_SEQUENCE),
            "event_oids": list(EVENT_SEQUENCE),
            "forms": len(model["forms"]),
            "forms_by_name": dict(sorted(forms_by_name.items())),
            "item_groups": len(model["forms"]),
            "item_data": xml_counts["item_data"],
            "item_values": len(model["transactions"]),
            "audit_records": xml_counts["audit_records"],
            "datasets": {ds: {"rows": table_counts[ds], "columns": len(DATASETS[ds]["key"]) +
                              len(DATASETS[ds]["items"])} for ds in sorted(DATASETS)},
            "dataset_rows": dict(sorted(table_counts.items())),
            "dictionary_variables": len(dict_rows),
            "codelists": sorted(CODELISTS),
            "codelist_codes": len(codelist_rows_),
            "xml_counts": xml_counts,
            "codelists_map": {name: [{"code": c, "decode": d} for c, d in CODELISTS[name]]
                              for name in sorted(CODELISTS)},
        },
        "citations": {
            "file": "source/CITATIONS.json",
            "elements": len(ELEMENT_SOURCES),
            "status": UNVERIFIED,
        },
        "gate1": {"stops": [], "duplicate_rows": 0},
        "pairs": [],
        "exclusion_register": {"entries": 0, "by_reason": {}},
        "package": {"per_level": {k: 0 for k in ("subjects", "events_occurred", "events_dno", "forms",
                                                 "item_groups", "item_values")}},
        "readback": {"equal": 0, "READBACK_MISMATCH": 0, "RULE_EFFECT": 0, "DEST_REJECTED": 0,
                     "HELD": 0, "only_in_v": 0, "system_queries": 0},
        "variants": {},
        "profile_status": (
            "synthetic source only: no reader in crates/ and no host run yet; the run in the InForm "
            "profile is W3 work in crates/ (marked to be executed in delivery/validation/PQ_PROTOCOL.md)"
        ),
    }


def source_documents() -> dict:
    return {
        "set": SET_NAME,
        "synthetic": True,
        "unverified_against_real_export": True,
        "status_note": (
            "Synthetic test set built from public documentation. No real Oracle InForm export was "
            "available; every element and file below is 'unverified against a real export' and must "
            "be checked against a customer export before a migration."
        ),
        "profile": "inform",
        "elements": ELEMENT_SOURCES,
    }


def build(out_root: Path | None = None) -> dict:
    """Generate ``testdata/I_inform`` (or ``out_root/I_inform``) deterministically."""
    from ...manifest import write_manifest
    from ...paths import set_dir

    seeds = Seeds(SET_NAME)
    model = build_model(seeds)
    root = set_dir(SET_NAME, out_root)
    if root.exists():
        import shutil

        shutil.rmtree(root)
    root.mkdir(parents=True, exist_ok=True)

    lines = write_odm(model, root / "source" / "odm.xml")
    table_counts = write_tables(model, root / "source" / "data")
    write_csv(root / "source" / "dictionary.csv",
              ["dataset", "variable", "label", "type", "length", "codelist", "role", "origin", "citations"],
              dictionary_rows())
    write_csv(root / "source" / "codelists.csv", ["codelist", "code", "decode"], codelist_rows())

    import xml.etree.ElementTree as ET

    ns = {"o": ODM_NS}
    tree = ET.parse(root / "source" / "odm.xml")
    root_el = tree.getroot()
    xml_counts = {
        "subjects": len(root_el.findall(".//o:SubjectData", ns)),
        "study_events": len(root_el.findall(".//o:StudyEventData", ns)),
        "forms": len(root_el.findall(".//o:FormData", ns)),
        "item_groups": len(root_el.findall(".//o:ItemGroupData", ns)),
        "item_data": len(root_el.findall(".//o:ItemData", ns)),
        "audit_records": len(root_el.findall(".//o:AuditRecord", ns)),
        "lines": lines,
    }
    write_json(root / "source" / "CITATIONS.json", source_documents())
    write_json(root / "source" / "package.json", {
        "format": "crucible.inform_like_export.v1",
        "source_profile": "inform",
        "study": STUDY_OID,
        "odm": "odm.xml",
        "tables": {ds: f"data/{ds}.csv" for ds in sorted(DATASETS)},
        "dictionary": "dictionary.csv",
        "codelists": "codelists.csv",
        "synthetic": True,
        "unverified_against_real_export": True,
        "citations": "CITATIONS.json",
    })
    write_text(root / "README", (
        "I_inform — synthetic Oracle InForm-style export (W3), no real patient data.\n\n"
        "ODM 1.3.2 (source/odm.xml) and one CSV per form (source/data/*.csv) with a data dictionary\n"
        "(source/dictionary.csv) and codelists (source/codelists.csv). Every element and file is\n"
        "cited in source/CITATIONS.json and is 'unverified against a real export'. Generated from\n"
        "the fixed seed by `python -m crucible_testdata I_inform` (docs/25 section 5C).\n"
    ))
    write_json(root / "EXPECTED.json", expected_document(model, table_counts, xml_counts))
    write_json(root / "seed.json", seeds.seed_json())
    manifest = write_manifest(root, SET_NAME, seeds.master)
    return {
        "set": SET_NAME,
        "path": str(root),
        "files": len(manifest["files"]),
        "bytes": sum(f["bytes"] for f in manifest["files"]),
        "subjects": len(model["subjects"]),
        "forms": len(model["forms"]),
    }


__all__ = ["SET_NAME", "REGENERATED_ONLY", "build", "build_model", "ELEMENT_SOURCES", "UNVERIFIED"]
