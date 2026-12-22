"""The B <-> A lineage closure of docs/04 4.9 (test 113, H-251).

The verifier recomputes the closure **independently** from the evidence: the
RAW cells of A, the rows of B and the plan's source map. It recomputes every
digest, every leaf and the Merkle root; it never reads the root the engine
computed, it only compares it with its own.

| Leaf | What it binds |
| --- | --- |
| a cell of A | its address, its outcome and the rule that produced it |
| a cell of B | its address, its origin and the cells of A it derives from |

The tree is binary and left-complete; an odd leaf is promoted unchanged, and a
node is `BLAKE3(0x01 || left || right)`.
"""

from __future__ import annotations

import json

from . import canonical, hashes
from .hashes import plain
from .jcs import jcs

__all__ = ["verify_evidence", "LineageResult", "lineage_merkle_root", "leaf_digest"]

CONSUMED = "CONSUMED"
NO_INFORMATION = "NO_INFORMATION"

# The dispositions of docs/03 2.1 that have an outcome.
_OUTCOMES = {
    "consumed": CONSUMED,
    "dropped": NO_INFORMATION,
    "no_information": NO_INFORMATION,
    "sponsor_declined": "SPONSOR_DECLINED",
}


class LineageResult:
    """What the recomputation found."""

    __slots__ = ("roots", "failures", "cells_a", "cells_b", "cells_v", "pairs")

    def __init__(self):
        self.roots = {}
        self.failures = []
        self.cells_a = 0
        self.cells_b = 0
        self.cells_v = 0
        self.pairs = []

    def fail(self, message):
        self.failures.append(message)

    def ok(self) -> bool:
        return not self.failures

    def report(self):
        lines = []
        for pair, root in self.roots.items():
            lines.append("pair %s: root %s" % (pair, root))
        for failure in self.failures:
            lines.append("  FAIL %s" % failure)
        lines.append(
            "lineage: %s (cells of A %d, cells of B %d, values of V %d)"
            % ("ok" if self.ok() else "FAILED", self.cells_a, self.cells_b, self.cells_v)
        )
        return lines


def lineage_merkle_root(digests):
    """The root over leaf digests, in order; an odd node moves up unchanged.

    The empty tree has its own root, `BLAKE3(0x02)` (docs/20 1.2.1), the same
    as the engine's `merkle_root`.
    """
    if not digests:
        return plain(b"\x02")
    level = list(digests)
    while len(level) > 1:
        nxt = []
        for index in range(0, len(level) - 1, 2):
            nxt.append(plain(b"\x01" + level[index] + level[index + 1]))
        if len(level) % 2:
            nxt.append(level[-1])
        level = nxt
    return level[0]


def leaf_digest(leaf) -> bytes:
    """The digest of a leaf, over its canonical form."""
    return plain(jcs(leaf))


def _digest_of_text(text: str) -> str:
    return hashes.b3(plain(text.encode("utf-8")))


