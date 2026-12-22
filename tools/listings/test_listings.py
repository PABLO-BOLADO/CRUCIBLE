"""Fast pytest checks for the validation listings package.

The tests use the B_poor inputs described in the task; override their
locations with the environment variables ``LISTINGS_SOURCE`` (source package
directory) and ``LISTINGS_RUN_ROOT`` (host workspace containing target/vault.db
and projects/<project>/...).
"""

from __future__ import annotations

import json
import os
import sqlite3
import sys
from pathlib import Path

import pytest

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import build_review_db  # noqa: E402
import run_listings  # noqa: E402
import xpt  # noqa: E402

DEFAULT_TESTDATA = HERE.parents[1] / "testdata"
SOURCE_DIR = Path(os.environ.get("LISTINGS_SOURCE", str(DEFAULT_TESTDATA / "B_poor" / "source")))
# The data root of a finished B_poor run. There is no default: the tests are
# skipped when LISTINGS_RUN_ROOT does not name one.
RUN_ROOT = Path(os.environ.get("LISTINGS_RUN_ROOT") or HERE / "no-run-root")
PROJECT = os.environ.get("LISTINGS_PROJECT", "prj_b-poor")
SQL_DIR = HERE / "sql"


def _require_inputs() -> None:
    if not (SOURCE_DIR / "package.json").is_file():
        pytest.skip(f"source package not found: {SOURCE_DIR}")
    if not Path(RUN_ROOT).exists():
        pytest.skip(f"run root not found: {RUN_ROOT}")


@pytest.fixture(scope="session")
def review_db(tmp_path_factory: pytest.TempPathFactory) -> Path:
    _require_inputs()
    out = tmp_path_factory.mktemp("listings") / "review.db"
    build_review_db.build(SOURCE_DIR, Path(RUN_ROOT), PROJECT, out)
    return out


def test_xpt_reader_reads_dm_with_package_row_count() -> None:
    _require_inputs()
    package = json.loads((SOURCE_DIR / "package.json").read_text(encoding="utf-8"))
    dm = next(ds for ds in package["datasets"] if ds["name"] == "DM")
    table = xpt.read_xpt(SOURCE_DIR / dm["file"])
    assert table.dataset == "DM"
    assert len(table.rows) == dm["rows"]
    assert [c.name for c in table.columns] == [c["xpt"] for c in dm["columns"]]
    assert table.invalid_utf8 == []


def test_every_listing_has_valid_header_and_compiles(review_db: Path) -> None:
    listings = run_listings.discover_listings(SQL_DIR)
    by_family: dict[str, int] = {}
    for item in listings:
        by_family[item["id"][0]] = by_family.get(item["id"][0], 0) + 1
        assert item["severity"] in ("ERROR", "WARNING", "INFO")
        assert item["expect"] in ("empty", "rows")
    assert by_family.get("S", 0) >= 8
    assert by_family.get("R", 0) >= 8
    assert by_family.get("V", 0) >= 6
    assert [item["id"] for item in listings] == sorted(item["id"] for item in listings)

    conn = sqlite3.connect(f"file:{review_db.as_posix()}?mode=ro", uri=True)
    try:
        for item in listings:
            try:
                conn.execute("EXPLAIN " + item["sql"]).fetchall()
            except sqlite3.Error as exc:
                pytest.fail(f"{item['id']} does not compile: {exc}")
    finally:
        conn.close()


def test_run_listings_is_deterministic(review_db: Path, tmp_path: Path) -> None:
    out1 = tmp_path / "run1"
    out2 = tmp_path / "run2"
    summary1 = run_listings.run_listings(review_db, SQL_DIR, out1)
    summary2 = run_listings.run_listings(review_db, SQL_DIR, out2)
    assert (out1 / "summary.json").read_bytes() == (out2 / "summary.json").read_bytes()
    assert (out1 / "SUMMARY.md").read_bytes() == (out2 / "SUMMARY.md").read_bytes()
    assert summary1 == summary2
    for item in summary1["listings"]:
        assert (out1 / item["csv"]).is_file()
        assert (out2 / item["csv"]).read_bytes() == (out1 / item["csv"]).read_bytes()
