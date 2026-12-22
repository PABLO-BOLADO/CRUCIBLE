"""The events of B (docs/04 §2.17.3 "Events", docs/21 §0.6, §0.7).

A casebook's events are declared by an **event source**: a dataset whose rows
are visits (`SV`), or a declared entry that derives an event from other rows.
The table built here is what a form row is placed into; a form row never invents
an event of a group an event source feeds.
"""

from __future__ import annotations

from . import chain
from .chain import (
    Defect,  # noqa: F401 - re-exported for the caller of the transformation
    HIERARCHY_INCOMPLETE,
    DUPLICATE_ROW,
    NULL_SORT,
    OUT_OF_RANGE,
    TYPE_MISMATCH,
    component_value,
    content_digest_of,
    group_repeats_of,
    is_canonical_number,
    legacy_identity_of_pair,
    natural_key_of,
    ops_with_date_rule,
    range_violation,
    raw_text,
    run_mapping,
    sort_value_of,
    sort_value_of_float,
    structural_components,
    subject_shape,
)
from .decisions import NOT_SENT
from .extract import RowWalk
from .ops import Context, Op

__all__ = [
    "EventInstance",
    "EventTable",
    "Placement",
    "apply_declarations",
    "apply_unscheduled",
    "build_event_table",
    "date_wire",
    "legacy_identity_of",
    "resolve",
    "unscheduled_member",
]

SOURCE = "source"
DERIVED = "derived"
DECLARED = "declared"
IMPLICIT = "implicit"

FOUND = "found"
MISSING = "missing"
AMBIGUOUS = "ambiguous"


class Placement:
    """Why a form row found no instance."""

    FOUND = FOUND
    MISSING = MISSING
    AMBIGUOUS = AMBIGUOUS


class EventInstance:
    __slots__ = (
        "site",
        "subject",
        "event_group",
        "event_group_seq",
        "event",
        "event_date",
        "did_not_occur",
        "dno_reason",
        "origin",
        "source",
        "origin_dataset",
        "legacy",
        "row_ordinal",
        "members",
    )

    def __init__(
        self,
        site,
        subject,
        event_group,
        event_group_seq,
        event,
        event_date=None,
        did_not_occur=False,
        dno_reason=None,
        origin=SOURCE,
        source="",
        origin_dataset=None,
        legacy=None,
        row_ordinal=None,
        members=None,
    ):
        self.site = site
        self.subject = subject
        self.event_group = event_group
        self.event_group_seq = event_group_seq
        self.event = event
        self.event_date = event_date
        self.did_not_occur = did_not_occur
        self.dno_reason = dno_reason
        self.origin = origin
        self.source = source
        self.origin_dataset = origin_dataset
        self.legacy = legacy
        self.row_ordinal = row_ordinal
        self.members = members if members is not None else []


class EventTable:
    """Every event instance of a run."""

    def __init__(self):
        self.by_subject = {}
        self.fed_groups = set()
        self.fed_by_source = set()
        self.defects = []
        self.highest = {}

    def instances_of(self, site: str, subject: str):
        return self.by_subject.get((site, subject), [])

    def all(self):
        out = []
        for instances in self.by_subject.values():
            out.extend(instances)
        out.sort(
            key=lambda instance: (
                instance.site,
                instance.subject,
                instance.event_group,
                instance.event_group_seq,
                instance.event,
            )
        )
        return out

    def insert(self, instance: EventInstance) -> None:
        key = (instance.site, instance.subject)
        highest = self.highest.setdefault(
            (instance.site, instance.subject, instance.event_group), 0
        )
        self.highest[(instance.site, instance.subject, instance.event_group)] = max(
            highest, instance.event_group_seq
        )
        self.by_subject.setdefault(key, []).append(instance)

    def next_sequence(self, site: str, subject: str, group: str) -> int:
        return self.highest.get((site, subject, group), 0) + 1


def _bare(qualified: str) -> str:
    return qualified.rsplit(".", 1)[-1]


def _when_kind(source: dict):
    when = source.get("when")
    if not when:
        return None
    return when.get("kind")


