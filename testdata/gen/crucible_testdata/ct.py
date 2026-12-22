"""CDISC Controlled Terminology from a pinned NCI EVS release (docs/25 §2.4, §7.1).

``gen/ct.lock.json`` pins the release (id, URL, SHA-256, local file name). The release file (NCI EVS
"SDTM Terminology" tab-delimited text) is fetched at generation time into ``gen/ct/`` (git-ignored,
never committed) and its SHA-256 is checked on every use. ``CRUCIBLE_CT_FILE`` may point to a copy
elsewhere (same hash check).

The generator fills the NCI concept code of every CT term and **fails** if a design codelist code is
not a codelist of the release, or if a submission value of the design is not a term of that codelist
(no fuzzy matching: a mismatch is fixed in ``design.py`` and reported, never guessed at run time).

The lock pins NCI EVS's **dated archive copy** of the release (``CDISC/SDTM/Archive/SDTM/SDTM Terminology
<date>.txt``), which does not change when NCI publishes the next quarter (the undated file at
``current_url`` does). A cached file in ``gen/ct/`` is used as is; re-pinning is a reviewed change (new lock,
regenerate V_vault).
"""

from __future__ import annotations

import csv
import json
import os
import shutil
import urllib.request
from pathlib import Path

from .determinism import sha256_file
from .paths import CT_LOCK, GEN_ROOT

CT_DIR = GEN_ROOT / "ct"
USER_AGENT = "crucible-testdata-generator"


class CtError(RuntimeError):
    pass


def load_lock() -> dict:
    with open(CT_LOCK, "r", encoding="utf-8") as fh:
        return json.load(fh)


def ct_file_from_env() -> Path | None:
    p = os.environ.get("CRUCIBLE_CT_FILE")
    return Path(p) if p else None


def release_file(fetch: bool = True) -> Path | None:
    """Path of the verified pinned release file, fetching it into ``gen/ct/`` when missing.

    Returns ``None`` only when the lock pins no release."""
    lock = load_lock()
    if not lock.get("sha256"):
        return None
    path = ct_file_from_env() or (CT_DIR / lock["file"])
    if not path.exists():
        if not fetch or not lock.get("url"):
            raise CtError(f"CT release file {path} is missing (fetch it from {lock.get('url')})")
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_suffix(path.suffix + ".part")
        req = urllib.request.Request(lock["url"], headers={"User-Agent": USER_AGENT})
        with urllib.request.urlopen(req, timeout=300) as resp, open(tmp, "wb") as out:  # noqa: S310 (pinned URL)
            shutil.copyfileobj(resp, out, 1 << 20)
        tmp.replace(path)
    got = sha256_file(path)
    if got != lock["sha256"]:
        raise CtError(f"{path}: SHA-256 {got} differs from gen/ct.lock.json ({lock['sha256']}); NCI EVS may "
                      f"have published a newer release at the pinned URL. Re-pinning is a reviewed change.")
    return path


def read_release(path: Path) -> tuple[dict, dict]:
    """``({(codelist_code, submission_value): concept_code}, {codelist_code: codelist_name})`` from an
    NCI EVS SDTM text file.

    Columns (NCI EVS layout): Code, Codelist Code, Codelist Extensible (Yes/No), Codelist Name,
    CDISC Submission Value, CDISC Synonym(s), CDISC Definition, NCI Preferred Term."""
    terms, codelists = {}, {}
    with open(path, "r", encoding="utf-8", newline="") as fh:
        rdr = csv.reader(fh, delimiter="\t")
        header = next(rdr)
        idx = {h.strip(): i for i, h in enumerate(header)}
        for r in rdr:
            code, cl = r[idx["Code"]], r[idx["Codelist Code"]]
            if cl:
                terms[(cl, r[idx["CDISC Submission Value"]])] = code
            else:
                codelists[code] = r[idx["Codelist Name"]]
    return terms, codelists


def resolve(codelists, fetch: bool = True) -> tuple[str | None, dict]:
    """Return ``(release_id, {(codelist_name, submission_value): nci_code})``.

    ``codelists`` is ``design.CODELISTS``. Raises :class:`CtError` on any design codelist code or
    submission value that the pinned release does not hold."""
    path = release_file(fetch=fetch)
    if path is None:
        return None, {}
    lock = load_lock()
    release, names = read_release(path)
    codes, missing = {}, []
    for name, kind, cl_code, entries in codelists:
        if kind != "cdisc_ct":
            continue
        if cl_code not in names:
            missing.append(f"{name}: codelist {cl_code} is not in release {lock.get('release')}")
            continue
        for _, _, sv in entries:
            if sv is None:
                continue
            c = release.get((cl_code, sv))
            if c is None:
                missing.append(f"{name} ({cl_code}): {sv}")
            else:
                codes[(name, sv)] = c
    if missing:
        raise CtError("not in the pinned CT release:\n  " + "\n  ".join(missing))
    return lock.get("release"), codes


def lookup(codelist_code: str, submission_value: str, fetch: bool = True) -> str | None:
    """NCI code of one term of the pinned release (``None`` when absent). For checks and reports."""
    path = release_file(fetch=fetch)
    if path is None:
        return None
    terms, _ = read_release(path)
    return terms.get((codelist_code, submission_value))
