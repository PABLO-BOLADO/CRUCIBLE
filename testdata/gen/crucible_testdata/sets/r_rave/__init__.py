"""R_rave: a small **synthetic** source set in the shape of a Medidata Rave ODM extract (W3).

No real patient data and no real Rave export: every site, subject, value, user, query and
signature is invented by the generator from the set's fixed seed (docs/25 §7.2). The package
follows the Rave ODM shapes of Medidata's public open-source ``rwslib`` builders
(``rwslib/builders/clinicaldata.py``): ODM 1.3.2 snapshot with ``MetaDataVersion``,
``ItemGroupDef``/``ItemRef`` and ``FORM.FIELD`` item OIDs, ODM ``AuditRecord`` (the only audit
record), ODM ``Signature`` on the form, ``IsNull``/``TransactionType``, and the public ``mdsol:``
extension namespace (``http://www.mdsol.com/ns/odm/metadata``) for ``mdsol:Verify``/``Freeze``/
``Lock``, ``mdsol:SpecifyValue``, ``mdsol:RecordId``, ``mdsol:SubjectKeyType`` and
``mdsol:Query`` (unprefixed ``Value``/``QueryRepeatKey``/``Recipient``/``Status``/
``RequiresResponse``/``Response``). Every element has its public source in
``source/CITATIONS.json`` and is marked **unverified against a real export** (see citations.py).

Size: 12 subjects, 2 sites, SCR and WK02 for every subject and EOT when the AE form has rows
(up to 3 events per subject); forms DM, VS and AE. ``EXPECTED.json`` states the facts of the
generated package (counts read from the model and the written XML, never from CRUCIBLE); the set
has no target mapping and no oracle load.
"""

from __future__ import annotations

from pathlib import Path

from ...determinism import FIXED_TIME_ISO, write_json, write_text
from ...seeds import Seeds
from ...writers.odm import xml_escape  # ODM 1.3.2 escaping helpers
from .citations import ELEMENT_SOURCES, UNVERIFIED

SET_NAME = "R_rave"
REGENERATED_ONLY: tuple[str, ...] = ()

STUDY_OID = "XP-RAVE-SYN-01"
MDV_OID = "MDV.1"
FILE_OID = "ODM.R_RAVE.SYNTHETIC"
SIGNATURE_OID = "SD.PI"
ODM_NS = "http://www.cdisc.org/ns/odm/v1.3"
MDSOL_NS = "http://www.mdsol.com/ns/odm/metadata"
SITES = (
    {"site": "101", "name": "Synthetic Rave site 101", "country": "USA", "tz": "America/New_York"},
    {"site": "102", "name": "Synthetic Rave site 102", "country": "USA", "tz": "America/Chicago"},
)
SUBJECTS_PER_SITE = 6  # 12 subjects in all (the set stays small, <= 60)

#: Forms of the synthetic CRF: form OID -> item short names in CRF (ItemRef) order.
FORMS = {
    "DM": ("SEX", "AGE", "RACE", "ETHNIC", "ARM", "RFICDAT"),
    "VS": ("VSDAT", "SYSBP", "DIABP", "PULSE", "VSPOS"),
    "AE": ("AETERM", "AESEV", "AESER", "AESTDAT"),
}

#: Codelists used by the synthetic CRF (study codelists, not a licensed dictionary).
CODELISTS = {
    "SEX": ("M", "F"),
    "RACE": ("WHITE", "BLACK", "ASIAN", "OTHER", "UNK"),
    "ETHNIC": ("HISP", "NOTHISP", "UNK"),
    "ARM": ("A", "B"),
    "VSPOS": ("SITTING", "SUPINE"),
    "AESEV": ("MILD", "MOD", "SEV"),
    "NY": ("Y", "N"),
}
AE_TERMS = ("Headache", "Nausea", "Dizziness", "Fatigue", "Rash")

