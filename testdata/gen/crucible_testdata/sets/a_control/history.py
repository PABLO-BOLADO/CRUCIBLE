"""Synthetic EDC history of A_control (docs/25 §3.4), seeded.

- **Audit trail**: one ``Insert`` per non-empty CRF item value (time = record date 09:00 site time +
  seeded minutes, one offset per record), plus exactly ``N_UPDATES`` ``Update``s on seeded values; each
  update keeps the previous value as the earlier ``Insert`` and carries a reason for change.
- **Signatures**: one per subject with a ``DS`` record, at ``SubjectData`` level, by ``site<id>.pi``,
  dated on the subject's last ``DS`` date (17:00 site time).
- **Attributes**: ``SDV`` on every ``DM`` and ``AE`` form; ``FREEZE`` on subjects with a ``COMPLETED``
  disposition; ``LOCK`` on none.
- **Queries**: ``N_QUERIES`` threads (1-4 messages, Open -> Answered -> Closed); ``N_FORM_QUERIES`` of
  them are form-level (``QUERY_NOT_TRANSFERABLE``), the others item-level on seeded CRF values.

Every random choice comes from a named stream (docs/25 §7.2); adding a stream shifts no other.
"""

from __future__ import annotations

import datetime as dt
from dataclasses import dataclass
from decimal import Decimal

from ...seeds import Seeds
from ...writers.csvs import LegacyAttribute, QueryMessage, attribute_sort_key, query_sort_key
from .common import CRA_MONITOR, DM_REVIEWER, MONTH_NUM, SITE_TZ, local_iso, site_users
from .convert import Package

N_UPDATES = 3000
N_QUERIES = 400
N_FORM_QUERIES = 12

#: kind of each column that may carry a seeded update (previous value generator)
UPDATE_COLUMNS = {
    "DM": {"AGE": "int", "SEX": "choice", "RACE": "choice", "ETHNIC": "choice", "ARMCD": "choice",
           "RFICDAT": "date"},
    "SV": {"SVSTDAT": "date"},
    "VS": {"SYSBP": "int", "DIABP": "int", "PULSE": "int", "TEMP": "dec", "WEIGHT": "dec", "HEIGHT": "dec"},
    "AE": {"AETERM": "text", "AESTDAT": "date", "AEENDAT": "date", "AESEV": "choice", "AESER": "choice",
           "AEREL": "choice", "AEOUT": "choice"},
    "CM": {"CMTRT": "text", "CMINDC": "text", "CMDOSE": "dec", "CMDOSU": "choice", "CMDOSFRQ": "choice",
           "CMROUTE": "choice", "CMSTDAT": "date", "CMENDAT": "date"},
    "EX": {"EXDOSE": "dec", "EXSTDAT": "date", "EXENDAT": "date"},
    "MH": {"MHTERM": "text", "MHCAT": "choice", "MHSTDAT": "date"},
    "DS": {"DSTERM": "text", "DSSTDAT": "date"},
}
#: datasets whose item values may carry an item-level legacy query (mapped CRF data only)
QUERY_DATASETS = ("DM", "VS", "AE", "CM", "EX", "MH", "DS")
QUERY_EXCLUDED_COLUMNS = {"DTHFL"}   # no target item (A-F2): a query there could not be carried

REASONS = (
    "Data entry error",
    "Transcription error corrected against source",
    "Updated per query response",
    "Corrected after source data verification",
    "Value clarified by the investigator",
)
OPEN_TEXTS = (
    "Please verify {item} against the source document.",
    "{item} looks inconsistent with other data of this subject. Please confirm or correct.",
    "Please confirm the value entered for {item}.",
)
FORM_OPEN_TEXTS = (
    "Please review this form for completeness against the source documents.",
    "Several values on this form need confirmation. Please review the whole form.",
)
ANSWER_TEXTS = ("Value confirmed against the source document.", "Corrected per source document.",
                "Confirmed by the investigator.")
REOPEN_TEXT = "Response not sufficient. Please provide the source reference."
CLOSE_TEXT = "Response accepted. Query closed."
THREAD_STATUSES = {1: ("OPEN",), 2: ("OPEN", "ANSWERED"), 3: ("OPEN", "ANSWERED", "CLOSED"),
                   4: ("OPEN", "ANSWERED", "OPEN", "ANSWERED")}
_MONTHS = {v: k for k, v in MONTH_NUM.items()}


@dataclass(frozen=True)
class Insert:
    local: dt.datetime
    user: str


@dataclass(frozen=True)
class Update:
    previous: str
    local: dt.datetime
    user: str
    reason: str


@dataclass
class History:
    inserts: dict          # dataset -> [Insert] parallel to rows
    updates: dict          # (dataset, row_index, column) -> Update
    signatures: dict       # subject -> (site, local datetime, user)
    queries: list          # [QueryMessage] in canonical order
    query_threads: list    # [dict(id, level, dataset, row, column, messages)]
    attributes: list       # [LegacyAttribute] in canonical order


