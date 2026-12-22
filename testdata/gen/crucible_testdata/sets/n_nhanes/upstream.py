"""Pinned upstream files of N_nhanes (docs/25 §5A.1).

The NHANES 2017-2018 public-use files are fetched from the CDC web server. ``N_nhanes/UPSTREAM.lock.json``
(committed) records, per file, the URL, the size and the SHA-256. Each file goes to its own folder
``N_nhanes/upstream/<FILE>/<FILE>.xpt`` (git-ignored, never committed) and every run verifies every
hash: a file whose hash differs is refused (deleted and fetched again once; a second mismatch is an
error).

The CDC address has no version in it: the lock pins the bytes, not the address. If CDC republishes a
file, the hash check refuses it and the lock has to be pinned again as a reviewed change.

The downloaded files are **untrusted data**: they are only ever opened by ``pyreadstat`` (as XPT
data). Nothing in them is executed. The request sends a generic client name and nothing else.
"""

from __future__ import annotations

import json
import shutil
import urllib.request
from pathlib import Path

from ...determinism import sha256_file, write_json
from ...paths import TESTDATA_ROOT

SET_NAME = "N_nhanes"
LOCK_NAME = "UPSTREAM.lock.json"
SOURCE_PAGE = "https://wwwn.cdc.gov/nchs/nhanes/"
DATA_USER_AGREEMENT = "https://www.cdc.gov/nchs/policy/data-user-agreement.html"
BASE_URL = "https://wwwn.cdc.gov/Nchs/Data/Nhanes/Public/2017/DataFiles"
CYCLE = "2017-2018"
#: the NHANES files N_nhanes reads, with the dataset of the package each one feeds (docs/25 §5A.2)
FILES = (
    ("DEMO_J", "DM"),
    ("BPX_J", "VS"),
    ("BMX_J", "VS"),
    ("CBC_J", "LB"),
    ("BIOPRO_J", "LB"),
    ("RXQ_RX_J", "CM"),
    ("MCQ_J", "MH"),
)
USER_AGENT = "testdata-generator"


class UpstreamError(RuntimeError):
    pass


def lock_path() -> Path:
    """The lock always lives in the committed set folder (also when building into a temp folder)."""
    return TESTDATA_ROOT / SET_NAME / LOCK_NAME


def upstream_dir() -> Path:
    """Download cache: ``testdata/N_nhanes/upstream/`` (not committed)."""
    return TESTDATA_ROOT / SET_NAME / "upstream"


def file_path(name: str) -> Path:
    """Each downloaded file sits alone in its own folder."""
    return upstream_dir() / name / f"{name}.xpt"


def file_url(name: str) -> str:
    return f"{BASE_URL}/{name}.xpt"


def load_lock() -> dict:
    p = lock_path()
    if not p.exists():
        raise UpstreamError(f"{p} is missing: pin the upstream files first "
                            "(python -m crucible_testdata.sets.n_nhanes.upstream pin)")
    with open(p, "r", encoding="utf-8") as fh:
        return json.load(fh)


def _download(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(dest.suffix + ".part")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as out:  # noqa: S310 (pinned https URL)
        shutil.copyfileobj(resp, out, 1 << 20)
    tmp.replace(dest)


def ensure_files(fetch: bool = True) -> dict[str, Path]:
    """Return ``{file name: path}`` of verified upstream files, fetching missing ones.

    Every file's SHA-256 is checked against the lock on every call."""
    lock = load_lock()
    out: dict[str, Path] = {}
    for f in lock["files"]:
        path = file_path(f["name"])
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
        out[f["name"]] = path
    return out


def upstream_manifest_entry() -> dict:
    """The ``upstream`` field of ``MANIFEST.json`` (§6.4): pinned files with their SHA-256."""
    lock = load_lock()
    return {
        "source": lock["source"], "cycle": lock["cycle"],
        "files": [{"name": f["name"], "dataset": f["dataset"], "url": f["url"], "bytes": f["bytes"],
                   "sha256": f["sha256"]} for f in lock["files"]],
    }


def pin() -> dict:
    """Download every file and write ``UPSTREAM.lock.json`` (a reviewed change)."""
    files = []
    for name, dataset in FILES:
        url = file_url(name)
        path = file_path(name)
        if path.exists():
            path.unlink()
        _download(url, path)
        files.append({"name": name, "dataset": dataset, "url": url, "bytes": path.stat().st_size,
                      "sha256": sha256_file(path)})
    lock = {
        "format": "crucible-upstream-lock",
        "format_version": 1,
        "set": SET_NAME,
        "description": "National Health and Nutrition Examination Survey (NHANES) 2017-2018 public-use data "
                       "files, CDC National Center for Health Statistics. Work of the US federal government, in "
                       "the public domain; the NCHS Data User Agreement applies by use. Fetched at generation "
                       "time, used unmodified, never committed (docs/25 §5A.1, §9).",
        "source": SOURCE_PAGE,
        "data_user_agreement": DATA_USER_AGREEMENT,
        "cycle": CYCLE,
        "base_url": BASE_URL,
        "files": files,
    }
    write_json(lock_path(), lock)
    return lock


if __name__ == "__main__":  # pragma: no cover - maintenance entry point
    import sys

    if len(sys.argv) == 2 and sys.argv[1] == "pin":
        print(json.dumps(pin(), indent=2))
    else:
        print("usage: python -m crucible_testdata.sets.n_nhanes.upstream pin")
