"""``vaultsim.stream.v1``: package load and extract over a byte stream (L1).

The stream carries a package (``kind = "package"``: ``data/*.csv`` and the optional
``crucible_manifest.json``) or a study-data extract (``kind = "extract"``: ``<FORM>.csv`` per
form plus ``events.csv``, ``queries.csv``, ``attributes.csv`` and ``audit_export.csv``).
Nothing is written to disk in this mode: the whole stream is read and every hash is checked
before loading or returning it.

Exact layout (docs/20 §12, normative):

1. Manifest line: one UTF-8 JSON object on a single line, terminated by LF (0x0A), no BOM::

       {"schema":"vaultsim.stream.v1","kind":"package","files":[{"name":"data/DM.csv","bytes":123,"sha256":"<64 lowercase hex>"}, ...]}

   Keys are fixed (``schema``, ``kind``, ``files``; each file ``name``, ``bytes``, ``sha256``)
   and ``files`` is in stream order. ``bytes`` is the exact payload length of that file and
   ``sha256`` the lowercase hex SHA-256 of those bytes.

2. For every entry of ``files``, in order:

   * frame header line: ``@@vaultsim.stream.v1 file <name> bytes=<N> sha256=<hex>\\n``;
   * exactly ``N`` bytes of UTF-8 CSV content (LF line endings, no BOM), matching the manifest;
   * frame footer line: ``@@vaultsim.stream.v1 end <name>\\n``.

3. Final line: ``@@vaultsim.stream.v1 eof\\n``, then end of stream (no trailing bytes).

Names are relative, forward-slash separated, and limited to ``[A-Za-z0-9._/-]`` with no
leading slash, no empty component and no ``..`` component. Duplicate names are refused.
Every manifest value and frame header/footer value must agree; the byte count and SHA-256 of
a payload are checked as the frame is read, and the complete set is validated before a single
row is loaded (a refused stream leaves the vault unchanged, exit code 2). Anything that does
not match this layout raises :class:`StreamRejected`.
"""

from __future__ import annotations

import hashlib
import io
import json
import re
from collections import OrderedDict
from typing import BinaryIO, Iterable

SCHEMA = "vaultsim.stream.v1"
KIND_PACKAGE = "package"
KIND_EXTRACT = "extract"
KINDS = (KIND_PACKAGE, KIND_EXTRACT)
CONTENT_TYPE = "application/vnd.vaultsim.stream.v1"
_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._/-]*$")
_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_HEADER = "@@vaultsim.stream.v1 file "
_END = "@@vaultsim.stream.v1 end "
_EOF = "@@vaultsim.stream.v1 eof"


class StreamRejected(Exception):
    """The stream is not a valid ``vaultsim.stream.v1`` stream; nothing was loaded."""


def _valid_name(name: str) -> bool:
    if not isinstance(name, str) or not name or not _NAME.fullmatch(name):
        return False
    if name.startswith("/") or name.endswith("/") or "//" in name:
        return False
    return ".." not in name.split("/") and "." not in name.split("/")


