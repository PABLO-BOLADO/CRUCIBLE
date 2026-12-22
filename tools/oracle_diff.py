"""Diagnostic: where does the loaded vault of a run differ from the oracle's?

Runs the testdata oracle (read-only over testdata) into a temp directory,
snapshots the vault it loads and compares it with the vault of a CRUCIBLE run,
casebook by casebook and table by table. Prints, for every table, how many
rows differ and a few samples of each side.

Usage: python oracle_diff.py <run scratch root> <set>
"""

import collections
import json
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "testdata" / "gen"))
sys.path.insert(0, str(ROOT / "testdata" / "vaultsim"))

from vaultsim.snapshot import snapshot  # noqa: E402

run_root = Path(sys.argv[1])
set_name = sys.argv[2] if len(sys.argv) > 2 else "A_control"
project = f"prj_{set_name.lower().replace('_', '-')}"
our_snapshot_path = run_root / "projects" / project / "runs" / "run_1" / "readback" / "snapshot_after.json"
our_db = run_root / "target" / "vault.db"
print("our snapshot:", our_snapshot_path, our_snapshot_path.exists())
print("our db:", our_db, our_db.exists())

base = Path(tempfile.mkdtemp(prefix="oracle-diff-"))
work = base / "work"
vault = base / "vault.db"
shutil.copy(ROOT / "testdata" / "V_vault" / "vault.db", vault)

if set_name == "A_control":
    from crucible_testdata.sets.a_control import oracle_entry

    oracle_entry(work, vault_db=vault)
else:
    raise SystemExit(f"no oracle entry for {set_name}")

# The oracle loads into `work/vault.db`, a copy of the vault it was given.
loaded = work / "vault.db"
oracle_snap = snapshot(loaded)
ours = json.loads(our_snapshot_path.read_text(encoding="utf-8"))
print("oracle root:", oracle_snap["root"])
print("ours   root:", ours["root"])
if oracle_snap["root"] == ours["root"]:
    print("IDENTICAL")
    raise SystemExit(0)

oh, ah = oracle_snap["hashes"], ours["hashes"]
print("casebooks oracle/ours:", len(oh), len(ah))
print("only oracle:", sorted(set(oh) - set(ah))[:10])
print("only ours:", sorted(set(ah) - set(oh))[:10])
changed = sorted(k for k in set(oh) & set(ah) if oh[k] != ah[k])
print("changed casebooks:", len(changed))

TABLES = ("subject", "event_group", "event", "form", "item_group", "item", "attribute", "query")


def rows_of(db: Path, table: str):
    con = sqlite3.connect(db)
    try:
        cols = [r[1] for r in con.execute(f"PRAGMA table_info({table})")]
        if "site" not in cols or "subject" not in cols:
            return cols, []
        order = ", ".join(f'"{c}"' for c in cols)
        terms = ", ".join(str(i + 1) for i in range(len(cols)))
        return cols, [tuple(r) for r in con.execute(f"SELECT {order} FROM {table} ORDER BY {terms}")]
    finally:
        con.close()


for table in TABLES:
    cols, o = rows_of(loaded, table)
    _, m = rows_of(our_db, table)
    if o == m:
        continue
    co, cm = collections.Counter(o), collections.Counter(m)
    only_o = co - cm
    only_m = cm - co
    print(f"\n=== {table}: oracle {len(o)} rows, ours {len(m)} rows; "
          f"only oracle {sum(only_o.values())}, only ours {sum(only_m.values())}")
    print("    columns:", cols)
    for row, n in list(only_o.most_common(6)):
        print(f"    oracle only x{n}: {str(row)[:260]}")
    for row, n in list(only_m.most_common(6)):
        print(f"    ours   only x{n}: {str(row)[:260]}")
    if only_o and only_m:
        sample_o = next(iter(only_o))
        sample_m = next(iter(only_m))
        differing = [c for c, a, b in zip(cols, sample_o, sample_m) if a != b]
        print("    first pair differs in:", differing)
