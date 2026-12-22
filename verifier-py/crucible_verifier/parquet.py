"""A reader for the Parquet subset CRUCIBLE writes (`crucible.parquet_layout.v1`,
docs/20 §10).

The verifier needs nothing but the standard library, so it reads the layout
itself instead of asking a wheel to do it. The subset is fixed and small
(docs/20 §10.2):

| Property | Value |
| --- | --- |
| Columns | `INT32`, `INT64`, `BYTE_ARRAY`, all **REQUIRED** |
| Encoding | `PLAIN` |
| Compression | `UNCOMPRESSED` |
| Data pages | v1 (`DATA_PAGE`) |
| Statistics, page index, Bloom filters | absent |

Anything outside the subset is **refused**, never guessed: an unknown codec, an
unknown encoding, a page type other than a v1 data page, a column that is not
`REQUIRED` and a file without the `crucible.layout` metadata are errors.
"""

from __future__ import annotations

import struct

__all__ = ["ParquetError", "Column", "read_file", "read_bytes"]

LAYOUT = "crucible.parquet_layout.v1"

# Thrift compact protocol type ids.
T_STOP = 0
T_BOOL_TRUE = 1
T_BOOL_FALSE = 2
T_BYTE = 3
T_I16 = 4
T_I32 = 5
T_I64 = 6
T_DOUBLE = 7
T_BINARY = 8
T_LIST = 9
T_SET = 10
T_MAP = 11
T_STRUCT = 12

# Parquet physical types.
P_INT32 = 1
P_INT64 = 2
P_BYTE_ARRAY = 6


class ParquetError(ValueError):
    """The file is not a Parquet file of the layout CRUCIBLE writes."""


class _Reader:
    """A Thrift compact protocol reader."""

    def __init__(self, data: bytes, position: int = 0):
        self.data = data
        self.position = position
        self._field = 0
        self._stack = []

    # -- primitives ---------------------------------------------------------

    def byte(self) -> int:
        if self.position >= len(self.data):
            raise ParquetError("the metadata ends inside a byte")
        value = self.data[self.position]
        self.position += 1
        return value

    def varint(self) -> int:
        result = 0
        shift = 0
        while True:
            byte = self.byte()
            result |= (byte & 0x7F) << shift
            if not byte & 0x80:
                return result
            shift += 7
            if shift > 70:
                raise ParquetError("a varint that does not end")

    def zigzag(self) -> int:
        value = self.varint()
        return (value >> 1) ^ -(value & 1)

    def binary(self) -> bytes:
        length = self.varint()
        if self.position + length > len(self.data):
            raise ParquetError("a binary that runs past the end")
        out = self.data[self.position : self.position + length]
        self.position += length
        return out

    def string(self) -> str:
        return self.binary().decode("utf-8", "replace")

    def double(self) -> float:
        if self.position + 8 > len(self.data):
            raise ParquetError("a double that runs past the end")
        value = struct.unpack_from("<d", self.data, self.position)[0]
        self.position += 8
        return value

    # -- structure ----------------------------------------------------------

    def field(self):
        """The next field header `(id, type)`, or `None` at the end of a struct."""
        header = self.byte()
        if header == T_STOP:
            return None
        kind = header & 0x0F
        delta = (header & 0xF0) >> 4
        if delta == 0:
            self._field = self.zigzag()
        else:
            self._field += delta
        return self._field, kind

    def struct_begin(self) -> None:
        self._stack.append(self._field)
        self._field = 0

    def struct_end(self) -> None:
        self._field = self._stack.pop()

    def list_header(self):
        header = self.byte()
        size = (header & 0xF0) >> 4
        element = header & 0x0F
        if size == 15:
            size = self.varint()
        return element, size

    def map_header(self):
        size = self.varint()
        if size == 0:
            return 0, T_STOP, T_STOP
        kinds = self.byte()
        return size, (kinds & 0xF0) >> 4, kinds & 0x0F

    def value(self, kind: int):
        """Reads one value of a type, including a whole struct or list."""
        if kind == T_BOOL_TRUE:
            return True
        if kind == T_BOOL_FALSE:
            return False
        if kind == T_BYTE:
            value = self.byte()
            return value - 256 if value > 127 else value
        if kind in (T_I16, T_I32, T_I64):
            return self.zigzag()
        if kind == T_DOUBLE:
            return self.double()
        if kind == T_BINARY:
            return self.binary()
        if kind == T_STRUCT:
            out = {}
            self.struct_begin()
            while True:
                header = self.field()
                if header is None:
                    break
                out[header[0]] = self.value(header[1])
            self.struct_end()
            return out
        if kind in (T_LIST, T_SET):
            element, size = self.list_header()
            return [self.value(element) for _ in range(size)]
        if kind == T_MAP:
            size, key_kind, value_kind = self.map_header()
            out = {}
            for _ in range(size):
                key = self.value(key_kind)
                out[key if not isinstance(key, bytes) else key] = self.value(value_kind)
            return out
        raise ParquetError("a Thrift type this reader does not implement: %d" % kind)