# ------------------------------------------------------------------------------------------
# previous values (the value before a seeded update)
# ------------------------------------------------------------------------------------------
def _prev_date(v: str, s) -> str:
    day, mon, year = v.split(" ")
    if day == "UN":
        return f"{day} {mon} {int(year) - 1}"
    d = dt.date(int(year), MONTH_NUM[mon], int(day)) + dt.timedelta(days=s.choice((-3, -2, -1, 1, 2, 3)))
    return f"{d.day:02d} {_MONTHS[d.month]} {d.year}"


def _prev_int(v: str, s) -> str:
    n = int(v)
    delta = s.choice((-3, -2, -1, 1, 2, 3))
    return str(n + delta if n + delta > 0 else n + abs(delta))


def _prev_dec(v: str, s) -> str:
    d = Decimal(v)
    scale = -d.as_tuple().exponent if d.as_tuple().exponent < 0 else 0
    step = Decimal(1).scaleb(-scale)
    k = s.choice((-3, -2, -1, 1, 2, 3))
    out = d + step * k
    if out <= 0:
        out = d + step * abs(k)
    return f"{out:.{scale}f}"


def _prev_text(v: str, s) -> str:
    pairs = [i for i in range(len(v) - 1) if v[i] != v[i + 1] and v[i] != " " and v[i + 1] != " "]
    if not pairs:
        return v + "."
    i = s.choice(pairs)
    return v[:i] + v[i + 1] + v[i] + v[i + 2:]


def previous_value(kind: str, value: str, domain: list[str], s) -> str:
    if kind == "date":
        out = _prev_date(value, s)
    elif kind == "int":
        out = _prev_int(value, s)
    elif kind == "dec":
        out = _prev_dec(value, s)
    elif kind == "choice":
        out = s.choice([x for x in domain if x != value])
    else:
        out = _prev_text(value, s)
    if out == value:
        raise RuntimeError(f"previous value equals current value {value!r}")
    return out


# ------------------------------------------------------------------------------------------
# build
# ------------------------------------------------------------------------------------------
def build_history(pkg: Package, seeds: Seeds) -> History:
    crf = {n: d for n, d in pkg.datasets.items() if d.kind == "crf"}

    # inserts: one time and user per record
    inserts: dict[str, list[Insert]] = {}
    for name, d in crf.items():
        s = seeds.stream(f"audit/insert/{name}")
        out = []
        for info in d.info:
            users = site_users(info.site)
            t = dt.datetime.combine(info.record_date, dt.time(9, 0)) + dt.timedelta(minutes=s.randint(0, 479))
            out.append(Insert(t, users["crc1"] if s.random() < 0.6 else users["crc2"]))
        inserts[name] = out

    # updates: N_UPDATES distinct non-empty values among UPDATE_COLUMNS
    candidates = []
    domains: dict[tuple, list] = {}
    for name, cols in UPDATE_COLUMNS.items():
        d = crf[name]
        for col, kind in cols.items():
            ci = d.col(col)
            if kind == "choice":
                domains[(name, col)] = sorted({r[ci] for r in d.rows if r[ci]})
                if len(domains[(name, col)]) < 2:
                    continue
            candidates += [(name, i, col) for i, r in enumerate(d.rows) if r[ci]]
    s = seeds.stream("audit/updates")
    chosen = sorted(s.sample(candidates, N_UPDATES),
                    key=lambda k: (list(crf).index(k[0]), k[1], crf[k[0]].col(k[2])))
    updates = {}
    for name, i, col in chosen:
        d = crf[name]
        value = d.rows[i][d.col(col)]
        su = seeds.stream(f"audit/update/{name}/{d.info[i].record_id}/{col}")
        prev = previous_value(UPDATE_COLUMNS[name][col], value, domains.get((name, col), []), su)
        ins = inserts[name][i]
        users = site_users(d.info[i].site)
        when = ins.local + dt.timedelta(days=su.randint(1, 30), minutes=su.randint(0, 240))
        user = users["crc2"] if ins.user == users["crc1"] else users["crc1"]
        updates[(name, i, col)] = Update(prev, when, user, su.choice(REASONS))

    # signatures: last DS date per subject
    signatures = {}
    ds = crf["DS"]
    for info in ds.info:
        cur = signatures.get(info.subject)
        if cur is None or info.record_date > cur[1].date():
            signatures[info.subject] = (info.site, dt.datetime.combine(info.record_date, dt.time(17, 0)),
                                        site_users(info.site)["pi"])

    queries, threads = _queries(pkg, crf, inserts, updates, seeds)
    attributes = _attributes(pkg, crf, inserts)
    return History(inserts, updates, signatures, queries, threads, attributes)


def _last_change(name, i, col, inserts, updates) -> dt.datetime:
    u = updates.get((name, i, col))
    return u.local if u else inserts[name][i].local


