"""Pinned upstream files of R_ist (docs/25 §5D.1).

The four files of Edinburgh DataShare doi:10.7488/ds/104 (International Stroke Trial database, version 2,
licence ODC-By) are fetched once, each into its own folder under ``R_ist/upstream/`` (git-ignored, never
committed), and every run verifies every SHA-256 recorded here: a file whose digest differs is refused (deleted,
fetched again once; a second mismatch is an error). The downloaded files are untrusted data: the two CSVs are only
read as text and the Word commentary and the dictionary are never opened by the generator beyond hashing/reading
text. Nothing in them is executed. The request sends a generic client name only.
"""

from __future__ import annotations

import shutil
import urllib.request
from pathlib import Path

from ...determinism import sha256_file, write_json
from ...paths import TESTDATA_ROOT

SET_NAME = "R_ist"
LOCK_NAME = "UPSTREAM.lock.json"
DOI = "10.7488/ds/104"
SOURCE_PAGE = "https://doi.org/10.7488/ds/104"
USER_AGENT = "testdata-generator"
_BASE = "https://datashare.ed.ac.uk/bitstreams"

#: name, folder/file under upstream/, role, URL, bytes, SHA-256
FILES = (
    ("corrected", "corrected/IST_corrected.csv", "IST version 2, corrected data (IST_corrected.csv)",
     f"{_BASE}/eca52b56-6d1b-47b3-814a-0b7089f8c870/download", 4798288,
     "a350aed2329bbcde23c05caaa96b9275b44b017adecc2fd02231d590454695d5"),
    ("original", "original/IST_original.csv",
     "IST first release, the Trials 2011 supplementary file (CC BY 2.0), with the date errors v2 corrected",
     f"{_BASE}/446b7697-5025-46df-ab3b-bc3933e4bc70/download", 4827869,
     "ea525e3ba13061d1a955c1956c100a3cfe16b4f4b522ecad4dd15ea6cdb80af7"),
    ("variables", "variables/IST_variables.csv", "variables dictionary (IST_variables.csv)",
     f"{_BASE}/069dc665-f3c8-4c95-8ec0-bf6736e0c8ac/download", 6129,
     "bab564a5e44328d4c8c1cce534d029366d2847c79548d8a5de5f00f2d1bbcf8c"),
    ("commentary", "commentary/IST_v2_commentary.doc", "commentary on the changes of version 2 (Word 97 document)",
     f"{_BASE}/9d574180-587d-420b-bfd9-20f6b2295493/download", 27136,
     "fb52365a245cada069fd9032d0599f923572998a1b3223df4c99f10577dbcaf4"),
)


class UpstreamError(RuntimeError):
    pass


def upstream_dir() -> Path:
    return TESTDATA_ROOT / SET_NAME / "upstream"


def _download(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(dest.suffix + ".part")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as out:  # noqa: S310 (pinned https URL)
        shutil.copyfileobj(resp, out, 1 << 20)
    tmp.replace(dest)


def ensure_files(fetch: bool = True) -> dict[str, Path]:
    """``{name: path}`` of the verified upstream files, fetching missing ones; SHA-256 checked on every call."""
    out: dict[str, Path] = {}
    for name, rel, _role, url, _bytes, digest in FILES:
        path = upstream_dir() / rel
        for attempt in (1, 2):
            if not path.exists():
                if not fetch:
                    raise UpstreamError(f"{path} missing and fetching is disabled")
                _download(url, path)
            got = sha256_file(path)
            if got == digest:
                break
            path.unlink()
            if attempt == 2:
                raise UpstreamError(f"{name}: SHA-256 {got} differs from the pinned {digest}; refused")
        out[name] = path
    return out


def lock_document() -> dict:
    return {
        "format": "crucible-upstream-lock",
        "format_version": 1,
        "set": SET_NAME,
        "description": "International Stroke Trial database (IST-1), version 2, Edinburgh DataShare "
                       "doi:10.7488/ds/104, licence ODC-By (attribution; redistribution allowed). Real, "
                       "de-identified trial data. Fetched at generation time and used unmodified; the committed "
                       "subset in source/odm.xml is a derived work and carries the attribution (README).",
        "source": SOURCE_PAGE,
        "doi": DOI,
        "files": [{"name": n, "path": f"upstream/{rel}", "role": role, "url": url, "bytes": size, "sha256": digest}
                  for n, rel, role, url, size, digest in FILES],
    }


def write_lock(root: Path) -> None:
    write_json(root / LOCK_NAME, lock_document())


def upstream_manifest_entry() -> dict:
    return {"source": SOURCE_PAGE, "doi": DOI, "licence": "ODC-By",
            "files": [{"name": n, "url": url, "bytes": size, "sha256": digest}
                      for n, _rel, _role, url, size, digest in FILES]}
