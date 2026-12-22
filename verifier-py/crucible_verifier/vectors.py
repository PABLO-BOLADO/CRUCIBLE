"""The vector runners: every file of `tests/vectors/` the Phase 5 verifier
covers, checked against its pinned expectation.
"""

from __future__ import annotations

import json

from . import canonical, hashes, merkle, tz
from .ops import Context, NotInPhase5, Op, Outcome, Tables, apply, apply_first, explode_elements
from .regex_dialect import DialectError, Pattern

__all__ = [
    "Result",
    "run_age",
    "run_canonical",
    "run_digest",
    "run_keymap",
    "run_merkle",
    "run_regex",
    "run_ops",
    "run_tz",
]


class Result:
    """What one vector file produced."""

    __slots__ = ("name", "checked", "skipped", "failures")

    def __init__(self, name):
        self.name = name
        self.checked = 0
        self.skipped = 0
        self.failures = []

    def fail(self, message):
        self.failures.append(message)

    def ok(self) -> bool:
        return not self.failures

    def __str__(self):
        return "%-10s checked=%-4d skipped=%-4d %s" % (
            self.name,
            self.checked,
            self.skipped,
            "ok" if self.ok() else "FAILED (%d)" % len(self.failures),
        )


def _read(path):
    out = []
    with open(path, "r", encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if line:
                out.append(json.loads(line))
    return out


def run_canonical(path: str) -> Result:
    """`canonical.jsonl`: the canonical bytes of docs/02 A.8."""
    result = Result("canonical")
    for vector in _read(path):
        layer = vector["layer"]
        if layer == "raw":
            actual = canonical.raw_encode(canonical.raw_from_spec(vector["in"])).hex()
        elif layer == "interp":
            actual = canonical.interp_encode(canonical.value_from_spec(vector["in"])).hex()
        else:
            result.fail("unknown layer %r" % (layer,))
            continue
        result.checked += 1
        if actual != vector["out"]:
            result.fail("%s: %s != %s" % (json.dumps(vector["in"]), actual, vector["out"]))
    return result


def run_digest(path: str) -> Result:
    """`digest.jsonl`: the pinned digests with the fixed test key."""
    result = Result("digest")
    keys = hashes.DigestKeys.from_project_key(hashes.TEST_KEY)
    for vector in _read(path):
        layer = vector["layer"]
        if layer == "raw":
            digest = keys.cell_digest_raw(
                canonical.raw_encode(canonical.raw_from_spec(vector["in"]))
            )
        else:
            digest = keys.cell_digest_interp(
                canonical.interp_encode(canonical.value_from_spec(vector["in"]))
            )
        actual = hashes.b3(digest)
        result.checked += 1
        if actual != vector["digest"]:
            result.fail("%s: %s != %s" % (json.dumps(vector["in"]), actual, vector["digest"]))
    return result


def run_keymap(path: str) -> Result:
    """`keymap.jsonl`: the comparison form, the composite key and `key_hash`."""
    result = Result("keymap")
    keys = hashes.DigestKeys.from_project_key(hashes.TEST_KEY)
    for vector in _read(path):
        components = [canonical.raw_from_spec(spec) for spec in vector["key"]]
        try:
            composite = canonical.composite_key(components)
        except canonical.NotComparable as err:
            result.fail("%s: %s" % (json.dumps(vector["key"]), err))
            continue
        actual_key = composite.hex()
        actual_hash = hashes.b3(keys.key_hash(composite))
        result.checked += 1
        if actual_key != vector["composite_key"]:
            result.fail(
                "composite key of %s: %s != %s"
                % (json.dumps(vector["key"]), actual_key, vector["composite_key"])
            )
        if actual_hash != vector["key_hash"]:
            result.fail(
                "key hash of %s: %s != %s"
                % (json.dumps(vector["key"]), actual_hash, vector["key_hash"])
            )
    return result


def run_merkle(path: str) -> Result:
    """`merkle.jsonl`: the roots and the inclusion proofs of docs/20 1.2.1."""
    result = Result("merkle")
    for vector in _read(path):
        leaves = [bytes.fromhex(leaf) for leaf in vector["leaves"]]
        root = merkle.root_of_bytes(leaves)
        actual = hashes.b3(root)
        result.checked += 1
        if actual != vector["root"]:
            result.fail("root of %s: %s != %s" % (vector["leaves"], actual, vector["root"]))
        for proof in vector.get("proofs", []):
            index = proof["index"]
            steps = merkle.proof_of_bytes(leaves, index)
            if steps is None:
                result.fail("no proof for index %d" % index)
                continue
            if not merkle.verify(root, leaves[index], steps):
                result.fail("the proof of index %d does not verify" % index)
    return result


def run_regex(path: str) -> Result:
    """`regex.jsonl`: the dialect, its refusals and its captures."""
    result = Result("regex")
    for vector in _read(path):
        pattern_text = vector["pattern"]
        refused = vector.get("refused")
        if refused is not None:
            try:
                Pattern.compile(pattern_text)
            except DialectError as err:
                result.checked += 1
                if err.what != refused:
                    result.fail(
                        "%s: refused with %r, expected %r" % (pattern_text, err.what, refused)
                    )
            else:
                result.fail("%s must be refused" % pattern_text)
            continue
        mode = vector.get("mode", "whole")
        try:
            pattern = (
                Pattern.compile_detect(pattern_text)
                if mode == "contains"
                else Pattern.compile(pattern_text)
            )
        except DialectError as err:
            result.fail("%s must compile: %s" % (pattern_text, err))
            continue
        text = vector["input"]
        expected = vector["matches"]
        result.checked += 1
        if pattern.is_match(text) != expected:
            result.fail(
                "%s on %r: %s != %s" % (pattern_text, text, pattern.is_match(text), expected)
            )
        if expected and vector["groups"]:
            found = pattern.full_match(text)
            if found is None:
                result.fail("%s must match %r" % (pattern_text, text))
            else:
                wanted = [value if value is None else value for value in vector["groups"]]
                if list(found) != wanted:
                    result.fail(
                        "%s on %r: groups %r != %r" % (pattern_text, text, list(found), wanted)
                    )
    return result


def _local_secs(text: str) -> int:
    """Seconds of a naive local `YYYY-MM-DDTHH:MM:SS`."""
    date, clock = text.split("T")
    year, month, day = (int(part) for part in date.split("-"))
    hour, minute, second = (int(part) for part in clock.split(":"))
    return canonical.days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second


def _utc_text(secs: int) -> str:
    """`YYYY-MM-DDTHH:MM:SSZ` of an instant."""
    days, rest = divmod(secs, 86_400)
    year, month, day = canonical.civil_from_days(days)
    return "%04d-%02d-%02dT%02d:%02d:%02dZ" % (
        year,
        month,
        day,
        rest // 3_600,
        (rest % 3_600) // 60,
        rest % 60,
    )


def run_tz(path: str) -> Result:
    """`tz.jsonl`: the pinned time-zone rules (docs/21 0.4.2, 5)."""
    result = Result("tz")
    for vector in _read(path):
        local = _local_secs(vector["local"])
        try:
            secs, offset = tz.resolve_local(
                vector["zone"], local, vector["on_gap"], vector["on_fold"]
            )
        except tz.ZoneError as err:
            result.checked += 1
            if vector.get("error") != err.kind:
                result.fail(
                    "%s %s: %s != %s"
                    % (vector["zone"], vector["local"], err.kind, vector.get("error"))
                )
            continue
        result.checked += 1
        if vector.get("error") is not None:
            result.fail("%s %s: expected %s" % (vector["zone"], vector["local"], vector["error"]))
            continue
        actual = _utc_text(secs)
        if actual != vector["utc"]:
            result.fail(
                "%s %s: %s != %s" % (vector["zone"], vector["local"], actual, vector["utc"])
            )
        if offset != vector["offset_min"]:
            result.fail(
                "%s %s: offset %d != %d"
                % (vector["zone"], vector["local"], offset, vector["offset_min"])
            )
    return result


def run_age(path: str) -> Result:
    """`age.jsonl`: the decryptor of docs/14 4.2, round trip and refusals.

    These vectors are generated by this implementation and pinned in the
    repository: they prove the round trip and the tamper detection, **not**
    conformance with the age reference implementation (D-139).
    """
    from . import age

    result = Result("age")
    for vector in _read(path):
        identifier = vector["id"]
        data = bytes.fromhex(vector["file_hex"])
        identity = vector.get("identity")
        passphrase = vector.get("passphrase")
        try:
            secret = age.parse_identity(identity) if identity else None
            plaintext = age.decrypt(
                data,
                identity_secret=secret,
                passphrase=passphrase.encode("utf-8") if passphrase else None,
            )
        except age.AgeError as err:
            result.checked += 1
            if not vector.get("refused"):
                result.fail("%s: refused: %s" % (identifier, err))
            continue
        result.checked += 1
        if vector.get("refused"):
            result.fail("%s: a file that must be refused opened" % identifier)
        elif plaintext.hex() != vector["plaintext_hex"]:
            result.fail("%s: the plaintext differs" % identifier)
    return result


def _tables_of(spec) -> Tables:
    """The tables a vector declares for `map_enum` and `resolve_ref`."""
    tables = Tables()
    if not spec:
        return tables
    for name, entries in (spec.get("enums") or {}).items():
        tables.enums[name] = dict(entries)
    for object_name, keys in (spec.get("parents_in_b") or {}).items():
        tables.parents_in_b[object_name] = set(keys)
    for key, entries in (spec.get("v_lookup") or {}).items():
        object_name, field = key.split("|", 1)
        tables.v_lookup[(object_name, field)] = dict(entries)
    return tables


# The operations that read a rulepack rule, table or sentinel list. Without a
# rulepack their vectors are reported as skipped, never as a pass.
NEEDS_RULEPACK = ("parse_date", "parse_timestamp", "null_map", "normalize_unit")


def run_ops(path: str, rulepack_dir: str | None = None) -> Result:
    """`ops.jsonl`: the seventeen operations of docs/21.

    A vector of an operation this verifier does not implement, or that needs a
    rulepack that was not given, is reported as skipped, never as a pass.
    """
    from . import rulepack as rulepack_module

    result = Result("ops")
    if rulepack_dir:
        pack = rulepack_module.load(rulepack_dir)
    else:
        # An empty rulepack: the four operations that read one are skipped.
        pack = rulepack_module.Rulepack(
            "", 0, [], rulepack_module.Sentinels(), [], [], {}
        )
    for vector in _read(path):
        identifier = vector["id"]
        op = Op(vector["op"])
        if not rulepack_dir and op.name in NEEDS_RULEPACK:
            result.skipped += 1
            continue
        ctx = Context(
            pack,
            _tables_of(vector.get("tables")),
            vector.get("source_zone", "UTC"),
            vector.get("site_zones"),
            vector.get("row_site"),
        )
        inputs = vector["inputs"]
        expected = [canonical.value_from_spec(spec) for spec in vector["expect"]]
        defects = list(vector.get("defects", []))
        try:
            if op.name == "explode":
                elements, reason = explode_elements(
                    op, canonical.value_from_spec(inputs[0])
                )
                outcome = Outcome(elements, [reason] if reason else [])
            elif len(inputs) == 1 and inputs[0]["kind"] == "float":
                # A RAW_FLOAT has no initial value: the first operation sees the
                # exact binary64 (docs/21 0.2).
                raw = canonical.RawValue("float", float(inputs[0]["v"]))
                outcome = apply_first(op, raw, ctx)
            else:
                values = [canonical.value_from_spec(spec) for spec in inputs]
                outcome = apply(op, values, ctx)
        except NotInPhase5:
            result.skipped += 1
            continue
        result.checked += 1
        if outcome.values != expected:
            result.fail("%s: values %r != %r" % (identifier, outcome.values, expected))
        if outcome.defects != defects:
            result.fail("%s: defects %r != %r" % (identifier, outcome.defects, defects))
    return result