def ordered_sources(sources):
    """The event sources in the order they must be read."""
    rank = {"event_absent_from": 1, "subject_has_row_in": 2}
    return sorted(sources, key=lambda source: rank.get(_when_kind(source), 0))


def component_text(component, row, names, ctx: Context):
    """The text of a component of the structural key."""
    value = component_value(component, row, names, ctx)
    if value is None:
        return None
    if value[0] == "text":
        return value[1] if value[1] else None
    if value[0] == "integer":
        return str(value[1])
    return None


def date_wire(value):
    """The wire text of an event date produced by a chain."""
    if value is None:
        return None
    if value[0] == "date":
        from .canonical import civil_from_days

        year, month, day = civil_from_days(value[1])
        return "%04d-%02d-%02d" % (year, month, day)
    if value[0] == "text" and value[1]:
        return value[1]
    return None


def rows_of(request, source: dict):
    """The rows an event source reads, in `row_ordinal` order, with the object
    they come from."""
    out = []
    datasets = []
    dataset = source.get("dataset")
    when = source.get("when")
    if dataset:
        datasets.append(dataset)
    elif when and when.get("kind") == "subject_has_row_in":
        datasets.extend(when.get("datasets") or [])
    for name in datasets:
        object_ = request.extract.object(name)
        if object_ is None:
            continue
        for row in RowWalk(request.extract, object_):
            out.append((object_, row))
    return out


def legacy_identity_of(source: dict, object_, cells, tables):
    """The `(EVENTOID, EVENTSEQ)` of a row, when the dataset has them."""
    identity = source.get("legacy_identity") or []
    if not identity:
        return None
    names = object_.names

    def value_of(column: str):
        bare = _bare(column)
        if bare not in names:
            return None
        ordinal = names.index(bare)
        if ordinal >= len(cells):
            return None
        return raw_text(cells[ordinal])

    oid = value_of(identity[0]) or ""
    if oid:
        seq = None
        if len(identity) > 1:
            candidate = value_of(identity[1])
            if candidate:
                seq = candidate
        return (oid, seq)
    visit = value_of("VISIT")
    if not visit:
        return None
    if tables is None:
        return None
    table = (tables.enums or {}).get("visit_name_to_legacy_oid")
    if not table or visit not in table:
        return None
    return (table[visit], None)


def filter_holds(filter_: dict, object_, cells) -> bool:
    """Is the row selected by the filter of an event date?"""
    bare = _bare(filter_.get("column", ""))
    names = object_.names
    if bare not in names:
        return False
    ordinal = names.index(bare)
    if ordinal >= len(cells):
        return False
    return raw_text(cells[ordinal]) == filter_.get("equals")


def _row_context(request, site: str) -> Context:
    """The context of a row: the context of the run with the site of the row,
    so that `parse_timestamp` with `zone = site` resolves (H-258)."""
    base = request.context
    return Context(
        base.rulepack,
        base.tables,
        base.source_zone,
        base.site_zones,
        site,
    )


def _ops_of(specs):
    return [Op(spec) for spec in (specs or [])]


def _date_rule_for(request, declaration, source, site):
    decisions = request.decisions
    if decisions is None:
        return None
    sources = declaration.get("source") or []
    if not sources:
        return None
    bare = _bare(sources[0])
    dataset = source.get("dataset")
    if dataset is None:
        qualified = sources[0]
        dataset = qualified.split(".")[0] if "." in qualified else ""
    return decisions.date_rule(dataset, bare, site)


