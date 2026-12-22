"""C_massive phase B: write the source package and the side files (docs/25 §5, §6).

Everything is streamed: the central-lab dataset is generated pair by pair into the XPT writer and the
ODM (2,904,118 ``AuditRecord`` s) is written subject by subject; nothing holds the whole ODM in memory.
"""

from __future__ import annotations

import datetime as dt
from decimal import Decimal, InvalidOperation
from functools import lru_cache
from pathlib import Path
from zoneinfo import ZoneInfo

from ... import design as D
from ...seeds import Seeds
from ...writers.csvs import LegacyAttribute, QueryMessage, attribute_sort_key, write_package_json
from ...writers.odm import AdminData, AuditRecord, Location, OdmWriter, Signature, SignatureDef, User
from ...writers.xpt import XptColumn, write_xpt
from . import model as M
from . import target as T

SLOTS = 4  # update slots per updatable value (selection sampling picks exactly the missing audit records)
NOT_UPDATABLE = M.UNIT_COLUMNS | {"AGEU", "COUNTRY", "LBTESTCD", "VSPERF"}
REASONS = ["Data entry error", "Transcription error corrected", "Source document updated",
           "Corrected in response to a query", "Value re-measured and re-entered", "Late data clarification"]
LOC = "LOC.{}".format
SIGNATURE_DEF = "SD.PI"


def _codes(cl):
    return D.codelist_codes(cl)


CODE_DOMAINS = {
    "SEX": ["M", "F"], "RACE": _codes("RACE"), "ETHNIC": _codes("ETHNIC"), "ARMCD": ["PBO", "XANL", "XANH"],
    "AESEV": _codes("AESEV"), "AESER": ["Y", "N"], "AEREL": _codes("AEREL"), "AEACN": _codes("ACN"),
    "AEOUT": _codes("OUT"), "AEONGO": ["Y", "N"], "CMONGO": ["Y", "N"],
    "CMDOSU": [e[1] for e in D.CMDOSU_ENTRIES], "CMDOSFRQ": [e[0] for e in D.FREQ_PILOT_VALUES],
    "CMROUTE": [e[1] for e in D.ROUTE_ENTRIES], "LBNRIND": ["N", "L", "H"],
}
CRF_DATE_COLS = {"RFICDAT", "BRTHDAT", "SVSTDAT", "AESTDAT", "AEENDAT", "CMSTDAT", "CMENDAT"}


