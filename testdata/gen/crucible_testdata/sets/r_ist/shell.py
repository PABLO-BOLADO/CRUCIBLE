"""The synthetic EDC shell of R_ist: what a Rave site would have recorded around the real IST values.

Nothing here changes a value. It adds, from a fixed seed (one named stream per patient and per hospital, so the
committed subset and the full rebuild give the same shell for the same patient): the calendar (randomisation date =
IST's year-month + a seeded day of the month that matches the recorded day of the week, the recorded local time of
day, then the relative "days elapsed" fields), the users, the entry timestamps (always after the visit), the
SDV / freeze / lock flags, the investigator signatures and a few queries. The real audit trail (first release ->
version 2 corrections) is added by the same model, with its own timestamps and a Closed query on every correction.
"""

from __future__ import annotations

import datetime as dt
from collections import Counter

from ...seeds import Seeds
from .common import (COLUMN_DEF, DM_USER, FORMS, SIGNED_FORMS, SYS_USER, V2_REASON_PREFIX)

EXTRA_QUERY_RATE = 0.04
EXTRA_STATUS = (("Open", 0.40), ("Answered", 0.40), ("Cancelled", 0.10), ("Forwarded", 0.10))
EXTRA_TEXTS = (
    "Please verify {label} ({value}) against the source document.",
    "{label} is recorded as {value}; please confirm it is not a transcription error.",
    "Value {value} for {label} is unusual for this site; please confirm.",
)
RESPONSES = {"Answered": "Checked against the source document: the value is correct.",
             "Forwarded": "Forwarded to the principal investigator for review."}
#: the date the coordinating centre applied the published corrections (synthetic day, any day of April 2011)
V2_DAY = dt.date(2011, 4, 12)


def _iso(t: dt.datetime) -> str:
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def user_of(hosp: str, role: str) -> str:
    return f"H{hosp}.{role}"


def site_of(hosp: str) -> str:
    return f"SITE.{hosp}"


class Tx:
    """One ItemData transaction."""
    __slots__ = ("type", "value", "ts", "reason", "user")

    def __init__(self, type_, value, ts, reason, user):
        self.type, self.value, self.ts, self.reason, self.user = type_, value, ts, reason, user  # value None = IsNull


class ItemModel:
    __slots__ = ("col", "txs", "verify", "freeze", "lock", "query")

    def __init__(self, col):
        self.col, self.txs = col, []
        self.verify = self.freeze = self.lock = False
        self.query = None  # dict of mdsol:Query attributes


class FormModel:
    __slots__ = ("oid", "event", "items", "signature", "base")

    def __init__(self, oid, event, base):
        self.oid, self.event, self.items, self.signature, self.base = oid, event, [], None, base


def _int_or_none(text: str, lo: int, hi: int):
    try:
        v = int(text)
    except ValueError:
        return None
    return v if lo <= v <= hi else None


