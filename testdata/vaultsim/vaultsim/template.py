"""Template schema of a ``sink_edc_migrator_package`` as vaultsim reads it (docs/23 §5.1).

The vendor's Migrator CSV template columns are not public (I16, ⚠️). vaultsim therefore declares
its own **versioned template schema** (``TEMPLATE_VERSION``), derived from the design, and
CRUCIBLE's sink must write with the same schema version for the test double (docs/25 §2.9).
Column names are CRUCIBLE's logical names (docs/23 §5.1 table "Logical content").

Package layout::

    <package>/
      crucible_manifest.json      optional for vaultsim (study is checked when present)
      data/<FORM>.csv             one per form definition present in the load
      data/events.csv             required when any form file is present
      data/queries.csv            optional
      data/attributes.csv         optional
      mapping/                    ignored by vaultsim

Per-form CSV (one row per item-group record)::

    site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq,
    <ITEM> for every non-derived item of the form's item groups in design order,
        followed by <ITEM>__UNIT right after each unit item,
    source_system, source_id, source_user, source_type, source_created

Derived items (``derived_by`` set) have no column: a migration never writes them (docs/25 §2.3).
An empty cell means "no value". Every file is UTF-8 (no BOM), comma separated, RFC 4180.
"""

from __future__ import annotations

import csv
import hashlib
import io
import json
from pathlib import Path
from typing import Iterable, Mapping

from .db import PROVENANCE
from .design import Design

TEMPLATE_VERSION = "crucible-vaultsim-template/1"
KEY_COLUMNS = ["site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
               "item_group", "item_group_seq"]
UNIT_SUFFIX = "__UNIT"
EVENTS_COLUMNS = ["site", "subject", "event_group", "event_group_seq", "event", "event_date", "did_not_occur",
                  "dno_reason", *PROVENANCE]
QUERIES_COLUMNS = ["query_id", "level", "site", "subject", "event_group", "event_group_seq", "event", "form",
                   "form_seq", "item_group", "item_group_seq", "item", "msg_seq", "status", "text", "time_local"]
ATTRIBUTES_COLUMNS = ["level", "site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                      "item_group", "item_group_seq", "item", "attribute", "value"]
ATTRIBUTE_NAMES = ("ILB", "ILB_REASON", "DMR", "SDV", "FREEZE", "LOCK", "ESIG")


def item_columns(design: Design, form: str) -> list[str]:
    f = design.form(form)
    cols: list[str] = []
    for ig in f.item_groups:
        for it in ig.items:
            if it.derived_by:
                continue
            cols.append(it.name)
            if it.type == "unit":
                cols.append(it.name + UNIT_SUFFIX)
    return cols


def form_columns(design: Design, form: str) -> list[str]:
    return KEY_COLUMNS + item_columns(design, form) + list(PROVENANCE)


def template_schema(design: Design) -> dict:
    files = {f"data/{f.name}.csv": form_columns(design, f.name) for f in design.forms}
    files["data/events.csv"] = EVENTS_COLUMNS
    files["data/queries.csv"] = QUERIES_COLUMNS
    files["data/attributes.csv"] = ATTRIBUTES_COLUMNS
    return {"version": TEMPLATE_VERSION, "files": dict(sorted(files.items()))}


def template_hash(design: Design) -> str:
    text = json.dumps(template_schema(design), sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _csv_bytes(header: list[str], rows: Iterable[Mapping]) -> tuple[bytes, int]:
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(header)
    n = 0
    for r in rows:
        unknown = set(r) - set(header)
        if unknown:
            raise ValueError(f"unknown column(s) {sorted(unknown)}")
        w.writerow(["" if r.get(c) is None else r.get(c) for c in header])
        n += 1
    return buf.getvalue().encode("utf-8"), n


def write_package(pkg_dir: Path, design: Design, forms: Mapping[str, Iterable[Mapping]] | None = None,
                  events: Iterable[Mapping] | None = None, queries: Iterable[Mapping] | None = None,
                  attributes: Iterable[Mapping] | None = None, study: str | None = None) -> dict:
    """Write a package in the template schema (rows are dicts keyed by column name; missing
    columns are empty). Returns the manifest written to ``crucible_manifest.json``.

    Intended for tests and for generators that need an "ideal CRUCIBLE package" to load; the
    real package is written by CRUCIBLE's ``sink_edc_migrator_package``."""
    pkg_dir = Path(pkg_dir)
    data = pkg_dir / "data"
    data.mkdir(parents=True, exist_ok=True)
    files = []

    def put(name: str, header: list[str], rows, role: str, form: str | None):
        b, n = _csv_bytes(header, rows)
        (data / name).write_bytes(b)
        files.append({"path": f"data/{name}", "role": role, "form": form, "rows": n, "bytes": len(b),
                      "sha256": hashlib.sha256(b).hexdigest()})

    for fname in sorted(forms or {}):
        put(f"{fname}.csv", form_columns(design, fname), forms[fname], "form_data", fname)
    if events is not None:
        put("events.csv", EVENTS_COLUMNS, events, "events", None)
    if queries is not None:
        put("queries.csv", QUERIES_COLUMNS, queries, "queries", None)
    if attributes is not None:
        put("attributes.csv", ATTRIBUTES_COLUMNS, attributes, "attributes", None)
    manifest = {
        "schema": "crucible.migrator_package.v1",
        "study": study or design.study,
        "template_schema": {"version": TEMPLATE_VERSION, "sha256": template_hash(design)},
        "files": sorted(files, key=lambda f: f["path"]),
    }
    (pkg_dir / "crucible_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8",
                                                     newline="\n")
    return manifest
