"""Execute the validation listings against a review SQLite database.

Each ``.sql`` file in the listings directory must start with a fixed comment
header::

    -- id: S01
    -- title: ...
    -- purpose: ...
    -- severity: ERROR|WARNING|INFO
    -- expect: empty|rows

and contain exactly one SELECT statement (SQLite standard SQL).

The runner executes listings in ``id`` order, writes ``<id>.csv`` (UTF-8,
header row) for each one, and writes ``SUMMARY.md`` and ``summary.json``.

Status rules
------------
* ``expect: empty`` -> any row is a finding: ``PASS`` if 0 rows, ``FINDING``
  otherwise.
* ``expect: rows``  -> the listing is an inventory/report expected to return
  rows: ``INFO`` if more than 0 rows, ``FINDING`` if it unexpectedly returns
  none.

Exit code
---------
0 when no ``expect: empty`` listing returned rows at or above the failure
threshold, 1 otherwise.  The default threshold is ``ERROR`` (the only failing
severity is ERROR); ``--fail-on WARNING`` also fails on WARNING findings, and
``--fail-on INFO`` also fails on INFO findings.  ``--fail-on NONE`` disables
the failing exit code.

Usage:
  python run_listings.py --db <review.db> --sql <dir> --out <dir> [--fail-on WARNING]
"""

from __future__ import annotations

import argparse
import csv
import json
import re
import sqlite3
import sys
from pathlib import Path
from typing import Any

REQUIRED_HEADERS = ("id", "title", "purpose", "severity", "expect")
SEVERITIES = ("ERROR", "WARNING", "INFO")
EXPECTS = ("empty", "rows")
SEVERITY_RANK = {"INFO": 1, "WARNING": 2, "ERROR": 3, "NONE": 0}
HEADER_RE = re.compile(r"^--\s*(id|title|purpose|severity|expect)\s*:\s*(.*?)\s*$")


class ListingError(ValueError):
    """Invalid listing file or SQL."""


def parse_listing(path: Path) -> dict[str, Any]:
    text = path.read_text(encoding="utf-8")
    headers: dict[str, str] = {}
    lines = text.splitlines()
    body_start = 0
    for idx, line in enumerate(lines):
        stripped = line.strip()
        if not stripped:
            body_start = idx + 1
            continue
        if not stripped.startswith("--"):
            body_start = idx
            break
        match = HEADER_RE.match(stripped)
        if match:
            key, value = match.group(1), match.group(2)
            if key in headers:
                raise ListingError(f"{path}: duplicate header '{key}'")
            headers[key] = value
        body_start = idx + 1
    else:
        body_start = len(lines)

    missing = [h for h in REQUIRED_HEADERS if not headers.get(h)]
    if missing:
        raise ListingError(f"{path}: missing header(s): {', '.join(missing)}")
    if headers["severity"] not in SEVERITIES:
        raise ListingError(
            f"{path}: severity must be one of {SEVERITIES}, got {headers['severity']!r}"
        )
    if headers["expect"] not in EXPECTS:
        raise ListingError(
            f"{path}: expect must be one of {EXPECTS}, got {headers['expect']!r}"
        )
    body = "\n".join(lines[body_start:]).strip()
    if body.endswith(";"):
        body = body[:-1].rstrip()
    if not body:
        raise ListingError(f"{path}: empty SQL body")
    if not re.match(r"^(SELECT|WITH)\b", body, re.IGNORECASE):
        raise ListingError(f"{path}: SQL must be a single SELECT statement")
    # Guard against accidental multiple statements (outside string literals).
    no_strings = re.sub(r"'(?:''|[^'])*'", "''", body)
    if ";" in no_strings:
        raise ListingError(f"{path}: more than one SQL statement (semicolon inside query)")
    return {
        "id": headers["id"],
        "title": headers["title"],
        "purpose": headers["purpose"],
        "severity": headers["severity"],
        "expect": headers["expect"],
        "sql": body,
        "path": path,
    }


