import json
import sys
from collections import Counter
from pathlib import Path

run = Path(sys.argv[1])
events = json.loads((run / "b" / "events.json").read_text(encoding="utf-8"))
held = {"001|XP301-001-9001", "001|XP301-001-9002"}
counts = Counter()
for (site, subject), instances in events["by_subject"]:
    for instance in instances:
        casebook = f"{site}|{subject}"
        counts[
            (
                instance["source"],
                instance["origin"],
                instance["did_not_occur"],
                instance["event_date"] is not None,
                casebook in held,
            )
        ] += 1
for key, n in sorted(counts.items(), key=lambda kv: str(kv[0])):
    print(f"source={key[0]:22} origin={key[1]:9} dno={str(key[2]):5} dated={str(key[3]):5} held={str(key[4]):5} -> {n}")
print("total", sum(counts.values()))