def iter_stream(kind: str, files: Iterable[tuple[str, bytes]]) -> Iterable[bytes]:
    """Yield the chunks of a canonical ``vaultsim.stream.v1`` stream.

    ``files`` is an iterable of ``(name, bytes)``; the order is preserved. The same inputs
    always produce the same bytes.
    """
    if kind not in KINDS:
        raise ValueError(f"unknown stream kind: {kind!r}")
    entries = []
    seen = set()
    for name, data in files:
        if not _valid_name(name):
            raise ValueError(f"invalid stream file name: {name!r}")
        if name in seen:
            raise ValueError(f"duplicate stream file name: {name!r}")
        seen.add(name)
        entries.append((name, bytes(data)))
    manifest = {
        "schema": SCHEMA,
        "kind": kind,
        "files": [
            {"name": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
            for name, data in entries
        ],
    }
    line = json.dumps(manifest, ensure_ascii=False, separators=(",", ":"))
    yield (line + "\n").encode("utf-8")
    for (name, data), entry in zip(entries, manifest["files"]):
        header = f"{_HEADER}{name} bytes={entry['bytes']} sha256={entry['sha256']}\n"
        yield header.encode("utf-8")
        yield data
        yield f"{_END}{name}\n".encode("utf-8")
    yield f"{_EOF}\n".encode("utf-8")


def encode_stream(kind: str, files: Iterable[tuple[str, bytes]]) -> bytes:
    """Return the complete bytes of a ``vaultsim.stream.v1`` stream."""
    return b"".join(iter_stream(kind, files))


class _Reader:
    def __init__(self, source: BinaryIO | bytes | bytearray | memoryview):
        if isinstance(source, (bytes, bytearray, memoryview)):
            self._fh = io.BytesIO(bytes(source))
        else:
            self._fh = source

    def readline(self) -> bytes:
        raw = self._fh.readline()
        return raw

    def read_exact(self, n: int) -> bytes:
        chunks = []
        remaining = n
        while remaining > 0:
            piece = self._fh.read(remaining)
            if not piece:
                break
            chunks.append(piece)
            remaining -= len(piece)
        data = b"".join(chunks)
        if len(data) != n:
            raise StreamRejected(f"stream truncated: expected {n} bytes, got {len(data)}")
        return data

    def at_eof(self) -> bool:
        return self._fh.read(1) == b""


def _read_line(reader: _Reader, what: str) -> bytes:
    raw = reader.readline()
    if not raw:
        raise StreamRejected(f"stream truncated: missing {what}")
    if raw.startswith(b"\xef\xbb\xbf"):
        raise StreamRejected(f"{what}: byte-order mark not allowed")
    if not raw.endswith(b"\n"):
        raise StreamRejected(f"{what}: line is not LF-terminated")
    if raw.endswith(b"\r\n"):
        raise StreamRejected(f"{what}: CRLF line ending not allowed")
    return raw[:-1]


def parse_stream(source: BinaryIO | bytes | bytearray | memoryview,
                 expected_kind: str | None = None) -> "OrderedDict[str, bytes]":
    """Validate a ``vaultsim.stream.v1`` stream and return ``{name: bytes}`` in stream order.

    ``source`` is a binary file-like object or the complete stream bytes. Every manifest and
    frame check is performed; the returned mapping is only produced for a complete, valid
    stream. Raises :class:`StreamRejected` on any deviation (including a hash mismatch).
    """
    reader = _Reader(source)
    raw_manifest = _read_line(reader, "manifest")
    try:
        text = raw_manifest.decode("utf-8")
    except UnicodeDecodeError as e:
        raise StreamRejected(f"manifest is not UTF-8: {e}") from None
    try:
        manifest = json.loads(text)
    except json.JSONDecodeError as e:
        raise StreamRejected(f"manifest is not JSON: {e}") from None
    if not isinstance(manifest, dict):
        raise StreamRejected("manifest must be a JSON object")
    if manifest.get("schema") != SCHEMA:
        raise StreamRejected(f"manifest schema must be {SCHEMA!r}")
    if set(manifest) != {"schema", "kind", "files"}:
        raise StreamRejected("manifest must carry exactly schema, kind and files")
    kind = manifest.get("kind")
    if kind not in KINDS:
        raise StreamRejected(f"manifest kind must be one of {KINDS}, got {kind!r}")
    if expected_kind is not None and kind != expected_kind:
        raise StreamRejected(f"expected a {expected_kind!r} stream, got {kind!r}")
    entries = manifest.get("files")
    if not isinstance(entries, list):
        raise StreamRejected("manifest files must be a list")
    expected_names: list[str] = []
    expected_headers: list[dict] = []
    for entry in entries:
        if not isinstance(entry, dict):
            raise StreamRejected("manifest file entry must be an object")
        if set(entry) != {"name", "bytes", "sha256"}:
            raise StreamRejected("manifest file entry must carry exactly name, bytes and sha256")
        name = entry.get("name")
        if not isinstance(name, str) or not _valid_name(name):
            raise StreamRejected(f"manifest file name is not allowed: {name!r}")
        if name in expected_names:
            raise StreamRejected(f"manifest has duplicate file name: {name!r}")
        size = entry.get("bytes")
        digest = entry.get("sha256")
        if not isinstance(size, int) or isinstance(size, bool) or size < 0:
            raise StreamRejected(f"{name}: bytes must be a non-negative integer")
        if not isinstance(digest, str) or not _HEX64.fullmatch(digest):
            raise StreamRejected(f"{name}: sha256 must be 64 lowercase hex digits")
        expected_names.append(name)
        expected_headers.append({"name": name, "bytes": size, "sha256": digest})

    out: "OrderedDict[str, bytes]" = OrderedDict()
    for expected in expected_headers:
        name = expected["name"]
        header_line = _read_line(reader, f"frame header of {name}")
        try:
            header_text = header_line.decode("utf-8")
        except UnicodeDecodeError:
            raise StreamRejected(f"{name}: frame header is not UTF-8") from None
        prefix = _HEADER + name + " "
        if not header_text.startswith(prefix):
            raise StreamRejected(f"frame header for {name!r} expected, got {header_text[:120]!r}")
        rest = header_text[len(prefix):]
        m = re.fullmatch(r"bytes=([0-9]+) sha256=([0-9a-f]{64})", rest)
        if not m:
            raise StreamRejected(f"{name}: malformed frame header")
        if int(m.group(1)) != expected["bytes"] or m.group(2) != expected["sha256"]:
            raise StreamRejected(f"{name}: frame header disagrees with the manifest")
        payload = reader.read_exact(expected["bytes"])
        actual = hashlib.sha256(payload).hexdigest()
        if actual != expected["sha256"]:
            raise StreamRejected(f"{name}: SHA-256 mismatch (expected {expected['sha256']}, got {actual})")
        footer_line = _read_line(reader, f"frame footer of {name}")
        footer_expected = f"{_END}{name}"
        if footer_line.decode("utf-8", errors="replace") != footer_expected:
            raise StreamRejected(f"{name}: frame footer is missing or malformed")
        out[name] = payload

    eof_line = _read_line(reader, "end marker")
    if eof_line.decode("utf-8", errors="replace") != _EOF:
        raise StreamRejected(f"expected end marker {_EOF!r}")
    if not reader.at_eof():
        raise StreamRejected("unexpected bytes after the end marker")
    return out
