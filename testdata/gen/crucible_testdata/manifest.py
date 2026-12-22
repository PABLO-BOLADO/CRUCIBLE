"""``MANIFEST.json`` (docs/25 §6.4).

Every file of a set except ``MANIFEST.json`` itself is listed, sorted by path (POSIX separators,
byte order). SQLite files (``*.db``) carry ``sha256_canonical_dump`` instead of ``sha256``
(§7.3 rule 3). ``rows`` is given for ``.xpt`` and ``.csv`` files (data rows, header excluded).
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Mapping

from . import PACKAGE_NAME, __version__
from .determinism import (
    FIXED_TIME_ISO,
    count_csv_rows,
    sha256_file,
    sqlite_dump_sha256,
    write_json,
)
from .paths import REQUIREMENTS_LOCK
from .writers.xpt import xpt_row_count

MANIFEST_NAME = "MANIFEST.json"
SQLITE_SUFFIXES = (".db", ".sqlite")


def lock_sha256() -> str | None:
    return sha256_file(REQUIREMENTS_LOCK) if REQUIREMENTS_LOCK.exists() else None


def file_entry(root: Path, path: Path, rows: int | None = None) -> dict:
    rel = path.relative_to(root).as_posix()
    entry: dict = {"path": rel, "bytes": path.stat().st_size}
    if path.suffix.lower() in SQLITE_SUFFIXES:
        entry["sha256_canonical_dump"] = sqlite_dump_sha256(path)
    else:
        entry["sha256"] = sha256_file(path)
    if rows is None:
        if path.suffix.lower() == ".xpt":
            try:
                rows = xpt_row_count(path)
            except Exception:  # a deliberately broken file (B_poor BP-01) has no row count
                rows = None
        elif path.suffix.lower() == ".csv":
            try:
                rows = count_csv_rows(path)
            except UnicodeDecodeError:
                rows = None
    if rows is not None:
        entry["rows"] = rows
    return entry


def build_manifest(
    set_root: Path,
    set_name: str,
    seed: int,
    upstream: object = None,
    rows: Mapping[str, int] | None = None,
    exclude: tuple[str, ...] = (),
) -> dict:
    """Walk ``set_root`` and build the manifest dict. ``rows`` overrides per relative path.
    ``exclude`` holds relative POSIX path prefixes left out of the manifest (e.g. scratch)."""
    set_root = Path(set_root)
    files = []
    for p in sorted(set_root.rglob("*"), key=lambda q: q.relative_to(set_root).as_posix().encode("utf-8")):
        if not p.is_file():
            continue
        rel = p.relative_to(set_root).as_posix()
        if rel == MANIFEST_NAME or any(rel == e or rel.startswith(e.rstrip("/") + "/") for e in exclude):
            continue
        files.append(file_entry(set_root, p, (rows or {}).get(rel)))
    return {
        "set": set_name,
        "generator": {"package": PACKAGE_NAME, "version": __version__, "lock_sha256": lock_sha256()},
        "seed": seed,
        "generated_at": FIXED_TIME_ISO,
        "files": files,
        "upstream": upstream,
    }


def write_manifest(set_root: Path, set_name: str, seed: int, **kw) -> dict:
    m = build_manifest(set_root, set_name, seed, **kw)
    write_json(Path(set_root) / MANIFEST_NAME, m)
    return m


def load_manifest(set_root: Path) -> dict:
    with open(Path(set_root) / MANIFEST_NAME, "r", encoding="utf-8") as fh:
        return json.load(fh)


def compare_manifests(expected: dict, actual: dict) -> list[str]:
    """Differences between two manifests (empty list = identical content)."""
    diffs: list[str] = []
    for k in ("set", "seed", "generated_at", "generator", "upstream"):
        if expected.get(k) != actual.get(k):
            diffs.append(f"{k}: {expected.get(k)!r} != {actual.get(k)!r}")
    ef = {f["path"]: f for f in expected.get("files", [])}
    af = {f["path"]: f for f in actual.get("files", [])}
    for p in sorted(set(ef) | set(af)):
        if p not in af:
            diffs.append(f"missing file: {p}")
        elif p not in ef:
            diffs.append(f"unexpected file: {p}")
        else:
            for key in ("sha256", "sha256_canonical_dump", "rows"):
                if ef[p].get(key) != af[p].get(key):
                    diffs.append(f"{p}: {key} {ef[p].get(key)} != {af[p].get(key)}")
    return diffs
