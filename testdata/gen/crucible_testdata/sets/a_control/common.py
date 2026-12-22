"""Constants and small helpers shared by the A_control modules (docs/25 §3)."""

from __future__ import annotations

import datetime as dt
import re
from zoneinfo import ZoneInfo

SET_NAME = "A_control"
PILOT_STUDY = "CDISCPILOT01"
VAULT_LABEL = "CDISCPILOT01-MIG"  # superseded by H-253 (resident vault); kept for reference only
SOURCE_SYSTEM = "CRUCIBLE-TESTDATA-LEGACY-EDC (A_control)"
ODM_FILE_OID = "ODM.A_CONTROL.CDISCPILOT01"
ODM_MDV_OID = "MDV.LEGACY.1"
LOG_EVENT_OID = "COMMON"            # ODM StudyEventOID of subject-level and log forms (XPT EVENTOID is empty)
SIGNATURE_DEF_OID = "SD.PI.CASEBOOK"

#: pilot sites 701-718 (docs/25 §3.2, §3.4). The pilot gives no time zone: the plan declares one per site
#: (decision A-D11); all sites are in the USA.
SITES = tuple(str(s) for s in range(701, 719))
_US_TZ = ("America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles")
SITE_TZ = {s: _US_TZ[i % len(_US_TZ)] for i, s in enumerate(SITES)}

DM_REVIEWER = "dm.reviewer1"
CRA_MONITOR = "cra.monitor1"

#: CRF datasets of the export (in ODM) and the lab transfer (not in ODM), in package order
CRF_DATASETS = ("DM", "SV", "VS", "AE", "CM", "EX", "MH", "DS", "QS")
LAB_DATASETS = ("LB",)
EXPORT_DATASETS = ("DM", "SV", "VS", "LB", "AE", "CM", "EX", "MH", "DS", "QS")
LOG_FORMS = ("AE", "CM", "EX", "MH")

_MONTHS = ("JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC")
MONTH_NUM = {m: i for i, m in enumerate(_MONTHS, start=1)}
SAS_EPOCH = dt.datetime(1960, 1, 1)


def site_users(site: str) -> dict:
    return {"crc1": f"site{site}.crc1", "crc2": f"site{site}.crc2", "pi": f"site{site}.pi"}


def event_oid(visit: str) -> str:
    """Legacy event OID of a pilot visit name: upper case, runs of other characters -> ``_``."""
    oid = re.sub(r"[^A-Z0-9]+", "_", visit.upper()).strip("_")
    if not oid:
        raise ValueError(f"empty event OID for visit {visit!r}")
    return oid


def dtc_to_crf(dtc: str) -> str:
    """ISO 8601 ``--DTC`` (date part) -> CRF text ``DD MON YYYY`` with ``UN`` (day) / ``UNK`` (month).

    ``2010`` -> ``UN UNK 2010``; ``2011-05`` -> ``UN MAY 2011``; ``2011-05-03`` -> ``03 MAY 2011``."""
    if not dtc:
        return ""
    d = dtc[:10]
    m = re.fullmatch(r"(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?", d)
    if not m:
        raise ValueError(f"unsupported --DTC {dtc!r}")
    y, mo, da = m.groups()
    mon = _MONTHS[int(mo) - 1] if mo else "UNK"
    return f"{da or 'UN'} {mon} {y}"


def iso_date(dtc: str) -> dt.date | None:
    """Complete ISO date of a ``--DTC`` value, or None when partial or empty."""
    if dtc and len(dtc) >= 10:
        return dt.date.fromisoformat(dtc[:10])
    return None


def num_text(v: float | None) -> str:
    """A numeric SDTM value as the text a site would have typed (``%.15g``: 54.0 -> ``54``, 0.3 stored
    with binary noise -> ``0.3``)."""
    if v is None:
        return ""
    s = "%.15g" % v
    if "e" in s or "E" in s:
        raise ValueError(f"number {v!r} needs an exponent")
    return s


def sas_datetime(dtc: str) -> float | None:
    """ISO ``YYYY-MM-DD[THH:MM[:SS]]`` (local wall time) -> SAS datetime (seconds since 1960-01-01).

    A date without a time becomes midnight (the transfer has one datetime column, docs/25 §6.2)."""
    if not dtc:
        return None
    if len(dtc) == 10:
        t = dt.datetime.fromisoformat(dtc)
    else:
        t = dt.datetime.fromisoformat(dtc)
    return float(int((t - SAS_EPOCH).total_seconds()))


def local_to_utc(site: str, local: dt.datetime) -> str:
    """Local wall time at a site -> ISO UTC ``...Z`` (ODM ``DateTimeStamp``)."""
    aware = local.replace(tzinfo=ZoneInfo(SITE_TZ[site]))
    return aware.astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def local_iso(local: dt.datetime) -> str:
    return local.strftime("%Y-%m-%dT%H:%M:%S")
