"""Scorer of injected defects against a run of the engine (docs/25 §11).

    python -m crucible_testdata.inject.score --injected <out>/INJECTED.json --run <run dir> \
        [--source <injected source dir>] [--out <dir>]

It reads (read-only) the plaintext artifacts of a run:

* ``<run>/b/outcomes.json`` — the sealed ``PairOutcome`` list written by GATE 3: ``rows``
  (``BRow``: ``b_id``, ``key``, ``items``, ``profile``, ``shadow``, ``defects``), ``held``
  (``HeldRow``: ``row_ordinal``, ``held``, ``defects``) and ``skipped`` (``SkippedRow``:
  ``row_ordinal``, ``outcome``, ``reason``);
* ``<run>/b/events.json`` — ``EventTable.defects`` (``EventDefect``: ``source``,
  ``row_ordinal``, ``reason``);
* ``<run>/decisions.json`` — signed row decisions (``dataset``, ``xpt_row``, ``reason_code``);
* ``<run>/report.json`` — stage counts (``rule_effect`` when present);
* the project's ``archive/loss_register.json`` (found by walking up from the run directory) —
  aggregate entries only (it carries no per-row coordinates).

Run artifacts address rows by the extract's 0-based ``row_ordinal`` (sorting by declared key or
canonical RAW bytes, docs/04 §1.0.2), not by the 1-based physical ``xpt_row``. When the injected
source package is next to ``INJECTED.json`` (``<out>/source``) the scorer rebuilds that total
order from the XPT files and maps ``row_ordinal -> xpt_row`` exactly; without it it falls back to
``row_ordinal + 1`` and records a warning in ``SCORE.json``.

Detection is matched by ``(dataset, xpt_row, column)``. Output: ``<out>/SCORE.json`` and
``<out>/SCORE.md`` (``--out`` defaults to the directory of ``INJECTED.json``).
"""

from __future__ import annotations

import argparse
import json
import re
import struct
import sys
from pathlib import Path
from typing import Any

from ..determinism import json_text, write_text
from ..writers.xpt import read_xpt
from .package import col_letters

OBS_HEADER = b"HEADER RECORD*******OBS     HEADER RECORD!!!!!!!"


# --------------------------------------------------------------------------------------------
# extract order (row_ordinal -> xpt_row)
# --------------------------------------------------------------------------------------------
def _xpt_schema(path: Path) -> tuple[list[str], list[str]]:
    """Columns and types of an XPT v5 file from its NAMESTR header only."""
    data = path.read_bytes()
    pos = 80 * 3
    member = data[pos:pos + 80]
    namestr_len = int(member[74:78])
    # library (3 records) + member header + descriptor header + dataset record + label record
    pos = 80 * 7
    nhdr = data[pos:pos + 80]
    nvars = int(nhdr[54:58])
    pos += 80
    cols, types = [], []
    for k in range(nvars):
        ns = data[pos + k * namestr_len: pos + (k + 1) * namestr_len]
        ntype = struct.unpack(">h", ns[0:2])[0]
        cols.append(ns[8:16].decode("ascii").strip())
        types.append("num" if ntype == 1 else "char")
    return cols, types


def _raw_cell(xtype: str, value: Any) -> bytes:
    if xtype == "char":
        if value is None:
            value = b""
        if isinstance(value, bytes):
            b = value.rstrip(b" ")
            try:
                b.decode("utf-8")
                return b"\x11" + len(b).to_bytes(4, "big") + b
            except UnicodeDecodeError:
                return b"\x18" + len(b).to_bytes(4, "big") + b
        s = str(value).encode("utf-8")
        return b"\x11" + len(s).to_bytes(4, "big") + s
    # numeric
    if value is None:
        return b"\x10"
    return b"\x14" + struct.pack(">d", float(value))


def extract_invariants(xpt_path: Path) -> list[int]:
    """Physical order of the rows in the extract's total order.

    Returns a list ``order`` where ``order[row_ordinal] = read_seq`` (0-based physical row); the
    extract sorts by canonical RAW bytes of the whole row, ties by ``read_seq`` (docs/04 §1.0.2).
    """
    meta, rows = read_xpt(xpt_path, raw=True)
    types = meta["types"]
    keyed = []
    for read_seq, row in enumerate(rows):
        row_bytes = b"".join(_raw_cell(t, v) for t, v in zip(types, row))
        keyed.append((row_bytes, read_seq))
    keyed.sort(key=lambda x: (x[0], x[1]))
    return [read_seq for _, read_seq in keyed]


