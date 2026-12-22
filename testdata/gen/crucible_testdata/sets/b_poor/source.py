"""Writes the B_poor ``source/`` package (docs/25 §6.2, profile ``generic_odm``).

``<DATASET>.xpt`` (XPT v5), ``odm.xml`` (ODM 1.3.2 Transactional with AuditRecords and form-level
Signatures), ``queries.csv``, ``attributes.csv`` and ``package.json``.

Notes on the layout (choices of this generator, recorded in ``EXPECTED.json`` → ``notes``):

- XPT v5 character values are limited to 200 bytes, so ``AE.AETERM`` is exported as ``AETERM``
  (characters 1-200) plus the continuation column ``AETERM2`` (201-400), the usual SAS split of long
  text; ``package.json`` maps both to the ODM item ``AETERM``, which holds the whole value.
- Log forms (``AE``, ``CM``) have an empty ``EVENTOID`` in the XPT (§6.2); the ODM, which needs a
  ``StudyEventData``, places them in the legacy common event ``LOGS``.
- The lab transfer ``LB`` has no ``RECORDID`` and no ODM history (external data).
"""

from __future__ import annotations

import datetime as dt
from pathlib import Path

from ... import design as D
from ...writers.csvs import LegacyAttribute, QueryMessage, write_attributes_csv, write_package_json, \
    write_queries_csv
from ...writers.odm import AdminData, AuditRecord, Location, OdmWriter, Signature, SignatureDef, User
from ...writers.xpt import XptColumn, write_xpt
from .legacy import History, Thread, odm_item_values, signature_local, utc_iso
from .study import EVENT_ORDER, DESIGN_TEST_ORDER, SPECIAL_SUBJECTS, STUDYID, Row, Study

DATASETS = ("DM", "SV", "VS", "LB", "LBLOC", "AE", "CM", "SC")
CRF = ("DM", "SV", "VS", "LBLOC", "AE", "CM", "SC")
STRUCT = [
    ("STUDYID", "Study identifier", "char"), ("SITEID", "Site identifier", "char"),
    ("SUBJID", "Subject key", "char"), ("EVENTOID", "Legacy event OID", "char"),
    ("EVENTSEQ", "Legacy event repeat key", "num"), ("FORMOID", "Legacy form OID", "char"),
    ("FORMSEQ", "Legacy form repeat key", "num"), ("IGOID", "Legacy item group OID", "char"),
    ("IGSEQ", "Legacy item group repeat key", "num"), ("RECORDID", "Legacy record id", "char"),
]
ITEM_COLUMNS = {
    "DM": [("RFICDAT", "Informed consent date"), ("BRTHDAT", "Birth date"), ("AGE", "Age"), ("AGEU", "Age unit"),
           ("SEX", "Sex"), ("RACE", "Race"), ("ETHNIC", "Ethnicity"), ("ETHOTH", "ETHNIC_OTHER_TEXT"),
           ("COUNTRY", "Country"), ("ARMCD", "Planned arm code")],
    "SV": [("SVSTDAT", "Visit date")],
    "VS": [("VSPERF", "Vital signs performed"), ("VSTIM", "Time of measurements"), ("VSPOS", "Position"),
           ("VSTPT", "Planned time point"), ("SYSBP", "Systolic blood pressure"), ("SYSBPU", "Systolic BP unit"),
           ("DIABP", "Diastolic blood pressure"), ("DIABPU", "Diastolic BP unit"), ("PULSE", "Pulse rate"),
           ("PULSEU", "Pulse rate unit"), ("TEMP", "Temperature"), ("TEMPU", "Temperature unit"),
           ("WEIGHT", "Weight"), ("WEIGHTU", "Weight unit"), ("HEIGHT", "Height"), ("HEIGHTU", "Height unit"),
           ("LSTCHGDT", "Last change date-time (system)")],
    "LBLOC": [("LBDAT", "Collection date (as written by the site)"), ("LBTESTCD", "Test code"),
              ("LBORRES", "Result"), ("LBORRESU", "Unit"), ("LBORNRLO", "Normal range lower limit"),
              ("LBORNRHI", "Normal range upper limit"), ("LBNRIND", "Reference range indicator")],
    "AE": [("AETERM", "Adverse event term"), ("AETERM2", "AETERM continuation (characters 201-400)"),
           ("AESTDAT", "Start date"), ("AEENDAT", "End date"), ("AEONGO", "Ongoing"), ("AESEV", "Severity"),
           ("AESER", "Serious"), ("AESDTH", "Results in death"), ("AESHOSP", "Hospitalization"),
           ("AESLIFE", "Life threatening"), ("AESDISAB", "Disability"), ("AESCONG", "Congenital anomaly"),
           ("AESMIE", "Other medically important event"), ("AEREL", "Relationship to study treatment"),
           ("AEACN", "Action taken"), ("AEOUT", "Outcome"), ("AESPID", "Sponsor-defined identifier"),
           ("AESERDEC", "Serious (decode)"), ("AECONTRT", "Treatment given for the event")],
    "CM": [("CMTRT", "Medication name"), ("CMINDC", "Indication"), ("CMDOSE", "Dose"), ("CMDOSU", "Dose unit"),
           ("CMDOSFRQ", "Frequency"), ("CMROUTE", "Route"), ("CMSTDAT", "Start date"), ("CMENDAT", "End date"),
           ("CMONGO", "Ongoing"), ("CMPRIOR", "Taken before the study"), ("CMDOSTXT", "Dose (free text)")],
    "SC": [("SCEDU", "Education level"), ("SCHAND", "Handedness")],
}
LB_COLUMNS = [("STUDYID", "Study identifier", "char"), ("SITEID", "Site identifier", "char"),
              ("SUBJID", "Subject key", "char"), ("VISIT", "Visit (lab text)", "char"),
              ("LBDTM", "Collection date-time (SAS datetime)", "num"), ("LBTESTCD", "Test code", "char"),
              ("LBORRES", "Result", "char"), ("LBORRESU", "Unit", "char"), ("LBORNRLO", "Normal range lower", "char"),
              ("LBORNRHI", "Normal range upper", "char"), ("LBNRIND", "Reference range indicator", "char"),
              ("ACCSNUM", "Accession number", "char")]
