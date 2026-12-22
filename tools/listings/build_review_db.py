"""Build the SQLite review database used by the validation listings.

The review database puts, side by side, one read-only snapshot of:

* the legacy source package (one ``src_<DATASET>`` table per XPT file, plus
  ``src_queries``, ``src_attributes``, ``src_columns`` and
  ``src_encoding_issues``);
* the destination database (every application table of ``vault.db`` copied as
  ``dst_<table>``; the engine-internal ``meta`` table is deliberately skipped);
* the close act and run artefacts (``act_final_row_status``,
  ``act_row_outcomes``, ``run_decisions``, ``loss_register``).

The output is deterministic: given the same inputs, tables are created and
rows inserted in a fixed order and no timestamp or random value is stored.

Usage:
  python build_review_db.py --source <package dir> --run-root <run dir> ^
      --project <project id> --out <review.db>

``--run-root`` may point to the host workspace root (the directory holding
``target/vault.db`` and ``projects/<project>/...``), to the project directory,
or to a specific ``run_*`` directory; the layout is discovered relative to it.
"""

from __future__ import annotations

import argparse
import csv
import json
import re
import sqlite3
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any, Iterable

from xpt import read_xpt

REVIEW_SCHEMA = "crucible.review-db.v1"


def quote_ident(name: str) -> str:
    return '"' + name.replace('"', '""') + '"'


def canonical_json(value: Any) -> str:
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def find_layout(run_root: Path, project: str) -> tuple[Path, Path, str]:
    """Locate (vault.db, project dir, run id) from the supplied --run-root."""
    rr = run_root.resolve()
    parents = [rr, *rr.parents]

    # Case 1: run_root is the workspace root holding target/ and projects/.
    for base in parents:
        vault = base / "target" / "vault.db"
        proj_dir = base / "projects" / project
        if vault.is_file() and (proj_dir / "close_act.json").is_file():
            return vault, proj_dir, _pick_run_id(proj_dir)

    # Case 2: run_root is the project directory or a run directory inside it.
    for p in parents:
        if (p / "close_act.json").is_file() and (p / "runs").is_dir():
            proj_dir = p
            for base in [p, *p.parents]:
                vault = base / "target" / "vault.db"
                if vault.is_file():
                    return vault, proj_dir, _pick_run_id(proj_dir)
            # fall back: a vault.db inside the project directory
            for candidate in (p / "vault.db", p / "target" / "vault.db"):
                if candidate.is_file():
                    return candidate, proj_dir, _pick_run_id(proj_dir)

    raise FileNotFoundError(
        f"cannot locate target/vault.db and projects/{project}/close_act.json "
        f"from --run-root {run_root}"
    )