def _queries(pkg, crf, inserts, updates, seeds):
    item_cands = []
    form_cands = {}
    for name in QUERY_DATASETS:
        d = crf[name]
        cols = [c for c in d.item_columns() if d.roles[c] == "item" and c not in QUERY_EXCLUDED_COLUMNS]
        idx = [(c, d.col(c)) for c in cols]
        for i, r in enumerate(d.rows):
            for c, ci in idx:
                if r[ci]:
                    item_cands.append((name, i, c))
            info = d.info[i]
            form_cands.setdefault((name, info.subject, info.event_oid, info.event_seq, info.form_oid, info.form_seq), i)
    s_items = seeds.stream("queries/items")
    s_forms = seeds.stream("queries/forms")
    picked = [("ITEM", n, i, c) for n, i, c in s_items.sample(item_cands, N_QUERIES - N_FORM_QUERIES)]
    form_keys = sorted(form_cands)
    picked += [("FORM", k[0], form_cands[k], None) for k in s_forms.sample(form_keys, N_FORM_QUERIES)]
    order = {n: k for k, n in enumerate(crf)}
    picked.sort(key=lambda p: (crf[p[1]].info[p[2]].site, crf[p[1]].info[p[2]].subject, order[p[1]], p[2],
                               p[3] or ""))
    messages, threads = [], []
    for qn, (level, name, i, col) in enumerate(picked, start=1):
        qid = f"AQ-{qn:05d}"
        d = crf[name]
        info = d.info[i]
        row = d.rows[i]
        users = site_users(info.site)
        s = seeds.stream(f"queries/thread/{qid}")
        n_msgs = s.weighted_choice((1, 2, 3, 4), (25, 30, 35, 10))
        start = _last_change(name, i, col, inserts, updates) if col else inserts[name][i].local
        t = dt.datetime.combine(start.date() + dt.timedelta(days=s.randint(2, 30)), dt.time(10, 0)) + \
            dt.timedelta(minutes=s.randint(0, 420))
        ev, evseq = row[3], row[4]
        thread = {"query_id": qid, "level": level, "dataset": name, "xpt_row": i + 1, "column": col,
                  "record_id": info.record_id, "messages": []}
        for m, status in enumerate(THREAD_STATUSES[n_msgs], start=1):
            if m > 1:
                t = t + dt.timedelta(days=s.randint(1, 10), minutes=s.randint(0, 120))
            if status == "OPEN":
                text = (s.choice(OPEN_TEXTS).format(item=col) if level == "ITEM" else s.choice(FORM_OPEN_TEXTS)) \
                    if m == 1 else REOPEN_TEXT
                user = DM_REVIEWER
            elif status == "ANSWERED":
                text, user = s.choice(ANSWER_TEXTS), users["crc1"] if s.random() < 0.5 else users["crc2"]
            else:
                text, user = CLOSE_TEXT, DM_REVIEWER
            msg = QueryMessage(
                QUERYID=qid, SITEID=info.site, SUBJID=info.subject, EVENTOID=ev, EVENTSEQ=evseq,
                FORMOID=row[5], FORMSEQ=row[6], IGOID=row[7] if level == "ITEM" else None,
                IGSEQ=row[8] if level == "ITEM" else None, ITEMOID=col, LEVEL=level, MSGSEQ=m, STATUS=status,
                MSGTEXT=text, USER=user, DATETIME_LOCAL=local_iso(t), TZ=SITE_TZ[info.site])
            messages.append(msg)
            thread["messages"].append({"seq": m, "status": status})
        threads.append(thread)
    messages.sort(key=query_sort_key)
    return messages, threads


def _attributes(pkg, crf, inserts):
    out = []
    for name in ("DM", "AE"):
        d = crf[name]
        for i, info in enumerate(d.info):
            row = d.rows[i]
            when = inserts[name][i].local + dt.timedelta(days=30)
            out.append(LegacyAttribute(
                SITEID=info.site, SUBJID=info.subject, EVENTOID=row[3], EVENTSEQ=row[4], FORMOID=row[5],
                FORMSEQ=row[6], IGOID=None, IGSEQ=None, ITEMOID=None, LEVEL="FORM", ATTRIBUTE="SDV", VALUE="Y",
                REASON=None, USER=CRA_MONITOR, DATETIME_LOCAL=local_iso(when)))
    ds = crf["DS"]
    ci = ds.col("DSDECOD")
    last: dict[str, tuple] = {}
    completed = set()
    for i, info in enumerate(ds.info):
        if ds.rows[i][ci] == "COMPLETED":
            completed.add(info.subject)
        if info.subject not in last or info.record_date > last[info.subject][1]:
            last[info.subject] = (info.site, info.record_date)
    for subj in sorted(completed):
        site, date = last[subj]
        when = dt.datetime.combine(date + dt.timedelta(days=7), dt.time(10, 0))
        out.append(LegacyAttribute(
            SITEID=site, SUBJID=subj, EVENTOID=None, EVENTSEQ=None, FORMOID=None, FORMSEQ=None, IGOID=None,
            IGSEQ=None, ITEMOID=None, LEVEL="SUBJECT", ATTRIBUTE="FREEZE", VALUE="Y", REASON=None,
            USER=DM_REVIEWER, DATETIME_LOCAL=local_iso(when)))
    out.sort(key=attribute_sort_key)
    return out