class Column:
    """One column of the file: its name, its physical type and its values."""

    __slots__ = ("name", "type", "values")

    def __init__(self, name: str, type_: int, values):
        self.name = name
        self.type = type_
        self.values = values

    def __len__(self) -> int:
        return len(self.values)


def _footer(data: bytes) -> bytes:
    if len(data) < 12 or data[:4] != b"PAR1" or data[-4:] != b"PAR1":
        raise ParquetError("not a Parquet file")
    length = struct.unpack_from("<I", data, len(data) - 8)[0]
    start = len(data) - 8 - length
    if start < 4:
        raise ParquetError("a footer length that runs past the start")
    return data[start : len(data) - 8]


def _decode_page(page: bytes, num_values: int, type_: int, out: list) -> None:
    if type_ == P_INT64:
        if len(page) != num_values * 8:
            raise ParquetError("an INT64 page whose size does not match its values")
        out.extend(struct.unpack("<%dq" % num_values, page))
        return
    if type_ == P_INT32:
        if len(page) != num_values * 4:
            raise ParquetError("an INT32 page whose size does not match its values")
        out.extend(struct.unpack("<%di" % num_values, page))
        return
    if type_ == P_BYTE_ARRAY:
        position = 0
        # A value that repeats in the page is kept once.
        known = {}
        for _ in range(num_values):
            if position + 4 > len(page):
                raise ParquetError("a BYTE_ARRAY page that ends inside a length")
            length = struct.unpack_from("<I", page, position)[0]
            position += 4
            if position + length > len(page):
                raise ParquetError("a BYTE_ARRAY page that ends inside a value")
            value = page[position : position + length]
            out.append(known.setdefault(value, value))
            position += length
        if position != len(page):
            raise ParquetError("a BYTE_ARRAY page with bytes after its values")
        return
    raise ParquetError("a physical type this reader does not implement")


def read_bytes(data: bytes):
    """The columns of a Parquet file of the layout, in schema order."""
    reader = _Reader(_footer(data))
    meta = reader.value(T_STRUCT)
    key_value = {}
    for entry in meta.get(5) or []:
        key_value[entry.get(1, b"").decode("utf-8", "replace")] = entry.get(
            2, b""
        ).decode("utf-8", "replace")
    if key_value.get("crucible.layout") != LAYOUT:
        raise ParquetError("a file without the crucible.layout metadata of this layout")
    if len(key_value) != 1:
        raise ParquetError("key-value metadata other than crucible.layout")

    schema = []
    for index, element in enumerate(meta.get(2) or []):
        if index == 0:
            continue  # the root
        type_ = element.get(1)
        if type_ is None:
            raise ParquetError("a column of the schema without a type")
        if element.get(3, 0) != 0:
            raise ParquetError("a column that is not REQUIRED")
        name = element.get(4, b"").decode("utf-8", "replace")
        schema.append((name, type_))
    if not schema:
        raise ParquetError("a schema without columns")

    columns = [Column(name, type_, []) for name, type_ in schema]
    by_name = {column.name: column for column in columns}
    for group in meta.get(4) or []:
        chunks = group.get(1) or []
        for chunk in chunks:
            info = chunk.get(3) or {}
            path = info.get(3) or []
            if not path:
                raise ParquetError("a column chunk without a path")
            name = path[0].decode("utf-8", "replace")
            column = by_name.get(name)
            if column is None:
                raise ParquetError("a column chunk whose name is not in the schema")
            if info.get(1) != column.type:
                raise ParquetError("a column chunk whose type does not match the schema")
            if info.get(4, 0) != 0:
                raise ParquetError("a compression codec this reader does not implement")
            for encoding in info.get(2) or []:
                if encoding != 0:
                    raise ParquetError("an encoding this reader does not implement")
            num_values = int(info.get(5, 0))
            total_size = int(info.get(7, 0))
            position = int(info.get(9, 0))
            end = position + total_size
            if end > len(data):
                raise ParquetError("a column chunk that runs past the end of the file")
            read_values = 0
            while position < end and read_values < num_values:
                header = _Reader(data, position)
                page = header.value(T_STRUCT)
                if page.get(1) != 0:
                    raise ParquetError("a page type this reader does not implement")
                uncompressed = int(page.get(2, 0))
                compressed = int(page.get(3, 0))
                if uncompressed != compressed:
                    raise ParquetError("a compressed page")
                data_page = page.get(5) or {}
                page_values = int(data_page.get(1, 0))
                if data_page.get(2, 0) != 0:
                    raise ParquetError("an encoding this reader does not implement")
                data_start = header.position
                data_end = data_start + uncompressed
                if data_end > end:
                    raise ParquetError("a page that runs past its column chunk")
                _decode_page(data[data_start:data_end], page_values, column.type, column.values)
                read_values += page_values
                position = data_end
            if read_values != num_values:
                raise ParquetError("a column chunk whose pages do not hold its values")

    rows = len(columns[0].values) if columns else 0
    for column in columns:
        if len(column.values) != rows:
            raise ParquetError("columns of different lengths")
    return columns


def read_file(path: str):
    """The columns of a Parquet file of the layout."""
    with open(path, "rb") as handle:
        return read_bytes(handle.read())
