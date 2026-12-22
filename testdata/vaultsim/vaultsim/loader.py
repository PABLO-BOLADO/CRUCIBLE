"""``vaultsim load-package``: load a ``sink_edc_migrator_package`` into a vault instance.

Documented behaviour only (docs/25 §2.9, docs/23 §2.3, §5.1; public items S7, S10, S11, S12, S13):

- **Partial hierarchies are dropped silently** and appear only in the ``Orphaned`` listing: a row
  whose site, event (from ``events.csv`` or already in the vault), or structural key part is
  missing, a form not scheduled in its event, a row of an event marked did-not-occur.
- **A value not valid for its item is rejected**: the form that holds it is listed in
  ``Failed_Skipped``; its item groups (children) are listed in ``Failed-Parent``. Nothing of a
  rejected form is stored.
- Provenance fields (Source System, Source ID, Source User, Source Type, Source System Created
  Date) are written as received (S13).
- Rules are off during the load and, with ``rules=True``, run once after it (S7).
- Migrated queries follow S10 (event or item level; first message Open; statuses 1/2/3; no two
  Answered in a row; text <= 500; id 1-50) and are attributed to the Migration User.
- Attributes ``ILB``, ``ILB_REASON``, ``DMR``, ``SDV``, ``FREEZE``, ``LOCK``, ``ESIG`` (S9);
  ``ESIG`` forces the forms below it to ``submitted``.
- At most 7 loads and 100 GB per study (S11): an 8th load is refused.

Behaviour that is **not** documented and is chosen here (listed in vaultsim/README.md):
an object that already exists in the vault is ``Failed_Skipped`` (``ALREADY_EXISTS``); a package
whose files do not match the template schema, are not UTF-8 or carry a BOM is refused as a whole
(exit code 2) and nothing is loaded.

Inject files (JSON) make the double misbehave on purpose::

    {"reject":        ["<form key>", ...],                         # rejected, listed
     "mutate":        [{"key": "<item key>", "value": "..."}, ...],  # stored value changed silently
     "drop_unlisted": ["<item-group key>", ...]}                     # lost, not listed anywhere
"""

from __future__ import annotations

import csv
import hashlib
import io
import json
from collections import OrderedDict
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

from . import db as vdb
from .design import Design
from .keys import make_key
from .template import (
    ATTRIBUTE_NAMES,
    ATTRIBUTES_COLUMNS,
    EVENTS_COLUMNS,
    QUERIES_COLUMNS,
    UNIT_SUFFIX,
    form_columns,
)
from .values import check_date, check_value

TASK_TYPES = ("Subject", "Event", "Form", "ItemGroup", "Item", "Query", "Attribute")
STATUSES = ("Success", "Failed", "Orphaned", "Failed-Parent")
SHEET_FAILED = "Failed_Skipped"
SHEET_ORPHANED = "Orphaned"
SHEET_FAILED_PARENT = "Failed-Parent"
QUERY_STATUS = {"1": "open", "2": "answered", "3": "closed"}
LEVELS_ATTR = ("subject", "event_group", "event", "form", "item_group", "item")


class PackageRejected(Exception):
    """The package as a whole is refused (exit code 2); nothing is loaded."""


@dataclass
class LoadResult:
    load_no: int
    package_hash: str
    counts: dict = field(default_factory=dict)
    listings: list = field(default_factory=list)  # (sheet, level, key, reason, detail)
    rule_effects: dict = field(default_factory=dict)
    completion_times: list = field(default_factory=list)

    def count(self, task: str, status: str, n: int = 1) -> None:
        self.counts.setdefault(task, {s: 0 for s in STATUSES})[status] += n

    def listing(self, sheet: str, level: str, key: str, reason: str, detail: str = "") -> None:
        self.listings.append((sheet, level, key, reason, detail))