ODM_OID = {"ETHOTH": "ETHNIC_OTHER_TEXT", "AETERM2": "AETERM"}
# export-only columns that are not CRF ItemData in odm.xml: the decode the export adds (BP-39) and the system
# metadata of the generic_odm profile's technical list (BP-40)
NOT_IN_ODM = {"AESERDEC": "decode", "LSTCHGDT": "technical"}
# the generic_odm source profile's closed list of system-metadata columns (docs/23 §3.5 TECHNICAL), shared by
# every set (crucible_testdata.profiles); this layout uses LSTCHGDT (VS), RECORDID (CRF datasets) and ACCSNUM (LB)
from ...profiles import TECHNICAL_LIST  # noqa: E402
FORM_ORDER = {f: i for i, f in enumerate(("SV", "DM", "SC", "VS", "LBLOC", "AE", "CM"))}
FILE_OID = "ODM.B_POOR.XP-301"
MDV_OID = "MDV.LEGACY.1"
SOURCE_SYSTEM = "CRUCIBLE-TESTDATA-LEGACY-EDC"


def columns_of(ds: str) -> list[XptColumn]:
    if ds == "LB":
        return [XptColumn(n, l, t) for n, l, t in LB_COLUMNS]
    return [XptColumn(n, l, t) for n, l, t in STRUCT] + [XptColumn(n, l) for n, l in ITEM_COLUMNS[ds]]


def xpt_raw_values(r: Row) -> dict[str, str]:
    """The RAW-exact text of every source column of a row, as the XPT reader of the engine sees it (H-266).

    The XPT v5 writer stores numeric structural columns as floats; the engine's ``raw_text`` writes an
    integral float without its decimal part. Character cells are the text as written (a blank is omitted)."""
    out: dict[str, str] = {}
    if r.ds == "LB":
        raw = {"STUDYID": STUDYID, "SITEID": r.site, "SUBJID": r.subject}
        for name, _label, kind in LB_COLUMNS[3:]:
            value = r.cols.get(name)
            if kind == "num" and isinstance(value, float):
                out[name] = str(int(value)) if value == int(value) else float_text(value)
            elif value is not None:
                out[name] = str(value)
        out.update({k: v for k, v in raw.items() if v})
        return out
    ev = legacy_event(r)
    out["STUDYID"] = STUDYID
    out["SITEID"] = r.site
    out["SUBJID"] = r.subject
    if ev:
        out["EVENTOID"] = ev
    if r.ds not in ("AE", "CM"):
        out["EVENTSEQ"] = "1"
    out["FORMOID"] = r.ds
    out["FORMSEQ"] = str(int(r.form_seq))
    out["IGOID"] = r.ds
    out["IGSEQ"] = str(int(r.ig_seq))
    if r.record_id:
        out["RECORDID"] = r.record_id
    for name, _label in ITEM_COLUMNS[r.ds]:
        value = r.cols.get(name)
        if value is None:
            continue
        if isinstance(value, float):
            out[name] = str(int(value)) if value == int(value) else float_text(value)
        else:
            out[name] = str(value)
    return out