def build_event_table(request) -> EventTable:
    """Builds the event table of a run from the plan's event sources."""
    table = EventTable()
    for source in ordered_sources(request.plan.event_sources):
        rows = rows_of(request, source)
        candidates = []
        seen_content = set()
        for object_, row in rows:
            row_ordinal = row.row_ordinal
            digest = content_digest_of(row)
            decision = (
                request.decisions.row_at(object_.name, row.read_seq)
                if request.decisions is not None
                else None
            )
            if digest in seen_content:
                # The copy adds nothing: that is the proof a `SKIP` needs.
                if decision is not None and decision.action == "SKIP":
                    continue
                table.defects.append(
                    {
                        "source": source.get("pair"),
                        "row_ordinal": row_ordinal,
                        "reason": DUPLICATE_ROW,
                        "detail": "the event row is an exact duplicate of an earlier row",
                    }
                )
                continue
            seen_content.add(digest)
            cells = row.cells
            names = object_.names
            site = component_text(source.get("site") or {}, row, names, request.context)
            if site is None:
                table.defects.append(
                    {
                        "source": source.get("pair"),
                        "row_ordinal": row_ordinal,
                        "reason": HIERARCHY_INCOMPLETE,
                        "detail": "the row of the event source has no site",
                    }
                )
                continue
            subject = component_text(source.get("subject") or {}, row, names, request.context)
            if subject is None:
                table.defects.append(
                    {
                        "source": source.get("pair"),
                        "row_ordinal": row_ordinal,
                        "reason": HIERARCHY_INCOMPLETE,
                        "detail": "the row of the event source has no subject",
                    }
                )
                continue
            group = component_text(source.get("event_group") or {}, row, names, request.context)
            event = component_text(source.get("event") or {}, row, names, request.context)
            if group is None or event is None:
                # A row the filter does not select declares no event; any other
                # row that names no visit is reported, never dropped.
                filter_ = (source.get("event_date") or {}).get("filter")
                if not filter_ or filter_holds(filter_, object_, cells):
                    table.defects.append(
                        {
                            "source": source.get("pair"),
                            "row_ordinal": row_ordinal,
                            "reason": HIERARCHY_INCOMPLETE,
                            "detail": "the row of the event source names no event",
                        }
                    )
                continue
            when = source.get("when")
            if when and when.get("kind") == "event_absent_from":
                present = any(
                    instance.event == when.get("event")
                    and instance.origin_dataset == when.get("dataset")
                    for instance in table.instances_of(site, subject)
                )
                if present:
                    continue
            date = None
            declaration = source.get("event_date")
            if declaration:
                filter_ = declaration.get("filter")
                if filter_ and not filter_holds(filter_, object_, cells):
                    continue
                rule = _date_rule_for(request, declaration, source, site)
                ops = ops_with_date_rule(_ops_of(declaration.get("ops")), rule)
                component = {"source": declaration.get("source") or [], "ops": ops}
                value = None
                had_reasons = False
                if ops:
                    inputs = []
                    for spec in component["source"]:
                        bare = _bare(spec)
                        if bare in names:
                            ordinal = names.index(bare)
                            if ordinal < len(row.cells):
                                inputs.append(row.cells[ordinal])
                    values, reasons = run_mapping(
                        ops, inputs, _row_context(request, site)
                    )
                    had_reasons = bool(reasons)
                    if reasons:
                        table.defects.append(
                            {
                                "source": source.get("pair"),
                                "row_ordinal": row_ordinal,
                                "reason": reasons[0],
                                "detail": "the event date cannot be read",
                            }
                        )
                    value = (
                        values[0]
                        if values and values[0][0] != "error"
                        else None
                    )
                    if value is not None:
                        qualified = (
                            component["source"][0] if component["source"] else ""
                        )
                        bare = _bare(qualified) if qualified else ""
                        reason = range_violation(
                            request.context.rulepack.ranges,
                            qualified,
                            bare,
                            value,
                            None,
                            (names, cells),
                        )
                        if reason is not None:
                            table.defects.append(
                                {
                                    "source": source.get("pair"),
                                    "row_ordinal": row_ordinal,
                                    "reason": reason,
                                    "detail": "the event date is outside the declared range",
                                }
                            )
                date = date_wire(value)
                sources = component["source"]
                # A visit that took place has a date; an entry derived from other
                # datasets has one only when the rulepack says so.
                if (
                    not had_reasons
                    and date is None
                    and (
                        source.get("dataset")
                        or (
                            sources
                            and sources[0]
                            in (getattr(request.context.rulepack, "required", None) or [])
                        )
                    )
                ):
                    table.defects.append(
                        {
                            "source": source.get("pair"),
                            "row_ordinal": row_ordinal,
                            "reason": "REQUIRED_MISSING",
                            "detail": "the required event date is empty",
                        }
                    )
                if decision is not None and "event_date" in decision.value:
                    date = decision.value["event_date"]
                    # The signed date resolves what its source broke.
                    table.defects = [
                        defect
                        for defect in table.defects
                        if defect["source"] != source.get("pair")
                        or defect["row_ordinal"] != row_ordinal
                    ]
            legacy = legacy_identity_of(source, object_, cells, request.context.tables)
            key_cells = []
            for column in source.get("legacy_identity") or []:
                bare = _bare(column)
                if bare in names:
                    ordinal = names.index(bare)
                    if ordinal < len(cells):
                        key_cells.append(cells[ordinal])
            try:
                from .canonical import composite_key

                natural = composite_key(key_cells)
            except Exception:  # noqa: BLE001 - a cell that cannot be a key has none
                natural = b""
            order = []
            for rule in source.get("sequences") or []:
                for column in rule.get("order_by") or []:
                    bare = _bare(column)
                    declaration_sources = (declaration or {}).get("source") or []
                    feeds_date = any(_bare(item) == bare for item in declaration_sources)
                    if feeds_date:
                        order.append(
                            {
                                "column": bare,
                                "text": date or "",
                                "numeric": False,
                                "exact": None,
                                "is_date": True,
                            }
                        )
                        continue
                    cell = None
                    if bare in names:
                        ordinal = names.index(bare)
                        if ordinal < len(cells):
                            cell = cells[ordinal]
                    numeric = cell is not None and cell[0] in ("int", "decimal", "bigdec")
                    exact = cell[1] if cell is not None and cell[0] == "float" else None
                    order.append(
                        {
                            "column": bare,
                            "text": raw_text(cell) if cell is not None else "",
                            "numeric": numeric,
                            "exact": exact,
                            "is_date": False,
                        }
                    )
            candidates.append(
                {
                    "site": site,
                    "subject": subject,
                    "group": group,
                    "event": event,
                    "date": date,
                    "legacy": legacy,
                    "row_ordinal": row_ordinal,
                    "order": order,
                    "sort": [],
                    "natural": natural,
                }
            )
        # Subject-key format: a key whose shape differs from the dominant shape
        # of the event source is malformed, flagged. A rulepack that declares
        # the accepted shapes (`subject_shapes.toml`) decides instead, as in
        # the engine (crates/crucible-pipeline/src/gate3/events.rs).
        declared_shapes = list(getattr(request.context.rulepack, "subject_shapes", None) or [])
        if declared_shapes:
            for candidate in candidates:
                if subject_shape(candidate["subject"]) not in declared_shapes:
                    table.defects.append(
                        {
                            "source": source.get("pair"),
                            "row_ordinal": candidate["row_ordinal"],
                            "reason": TYPE_MISMATCH,
                            "detail": "the subject key has a format different from the other subjects",
                        }
                    )
        else:
            shape_counts = {}
            for candidate in candidates:
                shape = subject_shape(candidate["subject"])
                shape_counts[shape] = shape_counts.get(shape, 0) + 1
            if shape_counts:
                ordered_shapes = sorted(shape_counts.items())
                top_count = max(count for _shape, count in ordered_shapes)
                dominant = [
                    shape for shape, count in ordered_shapes if count == top_count
                ][-1]
                total = sum(shape_counts.values())
                if (
                    top_count >= 3
                    and top_count * 2 >= total
                    and any(not ch.isdigit() and ch != "#" for ch in dominant)
                ):
                    for candidate in candidates:
                        if subject_shape(candidate["subject"]) != dominant:
                            table.defects.append(
                                {
                                    "source": source.get("pair"),
                                    "row_ordinal": candidate["row_ordinal"],
                                    "reason": TYPE_MISMATCH,
                                    "detail": "the subject key has a format different from the other subjects",
                                }
                            )
        # A TEXT input whose **every** value is the canonical text of a number
        # is compared as that number; the decision is per column.
        numeric_column = {}
        for candidate in candidates:
            for input_ in candidate["order"]:
                if input_["is_date"]:
                    continue
                entry = numeric_column.setdefault(input_["column"], [False, True])
                if input_["text"] == "":
                    continue
                entry[0] = True
                if not input_["numeric"] and not is_canonical_number(input_["text"]):
                    entry[1] = False
        for candidate in candidates:
            sort = []
            for input_ in candidate["order"]:
                if input_["exact"] is not None:
                    sort.append(sort_value_of_float(input_["exact"]))
                else:
                    flags = numeric_column.get(input_["column"])
                    numeric = input_["numeric"] or (
                        flags is not None and flags[0] and flags[1]
                    )
                    sort.append(sort_value_of(input_["text"], numeric))
            candidate["sort"] = sort

        groups = {}
        for candidate in candidates:
            key = (
                candidate["site"],
                candidate["subject"],
                candidate["group"],
                candidate["event"],
            )
            groups.setdefault(key, []).append(candidate)
        for key in sorted(groups):
            site, subject, group, event = key
            rows_of_group = groups[key]
            table.fed_groups.add(group)
            if source.get("dataset") is not None:
                table.fed_by_source.add(group)
            repeating, _max = group_repeats_of(request.design, group)
            if _when_kind(source) == "subject_has_row_in":
                rows_of_group.sort(key=lambda row: row["row_ordinal"])
                deduped = []
                for row in rows_of_group:
                    if deduped and (
                        deduped[-1]["site"] == row["site"]
                        and deduped[-1]["subject"] == row["subject"]
                        and deduped[-1]["group"] == row["group"]
                        and deduped[-1]["event"] == row["event"]
                    ):
                        continue
                    deduped.append(row)
                rows_of_group = deduped
            origin = SOURCE if source.get("dataset") is not None else DERIVED
            if not repeating:
                for position, row in enumerate(rows_of_group):
                    if position > 0:
                        table.defects.append(
                            {
                                "source": source.get("pair"),
                                "row_ordinal": row["row_ordinal"],
                                "reason": DUPLICATE_ROW,
                                "detail": "the event %s of the subject is declared twice" % event,
                            }
                        )
                        continue
                    table.insert(
                        EventInstance(
                            site,
                            subject,
                            group,
                            1,
                            event,
                            row["date"],
                            False,
                            None,
                            origin,
                            source.get("pair"),
                            source.get("dataset"),
                            row["legacy"],
                            row["row_ordinal"],
                            [],
                        )
                    )
                continue
            rows_of_group.sort(
                key=lambda row: (row["sort"], row["natural"], row["row_ordinal"])
            )
            for position, row in enumerate(rows_of_group):
                table.insert(
                    EventInstance(
                        site,
                        subject,
                        group,
                        position + 1,
                        event,
                        row["date"],
                        False,
                        None,
                        origin,
                        source.get("pair"),
                        source.get("dataset"),
                        row["legacy"],
                        row["row_ordinal"],
                        [],
                    )
                )
    return table