#: rwslib ``MdsolQuery`` Status values and Recipient examples.
QUERY_STATUSES = ("Open", "Answered", "Closed", "Cancelled", "Forwarded")
RECIPIENTS = ("Site from System", "Site from CRA", "System from Site")
QUERY_TEXTS = (
    "Please verify this value against the source document.",
    "Value confirmed with the site; the source document says otherwise.",
    "Site corrected the value; query closed.",
    "Query withdrawn: it was raised on the wrong item.",
    "Forwarded to the medical monitor for review.",
    "Please confirm the date against the source document.",
)
RESPONSE_TEXTS = {
    "Answered": "Confirmed against the source document.",
    "Closed": "Site corrected the value; query closed.",
}
SPECIFY_TEXTS = (
    "Pacific islander, Tonga",
    "Mixed heritage, please see source",
    "Aboriginal Australian",
    "Other, described on the source worksheet",
)


def _date(day_offset: int) -> str:
    """ISO date in a fixed synthetic range (no wall clock)."""
    import datetime as dt

    return (dt.date(2024, 3, 1) + dt.timedelta(days=day_offset)).isoformat()


def _stamp(minute_offset: int) -> str:
    import datetime as dt

    t = dt.datetime(2024, 3, 1, 9, 0, 0) + dt.timedelta(minutes=minute_offset)
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def build_model(seeds: Seeds) -> dict:
    """Build the whole set in memory: sites, subjects, events, forms, items and extensions.

    Order is the generation order (site, subject, event, form, item) and is deterministic."""
    v = seeds.stream("values")

    subjects = []
    seq = 0
    for site in SITES:
        for n in range(1, SUBJECTS_PER_SITE + 1):
            seq += 1
            subjects.append({"site": site["site"], "subject": f"RAVE-{site['site']}-{n:03d}",
                             "tz": site["tz"], "seq": seq})

    events: list[dict] = []
    forms: list[dict] = []
    transactions: list[dict] = []
    queries: list[dict] = []
    signatures: list[dict] = []
    audit_minute = 0
    record_counter = 0

    for subj in subjects:
        site = subj["site"]
        subj_id = subj["subject"]
        base_day = subj["seq"] * 3
        seen_events: set[str] = set()

        def add_event(event_oid: str, form_oid: str, form_seq: int,
                      form_items: list[tuple[str, str]], *,
                      flags: dict[str, dict[str, str]] | None = None,
                      specify: dict[str, str] | None = None,
                      null_items: set[str] | None = None,
                      repeating_form: bool = False) -> None:
            nonlocal audit_minute, record_counter
            if event_oid not in seen_events:
                seen_events.add(event_oid)
                events.append({"site": site, "subject": subj_id, "event_oid": event_oid,
                               "event_repeat_key": "1"})
            record_counter += 1
            form = {
                "site": site, "subject": subj_id, "event_oid": event_oid, "event_repeat_key": "1",
                "form_oid": form_oid, "form_repeat_key": str(form_seq),
                "record_id": f"R{record_counter:05d}", "repeating": repeating_form,
            }
            forms.append(form)
            flags = flags or {}
            specify = specify or {}
            null_items = null_items or set()
            for item, value in form_items:
                audit_minute += 1
                is_null = item in null_items
                transactions.append({
                    "site": site, "subject": subj_id, "event_oid": event_oid, "event_repeat_key": "1",
                    "form_oid": form_oid, "form_repeat_key": str(form_seq),
                    "item_group_oid": form_oid, "item_group_repeat_key": "1",
                    "item": f"{form_oid}.{item}", "value": None if is_null else value,
                    "transaction_type": "Insert", "is_null": is_null,
                    "flags": dict(flags.get(item, {})), "specify": specify.get(item),
                    "audit": {
                        "user_oid": f"site{site}.crc1", "location_oid": f"SITE.{site}",
                        "datetime": _stamp(audit_minute), "reason": None,
                        "source_id": form["record_id"],
                    },
                })
            return None

        # --- SCR: DM and VS ------------------------------------------------
        sex = v.choice(CODELISTS["SEX"])
        age = v.randint(21, 79)
        race = v.choice(CODELISTS["RACE"])
        ethnic = v.choice(CODELISTS["ETHNIC"])
        arm = v.choice(CODELISTS["ARM"])
        # one subject has the race item explicitly IsNull (never entered / cleared)
        null_race = subj["seq"] == 4
        if null_race:
            race = ""
        dm_specify = {"RACE": SPECIFY_TEXTS[(subj["seq"] - 1) % len(SPECIFY_TEXTS)]} if race == "OTHER" else {}
        add_event("SCR", "DM", 1, [
            ("SEX", sex), ("AGE", str(age)), ("RACE", race), ("ETHNIC", ethnic),
            ("ARM", arm), ("RFICDAT", _date(base_day)),
        ], flags={"SEX": {"Verify": "Yes"}, "AGE": {"Freeze": "Yes"}, "ARM": {"Lock": "Yes"}},
            specify=dm_specify, null_items={"RACE"} if null_race else set())
        add_event("SCR", "VS", 1, [
            ("VSDAT", _date(base_day)),
            ("SYSBP", str(v.randint(100, 158))), ("DIABP", str(v.randint(60, 98))),
            ("PULSE", str(v.randint(55, 95))), ("VSPOS", v.choice(CODELISTS["VSPOS"])),
        ], flags={"VSDAT": {"Verify": "Yes"}})

        # an update transaction on one seeded DM item (audit trail of a change)
        if subj["seq"] in (2, 5, 8, 11):
            audit_minute += 1
            new_age = str(age + (1 if age < 79 else -1))
            target = next(t for t in transactions
                          if t["subject"] == subj_id and t["event_oid"] == "SCR"
                          and t["item"] == "DM.AGE" and t["transaction_type"] == "Insert")
            transactions.append({
                **{k: target[k] for k in ("site", "subject", "event_oid", "event_repeat_key", "form_oid",
                                          "form_repeat_key", "item_group_oid", "item_group_repeat_key", "item")},
                "value": new_age, "transaction_type": "Update", "is_null": False,
                "flags": {}, "specify": None,
                "audit": {
                    "user_oid": f"site{site}.crc1", "location_oid": f"SITE.{site}",
                    "datetime": _stamp(audit_minute), "reason": "Transcription error",
                    "source_id": target["audit"]["source_id"],
                },
            })

        # --- WK02: VS ------------------------------------------------------
        add_event("WK02", "VS", 1, [
            ("VSDAT", _date(base_day + 14)),
            ("SYSBP", str(v.randint(100, 158))), ("DIABP", str(v.randint(60, 98))),
            ("PULSE", str(v.randint(55, 95))), ("VSPOS", v.choice(CODELISTS["VSPOS"])),
        ], flags={"VSDAT": {"Verify": "Yes"}})

        # --- EOT: AE (repeating form; 0 to 2 rows) -------------------------
        n_ae = v.weighted_choice([0, 1, 2], [25, 50, 25])
        for k in range(1, n_ae + 1):
            add_event("EOT", "AE", k, [
                ("AETERM", v.choice(AE_TERMS)),
                ("AESEV", v.choice(CODELISTS["AESEV"])),
                ("AESER", v.choice(CODELISTS["NY"])),
                ("AESTDAT", _date(base_day + 20 + k)),
            ], repeating_form=True)

        # --- signature on the DM form (ODM Signature) ----------------------
        dm_form = next(f for f in forms if f["subject"] == subj_id and f["event_oid"] == "SCR"
                       and f["form_oid"] == "DM")
        signatures.append({
            "form": dm_form, "signer_oid": f"site{site}.pi",
            "signature_oid": SIGNATURE_OID, "datetime": _stamp(audit_minute + 30),
        })

    # guarantee at least one "other, specify" item in the synthetic set
    dm_race_tx = [t for t in transactions
                  if t["item"] == "DM.RACE" and t["transaction_type"] == "Insert"]
    if not any(t["value"] == "OTHER" for t in dm_race_tx):
        pick = next(t for t in dm_race_tx if not t["is_null"])
        pick["value"] = "OTHER"
        pick["specify"] = SPECIFY_TEXTS[0]
    if not any(t["specify"] is not None for t in transactions):
        raise AssertionError("the synthetic model must carry at least one mdsol:SpecifyValue")

    # --- one query per thread on the final transaction of an item (ITEM level)
    final_transaction: dict[tuple, dict] = {}
    for t in transactions:
        key = (t["subject"], t["event_oid"], t["event_repeat_key"], t["form_oid"],
               t["form_repeat_key"], t["item"])
        final_transaction[key] = t
    candidates = [t for t in final_transaction.values() if not t["is_null"] and t["value"] is not None]
    candidates.sort(key=lambda t: (t["subject"], t["event_oid"], t["form_oid"],
                                   t["form_repeat_key"], t["item"]))
    statuses = ("Open", "Answered", "Closed", "Cancelled", "Forwarded", "Open")
    for n in range(1, 7):
        s_thread = seeds.stream(f"query-{n}")
        target = candidates[s_thread.below(len(candidates))]
        status = statuses[n - 1]
        response = RESPONSE_TEXTS.get(status)
        queries.append({
            "target": {k: target[k] for k in ("site", "subject", "event_oid", "event_repeat_key",
                                              "form_oid", "form_repeat_key", "item")},
            "value": QUERY_TEXTS[n - 1],
            "query_repeat_key": str(n),
            "recipient": RECIPIENTS[(n - 1) % len(RECIPIENTS)],
            "status": status,
            "requires_response": "Yes" if status in ("Open", "Forwarded") else "No",
            "response": response,
            "messages_count": 2 if response else 1,
        })

    return {
        "subjects": subjects, "events": events, "forms": forms, "transactions": transactions,
        "queries": queries, "signatures": signatures,
    }