def _parse_csv_bytes(name: str, raw: bytes, expected_header: list[str]) -> list[dict]:
    if raw.startswith(b"\xef\xbb\xbf"):
        raise PackageRejected(f"{name}: byte-order mark not allowed")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as e:
        raise PackageRejected(f"{name}: not UTF-8 ({e})") from None
    rdr = csv.reader(io.StringIO(text, newline=""))
    try:
        header = next(rdr)
    except StopIteration:
        raise PackageRejected(f"{name}: empty file") from None
    if header != expected_header:
        raise PackageRejected(f"{name}: header does not match the template schema "
                              f"(expected {expected_header}, got {header})")
    rows = []
    for i, r in enumerate(rdr, start=2):
        if len(r) != len(header):
            raise PackageRejected(f"{name} line {i}: {len(r)} fields, expected {len(header)}")
        rows.append(dict(zip(header, r)))
    return rows


def _read_csv(path: Path, expected_header: list[str]) -> list[dict]:
    return _parse_csv_bytes(path.name, path.read_bytes(), expected_header)


def package_hash_files(files: dict[str, bytes]) -> tuple[str, int]:
    h = hashlib.sha256()
    total = 0
    for name in sorted(files):
        if not (name.startswith("data/") and name.endswith(".csv")):
            continue
        b = files[name]
        total += len(b)
        h.update(f"data/{name[len('data/'):]}\n{hashlib.sha256(b).hexdigest()}\n".encode())
    return h.hexdigest(), total


def package_hash(pkg_dir: Path) -> tuple[str, int]:
    files = {f"data/{p.name}": p.read_bytes() for p in (Path(pkg_dir) / "data").glob("*.csv")}
    return package_hash_files(files)


def _seq(v: str) -> int | None:
    v = (v or "").strip()
    if not v.isdigit() or int(v) < 1:
        return None
    return int(v)


def _prov(row: dict) -> tuple:
    return tuple((row.get(c) or None) for c in vdb.PROVENANCE)


def _earliest_prov(rows: list[dict]) -> tuple:
    """Provenance of a subject or a form: the one of its earliest created row in the package (then the
    smallest ``source_id``; a row without either goes last), whatever the order of the rows (docs/25 §2.8)."""
    def order(row: dict):
        created, source_id = row.get("source_created") or None, row.get("source_id") or ""
        at = None
        if created:
            try:
                at = datetime.fromisoformat(created)
            except ValueError:
                pass
            else:
                at = (at if at.tzinfo else at.replace(tzinfo=timezone.utc)).astimezone(timezone.utc).isoformat()
        return at is None, at or "", not source_id, source_id, tuple(x or "" for x in _prov(row))

    return _prov(min(rows, key=order))


def _load_inject(inject) -> dict:
    if inject is None:
        return {"reject": set(), "mutate": {}, "drop_unlisted": set(), "sha256": None}
    if isinstance(inject, (str, Path)):
        raw = Path(inject).read_bytes()
        d = json.loads(raw.decode("utf-8"))
        sha = hashlib.sha256(raw).hexdigest()
    else:
        d = inject
        sha = hashlib.sha256(json.dumps(d, sort_keys=True).encode()).hexdigest()
    unknown = set(d) - {"reject", "mutate", "drop_unlisted", "description"}
    if unknown:
        raise PackageRejected(f"inject file: unknown key(s) {sorted(unknown)}")
    return {
        "reject": set(d.get("reject", [])),
        "mutate": {m["key"]: m for m in d.get("mutate", [])},
        "drop_unlisted": set(d.get("drop_unlisted", [])),
        "sha256": sha,
    }


