"""Legacy history of the B_poor source: queries (BP-28), attributes (BP-30), ODM audit history
(updates, signatures, BP-29 gaps).

Queries and attributes target only rows that end up loaded (clean rows of non-special subjects,
outside the BP-32 form), so that every expected outcome is exact: 107 carried queries, 13 not
transferable; every attribute carried except the 2 BP-30 rows.
"""

from __future__ import annotations

import datetime as dt
from dataclasses import dataclass, field
from zoneinfo import ZoneInfo

from ... import design as D
from ...seeds import Seeds
from .defects import Injector
from .study import EVENT_ORDER, MONTHS, SPECIAL_SUBJECTS, Row, Study, dmy

# legacy item OID -> design item, per CRF dataset (template mapping, used for query targets)
ITEM_MAP = {
    "DM": {c: c for c in ("RFICDAT", "BRTHDAT", "AGE", "AGEU", "SEX", "RACE", "ETHNIC", "COUNTRY", "ARMCD")},
    "VS": {"VSPERF": "VSPERF", "VSTIM": "VSTIM", "VSPOS": "VSPOS", "SYSBP": "VSORRES_SYSBP",
           "DIABP": "VSORRES_DIABP", "PULSE": "VSORRES_PULSE", "TEMP": "VSORRES_TEMP",
           "WEIGHT": "VSORRES_WEIGHT", "HEIGHT": "VSORRES_HEIGHT"},
    "AE": {c: c for c in ("AETERM", "AESTDAT", "AEENDAT", "AESEV", "AESER", "AEREL", "AEACN", "AEOUT")},
    "CM": {c: c for c in ("CMTRT", "CMINDC", "CMDOSE", "CMDOSU", "CMDOSFRQ", "CMROUTE", "CMSTDAT")},
}
OPEN_TEXTS = ("Please verify the value against the source document.",
              "Value looks inconsistent with previous visits; please confirm.",
              "Please confirm the entry; the field was changed after monitoring.",
              "Source document shows a different value; please review.")
ANSWER_TEXTS = ("Value confirmed against the source document.", "Corrected as per the source document.",
                "Confirmed by the investigator.")
CLOSE_TEXTS = ("Query closed after review.", "Resolved; closing.")
REASON_UPDATE = "Data entry error corrected"


@dataclass
class Thread:
    qid: str
    level: str                 # SUBJECT EVENT FORM ITEMGROUP ITEM (legacy)
    row: Row
    column: str | None         # legacy item OID for ITEM level
    messages: list = field(default_factory=list)  # (status, text, user, local datetime)
    category: str = "carried"  # carried | FORM_LEVEL | SUBJECT_LEVEL | MESSAGE_TOO_LONG | STATUS_DELETED |
    #                            FIRST_NOT_OPEN | TWO_ANSWERED
    long_id: bool = False


