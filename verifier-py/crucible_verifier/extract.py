"""The extract of A, as the independent transformation reads it.

The extract is `manifest.json` plus one Parquet snapshot per block of every
object (`snapshot/<object>/b<n>.parquet`, docs/04 §1.1). Every cell of a
snapshot is the canonical RAW encoding of the cell (docs/02 A.3), so the reader
decodes it with `canonical.raw_decode` and nothing else.

No value of A is ever printed: the module exposes rows, not messages.
"""

from __future__ import annotations

import json
import os

from . import age, parquet
from .canonical import raw_decode

__all__ = ["Extract", "Object", "Row", "RowWalk", "col_to_letters", "read_maybe_encrypted"]

# The distinct cells of a column that are kept decoded while a block is read.
MAX_SHARED_CELLS = 4096

AGE_INTRO = b"age-encryption.org/v1\n"


def read_maybe_encrypted(path: str) -> bytes:
    """Reads a file of the extract, decrypting it when it is an age stream.

    The host hands the project's data key to Auditor 2 in the child process's
    environment (`CRUCIBLE_DATA_KEY`, never in argv or a log); the verifier
    decrypts each stream to memory with its own age decryptor (docs/14 4.2,
    10). A file that is an age stream without that key is refused, never read
    as plaintext.
    """
    with open(path, "rb") as handle:
        data = handle.read()
    if not data.startswith(AGE_INTRO):
        if path.lower().endswith(".age"):
            raise ValueError("an .age file is not an age v1 stream")
        return data
    identity = os.environ.get("CRUCIBLE_DATA_KEY")
    if not identity:
        raise ValueError("the snapshot is encrypted and CRUCIBLE_DATA_KEY was not given")
    return age.decrypt(data, identity_secret=age.parse_identity(identity))


class Row:
    """One row of a snapshot: its ordinals, its physical address and its cells."""

    __slots__ = ("row_ordinal", "read_seq", "phys", "cells")

    def __init__(self, row_ordinal: int, read_seq: int, phys: str, cells):
        self.row_ordinal = row_ordinal
        self.read_seq = read_seq
        self.phys = phys
        self.cells = cells

    def clone(self) -> "Row":
        return Row(self.row_ordinal, self.read_seq, self.phys, list(self.cells))


def col_to_letters(index: int) -> str:
    """The spreadsheet letter of a column ordinal: `A`, `B`, …, `Z`, `AA`, …"""
    letters = ""
    value = index + 1
    while value > 0:
        value, rest = divmod(value - 1, 26)
        letters = chr(ord("A") + rest) + letters
    return letters


class Object:
    """One object of the extract."""

    __slots__ = ("name", "rows", "columns", "blocks", "manifest")

    def __init__(self, entry: dict):
        self.manifest = entry
        self.name = entry["name"]
        self.rows = int(entry.get("rows", 0))
        self.columns = entry.get("columns") or []
        self.blocks = entry.get("blocks") or []

    @property
    def names(self):
        """The source column names, in `col_ordinal` order."""
        return [column["name"] for column in self.columns]

    def letter(self, ordinal: int) -> str:
        column = self.columns[ordinal] if ordinal < len(self.columns) else None
        if column and column.get("letter"):
            return column["letter"]
        return col_to_letters(ordinal)


class Extract:
    """The manifest of an extract and the directory that holds it."""

    def __init__(self, directory: str):
        self.directory = directory
        with open(os.path.join(directory, "manifest.json"), "rb") as handle:
            self.manifest = json.loads(handle.read().decode("utf-8"))
        self.objects = [Object(entry) for entry in self.manifest.get("objects") or []]
        self.by_name = {object_.name: object_ for object_ in self.objects}
        self.rows_per_block = int(self.manifest.get("rows_per_block", 0) or 0)

    def object(self, name: str):
        return self.by_name.get(name)

    def path_of(self, relative: str) -> str:
        cleaned = relative.replace("\\", "/")
        parts = cleaned.split("/")
        if (
            not cleaned
            or cleaned.startswith("/")
            or ":" in parts[0]
            or any(part in ("", ".", "..") for part in parts)
        ):
            raise ValueError("an extract path leaves the extract directory: %r" % (relative,))
        return os.path.join(self.directory, *parts)


def read_snapshot(path: str, object_: Object):
    """The rows of one snapshot file, in file order, one at a time.

    The file is checked when the first row is asked for; a cell that repeats in
    a column is decoded once and shared (a RAW value is never changed)."""
    columns = parquet.read_bytes(read_maybe_encrypted(path))
    by_name = {column.name: column for column in columns}
    for required in ("__row_ordinal", "__read_seq", "__phys"):
        if required not in by_name:
            raise ValueError("a column of the snapshot is missing: %s" % required)
    ordinals = by_name["__row_ordinal"].values
    sequences = by_name["__read_seq"].values
    positions = by_name["__phys"].values
    width = len(object_.columns)
    cells_by_letter = []
    for index in range(width):
        letter = object_.letter(index)
        column = by_name.get(letter)
        if column is None:
            raise ValueError("a source column of the snapshot is missing: %s" % letter)
        cells_by_letter.append(column.values)
    if not (len(ordinals) == len(sequences) == len(positions)):
        raise ValueError("the snapshot columns have different lengths")
    del columns, by_name
    decoded = [(values, {}) for values in cells_by_letter]
    for index in range(len(ordinals)):
        cells = []
        for values, known in decoded:
            encoded = values[index]
            cell = known.get(encoded)
            if cell is None:
                cell = raw_decode(encoded)
                if len(known) < MAX_SHARED_CELLS:
                    known[encoded] = cell
            cells.append(cell)
        yield Row(
            max(0, int(ordinals[index])),
            max(0, int(sequences[index])),
            positions[index].decode("utf-8", "replace"),
            cells,
        )


class RowWalk:
    """The rows of an object, block by block, in `row_ordinal` order.

    The blocks of an object are contiguous and ordered (docs/04 §1.1), so the
    walk yields every row exactly once and in order. Only one block is in
    memory at a time, encoded; its rows are decoded as they are asked for.
    """

    def __init__(self, extract: Extract, object_: Object):
        self.extract = extract
        self.object = object_
        self.block = 0
        self.rows = iter(())

    def next_row(self):
        while True:
            row = next(self.rows, None)
            if row is not None:
                return row
            if self.block >= len(self.object.blocks):
                return None
            block = self.object.blocks[self.block]
            self.block += 1
            self.rows = read_snapshot(
                self.extract.path_of(block["snapshot"]["path"]), self.object
            )

    def __iter__(self):
        while True:
            row = self.next_row()
            if row is None:
                return
            yield row
