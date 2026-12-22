"""Auditor 2 of GATE 3.2: the independent transformation (docs/04 §3.2,
docs/08 §2).

The auditor reads the extract of A, the plan, the rulepack, the template, the
design and the signed decisions of the run, applies the operations with its own
`ops.py` — it calls no Rust and reads no B — and writes the digests of B per
pair and per block. The engine compares them with its own; a difference in one
value makes GATE 3.2 refuse the run.

No value of A is ever written: the document carries identifiers, digests and
counts.
"""

from __future__ import annotations

import json
import os
import tomllib

from . import blake3
from . import canonical, design as design_mod, events as events_mod, rulepack as rulepack_mod
from .chain import PlainHasher
from .decisions import load_decisions
from .extract import Extract
from .hashes import b3
from .jcs import jcs
from .ops import Context, Tables
from .plan import load_plan
from .request import TransformRequest
from .transform import held_digest_of, result_reconciles, tranches_of, transform_pair

__all__ = ["AuditorError", "run_auditor", "build_request"]

AUDITOR_SCHEMA = "crucible.auditor2.v1"
IMPLEMENTATION = "verifier-py"


class AuditorError(ValueError):
    """The auditor cannot transform the run; the run is refused, never guessed."""


def _resolve(config_path: str, value: str) -> str:
    if os.path.isabs(value):
        return value
    return os.path.join(os.path.dirname(os.path.abspath(config_path)), value)


def _plain(path: str) -> str:
    """The extended-length form `\\\\?\\C:\\...` is accepted by the OS but not by
    every call; the verifier works on the plain form."""
    if isinstance(path, str) and path.startswith("\\\\?\\"):
        return path[4:]
    return path


def _read_json(path: str):
    with open(path, "rb") as handle:
        return json.loads(handle.read().decode("utf-8"))


def _study_binding_tables(path: str):
    """The tables a study declares in its bindings (docs/23 §2.1)."""
    value = _read_json(path)
    out = {}
    for name, key_field in (("visit_to_event", "legacy_event_oid"), ("visit_name_to_event", "pilot_visit")):
        rows = value.get(name)
        if not isinstance(rows, list):
            continue
        table = {}
        for row in rows:
            key = row.get(key_field)
            event = row.get("event")
            if isinstance(key, str) and isinstance(event, str):
                table[key] = event
        out[name] = table
    rows = value.get("visit_to_event")
    if isinstance(rows, list):
        table = {}
        for row in rows:
            name = row.get("pilot_visit")
            oid = row.get("legacy_event_oid")
            if isinstance(name, str) and isinstance(oid, str):
                table[name] = oid
        out["visit_name_to_legacy_oid"] = table
    return out


def _site_zones_of_bindings(path: str):
    value = _read_json(path)
    out = {}
    zones = value.get("site_time_zones")
    if isinstance(zones, dict):
        for site, zone in zones.items():
            if isinstance(zone, str) and zone.strip():
                out[site] = zone.strip()
    return out