def discover_listings(sql_dir: Path) -> list[dict[str, Any]]:
    listings = [parse_listing(p) for p in sorted(sql_dir.glob("*.sql"))]
    seen: set[str] = set()
    for item in listings:
        if item["id"] in seen:
            raise ListingError(f"duplicate listing id {item['id']!r}")
        seen.add(item["id"])
    listings.sort(key=lambda x: x["id"])
    return listings


def run_listings(
    db_path: str | Path,
    sql_dir: str | Path,
    out_dir: str | Path,
    fail_on: str = "ERROR",
) -> dict[str, Any]:
    fail_on = fail_on.upper()
    if fail_on not in SEVERITY_RANK:
        raise ValueError(f"fail_on must be one of {sorted(SEVERITY_RANK)}")
    db_path = Path(db_path)
    sql_dir = Path(sql_dir)
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    listings = discover_listings(sql_dir)
    conn = sqlite3.connect(f"file:{db_path.resolve().as_posix()}?mode=ro", uri=True)
    results: list[dict[str, Any]] = []
    try:
        for item in listings:
            try:
                cursor = conn.execute(item["sql"])
                columns = [d[0] for d in (cursor.description or [])]
                rows = cursor.fetchall()
            except sqlite3.Error as exc:
                raise ListingError(f"{item['path']}: SQL error: {exc}") from exc
            csv_path = out_dir / f"{item['id']}.csv"
            with csv_path.open("w", encoding="utf-8", newline="") as fh:
                writer = csv.writer(fh, lineterminator="\n")
                writer.writerow(columns)
                for row in rows:
                    writer.writerow(["" if v is None else v for v in row])

            row_count = len(rows)
            if item["expect"] == "empty":
                status = "PASS" if row_count == 0 else "FINDING"
            else:
                status = "INFO" if row_count > 0 else "FINDING"
            results.append({
                "id": item["id"],
                "title": item["title"],
                "purpose": item["purpose"],
                "severity": item["severity"],
                "expect": item["expect"],
                "rows": row_count,
                "status": status,
                "csv": csv_path.name,
            })
    finally:
        conn.close()

    threshold = SEVERITY_RANK[fail_on]
    failing = [
        r for r in results
        if r["expect"] == "empty"
        and r["rows"] > 0
        and SEVERITY_RANK[r["severity"]] >= threshold
    ]
    exit_code = 1 if failing else 0
    counts = {"total": len(results), "PASS": 0, "FINDING": 0, "INFO": 0}
    for r in results:
        counts[r["status"]] += 1

    summary = {
        "schema": "crucible.listings-summary.v1",
        "fail_on": fail_on,
        "exit_code": exit_code,
        "counts": counts,
        "listings": results,
    }
    summary_json = json.dumps(summary, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    (out_dir / "summary.json").write_text(summary_json, encoding="utf-8")

    md_lines = [
        "# Validation listings summary",
        "",
        "| id | title | severity | expect | rows | status |",
        "| --- | --- | --- | --- | ---: | --- |",
    ]
    for r in results:
        title = r["title"].replace("|", "\\|")
        md_lines.append(
            f"| {r['id']} | {title} | {r['severity']} | {r['expect']} | {r['rows']} | {r['status']} |"
        )
    md_lines.append("")
    (out_dir / "SUMMARY.md").write_text("\n".join(md_lines), encoding="utf-8")
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run validation listings")
    parser.add_argument("--db", required=True, type=Path, help="review SQLite database")
    parser.add_argument("--sql", required=True, type=Path, help="directory with .sql listings")
    parser.add_argument("--out", required=True, type=Path, help="output directory")
    parser.add_argument(
        "--fail-on",
        default="ERROR",
        choices=("ERROR", "WARNING", "INFO", "NONE"),
        help="lowest severity that makes the process exit 1 (default: ERROR)",
    )
    args = parser.parse_args(argv)
    try:
        summary = run_listings(args.db, args.sql, args.out, args.fail_on)
    except (ListingError, ValueError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    print(
        f"listings: {summary['counts']['total']} "
        f"pass={summary['counts']['PASS']} finding={summary['counts']['FINDING']} "
        f"info={summary['counts']['INFO']} exit={summary['exit_code']}"
    )
    return summary["exit_code"]


if __name__ == "__main__":
    raise SystemExit(main())