def build_row_maps(source_dir: Path) -> dict[str, dict[int, int]]:
    """``{dataset: {row_ordinal (0-based): xpt_row (1-based)}}`` rebuilt from the source package."""
    pkg_path = source_dir / "package.json"
    if not pkg_path.exists():
        return {}
    pkg = json.loads(pkg_path.read_text(encoding="utf-8"))
    out: dict[str, dict[int, int]] = {}
    for d in pkg.get("datasets", []):
        xpt = source_dir / d["file"]
        if not xpt.exists():
            continue
        order = extract_invariants(xpt)
        out[d["name"]] = {ordinal: read_seq + 1 for ordinal, read_seq in enumerate(order)}
    return out


# --------------------------------------------------------------------------------------------
# source schema helpers (for raw shadow checks)
# --------------------------------------------------------------------------------------------
class SourceSchema:
    def __init__(self, source_dir: Path | None):
        self.columns: dict[str, list[dict]] = {}
        if source_dir and (source_dir / "package.json").exists():
            pkg = json.loads((source_dir / "package.json").read_text(encoding="utf-8"))
            for d in pkg.get("datasets", []):
                xpt = source_dir / d["file"]
                if not xpt.exists():
                    continue
                cols, types = _xpt_schema(xpt)
                self.columns[d["name"]] = [
                    {"name": c, "type": t, "letter": col_letters(i), "index": i}
                    for i, (c, t) in enumerate(zip(cols, types))
                ]

    def column(self, dataset: str, column: str) -> dict | None:
        for c in self.columns.get(dataset, []):
            if c["name"] == column:
                return c
        return None


def _raw_encode_for(schema: SourceSchema, dataset: str, column: str, value: Any) -> str | None:
    if value is None:
        return None
    col = schema.column(dataset, column)
    xtype = col["type"] if col else ("num" if isinstance(value, (int, float)) and not isinstance(value, bool) else "char")
    try:
        return _raw_cell(xtype, value).hex()
    except (ValueError, TypeError, struct.error):
        return None


# --------------------------------------------------------------------------------------------
# run artifact loading
# --------------------------------------------------------------------------------------------
def _parse_pair(pair: str) -> tuple[str, str]:
    for sep in ("→", "->"):
        if sep in pair:
            a, b = pair.split(sep, 1)
            return a.strip(), b.strip()
    return pair.strip(), ""


def _parse_defect_column(dataset: str, column: str | None) -> str | None:
    if not column:
        return None
    if column in ("*", "none"):
        return "*"
    if "." in column:
        ds, col = column.split(".", 1)
        if ds == dataset:
            return col
        return f"{ds}.{col}"
    return column


def _find_file(run_dir: Path, *candidates: str) -> Path | None:
    for rel in candidates:
        p = run_dir / rel
        if p.is_file():
            return p
    return None


def _load_json(path: Path | None) -> Any:
    if path is None:
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def _find_loss_register(run_dir: Path) -> Path | None:
    candidates = [
        run_dir / "archive" / "loss_register.json",
        run_dir.parent / "archive" / "loss_register.json",
        run_dir.parent.parent / "archive" / "loss_register.json",
        run_dir / "loss_register.json",
    ]
    for p in candidates:
        if p.is_file():
            return p
    lr_dir = run_dir / "loss_register"
    if lr_dir.is_dir():
        files = sorted(lr_dir.glob("*.json"))
        if files:
            return files[-1]
    # last resort: walk up two levels for archive/loss_register.json
    for base in (run_dir, *list(run_dir.parents)[:3]):
        p = base / "archive" / "loss_register.json"
        if p.is_file():
            return p
    return None


def _rule_effect_counts(report: Any) -> dict[str, int]:
    out: dict[str, int] = {}
    if isinstance(report, dict):
        stages = report.get("stages")
        if isinstance(stages, dict):
            for stage, body in stages.items():
                if not isinstance(body, dict):
                    continue
                counts = body.get("counts")
                if isinstance(counts, dict):
                    for key, value in counts.items():
                        if key.lower() in ("rule_effect", "rule_effects"):
                            out[stage] = int(value)
    return out


