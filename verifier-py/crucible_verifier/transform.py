"""The transformation of the extract into B, in the casebook model (docs/04
§3.2, §3.3, §3.8; docs/21 §0.6).

One row of B is **one item group occurrence of one form**, with its full
structural key and its items. The transformation is a pure function of the
extract, the compiled plan, the rulepack and the tables: both auditors recompute
it and must obtain the same bytes.

No value of A reaches a log, an error or a panic: a defect carries a column, a
target, a reason code and a sentence.
"""

from __future__ import annotations

import zlib
from sys import intern

from . import blake3
from . import events as events_mod
from .canonical import RawValue, raw_encode
from .chain import (
    CODELIST_CODE_UNKNOWN,
    DUPLICATE_ROW,
    ENCODING_INVALID,
    HIERARCHY_INCOMPLETE,
    KEY_CONFLICT,
    LENGTH_EXCEEDED,  # noqa: F401
    ORPHAN_REFERENCE,
    OUT_OF_RANGE,
    PLAN_INADEQUATE,
    TYPE_MISMATCH,
    Defect,
    REQUIRED_MISSING,
    PlainHasher,
    as_entered_text,
    content_digest_of,
    corrected_columns_of,
    date_bounds,
    group_repeats_of,
    hex_bytes,
    is_canonical_number,
    item_target_of,
    legacy_identity_of_pair,
    natural_key_of,
    ops_with_date_rule,
    parse_iso_date_days,
    range_violation,
    raw_digest_of,
    raw_text,
    row_site_of,
    run_mapping,
    sort_value_of,
    sort_value_of_float,
    structural_components,
    structural_ordinal,
    subject_shape,
    syntactic_reason,
    violates_contract,
    wire_encode,
)
from .events import legacy_identity_of, resolve, unscheduled_member
from .extract import RowWalk
from .hashes import b3
from .jcs import jcs
from .ops import Context, Op, initial_value

__all__ = ["Draft", "PairOutcome", "tranches_of", "transform_object", "transform_pair"]

ARROW = "\u2192"
MAX_POSITION = (1 << 64) - 1

LEGACY_COLUMNS = (
    ("SITEID", "__legacy_site"),
    ("SUBJID", "__legacy_subject"),
    ("EVENTOID", "__legacy_event_oid"),
    ("EVENTSEQ", "__legacy_event_seq"),
    ("FORMOID", "__legacy_form_oid"),
    ("FORMSEQ", "__legacy_form_seq"),
    ("IGOID", "__legacy_ig_oid"),
    ("IGSEQ", "__legacy_ig_seq"),
    ("RECORDID", "__legacy_record_id"),
    # The accession number of a central-lab transfer: the Source ID of a record
    # that carries no record id (docs/23 §6.4, H-263).
    ("ACCSNUM", "__legacy_accession"),
)


def _bare(qualified: str) -> str:
    return qualified.rsplit(".", 1)[-1]


def _is_marker(initial) -> bool:
    return initial[0] == "needs_conversion" or (
        initial[0] == "error" and len(initial) == 2
    )


class Draft:
    """One row of B before its sequences are assigned."""

    __slots__ = (
        "row_ordinal",
        "items",
        "shadow",
        "defects",
        "soft_defects",
        "content_digest",
        "has_decision",
        "raw_order_values",
        "conflict_key",
        "multiplexed",
        "site",
        "subject",
        "event_group",
        "event",
        "item_group",
        "key_complete",
        "natural_key",
        "union_tag",
        "raw_digest",
        "order_values",
        "order_items",
        "order_floats",
        "order_numeric",
        "sequences",
        "pair_index",
        "event_group_seq",
        "form_seq",
        "item_group_seq",
        "event_resolved",
        "b_cells",
        "body",
    )

    def __init__(self):
        self.b_cells = 0
        self.body = None
        self.row_ordinal = 0
        self.items = {}
        self.shadow = {}
        self.defects = []
        self.soft_defects = []
        self.content_digest = ""
        self.has_decision = False
        self.raw_order_values = []
        self.conflict_key = ()
        self.multiplexed = False
        self.site = ""
        self.subject = ""
        self.event_group = ""
        self.event = ""
        self.item_group = ""
        self.key_complete = False
        self.natural_key = b""
        self.union_tag = ""
        self.raw_digest = ""
        self.order_values = {}
        self.order_items = {}
        self.order_floats = {}
        self.order_numeric = {}
        self.sequences = []
        self.pair_index = 0
        self.event_group_seq = 0
        self.form_seq = 0
        self.item_group_seq = 0
        self.event_resolved = False

    def clone(self) -> "Draft":
        other = Draft()
        other.b_cells = self.b_cells
        other.body = self.body
        other.row_ordinal = self.row_ordinal
        other.items = dict(self.items)
        other.shadow = dict(self.shadow)
        other.defects = list(self.defects)
        other.soft_defects = list(self.soft_defects)
        other.content_digest = self.content_digest
        other.has_decision = self.has_decision
        other.raw_order_values = list(self.raw_order_values)
        other.conflict_key = self.conflict_key
        other.multiplexed = self.multiplexed
        other.site = self.site
        other.subject = self.subject
        other.event_group = self.event_group
        other.event = self.event
        other.item_group = self.item_group
        other.key_complete = self.key_complete
        other.natural_key = self.natural_key
        other.union_tag = self.union_tag
        other.raw_digest = self.raw_digest
        other.order_values = dict(self.order_values)
        other.order_items = dict(self.order_items)
        other.order_floats = dict(self.order_floats)
        other.order_numeric = dict(self.order_numeric)
        other.sequences = self.sequences
        other.pair_index = self.pair_index
        other.event_group_seq = self.event_group_seq
        other.form_seq = self.form_seq
        other.item_group_seq = self.item_group_seq
        other.event_resolved = self.event_resolved
        return other


# What a packed draft no longer carries. Nothing writes to it.
_EMPTY: dict = {}