def _site_zones_of_table(path: str):
    """`site -> IANA zone` of `sites.csv` (docs/23 §2.1)."""
    with open(path, "rb") as handle:
        text = handle.read().decode("utf-8")
    lines = [line for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n") if line]
    if not lines:
        return {}
    header = [column.strip() for column in lines[0].split(",")]
    if "site" not in header:
        raise AuditorError("sites: the table has no `site` column")
    out = {}
    for line in lines[1:]:
        fields = line.split(",")
        row = {}
        for index, column in enumerate(header):
            row[column] = fields[index].strip() if index < len(fields) else ""
        site = row.get("site", "")
        if not site:
            continue
        zone = row.get("tz", "").strip()
        if zone:
            out[site] = zone
    return out


def _carries_approved_addition(request) -> bool:
    def approved(entry) -> bool:
        review = entry.get("review") if isinstance(entry, dict) else None
        if not isinstance(review, dict):
            return False
        return review.get("decision") == "APPROVED"

    for key in ("items", "codelist_extensions", "new_forms"):
        entries = request.get(key)
        if isinstance(entries, list) and any(approved(entry) for entry in entries):
            return True
    return False


def _dropped_sources(template: dict):
    """The `<dataset>.<column>` sources the template drops as `INTENTIONAL_DROP`."""
    out = set()
    for exclusion in template.get("not_mapped") or []:
        if exclusion.get("reason_code") == "INTENTIONAL_DROP":
            out.add("%s.%s" % (exclusion.get("dataset"), exclusion.get("column")))
    return out


def build_request(
    config_path: str,
    run_dir: str,
    extract_dir: str,
    design_path=None,
    design_changes=None,
    applied_path=None,
):
    """The inputs of the transformation, exactly as the engine resolves them."""
    config_path = _plain(config_path)
    run_dir = _plain(run_dir)
    extract_dir = _plain(extract_dir)
    config = tomllib.loads(open(config_path, "rb").read().decode("utf-8"))
    study = config.get("study") or {}
    if not study:
        raise AuditorError("study: the configuration has no [study] section")

    rulepack_dir = None
    if study.get("rulepack"):
        rulepack_dir = _resolve(config_path, study["rulepack"])
    else:
        candidate = os.path.join(run_dir, "rulepack-from-seed")
        if os.path.isdir(candidate):
            rulepack_dir = candidate
    if rulepack_dir is None or not os.path.isdir(rulepack_dir):
        raise AuditorError("study: the rulepack of the run cannot be read")
    rulepack = rulepack_mod.load(rulepack_dir)

    template_path = _resolve(config_path, study["template"])
    template = _read_json(template_path)

    enums = dict(rulepack.enums or {})
    for name, table in (template.get("enums") or {}).items():
        enums[name] = dict(table)
    site_zones = {}
    if study.get("bindings"):
        bindings_path = _resolve(config_path, study["bindings"])
        for name, table in _study_binding_tables(bindings_path).items():
            enums[name] = table
        site_zones = _site_zones_of_bindings(bindings_path)
    if study.get("sites"):
        sites_path = _resolve(config_path, study["sites"])
        for site, zone in _site_zones_of_table(sites_path).items():
            site_zones.setdefault(site, zone)
    bindings_path = os.path.join(run_dir, "plan_bindings.json")
    if os.path.exists(bindings_path):
        for name, table in _read_json(bindings_path).items():
            enums[name] = dict(table)
    tables = Tables(enums=enums, parents_in_b={}, v_lookup={})

    resolved_design = design_path
    if resolved_design is None:
        resolved_design = _resolve(config_path, study["design"])
    resolved_design = _plain(resolved_design)
    design = design_mod.read_design_file(resolved_design)

    # A design change that is not applied yet and carries an approved addition
    # would change the design the engine transforms against; the auditor refuses
    # rather than transform against a design that is not the one in force.
    if design_changes is not None and applied_path is not None:
        applied = set()
        if os.path.exists(applied_path):
            applied = set(_read_json(applied_path))
        for name in sorted(os.listdir(design_changes)):
            if not name.endswith(".json"):
                continue
            request = _read_json(os.path.join(design_changes, name))
            change_id = request.get("change_id") or ""
            if change_id in applied:
                continue
            if _carries_approved_addition(request):
                raise AuditorError(
                    "study: the design change %s is not applied and the auditor does not "
                    "apply design changes; the engine must hand the design in force" % change_id
                )

    contract = design_mod.view_with_dropped(design, _dropped_sources(template))
    extract = Extract(extract_dir)
    plan = load_plan(os.path.join(run_dir, "plan.json"))
    decisions = load_decisions(run_dir)
    # The zone A declares, read from the manifest of the extract: a timestamp
    # with no offset and no zone of its own is interpreted in it (D12).
    source_zone = (extract.manifest.get("source") or {}).get("timezone")
    if not source_zone:
        raise AuditorError("study: the extract declares no time zone")
    context = Context(rulepack, tables, source_zone, site_zones, None)
    return TransformRequest(extract, plan, contract, design, context, None, decisions)


def _plan_hash(plan_document: dict) -> str:
    """`plan_hash`: the digest of the document without `pairs[].policies`,
    `pairs[].policy_hash` and `signature` (docs/20 §2, §0.1)."""
    value = json.loads(json.dumps(plan_document))
    value.pop("signature", None)
    for entry in value.get("objects") or []:
        for pair in entry.get("pairs") or []:
            pair.pop("policies", None)
            pair.pop("policy_hash", None)
    return b3(blake3.hash(jcs(value)))


def run_auditor(
    config_path: str,
    run_dir: str,
    extract_dir: str,
    design_path=None,
    design_changes=None,
    applied_path=None,
):
    """Transforms A into B and returns the document of Auditor 2."""
    request = build_request(
        config_path, run_dir, extract_dir, design_path, design_changes, applied_path
    )
    without_events = TransformRequest(
        request.extract,
        request.plan,
        request.contract,
        request.design,
        request.context,
        None,
        request.decisions,
    )
    table = events_mod.build_event_table(without_events)
    events_mod.apply_declarations(without_events, table)
    events_mod.apply_unscheduled(without_events, table)
    request.events = table

    rows_per_block = request.extract.rows_per_block
    pairs = []
    done = {}
    ok = True
    for name in request.plan.order:
        outcome = transform_pair(request, name, done)
        tranches = tranches_of(outcome, rows_per_block)
        totals = outcome.totals.as_json()
        # The verdict is computed from the auditor's own results, never a
        # constant (second audit item 13).
        if not result_reconciles(outcome):
            ok = False
        if sum(t["b_rows"] for t in tranches) != totals["b_rows"]:
            ok = False
        if sum(t["b_cells"] for t in tranches) != totals["b_cells"]:
            ok = False
        pairs.append(
            {
                "pair": outcome.pair,
                "rows_digest": outcome.rows_digest,
                "held_digest": held_digest_of(outcome),
                "totals": totals,
                "by_profile": dict(outcome.by_profile),
                "tranches": tranches,
            }
        )
    return {
        "schema": AUDITOR_SCHEMA,
        "auditor": "auditor2",
        "implementation": IMPLEMENTATION,
        "unicode_declared": "18.0.0",
        "unicode_interpreter": canonical.UNICODE_VERSION,
        "extract_hash": request.extract.manifest.get("extract_hash", ""),
        "plan_hash": _plan_hash(request.plan.plan),
        "pairs": pairs,
        "verdict": "PASS" if ok else "FAIL",
    }


def write_document(document: dict, path: str) -> None:
    """Writes the document of Auditor 2 deterministically and atomically."""
    payload = json.dumps(document, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    data = payload.encode("utf-8") + b"\n"
    temporary = path + ".tmp"
    with open(temporary, "wb") as handle:
        handle.write(data)
        handle.flush()
        os.fsync(handle.fileno())
    os.replace(temporary, path)


def digest_of_document(document: dict) -> str:
    """The digest of the document, over its canonical form."""
    return b3(blake3.hash(jcs(document)))
