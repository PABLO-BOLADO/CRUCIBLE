import csv
import sqlite3
import sys
from pathlib import Path

run = Path(sys.argv[1])
con = sqlite3.connect(run / "rehearsal" / "vault.db")
print("query failures:")
for row in con.execute(
    "SELECT sheet, object_level, object_key, reason, detail FROM load_report WHERE object_level = 'query'"
):
    print("  ", row)
print("queries by origin:", con.execute("SELECT origin, COUNT(*) FROM query GROUP BY origin").fetchall())

rows = list(csv.DictReader(open(run / "package" / "test" / "data" / "queries.csv", encoding="utf-8")))
threads = {}
for row in rows:
    threads.setdefault(row["query_id"], []).append(row)
print("threads in package:", len(threads))
print("ids longer than 50:", [i for i in threads if len(i) > 50])
print("shortened ids:", [i for i in threads if i.startswith("QH-")])