def _pick_run_id(project_dir: Path) -> str:
    close_act_path = project_dir / "close_act.json"
    if close_act_path.is_file():
        close_act = json.loads(close_act_path.read_text(encoding="utf-8"))
        runs = close_act.get("runs") or []
        for run in reversed(runs):
            if isinstance(run, dict) and run.get("run_id"):
                candidate = project_dir / "runs" / run["run_id"]
                if (candidate / "decisions.json").is_file():
                    return run["run_id"]
    runs_dir = project_dir / "runs"
    if runs_dir.is_dir():
        candidates = sorted(
            p.name for p in runs_dir.iterdir()
            if p.is_dir() and (p / "decisions.json").is_file()
        )
        if candidates:
            return candidates[-1]
    raise FileNotFoundError(f"no run with decisions.json under {runs_dir}")


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def create_source_tables(conn: sqlite3.Connection, source: Path) -> int:
    pkg = load_json(source / "package.json")
    dataset_rows = 0
    for ds in pkg["datasets"]:
        name = ds["name"]
        file_name = ds.get("file", f"{name}.xpt")
        table = read_xpt(source / file_name)
        expected_rows = ds.get("rows")
        if expected_rows is not None and len(table.rows) != int(expected_rows):
            raise ValueError(
                f"{file_name}: XPT reader read {len(table.rows)} rows, "
                f"package.json declares {expected_rows}"
            )
        table_name = f"src_{name}"
        col_defs = [f"{quote_ident(c.name)} TEXT" for c in table.columns]
        col_defs.append('"xpt_row" INTEGER PRIMARY KEY')
        conn.execute(f"CREATE TABLE {quote_ident(table_name)} ({', '.join(col_defs)})")
        placeholders = ", ".join("?" for _ in range(len(table.columns) + 1))
        conn.executemany(
            f"INSERT INTO {quote_ident(table_name)} VALUES ({placeholders})",
            (
                [*row, idx]
                for idx, row in enumerate(table.rows, start=1)
            ),
        )
        if table.invalid_utf8:
            conn.executemany(
                "INSERT INTO src_encoding_issues "
                "(dataset, xpt_row, column_name, raw_bytes_hex, latin1_value) "
                "VALUES (?, ?, ?, ?, ?)",
                [
                    (name, row_no, col_name, raw_hex, latin_value)
                    for row_no, col_name, raw_hex, latin_value in table.invalid_utf8
                ],
            )
        dataset_rows += len(table.rows)

    # src_columns from package.json
    conn.execute(
        "CREATE TABLE src_columns ("
        "dataset TEXT NOT NULL, "
        '"column" TEXT NOT NULL, '
        "item_oid TEXT, "
        "label TEXT, "
        "role TEXT, "
        "PRIMARY KEY (dataset, \"column\"))"
    )
    rows = []
    for ds in pkg["datasets"]:
        for col in ds.get("columns", []):
            rows.append((
                ds["name"],
                col.get("xpt", col.get("name")),
                col.get("item_oid"),
                col.get("label"),
                col.get("role"),
            ))
    conn.executemany(
        "INSERT INTO src_columns (dataset, \"column\", item_oid, label, role) "
        "VALUES (?, ?, ?, ?, ?)",
        rows,
    )
    return dataset_rows


def create_odm_items(conn: sqlite3.Connection, source: Path, pkg: dict) -> int:
    """Parse the ODM clinical data into src_odm_items (one row per ItemData).

    ODM stores one ItemData element per transaction (Insert/Update) in document
    order; the last row per (record_id, item_oid) is the latest transaction.
    ``value_latin1`` holds the ODM value re-encoded the way the XPT reader
    represents valid UTF-8 character bytes (UTF-8 bytes decoded as latin-1),
    so SQL can compare it with ``src_<DATASET>`` columns without surprises.
    """
    odm_name = pkg.get("odm", "odm.xml")
    path = source / odm_name
    if not path.is_file():
        return 0
    datasets = {ds["name"] for ds in pkg.get("datasets", [])}
    conn.execute(
        "CREATE TABLE src_odm_items ("
        "seq INTEGER PRIMARY KEY, "
        "dataset TEXT, "
        "site TEXT, "
        "subject TEXT, "
        "event_oid TEXT, "
        "event_seq TEXT, "
        "form_oid TEXT, "
        "form_seq TEXT, "
        "item_group_oid TEXT, "
        "item_group_seq TEXT, "
        "item_oid TEXT, "
        "record_id TEXT, "
        "transaction_type TEXT, "
        "value TEXT, "
        "value_latin1 TEXT, "
        "audit_records INTEGER NOT NULL)"
    )

    def local(tag: str) -> str:
        return tag.rsplit("}", 1)[-1]

    def attr(elem: ET.Element, name: str):
        for key, val in elem.attrib.items():
            if key == name or key.rsplit("}", 1)[-1] == name:
                return val
        return None

    site = subject = event_oid = event_seq = None
    form_oid = form_seq = item_group_oid = item_group_seq = record_id = None
    current: dict | None = None
    rows: list[tuple] = []
    for event, elem in ET.iterparse(path, events=("start", "end")):
        tag = local(elem.tag)
        if event == "start":
            if tag == "SubjectData":
                subject = elem.get("SubjectKey")
                site = None
            elif tag == "SiteRef":
                loc = elem.get("LocationOID") or ""
                site = loc.split(".")[-1] if loc else None
            elif tag == "StudyEventData":
                event_oid = elem.get("StudyEventOID")
                event_seq = elem.get("StudyEventRepeatKey")
            elif tag == "FormData":
                form_oid = elem.get("FormOID")
                form_seq = elem.get("FormRepeatKey")
            elif tag == "ItemGroupData":
                item_group_oid = elem.get("ItemGroupOID")
                item_group_seq = elem.get("ItemGroupRepeatKey")
                record_id = attr(elem, "RecordID")
            elif tag == "ItemData":
                current = {
                    "item_oid": elem.get("ItemOID"),
                    "transaction_type": elem.get("TransactionType"),
                    "value": elem.get("Value") or "",
                    "audit_records": 0,
                }
            elif tag == "AuditRecord" and current is not None:
                current["audit_records"] += 1
        else:
            if tag == "ItemData" and current is not None:
                value = current["value"]
                value_latin1 = value.encode("utf-8").decode("latin-1")
                dataset = form_oid if form_oid in datasets else None
                rows.append((
                    dataset, site, subject, event_oid, event_seq,
                    form_oid, form_seq, item_group_oid, item_group_seq,
                    current["item_oid"], record_id, current["transaction_type"],
                    value, value_latin1, current["audit_records"],
                ))
                current = None
            elif tag in ("ItemGroupData", "FormData", "StudyEventData", "SubjectData"):
                elem.clear()

    conn.executemany(
        "INSERT INTO src_odm_items (seq, dataset, site, subject, event_oid, event_seq, "
        "form_oid, form_seq, item_group_oid, item_group_seq, item_oid, record_id, "
        "transaction_type, value, value_latin1, audit_records) "
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [(idx, *row) for idx, row in enumerate(rows, start=1)],
    )
    return len(rows)


