"""``vaultsim report``: the load report sheets as CSV with the public sheet names (S12).

Counts are full; **listings are capped at 10,000 rows** (S12). The vendor's sheet columns are not
public; the columns here are CRUCIBLE's own.
"""

from __future__ import annotations

import json
from pathlib import Path

from . import db as vdb

LISTING_CAP = 10_000
SHEETS = ("Completion_Times", "Task_Type_Status_Count", "Attributes", "Failed_Skipped", "Orphaned",
          "Failed-Parent", "Repaired_Objects", "Error Stats")


def _write(path: Path, header, rows) -> None:
    import csv
    import io

    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(header)
    for r in rows:
        w.writerow(["" if v is None else v for v in r])
    path.write_bytes(buf.getvalue().encode("utf-8"))


def write_report(db_path: Path, load_no: int, out_dir: Path, cap: int = LISTING_CAP) -> dict:
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    con = vdb.connect(db_path)
    try:
        row = con.execute("SELECT counts, started, finished FROM load_log WHERE load_no = ?", (load_no,)).fetchone()
        if row is None:
            raise SystemExit(f"no load {load_no} in {db_path}")
        summary = json.loads(row["counts"])
        _write(out_dir / "Completion_Times.csv", ["task", "start", "end", "status"],
               [tuple(t) for t in summary["completion_times"]])
        tts = summary["task_type_status"]
        _write(out_dir / "Task_Type_Status_Count.csv", ["task_type", "status", "count"],
               [(t, s, n) for t, by in tts.items() for s, n in by.items()])
        attrs = con.execute("SELECT attribute, COUNT(*) FROM attribute WHERE load_no = ? GROUP BY attribute "
                            "ORDER BY attribute", (load_no,)).fetchall()
        _write(out_dir / "Attributes.csv", ["attribute", "count"], [tuple(a) for a in attrs])
        totals = {}
        for sheet in ("Failed_Skipped", "Orphaned", "Failed-Parent"):
            rows = con.execute("SELECT seq, object_level, object_key, reason, detail FROM load_report WHERE "
                               "load_no = ? AND sheet = ? ORDER BY seq", (load_no, sheet)).fetchall()
            totals[sheet] = len(rows)
            _write(out_dir / f"{sheet}.csv", ["row", "level", "object_key", "reason", "detail"],
                   [tuple(r) for r in rows[:cap]])
        _write(out_dir / "Repaired_Objects.csv", ["row", "level", "object_key", "repair"], [])
        stats = con.execute("SELECT sheet, reason, COUNT(*) FROM load_report WHERE load_no = ? GROUP BY sheet, reason "
                            "ORDER BY sheet, reason", (load_no,)).fetchall()
        _write(out_dir / "Error Stats.csv", ["sheet", "reason", "count"], [tuple(s) for s in stats])
        return {"listing_totals": totals, "cap": cap,
                "truncated": {k: v > cap for k, v in totals.items()}}
    finally:
        con.close()