def resolve(table: EventTable, site, subject, event_group, event, group_repeats, legacy):
    """The instance a form row is placed into."""
    candidates = [
        instance
        for instance in table.instances_of(site, subject)
        if instance.event_group == event_group
        and instance.event == event
        and not instance.did_not_occur
    ]
    if not candidates:
        return MISSING, None
    if not group_repeats:
        return FOUND, candidates[0]
    if legacy is not None:
        oid, seq = legacy
        filtered = []
        for instance in candidates:
            if instance.legacy is None:
                continue
            instance_oid, instance_seq = instance.legacy
            if instance_oid != oid:
                continue
            if seq is not None and instance_seq is not None and seq != instance_seq:
                continue
            filtered.append(instance)
    else:
        filtered = list(candidates)
    if len(filtered) == 1:
        return FOUND, filtered[0]
    if not filtered:
        return MISSING, None
    return AMBIGUOUS, None


def apply_declarations(request, table: EventTable) -> None:
    """The declared events that did not occur (`plan_declarations.did_not_occur`)."""
    decisions = request.decisions
    if decisions is None:
        return
    rule = decisions.did_not_occur_rule
    if rule:
        policy = decisions.unscheduled()
        unscheduled_group = policy["event_group"] if policy else ""
        scheduled = []
        for group in request.design.event_groups:
            if group.name not in table.fed_by_source or group.name == unscheduled_group:
                continue
            events = sorted(group.events, key=lambda event: event.order)
            for event in events:
                scheduled.append((group.name, event.name))
        declared = []
        for site, subject in sorted(table.by_subject.keys()):
            instances = table.instances_of(site, subject)
            last_occurred = None
            for index, (_, event) in enumerate(scheduled):
                if any(
                    instance.event == event and not instance.did_not_occur
                    for instance in instances
                ):
                    last_occurred = index
            for index, (group, event) in enumerate(scheduled):
                if any(instance.event == event for instance in instances):
                    continue
                after = last_occurred is not None and index > last_occurred
                declared.append(
                    EventInstance(
                        site,
                        subject,
                        group,
                        1,
                        event,
                        None,
                        True,
                        decisions.rule_after_dropout() if after else decisions.rule_otherwise(),
                        DECLARED,
                        "plan_declarations",
                        None,
                        None,
                        None,
                        [],
                    )
                )
        for instance in declared:
            table.insert(instance)
    for declaration in decisions.did_not_occur:
        table.insert(
            EventInstance(
                declaration.get("site", ""),
                declaration.get("subject", ""),
                next(
                    (
                        group.name
                        for group in request.design.event_groups
                        if any(
                            event.name == declaration.get("event", "")
                            for event in group.events
                        )
                    ),
                    declaration.get("event", ""),
                ),
                1,
                declaration.get("event", ""),
                None,
                True,
                declaration.get("dno_reason"),
                DECLARED,
                "plan_declarations",
                None,
                None,
                None,
                [],
            )
        )