class RunArtifacts:
    def __init__(self, run_dir: Path, row_maps: dict[str, dict[int, int]]):
        self.run_dir = run_dir
        self.row_maps = row_maps
        self.warnings: list[str] = []
        self.loaded: dict[tuple[str, int], list[dict]] = {}
        self.held: dict[tuple[str, int], list[dict]] = {}
        self.skipped: dict[tuple[str, int], list[dict]] = {}
        self.evidence: dict[tuple[str, int], list[dict]] = {}
        self.context: dict[str, Any] = {}
        self._load()

    def _xpt_row(self, dataset: str, row_ordinal: int) -> int:
        mapping = self.row_maps.get(dataset)
        if mapping and row_ordinal in mapping:
            return mapping[row_ordinal]
        return row_ordinal + 1

    def _add_evidence(self, dataset: str, xpt_row: int, column: str | None, reason: str, source: str):
        self.evidence.setdefault((dataset, xpt_row), []).append(
            {"column": column, "reason": reason, "source": source}
        )

    def _load(self) -> None:
        run = self.run_dir
        outcomes_path = _find_file(run, "b/outcomes.json", "outcomes.json")
        outcomes = _load_json(outcomes_path)
        pairs = 0
        n_loaded = n_held = n_skipped = n_defects = 0
        if isinstance(outcomes, list):
            pairs = len(outcomes)
            for pair in outcomes:
                if not isinstance(pair, dict):
                    continue
                table, target = _parse_pair(str(pair.get("pair", "")))
                for row in pair.get("rows") or []:
                    n_loaded += 1
                    b_id = str(row.get("b_id", ""))
                    m = re.match(r"^([^#]+)#([^:]+):(\d+)\.(\d+)$", b_id)
                    if m:
                        source_ds = m.group(2)
                        ordinal = int(m.group(3))
                    else:
                        source_ds = str(row.get("shadow", {}).get("__src_object") or table)
                        try:
                            ordinal = int(str(row.get("shadow", {}).get("__src_row", "0")))
                        except ValueError:
                            ordinal = 0
                    xpt_row = self._xpt_row(source_ds, ordinal)
                    self.loaded.setdefault((source_ds, xpt_row), []).append(row)
                    for d in row.get("defects") or []:
                        reason = d.get("reason")
                        if not reason:
                            continue
                        n_defects += 1
                        col = _parse_defect_column(source_ds, d.get("column"))
                        self._add_evidence(source_ds, xpt_row, col, str(reason), "outcome.row_defect")
                for row in pair.get("held") or []:
                    n_held += 1
                    ordinal = int(row.get("row_ordinal", 0) or 0)
                    xpt_row = self._xpt_row(table, ordinal)
                    self.held.setdefault((table, xpt_row), []).append(row)
                    for d in row.get("defects") or []:
                        reason = d.get("reason")
                        if not reason:
                            continue
                        n_defects += 1
                        col = _parse_defect_column(table, d.get("column"))
                        self._add_evidence(table, xpt_row, col, str(reason), "outcome.held_defect")
                for row in pair.get("skipped") or []:
                    n_skipped += 1
                    ordinal = int(row.get("row_ordinal", 0) or 0)
                    xpt_row = self._xpt_row(table, ordinal)
                    self.skipped.setdefault((table, xpt_row), []).append(row)
                    reason = row.get("reason")
                    if reason:
                        self._add_evidence(table, xpt_row, None, str(reason), "outcome.skipped")
        elif outcomes_path is None:
            self.warnings.append(f"no b/outcomes.json under {run}")
        else:
            self.warnings.append(f"{outcomes_path} is not a JSON list of pair outcomes")

        events_path = _find_file(run, "b/events.json", "events.json")
        events = _load_json(events_path)
        n_event_defects = 0
        if isinstance(events, dict):
            for d in events.get("defects") or []:
                reason = d.get("reason")
                if not reason:
                    continue
                n_event_defects += 1
                src = str(d.get("source", ""))
                ds = _parse_pair(src)[0] if ("→" in src or "->" in src) else src
                ordinal = int(d.get("row_ordinal", 0) or 0)
                xpt_row = self._xpt_row(ds, ordinal)
                self._add_evidence(ds, xpt_row, None, str(reason), "events.defect")

        decisions_path = _find_file(run, "decisions.json")
        decisions = _load_json(decisions_path)
        n_decisions = 0
        if isinstance(decisions, dict):
            n_decisions = len(decisions.get("row_decisions") or [])

        report = _load_json(_find_file(run, "report.json"))
        rule_effects = _rule_effect_counts(report)

        register_path = _find_loss_register(run)
        register = _load_json(register_path)
        register_info: dict[str, Any] = {}
        if isinstance(register, dict):
            entries = register.get("entries") or []
            by_cat: dict[str, int] = {}
            row_reasons: dict[str, int] = {}
            for e in entries:
                if not isinstance(e, dict):
                    continue
                cat = str(e.get("category", ""))
                by_cat[cat] = by_cat.get(cat, 0) + 1
                if cat == "data_row" and e.get("reason_code"):
                    r = str(e["reason_code"])
                    row_reasons[r] = row_reasons.get(r, 0) + 1
            register_info = {
                "file": register_path.name if register_path else None,
                "entries": len(entries),
                "by_category": by_cat,
                "data_row_reasons": row_reasons,
            }
        self.context = {
            "artifacts": {
                "outcomes": str(outcomes_path.name) if outcomes_path else None,
                "events": str(events_path.name) if events_path else None,
                "decisions": str(decisions_path.name) if decisions_path else None,
                "report": _find_file(run, "report.json").name if _find_file(run, "report.json") else None,
                "loss_register": register_path.name if register_path else None,
            },
            "pairs": pairs,
            "loaded_b_rows": n_loaded,
            "held_rows": n_held,
            "skipped_rows": n_skipped,
            "outcome_defects": n_defects,
            "event_defects": n_event_defects,
            "row_decisions": n_decisions,
            "rule_effects_by_stage": rule_effects,
            "loss_register": register_info,
            "warnings": self.warnings,
        }