def pack_draft(draft: Draft, pair, kept_items) -> None:
    """Replaces the contents of a collected row by its canonical text.

    Only the key of the row and the verdict on it are still open when its pair
    has been read, so the rest of the row of B is written in its canonical form
    here, compressed, and `row_digest_of` puts the key in its place. The items a
    sequence rule reads (`kept_items`) stay. A row that already has a defect is
    held whatever follows: it has no row of B.
    """
    draft.site = intern(draft.site)
    draft.subject = intern(draft.subject)
    draft.event_group = intern(draft.event_group)
    draft.event = intern(draft.event)
    draft.item_group = intern(draft.item_group)
    if not draft.defects:
        head = jcs(
            {
                "b_id": "%s#%s:%d.0" % (pair.target, pair.table, draft.row_ordinal),
                "defects": [defect.as_json() for defect in draft.soft_defects],
                "items": draft.items,
            }
        )
        tail = jcs(
            {
                "multiplexed": draft.multiplexed,
                "profile": "T4" if draft.soft_defects else "T1",
                "shadow": draft.shadow,
            }
        )
        draft.body = (len(head), zlib.compress(head + tail, 1))
    draft.b_cells = len(draft.items)
    draft.items = {
        name: draft.items[name] for name in kept_items if name in draft.items
    } or _EMPTY
    draft.shadow = _EMPTY
    draft.order_values = draft.order_values or _EMPTY
    draft.order_floats = draft.order_floats or _EMPTY
    draft.order_numeric = draft.order_numeric or _EMPTY


def row_digest_of(draft: Draft, key: dict) -> str:
    """The digest of the row of B of a packed draft (`b_row_digest`): `key`
    sorts between `items` and `multiplexed`."""
    size, packed = draft.body
    text = zlib.decompress(packed)
    return b3(
        blake3.hash(
            b"".join((text[: size - 1], b',"key":', jcs(key), b",", text[size + 1 :]))
        )
    )


class Totals:
    """The control totals of a pair (docs/04 §3.4)."""

    __slots__ = (
        "a_rows",
        "a_cells",
        "b_rows",
        "b_cells",
        "held_rows",
        "skipped_rows",
        "profiles",
        "manual_review_count",
    )

    def __init__(self):
        self.a_rows = 0
        self.a_cells = 0
        self.b_rows = 0
        self.b_cells = 0
        self.held_rows = 0
        self.skipped_rows = 0
        self.profiles = {}
        self.manual_review_count = 0

    def as_json(self) -> dict:
        return {
            "a_rows": self.a_rows,
            "a_cells": self.a_cells,
            "b_rows": self.b_rows,
            "b_cells": self.b_cells,
            "held_rows": self.held_rows,
            "skipped_rows": self.skipped_rows,
            "profiles": dict(self.profiles),
            "manual_review_count": self.manual_review_count,
        }


class PairOutcome:
    """The outcome of transforming one pair.

    `rows` holds, per row of B and in order, what the tranches and the
    reconciliation need: `(row_ordinal, profile, number of items)`.
    """

    __slots__ = (
        "pair",
        "rows",
        "row_digests",
        "held",
        "skipped",
        "by_profile",
        "totals",
        "rows_digest",
    )

    def __init__(self, pair: str):
        self.pair = pair
        self.rows = []
        self.row_digests = []
        self.held = []
        self.skipped = []
        self.by_profile = {}
        self.totals = Totals()
        self.rows_digest = ""


def amendment_accepts(decisions, dataset: str, xpt_row: int, column: str) -> bool:
    if decisions is None:
        return False
    for amendment in decisions.amendments:
        if not isinstance(amendment, dict) or amendment.get("action") != "ACCEPT":
            continue
        cells = amendment.get("cells")
        if not isinstance(cells, list):
            continue
        for cell in cells:
            if not isinstance(cell, dict):
                continue
            if cell.get("dataset") != dataset or cell.get("xpt_row") != xpt_row:
                continue
            name = cell.get("column")
            if name is None or name == "*" or name == column:
                return True
    return False


def amendment_accepts_range(decisions, dataset: str, column: str, site: str) -> bool:
    """A signed `ACCEPT` by scope (dataset, column and, when named, sites): it
    covers the values of the column that are out of range, and nothing else."""
    if decisions is None:
        return False
    for amendment in decisions.amendments:
        if not isinstance(amendment, dict) or amendment.get("action") != "ACCEPT":
            continue
        scope = amendment.get("scope")
        if amendment.get("cells") is not None or not isinstance(scope, dict):
            continue
        if scope.get("dataset") != dataset:
            continue
        if scope.get("column") != column and column not in (scope.get("columns") or []):
            continue
        sites = list(scope.get("sites") or [])
        if scope.get("site") is not None:
            sites.append(scope["site"])
        if not sites or site in sites:
            return True
    return False


def supplemental_source_key(pair, object_, row) -> str:
    """The source key of a row for `SUPPSRCKEY`: the RAW text of the columns
    of the pair's natural key, joined with `|`; the `row_ordinal` when the
    dataset declares no usable key column (H-266)."""
    names = object_.names
    parts = []
    for key in pair.natural_key or []:
        bare = _bare(key)
        if bare in names:
            ordinal = names.index(bare)
            parts.append(raw_text(row.cells[ordinal]) if ordinal < len(row.cells) else "")
    if not parts:
        return str(row.row_ordinal)
    return "|".join(parts)


def supplemental_reason_of(table: str, decision) -> str:
    """Validates a `LOAD_SUPPLEMENTAL` decision: its mandatory reason code and
    reference (H-266)."""
    reason = decision.supplemental_reason()
    if reason is None:
        raise ValueError(
            "gate3: LOAD_SUPPLEMENTAL on %s.%d needs a reason_code and a reference"
            % (table, decision.xpt_row)
        )
    return reason


def _cell_is_empty(cell) -> bool:
    """The emptiness of a RAW cell, as `gate2::triage::is_empty_cell`."""
    kind = cell[0]
    if kind == "null":
        return True
    if kind == "text":
        return cell[1].strip() == ""
    return False


def _reads_column(pair, name: str) -> bool:
    for column in pair.columns:
        for source in column.sources:
            if _bare(source) == name:
                return True
    return False


