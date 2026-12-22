"""The synthetic layer of N_nhanes (docs/25 §5A.3), seeded.

NHANES has one examination per person and no calendar date. Everything below is invented by this
script from a fixed seed and is declared as such in ``EXPECTED.json`` (``synthetic_additions``) and in
the set's README. The measured values are never touched.

- **Visit dates.** ``RIDEXMON`` (real) says in which six-month period of the cycle the person was
  examined: 1 = November 1 - April 30, 2 = May 1 - October 31 (NHANES documentation). The synthetic
  screening date falls in that period (years 2017/2018 chosen here), the exam date 1-28 days later.
- **Audit trail**: one ``Insert`` per non-empty CRF item value (record date 09:00 site time + seeded
  minutes, one offset per record) plus exactly ``N_UPDATES`` ``Update`` records on seeded values; each
  update keeps the previous value as the earlier ``Insert`` and carries a reason for change.
- **Signatures**: one per signed subject (a seeded share), at ``SubjectData`` level by ``site<id>.pi``,
  17:00 site time, 14 days after the exam.
- **Attributes**: ``SDV`` on every ``DM`` form, ``FREEZE`` on signed subjects.
- **Queries**: ``N_QUERIES`` threads (1-4 messages, Open -> Answered -> Closed); ``N_FORM_QUERIES`` of
  them form-level.

Every random choice comes from a named stream (docs/25 §7.2); adding a stream shifts no other.
"""

from __future__ import annotations

import datetime as dt

from ...seeds import Seeds
from ...writers.csvs import LegacyAttribute, QueryMessage, attribute_sort_key, query_sort_key
from ..a_control.common import MONTH_NUM, local_iso
from ..a_control.history import (
    ANSWER_TEXTS,
    CLOSE_TEXT,
    FORM_OPEN_TEXTS,
    OPEN_TEXTS,
    REASONS,
    REOPEN_TEXT,
    THREAD_STATUSES,
    History,
    Insert,
    Update,
    previous_value,
)
from .common import CRA_MONITOR, DM_REVIEWER, site_users
from .convert import NhPackage

N_UPDATES = 500
N_QUERIES = 60
N_FORM_QUERIES = 3
SIGNED_SHARE = 0.7

#: the two six-month periods of RIDEXMON: (first day, last day)
WINDOWS = {1: (dt.date(2017, 11, 1), dt.date(2018, 4, 30)), 2: (dt.date(2018, 5, 1), dt.date(2018, 10, 31))}

#: columns that may carry a seeded update, with the kind of their previous-value generator
UPDATE_COLUMNS = {
    "DM": {"RIDAGEYR": "int", "RIDRETH1": "choice", "RIDRETH3": "choice", "DMDEDUC2": "choice",
           "DMDMARTL": "choice", "INDHHIN2": "choice", "RFICDAT": "date"},
    "SV": {"SVSTDAT": "date"},
    "VS": {"BPXPLS": "int", "BPXSY1": "int", "BPXDI1": "int", "BPXSY2": "int", "BPXDI2": "int", "BPXSY3": "int",
           "BPXDI3": "int", "BMXWT": "dec", "BMXHT": "dec", "BMXWAIST": "dec"},
    "CM": {"RXDDRUG": "text", "RXDUSE": "choice"},
    "MH": {"MCQ010": "choice", "MCQ080": "choice", "MCQ160A": "choice", "MCQ160B": "choice",
           "MCQ220": "choice"},
}
QUERY_DATASETS = ("DM", "VS", "CM", "MH")
#: columns whose value is a code/key the site would not be queried about (identifier-like or synthetic)
QUERY_EXCLUDED_COLUMNS = {"SDDSRVYR", "SDMVPSU", "SDMVSTRA", "WTINT2YR", "WTMEC2YR"}
_MONTHS = {v: k for k, v in MONTH_NUM.items()}


def visit_dates(demo_rows: dict[int, dict], seeds: Seeds) -> dict[int, tuple[dt.date, dt.date]]:
    """``{seqn: (screening date, exam date)}``, a stream per subject. ``demo_rows`` holds the DEMO_J row
    (numeric values as floats) of each selected subject."""
    out = {}
    for seqn in sorted(demo_rows):
        s = seeds.stream(f"dates/{seqn}")
        period = demo_rows[seqn].get("RIDEXMON")
        first, last = WINDOWS[int(period)] if period in (1.0, 2.0) else WINDOWS[1 + s.below(2)]
        span = (last - first).days - 28
        d0 = first + dt.timedelta(days=s.randint(0, span))
        out[seqn] = (d0, d0 + dt.timedelta(days=s.randint(1, 28)))
    return out


def build_history(pkg: NhPackage, seeds: Seeds) -> History:
    crf = {n: d for n, d in pkg.datasets.items() if d.kind == "crf"}

    inserts: dict[str, list[Insert]] = {}
    for name, d in crf.items():
        s = seeds.stream(f"audit/insert/{name}")
        out = []
        for info in d.info:
            users = site_users(info.site)
            t = dt.datetime.combine(info.record_date, dt.time(9, 0)) + dt.timedelta(minutes=s.randint(0, 479))
            out.append(Insert(t, users["crc1"] if s.random() < 0.6 else users["crc2"]))
        inserts[name] = out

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

    # signatures: a seeded share of the subjects
    signatures = {}
    s = seeds.stream("signatures")
    for site, subj in pkg.subjects:
        if s.random() < SIGNED_SHARE:
            signatures[subj] = (site, dt.datetime.combine(pkg.exam[subj] + dt.timedelta(days=14), dt.time(17, 0)),
                                site_users(site)["pi"])

    queries, threads = _queries(pkg, crf, inserts, updates, seeds)
    attributes = _attributes(pkg, crf, inserts, signatures)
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
        qid = f"NQ-{qn:05d}"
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
                MSGTEXT=text, USER=user, DATETIME_LOCAL=local_iso(t), TZ=pkg.tz[info.site])
            messages.append(msg)
            thread["messages"].append({"seq": m, "status": status})
        threads.append(thread)
    messages.sort(key=query_sort_key)
    return messages, threads


def _attributes(pkg, crf, inserts, signatures):
    out = []
    d = crf["DM"]
    for i, info in enumerate(d.info):
        row = d.rows[i]
        when = inserts["DM"][i].local + dt.timedelta(days=30)
        out.append(LegacyAttribute(
            SITEID=info.site, SUBJID=info.subject, EVENTOID=row[3], EVENTSEQ=row[4], FORMOID=row[5],
            FORMSEQ=row[6], IGOID=None, IGSEQ=None, ITEMOID=None, LEVEL="FORM", ATTRIBUTE="SDV", VALUE="Y",
            REASON=None, USER=CRA_MONITOR, DATETIME_LOCAL=local_iso(when)))
    for subj in sorted(signatures):
        site, signed, _ = signatures[subj]
        out.append(LegacyAttribute(
            SITEID=site, SUBJID=subj, EVENTOID=None, EVENTSEQ=None, FORMOID=None, FORMSEQ=None, IGOID=None,
            IGSEQ=None, ITEMOID=None, LEVEL="SUBJECT", ATTRIBUTE="FREEZE", VALUE="Y", REASON=None,
            USER=DM_REVIEWER, DATETIME_LOCAL=local_iso(signed + dt.timedelta(days=7))))
    out.sort(key=attribute_sort_key)
    return out