def create_csv_table(conn: sqlite3.Connection, table_name: str, path: Path) -> None:
    with path.open("r", encoding="utf-8", newline="") as fh:
        reader = csv.reader(fh)
        try:
            header = next(reader)
        except StopIteration:
            raise ValueError(f"{path}: empty CSV (no header)") from None
        col_defs = [f"{quote_ident(h)} TEXT" for h in header]
        col_defs.append('"csv_row" INTEGER PRIMARY KEY')
        conn.execute(f"CREATE TABLE {quote_ident(table_name)} ({', '.join(col_defs)})")
        placeholders = ", ".join("?" for _ in range(len(header) + 1))
        batch = []
        for idx, row in enumerate(reader, start=1):
            if len(row) != len(header):
                raise ValueError(
                    f"{path}: row {idx} has {len(row)} fields, expected {len(header)}"
                )
            batch.append([*row, idx])
        conn.executemany(
            f"INSERT INTO {quote_ident(table_name)} VALUES ({placeholders})", batch
        )


def copy_destination_tables(conn: sqlite3.Connection, vault_db: Path) -> None:
    src = sqlite3.connect(f"file:{vault_db.as_posix()}?mode=ro", uri=True)
    try:
        tables = [
            (name, sql)
            for name, sql in src.execute(
                "SELECT name, sql FROM sqlite_master "
                "WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name != 'meta' "
                "ORDER BY name"
            )
            if sql
        ]
        for name, sql in tables:
            dst_name = f"dst_{name}"
            pattern = re.compile(
                r"^CREATE\s+TABLE\s+(?:\"" + re.escape(name) + r"\"|" + re.escape(name) + r")\s*",
                re.IGNORECASE,
            )
            new_sql, count = pattern.subn(f"CREATE TABLE {quote_ident(dst_name)} ", sql, count=1)
            if count != 1:
                raise ValueError(f"cannot rewrite CREATE TABLE for {name}")
            conn.execute(new_sql)
            cols = [row[1] for row in src.execute(f"PRAGMA table_info({quote_ident(name)})")]
            col_list = ", ".join(quote_ident(c) for c in cols)
            placeholders = ", ".join("?" for _ in cols)
            rows = src.execute(
                f"SELECT {col_list} FROM {quote_ident(name)} ORDER BY rowid"
            ).fetchall()
            conn.executemany(
                f"INSERT INTO {quote_ident(dst_name)} ({col_list}) VALUES ({placeholders})",
                rows,
            )
    finally:
        src.close()


