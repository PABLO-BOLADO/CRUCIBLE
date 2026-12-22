"""Study rules R01-R06 as closed functions with parameters (docs/25 §2.6).

CRUCIBLE never executes them; only vaultsim does, after a load with ``--rules on`` (rules are off
during the load and reactivated after it, S7). They act only on records written by that load;
data entered in the target (pre-existing casebooks) is not touched.

- Derivations write the target item with ``written_by = 'rule:<id>'``.
- Edit checks open a **system** query on the target item (origin ``system``, ``rule_id`` set).
"""

from __future__ import annotations

import datetime as dt
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation

from . import db as vdb
from .design import Design
from .keys import make_key
from .values import is_complete_date


def _date(v: str) -> dt.date:
    return dt.date.fromisoformat(v)


def _dec(v: str | None) -> Decimal | None:
    if v is None or v == "":
        return None
    try:
        return Decimal(v)
    except InvalidOperation:
        return None


def age_years(birth: dt.date, ref: dt.date) -> int:
    return ref.year - birth.year - ((ref.month, ref.day) < (birth.month, birth.day))


def bmi(weight_kg: Decimal, height_cm: Decimal, scale: int = 1, rounding: str = "HALF_UP") -> Decimal:
    if rounding != "HALF_UP":
        raise ValueError(f"unsupported rounding {rounding}")
    h = height_cm / Decimal(100)
    return (weight_kg / (h * h)).quantize(Decimal(1).scaleb(-scale), rounding=ROUND_HALF_UP)


class _Ctx:
    def __init__(self, con, design: Design, load_no: int | None, time: str, only_form_key: tuple | None = None):
        self.con = con
        self.design = design
        self.load_no = load_no
        self.time = time
        self.only_form_key = only_form_key
        self.effects: dict[str, int] = {}
        self.n_queries = con.execute("SELECT COUNT(*) FROM query WHERE origin = 'system'").fetchone()[0]

    def records(self, form: str, item_group: str):
        """Item-group records of ``form`` written by this load: [(igkey, {item: (value, unit)})].

        ``load_no=None`` selects rows written through the HTTP double (no load number)."""
        where = "form = ? AND item_group = ? AND load_no IS ?"
        args: list = [form, item_group, self.load_no]
        if self.only_form_key is not None:
            where += (" AND site = ? AND subject = ? AND event_group = ? AND event_group_seq = ? AND event = ? "
                      "AND form_seq = ?")
            args.extend(self.only_form_key[:5])
            args.append(self.only_form_key[6])
        igs = self.con.execute(
            "SELECT site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq "
            f"FROM item_group WHERE {where} ORDER BY site, subject, event_group, event_group_seq, event, form_seq, "
            "item_group_seq", args).fetchall()
        out = []
        for ig in igs:
            vals = {r[0]: (r[1], r[2]) for r in self.con.execute(
                "SELECT item, value, unit FROM item WHERE site=? AND subject=? AND event_group=? AND "
                "event_group_seq=? AND event=? AND form=? AND form_seq=? AND item_group=? AND item_group_seq=?",
                tuple(ig))}
            out.append((tuple(ig), vals))
        return out

    def subject_value(self, site: str, subject: str, form: str, item: str) -> str | None:
        r = self.con.execute(
            "SELECT value FROM item WHERE site=? AND subject=? AND form=? AND item=? ORDER BY event_group, "
            "event_group_seq, event, form_seq, item_group_seq LIMIT 1", (site, subject, form, item)).fetchone()
        return None if r is None else r[0]

    def derive(self, rule_id: str, igkey: tuple, item: str, new: str, old: str | None) -> None:
        if old == new:
            return
        ikey = (*igkey, item)
        if old is None:
            self.con.execute(
                "INSERT INTO item (site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
                "item_group_seq, item, value, unit, written_by, load_no) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, "
                "NULL, ?, ?)", (*ikey, new, f"rule:{rule_id}", self.load_no))
        else:
            self.con.execute(
                "UPDATE item SET value = ?, written_by = ? WHERE site=? AND subject=? AND event_group=? AND "
                "event_group_seq=? AND event=? AND form=? AND form_seq=? AND item_group=? AND item_group_seq=? "
                "AND item=?", (new, f"rule:{rule_id}", *ikey))
        vdb.audit(self.con, self.time, vdb.SYSTEM_USER, ikey, "rule_update", old, new, rule_id)
        self.effects[rule_id] = self.effects.get(rule_id, 0) + 1

    def query(self, rule: dict, igkey: tuple, item: str) -> None:
        self.n_queries += 1
        tag = f"L{self.load_no}" if self.load_no is not None else "API"
        qid = f"SYS-{tag}-{self.n_queries:05d}"
        ikey = (*igkey, item)
        self.con.execute(
            "INSERT INTO query (query_id, level, site, subject, event_group, event_group_seq, event, form, form_seq, "
            "item_group, item_group_seq, item, status, origin, rule_id, load_no) "
            "VALUES (?, 'item', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'open', 'system', ?, ?)",
            (qid, *ikey, rule["id"], self.load_no))
        self.con.execute(
            "INSERT INTO query_message (query_id, seq, status, text, time_local, user) VALUES (?, 1, 'open', ?, ?, ?)",
            (qid, rule.get("message") or rule["id"], vdb.local_time(self.con, igkey[0], self.time), vdb.SYSTEM_USER))
        vdb.audit(self.con, self.time, vdb.SYSTEM_USER, ikey, "system_query", None, qid, rule["id"])
        self.effects[rule["id"]] = self.effects.get(rule["id"], 0) + 1