# --------------------------------------------------------------------------------------------
# scoring
# --------------------------------------------------------------------------------------------
def _loaded_altered(
    rows: list[dict],
    schema: SourceSchema,
    instance: dict,
) -> tuple[bool, str | None]:
    """Whether the injected raw value reached a loaded row (shadow or items/key)."""
    dataset = instance["dataset"]
    column = instance["column"]
    injected = instance.get("raw_injected")
    if column == "*":
        return (bool(rows), "row loaded" if rows else None)
    raw_hex = _raw_encode_for(schema, dataset, column, injected)
    col = schema.column(dataset, column)
    shadow_key = f"__src_{col['letter']}" if col else None
    needle = str(injected) if injected is not None else ""
    # structural subject/visit may travel in the key or legacy shadow
    structural = column in ("SUBJID", "SITEID", "VISIT", "EVENTOID", "LBTESTCD")
    for row in rows:
        shadow = row.get("shadow") or {}
        if raw_hex and shadow_key and str(shadow.get(shadow_key, "")).lower() == raw_hex.lower():
            return True, f"shadow {shadow_key}"
        if raw_hex:
            for k, v in shadow.items():
                if isinstance(v, str) and v.lower() == raw_hex.lower():
                    return True, f"shadow {k}"
        if structural:
            key = row.get("key") or {}
            if column == "SUBJID" and str(key.get("subject", "")) == needle:
                return True, "key.subject"
            if column == "SITEID" and str(key.get("site", "")) == needle:
                return True, "key.site"
            if column == "VISIT" and str(key.get("event", "")) == needle:
                return True, "key.event"
            # a raw legacy subject/event in the shadow is provenance, not proof that the
            # altered target value was loaded (a signed CORRECT keeps it there on purpose)
        items = row.get("items") or {}
        if needle != "" and any(str(v) == needle for v in items.values()):
            return True, "items value"
        if needle != "" and any(isinstance(v, str) and needle in v for v in items.values()):
            return True, "items value (contains)"
    return False, None