def build_patient(p: dict, seeds: Seeds, site_rate: float) -> tuple[list[FormModel], Counter]:
    """The forms of one patient with their transactions, flags, queries and signatures, plus the correction stats."""
    cv, ov, hosp = p["cv"], p["ov"], p["hosp"]
    st = seeds.stream(f"p{p['record']:05d}")
    stats: Counter = Counter()

    # --- the calendar -------------------------------------------------------------------------------------
    year, month = (int(x) for x in cv["RDATE"].split("-"))
    dow = _int_or_none(cv["DAYLOCAL"], 1, 7)   # assumed 1 = Sunday ... 7 = Saturday (the sample is thin on 1 and 7)
    if dow is not None:
        want = (dow - 2) % 7                   # Python: Monday = 0
        day = st.choice([d for d in range(1, 29) if dt.date(year, month, d).weekday() == want])
    else:
        day = st.randint(1, 28)
    hour = _int_or_none(cv["HOURLOCAL"], 0, 23)
    minute = _int_or_none(cv["MINLOCAL"], 0, 59)
    hour = st.randint(8, 18) if hour is None else hour
    minute = st.randint(0, 59) if minute is None else minute
    rand_dt = dt.datetime(year, month, day, hour, minute, 0)
    rand_day = rand_dt.date()
    midday = dt.time(9, 0)

    def day_at(offset_days: int, extra_minutes: int = 0) -> dt.datetime:
        return dt.datetime.combine(rand_day + dt.timedelta(days=offset_days), midday) + dt.timedelta(
            minutes=extra_minutes)

    d14_off = _int_or_none(cv["FU1_COMP"], 0, 900)
    d14_off = st.randint(14, 28) if d14_off is None else d14_off
    m6_off = _int_or_none(cv["FU2_DONE"], 0, 1500)
    m6_off = 183 + st.randint(-5, 10) if m6_off is None else m6_off
    bases = {
        "DM": rand_dt + dt.timedelta(minutes=st.randint(5, 90)),
        "RAND": rand_dt + dt.timedelta(minutes=st.randint(5, 90)),
        "ALLOC": rand_dt + dt.timedelta(minutes=st.randint(1, 4)),
    }
    d14_base = day_at(d14_off + st.randint(1, 3), st.randint(0, 360))
    for oid in ("TRT14", "EVT14", "DX14", "DISCH"):
        bases[oid] = d14_base + dt.timedelta(minutes=st.randint(0, 20))
    m6_base = day_at(m6_off + st.randint(1, 3), st.randint(0, 360))
    bases["FU6"] = m6_base
    v2_base = dt.datetime.combine(V2_DAY + dt.timedelta(days=st.randint(0, 5)), dt.time(8, 0)) + dt.timedelta(
        minutes=st.randint(0, 540))
    deriv_base = max(bases.values()) + dt.timedelta(days=st.randint(1, 7), hours=-6)
    bases["DERIV"] = dt.datetime.combine(deriv_base.date(), dt.time(3, 0)) + dt.timedelta(minutes=st.randint(0, 59))

    crc, pi = user_of(hosp, "crc"), user_of(hosp, "pi")
    forms: list[FormModel] = []
    for oid, event, _name, who, items in FORMS:
        present = any(cv[i[0]] != "" or ov[i[0]] != "" for i in items)
        if not present:
            continue
        form = FormModel(oid, event, bases[oid])
        user = crc if who == "crc" else SYS_USER
        has_update = False
        for k, (col, _dt, label, cond, _cl) in enumerate(items):
            c, o = cv[col], ov[col]
            if c == "" and o == "" and cond:
                continue
            item = ItemModel(col)
            ts = _iso(form.base + dt.timedelta(seconds=13 * k))
            if c == o:
                item.txs.append(Tx("Insert", c or None, ts, None, user))
            else:
                has_update = True
                item.txs.append(Tx("Insert", o or None, ts, None, user))
                reason = (f"{V2_REASON_PREFIX} (doi:10.7488/ds/104): the first-release value of this "
                          "date-of-event variable was erroneous.")
                if o == "":
                    kind, was = "null_to_value", "empty"
                elif c == "":
                    kind, was = "blank_to_null", f"'{o}' (blank)"
                    reason = f"{V2_REASON_PREFIX} (doi:10.7488/ds/104): the blank of the first release is empty in version 2."
                else:
                    kind, was = "value_to_value", o
                item.txs.append(Tx("Update", c or None, _iso(v2_base + dt.timedelta(seconds=13 * k)), reason, DM_USER))
                item.query = {
                    "Value": f"IST v2: {col} was {was} in the first release, now {c or 'empty'}.",
                    "QueryRepeatKey": "1", "Recipient": "Site from System", "Status": "Closed",
                    "RequiresResponse": "No", "Response": "Corrected in IST version 2.",
                }
                stats[f"corr:{kind}"] += 1
                stats[f"corr_col:{col}"] += 1
            form.items.append(item)
        # SDV / freeze / lock (never on the derived form; a form corrected after the fact is neither frozen nor locked)
        if oid != "DERIV" and st.chance(site_rate):
            frozen = (not has_update) and st.chance(0.35)
            locked = frozen and st.chance(0.5)
            for item in form.items:
                item.verify = st.chance(0.85)
                item.freeze = frozen
                item.lock = locked
        if oid in SIGNED_FORMS and st.chance(SIGNED_FORMS[oid]):
            last = max(i.txs[0].ts for i in form.items)
            last_dt = dt.datetime.strptime(last, "%Y-%m-%dT%H:%M:%SZ")
            form.signature = (pi, _iso(last_dt + dt.timedelta(days=st.randint(1, 15), hours=st.randint(0, 8))))
        forms.append(form)

    # --- a few extra queries on untouched, non-null values --------------------------------------------------
    if st.chance(EXTRA_QUERY_RATE):
        pool = [(f, i) for f in forms if f.oid != "DERIV" for i in f.items
                if i.query is None and i.txs[-1].value is not None]
        if pool:
            f, item = st.choice(pool)
            status = st.weighted_choice([s for s, _ in EXTRA_STATUS], [w for _, w in EXTRA_STATUS])
            label = COLUMN_DEF[item.col][2]
            q = {"Value": st.choice(EXTRA_TEXTS).format(label=label, value=item.txs[-1].value),
                 "QueryRepeatKey": "1", "Recipient": "Site from System", "Status": status, "RequiresResponse": "Yes"}
            if status in RESPONSES:
                q["Response"] = RESPONSES[status]
            item.query = q
            stats["extra_queries"] += 1
    return forms, stats