def local_iso(d: dt.date, minutes: int) -> str:
    return (dt.datetime.combine(d, dt.time(9, 0)) + dt.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%S")


def utc_iso(d: dt.date, minutes: int, tz: str) -> str:
    t = dt.datetime.combine(d, dt.time(9, 0)) + dt.timedelta(minutes=minutes)
    return t.replace(tzinfo=ZoneInfo(tz)).astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def queryable(r: Row) -> bool:
    return r.clean() and r.ds in ("DM", "VS", "AE", "CM", "SV") and not r.added


def build_queries(st: Study, inj: Injector, seeds: Seeds) -> list[Thread]:
    s = seeds.stream("queries")
    rows = [r for ds in ("DM", "SV", "VS", "AE", "CM") for r in st.rows[ds] if queryable(r)]
    item_rows = [r for r in rows if r.ds != "SV"]
    sv_rows = [r for r in rows if r.ds == "SV"]
    threads: list[Thread] = []

    def item_col(r: Row) -> str:
        cols = [c for c in ITEM_MAP[r.ds] if r.cols.get(c) not in (None, "")]
        return cols[s.below(len(cols))]

    def msgs(r: Row, pattern: list[str], long_text: bool = False) -> list:
        site = r.site
        users = D.site_users(site)
        base = (r.date or st.timeline[r.subject]["SCR"]) + dt.timedelta(days=7 + s.below(20))
        out = []
        for i, status in enumerate(pattern):
            if status in ("OPEN",):
                text = OPEN_TEXTS[s.below(len(OPEN_TEXTS))]
                user = D.CRA_MONITOR if s.chance(0.6) else D.DM_REVIEWER
            elif status == "ANSWERED":
                text, user = ANSWER_TEXTS[s.below(len(ANSWER_TEXTS))], users["crc1"]
            elif status == "CLOSED":
                text, user = CLOSE_TEXTS[s.below(len(CLOSE_TEXTS))], D.CRA_MONITOR
            else:  # DELETED / CANCELLED
                text, user = "Query raised in error; deleted.", D.CRA_MONITOR
            if long_text and i == 0:
                text = ("Please review the whole visit: " + " ".join(
                    f"note {k}: the value recorded here does not match the value written in the source document "
                    f"binder for this visit and must be checked by the investigator before the next monitoring "
                    f"visit." for k in range(1, 6)))
                assert len(text) > 500
            out.append((status, text, user, local_iso(base + dt.timedelta(days=i * 3), 60 + s.below(400))))
        return out

    carried_patterns = [["OPEN"], ["OPEN", "ANSWERED"], ["OPEN", "ANSWERED", "CLOSED"], ["OPEN", "CLOSED"],
                        ["OPEN", "ANSWERED", "OPEN", "ANSWERED"]]
    item_targets = s.sample(item_rows, 92 + 6 + 1 + 2 + 2 + 1 + 1)
    sv_targets = s.sample(sv_rows, 15)
    it = iter(item_targets)
    for _ in range(92):
        r = next(it)
        threads.append(Thread("", "ITEM", r, item_col(r), msgs(r, carried_patterns[s.below(5)])))
    for r in sv_targets:
        threads.append(Thread("", "EVENT", r, None, msgs(r, carried_patterns[s.below(5)])))
    for cat, level, pattern, long_text in (
            *[("FORM_LEVEL", "FORM", ["OPEN", "ANSWERED", "CLOSED"], False)] * 6,
            ("SUBJECT_LEVEL", "SUBJECT", ["OPEN", "CLOSED"], False),
            *[("MESSAGE_TOO_LONG", "ITEM", ["OPEN", "ANSWERED"], True)] * 2,
            *[("STATUS_DELETED", "ITEM", ["OPEN", "DELETED"], False)] * 2,
            ("FIRST_NOT_OPEN", "ITEM", ["ANSWERED", "CLOSED"], False),
            ("TWO_ANSWERED", "ITEM", ["OPEN", "ANSWERED", "ANSWERED", "CLOSED"], False)):
        r = next(it)
        th = Thread("", level, r, item_col(r) if level == "ITEM" else None, msgs(r, pattern, long_text), cat)
        threads.append(th)
    # ids: canonical order (site, subject, then the draw order); two carried item queries get 64-char ids
    threads.sort(key=lambda t: (t.row.site, t.row.subject, t.row.uid, t.column or ""))
    carried_items = [t for t in threads if t.category == "carried" and t.level == "ITEM"]
    long_ids = {id(t) for t in s.sample(carried_items, 2)}
    for n, t in enumerate(threads, start=1):
        if id(t) in long_ids:
            t.long_id = True
            h = seeds.stream(f"queries/longid/{n}")
            t.qid = "LEGACY-QUERY-" + "".join("0123456789ABCDEF"[h.below(16)] for _ in range(51))
            assert len(t.qid) == 64
        else:
            t.qid = f"Q{n:05d}"
    assert len(threads) == 120
    # instances (BP-28): the 13 not transferable; the 2 long ids are the control
    for t in threads:
        if t.category != "carried":
            inj.add("BP-28", None, [], "QUERY_NOT_TRANSFERABLE", None, "NOT_CARRIED", exclusion=True,
                    exclusion_reason="QUERY_NOT_TRANSFERABLE", extra={"query_id": t.qid, "category": t.category,
                                                                 "level": t.level, "messages": len(t.messages)})
    return threads


@dataclass
class Attr:
    row: Row | None
    level: str
    attribute: str
    value: str
    user: str
    when: str
    key: dict
    carried: bool = True
    note: str | None = None


def build_attributes(st: Study, inj: Injector, seeds: Seeds) -> list[Attr]:
    s = seeds.stream("attributes")
    out: list[Attr] = []
    dm = [r for r in st.rows["DM"] if r.subject not in SPECIAL_SUBJECTS]
    for r in dm:
        t = st.timeline[r.subject]
        key = {"EVENTOID": "SCR", "EVENTSEQ": 1, "FORMOID": "DM", "FORMSEQ": 1}
        out.append(Attr(r, "FORM", "SDV", "Y", D.CRA_MONITOR, local_iso(t["SCR"] + dt.timedelta(days=30), 120), key))
        out.append(Attr(r, "FORM", "ESIG", "Y", D.site_users(r.site)["pi"], signature_local(st, r.subject), key))
    for subj in sorted(s.sample([r.subject for r in dm], 5)):
        r = next(x for x in dm if x.subject == subj)
        out.append(Attr(r, "SUBJECT", "FREEZE", "Y", D.DM_REVIEWER,
                        local_iso(st.timeline[subj]["FU"] + dt.timedelta(days=10), 30), {}))
    # BP-30: LOCK on forms that do not exist
    dno = [(subj, ev) for subj, ev, _ in st.dno]
    subj, ev = dno[s.below(len(dno))]
    site = st.site_of[subj]
    a1 = Attr(None, "FORM", "LOCK", "Y", D.DM_REVIEWER, local_iso(st.timeline[subj]["FU"], 200),
              {"EVENTOID": ev, "EVENTSEQ": 1, "FORMOID": "VS", "FORMSEQ": 1}, carried=False,
              note=f"No VS form: event {ev} did not occur for {subj}")
    a1.site, a1.subject = site, subj
    other = [r for r in dm if r.subject != subj]
    r2 = other[s.below(len(other))]
    a2 = Attr(None, "FORM", "LOCK", "Y", D.DM_REVIEWER, local_iso(st.timeline[r2.subject]["FU"], 210),
              {"EVENTOID": "SCR", "EVENTSEQ": 1, "FORMOID": "DM", "FORMSEQ": 2}, carried=False,
              note=f"No second DM form for {r2.subject} (DM does not repeat)")
    a2.site, a2.subject = r2.site, r2.subject
    for a in (a1, a2):
        out.append(a)
    for a in out:
        if a.row is not None:
            a.site, a.subject = a.row.site, a.row.subject
    out.sort(key=lambda a: (a.site, a.subject, a.key.get("EVENTOID") or "", a.key.get("FORMOID") or "",
                            a.key.get("FORMSEQ") or 0, a.attribute))
    for n, a in enumerate(out, start=1):
        a.row_no = n
    for a in (a1, a2):
        inj.add("BP-30", None, [], "ORPHAN_REFERENCE", None, "NOT_CARRIED", exclusion=True, exclusion_reason="ORPHAN_REFERENCE",
                extra={"attributes_row": a.row_no, "attribute": "LOCK", "site": a.site, "subject": a.subject,
                       "key": a.key, "note": a.note})
    return out


def signature_local(st: Study, subj: str) -> str:
    last = max(st.timeline[subj][e] for e in st.occurred[subj])
    return local_iso(last + dt.timedelta(days=1), 60)


# --------------------------------------------------------------------------------------------
# ODM history
# --------------------------------------------------------------------------------------------
def odm_item_values(r: Row) -> list[tuple[str, str]]:
    """(ItemOID, value) of a CRF row as the legacy system holds it (ODM has no 200-byte limit and
    no encoding defect: AETERM is whole, BP-03 text is the intended character)."""
    from .source import ITEM_COLUMNS, NOT_IN_ODM, ODM_OID

    ov = getattr(r, "odm_values", {})
    out = []
    for col, _label in ITEM_COLUMNS[r.ds]:
        if col == "AETERM2" or col in NOT_IN_ODM:
            continue
        v = ov.get(col, r.cols.get(col))
        if col == "AETERM" and col not in ov and r.cols.get("AETERM2"):
            v = (r.cols.get("AETERM") or "") + r.cols["AETERM2"]
        if v is None or v == "":
            continue
        out.append((ODM_OID.get(col, col), v))
    return out


def perturb(value: str, s) -> str:
    """An earlier, different value for an Update history."""
    if len(value) == 11 and value[2] == " " and value[3:6] in MONTHS:
        d = dt.date(int(value[7:]), MONTHS.index(value[3:6]) + 1, int(value[:2]))
        return dmy(d + dt.timedelta(days=s.choice([-1, 1, 10])))
    try:
        from decimal import Decimal

        x = Decimal(value)
        dec = len(value.split(".")[1]) if "." in value else 0
        step = Decimal(1).scaleb(-dec) if dec else Decimal(1)
        return str(x + step * s.choice([-2, -1, 1, 2, 10]))
    except Exception:
        return value[:-1] if len(value) > 3 else value + "x"


@dataclass
class History:
    # (record_id, item_oid) -> [(transaction, value, audit: bool)]
    updates: dict = field(default_factory=dict)
    no_audit: set = field(default_factory=set)
    gaps: list = field(default_factory=list)


def build_history(st: Study, inj: Injector, seeds: Seeds) -> History:
    h = History()
    s = seeds.stream("odm/history")
    # BP-29: 4 values whose XPT value differs from the last ODM transaction ...
    vs_rows = [r for r in st.rows["VS"] if r.site in ("001", "002") and not r.added]
    for r in inj.pick(vs_rows, 4, "BP-29/differs"):
        col = ("SYSBP", "DIABP", "PULSE", "WEIGHT")[s.below(4)]
        later = perturb(r.cols[col], s)
        h.updates[(r.record_id, col)] = [("Insert", r.cols[col]), ("Update", later)]
        inj.add("BP-29", r, [col], "SUSPECT_EVIDENCE", "T1", None, extra={
            "gap": "XPT_DIFFERS_FROM_LAST_TRANSACTION", "item_oid": col, "xpt_value": r.cols[col],
            "odm_last_value": later, "migrated_value": r.cols[col]})
    # ... and 3 ItemData with no AuditRecord
    pool = [r for ds in ("DM", "AE", "CM") for r in st.rows[ds] if not r.added]
    for r in inj.pick(pool, 3, "BP-29/noaudit"):
        oid, _v = odm_item_values(r)[0]
        col = {"ETHNIC_OTHER_TEXT": "ETHOTH"}.get(oid, oid)
        h.no_audit.add((r.record_id, oid))
        inj.add("BP-29", r, [col], "SUSPECT_EVIDENCE", "T1", None, extra={
            "gap": "ITEMDATA_WITHOUT_AUDITRECORD", "item_oid": oid, "migrated_value": r.cols.get(col)})
    # ordinary history: 150 corrected values (Insert of an earlier value, then the Update)
    cands = []
    for ds, cols in (("VS", ("SYSBP", "DIABP", "PULSE", "TEMP", "WEIGHT")), ("AE", ("AESTDAT", "AEENDAT")),
                     ("CM", ("CMSTDAT", "CMDOSE")), ("DM", ("BRTHDAT",))):
        for r in st.rows[ds]:
            if r.clean() and not r.added:
                for c in cols:
                    v = r.cols.get(c)
                    if v not in (None, "") and "UN" not in v:
                        cands.append((r, c))
    for r, c in sorted(s.sample(cands, 150), key=lambda x: (x[0].uid, x[1])):
        h.updates[(r.record_id, c)] = [("Insert", perturb(r.cols[c], s)), ("Update", r.cols[c])]
    return h