def float_text(value: float) -> str:
    """The shortest positional text of a binary64, as Rust's ``f64::to_string`` writes it."""
    from decimal import Decimal

    return format(Decimal(repr(value)), "f")


def supp_source_key(r: Row) -> str:
    """`SUPPSRCKEY` of a supplemental row: the RAW values of the dataset's natural key, joined with `|` (H-266)."""
    raw = xpt_raw_values(r)
    if r.ds == "LB":
        keys = ("SITEID", "SUBJID", "VISIT", "LBTESTCD", "ACCSNUM")
    else:
        keys = ("RECORDID",)
    return "|".join(raw.get(key, "") for key in keys)


def legacy_event(r: Row) -> str:
    if r.ds in ("AE", "CM"):
        return ""
    return r.legacy_event if r.legacy_event is not None else (r.event or "")


def odm_event(r: Row) -> str:
    if r.ds in ("AE", "CM"):
        return "LOGS"
    return r.legacy_event or r.event


def sort_key(r: Row):
    if r.ds == "LB":
        return (r.site, r.subject, EVENT_ORDER.get(r.legacy_event or r.event, 99), DESIGN_TEST_ORDER[r.cols["LBTESTCD"]],
                r.cols["ACCSNUM"], r.uid)
    ev = legacy_event(r)
    return (r.site, r.subject, EVENT_ORDER.get(ev, 0) if ev else (EVENT_ORDER["LOGS"] if r.ds in ("AE", "CM") else 0),
            r.ds, r.form_seq, r.ig_seq, r.record_id or "", r.uid)


def assign_rows(st: Study) -> None:
    for ds in DATASETS:
        st.rows[ds].sort(key=sort_key)
        for i, r in enumerate(st.rows[ds], start=1):
            r.xpt_row = i


def xpt_values(r: Row) -> list:
    if r.ds == "LB":
        return [STUDYID, r.site, r.subject] + [r.cols.get(n) for n, _, _ in LB_COLUMNS[3:]]
    ev = legacy_event(r)
    form = r.ds
    return ([STUDYID, r.site, r.subject, ev, None if r.ds in ("AE", "CM") else 1.0, form, float(r.form_seq), form,
             float(r.ig_seq), r.record_id] + [r.cols.get(n) for n, _ in ITEM_COLUMNS[r.ds]])


def write_xpts(st: Study, out: Path) -> dict:
    counts = {}
    for ds in DATASETS:
        label = {"LB": "Central laboratory transfer", "LBLOC": "Local laboratory (CRF)", "SC": "Subject characteristics",
                 "SV": "Subject visits"}.get(ds, dict((f[0], f[1]) for f in D.FORMS).get(ds, ds))
        counts[ds] = write_xpt(out / f"{ds}.xpt", ds, columns_of(ds), (xpt_values(r) for r in st.rows[ds]),
                               file_label=label)
    return counts


# --------------------------------------------------------------------------------------------
# byte-level patches (BP-03, BP-37)
# --------------------------------------------------------------------------------------------
def xpt_layout(path: Path) -> tuple[int, int, dict]:
    """(start of observations, record length, {column: (offset, length)}) of a single-member XPT."""
    import struct

    data = Path(path).read_bytes()
    member = data[240:320]
    namestr_len = int(member[74:78])
    pos = 240 + 80 + 80 + 80 + 80 + 80  # member, descriptor, two member data headers, NAMESTR header
    nvars = int(data[pos - 80 + 54:pos - 80 + 58])
    cols = {}
    total = 0
    for k in range(nvars):
        ns = data[pos + k * namestr_len: pos + (k + 1) * namestr_len]
        _, _, nlng, _ = struct.unpack(">hhhh", ns[0:8])
        name = ns[8:16].decode("ascii").strip()
        off = struct.unpack(">i", ns[84:88])[0]
        cols[name] = (off, nlng)
        total += nlng
    nbytes = nvars * namestr_len
    pos += nbytes + ((80 - nbytes % 80) % 80) + 80
    return pos, total, cols


