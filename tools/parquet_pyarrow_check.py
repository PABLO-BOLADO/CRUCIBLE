"""Check a Parquet file written by CRUCIBLE with a real Parquet reader.

The Rust side (``cargo run -p crucible-core --example write_parquet_sample``)
writes a sample file and the values it holds; this script reads the file with
pyarrow and compares. It is the check of IMPLEMENTATION_NOTES.md D-20: the
in-house writer of ``crucible-core::parquet`` must produce files that a real
reader understands.

Usage: ``python parquet_pyarrow_check.py <expected.json>``

Exit code 0 when every column of every file matches; 1 otherwise. The output
never contains a cell value: it names the column and the row.
"""

from __future__ import annotations

import json
import sys

import pyarrow.parquet as pq


def read_columns(path: str) -> tuple[dict[str, list], int, int, dict[str, str], str | None]:
    table = pq.read_table(path)
    columns: dict[str, list] = {}
    for name in table.schema.names:
        column = table.column(name)
        values = column.to_pylist()
        if str(column.type) == "binary":
            values = [None if v is None else v.hex() for v in values]
        columns[name] = values
    metadata = table.schema.metadata or {}
    text_metadata = {
        key.decode("utf-8"): value.decode("utf-8") for key, value in metadata.items()
    }
    created_by = text_metadata.pop("ARROW:schema", None)
    parquet_metadata = pq.ParquetFile(path).metadata
    return (
        columns,
        parquet_metadata.num_rows,
        parquet_metadata.num_row_groups,
        text_metadata,
        created_by,
    )


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: parquet_pyarrow_check.py <expected.json>", file=sys.stderr)
        return 2
    with open(sys.argv[1], "rb") as handle:
        document = json.load(handle)

    failures = 0
    for entry in document["files"]:
        path = entry["path"]
        columns, rows, row_groups, metadata, _ = read_columns(path)
        if rows != entry["rows"]:
            print(f"FAIL {path}: {rows} rows, expected {entry['rows']}")
            failures += 1
        if metadata.get("crucible.layout") != document["layout"]:
            print(f"FAIL {path}: layout metadata {metadata.get('crucible.layout')!r}")
            failures += 1
        expected_columns = entry["columns"]
        if sorted(columns) != sorted(expected_columns):
            print(f"FAIL {path}: columns {sorted(columns)} != {sorted(expected_columns)}")
            failures += 1
            continue
        for name, expected_values in expected_columns.items():
            got = columns[name]
            if got != expected_values:
                first = next(
                    (i for i, (a, b) in enumerate(zip(got, expected_values)) if a != b),
                    min(len(got), len(expected_values)),
                )
                print(
                    f"FAIL {path}: column {name} differs first at row {first} "
                    f"({len(got)} values read, {len(expected_values)} expected)"
                )
                failures += 1
        print(
            f"OK   {path}: {rows} rows, {row_groups} row groups, "
            f"{len(columns)} columns, layout {metadata.get('crucible.layout')}"
        )

    if failures:
        print(f"parquet-pyarrow: {failures} failure(s)")
        return 1
    print("parquet-pyarrow: OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