def create_act_tables(conn: sqlite3.Connection, project_dir: Path) -> None:
    close_act = load_json(project_dir / "close_act.json")
    final_status = close_act.get("final_row_status", {})
    conn.execute(
        "CREATE TABLE act_final_row_status ("
        "mapping TEXT NOT NULL, "
        "source_dataset TEXT NOT NULL, "
        "target_dataset TEXT NOT NULL, "
        "status TEXT NOT NULL, "
        "rows INTEGER NOT NULL, "
        "PRIMARY KEY (mapping, status))"
    )
    all_statuses = sorted({
        status
        for statuses in final_status.values()
        for status in statuses.keys()
    })
    rows = []
    for mapping in sorted(final_status.keys()):
        statuses = final_status[mapping]
        src_ds, _, dst_ds = mapping.partition("->")
        for status in all_statuses:
            if status in statuses:
                rows.append((mapping, src_ds, dst_ds or src_ds, status, int(statuses[status])))
    conn.executemany(
        "INSERT INTO act_final_row_status (mapping, source_dataset, target_dataset, status, rows) "
        "VALUES (?, ?, ?, ?, ?)",
        rows,
    )

    conn.execute(
        "CREATE TABLE act_row_outcomes ("
        "outcome TEXT PRIMARY KEY, "
        "rows INTEGER NOT NULL)"
    )
    outcomes = close_act.get("row_outcomes", {})
    conn.executemany(
        "INSERT INTO act_row_outcomes (outcome, rows) VALUES (?, ?)",
        [(k, int(outcomes[k])) for k in sorted(outcomes.keys())],
    )


def create_loss_register(conn: sqlite3.Connection, project_dir: Path) -> None:
    path = project_dir / "archive" / "loss_register.json"
    data = load_json(path)
    entries = data.get("entries", [])
    conn.execute(
        "CREATE TABLE loss_register ("
        "entry INTEGER PRIMARY KEY, "
        "category TEXT, "
        "outcome TEXT, "
        "reason_code TEXT, "
        "count INTEGER, "
        "source_category TEXT, "
        "source_object TEXT, "
        "source_column TEXT, "
        "source_pair TEXT, "
        "source_outcome TEXT, "
        "target_json TEXT, "
        "decision_kind TEXT, "
        "decision_ref TEXT, "
        "content_digest TEXT, "
        "text TEXT, "
        "payload TEXT)"
    )
    rows = []
    for e in sorted(entries, key=lambda x: x.get("entry", 0)):
        source = e.get("source") or {}
        decision = e.get("decision") or {}
        target = e.get("target")
        rows.append((
            e.get("entry"),
            e.get("category"),
            e.get("outcome"),
            e.get("reason_code"),
            e.get("count"),
            source.get("category"),
            source.get("object"),
            source.get("column"),
            source.get("pair"),
            e.get("source_outcome"),
            canonical_json(target) if target is not None else None,
            decision.get("kind"),
            decision.get("ref"),
            e.get("content_digest"),
            e.get("text"),
            canonical_json(e),
        ))
    conn.executemany(
        "INSERT INTO loss_register (entry, category, outcome, reason_code, count, "
        "source_category, source_object, source_column, source_pair, source_outcome, "
        "target_json, decision_kind, decision_ref, content_digest, text, payload) "
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        rows,
    )
    return data.get("totals")


def _first(entry: dict, *keys: str) -> Any:
    for key in keys:
        value = entry.get(key)
        if value is not None:
            return value
    return None