def loaded_by_another_form(request, pair, names, row) -> bool:
    """Proves a `SKIP` of a row in one form only: every cell this form would
    read is empty, or another form of the same dataset reads it and loads the
    row (docs/04 §3.5, H-250)."""
    others = [
        other
        for other in request.plan.pairs.values()
        if other.table == pair.table and other.target != pair.target
    ]
    if request.decisions is not None:
        others = [
            other
            for other in others
            if not (
                (decision := request.decisions.row_in_form(
                    other.table, other.target, row.read_seq
                ))
                is not None
                and decision.action in ("SKIP", "SPONSOR_DECLINED", "LOAD_SUPPLEMENTAL")
            )
        ]
    if not others:
        return False
    for index, name in enumerate(names):
        if index >= len(row.cells):
            break
        if not _reads_column(pair, name):
            continue
        if _cell_is_empty(row.cells[index]):
            continue
        if not any(_reads_column(other, name) for other in others):
            return False
    return True


def prove_skips(request, object_, to_prove, kept_out) -> None:
    """Proves every `SKIP` on the rows themselves (docs/04 §3.5, H-250): a row
    is left out as `NO_INFORMATION` only when every cell of it is empty, or
    another row that is kept holds the same value in every cell."""
    if not to_prove:
        return
    unproven = {
        ordinal: cells
        for ordinal, cells in to_prove
        if not all(_cell_is_empty(cell) for cell in cells)
    }
    if not unproven:
        return
    for row in RowWalk(request.extract, object_):
        if row.row_ordinal in kept_out:
            continue
        cells = [raw_encode(cell) for cell in row.cells]
        for ordinal in [key for key, value in unproven.items() if value == cells]:
            del unproven[ordinal]
        if not unproven:
            return
    ordinals = ", ".join(str(ordinal) for ordinal in sorted(unproven))
    raise ValueError(
        "gate3: SKIP refused on %s: the rows %s carry information that no loaded "
        "row repeats" % (object_.name, ordinals)
    )