def score(injected_path: Path, run_dir: Path, out_dir: Path | None = None, source_dir: Path | None = None) -> dict:
    injected_path = Path(injected_path)
    doc = json.loads(injected_path.read_text(encoding="utf-8"))
    instances = doc.get("instances") or []
    if out_dir is None:
        out_dir = injected_path.parent
    out_dir = Path(out_dir)
    if source_dir is None:
        candidate = injected_path.parent / "source"
        source_dir = candidate if candidate.is_dir() else None
    source_dir = Path(source_dir) if source_dir else None
    warnings: list[str] = []
    row_maps: dict[str, dict[int, int]] = {}
    if source_dir and (source_dir / "package.json").exists():
        row_maps = build_row_maps(source_dir)
    else:
        warnings.append("no source package next to INJECTED.json: row_ordinal mapped as xpt_row = row_ordinal + 1")
    schema = SourceSchema(source_dir)
    run = RunArtifacts(Path(run_dir), row_maps)
    warnings.extend(run.warnings)

    statuses = [
        "detected_expected",
        "detected_other",
        "not_detected",
        "loaded_silently_with_altered_value",
    ]
    by_kind: dict[str, dict[str, Any]] = {}
    results: list[dict] = []
    for inst in instances:
        kind = str(inst.get("kind", ""))
        dataset = str(inst.get("dataset", ""))
        xpt_row = int(inst.get("xpt_row", 0))
        column = str(inst.get("column", ""))
        expected_codes = [str(c) for c in (inst.get("expected_reason_codes") or [])]
        related = [str(c) for c in (inst.get("related_columns") or [])]
        if inst.get("unit_column"):
            related.append(str(inst["unit_column"]))
        target_cols = {column} | set(related)
        wildcard = column == "*"
        evs = []
        for ev in run.evidence.get((dataset, xpt_row), []):
            ev_col = ev["column"]
            if _matches_column_for(ev_col, target_cols, wildcard, dataset):
                evs.append(ev)
        reasons = []
        for ev in evs:
            if ev["reason"] not in reasons:
                reasons.append(ev["reason"])
        matched_reason = None
        status = None
        if expected_codes:
            expected_hit = [r for r in reasons if r in expected_codes]
            if expected_hit:
                status = "detected_expected"
                matched_reason = expected_hit[0]
            elif reasons:
                status = "detected_other"
                matched_reason = reasons[0]
        else:
            if reasons:
                status = "detected_other"
                matched_reason = reasons[0]
        loaded_rows = run.loaded.get((dataset, xpt_row), [])
        loaded_altered = False
        loaded_how = None
        if status is None:
            loaded_altered, loaded_how = _loaded_altered(loaded_rows, schema, inst)
            if loaded_altered:
                status = "loaded_silently_with_altered_value"
            else:
                status = "not_detected"
        rec = {
            "id": inst.get("id"),
            "kind": kind,
            "dataset": dataset,
            "xpt_row": xpt_row,
            "column": column,
            "site": inst.get("site"),
            "subject": inst.get("subject"),
            "raw_original": inst.get("raw_original"),
            "raw_injected": inst.get("raw_injected"),
            "expected_reason_codes": expected_codes,
            "status": status,
            "matched_reason": matched_reason,
            "detected_reasons": reasons,
            "row_loaded": bool(loaded_rows),
            "loaded_how": loaded_how,
            "expected_detection": inst.get("expected_detection"),
            "expected_outcome": inst.get("expected_outcome"),
        }
        results.append(rec)
        stats = by_kind.setdefault(
            kind,
            {
                "injected": 0,
                **{s: 0 for s in statuses},
                "by_expected_reason": {},
                "other_reason_codes": {},
            },
        )
        stats["injected"] += 1
        stats[status] += 1
        if status == "detected_expected":
            stats["by_expected_reason"][matched_reason] = stats["by_expected_reason"].get(matched_reason, 0) + 1
        if status == "detected_other":
            code = matched_reason or "UNKNOWN"
            stats["other_reason_codes"][code] = stats["other_reason_codes"].get(code, 0) + 1

    totals = {"injected": len(instances), **{s: 0 for s in statuses}}
    for stats in by_kind.values():
        for s in statuses:
            totals[s] += stats[s]
    score_doc = {
        "schema": "crucible.injected_score.v1",
        "injected": injected_path.name,
        "injected_schema": doc.get("schema"),
        "seed": doc.get("seed"),
        "rate": doc.get("rate"),
        "run": str(run_dir),
        "source_package": str(source_dir) if source_dir else None,
        "row_mapping": "rebuilt from source (canonical RAW bytes order, docs/04 §1.0.2)" if row_maps else "row_ordinal + 1 fallback",
        "by_kind": {k: by_kind[k] for k in (doc.get("kinds") or sorted(by_kind)) if k in by_kind},
        "totals": totals,
        "run_context": run.context,
        "warnings": warnings,
        "instances": results,
    }
    write_text(out_dir / "SCORE.json", json_text(score_doc, allow_float=True))
    write_text(out_dir / "SCORE.md", _score_markdown(score_doc))
    return score_doc


