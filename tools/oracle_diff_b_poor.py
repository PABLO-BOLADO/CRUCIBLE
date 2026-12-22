"""Diagnostic: where does the vault of a B_poor run differ from the oracle's?

The oracle (read-only over testdata) loads B_poor into a copy of V_vault with
its own three loads; this compares that vault with the vault of a CRUCIBLE run.

The provenance columns and `load_no` are **not** compared: CRUCIBLE writes
`legacy:<study>` and the oracle writes its own source system, and the oracle
splits the load in three. What is compared is the clinical content: the
structural key and the values.

Usage: python oracle_diff_b_poor.py <our vault.db>
"""

import collections
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "testdata" / "gen"))
sys.path.insert(0, str(ROOT / "testdata" / "vaultsim"))

our_db = Path(sys.argv[1])
print("our db:", our_db, our_db.exists())

base = Path(tempfile.mkdtemp(prefix="oracle-diff-bpoor-"))
vault = base / "vault.db"
shutil.copy(ROOT / "testdata" / "V_vault" / "vault.db", vault)

from crucible_testdata.sets.b_poor import run_oracle  # noqa: E402

summary = run_oracle(vault, resident=False)
print("oracle:", {k: summary[k] for k in ("loads", "casebooks_written", "casebooks_after", "final_casebook_version")})

KEY = ["site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
       "item_group", "item_group_seq", "item"]
TABLES = {
    "subject": ["site", "subject"],
    "event": ["site", "subject", "event_group", "event_group_seq", "event"],
    "form": ["site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq"],
    "item_group": ["site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                   "item_group", "item_group_seq"],
    "item": KEY + ["value", "unit"],
    "attribute": ["object_key", "attribute"],
    "query": ["query_id", "msg_seq"],
}


def rows_of(db: Path, table: str, columns):
    con = sqlite3.connect(db)
    try:
        cols = [r[1] for r in con.execute(f"PRAGMA table_info({table})")]
        if not cols:
            return []
        wanted = [c for c in columns if c in cols]
        order = ", ".join(f'"{c}"' for c in wanted)
        terms = ", ".join(str(i + 1) for i in range(len(wanted)))
        return [tuple(r) for r in con.execute(f"SELECT {order} FROM {table} ORDER BY {terms}")]
    finally:
        con.close()


for table, columns in TABLES.items():
    o = rows_of(vault, table, columns)
    m = rows_of(our_db, table, columns)
    if o == m:
        print(f"=== {table}: identical on {columns} ({len(o)} rows)")
        continue
    co, cm = collections.Counter(o), collections.Counter(m)
    only_o = co - cm
    only_m = cm - co
    print(f"\n=== {table}: oracle {len(o)} rows, ours {len(m)} rows; "
          f"only oracle {sum(only_o.values())}, only ours {sum(only_m.values())}")
    print("    columns:", columns)
    for row, n in list(only_o.most_common(8)):
        print(f"    oracle only x{n}: {str(row)[:300]}")
    for row, n in list(only_m.most_common(8)):
        print(f"    ours   only x{n}: {str(row)[:300]}")