def _attrs(items) -> str:
    return "".join(f' {k}="{xml_escape(str(v))}"' for k, v in items if v is not None)


def _mdsol_attrs(items) -> str:
    return "".join(f' mdsol:{k}="{xml_escape(str(v))}"' for k, v in items if v is not None)


def write_odm(model: dict, path: Path) -> dict:
    """Write the Rave-shaped ODM 1.3.2 snapshot (fixed indentation, LF, UTF-8, no BOM)."""
    lines: list[str] = []
    depth = 0

    def w(line: str) -> None:
        lines.append("  " * depth + line)

    w('<?xml version="1.0" encoding="UTF-8"?>')
    w(
        f'<ODM xmlns="{ODM_NS}" xmlns:mdsol="{MDSOL_NS}"'
        + _attrs([
            ("ODMVersion", "1.3.2"), ("FileType", "Snapshot"), ("Granularity", "All"),
            ("FileOID", FILE_OID), ("CreationDateTime", FIXED_TIME_ISO),
            ("SourceSystem", "MEDIDATA-RAVE"), ("SourceSystemVersion", "2024.1-SYNTHETIC"),
        ]) + ">"
    )
    depth += 1

    # --- Study / MetaDataVersion with one ItemGroupDef per form -------------
    w(f'<Study{_attrs([("OID", STUDY_OID)])}>')
    depth += 1
    w(f'<MetaDataVersion{_attrs([("OID", MDV_OID), ("Name", "Synthetic CRF v1"), ("Description", "Synthetic Rave-shaped CRF")])}>')
    depth += 1
    for form_oid, items in FORMS.items():
        w(f'<ItemGroupDef{_attrs([("OID", form_oid), ("Name", form_oid), ("Repeating", "Yes" if form_oid == "AE" else "No"), ("SASDatasetName", form_oid)])}>')
        depth += 1
        for index, item in enumerate(items, start=1):
            w(f'<ItemRef{_attrs([("ItemOID", f"{form_oid}.{item}"), ("OrderNumber", str(index)), ("Mandatory", "No")])}/>')
        depth -= 1
        w("</ItemGroupDef>")
    depth -= 1
    w("</MetaDataVersion>")
    depth -= 1
    w("</Study>")

    # --- AdminData -----------------------------------------------------------
    users: dict[str, dict] = {}
    for s in SITES:
        site = s["site"]
        for role in ("crc1", "cra1", "pi"):
            oid = f"site{site}.{role}"
            users[oid] = {"oid": oid, "login": oid, "location": f"SITE.{site}"}
    w("<AdminData>")
    depth += 1
    for u in sorted(users.values(), key=lambda x: x["oid"]):
        w(f'<User{_attrs([("OID", u["oid"])])}>')
        depth += 1
        w(f'<LoginName>{xml_escape(u["login"], False)}</LoginName>')
        w(f'<DisplayName>{xml_escape(u["login"], False)}</DisplayName>')
        w(f'<LocationRef{_attrs([("LocationOID", u["location"])])}/>')
        depth -= 1
        w("</User>")
    for s in SITES:
        w(f'<Location{_attrs([("OID", f"SITE.{s["site"]}"), ("Name", s["name"]), ("LocationType", "Site")])}>')
        depth += 1
        w(f'<MetaDataVersionRef{_attrs([("StudyOID", STUDY_OID), ("MetaDataVersionOID", MDV_OID), ("EffectiveDate", "2024-01-01")])}/>')
        depth -= 1
        w("</Location>")
    w(f'<SignatureDef{_attrs([("OID", SIGNATURE_OID), ("Methodology", "Electronic")])}>')
    depth += 1
    w("<Meaning>Investigator approval of the casebook</Meaning>")
    w("<LegalReason>I approve the data of this casebook as accurate and complete.</LegalReason>")
    depth -= 1
    w("</SignatureDef>")
    depth -= 1
    w("</AdminData>")

    # --- indexes -------------------------------------------------------------
    trans_by_form: dict[tuple, list[dict]] = {}
    for t in model["transactions"]:
        key = (t["subject"], t["event_oid"], t["event_repeat_key"], t["form_oid"], t["form_repeat_key"])
        trans_by_form.setdefault(key, []).append(t)
    queries_by_item: dict[tuple, list[dict]] = {}
    for query in model["queries"]:
        t = query["target"]
        key = (t["subject"], t["event_oid"], t["event_repeat_key"], t["form_oid"],
               t["form_repeat_key"], t["item"])
        queries_by_item.setdefault(key, []).append(query)
    sig_by_form: dict[tuple, list[dict]] = {}
    for sig in model["signatures"]:
        f = sig["form"]
        sig_by_form.setdefault((f["subject"], f["event_oid"], f["event_repeat_key"],
                                f["form_oid"], f["form_repeat_key"]), []).append(sig)
    events_by_subject: dict[str, list[dict]] = {}
    for e in model["events"]:
        events_by_subject.setdefault(e["subject"], []).append(e)
    forms_by_event: dict[tuple, list[dict]] = {}
    for f in model["forms"]:
        forms_by_event.setdefault((f["subject"], f["event_oid"], f["event_repeat_key"]), []).append(f)

    # --- ClinicalData --------------------------------------------------------
    w(f'<ClinicalData{_attrs([("StudyOID", STUDY_OID), ("MetaDataVersionOID", MDV_OID)])}>')
    depth += 1
    for subj in model["subjects"]:
        site, subj_id = subj["site"], subj["subject"]
        w(f'<SubjectData{_attrs([("SubjectKey", subj_id)])}{_mdsol_attrs([("SubjectKeyType", "SubjectName")])}>')
        depth += 1
        w(f'<SiteRef{_attrs([("LocationOID", f"SITE.{site}")])}/>')
        for ev in events_by_subject.get(subj_id, []):
            w(f'<StudyEventData{_attrs([("StudyEventOID", ev["event_oid"]), ("StudyEventRepeatKey", ev["event_repeat_key"])])}>')
            depth += 1
            for form in forms_by_event.get((subj_id, ev["event_oid"], ev["event_repeat_key"]), []):
                fkey = (form["subject"], form["event_oid"], form["event_repeat_key"],
                        form["form_oid"], form["form_repeat_key"])
                w(f'<FormData{_attrs([("FormOID", form["form_oid"]), ("FormRepeatKey", form["form_repeat_key"])])}>')
                depth += 1
                w(
                    f'<ItemGroupData{_attrs([("ItemGroupOID", form["form_oid"]), ("ItemGroupRepeatKey", "1")])}'
                    + _mdsol_attrs([("RecordId", form["record_id"])]) + ">"
                )
                depth += 1
                rows = trans_by_form.get(fkey, [])
                ordered_items = [f"{form['form_oid']}.{name}" for name in FORMS[form["form_oid"]]]
                extra = [t["item"] for t in rows if t["item"] not in ordered_items]
                for item in ordered_items + list(dict.fromkeys(extra)):
                    item_rows = [t for t in rows if t["item"] == item]
                    for index, t in enumerate(item_rows):
                        attrs: list[tuple[str, str | None]] = [("ItemOID", t["item"])]
                        if t["is_null"]:
                            attrs.append(("IsNull", "Yes"))
                        else:
                            attrs.append(("Value", t["value"]))
                        attrs.append(("TransactionType", t["transaction_type"]))
                        mdsol_attrs: list[tuple[str, str | None]] = []
                        for flag in ("Verify", "Freeze", "Lock"):
                            if t["flags"].get(flag) is not None:
                                mdsol_attrs.append((flag, t["flags"][flag]))
                        if t.get("specify") is not None:
                            mdsol_attrs.append(("SpecifyValue", t["specify"]))
                        w(f'<ItemData{_attrs(attrs)}{_mdsol_attrs(mdsol_attrs)}>')
                        depth += 1
                        aud = t["audit"]
                        w("<AuditRecord>")
                        depth += 1
                        w(f'<UserRef{_attrs([("UserOID", aud["user_oid"])])}/>')
                        w(f'<LocationRef{_attrs([("LocationOID", aud["location_oid"])])}/>')
                        w(f'<DateTimeStamp>{xml_escape(aud["datetime"], False)}</DateTimeStamp>')
                        if aud["reason"]:
                            w(f'<ReasonForChange>{xml_escape(aud["reason"], False)}</ReasonForChange>')
                        depth -= 1
                        w("</AuditRecord>")
                        if index == len(item_rows) - 1:
                            for query in queries_by_item.get((*fkey, item), []):
                                _write_query(w, query)
                        depth -= 1
                        w("</ItemData>")
                depth -= 1
                w("</ItemGroupData>")
                for sig in sig_by_form.get(fkey, []):
                    w("<Signature>")
                    depth += 1
                    w(f'<UserRef{_attrs([("UserOID", sig["signer_oid"])])}/>')
                    w(f'<LocationRef{_attrs([("LocationOID", f"SITE.{site}")])}/>')
                    w(f'<SignatureRef{_attrs([("SignatureOID", sig["signature_oid"])])}/>')
                    w(f'<DateTimeStamp>{xml_escape(sig["datetime"], False)}</DateTimeStamp>')
                    depth -= 1
                    w("</Signature>")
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
    return {"lines": len(lines)}