def group_key(group_by, row, names):
    """The values of `group_by`, as the RAW text of the row; `partial` when the
    dataset does not have one of the declared columns."""
    partial = False
    values = []
    for column in group_by or []:
        bare = _bare(column)
        if bare in names:
            ordinal = names.index(bare)
            values.append(raw_text(row.cells[ordinal]) if ordinal < len(row.cells) else "")
        else:
            partial = True
            values.append("")
    return values, partial


def declared_date(request, declaration, row, names, site):
    """The date an event source declares for a row, with the date policy of the
    row's site in force."""
    sources = declaration.get("source") or []
    bare = _bare(sources[0]) if sources else ""
    dataset = ""
    if sources and "." in sources[0]:
        dataset = sources[0].split(".")[0]
    rule = None
    if request.decisions is not None:
        rule = request.decisions.date_rule(dataset, bare, site)
    ops = ops_with_date_rule(_ops_of(declaration.get("ops")), rule)
    component = {"source": sources, "ops": ops}
    ctx = _row_context(request, site)
    return date_wire(component_value(component, row, names, ctx))


def interp_date(request, pair, name, row, names, site):
    """The date an INTERP input of a pair gives for a row."""
    name = _bare(name)
    column = None
    for candidate in pair.columns:
        if any(target == name for target in candidate.targets):
            column = candidate
            break
    if column is None:
        for candidate in pair.columns:
            if any(_bare(source) == name for source in candidate.sources):
                column = candidate
                break
    if column is None:
        return None
    bare = _bare(column.sources[0]) if column.sources else ""
    rule = None
    if request.decisions is not None:
        rule = request.decisions.date_rule(pair.table, bare, site)
    ops = ops_with_date_rule(column.ops, rule)
    component = {"source": column.sources, "ops": ops}
    ctx = _row_context(request, site)
    return date_wire(component_value(component, row, names, ctx))