def collect_drafts(request, pair, pair_index: int):
    """Reads the rows of one pair and evaluates every mapping, without
    numbering."""
    object_ = request.extract.object(pair.table)
    if object_ is None:
        raise ValueError("gate3: the object %s is not in the extract" % pair.table)
    contract_object = request.contract.object(pair.target)
    names = object_.names

    def ordinal_of(qualified: str):
        bare = _bare(qualified)
        return names.index(bare) if bare in names else None

    prepared = []
    for column in pair.columns:
        ordinals = []
        for source in column.sources:
            ordinal = ordinal_of(source)
            if ordinal is not None:
                ordinals.append(ordinal)
        prepared.append((column, ordinals))

    source_target = {}
    for column, _ordinals in prepared:
        for source in column.sources:
            bare = _bare(source)
            if bare not in source_target:
                source_target[bare] = column.targets[0] if column.targets else ""
    natural_key_ordinals = []
    for source in pair.natural_key:
        ordinal = ordinal_of(source)
        if ordinal is not None:
            natural_key_ordinals.append(ordinal)

    # The accession number of the laboratory is left out of the conflict key: a
    # repeated sample has another number and claims the same place.
    conflict_ordinals = [
        ordinal
        for ordinal in natural_key_ordinals
        if object_.columns[ordinal]["name"] != "ACCSNUM"
    ] or natural_key_ordinals

    sequences = (pair.structure or {}).get("sequences") or []
    # `order_by` names a source column or an item: an item is read through the
    # columns that feed it.
    order_ordinals = []
    for rule in sequences:
        for entry in rule.get("order_by") or []:
            ordinal = ordinal_of(entry)
            if ordinal is not None:
                order_ordinals.append(ordinal)
                continue
            for column in pair.columns:
                if entry in column.targets:
                    order_ordinals.extend(
                        found
                        for found in map(ordinal_of, column.sources)
                        if found is not None
                    )
    supplemental_scope = pair.row_scope == "decided_supplemental"
    has_explicit = any(column.explicit for column in pair.columns)
    # `order_by` names an INTERP input: only the columns a sequence rule of the
    # pair names are kept per row (a table of a million rows must not carry a
    # map of every column per row).
    order_columns = set()
    for rule in sequences:
        for source in rule.get("order_by") or []:
            order_columns.add(_bare(source))
    # The items the numbering reads from a row (`number_level`).
    kept_items = set()
    for rule in sequences:
        kept_items.update(_bare(source) for source in rule.get("order_by") or [])
        if rule.get("design_order") is not None:
            kept_items.add(rule["design_order"])
    date_rule_ids = [
        rule.id for rule in request.context.rulepack.rules if rule.class_ == "date"
    ]
    range_cache = {}

    def ranges_for(source, bare):
        key = (source, bare)
        cached = range_cache.get(key)
        if cached is None:
            cached = []
            for candidate in request.context.rulepack.ranges:
                column = candidate.get("column") or ""
                if ("." in column and column == source) or (
                    "." not in column and column == bare
                ):
                    cached.append(candidate)
            range_cache[key] = cached
        return cached

    date_checks = []
    for range_entry in request.context.rulepack.ranges:
        if range_entry.get("when") or date_bounds(range_entry) is None:
            continue
        column_spec = range_entry.get("column") or ""
        if "." in column_spec:
            dataset, column = column_spec.split(".", 1)
        else:
            dataset, column = pair.table, column_spec
        if dataset != pair.table or column in source_target or column not in names:
            continue
        low, high = date_bounds(range_entry)
        date_checks.append(
            ("%s.%s" % (pair.table, column), column, names.index(column), low, high)
        )
    drafts = []
    skipped = []
    decisions = request.decisions
    # A decision on a form the dataset does not feed decides nothing.
    if decisions is not None:
        for decision in decisions.row_decisions:
            if decision.dataset != pair.table or decision.form is None:
                continue
            if not any(
                other.table == pair.table and other.target == decision.form
                for other in request.plan.pairs.values()
            ):
                raise ValueError(
                    "gate3: the decision on %s.%d names the form %s, which %s does not feed"
                    % (pair.table, decision.xpt_row, decision.form, pair.table)
                )
    to_prove = []
    loaded_elsewhere = set()
    for row in RowWalk(request.extract, object_):
        decision = None
        if decisions is not None:
            decision = decisions.row_in_form(pair.table, pair.target, row.read_seq)
        raw_supplemental = False
        if supplemental_scope:
            if decision is not None and decision.action == "LOAD_SUPPLEMENTAL":
                supplemental_reason_of(pair.table, decision)
                raw_supplemental = True
            elif not has_explicit:
                # A row outside the scope adds nothing to this pair (H-266).
                continue
        else:
            chosen = None
            if decision is not None and decision.action == "LOAD_SUPPLEMENTAL":
                chosen = decision
            elif decisions is not None:
                chosen = decisions.load_supplemental_at(pair.table, row.read_seq)
            if chosen is not None:
                supplemental_reason_of(pair.table, chosen)
                skipped.append(
                    {
                        "pair": pair.pair,
                        "row_ordinal": row.row_ordinal,
                        "outcome": "LOADED_SUPPLEMENTAL",
                        "reason": chosen.reason_code,
                        "sponsor_signoff": chosen.sponsor_signoff
                        if chosen.sponsor_signoff is not None
                        else chosen.reference,
                    }
                )
                continue
        if decision is not None:
            if decision.record_id is not None and "RECORDID" in names:
                ordinal = names.index("RECORDID")
                actual = raw_text(row.cells[ordinal]) if ordinal < len(row.cells) else ""
                if actual != decision.record_id:
                    raise ValueError(
                        "gate3: the decision on %s.%d names the record %s, and the row of "
                        "that index carries %s"
                        % (pair.table, decision.xpt_row, decision.record_id, actual)
                    )
            if decision.action in ("SKIP", "SPONSOR_DECLINED"):
                if decision.action == "SKIP":
                    if decision.form is not None and loaded_by_another_form(
                        request, pair, names, row
                    ):
                        loaded_elsewhere.add(row.row_ordinal)
                    else:
                        to_prove.append(
                            (row.row_ordinal, [raw_encode(cell) for cell in row.cells])
                        )
                skipped.append(
                    {
                        "pair": pair.pair,
                        "row_ordinal": row.row_ordinal,
                        "outcome": "NO_INFORMATION"
                        if decision.action == "SKIP"
                        else "SPONSOR_DECLINED",
                        "reason": decision.reason_code,
                        "sponsor_signoff": decision.sponsor_signoff,
                    }
                )
                continue
        corrected = row.clone() if decision is not None else row
        if decision is not None and not supplemental_scope:
            for key, value in decision.value.items():
                ordinal = structural_ordinal(pair, object_, key)
                if ordinal is not None and ordinal < len(corrected.cells):
                    corrected.cells[ordinal] = RawValue("text", value)

        draft = Draft()
        draft.row_ordinal = row.row_ordinal
        draft.union_tag = pair.union_tag
        draft.sequences = sequences
        draft.pair_index = pair_index
        draft.order_items = source_target
        draft.content_digest = content_digest_of(row)
        draft.has_decision = decision is not None
        draft.raw_order_values = [
            raw_text(row.cells[ordinal]) if ordinal < len(row.cells) else ""
            for ordinal in order_ordinals
        ]
        draft.conflict_key = tuple(
            raw_encode(row.cells[ordinal])
            for ordinal in conflict_ordinals
            if ordinal < len(row.cells)
        )
        draft.shadow["__src_object"] = object_.name
        draft.shadow["__src_row"] = str(row.row_ordinal)
        draft.shadow["__src_idx"] = "0"
        for column_name, shadow_name in LEGACY_COLUMNS:
            if column_name in names:
                ordinal = names.index(column_name)
                if ordinal < len(row.cells):
                    text = raw_text(row.cells[ordinal])
                    if text:
                        draft.shadow[shadow_name] = text

        site = row_site_of(pair, corrected, object_, request.context)
        base_context = request.context
        row_context = Context(
            base_context.rulepack,
            base_context.tables,
            base_context.source_zone,
            base_context.site_zones,
            site,
        )

        if raw_supplemental:
            for ordinal, column in enumerate(object_.columns):
                if ordinal < len(row.cells):
                    cell = row.cells[ordinal]
                    text = raw_text(cell)
                    if text:
                        draft.items[column["name"]] = text
                    draft.shadow["__src_" + column["letter"]] = hex_bytes(raw_encode(cell))
            if decision is not None:
                draft.items["SUPPREASON"] = supplemental_reason_of(pair.table, decision)
            draft.items["SUPPSRCKEY"] = supplemental_source_key(pair, object_, row)
        range_checks = []
        for column, ordinals in prepared:
            if raw_supplemental:
                continue
            if supplemental_scope and not column.explicit:
                continue
            inputs = [row.cells[ordinal] for ordinal in ordinals if ordinal < len(row.cells)]
            for ordinal in ordinals:
                if ordinal < len(row.cells):
                    letter = object_.letter(ordinal)
                    draft.shadow["__src_" + letter] = hex_bytes(raw_encode(row.cells[ordinal]))
            rule = None
            if decisions is not None and column.sources:
                bare = _bare(column.sources[0])
                rule = decisions.date_rule(pair.table, bare, site or "")
            ops = ops_with_date_rule(column.ops, rule)
            values, reasons = run_mapping(ops, inputs, row_context)
            if column.explodes:
                draft.multiplexed = True
            if not column.sources:
                draft.shadow["__src_constant"] = "1"
            if len(values) != len(column.targets):
                draft.defects.append(
                    Defect(
                        column.sources[0] if column.sources else "",
                        column.targets[0] if column.targets else "",
                        PLAN_INADEQUATE,
                    )
                )
                continue
            for target, value in zip(column.targets, values):
                unit = target.endswith(":unit")
                field_name = target[: -len(":unit")] if unit else target
                base = None
                if contract_object is not None:
                    base = contract_object.fields.get(field_name)
                if unit:
                    field = None
                    if base is not None and base.unit_field and contract_object is not None:
                        field = contract_object.fields.get(base.unit_field)
                    if field is None:
                        field = base
                else:
                    field = base
                kind = value[0]
                if kind == "error":
                    reason = reasons[0] if reasons else PLAN_INADEQUATE
                    if reason == "PICKLIST_VALUE_ABSENT" and (
                        unit
                        or (
                            field is not None
                            and field.data_type in ("codelist", "unit_codelist")
                        )
                    ):
                        reason = CODELIST_CODE_UNKNOWN
                    draft.defects.append(
                        Defect(
                            column.sources[0] if column.sources else "",
                            target,
                            reason,
                        )
                    )
                elif kind == "null":
                    pass
                else:
                    reason = violates_contract(value, field, unit)
                    if reason is not None:
                        draft.defects.append(
                            Defect(
                                column.sources[0] if column.sources else "",
                                target,
                                reason,
                            )
                        )
                        continue
                    if column.sources:
                        range_checks.append((column.sources[0], target, value))
                    entered = None if unit else as_entered_text(ops, inputs, row_context, value)
                    text = entered if entered is not None else wire_encode(value, field, unit)
                    if text is not None:
                        draft.items[target] = text
                    elif kind in ("reference", "list", "binary"):
                        draft.defects.append(
                            Defect(
                                column.sources[0] if column.sources else "",
                                target,
                                TYPE_MISMATCH,
                            )
                        )

        orphans = [
            key
            for key in draft.items
            if key.endswith(":unit") and key[: -len(":unit")] not in draft.items
        ]
        for key in orphans:
            del draft.items[key]

        if decision is not None and not supplemental_scope:
            for key, value in decision.value.items():
                target = item_target_of(pair, key)
                if target is None:
                    continue
                draft.items[target] = value
                draft.defects = [defect for defect in draft.defects if defect.target != target]

        corrected_columns = (
            set() if supplemental_scope else corrected_columns_of(pair, decision)
        )

        # Declared ranges on the mapped values: soft rules (T4) that the row
        # carries in B, or resolved by a signed ACCEPT amendment.
        for source, target, value in range_checks:
            bare = _bare(source)
            if bare in corrected_columns:
                continue
            unit_code = draft.items.get(target + ":unit")
            reason = range_violation(
                ranges_for(source, bare),
                source,
                bare,
                value,
                unit_code,
                (names, row.cells),
            )
            if (
                reason is not None
                and not amendment_accepts(decisions, pair.table, row.read_seq + 1, bare)
                and not amendment_accepts_range(decisions, pair.table, bare, site or "")
            ):
                if not any(
                    defect.column == source
                    and defect.target == target
                    and defect.reason == reason
                    for defect in draft.soft_defects
                ):
                    draft.soft_defects.append(Defect(source, target, reason))
        # Syntactic defects of any text cell of the source row.
        for ordinal, column_def in enumerate(object_.columns):
            if ordinal >= len(row.cells):
                continue
            cell = row.cells[ordinal]
            if (
                cell[0] != "text"
                or cell[1] == ""
                or raw_supplemental
                or column_def["name"] in corrected_columns
                or amendment_accepts(decisions, pair.table, row.read_seq + 1, column_def["name"])
            ):
                continue
            reason = syntactic_reason(cell[1])
            if reason is not None:
                qualified = "%s.%s" % (pair.table, column_def["name"])
                if not any(
                    defect.column == qualified and defect.reason == reason
                    for defect in draft.soft_defects
                ):
                    draft.soft_defects.append(Defect(qualified, column_def["name"], reason))
        # Date columns with a declared date range that no mapping of this pair
        # carries are validated on their RAW text.
        if date_rule_ids:
            for qualified, column, ordinal, low, high in date_checks:
                if ordinal >= len(row.cells):
                    continue
                cell = row.cells[ordinal]
                if cell[0] != "text" or cell[1] == "":
                    continue
                policy_rule = (
                    decisions.date_rule(pair.table, column, site or "")
                    if decisions is not None
                    else None
                )
                op = Op(
                    {
                        "op": "parse_date",
                        "rules": [policy_rule] if policy_rule else list(date_rule_ids),
                        "partial": "un",
                    }
                )
                values, reasons = run_mapping([op], [cell], row_context)
                reason = None
                if reasons:
                    reason = reasons[0]
                else:
                    days = None
                    if values and values[0][0] == "date":
                        days = values[0][1]
                    elif values and values[0][0] == "text":
                        days = parse_iso_date_days(values[0][1])
                    if days is not None and (
                        (low is not None and days < low)
                        or (high is not None and days > high)
                    ):
                        reason = OUT_OF_RANGE
                if reason is not None:
                    if not any(
                        defect.column == qualified and defect.reason == reason
                        for defect in draft.defects
                    ):
                        draft.defects.append(Defect(qualified, column, reason))

        # Required source columns declared by the human (required.toml).
        for required in getattr(request.context.rulepack, "required", []) or []:
            if "." in required:
                dataset, column = required.split(".", 1)
            else:
                dataset, column = pair.table, required
            if dataset != pair.table or column not in names:
                continue
            ordinal = names.index(column)
            if ordinal >= len(row.cells) or column in corrected_columns:
                continue
            if raw_text(row.cells[ordinal]).strip() == "":
                qualified = "%s.%s" % (pair.table, column)
                if not any(
                    defect.column == qualified and defect.reason == REQUIRED_MISSING
                    for defect in draft.defects
                ):
                    draft.defects.append(Defect(qualified, column, REQUIRED_MISSING))

        # A required item with no value holds its row (docs/05 §1.6.2); an item
        # the target computes is not the migration's to fill.
        if contract_object is not None:
            for column in pair.columns:
                for target in column.targets:
                    field = None
                    if not target.endswith(":unit"):
                        field = contract_object.fields.get(target)
                    if (
                        field is not None
                        and field.required
                        and not field.derived
                        and target not in draft.items
                        and not any(defect.target == target for defect in draft.defects)
                    ):
                        draft.defects.append(
                            Defect(
                                column.sources[0] if column.sources else "",
                                target,
                                REQUIRED_MISSING,
                            )
                        )

        key, missing = structural_components(pair, corrected, object_, row_context)
        policy = decisions.unscheduled() if decisions is not None else None
        placed_by_policy = False
        if (
            missing
            and all(entry[0] in ("event", "event_group") for entry in missing)
            and key["site"]
            and key["subject"]
        ):
            if policy is not None and request.events is not None:
                instance = unscheduled_member(
                    request.events, policy, key["site"], key["subject"], pair.table, row.read_seq
                )
                if instance is not None:
                    key["event_group"] = instance.event_group
                    key["event"] = instance.event
                    draft.event_group_seq = instance.event_group_seq
                    placed_by_policy = True
        if missing and not placed_by_policy:
            name, column_name, reason = missing[0]
            draft.defects.append(Defect(column_name, name, reason))
            draft.key_complete = False
            draft.defects.append(Defect("", pair.target, HIERARCHY_INCOMPLETE))
        else:
            draft.site = key["site"]
            draft.subject = key["subject"]
            draft.event_group = key["event_group"]
            draft.event = key["event"]
            draft.item_group = key["item_group"]
            draft.key_complete = True
            if placed_by_policy:
                draft.event_resolved = True

        if draft.key_complete and not draft.event_resolved and request.events is not None:
            repeating, _max = group_repeats_of(request.design, draft.event_group)
            legacy = legacy_identity_of(
                legacy_identity_of_pair(pair),
                object_,
                corrected.cells,
                request.context.tables,
            )
            placement, instance = resolve(
                request.events,
                draft.site,
                draft.subject,
                draft.event_group,
                draft.event,
                repeating,
                legacy,
            )
            if placement == events_mod.FOUND:
                draft.event_group = instance.event_group
                draft.event = instance.event
                draft.event_group_seq = instance.event_group_seq
                draft.event_resolved = True
            else:
                placed = None
                if policy is not None:
                    placed = unscheduled_member(
                        request.events,
                        policy,
                        draft.site,
                        draft.subject,
                        pair.table,
                        row.read_seq,
                    )
                if placed is not None:
                    draft.event_group = placed.event_group
                    draft.event = placed.event
                    draft.event_group_seq = placed.event_group_seq
                    draft.event_resolved = True
                elif (
                    draft.event_group in request.events.fed_groups
                    or request.design.event_group(draft.event_group) is None
                    # A log form has no scheduled visit to miss, but its
                    # subject must exist in some event source.
                    or (
                        request.events.fed_by_source
                        and not request.events.instances_of(draft.site, draft.subject)
                    )
                ):
                    reason = (
                        ORPHAN_REFERENCE
                        if not request.events.instances_of(draft.site, draft.subject)
                        else HIERARCHY_INCOMPLETE
                    )
                    draft.defects.append(Defect("", pair.target, reason))

        key_cells = [
            row.cells[ordinal] for ordinal in natural_key_ordinals if ordinal < len(row.cells)
        ]
        draft.natural_key = natural_key_of(key_cells)
        draft.raw_digest = raw_digest_of(row)
        if order_columns:
            for ordinal, column in enumerate(object_.columns):
                name = column["name"]
                if name not in order_columns or ordinal >= len(row.cells):
                    continue
                cell = row.cells[ordinal]
                if name in source_target:
                    item = source_target[name]
                    text = draft.items.get(item, "")
                else:
                    initial = initial_value(cell)
                    if _is_marker(initial):
                        text = ""
                    else:
                        encoded = wire_encode(initial, None, False)
                        text = encoded if encoded is not None else ""
                draft.order_values[name] = text
                if name not in source_target:
                    initial = initial_value(cell)
                    draft.order_numeric[name] = (not _is_marker(initial)) and initial[0] in (
                        "integer",
                        "decimal",
                    )
                    if cell[0] == "float":
                        draft.order_floats[name] = cell[1]
        pack_draft(draft, pair, kept_items)
        drafts.append(draft)

    kept_out = {
        entry["row_ordinal"]
        for entry in skipped
        if entry["row_ordinal"] not in loaded_elsewhere
    }
    prove_skips(request, object_, to_prove, kept_out)
    return drafts, skipped