def _write_query(w, query: dict) -> None:
    """One rwslib MdsolQuery: an mdsol:Query element with unprefixed attributes, no children."""
    attrs: list[tuple[str, str | None]] = [
        ("Value", query["value"]),
        ("QueryRepeatKey", query["query_repeat_key"]),
        ("Recipient", query["recipient"]),
        ("Status", query["status"]),
        ("RequiresResponse", query["requires_response"]),
    ]
    if query.get("response") is not None:
        attrs.append(("Response", query["response"]))
    w("<mdsol:Query" + _attrs(attrs) + "/>")


def source_documents() -> dict:
    """The CITATIONS.json document: every element used, its public source and the unverified mark."""
    return {
        "set": SET_NAME,
        "synthetic": True,
        "unverified_against_real_export": True,
        "status_note": (
            "Synthetic test set built from public documentation. No real Medidata Rave export was "
            "available; every element and attribute below is 'unverified against a real export' and "
            "must be checked against a customer export before a migration."
        ),
        "profile": "rave",
        "namespace": MDSOL_NS,
        "elements": ELEMENT_SOURCES,
    }


def expected_document(model: dict, xml_counts: dict) -> dict:
    transactions = model["transactions"]
    final_items: dict[tuple, str | None] = {}
    for t in transactions:
        key = (t["subject"], t["event_oid"], t["event_repeat_key"], t["form_oid"],
               t["form_repeat_key"], t["item"])
        final_items[key] = None if t["is_null"] else t["value"]
    non_null = {k: v for k, v in final_items.items() if v is not None}
    forms_by_name: dict[str, int] = {}
    for f in model["forms"]:
        forms_by_name[f["form_oid"]] = forms_by_name.get(f["form_oid"], 0) + 1
    subjects_by_site: dict[str, int] = {}
    for subj in model["subjects"]:
        subjects_by_site[subj["site"]] = subjects_by_site.get(subj["site"], 0) + 1
    events_by_type: dict[str, int] = {}
    for e in model["events"]:
        events_by_type[e["event_oid"]] = events_by_type.get(e["event_oid"], 0) + 1
    inserts = sum(1 for t in transactions if t["transaction_type"] == "Insert")
    updates = sum(1 for t in transactions if t["transaction_type"] == "Update")
    query_statuses: dict[str, int] = {}
    for q in model["queries"]:
        query_statuses[q["status"]] = query_statuses.get(q["status"], 0) + 1
    specify_items: dict[str, int] = {}
    for t in transactions:
        if t.get("specify") is not None:
            specify_items[t["item"]] = specify_items.get(t["item"], 0) + 1
    return {
        "set": SET_NAME,
        "profile": "rave",
        "synthetic": True,
        "unverified_against_real_export": True,
        "design_sha256": None,
        "note": (
            "Synthetic source set in the shape Medidata's public open-source rwslib builders "
            "produce: a Medidata Rave ODM 1.3.2 snapshot (MetaDataVersion with ItemGroupDef/"
            "ItemRef, FORM.FIELD item OIDs, ODM AuditRecord and Signature, IsNull/"
            "TransactionType) with the public mdsol: extensions (Verify/Freeze/Lock, "
            "SpecifyValue, RecordId, Query with unprefixed attributes). No real patient data "
            "and no real Rave export. EXPECTED.json states only the facts of the generated "
            "package; the set has no target mapping and no oracle load."
        ),
        "source": {
            "package": "source/odm.xml",
            "format": "CDISC ODM 1.3.2 snapshot in the Medidata Rave shape (rwslib builders) "
                      "with the public mdsol: extensions",
            "namespace": MDSOL_NS,
            "study_oid": STUDY_OID,
            "mdv_oid": MDV_OID,
            "file_oid": FILE_OID,
            "sites": len(SITES),
            "subjects": len(model["subjects"]),
            "subjects_by_site": dict(sorted(subjects_by_site.items())),
            "events": len(model["events"]),
            "events_by_type": dict(sorted(events_by_type.items())),
            "forms": len(model["forms"]),
            "forms_by_name": dict(sorted(forms_by_name.items())),
            "item_groups": len(model["forms"]),
            "item_data": xml_counts["item_data"],
            "item_data_by_transaction": {"Insert": inserts, "Update": updates},
            "item_data_is_null": xml_counts["item_data_is_null"],
            "item_values": len(final_items),
            "item_values_non_null": len(non_null),
            "audit_records": xml_counts["audit_records"],
            "audit_records_standard": xml_counts["audit_records_standard"],
            "queries": len(model["queries"]),
            "query_messages": sum(q["messages_count"] for q in model["queries"]),
            "queries_by_level": {"ITEM": len(model["queries"])},
            "query_statuses": dict(sorted(query_statuses.items())),
            "query_responses": xml_counts["query_responses"],
            "signatures": len(model["signatures"]),
            "signature_level": "FORM",
            "attributes_side_stream": {
                "SDV": xml_counts["verify_yes"], "FREEZE": xml_counts["freeze_yes"],
                "LOCK": xml_counts["lock_yes"], "ESIG": xml_counts["signatures"],
            },
            "specify_values": xml_counts["specify_values"],
            "specify_items": dict(sorted(specify_items.items())),
            "item_oids": {form: [f"{form}.{item}" for item in items] for form, items in FORMS.items()},
            "metadata": {
                "meta_data_versions": xml_counts["meta_data_versions"],
                "item_group_defs": xml_counts["item_group_defs"],
                "item_refs": xml_counts["item_refs"],
            },
            "codelists": {name: list(codes) for name, codes in CODELISTS.items()},
            "xml_counts": xml_counts,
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
            "synthetic source only: the Rave reader and host dispatch are the engine lane; no host "
            "run yet and the run in the Rave profile is marked to be executed in "
            "delivery/validation/PQ_PROTOCOL.md"
        ),
    }


