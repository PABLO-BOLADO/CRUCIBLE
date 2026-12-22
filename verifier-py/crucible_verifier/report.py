"""Verification of the signed GATE 4 report (docs/04 4.1-4.9).

The report is canonical JSON (docs/02 Part C) and its digest is the plain
BLAKE3 of those bytes; that digest is what sign-off 2 signs. The verifier
recomputes the canonical bytes and the digest from the document and compares
them with the digest the engine published.
"""

from __future__ import annotations

import json

from . import hashes
from .hashes import plain
from .jcs import JcsError, jcs

__all__ = ["verify", "ReportResult"]

SCHEMA = "crucible.report.v1"
SECTIONS = 12


class ReportResult:
    __slots__ = ("digest", "bytes", "failures")

    def __init__(self):
        self.digest = None
        self.bytes = 0
        self.failures = []

    def fail(self, message):
        self.failures.append(message)

    def ok(self) -> bool:
        return not self.failures

    def report(self):
        lines = []
        if self.digest is not None:
            lines.append("report: %d canonical bytes, digest %s" % (self.bytes, self.digest))
        for failure in self.failures:
            lines.append("  FAIL %s" % failure)
        lines.append("report: %s" % ("ok" if self.ok() else "FAILED"))
        return lines


def verify(document_path: str, expected_digest: str | None = None) -> ReportResult:
    """Recomputes the canonical bytes and the digest of a report."""
    result = ReportResult()
    with open(document_path, "r", encoding="utf-8") as handle:
        document = json.load(handle)
    if document.get("schema") != SCHEMA:
        result.fail("the document is not %s" % SCHEMA)
    sections = document.get("sections")
    if not isinstance(sections, list) or len(sections) != SECTIONS:
        result.fail("the report must hold %d sections" % SECTIONS)
    else:
        numbers = [section.get("number") for section in sections]
        if numbers != list(range(1, SECTIONS + 1)):
            result.fail("the sections are numbered %r" % (numbers,))
    try:
        data = jcs(document)
    except JcsError as err:
        result.fail("the document does not canonicalise: %s" % err)
        return result
    result.bytes = len(data)
    result.digest = hashes.b3(plain(data))
    if expected_digest is not None and expected_digest != result.digest:
        result.fail("the published digest %s and the recomputed %s differ" % (expected_digest, result.digest))
    return result