def _matches_column_for(evidence_col: str | None, target_cols: set[str], wildcard: bool, dataset: str) -> bool:
    if wildcard:
        return True
    if evidence_col in (None, "", "*"):
        return True
    if evidence_col in target_cols:
        return True
    if "." in evidence_col:
        ds, col = evidence_col.split(".", 1)
        if ds == dataset:
            return col in target_cols
        return False
    return False


def _score_markdown(doc: dict) -> str:
    lines = [
        "# Injected defects score",
        "",
        f"- Injected file: `{doc['injected']}` (seed {doc.get('seed')}, rate {doc.get('rate')})",
        f"- Run: `{doc['run']}`",
        f"- Row mapping: {doc['row_mapping']}",
        f"- Totals: {doc['totals']['injected']} injected; "
        f"{doc['totals']['detected_expected']} detected with expected code; "
        f"{doc['totals']['detected_other']} detected with another code; "
        f"{doc['totals']['not_detected']} not detected; "
        f"{doc['totals']['loaded_silently_with_altered_value']} loaded silently with altered value",
        "",
        "| kind | injected | expected | other | not detected | loaded silently altered |",
        "| --- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for kind, s in doc["by_kind"].items():
        lines.append(
            f"| `{kind}` | {s['injected']} | {s['detected_expected']} | {s['detected_other']} | "
            f"{s['not_detected']} | {s['loaded_silently_with_altered_value']} |"
        )
    t = doc["totals"]
    lines.append(
        f"| **total** | **{t['injected']}** | **{t['detected_expected']}** | **{t['detected_other']}** | "
        f"**{t['not_detected']}** | **{t['loaded_silently_with_altered_value']}** |"
    )
    ctx = doc.get("run_context") or {}
    lines += [
        "",
        "## Run artifacts",
        "",
        f"- pairs: {ctx.get('pairs')}, loaded B rows: {ctx.get('loaded_b_rows')}, "
        f"held rows: {ctx.get('held_rows')}, skipped rows: {ctx.get('skipped_rows')}",
        f"- outcome defects: {ctx.get('outcome_defects')}, event defects: {ctx.get('event_defects')}, "
        f"row decisions: {ctx.get('row_decisions')}",
        f"- rule effects by stage: {ctx.get('rule_effects_by_stage')}",
        f"- loss register: {ctx.get('loss_register')}",
    ]
    if doc.get("warnings"):
        lines += ["", "## Warnings", ""] + [f"- {w}" for w in doc["warnings"]]
    per_kind_reasons: dict[str, dict[str, int]] = {}
    for rec in doc.get("instances") or []:
        if rec["status"] == "detected_expected" and rec.get("matched_reason"):
            per_kind_reasons.setdefault(rec["kind"], {})
            r = rec["matched_reason"]
            per_kind_reasons[rec["kind"]][r] = per_kind_reasons[rec["kind"]].get(r, 0) + 1
    if per_kind_reasons:
        lines += ["", "## Matched expected reason codes", ""]
        for kind in sorted(per_kind_reasons):
            inner = ", ".join(f"`{r}` x{n}" for r, n in sorted(per_kind_reasons[kind].items()))
            lines.append(f"- `{kind}`: {inner}")
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m crucible_testdata.inject.score",
        description="Score INJECTED.json against the artifacts of an engine run.",
    )
    parser.add_argument("--injected", required=True, help="path to INJECTED.json")
    parser.add_argument("--run", required=True, help="directory of an engine run (with b/outcomes.json)")
    parser.add_argument("--out", default=None, help="output directory (default: directory of INJECTED.json)")
    parser.add_argument("--source", default=None, help="injected source package dir (default: <injected dir>/source)")
    args = parser.parse_args(argv)
    try:
        doc = score(Path(args.injected), Path(args.run), Path(args.out) if args.out else None,
                    Path(args.source) if args.source else None)
    except Exception as exc:  # noqa: BLE001
        print(f"score: {exc}", file=sys.stderr)
        return 1
    print(json_text({"out": str(Path(args.out) if args.out else Path(args.injected).parent),
                     "totals": doc["totals"],
                     "by_kind": {k: {"injected": v["injected"],
                                     "detected_expected": v["detected_expected"],
                                     "detected_other": v["detected_other"],
                                     "not_detected": v["not_detected"],
                                     "loaded_silently_with_altered_value": v["loaded_silently_with_altered_value"]}
                                 for k, v in doc["by_kind"].items()}}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