class _Loader:
    def __init__(self, con, design: Design, load_no: int, res: LoadResult, inject: dict):
        self.con = con
        self.design = design
        self.load_no = load_no
        self.res = res
        self.inject = inject
        self.audit_rows: list = []
        self.audit_seq = con.execute("SELECT COALESCE(MAX(seq), 0) FROM vault_audit").fetchone()[0]
        self.time = vdb.meta_get(con, "clock")

    # --- helpers ---------------------------------------------------------------------
    def audit(self, parts, action, old=None, new=None, reason="migration", user=vdb.MIGRATION_USER):
        from .keys import level_of

        self.audit_seq += 1
        self.audit_rows.append((self.audit_seq, self.time, user, level_of(parts), make_key(*parts), action, old,
                                new, reason))

    def flush_audit(self):
        self.con.executemany("INSERT INTO vault_audit (seq, time, user, object_level, object_key, action, old, new, "
                             "reason) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", self.audit_rows)
        self.audit_rows = []

    def exists(self, table: str, parts: tuple) -> bool:
        cols = ["site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq", "item_group",
                "item_group_seq", "item"][:len(parts)]
        q = f"SELECT 1 FROM {table} WHERE " + " AND ".join(f"{c} = ?" for c in cols)
        return self.con.execute(q, parts).fetchone() is not None

    def event_state(self, parts5: tuple):
        return self.con.execute(
            "SELECT did_not_occur FROM event WHERE site=? AND subject=? AND event_group=? AND event_group_seq=? "
            "AND event=?", parts5).fetchone()

    # --- events ----------------------------------------------------------------------
    def load_events(self, rows: list[dict]) -> None:
        seen = set()
        by_subject: dict[tuple, list[dict]] = {}
        for r in rows:
            by_subject.setdefault((r["site"], r["subject"]), []).append(r)
        for r in rows:
            site, subj, eg, ev = r["site"], r["subject"], r["event_group"], r["event"]
            egseq = _seq(r["event_group_seq"])
            raw_key = make_key(site, subj, eg, r["event_group_seq"], ev)
            if not (site and subj and eg and ev and r["event_group_seq"]):
                self.res.count("Event", "Orphaned")
                self.res.listing(SHEET_ORPHANED, "event", raw_key, "KEY_INCOMPLETE")
                continue
            if self.con.execute("SELECT 1 FROM site WHERE site = ?", (site,)).fetchone() is None:
                self.res.count("Event", "Orphaned")
                self.res.listing(SHEET_ORPHANED, "event", raw_key, "SITE_NOT_FOUND")
                continue
            g = self.design.event_group(eg)
            e = g.event(ev) if g else None
            if e is None:
                self.res.count("Event", "Orphaned")
                self.res.listing(SHEET_ORPHANED, "event", raw_key, "EVENT_NOT_IN_DESIGN")
                continue
            if egseq is None or (not g.repeating and egseq != 1):
                self.res.count("Event", "Failed")
                self.res.listing(SHEET_FAILED, "event", raw_key, "SEQUENCE_INVALID")
                continue
            parts = (site, subj, eg, egseq, ev)
            if parts in seen:
                self.res.count("Event", "Failed")
                self.res.listing(SHEET_FAILED, "event", make_key(*parts), "DUPLICATE_IN_PACKAGE")
                continue
            seen.add(parts)
            if self.exists("event", parts):
                self.res.count("Event", "Failed")
                self.res.listing(SHEET_FAILED, "event", make_key(*parts), "ALREADY_EXISTS")
                continue
            dno = (r["did_not_occur"] or "false").strip().lower()
            date, reason = (r["event_date"] or None), (r["dno_reason"] or None)
            problem = None
            if dno not in ("true", "false"):
                problem = "DID_NOT_OCCUR_VALUE"
            elif dno == "true":
                if date is not None:
                    problem = "DATE_ON_DID_NOT_OCCUR"
                elif reason is not None and reason not in self.design.codelists.get("DNOREASON", []):
                    problem = "CODELIST_CODE_UNKNOWN"
            else:
                if reason is not None:
                    problem = "REASON_WITHOUT_DID_NOT_OCCUR"
                elif date is not None:
                    problem = check_date(date) if e.has_date else "EVENT_HAS_NO_DATE"
            if problem:
                self.res.count("Event", "Failed")
                self.res.listing(SHEET_FAILED, "event", make_key(*parts), problem)
                continue
            if not self.exists("subject", (site, subj)):
                self.con.execute(
                    "INSERT INTO subject (site, subject, status, source_system, source_id, source_user, source_type, "
                    "source_created, load_no) VALUES (?, ?, 'enrolled', ?, ?, ?, ?, ?, ?)",
                    (site, subj, *_earliest_prov(by_subject[(site, subj)]), self.load_no))
                self.audit((site, subj), "create")
                self.res.count("Subject", "Success")
            if not self.exists("event_group", (site, subj, eg, egseq)):
                self.con.execute("INSERT INTO event_group VALUES (?, ?, ?, ?, ?)", (site, subj, eg, egseq,
                                                                                   self.load_no))
            self.con.execute(
                "INSERT INTO event (site, subject, event_group, event_group_seq, event, event_date, did_not_occur, "
                "dno_reason, load_no) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (*parts, date, 1 if dno == "true" else 0, reason, self.load_no))
            self.audit(parts, "did_not_occur" if dno == "true" else "create", new=date or reason)
            self.res.count("Event", "Success")

    # --- form data -------------------------------------------------------------------
    def load_form_file(self, form_name: str, rows: list[dict]) -> None:
        form = self.design.form(form_name)
        instances: "OrderedDict[tuple, list]" = OrderedDict()
        for r in rows:
            keyvals = [r[c] for c in ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                      "form_seq", "item_group", "item_group_seq")]
            if any(not v for v in keyvals):
                self.res.count("ItemGroup", "Orphaned")
                self.res.listing(SHEET_ORPHANED, "item_group", make_key(*keyvals), "KEY_INCOMPLETE")
                continue
            instances.setdefault(tuple(keyvals[:7]), []).append(r)
        for fkey, frows in instances.items():
            self._load_form(form, fkey, frows)

    def _orphan_form(self, fkey_raw, frows, reason):
        self.res.count("Form", "Orphaned")
        self.res.count("ItemGroup", "Orphaned", len(frows))
        for r in frows:
            self.res.listing(SHEET_ORPHANED, "item_group",
                             make_key(*fkey_raw, r["item_group"], r["item_group_seq"]), reason)

    def _fail_form(self, fkey, frows, reason, detail=""):
        self.res.count("Form", "Failed")
        self.res.listing(SHEET_FAILED, "form", make_key(*fkey), reason, detail)
        self.res.count("ItemGroup", "Failed-Parent", len(frows))
        n_items = 0
        for r in frows:
            self.res.listing(SHEET_FAILED_PARENT, "item_group",
                             make_key(*fkey, r["item_group"], r["item_group_seq"]), "PARENT_FAILED")
            n_items += sum(1 for c, v in r.items() if v and c in self._item_cols)
        if n_items:
            self.res.count("Item", "Failed-Parent", n_items)

    def _load_form(self, form, fkey_raw, frows):
        site, subj, eg, egseq_raw, ev, fname, fseq_raw = fkey_raw
        self._item_cols = {it.name for ig in form.item_groups for it in ig.items if not it.derived_by}
        egseq = _seq(egseq_raw)
        if self.con.execute("SELECT 1 FROM site WHERE site = ?", (site,)).fetchone() is None:
            return self._orphan_form(fkey_raw, frows, "SITE_NOT_FOUND")
        if egseq is None:
            return self._orphan_form(fkey_raw, frows, "EVENT_NOT_FOUND")
        st = self.event_state((site, subj, eg, egseq, ev))
        if st is None:
            return self._orphan_form(fkey_raw, frows, "EVENT_NOT_FOUND")
        if st[0] == 1:
            return self._orphan_form(fkey_raw, frows, "EVENT_DID_NOT_OCCUR")
        g = self.design.event_group(eg)
        e = g.event(ev) if g else None
        if e is None or fname not in e.forms:
            return self._orphan_form(fkey_raw, frows, "FORM_NOT_IN_EVENT")
        fseq = _seq(fseq_raw)
        fkey = (site, subj, eg, egseq, ev, fname, fseq if fseq is not None else fseq_raw)
        if fname != form.name:
            return self._fail_form(fkey, frows, "FORM_FILE_MISMATCH")
        if fseq is None or (not form.repeating and fseq != 1):
            return self._fail_form(fkey, frows, "SEQUENCE_INVALID")
        form_exists = self.exists("form", fkey)
        if make_key(*fkey) in self.inject["reject"]:
            return self._fail_form(fkey, frows, "REJECTED")
        if form_exists:
            # the form is already in the vault: new item-group records (keys not yet present) are added to it;
            # an existing (form, item group, sequence) key is Failed_Skipped ALREADY_EXISTS (no upsert)
            keep = []
            for r in frows:
                igseq = _seq(r["item_group_seq"])
                if igseq is not None and self.exists("item_group", (*fkey, r["item_group"], igseq)):
                    self.res.count("ItemGroup", "Failed")
                    self.res.listing(SHEET_FAILED, "item_group", make_key(*fkey, r["item_group"], igseq),
                                     "ALREADY_EXISTS")
                else:
                    keep.append(r)
            if not keep:
                return None
            frows = keep
        problems = []
        seen_ig = set()
        for r in frows:
            ig = form.item_group(r["item_group"])
            igseq = _seq(r["item_group_seq"])
            if ig is None:
                problems.append(f"{r['item_group']}:ITEM_GROUP_NOT_IN_FORM")
                continue
            if igseq is None or (not ig.repeating and igseq != 1):
                problems.append(f"{ig.name}[{r['item_group_seq']}]:SEQUENCE_INVALID")
                continue
            if (ig.name, igseq) in seen_ig:
                problems.append(f"{ig.name}[{igseq}]:DUPLICATE_IN_PACKAGE")
            seen_ig.add((ig.name, igseq))
            for it in ig.items:
                if it.derived_by:
                    continue
                v = r.get(it.name, "")
                u = r.get(it.name + UNIT_SUFFIX, "") if it.type == "unit" else ""
                if not v:
                    if u:
                        problems.append(f"{ig.name}[{igseq}].{it.name}:UNIT_WITHOUT_VALUE")
                    continue
                reason = check_value(self.design, it, v, u or None)
                if reason:
                    problems.append(f"{ig.name}[{igseq}].{it.name}:{reason}")
        if problems:
            return self._fail_form(fkey, frows, "VALUE_INVALID", "; ".join(problems))

        if not form_exists:
            prov_form = _earliest_prov(frows)
            self.con.execute(
                "INSERT INTO form (site, subject, event_group, event_group_seq, event, form, form_seq, status, "
                "source_system, source_id, source_user, source_type, source_created, load_no) "
                "VALUES (?, ?, ?, ?, ?, ?, ?, 'in_progress', ?, ?, ?, ?, ?, ?)", (*fkey, *prov_form, self.load_no))
            self.audit(fkey, "create")
            self.res.count("Form", "Success")
        items = []
        for r in frows:
            ig = form.item_group(r["item_group"])
            igseq = _seq(r["item_group_seq"])
            igkey = (*fkey, ig.name, igseq)
            self.res.count("ItemGroup", "Success")
            n_vals = 0
            if make_key(*igkey) in self.inject["drop_unlisted"]:
                n_vals = sum(1 for it in ig.items if not it.derived_by and r.get(it.name))
                self.res.count("Item", "Success", n_vals)  # the loader believes it loaded them
                continue
            self.con.execute("INSERT INTO item_group VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", (*igkey, self.load_no))
            prov = _prov(r)
            for it in ig.items:
                if it.derived_by:
                    continue
                v = r.get(it.name, "")
                if not v:
                    continue
                u = None
                if it.type == "unit":
                    u = r.get(it.name + UNIT_SUFFIX) or self.design.unit_codelists[it.unit_codelist]["default"]
                ikey = (*igkey, it.name)
                m = self.inject["mutate"].get(make_key(*ikey))
                if m is not None:
                    v = m["value"]
                    u = m.get("unit", u)
                items.append((*ikey, v, u, "migration", *prov, self.load_no))
                self.audit(ikey, "insert", new=v)
                n_vals += 1
            self.res.count("Item", "Success", n_vals)
        self.con.executemany(
            "INSERT INTO item (site, subject, event_group, event_group_seq, event, form, form_seq, item_group, "
            "item_group_seq, item, value, unit, written_by, source_system, source_id, source_user, source_type, "
            "source_created, load_no) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", items)

    # --- queries ---------------------------------------------------------------------
    def load_queries(self, rows: list[dict]) -> None:
        threads: "OrderedDict[str, list]" = OrderedDict()
        for r in rows:
            threads.setdefault(r["query_id"], []).append(r)
        for qid, msgs in threads.items():
            first = msgs[0]
            level = (first["level"] or "").strip().lower()
            parts_raw = [first[c] for c in ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                            "form_seq", "item_group", "item_group_seq", "item")]
            problem = None
            if not 1 <= len(qid) <= 50:
                problem = "QUERY_ID_LENGTH"
            elif level not in ("event", "item"):
                problem = "QUERY_LEVEL_NOT_SUPPORTED"
            elif [m["msg_seq"] for m in msgs] != [str(i) for i in range(1, len(msgs) + 1)]:
                problem = "MESSAGE_SEQUENCE"
            elif any(m["status"] not in QUERY_STATUS for m in msgs):
                problem = "QUERY_STATUS_NOT_SUPPORTED"
            elif msgs[0]["status"] != "1":
                problem = "FIRST_MESSAGE_NOT_OPEN"
            elif any(a["status"] == "2" and b["status"] == "2" for a, b in zip(msgs, msgs[1:])):
                problem = "TWO_ANSWERED_IN_A_ROW"
            elif any(len(m["text"]) > 500 for m in msgs):
                problem = "MESSAGE_TOO_LONG"
            elif any(any(m[c] != first[c] for c in ("level", "site", "subject", "event_group", "event_group_seq",
                                                     "event", "form", "form_seq", "item_group", "item_group_seq",
                                                     "item")) for m in msgs):
                problem = "THREAD_KEY_CHANGES"
            elif self.con.execute("SELECT 1 FROM query WHERE query_id = ?", (qid,)).fetchone():
                problem = "ALREADY_EXISTS"
            width = 5 if level == "event" else 10
            key_parts = parts_raw[:width]
            if problem:
                self.res.count("Query", "Failed")
                self.res.listing(SHEET_FAILED, "query", qid, problem, make_key(*key_parts) if level else "")
                continue
            ok_target = False
            egs, fs, igs = _seq(parts_raw[3]), _seq(parts_raw[6]), _seq(parts_raw[8])
            if level == "event" and egs is not None:
                ok_target = self.exists("event", (*parts_raw[:3], egs, parts_raw[4]))
            elif level == "item" and None not in (egs, fs, igs):
                ig_parts = (*parts_raw[:3], egs, parts_raw[4], parts_raw[5], fs, parts_raw[7], igs)
                f = self.design.form(parts_raw[5])
                ig = f.item_group(parts_raw[7]) if f else None
                ok_target = self.exists("item_group", ig_parts) and ig is not None and ig.item(parts_raw[9]) is not None
            if not ok_target:
                self.res.count("Query", "Orphaned")
                self.res.listing(SHEET_ORPHANED, "query", qid, "TARGET_NOT_FOUND", make_key(*key_parts))
                continue
            vals = [parts_raw[0], parts_raw[1], parts_raw[2], egs, parts_raw[4]]
            vals += [parts_raw[5], fs, parts_raw[7], igs, parts_raw[9]] if level == "item" else [None] * 5
            self.con.execute(
                "INSERT INTO query (query_id, level, site, subject, event_group, event_group_seq, event, form, form_seq, "
                "item_group, item_group_seq, item, status, origin, rule_id, load_no) "
                "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'migrated', NULL, ?)",
                (qid, level, *vals, QUERY_STATUS[msgs[-1]["status"]], self.load_no))
            self.con.executemany(
                "INSERT INTO query_message (query_id, seq, status, text, time_local, user) VALUES (?, ?, ?, ?, ?, ?)",
                [(qid, int(m["msg_seq"]), QUERY_STATUS[m["status"]], m["text"], m["time_local"] or None,
                  vdb.MIGRATION_USER) for m in msgs])
            self.res.count("Query", "Success")

    # --- attributes ------------------------------------------------------------------
    def load_attributes(self, rows: list[dict]) -> None:
        widths = {"subject": 2, "event_group": 4, "event": 5, "form": 7, "item_group": 9, "item": 10}
        tables = {"subject": "subject", "event_group": "event_group", "event": "event", "form": "form",
                  "item_group": "item_group", "item": "item"}
        for r in rows:
            level = (r["level"] or "").strip().lower()
            attr = r["attribute"]
            if level not in widths or attr not in ATTRIBUTE_NAMES:
                self.res.count("Attribute", "Failed")
                self.res.listing(SHEET_FAILED, "attribute", f"{level}:{attr}", "ATTRIBUTE_NOT_SUPPORTED")
                continue
            raw = [r[c] for c in ("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                                  "item_group", "item_group_seq", "item")][:widths[level]]
            parts = []
            for name, v in zip(("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                                "item_group", "item_group_seq", "item"), raw):
                parts.append(_seq(v) if name.endswith("_seq") else v)
            lookup = tuple(parts)
            key = make_key(*[p if p is not None else "" for p in parts])
            if any(p in (None, "") for p in parts) or not self.exists(tables[level], lookup):
                self.res.count("Attribute", "Orphaned")
                self.res.listing(SHEET_ORPHANED, "attribute", key, "TARGET_NOT_FOUND", attr)
                continue
            full = parts + [None] * (10 - len(parts))
            self.con.execute(
                "INSERT INTO attribute (object_key, attribute, level, site, subject, event_group, event_group_seq, "
                "event, form, form_seq, item_group, item_group_seq, item, value, load_no) "
                "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) "
                "ON CONFLICT(object_key, attribute) DO UPDATE SET value = excluded.value, load_no = excluded.load_no",
                (key, attr, level, *full, r["value"] or None, self.load_no))
            self.audit(tuple(parts), f"attribute:{attr}", new=r["value"] or None)
            if attr == "ESIG":
                cols = ["site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq"]
                n = min(len(parts), 7)
                self.con.execute("UPDATE form SET status = 'submitted' WHERE " +
                                 " AND ".join(f"{c} = ?" for c in cols[:n]), parts[:n])
            self.res.count("Attribute", "Success")


def _has_column(con, table: str, col: str) -> bool:
    return any(r[1] == col for r in con.execute(f"PRAGMA table_info({table})"))


def load_package(db_path: Path, pkg_dir: Path, rules: bool = False, inject=None,
                 migration: str | None = None) -> LoadResult:
    """[legacy] Load a ``pkg_dir`` from disk into the vault at ``db_path`` (in place)."""
    pkg_dir = Path(pkg_dir)
    files: dict[str, bytes] = {}
    man_path = pkg_dir / "crucible_manifest.json"
    if man_path.exists():
        files["crucible_manifest.json"] = man_path.read_bytes()
    data = pkg_dir / "data"
    if not data.is_dir():
        raise PackageRejected("package has no data/ folder")
    for p in data.glob("*.csv"):
        files[f"data/{p.name}"] = p.read_bytes()
    return load_package_files(db_path, files, rules=rules, inject=inject, migration=migration)


def load_package_files(db_path: Path, files: dict[str, bytes], rules: bool = False, inject=None,
                       migration: str | None = None) -> LoadResult:
    """Load an in-memory package (``{relative name: bytes}``) into the vault at ``db_path``.

    The mapping carries ``data/<file>.csv`` entries and the optional ``crucible_manifest.json``.
    This is the backend of the stream mode (``vaultsim.stream.v1``, docs/20 §12): nothing is
    read from or written to disk by the loader. The S11 budget (7 loads / 100 GB) is per
    **study migration** (H-253, resident vault): the migration id is ``migration``, else
    ``crucible_manifest.json`` → ``migration_id``, else ``meta.migration`` (set by
    ``vaultsim set-migration``). With an id, loads are counted per id (column
    ``load_log.migration``, added on first use); without one, every load of the vault counts
    (one migration per vault)."""
    allowed: dict[str, bytes] = {}
    for name, raw in files.items():
        if name == "crucible_manifest.json":
            allowed[name] = bytes(raw)
            continue
        if name.startswith("data/"):
            rest = name[len("data/"):]
            if rest and "/" not in rest and "\\" not in rest and rest.endswith(".csv"):
                allowed[name] = bytes(raw)
                continue
        raise PackageRejected(f"{name}: unexpected file in package")
    con = vdb.connect(db_path)
    try:
        design = Design.from_json_text(vdb.design_json(con))
        man = None
        if "crucible_manifest.json" in allowed:
            try:
                man = json.loads(allowed["crucible_manifest.json"].decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError) as e:
                raise PackageRejected(f"crucible_manifest.json: not valid UTF-8 JSON ({e})") from None
            if not isinstance(man, dict):
                raise PackageRejected("crucible_manifest.json: not a JSON object")
            if man.get("study") not in (None, vdb.meta_get(con, "study"), design.study):
                raise PackageRejected(f"package is for study {man.get('study')!r}, vault holds "
                                      f"{vdb.meta_get(con, 'study')!r}")
        special = {"events.csv": EVENTS_COLUMNS, "queries.csv": QUERIES_COLUMNS,
                   "attributes.csv": ATTRIBUTES_COLUMNS}
        parsed: dict[str, list[dict]] = {}
        for full_name in sorted(allowed):
            if not full_name.startswith("data/"):
                continue
            name = full_name[len("data/"):]
            if name in special:
                parsed[name] = _parse_csv_bytes(name, allowed[full_name], special[name])
            else:
                fname = name[:-4]
                if design.form(fname) is None:
                    raise PackageRejected(f"{name}: no form {fname!r} in the design")
                parsed[name] = _parse_csv_bytes(name, allowed[full_name], form_columns(design, fname))
        phash, nbytes = package_hash_files(allowed)
        if migration is None and man is not None:
            migration = man.get("migration_id")
        if migration is None:
            migration = vdb.meta_get(con, "migration")
        n_all = con.execute("SELECT COUNT(*) FROM load_log").fetchone()[0]
        if migration is not None:
            if not _has_column(con, "load_log", "migration"):
                con.execute("ALTER TABLE load_log ADD COLUMN migration TEXT")
            n_loads, prior_bytes = con.execute("SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM load_log "
                                               "WHERE migration = ?", (migration,)).fetchone()
        else:
            n_loads = n_all
            prior_bytes = con.execute("SELECT COALESCE(SUM(bytes), 0) FROM load_log").fetchone()[0]
        if n_loads >= vdb.MAX_LOADS:
            raise PackageRejected(f"load limit reached: {vdb.MAX_LOADS} loads per study migration (S11)")
        if prior_bytes + nbytes > vdb.MAX_BYTES:
            raise PackageRejected("volume limit reached: 100 GB per study (S11)")
        inj = _load_inject(inject)
        load_no = n_all + 1
        res = LoadResult(load_no, phash)
        started = vdb.tick(con)
        ld = _Loader(con, design, load_no, res, inj)

        def step(name, fn=None):
            t0 = vdb.tick(con)
            ld.time = t0
            if fn:
                fn()
            res.completion_times.append((name, t0, vdb.tick(con) if fn else t0, "Complete" if fn else "Skipped"))

        step("Deactivate Rules", lambda: None)
        step("Load Events", lambda: ld.load_events(parsed.get("events.csv", [])))

        def forms():
            for f in design.forms:
                if f"{f.name}.csv" in parsed:
                    ld.load_form_file(f.name, parsed[f"{f.name}.csv"])
        step("Load Form Data", forms)
        step("Load Queries", lambda: ld.load_queries(parsed.get("queries.csv", [])))
        step("Load Attributes", lambda: ld.load_attributes(parsed.get("attributes.csv", [])))
        ld.flush_audit()
        if rules:
            from .rules import run_rules

            def _rules():
                res.rule_effects = run_rules(con, design, load_no, ld.time)
            step("Reactivate Rules", _rules)
        else:
            step("Reactivate Rules")
        finished = vdb.tick(con)
        for t in TASK_TYPES:
            res.counts.setdefault(t, {s: 0 for s in STATUSES})
        summary = {
            "task_type_status": {t: res.counts[t] for t in TASK_TYPES},
            "rule_effects": res.rule_effects,
            "completion_times": res.completion_times,
        }
        con.execute("INSERT INTO load_log (load_no, package_hash, started, finished, rules, inject_sha256, counts, "
                    "bytes) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    (load_no, phash, started, finished, "on" if rules else "off", inj["sha256"],
                     json.dumps(summary, sort_keys=True), nbytes))
        if migration is not None:
            con.execute("UPDATE load_log SET migration = ? WHERE load_no = ?", (migration, load_no))
        seqs: dict[str, int] = {}
        rows = []
        for sheet, level, key, reason, detail in res.listings:
            seqs[sheet] = seqs.get(sheet, 0) + 1
            rows.append((load_no, sheet, seqs[sheet], level, key, reason, detail))
        con.executemany("INSERT INTO load_report VALUES (?, ?, ?, ?, ?, ?, ?)", rows)
        con.commit()
        return res
    except Exception:
        con.rollback()
        raise
    finally:
        con.close()