def build(out_root: Path | None = None) -> dict:
    """Generate ``testdata/R_rave`` (or ``out_root/R_rave``) deterministically."""
    from ...paths import set_dir

    seeds = Seeds(SET_NAME)
    model = build_model(seeds)
    model["master_seed"] = seeds.master
    root = set_dir(SET_NAME, out_root)
    if root.exists():
        import shutil

        shutil.rmtree(root)
    root.mkdir(parents=True, exist_ok=True)

    counts = write_odm(model, root / "source" / "odm.xml")
    # count what the XML really carries (independent of the model, read from the written file)
    import xml.etree.ElementTree as ET

    ns = {"o": ODM_NS, "m": MDSOL_NS}
    mdsol = f"{{{MDSOL_NS}}}"
    tree = ET.parse(root / "source" / "odm.xml")
    root_el = tree.getroot()
    item_data = root_el.findall(".//o:ItemData", ns)
    queries = root_el.findall(".//m:Query", ns)
    xml_counts = {
        "subjects": len(root_el.findall(".//o:SubjectData", ns)),
        "study_events": len(root_el.findall(".//o:StudyEventData", ns)),
        "forms": len(root_el.findall(".//o:FormData", ns)),
        "item_groups": len(root_el.findall(".//o:ItemGroupData", ns)),
        "item_data": len(item_data),
        "item_data_is_null": sum(1 for el in item_data if el.get("IsNull") == "Yes"),
        "audit_records": len(root_el.findall(".//o:AuditRecord", ns)),
        "audit_records_standard": len(root_el.findall(".//o:AuditRecord", ns)),
        "signatures": len(root_el.findall(".//o:Signature", ns)),
        "queries": len(queries),
        "query_responses": sum(1 for el in queries if el.get("Response") is not None),
        "query_messages": len(queries) + sum(1 for el in queries if el.get("Response") is not None),
        "meta_data_versions": len(root_el.findall(".//o:MetaDataVersion", ns)),
        "item_group_defs": len(root_el.findall(".//o:ItemGroupDef", ns)),
        "item_refs": len(root_el.findall(".//o:ItemRef", ns)),
        "verify_yes": sum(1 for el in item_data if el.get(f"{mdsol}Verify") == "Yes"),
        "freeze_yes": sum(1 for el in item_data if el.get(f"{mdsol}Freeze") == "Yes"),
        "lock_yes": sum(1 for el in item_data if el.get(f"{mdsol}Lock") == "Yes"),
        "specify_values": sum(1 for el in item_data if el.get(f"{mdsol}SpecifyValue") is not None),
        "lines": counts["lines"],
    }

    write_json(root / "source" / "CITATIONS.json", source_documents())
    write_json(root / "source" / "package.json", {
        "format": "crucible.rave_like_odm.v1",
        "source_profile": "rave",
        "study": STUDY_OID,
        "odm": "odm.xml",
        "namespace": MDSOL_NS,
        "synthetic": True,
        "unverified_against_real_export": True,
        "citations": "CITATIONS.json",
        "files": ["odm.xml", "CITATIONS.json"],
    })
    write_text(root / "README", (
        "R_rave — synthetic Medidata Rave-shaped source set (W3), no real patient data.\n\n"
        "ODM 1.3.2 snapshot in the shape of Medidata's public open-source rwslib builders\n"
        "(rwslib/builders/clinicaldata.py): MetaDataVersion with ItemGroupDef/ItemRef, FORM.FIELD\n"
        "item OIDs, ODM AuditRecord and Signature, IsNull/TransactionType, and the public mdsol:\n"
        "extension namespace (http://www.mdsol.com/ns/odm/metadata): Verify/Freeze/Lock,\n"
        "SpecifyValue, RecordId, SubjectKeyType and Query (unprefixed attributes Value,\n"
        "QueryRepeatKey, Recipient, Status Open|Answered|Closed|Cancelled|Forwarded,\n"
        "RequiresResponse, Response). Every element is cited in source/CITATIONS.json and is\n"
        "'unverified against a real export'. Generated from the fixed seed by\n"
        "`python -m crucible_testdata R_rave` (docs/25 section 5B).\n"
    ))
    write_json(root / "EXPECTED.json", expected_document(model, xml_counts))
    write_json(root / "seed.json", seeds.seed_json())
    from ...manifest import write_manifest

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