def create_run_decisions(conn: sqlite3.Connection, project_dir: Path, run_id: str) -> None:
    path = project_dir / "runs" / run_id / "decisions.json"
    data = load_json(path)
    conn.execute(
        "CREATE TABLE run_decisions ("
        "run_id TEXT NOT NULL, "
        "section TEXT NOT NULL, "
        "seq INTEGER NOT NULL, "
        "decision_id TEXT, "
        "action TEXT, "
        "kind TEXT, "
        "dataset TEXT, "
        "column_name TEXT, "
        "xpt_row INTEGER, "
        "site TEXT, "
        "subject TEXT, "
        "event TEXT, "
        "reason_code TEXT, "
        "value TEXT, "
        "payload TEXT, "
        "PRIMARY KEY (run_id, section, seq))"
    )
    rows: list[tuple] = []
    seq_counter: dict[str, int] = {}

    def add(section: str, seq: int, decision_id=None, action=None, kind=None,
            dataset=None, column_name=None, xpt_row=None, site=None, subject=None,
            event=None, reason_code=None, value=None, payload=None) -> None:
        rows.append((
            run_id, section, seq,
            None if decision_id is None else str(decision_id),
            None if action is None else str(action),
            None if kind is None else str(kind),
            None if dataset is None else str(dataset),
            None if column_name is None else str(column_name),
            None if xpt_row is None else int(xpt_row),
            None if site is None else str(site),
            None if subject is None else str(subject),
            None if event is None else str(event),
            None if reason_code is None else str(reason_code),
            value,
            canonical_json(payload),
        ))

    for section in sorted(data.keys()):
        content = data[section]
        if isinstance(content, list):
            for idx, entry in enumerate(content, start=1):
                if not isinstance(entry, dict):
                    add(section, idx, value=canonical_json(entry), payload=entry)
                    continue
                cells = entry.get("cells") if isinstance(entry.get("cells"), list) else []
                first_cell = cells[0] if cells and isinstance(cells[0], dict) else {}
                scope = entry.get("scope") if isinstance(entry.get("scope"), dict) else {}
                dataset = _first(entry, "dataset") or scope.get("dataset") or first_cell.get("dataset")
                column = (
                    _first(entry, "column")
                    or scope.get("column")
                    or first_cell.get("column")
                )
                xpt_row = entry.get("xpt_row")
                if xpt_row is None:
                    xpt_row = first_cell.get("xpt_row")
                value_obj = entry.get("value")
                value_text = canonical_json(value_obj) if value_obj is not None else None
                if section == "did_not_occur":
                    add(section, idx, kind=entry.get("basis"), site=entry.get("site"),
                        subject=entry.get("subject"), event=entry.get("event"),
                        reason_code=entry.get("dno_reason"), payload=entry)
                elif section == "policies":
                    add(section, idx, decision_id=entry.get("id"), action=entry.get("rule"),
                        kind=entry.get("kind"), dataset=dataset, column_name=column,
                        site=scope.get("site"), payload=entry)
                elif section == "sponsor_decisions":
                    add(section, idx, decision_id=entry.get("id"),
                        action=entry.get("decision"), kind=entry.get("design_change"),
                        value=entry.get("rows_outcome"), payload=entry)
                elif section == "load_dependencies":
                    add(section, idx, decision_id=entry.get("id"), kind="load_dependency",
                        dataset=(entry.get("dependent") or {}).get("source"),
                        payload=entry)
                elif section == "row_decisions":
                    add(section, idx, decision_id=entry.get("record_id"),
                        action=entry.get("action"), dataset=dataset, column_name=column,
                        xpt_row=xpt_row, subject=entry.get("subject"),
                        reason_code=entry.get("reason_code"), value=value_text,
                        payload=entry)
                elif section == "column_decisions":
                    add(section, idx, decision_id=entry.get("design_change"),
                        action=entry.get("action"), kind=entry.get("source_outcome"),
                        dataset=dataset, column_name=column,
                        reason_code=entry.get("reason_code"), payload=entry)
                elif section == "amendments":
                    add(section, idx, decision_id=entry.get("id"),
                        action=entry.get("action"), kind=entry.get("pattern"),
                        dataset=dataset, column_name=column, xpt_row=xpt_row,
                        site=scope.get("site"), value=entry.get("profile_after"),
                        payload=entry)
                else:
                    add(section, idx, decision_id=_first(entry, "id", "record_id"),
                        action=entry.get("action"), kind=entry.get("kind"),
                        dataset=dataset, column_name=column, xpt_row=xpt_row,
                        site=entry.get("site"), subject=entry.get("subject"),
                        event=entry.get("event"),
                        reason_code=entry.get("reason_code"), value=value_text,
                        payload=entry)
        elif isinstance(content, dict):
            seq = 0
            for key in sorted(content.keys()):
                val = content[key]
                if isinstance(val, list):
                    for item in val:
                        seq += 1
                        add(section, seq, decision_id=key, action="not_mapped",
                            value=canonical_json(item), payload=content)
                else:
                    seq += 1
                    add(section, seq, decision_id=key, action="map",
                        value=canonical_json(val), payload=content)
        else:
            add(section, 1, value=canonical_json(content), payload=content)

    conn.executemany(
        "INSERT INTO run_decisions (run_id, section, seq, decision_id, action, kind, "
        "dataset, column_name, xpt_row, site, subject, event, reason_code, value, payload) "
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        rows,
    )


