"""``EXPECTED.json`` scaffolding (docs/25 §8.2).

The golden outcomes come from the generator (or an independent oracle), never from CRUCIBLE.
These helpers only give the agreed shape; each set fills the parts that apply to it and may add
set-specific sections (V_vault adds ``design`` and ``vault``).

Cells are identified by ``(dataset, xpt_row, column)``: the generator's own coordinates. ``xpt_row``
is 1-based, as in ``inspect.db``.
"""

from __future__ import annotations

from pathlib import Path
from typing import Iterable

from .determinism import write_json

PROFILES = ("T1", "T2", "T3", "T4", "T5")
FINAL_ROW_STATUSES = ("LOADED_CREATED", "HELD", "DEST_REJECTED", "NOT_SENT", "ARCHIVED_ONLY")
READBACK_KEYS = ("equal", "READBACK_MISMATCH", "RULE_EFFECT", "DEST_REJECTED", "HELD", "only_in_v",
                 "system_queries")
PACKAGE_LEVELS = ("subjects", "events_occurred", "events_dno", "forms", "item_groups", "item_values")


def profile_counts(**kw: int) -> dict:
    return {p: int(kw.get(p, 0)) for p in PROFILES}


def final_row_status_counts(**kw: int) -> dict:
    return {s: int(kw.get(s, 0)) for s in FINAL_ROW_STATUSES}


def pair_entry(source: str, form: str | None, rows: int, profile: dict | None = None, t6: int = 0,
               final_row_status: dict | None = None) -> dict:
    """Counts for one (source dataset, form) pair (docs/23 §2.1)."""
    return {
        "source": source,
        "form": form,
        "rows": rows,
        "profile": profile or profile_counts(),
        "t6": t6,
        "final_row_status": final_row_status or final_row_status_counts(),
    }


def cell(dataset: str, xpt_row: int, column: str) -> dict:
    return {"dataset": dataset, "xpt_row": xpt_row, "column": column}


def defect_entry(defect_id: str, cells: Iterable[dict], reason_code: str | None, profile: str | None,
                 decision: str | None, final_row_status: str | None, **extra) -> dict:
    d = {
        "id": defect_id,
        "cells": list(cells),
        "reason_code": reason_code,
        "profile": profile,
        "decision": decision,
        "final_row_status": final_row_status,
    }
    d.update(extra)
    return d


def new_expected(set_name: str, design_sha256: str) -> dict:
    """The §8.2 skeleton with every section present and zero/empty."""
    return {
        "set": set_name,
        "design_sha256": design_sha256,
        "source": {
            "datasets": {},
            "odm": {"item_data": 0, "audit_records": 0, "signatures": 0},
            "queries": {"threads": 0, "messages": 0},
            "attributes": 0,
        },
        "gate1": {"stops": [], "duplicate_rows": 0},
        "pairs": [],
        "manual_review_count": 0,
        "patterns": [],
        "defects": [],
        "exclusion_register": {"entries": 0, "by_reason": {}},
        "queries": {"carried": 0, "not_transferable": 0},
        "audit_archive": {"audit_records": 0, "gaps": 0},
        "package": {"per_level": {k: 0 for k in PACKAGE_LEVELS}},
        "readback": {k: 0 for k in READBACK_KEYS},
        "inject_files": [],
        "variants": {},
    }


def write_expected(set_root: Path, expected: dict) -> None:
    write_json(Path(set_root) / "EXPECTED.json", expected)