def patch_cell(path: Path, xpt_row: int, column: str, old: bytes, new: bytes) -> int:
    """Replace ``old`` by ``new`` (same length) at the start of one cell; returns the file offset."""
    if len(old) != len(new):
        raise ValueError("patch must keep the byte length")
    start, reclen, cols = xpt_layout(path)
    off, ln = cols[column]
    at = start + (xpt_row - 1) * reclen + off
    data = bytearray(Path(path).read_bytes())
    if bytes(data[at:at + len(old)]) != old:
        raise ValueError(f"{path.name} row {xpt_row} {column}: expected {old!r}, found {bytes(data[at:at + len(old)])!r}")
    data[at:at + len(new)] = new
    Path(path).write_bytes(bytes(data))
    return at


def apply_raw_patches(st: Study, out: Path) -> list[dict]:
    done = []
    for r in st.rows["CM"]:
        p = getattr(r, "raw_patch", None)
        if p:
            col, old, new = p
            at = patch_cell(out / "CM.xpt", r.xpt_row, col, old, new)
            done.append({"dataset": "CM", "xpt_row": r.xpt_row, "column": col, "offset": at, "bytes": new.hex()})
    return done


# --------------------------------------------------------------------------------------------
# ODM
# --------------------------------------------------------------------------------------------
def admin_data() -> AdminData:
    users, locs = [], [Location("LOC.SPONSOR", "Sponsor data management", "Sponsor")]
    for site in ("001", "002", "003"):
        locs.append(Location(f"LOC.{site}", f"Site {site}", "Site"))
        for role, uid in D.site_users(site).items():
            users.append(User(f"USR.{uid}", uid, organization=f"Site {site}", location_refs=(f"LOC.{site}",)))
    users.append(User(f"USR.{D.DM_REVIEWER}", D.DM_REVIEWER, organization="Sponsor", location_refs=("LOC.SPONSOR",)))
    users.append(User(f"USR.{D.CRA_MONITOR}", D.CRA_MONITOR, organization="Sponsor", location_refs=("LOC.SPONSOR",)))
    sig = [SignatureDef("SD.PI", "Investigator approval of the casebook data", "21 CFR Part 11 electronic signature")]
    return AdminData(users=users, locations=locs, signature_defs=sig)


def write_odm(st: Study, hist: History, path: Path) -> dict:
    crf = [r for ds in CRF for r in st.rows[ds] if r.odm] + list(getattr(st, "removed", []))
    by_subject: dict[tuple, list[Row]] = {}
    for r in crf:
        by_subject.setdefault((r.site, r.subject), []).append(r)
    gaps = []
    with OdmWriter(path, FILE_OID, STUDYID, MDV_OID, admin=admin_data(), source_system=SOURCE_SYSTEM) as w:
        for (site, subj) in sorted(by_subject):
            rows = by_subject[(site, subj)]
            tz = st.tz[site]
            users = D.site_users(site)
            with w.subject(subj, site_ref=f"LOC.{site}"):
                events: dict[str, list[Row]] = {}
                for r in rows:
                    events.setdefault(odm_event(r), []).append(r)
                for ev in sorted(events, key=lambda e: EVENT_ORDER.get(e, 50)):
                    with w.event(ev, repeat_key="1"):
                        forms: dict[tuple, list[Row]] = {}
                        for r in events[ev]:
                            forms.setdefault((FORM_ORDER[r.ds], r.ds, r.form_seq), []).append(r)
                        for _, form, fseq in sorted(forms):
                            frows = sorted(forms[(_, form, fseq)], key=lambda r: r.ig_seq)
                            sig = None
                            if form == "DM" and subj not in SPECIAL_SUBJECTS and subj in st.timeline:
                                local = signature_local(st, subj)
                                d = dt.date.fromisoformat(local[:10])
                                sig = Signature(f"USR.{users['pi']}", f"LOC.{site}", "SD.PI", utc_iso(d, 60, tz))
                            with w.form(form, repeat_key=str(fseq), signature=sig):
                                for r in frows:
                                    with w.item_group(form, repeat_key=str(r.ig_seq), record_id=r.record_id):
                                        _write_items(w, r, hist, tz, users, gaps)
    return w.counts.as_dict()