def policy_date(request, policy, pair, row, names, site):
    """The event date of an unscheduled instance for a row of a pair."""
    spec = policy.get("event_date_spec")
    if spec is None:
        return None
    name = spec.of(pair.table)
    if name is not None:
        return interp_date(request, pair, name, row, names, site)
    for candidate in spec.names():
        bare = _bare(candidate)
        if any(bare in column.targets for column in pair.columns):
            return interp_date(request, pair, bare, row, names, site)
    return None


def instance_date(rows):
    """The event date of an instance: the date of the row that declares the
    event, else the first date its rows carry, in a stable order."""
    for row in rows:
        if row["from_event_source"] and row["date"] is not None:
            return row["date"]
    dates = sorted(row["date"] for row in rows if row["date"] is not None)
    return dates[0] if dates else None


def apply_unscheduled(request, table: EventTable) -> None:
    """`assign_unscheduled` (docs/21 §0.7, H-250)."""
    decisions = request.decisions
    if decisions is None:
        return
    policy = decisions.unscheduled()
    if policy is None:
        return
    if policy.get("applies_to", "") != "event_missing":
        return
    repeating, _max = group_repeats_of(request.design, policy["event_group"])
    if not repeating:
        raise ValueError(
            "gate3: assign_unscheduled needs the event group %s to repeat in the design"
            % policy["event_group"]
        )

    candidates = []
    # (dataset, read_seq) -> the entry and the row_ordinal of a row of an event
    # source the policy may place.
    source_rows = {}

    for source in ordered_sources(request.plan.event_sources):
        dataset = source.get("dataset")
        if not dataset:
            continue
        object_ = request.extract.object(dataset)
        if object_ is None:
            continue
        names = object_.names
        for row in RowWalk(request.extract, object_):
            if decisions.not_sent_at(object_.name, row.read_seq) is not None:
                continue
            site = component_text(source.get("site") or {}, row, names, request.context)
            subject = component_text(source.get("subject") or {}, row, names, request.context)
            if site is None or subject is None:
                continue
            group = component_text(source.get("event_group") or {}, row, names, request.context)
            event = component_text(source.get("event") or {}, row, names, request.context)
            legacy = legacy_identity_of(source, object_, row.cells, request.context.tables)
            if group is not None and event is not None:
                repeats, _ = group_repeats_of(request.design, group)
                placement, _instance = resolve(
                    table, site, subject, group, event, repeats, legacy
                )
                missing = placement != FOUND
            else:
                missing = True
            if not missing:
                continue
            declaration = source.get("event_date")
            date = None
            if declaration:
                date = declared_date(request, declaration, row, names, site)
            key, partial = group_key(policy.get("group_by") or [], row, names)
            source_rows[(object_.name, row.read_seq)] = (source.get("pair"), row.row_ordinal)
            candidates.append(
                {
                    "site": site,
                    "subject": subject,
                    "dataset": object_.name,
                    "read_seq": row.read_seq,
                    "from_event_source": True,
                    "key": key,
                    "partial": partial,
                    "date": date,
                    "legacy": legacy,
                }
            )

    for name in request.plan.order:
        pair = request.plan.pair(name)
        if pair is None:
            continue
        object_ = request.extract.object(pair.table)
        if object_ is None:
            continue
        names = object_.names
        for row in RowWalk(request.extract, object_):
            decision = decisions.row_in_form(pair.table, pair.target, row.read_seq)
            if decision is not None and decision.action in NOT_SENT:
                continue
            key, missing = structural_components(pair, row, object_, request.context)
            if decision is not None:
                if "event" in decision.value:
                    event = decision.value["event"]
                    key["event"] = event
                    group = chain.group_of_event(request.design, event)
                    key["event_group"] = group if group is not None else event
                if "event_group" in decision.value:
                    key["event_group"] = decision.value["event_group"]
            if (
                not key["site"]
                or not key["subject"]
                or any(entry[0] == "item_group" for entry in missing)
            ):
                continue
            legacy = legacy_identity_of(
                legacy_identity_of_pair(pair), object_, row.cells, request.context.tables
            )
            in_design = request.design.event_group(key["event_group"]) is not None
            if not key["event"] or not key["event_group"]:
                event_missing = True
            elif not in_design:
                event_missing = True
            elif (
                key["event_group"] not in table.fed_groups
                and key["event_group"] != policy["event_group"]
            ):
                event_missing = False
            else:
                repeats, _ = group_repeats_of(request.design, key["event_group"])
                placement, _instance = resolve(
                    table,
                    key["site"],
                    key["subject"],
                    key["event_group"],
                    key["event"],
                    repeats,
                    legacy,
                )
                event_missing = placement != FOUND
            if not event_missing:
                continue
            date = policy_date(request, policy, pair, row, names, key["site"])
            group_values, partial = group_key(policy.get("group_by") or [], row, names)
            candidates.append(
                {
                    "site": key["site"],
                    "subject": key["subject"],
                    "dataset": pair.table,
                    "read_seq": row.read_seq,
                    "from_event_source": False,
                    "key": group_values,
                    "partial": partial,
                    "date": date,
                    "legacy": legacy,
                }
            )

    instances = []
    partials = []
    for candidate in candidates:
        if candidate["partial"]:
            partials.append(candidate)
            continue
        key = (candidate["site"], candidate["subject"], tuple(candidate["key"]))
        found = None
        for entry in instances:
            if entry[0] == key:
                found = entry
                break
        if found is None:
            instances.append((key, [candidate]))
        else:
            found[1].append(candidate)

    for row in partials:
        same_subject = [
            index
            for index, entry in enumerate(instances)
            if entry[0][0] == row["site"] and entry[0][1] == row["subject"]
        ]
        by_date = [
            index
            for index in same_subject
            if row["date"] is not None and instance_date(instances[index][1]) == row["date"]
        ]
        if len(by_date) == 1:
            chosen = by_date[0]
        elif not by_date and len(same_subject) == 1:
            chosen = same_subject[0]
        else:
            chosen = None
        if chosen is not None:
            instances[chosen][1].append(row)
        else:
            key = (row["site"], row["subject"], tuple(row["key"]))
            instances.append((key, [row]))

    sequence = {}
    by_subject = {}
    for index, (key, _rows) in enumerate(instances):
        by_subject.setdefault((key[0], key[1]), []).append(index)
    for subject_key in sorted(by_subject):
        indexes = by_subject[subject_key]
        indexes.sort(
            key=lambda index: (
                instance_date(instances[index][1]) is None,
                instance_date(instances[index][1]) or "",
                list(instances[index][0][2]),
            )
        )
        for position, index in enumerate(indexes):
            key = instances[index][0]
            sequence[(subject_key[0], subject_key[1], key[2])] = position + 1

    for key, rows in instances:
        event_group_seq = sequence.get((key[0], key[1], key[2]))
        if event_group_seq is None:
            continue
        date = instance_date(rows)
        first = None
        for row in rows:
            if row["from_event_source"]:
                first = row
                break
        if first is None:
            first = rows[0]
        members = [(row["dataset"], row["read_seq"]) for row in rows]
        # The policy gave the visit its place: that it named none of the design
        # is settled. Any other defect of the row stays.
        settled = {
            source_rows.get((row["dataset"], row["read_seq"]))
            for row in rows
            if row["from_event_source"]
        }
        table.defects = [
            defect
            for defect in table.defects
            if defect["reason"] != "HIERARCHY_INCOMPLETE"
            or (defect["source"], defect["row_ordinal"]) not in settled
        ]
        table.insert(
            EventInstance(
                key[0],
                key[1],
                policy["event_group"],
                event_group_seq,
                policy["event"],
                date,
                False,
                None,
                DECLARED,
                "assign_unscheduled",
                first["dataset"],
                first["legacy"],
                None,
                members,
            )
        )


def unscheduled_member(table: EventTable, policy, site, subject, dataset, read_seq):
    """The instance `assign_unscheduled` opened for a row (docs/21 §0.7 rule 2)."""
    for instance in table.instances_of(site, subject):
        if (
            instance.source == "assign_unscheduled"
            and instance.event_group == policy["event_group"]
            and instance.event == policy["event"]
            and any(
                member_dataset == dataset and member_seq == read_seq
                for member_dataset, member_seq in instance.members
            )
        ):
            return instance
    return None