def number_level(
    drafts,
    level: str,
    rows_are_instances: bool,
    parent_of,
    level_of,
    repeats_of,
    numeric_item,
    codelist_position,
    set_sequence,
) -> None:
    """Numbers one level of the structural key (docs/21 §0.6)."""
    groups = {}
    for index, draft in enumerate(drafts):
        if draft.defects:
            continue
        key = (tuple(parent_of(draft)), level_of(draft))
        groups.setdefault(key, []).append(index)

    for key in sorted(groups):
        _parent, level_name = key
        indices = groups[key]
        repeating, max_repeats = repeats_of(level_name)
        if not repeating:
            if not rows_are_instances:
                for index in indices:
                    set_sequence(drafts[index], 1)
                continue
            indices = sorted(
                indices,
                key=lambda index: (drafts[index].natural_key, drafts[index].union_tag),
            )
            for position, index in enumerate(indices):
                if position == 0:
                    set_sequence(drafts[index], 1)
                else:
                    drafts[index].defects.append(Defect("", level_name, DUPLICATE_ROW))
            continue

        any_order = False
        for index in indices:
            for rule in drafts[index].sequences:
                if rule.get("level") == level and (
                    rule.get("order_by") or rule.get("design_order") is not None
                ):
                    any_order = True
                    break
            if any_order:
                break
        if not rows_are_instances and not any_order:
            for index in indices:
                set_sequence(drafts[index], 1)
            continue

        texts_by_column = {}
        for index in indices:
            draft = drafts[index]
            rule = None
            for candidate in draft.sequences:
                if candidate.get("level") == level:
                    rule = candidate
                    break
            if rule is None:
                continue
            for source in rule.get("order_by") or []:
                bare = _bare(source)
                texts_by_column.setdefault(bare, []).append(draft.order_values.get(bare, ""))

        def column_is_numeric(bare: str) -> bool:
            texts = texts_by_column.get(bare)
            if texts is None:
                return False
            any_value = False
            for text in texts:
                if text == "":
                    continue
                any_value = True
                if not is_canonical_number(text):
                    return False
            return any_value

        rows = []
        for index in indices:
            draft = drafts[index]
            rule = None
            for candidate in draft.sequences:
                if candidate.get("level") == level:
                    rule = candidate
                    break
            base = []
            if rule is not None:
                for source in rule.get("order_by") or []:
                    bare = _bare(source)
                    item = draft.order_items.get(bare)
                    if item is not None:
                        numeric = numeric_item(item) or column_is_numeric(bare)
                    else:
                        numeric = draft.order_numeric.get(bare, False) or column_is_numeric(bare)
                    if bare in draft.order_values:
                        text = draft.order_values[bare]
                    else:
                        text = draft.items.get(bare, "")
                    if bare in draft.order_floats:
                        base.append(sort_value_of_float(draft.order_floats[bare]))
                    else:
                        base.append(sort_value_of(text, numeric))
            position = 0
            if rule is not None and rule.get("design_order") is not None:
                item = rule["design_order"]
                text = draft.items.get(item, "")
                position = codelist_position(item, text)
            rows.append((base, position, draft.natural_key, draft.union_tag, index))
        rows.sort(key=lambda row: (row[0], row[1], row[2], row[3]))
        for position, row in enumerate(rows):
            index = row[4]
            seq = position + 1
            set_sequence(drafts[index], seq)
            if max_repeats is not None and seq > max_repeats:
                drafts[index].defects.append(Defect("", level_name, OUT_OF_RANGE))