def _read_pairs(path: str):
    """The evidence, grouped by pair, in file order."""
    pairs = []
    current = None
    with open(path, "r", encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if not line:
                continue
            record = json.loads(line)
            if record["kind"] == "pair":
                current = {"header": record, "a": [], "b": [], "v": []}
                pairs.append(current)
            elif record["kind"] == "a":
                current["a"].append(record)
            elif record["kind"] == "b":
                current["b"].append(record)
            elif record["kind"] == "v":
                current["v"].append(record)
            else:
                raise ValueError("unknown evidence record %r" % (record["kind"],))
    return pairs


def _closure_of(pair, result: LineageResult, name: str):
    """Recomputes the closure of one pair; returns `(root, cells_a, cells_b)`."""
    header = pair["header"]
    if header.get("schema") != "crucible.lineage_evidence.v1":
        result.fail("%s: the evidence is not crucible.lineage_evidence.v1" % name)
    object_name = header["object"]
    letters = {column["name"]: column["letter"] for column in header["columns"]}
    sources_of = header.get("sources_of") or {}

    # The cells of A: address -> (digest, outcome), in address order.
    a_cells = {}
    for record in pair["a"]:
        column = record["c"]
        letter = letters.get(column, column)
        address = "%s!%s%d" % (object_name, letter, record["o"])
        disposition = record.get("d")
        outcome = _OUTCOMES.get(disposition)
        if outcome is None:
            # A cell that waits for a decision has no outcome: the closure
            # cannot be signed (test 113).
            result.fail("%s: A!%s has no outcome (%s)" % (name, address, disposition))
            continue
        raw = canonical.raw_from_spec(record["raw"])
        digest = hashes.b3(plain(canonical.raw_encode(raw)))
        a_cells[address] = (digest, outcome)

    # The cells of B: (b_id, item) -> digest of the value's text.
    b_addresses = {}
    origins = {}
    for row in pair["b"]:
        b_id = row["id"]
        ordinal = row.get("src_row", 0)
        src_object = row.get("src_object", "")
        for item, value in row["items"].items():
            b_addresses[(b_id, item)] = _digest_of_text(value)
            target = item[: -len(":unit")] if item.endswith(":unit") else item
            sources = sources_of.get(target)
            if sources is None:
                # A target no mapping writes has **no** origin: the entry is
                # left out, so the closure reports a cell of B without origin.
                continue
            first = sources[0] if sources else None
            letter = letters.get(first) if first is not None else None
            source = "%s!%s%d" % (src_object, letter, ordinal) if letter is not None else ""
            if sources:
                rule = "%s@%s" % (target, "+".join(sources))
            else:
                rule = "constant@%s" % target
            origins[(b_id, item)] = (source, rule)

    leaves = []
    for address in sorted(a_cells):
        digest, outcome = a_cells[address]
        leaves.append(
            {
                "side": "A",
                "address": address,
                "value_digest": digest,
                "outcome": outcome,
                "rule": "",
            }
        )

    b_cells = 0
    for key in sorted(b_addresses):
        b_id, item = key
        digest = b_addresses[key]
        origin = origins.get(key)
        if origin is None:
            result.fail("%s: B!%s.%s has no origin" % (name, b_id, item))
            continue
        source, rule = origin
        if source == "":
            # A constant derives from no cell of A (docs/03 2.2).
            outcome = "constant"
        else:
            if source not in a_cells:
                result.fail(
                    "%s: B!%s.%s derives from %s, which is not a cell of A"
                    % (name, b_id, item, source)
                )
                continue
            outcome = "derived"
        leaves.append(
            {
                "side": "B",
                "address": "%s.%s" % (b_id, item),
                "value_digest": digest,
                "outcome": outcome,
                "rule": rule,
            }
        )
        b_cells += 1

    # The cells of V, in `(key, column)` order (docs/04 5.13).
    v_classes = {}
    for record in sorted(pair.get("v", []), key=lambda r: (r["key"], r["column"])):
        class_name = record["o"]
        if class_name not in ("EQUAL", "RULE_EFFECT"):
            result.fail(
                "%s: V!%s.%s is neither equal nor a rule effect (%s)"
                % (name, record["key"], record["column"], class_name)
            )
            continue
        v_classes[class_name] = v_classes.get(class_name, 0) + 1
        leaves.append(
            {
                "side": "V",
                "address": "%s.%s" % (record["key"], record["column"]),
                "value_digest": _digest_of_text(record.get("text", "")),
                "outcome": class_name,
                "rule": "%s.%s" % (record["b_id"], record["item"]),
            }
        )

    digests = [leaf_digest(leaf) for leaf in leaves]
    return (
        hashes.b3(lineage_merkle_root(digests)),
        len(a_cells),
        b_cells,
        len(v_classes) and sum(v_classes.values()) or 0,
        v_classes,
    )


def verify_evidence(evidence_path: str, manifest_path: str, pair: str | None = None) -> LineageResult:
    """Recomputes `lineage_root_ab` and compares it with the engine's."""
    result = LineageResult()
    with open(manifest_path, "r", encoding="utf-8") as handle:
        manifest = json.load(handle)
    if manifest.get("schema") != "crucible.lineage.v1":
        result.fail("the manifest is not crucible.lineage.v1")
    if manifest.get("closure") not in ("ab", "abv"):
        result.fail("a closure is `ab` or `abv`")

    pairs = _read_pairs(evidence_path)
    result.pairs = [entry["header"]["pair"] for entry in pairs]
    if pair is not None:
        pairs = [entry for entry in pairs if entry["header"]["pair"] == pair]
        if not pairs:
            result.fail("the evidence holds no pair named %r" % (pair,))
    elif len(pairs) > 1:
        result.fail("the evidence holds %d pairs: name one with --pair" % len(pairs))

    for entry in pairs:
        name = entry["header"]["pair"]
        root, cells_a, cells_b, cells_v, v_classes = _closure_of(entry, result, name)
        result.roots[name] = root
        result.cells_a += cells_a
        result.cells_b += cells_b
        result.cells_v += cells_v
        if manifest.get("closure") == "abv":
            declared = manifest.get("cells", {}).get("v")
            if declared != cells_v:
                result.fail(
                    "%s: the manifest declares %s values of V and the evidence holds %d"
                    % (name, declared, cells_v)
                )
            declared_classes = manifest.get("v_classes") or {}
            for class_name in ("EQUAL", "RULE_EFFECT"):
                if declared_classes.get(class_name, 0) != v_classes.get(class_name, 0):
                    result.fail(
                        "%s: the manifest declares %s %s and the evidence holds %d"
                        % (
                            name,
                            declared_classes.get(class_name, 0),
                            class_name,
                            v_classes.get(class_name, 0),
                        )
                    )
        engine_root = manifest.get("root_engine")
        if root != engine_root:
            result.fail(
                "%s: the engine root %s and the verifier root %s differ"
                % (name, engine_root, root)
            )
        if manifest.get("cells", {}).get("a") != cells_a:
            result.fail(
                "%s: the manifest declares %s cells of A and the evidence holds %d"
                % (name, manifest.get("cells", {}).get("a"), cells_a)
            )
        if manifest.get("cells", {}).get("b") != cells_b:
            result.fail(
                "%s: the manifest declares %s cells of B and the evidence holds %d"
                % (name, manifest.get("cells", {}).get("b"), cells_b)
            )
    if manifest.get("unexplained") != 0:
        result.fail("the manifest declares %s unexplained cells" % (manifest.get("unexplained"),))
    return result