def _v(vals: dict, item: str) -> str | None:
    t = vals.get(item)
    return None if t is None else t[0]


def run_rules(con, design: Design, load_no: int | None, time: str,
              only_form_key: tuple | None = None) -> dict:
    """Run every rule of the design on the records of ``load_no``. Returns effects per rule id.

    ``only_form_key`` restricts the run to one form instance (used by the HTTP double's
    ``submit form``, which runs the rules on the submitted form as the public API documents)."""
    ctx = _Ctx(con, design, load_no, time, only_form_key=only_form_key)
    for rule in design.rules:
        fn = rule["function"]
        tgt = rule["target"]
        p = rule["params"]
        for igkey, vals in ctx.records(tgt["form"], tgt["item_group"]):
            if fn == "age_years":
                b, r = _v(vals, p["from"]), _v(vals, p["to"])
                if is_complete_date(b) and is_complete_date(r):
                    ctx.derive(rule["id"], igkey, tgt["item"], str(age_years(_date(b), _date(r))),
                               _v(vals, tgt["item"]))
            elif fn == "bmi":
                w, h = vals.get(p["weight"]), vals.get(p["height"])
                if w and h and w[1] in (None, "KG") and h[1] in (None, "CM"):
                    wd, hd = _dec(w[0]), _dec(h[0])
                    if wd is not None and hd is not None and hd > 0:
                        ctx.derive(rule["id"], igkey, tgt["item"],
                                   str(bmi(wd, hd, int(p.get("scale", 1)), p.get("rounding", "HALF_UP"))),
                                   _v(vals, tgt["item"]))
            elif fn == "gt":
                a, b = _dec(_v(vals, p["left"])), _dec(_v(vals, p["right"]))
                if a is not None and b is not None and not a > b:
                    ctx.query(rule, igkey, tgt["item"])
            elif fn == "date_ge":
                a = _v(vals, p["left"])
                right = p["right"]
                if "." in right:
                    form, item = right.split(".", 1)
                    b = ctx.subject_value(igkey[0], igkey[1], form, item)
                else:
                    b = _v(vals, right)
                if is_complete_date(a) and is_complete_date(b) and _date(a) < _date(b):
                    ctx.query(rule, igkey, tgt["item"])
            elif fn == "range_by_unit":
                t = vals.get(p["item"])
                if t:
                    val = _dec(t[0])
                    unit = t[1] or design.unit_codelists.get(
                        design.form(tgt["form"]).item_group(tgt["item_group"]).item(p["item"]).unit_codelist,
                        {}).get("default")
                    rng = p["ranges"].get(unit) if unit else None
                    if val is not None and rng is not None and not (Decimal(rng[0]) <= val <= Decimal(rng[1])):
                        ctx.query(rule, igkey, tgt["item"])
            else:
                raise ValueError(f"rule {rule['id']}: unknown function {fn!r}")
    return dict(sorted(ctx.effects.items()))


__all__ = ["run_rules", "age_years", "bmi", "make_key"]