def assign_sequences(drafts, target: str, request) -> None:
    """`assign_sequence` (docs/21 §0.6): the sequences of the three repeating
    levels, over the partitions of the structural key."""
    design = request.design

    def numeric_item(item: str) -> bool:
        entry = request.contract.object(target)
        if entry is None:
            return False
        field = entry.fields.get(item)
        if field is None:
            return False
        return field.data_type in ("integer", "decimal")

    def codelist_position(item: str, code: str) -> int:
        entry = request.contract.object(target)
        if entry is None:
            return MAX_POSITION
        field = entry.fields.get(item)
        if field is None or not field.allowed_values:
            return MAX_POSITION
        for index, value in enumerate(field.allowed_values):
            if value[0] == code:
                return index
        return MAX_POSITION

    def event_group_repeats(name: str):
        return group_repeats_of(design, name)

    def set_event_group(draft, seq):
        draft.event_group_seq = seq

    if request.events is None:
        number_level(
            drafts,
            "event_group",
            False,
            lambda draft: [draft.site, draft.subject],
            lambda draft: draft.event_group,
            event_group_repeats,
            numeric_item,
            codelist_position,
            set_event_group,
        )
    else:
        unresolved = [
            index
            for index, draft in enumerate(drafts)
            if not draft.event_resolved and not draft.defects
        ]
        if unresolved:
            subset = [drafts[index].clone() for index in unresolved]
            number_level(
                subset,
                "event_group",
                False,
                lambda draft: [draft.site, draft.subject],
                lambda draft: draft.event_group,
                event_group_repeats,
                numeric_item,
                codelist_position,
                set_event_group,
            )
            for position, index in enumerate(unresolved):
                drafts[index].event_group_seq = subset[position].event_group_seq
                if subset[position].defects:
                    drafts[index].defects = list(subset[position].defects)

    form = design.form(target)
    form_repeats = (
        (form.repeating, form.max_repeats) if form is not None else (False, None)
    )

    number_level(
        drafts,
        "form",
        False,
        lambda draft: [
            draft.site,
            draft.subject,
            draft.event_group,
            str(draft.event_group_seq),
            draft.event,
        ],
        lambda _draft: target,
        lambda _name: form_repeats,
        numeric_item,
        codelist_position,
        lambda draft, seq: setattr(draft, "form_seq", seq),
    )

    def item_group_repeats(name: str):
        entry = design.form(target)
        if entry is None:
            return False, None
        for group in entry.item_groups:
            if group.name == name:
                return group.repeating, group.max_repeats
        return False, None

    number_level(
        drafts,
        "item_group",
        True,
        lambda draft: [
            draft.site,
            draft.subject,
            draft.event_group,
            str(draft.event_group_seq),
            draft.event,
            target,
            str(draft.form_seq),
            draft.item_group,
        ],
        lambda draft: draft.item_group,
        item_group_repeats,
        numeric_item,
        codelist_position,
        lambda draft, seq: setattr(draft, "item_group_seq", seq),
    )


