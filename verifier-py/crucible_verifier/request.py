"""What the transformation needs besides the compiled plan (docs/04 §3)."""

from __future__ import annotations

__all__ = ["TransformRequest"]


class TransformRequest:
    """The inputs of the transformation of a run.

    | Field | What |
    | --- | --- |
    | `extract` | the extract of A: its manifest and its directory |
    | `plan` | the compiled plan |
    | `contract` | the neutral contract view of the design |
    | `design` | the design: the sequences need its repeating flags |
    | `context` | the rulepack, the tables and the zones |
    | `events` | the event table, when the plan declares event sources |
    | `decisions` | the signed decisions of the run |
    """

    __slots__ = ("extract", "plan", "contract", "design", "context", "events", "decisions")

    def __init__(self, extract, plan, contract, design, context, events=None, decisions=None):
        self.extract = extract
        self.plan = plan
        self.contract = contract
        self.design = design
        self.context = context
        self.events = events
        self.decisions = decisions

    @property
    def directory(self):
        return self.extract.directory

    @property
    def manifest(self):
        return self.extract.manifest