def _write_items(w: OdmWriter, r: Row, hist: History, tz: str, users: dict, gaps: list) -> None:
    d = r.date
    base = (r.uid * 7) % 240
    for k, (oid, value) in enumerate(odm_item_values(r)):
        col = {"ETHNIC_OTHER_TEXT": "ETHOTH"}.get(oid, oid)
        enterer = users["crc1"] if r.uid % 2 else users["crc2"]
        tr = hist.updates.get((r.record_id, col)) or hist.updates.get((r.record_id, oid)) or [("Insert", value)]
        if getattr(r, "removed", False):
            tr = list(tr) + [("Remove", None)]
        for j, (ttype, v) in enumerate(tr):
            audit = None
            if (r.record_id, oid) not in hist.no_audit:
                when = utc_iso(d + dt.timedelta(days=0 if j == 0 else 5 + j), base + k, tz)
                reason = None if ttype == "Insert" else (REASON_REMOVE if ttype == "Remove" else REASON)
                audit = AuditRecord(f"USR.{enterer if j == 0 else users['crc2']}", f"LOC.{r.site}", when,
                                    reason_for_change=reason, source_id=r.record_id)
            w.item(oid, v, ttype, audit=audit)


REASON = "Data entry error corrected"
REASON_REMOVE = "Form entered in error; deleted"


# --------------------------------------------------------------------------------------------
# queries.csv, attributes.csv, package.json
# --------------------------------------------------------------------------------------------
def query_messages(st: Study, threads: list[Thread]) -> list[QueryMessage]:
    out = []
    for t in threads:
        r = t.row
        lvl = t.level
        ev = legacy_event(r) if lvl in ("EVENT", "FORM", "ITEM") else None
        evseq = (None if r.ds in ("AE", "CM") else 1) if lvl in ("EVENT", "FORM", "ITEM") else None
        form = r.ds if lvl in ("FORM", "ITEM") else None
        fseq = r.form_seq if lvl in ("FORM", "ITEM") else None
        ig = r.ds if lvl == "ITEM" else None
        igseq = r.ig_seq if lvl == "ITEM" else None
        if lvl == "EVENT":
            ev, evseq = r.event, 1
        for n, (status, text, user, when) in enumerate(t.messages, start=1):
            out.append(QueryMessage(t.qid, r.site, r.subject, ev, evseq, form, fseq, ig, igseq,
                                    t.column if lvl == "ITEM" else None, lvl, n, status, text, user, when,
                                    st.tz[r.site]))
    return out


def legacy_attributes(attrs) -> list[LegacyAttribute]:
    out = []
    for a in attrs:
        k = a.key
        out.append(LegacyAttribute(a.site, a.subject, k.get("EVENTOID"), k.get("EVENTSEQ"), k.get("FORMOID"),
                                   k.get("FORMSEQ"), None, None, None, a.level, a.attribute, a.value, None, a.user,
                                   a.when))
    return out


def package_datasets(counts: dict) -> list[dict]:
    out = []
    for ds in DATASETS:
        if ds == "LB":
            cols = [{"xpt": n, "item_oid": None, "label": l, "role": "structural" if n in ("STUDYID", "SITEID", "SUBJID",
                                                                                          "VISIT", "ACCSNUM") else "item"}
                    for n, l, _ in LB_COLUMNS]
        else:
            cols = [{"xpt": n, "item_oid": None, "label": l, "role": "structural"} for n, l, _ in STRUCT]
            for n, l in ITEM_COLUMNS[ds]:
                role = "unit" if (ds == "VS" and n.endswith("U") and n[:-1] in ("SYSBP", "DIABP", "PULSE", "TEMP",
                                                                                 "WEIGHT", "HEIGHT")) else "item"
                if n == "AETERM2":
                    role = "continuation"
                role = NOT_IN_ODM.get(n, role)
                cols.append({"xpt": n, "item_oid": None if n in NOT_IN_ODM else ODM_OID.get(n, n), "label": l,
                             "role": role})
        out.append({"name": ds, "file": f"{ds}.xpt", "kind": "lab_transfer" if ds == "LB" else "crf",
                    "rows": counts[ds], "in_odm": ds != "LB", "columns": cols})
    return out


def write_package(st: Study, hist: History, threads, attrs, out: Path) -> dict:
    out.mkdir(parents=True, exist_ok=True)
    assign_rows(st)
    counts = write_xpts(st, out)
    patches = apply_raw_patches(st, out)
    odm_counts = write_odm(st, hist, out / "odm.xml")
    msgs = query_messages(st, threads)
    n_msgs = write_queries_csv(out / "queries.csv", msgs)
    n_attr = write_attributes_csv(out / "attributes.csv", legacy_attributes(attrs))
    write_package_json(out / "package.json", STUDYID, SOURCE_SYSTEM, package_datasets(counts))
    return {"rows": counts, "odm": odm_counts, "query_messages": n_msgs, "attributes": n_attr, "patches": patches}