def build(source: Path, run_root: Path, project: str, out: Path) -> dict[str, Any]:
    source = source.resolve()
    out = out.resolve()
    out.parent.mkdir(parents=True, exist_ok=True)
    if out.exists():
        out.unlink()

    vault_db, project_dir, run_id = find_layout(run_root, project)
    pkg = load_json(source / "package.json")

    conn = sqlite3.connect(str(out))
    try:
        with conn:
            conn.execute(
                "CREATE TABLE src_encoding_issues ("
                "dataset TEXT NOT NULL, "
                "xpt_row INTEGER NOT NULL, "
                "column_name TEXT NOT NULL, "
                "raw_bytes_hex TEXT NOT NULL, "
                "latin1_value TEXT, "
                "PRIMARY KEY (dataset, xpt_row, column_name))"
            )
            source_rows = create_source_tables(conn, source)

            queries_file = source / pkg.get("queries", "queries.csv")
            attributes_file = source / pkg.get("attributes", "attributes.csv")
            create_csv_table(conn, "src_queries", queries_file)
            create_csv_table(conn, "src_attributes", attributes_file)
            odm_rows = create_odm_items(conn, source, pkg)

            copy_destination_tables(conn, vault_db)
            create_act_tables(conn, project_dir)
            loss_totals = create_loss_register(conn, project_dir)
            create_run_decisions(conn, project_dir, run_id)

            conn.execute(
                "CREATE TABLE review_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)"
            )
            meta = [
                ("schema", REVIEW_SCHEMA),
                ("project_id", project),
                ("run_id", run_id),
                ("source_profile", str(pkg.get("profile", ""))),
                ("study", str(pkg.get("study", ""))),
                ("source_dataset_rows", str(source_rows)),
                ("source_odm_items", str(odm_rows)),
            ]
            if loss_totals is not None:
                meta.append(("loss_register_totals", canonical_json(loss_totals)))
            conn.executemany(
                "INSERT INTO review_meta (key, value) VALUES (?, ?)", meta
            )
    finally:
        conn.close()

    return {
        "out": str(out),
        "project": project,
        "run_id": run_id,
        "vault_db": str(vault_db),
        "source_rows": source_rows,
    }


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build the SQLite review database")
    parser.add_argument("--source", required=True, type=Path, help="source package directory")
    parser.add_argument("--run-root", required=True, type=Path,
                        help="host workspace, project or run directory")
    parser.add_argument("--project", required=True, help="project id (e.g. prj_b-poor)")
    parser.add_argument("--out", required=True, type=Path, help="output SQLite file")
    args = parser.parse_args(argv)
    info = build(args.source, args.run_root, args.project, args.out)
    print(f"review db written: {info['out']} (project={info['project']} "
          f"run={info['run_id']} source_rows={info['source_rows']})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
