"""The plan document (`crucible.plan.v1`, docs/20 §2) as the independent
transformation reads it.

The plan is the contract between GATE 2, GATE 3, the two auditors and this
verifier: Auditor 2 interprets it **directly from this JSON**. The compiled
form the transformation consumes carries no resolved operation — `compile`
keeps the chain of every mapping as the plan declares it (`ops`), so what the
verifier applies is what the plan says.
"""

from __future__ import annotations

import json

from .ops import Op

__all__ = ["PlanError", "CompiledColumn", "CompiledPair", "CompiledPlan", "load_plan"]

PLAN_SCHEMA = "crucible.plan.v1"
ARROW = "\u2192"


class PlanError(ValueError):
    """The document is not a plan of the schema, or it does not compile."""


class CompiledColumn:
    __slots__ = (
        "mapping_id",
        "sources",
        "targets",
        "explicit",
        "ops",
        "disposition",
        "status",
        "explodes",
        "parent_object",
    )

    def __init__(self, mapping: dict):
        self.mapping_id = mapping["mapping_id"]
        self.sources = list(mapping.get("source") or [])
        self.explicit = mapping.get("template") is not None
        parts = mapping.get("part_targets")
        self.targets = list(parts) if parts else [mapping["target"]]
        self.ops = [Op(spec) for spec in (mapping.get("ops") or [])]
        self.disposition = mapping.get("disposition")
        self.status = mapping.get("status")
        self.explodes = bool(self.ops) and self.ops[-1].name == "explode"
        self.parent_object = None
        for op in self.ops:
            if op.name == "resolve_ref":
                self.parent_object = op.param("parent_object")


class CompiledPair:
    __slots__ = (
        "pair",
        "row_scope",
        "table",
        "target",
        "union_tag",
        "natural_key",
        "columns",
        "structure",
        "dropped",
        "policies",
        "policy_hash",
    )

    def __init__(self, pair_entry: dict, table: str, target: str, source: dict):
        self.pair = pair_entry["pair"]
        self.row_scope = pair_entry.get("row_scope")
        self.table = table
        self.target = target
        self.union_tag = source.get("union_tag", "")
        self.natural_key = list(source.get("natural_key") or [])
        self.columns = [CompiledColumn(mapping) for mapping in pair_entry.get("columns") or []]
        self.structure = pair_entry.get("structure")
        self.dropped = pair_entry.get("dropped") or []
        self.policies = list(pair_entry.get("policies") or [])
        self.policy_hash = pair_entry.get("policy_hash", "")


class CompiledPlan:
    __slots__ = ("plan", "pairs", "order", "event_sources", "rows_per_block")

    def __init__(self, plan: dict):
        self.plan = plan
        self.pairs = {}
        self.order = []
        self.event_sources = plan.get("event_sources") or []
        for name in plan.get("load_order") or []:
            for entry in plan.get("objects") or []:
                if entry.get("target") != name:
                    continue
                for pair_entry in entry.get("pairs") or []:
                    pair_name = pair_entry["pair"]
                    if ARROW not in pair_name:
                        raise PlanError("a pair name without the arrow: %s" % pair_name)
                    table = pair_name.split(ARROW)[0]
                    source = None
                    for candidate in entry.get("sources") or []:
                        if candidate.get("table") == table:
                            source = candidate
                            break
                    if source is None:
                        raise PlanError("the source of %s is not declared" % pair_name)
                    if pair_name in self.pairs:
                        raise PlanError("the pair %s appears twice" % pair_name)
                    self.pairs[pair_name] = CompiledPair(
                        pair_entry, table, entry["target"], source
                    )
                    self.order.append(pair_name)
        targets = {entry.get("target") for entry in plan.get("objects") or []}
        for name in plan.get("load_order") or []:
            if name not in targets:
                raise PlanError("load_order names %s, which is not an object" % name)
        for target in targets:
            if target not in (plan.get("load_order") or []):
                raise PlanError("load_order does not name the object %s" % target)

    def pair(self, name: str):
        return self.pairs.get(name)


def load_plan(path: str) -> CompiledPlan:
    with open(path, "rb") as handle:
        document = json.loads(handle.read().decode("utf-8"))
    if document.get("schema") != PLAN_SCHEMA:
        raise PlanError("the schema tag is not %s" % PLAN_SCHEMA)
    return CompiledPlan(document)
