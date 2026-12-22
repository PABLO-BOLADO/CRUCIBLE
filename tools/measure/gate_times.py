"""Time and memory of each gate of the runs kept in a data root.

The engine writes every event of a project into its audit chains
(``projects/<id>/audit/chains/*.jsonl``) with ``ts_unix_ms``, ``gate`` and the
run in ``subject.run``. A gate's work ends with the event it writes, so the
time between one event and the next is given to the gate of the later event;
events with no gate (decisions, design changes, acknowledgements) count as
``decisions``. The figures are wall-clock times of the run as the host drove
it, not CPU times.

With ``--memory`` (a CSV ``unix_ms,total_mb,...`` written by
``sample_memory.ps1``) each gate also gets the largest sample taken while it
ran.

Usage::

    python tools/measure/gate_times.py <data_root> [--memory mem.csv]
        [--json out.json] [--markdown out.md] [--label NAME]

Standard library only; it reads the chains, never writes into the data root.
"""

from __future__ import annotations

import argparse
import bisect
import csv
import json
import sys
from collections import OrderedDict
from pathlib import Path

GATE_NAMES = OrderedDict(
    [
        ("GATE_0_PRECONDITIONS", "GATE 0 preconditions"),
        ("GATE_1_INDEXING", "GATE 1 indexing"),
        ("GATE_2_EVALUATION", "GATE 2 plan and sign-off 1"),
        ("GATE_3_TRANSFORMATION", "GATE 3 transformation"),
        ("GATE_3_2_SECOND_AUDIT", "GATE 3.2 second audit"),
        ("GATE_4_RECONCILIATION", "GATE 4 reconciliation"),
        ("GATE_4_5_REHEARSAL", "GATE 4.5 rehearsal and sign-off 2"),
        ("GATE_5_LOAD", "GATE 5 load"),
        ("GATE_5_5_POST_LOAD_RECONCILIATION", "GATE 5.5 post-load reconciliation"),
        ("decisions", "decisions and design changes"),
    ]
)


def read_events(root: Path) -> list[dict]:
    events = []
    for chain in sorted(root.glob("projects/*/audit/chains/*.jsonl")):
        with chain.open(encoding="utf-8") as lines:
            for number, line in enumerate(lines, 1):
                line = line.strip()
                if not line:
                    continue
                try:
                    events.append(json.loads(line))
                except json.JSONDecodeError:
                    # A torn tail of a chain still being written.
                    print(f"{chain}:{number}: unreadable line skipped", file=sys.stderr)
    events.sort(key=lambda event: (event["ts_unix_ms"], event.get("seq", 0)))
    return events


def run_of(event: dict) -> str | None:
    subject = event.get("subject") or {}
    if isinstance(subject, dict) and isinstance(subject.get("run"), str):
        return subject["run"]
    return event.get("run_id")


def read_memory(path: Path | None) -> tuple[list[int], list[float]]:
    if path is None:
        return [], []
    times, sizes = [], []
    with path.open(encoding="utf-8-sig", newline="") as handle:
        for row in csv.reader(handle):
            if not row or not row[0].strip().isdigit():
                continue
            times.append(int(row[0]))
            sizes.append(float(row[1]))
    order = sorted(range(len(times)), key=times.__getitem__)
    return [times[i] for i in order], [sizes[i] for i in order]


def peak_between(times: list[int], sizes: list[float], start: int, end: int) -> float | None:
    low = bisect.bisect_left(times, start)
    high = bisect.bisect_right(times, end)
    window = sizes[low:high]
    return max(window) if window else None


def measure(root: Path, memory: Path | None) -> dict:
    events = read_events(root)
    times, sizes = read_memory(memory)
    projects: dict[str, dict] = OrderedDict()
    previous_ts: dict[str, int] = {}
    for event in events:
        project = event.get("project_id") or "?"
        # Project-level events (the project, the extract, the close act) are
        # kept under "(project)" so their time is not given to a run.
        run = run_of(event) or "(project)"
        ts = event["ts_unix_ms"]
        runs = projects.setdefault(project, OrderedDict())
        record = runs.setdefault(
            run,
            {"first_ms": ts, "last_ms": ts, "gates": OrderedDict(), "events": 0},
        )
        key = event.get("gate") or "decisions"
        start = previous_ts.get(project, ts)
        gate = record["gates"].setdefault(
            key, {"seconds": 0.0, "events": 0, "peak_mb": None, "windows": []}
        )
        gate["seconds"] += max(0, ts - start) / 1000.0
        gate["events"] += 1
        gate["windows"].append((start, ts))
        record["last_ms"] = ts
        record["events"] += 1
        previous_ts[project] = ts
    for runs in projects.values():
        for record in runs.values():
            record["seconds"] = (record["last_ms"] - record["first_ms"]) / 1000.0
            record["peak_mb"] = peak_between(times, sizes, record["first_ms"], record["last_ms"])
            for gate in record["gates"].values():
                peaks = [
                    peak
                    for start, end in gate.pop("windows")
                    if (peak := peak_between(times, sizes, start, end)) is not None
                ]
                gate["peak_mb"] = max(peaks) if peaks else None
                gate["seconds"] = round(gate["seconds"], 1)
    whole_peak = max(sizes) if sizes else None
    return {"root": str(root), "peak_mb": whole_peak, "projects": projects}


def duration(seconds: float) -> str:
    seconds = int(round(seconds))
    hours, rest = divmod(seconds, 3600)
    minutes, secs = divmod(rest, 60)
    if hours:
        return f"{hours} h {minutes:02d} min"
    if minutes:
        return f"{minutes} min {secs:02d} s"
    return f"{secs} s"


def megabytes(value: float | None) -> str:
    return "—" if value is None else f"{int(round(value)):,} MB"


def markdown(result: dict, label: str) -> str:
    lines = [f"### {label}", ""]
    if result["peak_mb"] is not None:
        lines += [f"Peak private memory of the run (engine and Python helpers): **{megabytes(result['peak_mb'])}**.", ""]
    for project, runs in result["projects"].items():
        for run, record in runs.items():
            lines += [
                f"`{project}` · `{run}` — {duration(record['seconds'])} from the first to the last"
                f" event, {record['events']} events, peak {megabytes(record['peak_mb'])}.",
                "",
                "| Gate | Wall-clock time | Peak memory |",
                "|---|---:|---:|",
            ]
            ordered = sorted(
                record["gates"].items(),
                key=lambda item: list(GATE_NAMES).index(item[0]) if item[0] in GATE_NAMES else 99,
            )
            for key, gate in ordered:
                name = GATE_NAMES.get(key, key)
                lines.append(f"| {name} | {duration(gate['seconds'])} | {megabytes(gate['peak_mb'])} |")
            lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("root", type=Path, help="a data root kept by the test (CRUCIBLE_KEEP_SCRATCH)")
    parser.add_argument("--memory", type=Path, help="CSV unix_ms,total_mb,engine_mb,helpers_mb from sample_memory.ps1")
    parser.add_argument("--json", type=Path, help="write the figures as JSON here")
    parser.add_argument("--markdown", type=Path, help="write the tables as Markdown here")
    parser.add_argument("--label", default=None, help="the heading of the tables")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    if not any(args.root.glob("projects/*/audit/chains/*.jsonl")):
        print(f"no audit chain under {args.root}", file=sys.stderr)
        return 2
    result = measure(args.root, args.memory)
    text = markdown(result, args.label or args.root.name)
    if args.json:
        args.json.write_text(json.dumps(result, indent=2), encoding="utf-8")
    if args.markdown:
        args.markdown.write_text(text + "\n", encoding="utf-8")
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
