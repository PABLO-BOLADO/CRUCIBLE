#!/usr/bin/env python3
"""TEST HARNESS ONLY - the verification of the end-to-end walk.

This script is NOT part of the product. After walk.mjs has driven the real
interface against the real host, check.py compares what the host recorded with
``testdata/A_control/EXPECTED.json`` - the same direct figures that
``crates/crucible-engine/tests/test_run_from_host.rs`` compares (the close act
``projects/prj_a-control/close_act.json``, the row outcomes and readback
figures of the run state) - and runs the chain verifier ``audit.verify``
through the bridge (``POST /__invoke``).

It prints a PASS/FAIL table and exits 0 when every check passes, 1 otherwise.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
WORK_DIR = Path(
    os.environ.get(
        "CRUCIBLE_E2E_WORK",
        str(Path(tempfile.gettempdir()) / "crucible-e2e"),
    )
)
TESTDATA = Path(
    os.environ.get(
        "CRUCIBLE_E2E_TESTDATA",
        str(REPO_ROOT / "testdata"),
    )
)
PROJECT_ID = "prj_a-control"


class Table:
    def __init__(self):
        self.rows: list[tuple[str, str, str, str]] = []

    def check(self, name: str, actual, expected) -> bool:
        ok = actual == expected
        self.rows.append(("PASS" if ok else "FAIL", name, _fmt(actual), _fmt(expected)))
        return ok

    def info(self, name: str, actual, expected="-") -> None:
        self.rows.append(("INFO", name, _fmt(actual), _fmt(expected)))

    def print(self) -> int:
        status_w = max([len("STATUS")] + [len(r[0]) for r in self.rows])
        name_w = max([len("CHECK")] + [len(r[1]) for r in self.rows])
        act_w = max([len("ACTUAL")] + [len(r[2]) for r in self.rows])
        print(f"{'STATUS':<{status_w}}  {'CHECK':<{name_w}}  {'ACTUAL':<{act_w}}  EXPECTED")
        print(f"{'-' * status_w}  {'-' * name_w}  {'-' * act_w}  {'-' * 8}")
        for status, name, actual, expected in self.rows:
            print(f"{status:<{status_w}}  {name:<{name_w}}  {actual:<{act_w}}  {expected}")
        failures = [row for row in self.rows if row[0] == "FAIL"]
        passed = [row for row in self.rows if row[0] == "PASS"]
        print(f"\n{len(passed)} PASS | {len(failures)} FAIL | {len(self.rows) - len(passed) - len(failures)} INFO")
        return 1 if failures else 0


def _fmt(value) -> str:
    if isinstance(value, bool):
        return "true" if value else "false"
    if value is None:
        return "null"
    if isinstance(value, (dict, list)):
        text = json.dumps(value, ensure_ascii=False)
    else:
        text = str(value)
    return text if len(text) <= 150 else text[:147] + "..."


def bridge_invoke(base_url: str, cmd: str, args: dict, timeout: float = 300.0) -> dict:
    """Calls one Tauri command through the test bridge (POST /__invoke)."""
    payload = json.dumps({"cmd": cmd, "args": args}).encode("utf-8")
    request = urllib.request.Request(
        base_url.rstrip("/") + "/__invoke",
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read().decode("utf-8"))


def bridge_call(base_url: str, method: str, params: dict, timeout: float = 300.0) -> dict:
    """Calls one host method through the bridge, connecting first like the UI."""
    answer = bridge_invoke(base_url, "connect", {"image": None}, timeout=30.0)
    if answer.get("kind") != "ready":
        return answer
    return bridge_invoke(base_url, "call", {"method": method, "params": params}, timeout=timeout)


def count(artifacts: dict, stage: str, name: str):
    value = ((artifacts.get(stage) or {}).get("counts") or {}).get(name)
    return value if value is not None else 0


def digest(artifacts: dict, stage: str, name: str):
    return ((artifacts.get(stage) or {}).get("digests") or {}).get(name)


def main() -> int:
    parser = argparse.ArgumentParser(description="TEST HARNESS ONLY - verify the e2e walk")
    parser.add_argument("--work-dir", default=str(WORK_DIR))
    parser.add_argument("--data-root", default=None)
    parser.add_argument("--bridge-url", required=True, help="http://127.0.0.1:<port> of bridge.py")
    parser.add_argument("--expected", default=str(TESTDATA / "A_control" / "EXPECTED.json"))
    parser.add_argument("--project-id", default=PROJECT_ID)
    parser.add_argument(
        "--host-kind",
        choices=["real", "test"],
        default=os.environ.get("CRUCIBLE_E2E_HOST", "test"),
    )
    args = parser.parse_args()

    work_dir = Path(args.work_dir)
    data_root = Path(args.data_root) if args.data_root else work_dir / "data"
    expected = json.loads(Path(args.expected).read_text(encoding="utf-8"))
    result_path = work_dir / "result.json"
    result = {}
    if result_path.exists():
        try:
            result = json.loads(result_path.read_text(encoding="utf-8"))
        except ValueError:
            result = {}

    table = Table()
    print(f"=== CRUCIBLE e2e check - {args.project_id} against {args.expected} ===")

    # 1. The walk through the real interface.
    if result.get("ok"):
        table.check("UI walkthrough completed through the real interface", "complete", "complete")
    elif result.get("stopped"):
        stopped = result["stopped"]
        table.check(
            "UI walkthrough completed through the real interface",
            f"stopped at {stopped.get('method')}: {stopped.get('message')}",
            "complete",
        )
    else:
        table.check(
            "UI walkthrough completed through the real interface",
            result.get("harnessError") or "no walk result",
            "complete",
        )

    # 2. The project state, as the host reports it through the bridge.
    project_state = None
    try:
        answer = bridge_call(args.bridge_url, "project.get", {"project_id": args.project_id})
        if answer.get("kind") == "ready":
            project_state = answer["result"]["project"]["state"]
            table.check("project state is CLOSED", project_state, "CLOSED")
        else:
            table.check("project state is CLOSED", answer.get("message"), "CLOSED")
    except Exception as err:  # noqa: BLE001
        table.check("project state is CLOSED", f"bridge unavailable: {err}", "CLOSED")

    # 2a. The two close signatures and the recorded separation of duties.
    try:
        events_answer = bridge_call(args.bridge_url, "audit.events", {"project_id": args.project_id})
        if events_answer.get("kind") == "ready":
            events = events_answer["result"].get("events") or []
            signed = [
                e for e in events
                if isinstance(e, dict) and e.get("kind") == "CLOSE_ACT_SIGNED"
            ]
            table.check("close act | two CLOSE_ACT_SIGNED events", len(signed), 2)
            if len(signed) >= 2:
                hashes = {(e.get("data") or {}).get("act_hash") for e in signed}
                table.check(
                    "close act | both signatures cover the same act hash",
                    len(hashes) == 1 and None not in hashes,
                    True,
                )
                roles = sorted(str((e.get("data") or {}).get("role")) for e in signed)
                table.check(
                    "close act | signatures are a Supervisor's and a Release's",
                    roles,
                    ["Release", "Supervisor"],
                )
                codes = [e.get("reason_code") for e in signed]
                table.check(
                    "close act | same account on both signatures recorded as SAME_ACTOR_BOTH_APPROVALS",
                    "SAME_ACTOR_BOTH_APPROVALS" in codes,
                    True,
                )
            closed_events = [
                e for e in events
                if isinstance(e, dict) and e.get("kind") == "PROJECT_CLOSED"
            ]
            table.check("project CLOSED event recorded in the audit trail", len(closed_events) >= 1, True)
        else:
            table.check(
                "audit trail events for the close act",
                events_answer.get("message"),
                "ready",
            )
    except Exception as err:  # noqa: BLE001
        table.check("audit trail events for the close act", f"bridge unavailable: {err}", "ready")

    # 2b. In real mode: the GATE 0 assertions that failed, from the manifest
    # the host itself wrote (evidence that the product blocks the extract).
    if args.host_kind == "real":
        preflight_dir = data_root / "projects" / args.project_id / "preflight"
        manifest = None
        manifest_path = None
        if preflight_dir.is_dir():
            candidates = []
            for item in preflight_dir.glob("*.json"):
                try:
                    candidates.append((int(item.stem), item))
                except ValueError:
                    continue
            candidates.sort()
            if candidates:
                manifest_path = candidates[-1][1]
                try:
                    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                except ValueError:
                    manifest = None
        if manifest is None:
            table.check(
                "GATE 0 preflight manifest written by the host (real mode)",
                "missing",
                "present",
            )
        else:
            table.info("GATE 0 preflight manifest", str(manifest_path), "-")
            table.check(
                "GATE 0 blocked the extract (result FAIL, exit code 8)",
                manifest.get("result") == "FAIL" and manifest.get("exit_code") == 8,
                True,
            )
            failed = [
                a
                for a in (manifest.get("assertions") or [])
                if isinstance(a, dict) and a.get("blocking") and a.get("status") == "FAIL"
            ]
            table.check(
                "GATE 0 has failing blocking assertion(s) (product blocks in real mode)",
                len(failed) > 0,
                True,
            )
            for assertion in failed:
                table.info(
                    f"GATE 0 failing blocking assertion #{assertion.get('number')} {assertion.get('name')}",
                    f"status={assertion.get('status')} detail={json.dumps(assertion.get('detail'), ensure_ascii=False)}",
                    "blocks extract.start",
                )

    # 3. The close act, compared pair by pair like compare_act in the host test.
    act_path = data_root / "projects" / args.project_id / "close_act.json"
    act = None
    if act_path.is_file():
        try:
            act = json.loads(act_path.read_text(encoding="utf-8"))
        except ValueError:
            act = None
    table.check("close act written (projects/prj_a-control/close_act.json)", act is not None, True)

    pairs = expected.get("pairs") or []
    total_rows = 0
    for pair in pairs:
        total_rows += int(pair.get("rows") or 0)

    if act is not None:
        table.check(
            "close act | schema",
            act.get("schema"),
            "crucible.close_act.v1",
        )
        # Rows accounted for: the partition over every pair of the act.
        accounted = 0
        for counts in (act.get("final_row_status") or {}).values():
            if isinstance(counts, dict):
                accounted += sum(v for v in counts.values() if isinstance(v, int))
        table.check("close act | rows accounted for", accounted, total_rows)
        # The direct figures of each pair (project_runs == 1).
        total_loaded = 0
        for pair in pairs:
            source = pair.get("source", "")
            form = pair.get("form")
            if form:
                key = f"{source}->{form}"
            else:
                # The event rows of the study: EXPECTED leaves `form` null and
                # the act names the pair `SV->events` (and the like).
                matches = [
                    k for k in (act.get("final_row_status") or {})
                    if isinstance(k, str) and k.startswith(f"{source}->")
                ]
                key = matches[0] if len(matches) == 1 else f"{source}->events"
            act_pair = (act.get("final_row_status") or {}).get(key)
            if not isinstance(act_pair, dict):
                table.check(f"close act | {key} is in the act", False, True)
                continue
            want = pair.get("final_row_status") or {}

            def figure(name: str) -> int:
                return int(act_pair.get(name) or 0)

            def wanted(name: str) -> int:
                return int(want.get(name) or 0)

            table.check(
                f"close act | {key} | LOADED_CREATED", figure("LOADED_CREATED"), wanted("LOADED_CREATED")
            )
            table.check(f"close act | {key} | HELD", figure("HELD"), wanted("HELD"))
            table.check(
                f"close act | {key} | DEST_REJECTED", figure("DEST_REJECTED"), wanted("DEST_REJECTED")
            )
            table.check(f"close act | {key} | NOT_SENT", figure("NOT_SENT"), wanted("NOT_SENT"))
            table.check(
                f"close act | {key} | ARCHIVED_ONLY", figure("ARCHIVED_ONLY"), wanted("ARCHIVED_ONLY")
            )
            total_loaded += (
                figure("LOADED_CREATED") + figure("LOADED_UPDATED") + figure("LOADED_UNCHANGED")
            )
        table.check(
            "close act | rows the destination confirmed",
            total_loaded,
            int((act.get("row_outcomes") or {}).get("LOADED") or 0),
        )
        expected_changes = (expected.get("design_changes") or {}).get("changes") or []
        table.check(
            "close act | design changes applied",
            len(act.get("design_changes") or []),
            len(expected_changes),
        )
        signoffs = act.get("external_signoffs") or []
        table.check(
            "close act | sponsor_qa sign-off UAT-SAMPLING-0001 attached",
            any(
                s.get("role") == "sponsor_qa" and s.get("reference") == "UAT-SAMPLING-0001"
                for s in signoffs
                if isinstance(s, dict)
            ),
            True,
        )
        table.check(
            "close act | one closed run named",
            len(act.get("runs") or []) == 1
            and all(r.get("state") == "CLOSED" for r in act.get("runs") or [] if isinstance(r, dict)),
            True,
        )
    else:
        table.info("close act comparisons", "skipped: no close act was written", "-")

    # 4. The run state: the figures the host test compares against EXPECTED.json.
    run_id = result.get("runId")
    if not run_id:
        # A run may exist even when the walk stopped later; try the first one.
        try:
            runs = bridge_call(args.bridge_url, "run.list", {"project_id": args.project_id})
            if runs.get("kind") == "ready" and runs["result"].get("runs"):
                run_id = runs["result"]["runs"][0].get("run_id")
        except Exception:  # noqa: BLE001
            pass
    artifacts = None
    if run_id:
        try:
            state = bridge_call(
                args.bridge_url, "run.state", {"project_id": args.project_id, "run_id": run_id}
            )
            if state.get("kind") == "ready":
                artifacts = state["result"].get("artifacts") or {}
        except Exception:  # noqa: BLE001
            artifacts = None
    if artifacts is None:
        table.check("run.state available for the figures of EXPECTED.json", "no run state", "run state")
    else:
        package = expected.get("package") or {}
        readback = expected.get("readback") or {}
        lineage = expected.get("lineage") or {}
        per_level = package.get("per_level") or {}

        table.check(
            "GATE 4 | item groups of the package",
            count(artifacts, "CHECKED", "package_item_groups"),
            per_level.get("item_groups"),
        )
        table.check("GATE 3 | rows held", count(artifacts, "TRANSFORMED", "held_rows"), 0)

        def component(name: str):
            return per_level.get(name)

        occurred_expected = sum(
            int(component(name) or 0)
            for name in ("events_occurred", "events_logs", "events_unscheduled")
        )
        table.check(
            "GATE 4 | events occurred",
            count(artifacts, "CHECKED", "package_events_occurred"),
            occurred_expected,
        )
        if component("events_logs") is not None:
            table.check(
                "GATE 4 | events of the log forms",
                count(artifacts, "CHECKED", "package_events_logs"),
                component("events_logs"),
            )
        if component("events_unscheduled") is not None:
            table.check(
                "GATE 4 | events of the unscheduled instances",
                count(artifacts, "CHECKED", "package_events_unscheduled"),
                component("events_unscheduled"),
            )
        table.check(
            "GATE 4 | events did not occur",
            count(artifacts, "CHECKED", "package_events_dno"),
            per_level.get("events_dno"),
        )
        event_dates = (
            lineage.get("b_event_dates")
            if lineage.get("b_event_dates") is not None
            else per_level.get("event_dates")
        )
        table.check(
            "GATE 4 | event dates",
            count(artifacts, "CHECKED", "package_event_dates"),
            event_dates,
        )
        table.check(
            "GATE 4.5 | values read back equal",
            count(artifacts, "REHEARSED", "equal"),
            readback.get("equal"),
        )
        table.check(
            "GATE 4.5 | READBACK_MISMATCH",
            count(artifacts, "REHEARSED", "readback_mismatch"),
            readback.get("READBACK_MISMATCH"),
        )
        table.check(
            "GATE 4.5 | values only in V",
            count(artifacts, "REHEARSED", "derived_only_in_v"),
            readback.get("only_in_v"),
        )
        table.check(
            "GATE 5.5 | values read back equal",
            count(artifacts, "VERIFIED", "equal"),
            readback.get("equal"),
        )
        table.check(
            "GATE 5.5 | READBACK_MISMATCH",
            count(artifacts, "VERIFIED", "readback_mismatch"),
            readback.get("READBACK_MISMATCH"),
        )
        table.check(
            "GATE 5.5 | unexplained A->B->V",
            count(artifacts, "VERIFIED", "unexplained_abv"),
            lineage.get("unexplained_abv"),
        )
        table.check(
            "GATE 5.5 | RULE_EFFECT",
            count(artifacts, "VERIFIED", "rule_effect"),
            readback.get("RULE_EFFECT"),
        )
        table.check(
            "GATE 5.5 | DEST_REJECTED",
            count(artifacts, "VERIFIED", "dest_rejected"),
            readback.get("DEST_REJECTED"),
        )
        table.check(
            "GATE 5.5 | HELD",
            count(artifacts, "VERIFIED", "held"),
            readback.get("HELD"),
        )
        modes = (expected.get("modes") or {}).get("standalone") or {}
        table.check(
            "casebooks written",
            count(artifacts, "VERIFIED", "casebooks_written"),
            modes.get("casebooks_written"),
        )
        before = (
            modes.get("casebooks_before")
            if modes.get("casebooks_before") is not None
            else modes.get("casebooks_preexisting_unchanged")
        )
        table.check(
            "casebooks before",
            count(artifacts, "VERIFIED", "casebooks_before"),
            before,
        )
        if modes.get("casebooks_after") is not None:
            table.check(
                "casebooks after",
                count(artifacts, "VERIFIED", "casebooks_after"),
                modes.get("casebooks_after"),
            )
        table.check(
            "casebook version after",
            digest(artifacts, "VERIFIED", "casebook_version_after"),
            modes.get("final_casebook_version"),
        )
        queries = expected.get("queries") or {}
        table.check(
            "queries carried",
            count(artifacts, "VERIFIED", "queries_carried"),
            queries.get("carried"),
        )
        table.check(
            "queries not transferable",
            count(artifacts, "CHECKED", "queries_not_transferable"),
            queries.get("not_transferable"),
        )
        attribute_rows = (
            package.get("attribute_rows")
            if package.get("attribute_rows") is not None
            else (expected.get("attributes") or {}).get("carried")
        )
        if attribute_rows is not None:
            table.check(
                "attribute rows",
                count(artifacts, "VERIFIED", "attribute_rows"),
                attribute_rows,
            )
        table.check(
            "Auditor 2 independent",
            digest(artifacts, "TRANSFORMED", "auditor2_independent"),
            "true",
        )
        table.check(
            "Auditor 2 implementation",
            digest(artifacts, "TRANSFORMED", "auditor2_implementation"),
            "verifier-py",
        )

    # 5. The chain verifier through the bridge (audit.verify).
    try:
        answer = bridge_call(args.bridge_url, "audit.verify", {"project_id": args.project_id})
        if answer.get("kind") == "ready":
            report = (answer["result"].get("report") or {})
            if "verification" in report:  # the sealed manifest wraps the report
                report = report["verification"]
            result_field = report.get("result") or report.get("verification", {}).get("result")
            table.check("audit.verify result", result_field, "OK")
            chains = report.get("chains")
            if chains is None and isinstance(report.get("report"), dict):
                chains = report["report"].get("chains")
            chains_ok = (
                isinstance(chains, list)
                and len(chains) > 0
                and all(isinstance(c, dict) and c.get("status") == "OK" for c in chains)
            )
            count_text = len(chains) if isinstance(chains, list) else 0
            table.check(f"audit.verify chains ({count_text} chain(s)) all OK", chains_ok, True)
            table.info("audit.verify report path", answer["result"].get("path"))
        else:
            table.check("audit.verify result", answer.get("message"), "OK")
    except Exception as err:  # noqa: BLE001
        table.check("audit.verify result", f"bridge unavailable: {err}", "OK")

    return table.print()


if __name__ == "__main__":
    raise SystemExit(main())