def transform_object(request, target: str):
    """Transforms every pair of a destination object."""
    pairs = []
    for name in request.plan.order:
        pair = request.plan.pair(name)
        if pair is not None and pair.target == target:
            pairs.append(pair)
    if not pairs:
        raise ValueError("gate3: no pair of the plan writes %s" % target)

    drafts = []
    skipped = []
    for pair_index, pair in enumerate(pairs):
        of_pair, skipped_of_pair = collect_drafts(request, pair, pair_index)
        drafts.extend(of_pair)
        skipped.extend(skipped_of_pair)
    # Exact duplicate rows: the second and later copies of the same RAW content.
    for pair_index in range(len(pairs)):
        seen = set()
        for index, draft in enumerate(drafts):
            if draft.pair_index != pair_index or draft.defects:
                continue
            if draft.content_digest in seen:
                if not draft.has_decision:
                    draft.defects.append(Defect("", pairs[pair_index].target, DUPLICATE_ROW))
            else:
                seen.add(draft.content_digest)
    # KEY_CONFLICT: two undecided rows of one pair share the natural key but
    # differ in content.
    for pair_index in range(len(pairs)):
        groups = {}
        for index, draft in enumerate(drafts):
            if (
                draft.pair_index != pair_index
                or draft.defects
                or draft.has_decision
                or not draft.key_complete
                or not draft.conflict_key
            ):
                continue
            groups.setdefault(
                (draft.conflict_key, tuple(draft.raw_order_values)), []
            ).append(index)
        for _key, indices in groups.items():
            if len(indices) < 2:
                continue
            for index in indices:
                drafts[index].defects.append(
                    Defect("", pairs[pair_index].target, KEY_CONFLICT)
                )
    # Subject-key format anomaly. A rulepack that declares the accepted
    # shapes (`subject_shapes.toml`) decides instead, as in the engine
    # (crates/crucible-pipeline/src/gate3/transform.rs).
    declared_shapes = list(getattr(request.context.rulepack, "subject_shapes", None) or [])
    for pair_index in range(len(pairs)):
        if declared_shapes:
            for draft in drafts:
                if (
                    draft.pair_index != pair_index
                    or not draft.key_complete
                    or draft.defects
                    or draft.has_decision
                    or not draft.subject
                ):
                    continue
                if subject_shape(draft.subject) not in declared_shapes:
                    draft.defects.append(
                        Defect("%s.SUBJID" % pairs[pair_index].table, "subject", TYPE_MISMATCH)
                    )
            continue
        counts = {}
        for draft in drafts:
            if (
                draft.pair_index != pair_index
                or not draft.key_complete
                or draft.defects
                or draft.has_decision
                or not draft.subject
            ):
                continue
            shape = subject_shape(draft.subject)
            counts[shape] = counts.get(shape, 0) + 1
        if not counts:
            continue
        ordered_shapes = sorted(counts.items())
        dominant_count = max(count for _shape, count in ordered_shapes)
        dominant = [
            shape for shape, count in ordered_shapes if count == dominant_count
        ][-1]
        total = sum(counts.values())
        if (
            dominant_count < 3
            or dominant_count * 2 < total
            or not any(not ch.isdigit() and ch != "#" for ch in dominant)
        ):
            continue
        for draft in drafts:
            if (
                draft.pair_index != pair_index
                or not draft.key_complete
                or draft.defects
                or draft.has_decision
                or not draft.subject
            ):
                continue
            if subject_shape(draft.subject) != dominant:
                draft.defects.append(
                    Defect("%s.SUBJID" % pairs[pair_index].table, "subject", TYPE_MISMATCH)
                )
    assign_sequences(drafts, target, request)

    outcomes = [PairOutcome(pair.pair) for pair in pairs]
    hashers = [PlainHasher() for _ in pairs]
    for index, draft in enumerate(drafts):
        drafts[index] = None
        pair = pairs[draft.pair_index]
        object_ = request.extract.object(pair.table)
        if object_ is None:
            raise ValueError("gate3: the object %s is not in the extract" % pair.table)
        outcome = outcomes[draft.pair_index]
        outcome.totals.a_rows += 1
        outcome.totals.a_cells += len(object_.columns)
        profile = "T5" if draft.defects else ("T4" if draft.soft_defects else "T1")
        if profile == "T5":
            outcome.totals.manual_review_count += 1
        outcome.totals.profiles[profile] = outcome.totals.profiles.get(profile, 0) + 1
        outcome.by_profile[profile] = outcome.by_profile.get(profile, 0) + 1

        if profile == "T5":
            outcome.totals.held_rows += 1
            held_defects = list(draft.defects) + list(draft.soft_defects)
            outcome.held.append(
                {
                    "row_ordinal": draft.row_ordinal,
                    "held": "pending_decision",
                    "defects": [defect.as_json() for defect in held_defects],
                    "raw_digest": draft.raw_digest,
                }
            )
            continue
        key = {
            "site": draft.site,
            "subject": draft.subject,
            "event_group": draft.event_group,
            "event_group_seq": draft.event_group_seq,
            "event": draft.event,
            "form": pair.target,
            "form_seq": draft.form_seq,
            "item_group": draft.item_group,
            "item_group_seq": draft.item_group_seq,
        }
        b_id = "%s#%s:%d.0" % (pair.target, pair.table, draft.row_ordinal)
        outcome.totals.b_rows += 1
        outcome.totals.b_cells += draft.b_cells
        digest = row_digest_of(draft, key)
        outcome.row_digests.append(digest)
        hasher = hashers[draft.pair_index]
        hasher.update(b_id.encode("utf-8"))
        hasher.update(b"\x00")
        hasher.update(digest.encode("utf-8"))
        outcome.rows.append((draft.row_ordinal, profile, draft.b_cells))

    for row in skipped:
        outcome = None
        for candidate in outcomes:
            if candidate.pair == row["pair"]:
                outcome = candidate
                break
        if outcome is None:
            continue
        width = 0
        for pair in pairs:
            if pair.pair == row["pair"]:
                object_ = request.extract.object(pair.table)
                if object_ is not None:
                    width = len(object_.columns)
                break
        outcome.totals.a_rows += 1
        outcome.totals.a_cells += width
        outcome.totals.skipped_rows += 1
        outcome.skipped.append(row)

    for hasher, outcome in zip(hashers, outcomes):
        outcome.rows_digest = hasher.to_b3()
        outcome.totals.profiles = dict(outcome.by_profile)
    return outcomes