# ------------------------------------------------------------------------------------------------
# time helpers
# ------------------------------------------------------------------------------------------------
@lru_cache(maxsize=None)
def _offset(tz: str, day: dt.date) -> str:
    off = ZoneInfo(tz).utcoffset(dt.datetime.combine(day, dt.time(12, 0)))
    mins = int(off.total_seconds() // 60)
    sign = "+" if mins >= 0 else "-"
    mins = abs(mins)
    return f"{sign}{mins // 60:02d}:{mins % 60:02d}"


def ts(tz: str, t: dt.datetime) -> str:
    return t.strftime("%Y-%m-%dT%H:%M:%S") + _offset(tz, t.date())


def local(t: dt.datetime) -> str:
    return t.strftime("%Y-%m-%dT%H:%M:%S")


# ------------------------------------------------------------------------------------------------
# prior values for the legacy history (Insert v0, Update v1 ... final = XPT value)
# ------------------------------------------------------------------------------------------------
_MON = {m: i for i, m in enumerate(M.MON) if m}


def _prior(col: str, v: str, st) -> str:
    if col in CODE_DOMAINS:
        dom = [x for x in CODE_DOMAINS[col] if x != v]
        return st.choice(dom)
    if col in CRF_DATE_COLS:
        d, mon, y = v.split(" ")
        if d == "UN":
            if mon == "UNK":
                return f"UN UNK {int(y) - 1}"
            m = _MON[mon] % 12 + 1
            return f"UN {M.MON[m]} {y}"
        x = dt.date(int(y), _MON[mon], int(d)) + dt.timedelta(days=st.choice([-3, -2, -1, 1, 2, 3]))
        return M.crf_date(x)
    if col == "LBDAT":
        if "-" in v:
            x = dt.date.fromisoformat(v) + dt.timedelta(days=st.choice([-2, -1, 1, 2]))
            return x.isoformat()
        d, m, y = v.split("/")
        x = dt.date(int(y), int(m), int(d)) + dt.timedelta(days=st.choice([-2, -1, 1, 2]))
        return M.dmy(x)
    try:
        d = Decimal(v)
    except InvalidOperation:
        d = None
    if d is not None and v not in M.SENTINELS:
        exp = d.as_tuple().exponent
        step = Decimal(1).scaleb(exp)
        k = st.choice([-3, -2, -1, 1, 2, 3])
        new = d + step * k
        if new <= 0:
            new = d + step * abs(k)
        return f"{new:.{max(0, -exp)}f}"
    if len(v) > 4:
        return v[:-1]
    return v + "x"


def prior_chain(col: str, final: str, k: int, st) -> list[str]:
    """k earlier values (oldest first); consecutive values differ."""
    chain = []
    cur = final
    for _ in range(k):
        p = _prior(col, cur, st)
        if p == cur:
            p = cur + "0"
        chain.append(p)
        cur = p
    return list(reversed(chain))


# ------------------------------------------------------------------------------------------------
# XPT
# ------------------------------------------------------------------------------------------------
def crf_columns(ds: str) -> list[XptColumn]:
    return [XptColumn(n, l, t) for n, l, t in M.STRUCT] + [XptColumn(n, l, "char") for n, l in M.ITEMS[ds]]


def write_crf_xpts(src: Path, plan: M.Plan) -> dict:
    out = {}
    labels = {"DM": "Demographics", "SV": "Subject visits", "VS": "Vital signs", "LBLOC": "Local laboratory",
              "AE": "Adverse events", "CM": "Concomitant medications"}
    for ds in M.CRF_DATASETS:
        cols = crf_columns(ds)
        names = [c.name for c in cols]
        out[ds] = write_xpt(src / f"{ds}.xpt", ds, cols, ([r[c] for c in names] for r in plan.rows[ds]),
                            file_label=labels[ds])
    return out


def write_lb_xpt(src: Path, seeds: Seeds, plan: M.Plan) -> dict:
    stats = {"rows": 0, "values": 0, "synonym": 0, "sentinel": 0, "held_values": 0, "studyid_counter_examples": 0}
    held_rows = {h[3] for h in plan.held}

    def gen():
        i = 0
        for pi in range(len(plan.pairs)):
            for row in M.lb_pair_rows(seeds, plan, pi):
                v = T.values_lb(row)
                if row[0] != M.STUDYID:  # proof of LB.STUDYID REDUNDANT (H-249), on every row
                    stats["studyid_counter_examples"] += 1
                stats["values"] += v
                if i in held_rows:
                    stats["held_values"] += v
                i += 1
                yield row
        stats["rows"] = i

    cols = [XptColumn(n, l, t) for n, l, t in M.LB_COLUMNS]
    n = write_xpt(src / "LB.xpt", "LB", cols, gen(), file_label="Central laboratory transfer")
    assert n == stats["rows"] == M.ROWS["LB"]
    stats["synonym"] = len(plan.lb_synonym)
    stats["sentinel"] = len(plan.lb_sentinel)
    return stats


# ------------------------------------------------------------------------------------------------
# ODM with the legacy audit trail
# ------------------------------------------------------------------------------------------------
def _item_cols(ds: str) -> list[str]:
    return [c for c, _ in M.ITEMS[ds]]


def count_values(plan: M.Plan) -> tuple[int, int, dict]:
    inserts = updatable = 0
    by_ds = {}
    for ds in M.CRF_DATASETS:
        cols = _item_cols(ds)
        n = 0
        for r in plan.rows[ds]:
            for c in cols:
                if r[c] not in ("", None):
                    n += 1
                    if c not in NOT_UPDATABLE:
                        updatable += 1
        by_ds[ds] = n
        inserts += n
    return inserts, updatable, by_ds


class _Selector:
    """Selection sampling (Knuth's algorithm S): exactly ``need`` of ``slots`` slots, in stream order."""

    def __init__(self, need: int, slots: int, st):
        self.need, self.slots, self.st = need, slots, st

    def take(self, k: int) -> int:
        n = 0
        for _ in range(k):
            if self.st.random() * self.slots < self.need:
                n += 1
                self.need -= 1
            self.slots -= 1
        return n


def admin_data(plan: M.Plan) -> AdminData:
    users, locs = [], []
    for s in plan.sites:
        u = D.site_users(s["site"])
        for role in ("crc1", "crc2", "pi"):
            users.append(User(u[role], u[role], organization=f"Site {s['site']}", location_refs=(LOC(s["site"]),)))
        locs.append(Location(LOC(s["site"]), s["name"]))
    users.append(User(D.DM_REVIEWER, D.DM_REVIEWER, organization="Sponsor data management"))
    users.append(User(D.CRA_MONITOR, D.CRA_MONITOR, organization="Sponsor monitoring"))
    return AdminData(users=users, locations=locs,
                     signature_defs=[SignatureDef(SIGNATURE_DEF, "Investigator signature",
                                                  "I confirm that the data of this form are complete and accurate.")])


def _subject_layout(s: M.Subject):
    """[(event oid, repeat key, [(form oid, form repeat key, [rows])])] in ODM order."""
    evs: dict = {}

    def add(ev, rk, form, frk, rows):
        evs.setdefault((ev, rk), []).append((form, frk, rows))

    for ev in s.events_in_order:
        evs[(ev, 1)] = []
    add("SCR", 1, "DM", 1, s.rows["DM"])
    for r in s.rows["SV"]:
        add(r["EVENTOID"], 1, "SV", 1, [r])
    for r in s.rows["VS"]:
        add(r["EVENTOID"], 1, "VS", 1, [r])
    groups: dict = {}
    for r in s.rows["LBLOC"]:
        groups.setdefault((r["EVENTOID"], r["EVENTSEQ"]), []).append(r)
    for (ev, rk), rows in groups.items():
        add(ev, rk, "LBLOC", 1, rows)
    for ds in ("AE", "CM"):
        for r in s.rows[ds]:
            add("LOGS", 1, ds, r["FORMSEQ"], [r])
    order = {"DM": 0, "SV": 1, "VS": 2, "LBLOC": 3, "AE": 4, "CM": 5}
    out = []
    for (ev, rk), forms in sorted(evs.items(), key=lambda kv: (M.EVENT_RANK.get(kv[0][0], 999), kv[0][1])):
        forms.sort(key=lambda f: (order[f[0]], f[1]))
        out.append((ev, rk, forms))
    return out


def write_odm(path: Path, seeds: Seeds, plan: M.Plan) -> dict:
    inserts, updatable, ins_by_ds = count_values(plan)
    need = M.AUDIT_RECORDS - inserts
    if need < 0:
        raise AssertionError(f"inserts alone ({inserts}) exceed the {M.AUDIT_RECORDS} audit records")
    if need > updatable * SLOTS:
        raise AssertionError("not enough update slots")
    sel = _Selector(need, updatable * SLOTS, seeds.stream("audit/slots"))
    st = seeds.stream("audit/history")
    audit_by_ds = {ds: 0 for ds in M.CRF_DATASETS}
    sig_by_ds = {ds: 0 for ds in M.CRF_DATASETS}
    updates_by_ds = {ds: 0 for ds in M.CRF_DATASETS}
    sig_dates: dict[int, dt.datetime] = {}
    end = M.AUDIT_END
    with OdmWriter(path, file_oid="ODM.XP-301.C_MASSIVE", study_oid=D.STUDY, mdv_oid="MDV.XP-301.LEGACY.1",
                   admin=admin_data(plan), source_system="XP301-LEGACY-EDC") as w:
        for s in plan.subjects:
            tz, loc = s.tz, LOC(s.site)
            users = D.site_users(s.site)
            layout = _subject_layout(s)
            # 1) history of every value of the subject (times), so that the signature follows it
            hist = {}
            latest = None
            for ev, rk, forms in layout:
                for form, frk, rows in forms:
                    for r in rows:
                        base = dt.datetime.combine(r["_rec"], dt.time(9, 0)) + dt.timedelta(minutes=st.randint(0, 420))
                        user = users[st.choice(["crc1", "crc2"])]
                        items = []
                        for j, c in enumerate(_item_cols(form)):
                            v = r[c]
                            if v in ("", None):
                                continue
                            k = sel.take(SLOTS) if c not in NOT_UPDATABLE else 0
                            t = min(base + dt.timedelta(minutes=j), end)
                            trans = []
                            values = prior_chain(c, v, k, st) + [v] if k else [v]
                            for n, val in enumerate(values):
                                if n:
                                    t2 = t + dt.timedelta(days=st.randint(1, 20), minutes=st.randint(0, 300))
                                    t = t2 if t2 <= end else t + dt.timedelta(minutes=1)
                                trans.append((val, "Insert" if n == 0 else "Update", t,
                                              None if n == 0 else st.choice(REASONS),
                                              user if n == 0 else users[st.choice(["crc1", "crc2"])]))
                            if latest is None or t > latest:
                                latest = t
                            items.append((M.ODM_ITEM_OID.get(c, c), trans))
                        hist[id(r)] = items
            sig = None
            if s.signed:
                sdt = dt.datetime.combine(latest.date() + dt.timedelta(days=1), dt.time(16, 0))
                sig_dates[s.idx] = sdt
                sig = Signature(users["pi"], loc, SIGNATURE_DEF, ts(tz, sdt))
            # 2) write
            with w.subject(s.sid, site_ref=loc):
                for ev, rk, forms in layout:
                    with w.event(ev, str(rk)):
                        for form, frk, rows in forms:
                            with w.form(form, str(frk), signature=sig):
                                if sig is not None:
                                    sig_by_ds[form] += 1
                                for r in rows:
                                    with w.item_group(form, str(r["IGSEQ"]), record_id=r["RECORDID"]):
                                        for oid, trans in hist[id(r)]:
                                            for val, tt, t, reason, user in trans:
                                                w.item(oid, val, tt, audit=AuditRecord(
                                                    user, loc, ts(tz, t), reason_for_change=reason,
                                                    source_id=r["RECORDID"]))
                                                audit_by_ds[form] += 1
                                                if tt == "Update":
                                                    updates_by_ds[form] += 1
    assert sel.need == 0 and sel.slots == 0
    counts = w.counts.as_dict()
    assert counts["audit_records"] == M.AUDIT_RECORDS == counts["item_data"]
    return {"counts": counts, "inserts": inserts, "inserts_by_dataset": ins_by_ds, "updates": need,
            "audit_by_dataset": audit_by_ds, "updates_by_dataset": updates_by_ds,
            "signatures_by_dataset": sig_by_ds, "sig_dates": sig_dates}


# ------------------------------------------------------------------------------------------------
# queries.csv and attributes.csv
# ------------------------------------------------------------------------------------------------
def query_messages(plan: M.Plan) -> list[QueryMessage]:
    out = []
    for t in plan.queries:
        r = t["row"]
        s = plan.subjects[r["_s"]]
        ev = r["EVENTOID"] or None
        evseq = r["EVENTSEQ"] if ev else None
        lvl = t["level"]
        form = r["FORMOID"] if lvl in ("FORM", "ITEM") else None
        fseq = r["FORMSEQ"] if form else None
        ig = r["IGOID"] if lvl == "ITEM" else None
        igseq = r["IGSEQ"] if ig else None
        item = M.ODM_ITEM_OID.get(t["item"], t["item"]) if lvl == "ITEM" else None
        for k, status, text, user, when in t["msgs"]:
            out.append(QueryMessage(t["id"], s.site, s.sid, ev, evseq, form, fseq, ig, igseq, item, lvl, k, status,
                                    text, user, local(when), s.tz))
    return out


def attribute_rows(plan: M.Plan, sig_dates: dict) -> list[LegacyAttribute]:
    out = []
    for a in plan.attributes:
        r = a["row"]
        s = plan.subjects[r["_s"]]
        if a["attr"] == "SDV":
            when = dt.datetime.combine(r["_rec"] + dt.timedelta(days=a["days"]), dt.time(10, 0))
            when = min(when, dt.datetime.combine(M.SOURCE_FREEZE - dt.timedelta(days=2), dt.time(10, 0)))
            user = D.CRA_MONITOR
        else:
            when = dt.datetime.combine(sig_dates[s.idx].date() + dt.timedelta(days=a["days"]), dt.time(11, 0))
            user = D.DM_REVIEWER
        when = when + dt.timedelta(minutes=a["minute"])
        ev = r["EVENTOID"] or None
        out.append(LegacyAttribute(s.site, s.sid, ev, r["EVENTSEQ"] if ev else None, r["FORMOID"], r["FORMSEQ"],
                                   None, None, None, "FORM", a["attr"], "Y", None, user, local(when)))
    out.sort(key=attribute_sort_key)
    return out


# ------------------------------------------------------------------------------------------------
# package.json
# ------------------------------------------------------------------------------------------------
def package_datasets(plan: M.Plan) -> list[dict]:
    out = []
    for ds in M.CRF_DATASETS:
        cols = [{"xpt": n, "item_oid": None, "label": l, "role": "structural"} for n, l, _ in M.STRUCT]
        for n, l in M.ITEMS[ds]:
            cols.append({"xpt": n, "item_oid": M.ODM_ITEM_OID.get(n, n), "label": l,
                         "role": "unit" if n in M.UNIT_COLUMNS else "item"})
        out.append({"name": ds, "file": f"{ds}.xpt", "kind": "crf", "rows": len(plan.rows[ds]), "in_odm": True,
                    "columns": cols})
    out.insert(3, {"name": "LB", "file": "LB.xpt", "kind": "lab_transfer", "rows": M.ROWS["LB"], "in_odm": False,
                   "columns": [{"xpt": n, "item_oid": None, "label": l, "role": "lab"} for n, l, _ in M.LB_COLUMNS]})
    return out


def write_package(src: Path, plan: M.Plan) -> None:
    write_package_json(src / "package.json", D.STUDY, "XP301-LEGACY-EDC", package_datasets(plan))
