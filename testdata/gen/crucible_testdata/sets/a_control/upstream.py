"""Pinned upstream files of A_control (docs/25 §3.1).

The CDISCPILOT01 SDTM datasets are fetched from the PHUSE ``phuse-scripts`` repository at a pinned
commit. ``A_control/UPSTREAM.lock.json`` (committed) records the repository, the commit and, per
file, the URL and SHA-256. The files go to ``A_control/upstream/`` (git-ignored, never committed)
and every run verifies every hash: a file whose hash differs is refused (deleted and fetched again
once; a second mismatch is an error).

The downloaded files are **untrusted data**: they are only ever opened by ``pyreadstat`` (as XPT
data). Nothing in them is executed.
"""

from __future__ import annotations

import json
import shutil
import urllib.request
from pathlib import Path

from ...determinism import sha256_file, write_json
from ...paths import TESTDATA_ROOT

SET_NAME = "A_control"
LOCK_NAME = "UPSTREAM.lock.json"
REPOSITORY = "https://github.com/phuse-org/phuse-scripts"
RAW_BASE = "https://raw.githubusercontent.com/phuse-org/phuse-scripts"
FOLDER = "data/sdtm/cdiscpilot01"
#: the SDTM datasets A_control reads (docs/25 §3.2)
DATASETS = ("DM", "SV", "VS", "LB", "AE", "CM", "EX", "MH", "DS", "QS")
USER_AGENT = "crucible-testdata-generator"


class UpstreamError(RuntimeError):
    pass


def lock_path() -> Path:
    """The lock always lives in the committed set folder (also when building into a temp folder)."""
    return TESTDATA_ROOT / SET_NAME / LOCK_NAME


def upstream_dir() -> Path:
    """Download cache: ``testdata/A_control/upstream/`` (not committed)."""
    return TESTDATA_ROOT / SET_NAME / "upstream"


def load_lock() -> dict:
    p = lock_path()
    if not p.exists():
        raise UpstreamError(f"{p} is missing: pin the upstream files first (python -m crucible_testdata.sets.a_control.upstream pin <commit>)")
    with open(p, "r", encoding="utf-8") as fh:
        return json.load(fh)


def file_url(commit: str, name: str) -> str:
    return f"{RAW_BASE}/{commit}/{FOLDER}/{name}"


def _download(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(dest.suffix + ".part")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as out:  # noqa: S310 (pinned https URL)
        shutil.copyfileobj(resp, out, 1 << 20)
    tmp.replace(dest)


def ensure_files(fetch: bool = True) -> dict[str, Path]:
    """Return ``{dataset: path}`` of verified upstream files, fetching missing ones.

    Every file's SHA-256 is checked against the lock on every call (§3.1)."""
    lock = load_lock()
    out: dict[str, Path] = {}
    folder = upstream_dir()
    for f in lock["files"]:
        path = folder / f["name"]
        for attempt in (1, 2):
            if not path.exists():
                if not fetch:
                    raise UpstreamError(f"{path} missing and fetching is disabled")
                _download(f["url"], path)
            got = sha256_file(path)
            if got == f["sha256"]:
                break
            path.unlink()
            if attempt == 2:
                raise UpstreamError(f"{f['name']}: SHA-256 {got} differs from the pinned {f['sha256']}; refused")
        out[f["dataset"]] = path
    return out


def upstream_manifest_entry() -> dict:
    """The ``upstream`` field of ``MANIFEST.json`` (§6.4): pinned files with their SHA-256."""
    lock = load_lock()
    return {
        "repository": lock["repository"], "commit": lock["commit"],
        "files": [{"dataset": f["dataset"], "url": f["url"], "bytes": f["bytes"], "sha256": f["sha256"]}
                  for f in lock["files"]],
    }


def pin(commit: str) -> dict:
    """Download every dataset at ``commit`` and write ``UPSTREAM.lock.json`` (a reviewed change)."""
    folder = upstream_dir()
    files = []
    for ds in DATASETS:
        name = ds.lower() + ".xpt"
        url = file_url(commit, name)
        path = folder / name
        if path.exists():
            path.unlink()
        _download(url, path)
        files.append({"dataset": ds, "name": name, "url": url, "bytes": path.stat().st_size,
                      "sha256": sha256_file(path)})
    lock = {
        "format": "crucible-upstream-lock",
        "format_version": 1,
        "set": SET_NAME,
        "description": "CDISC SDTM/ADaM Pilot Project, study CDISCPILOT01, SDTM datasets (c) CDISC, as published "
                       "in the PHUSE phuse-scripts repository. Fetched at generation time, used unmodified, "
                       "never committed (docs/25 §3.1, §9).",
        "repository": REPOSITORY,
        "commit": commit,
        "folder": FOLDER,
        "files": files,
    }
    write_json(lock_path(), lock)
    return lock


if __name__ == "__main__":  # pragma: no cover - maintenance entry point
    import sys

    if len(sys.argv) == 3 and sys.argv[1] == "pin":
        print(json.dumps(pin(sys.argv[2]), indent=2))
    else:
        print("usage: python -m crucible_testdata.sets.a_control.upstream pin <commit>")