def transform_pair(request, pair_name: str, done=None):
    """Transforms one pair of the compiled plan.

    The pairs that write one form are numbered together, so they are transformed
    together; `done` keeps their outcomes per form for the caller's next pair.
    """
    pair = request.plan.pair(pair_name)
    if pair is None:
        raise ValueError("gate3: the pair %s is not in the plan" % pair_name)
    if done is None:
        done = {}
    if pair.target not in done:
        done[pair.target] = transform_object(request, pair.target)
    for outcome in done[pair.target]:
        if outcome.pair == pair_name:
            return outcome
    raise ValueError("gate3: the pair %s produced no outcome" % pair_name)


def result_reconciles(outcome: PairOutcome) -> bool:
    """Whether the control totals of a pair reconcile with its own rows."""
    totals = outcome.totals
    b_rows = len(outcome.rows)
    b_cells = sum(cells for _ordinal, _profile, cells in outcome.rows)
    held = len(outcome.held)
    skipped = len(outcome.skipped)
    profiles = sum(outcome.by_profile.values())
    return (
        totals.b_rows == b_rows
        and totals.b_cells == b_cells
        and totals.held_rows == held
        and totals.skipped_rows == skipped
        and totals.a_rows == b_rows + held + skipped
        and profiles == b_rows + held
        and totals.profiles == outcome.by_profile
        and outcome.rows_digest.startswith("b3:")
    )


def tranches_of(outcome: PairOutcome, rows_per_block: int):
    """The digests of B per block and profile (docs/04 §3.2, §3.6).

    The block is numbered per source object, from the `rows_per_block` of the
    extract and the `row_ordinal` of the row; the digest of a tranche is the
    plain BLAKE3 over the canonical digests of its rows, in order.
    """
    by_block_profile = {}
    for index, (ordinal, profile, _cells) in enumerate(outcome.rows):
        block = ordinal // max(1, rows_per_block)
        by_block_profile.setdefault((block, profile), []).append(index)
    table = outcome.pair.split(ARROW)[0]
    form = outcome.pair.split(ARROW)[1] if ARROW in outcome.pair else ""
    out = []
    for block, profile in sorted(by_block_profile):
        indexes = by_block_profile[(block, profile)]
        hasher = PlainHasher()
        for index in indexes:
            hasher.update(outcome.row_digests[index].encode("utf-8"))
        out.append(
            {
                "tranche_id": "%s/%s/%d/%s" % (form, table, block, profile),
                "pair": outcome.pair,
                "block": block,
                "profile": profile,
                "rows_digest": hasher.to_b3(),
                "b_rows": len(indexes),
                "b_cells": sum(outcome.rows[index][2] for index in indexes),
            }
        )
    return out


def held_digest_of(outcome: PairOutcome) -> str:
    """The digest of the RAW digests of the held rows, in order."""
    hasher = PlainHasher()
    for row in outcome.held:
        hasher.update(row["raw_digest"].encode("utf-8"))
    return hasher.to_b3()
