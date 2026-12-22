"""The **signed decisions** of a run (docs/07 §3, docs/11, H-249, H-250).

A decision is not a value of A: it is a signed act of a named role that tells
the gates what to do with a cell, a row, a column or a pattern. The host records
them in the run directory (`decisions.json`); the transformation reads them
exactly as the engine does.

Nothing here is a value of A. A correction carries the *target wire value* of an
item (docs/23 §4.1), never a source cell.
"""

from __future__ import annotations

import json
import os

from .extract import read_maybe_encrypted

__all__ = ["Decisions", "RowDecision", "load_decisions"]

DECISIONS_SCHEMA = "crucible.decisions.v1"
NOT_SENT = ("SKIP", "SPONSOR_DECLINED", "LOAD_SUPPLEMENTAL")


class RowDecision:
    __slots__ = (
        "dataset",
        "xpt_row",
        "form",
        "action",
        "value",
        "cells",
        "reason_code",
        "record_id",
        "subject",
        "sponsor_signoff",
        "reference",
        "proof",
    )

    def __init__(self, entry: dict):
        self.dataset = entry["dataset"]
        self.xpt_row = int(entry["xpt_row"])
        self.form = entry.get("form")
        self.action = entry["action"]
        self.value = dict(entry.get("value") or {})
        self.cells = list(entry.get("cells") or [])
        self.reason_code = entry.get("reason_code")
        self.record_id = entry.get("record_id")
        self.subject = entry.get("subject")
        self.sponsor_signoff = entry.get("sponsor_signoff")
        self.reference = entry.get("reference")
        self.proof = entry.get("proof")

    @property
    def read_seq(self) -> int:
        """The delivery index of the row in the source file (docs/02 §B.11)."""
        return max(0, self.xpt_row - 1)

    def supplemental_reference(self):
        value = self.reference if self.reference is not None else self.sponsor_signoff
        if value is None:
            return None
        text = str(value).strip()
        return text or None

    def supplemental_reason(self):
        """The `SUPPREASON` text of a `LOAD_SUPPLEMENTAL` decision: its reason
        code and its reference; `None` when incomplete (H-266)."""
        if self.action != "LOAD_SUPPLEMENTAL":
            return None
        reason = (self.reason_code or "").strip()
        reference = self.supplemental_reference()
        if not reason or reference is None:
            return None
        return "%s (%s)" % (reason, reference)


class _EventDateSpec:
    """`dataset -> column` or one name every pair uses."""

    __slots__ = ("map", "single")

    def __init__(self, spec):
        if isinstance(spec, dict):
            self.map = dict(spec)
            self.single = None
        else:
            self.map = None
            self.single = spec

    def of(self, dataset: str):
        if self.map is not None:
            return self.map.get(dataset)
        return self.single

    def names(self):
        if self.map is not None:
            return list(self.map.values())
        return [self.single]


class Decisions:
    """Every decision of a run."""

    def __init__(self, document: dict):
        self.schema = document.get("schema", DECISIONS_SCHEMA)
        self.did_not_occur = list(document.get("did_not_occur") or [])
        self.did_not_occur_rule = document.get("did_not_occur_rule")
        self.load_dependencies = list(document.get("load_dependencies") or [])
        self.load_plan = document.get("load_plan")
        self.query_status_map = document.get("query_status_map")
        self.policies = list(document.get("policies") or [])
        self.amendments = list(document.get("amendments") or [])
        self.row_decisions = [RowDecision(entry) for entry in document.get("row_decisions") or []]
        self.column_decisions = list(document.get("column_decisions") or [])
        self.sponsor_decisions = list(document.get("sponsor_decisions") or [])

    def row_at(self, dataset: str, read_seq: int):
        """The decision on a whole row of a dataset, by its delivery index."""
        for decision in self.row_decisions:
            if (
                decision.form is None
                and decision.dataset == dataset
                and decision.read_seq == read_seq
            ):
                return decision
        return None

    def row_in_form(self, dataset: str, form: str, read_seq: int):
        """The decision on a row in one form, or else the one on the whole row."""
        for decision in self.row_decisions:
            if (
                decision.form == form
                and decision.dataset == dataset
                and decision.read_seq == read_seq
            ):
                return decision
        return self.row_at(dataset, read_seq)

    def not_sent_at(self, dataset: str, read_seq: int):
        decision = self.row_at(dataset, read_seq)
        if decision is not None and decision.action in NOT_SENT:
            return decision
        return None

    def load_supplemental_at(self, dataset: str, read_seq: int):
        """The `LOAD_SUPPLEMENTAL` decision of a row, whichever form it names."""
        for decision in self.row_decisions:
            if (
                decision.action == "LOAD_SUPPLEMENTAL"
                and decision.dataset == dataset
                and decision.read_seq == read_seq
            ):
                return decision
        return None

    def date_rule(self, dataset: str, column: str, site: str):
        """The rule a date policy declares for a dataset, a column and a site."""
        for policy in self.policies:
            if policy.get("kind") != "date_policy":
                continue
            scope = policy.get("scope")
            if not scope:
                continue
            if scope.get("dataset") != dataset or scope.get("column") != column:
                continue
            if scope.get("site") != site and site not in (scope.get("sites") or []):
                continue
            return policy.get("rule")
        return None

    def unscheduled(self):
        """The `assign_unscheduled` policy in force."""
        for policy in self.policies:
            if policy.get("kind") != "CHANGE_OPS":
                continue
            operation = policy.get("operation")
            if not operation:
                continue
            if operation.get("op") != "assign_unscheduled":
                continue
            out = dict(operation)
            spec = operation.get("event_date")
            out["event_date_spec"] = _EventDateSpec(spec) if spec is not None else None
            return out
        return None

    def rule_after_dropout(self) -> str:
        rule = self.did_not_occur_rule or {}
        return (rule.get("reason") or {}).get("after_dropout", "MISSED")

    def rule_otherwise(self) -> str:
        rule = self.did_not_occur_rule or {}
        return (rule.get("reason") or {}).get("otherwise", "MISSED")


def load_decisions(run_dir: str) -> Decisions:
    """The decisions of a run; an empty set when the run declares none."""
    path = os.path.join(run_dir, "decisions.json")
    if not os.path.exists(path):
        return Decisions({})
    return Decisions(json.loads(read_maybe_encrypted(path).decode("utf-8")))
