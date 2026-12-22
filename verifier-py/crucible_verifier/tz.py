"""The pinned time-zone database (docs/21 §0.4.2, §5; H-211, H-258).

The same rules as `crates/crucible-core/src/tz.rs`: the three implementations
embed the rules, never the tzdata of the machine. A zone outside the table and
a local time before the first year a rule covers are refused.
"""

from __future__ import annotations

from .canonical import civil_from_days, days_from_civil

__all__ = [
    "TZDB_VERSION",
    "ZoneError",
    "OnGap",
    "OnFold",
    "is_known",
    "known_zones",
    "offset_at_utc",
    "resolve_local",
]

TZDB_VERSION = "2025b"


class ZoneError(Exception):
    """Why a local time has no offset in a zone."""

    def __init__(self, kind: str):
        super().__init__(kind)
        self.kind = kind

    def __eq__(self, other):
        return isinstance(other, ZoneError) and other.kind == self.kind

    def __hash__(self):
        return hash(self.kind)


class OnGap:
    """What to do with a local time that does not exist."""

    ERROR = "error"
    SHIFT_FORWARD = "shift_forward"


class OnFold:
    """What to do with a local time that happens twice."""

    ERROR = "error"
    EARLIER = "earlier"
    LATER = "later"


# Rule names.
_FIXED = "fixed"
_US = "us"
_EU = "eu"
_CHILE = "chile"
_ISRAEL = "israel"
_NZ = "nz"

# (name, standard offset in minutes, daylight offset, rule, first year).
_ZONES = (
    ("UTC", 0, 0, _FIXED, 1),
    ("Z", 0, 0, _FIXED, 1),
    ("Etc/UTC", 0, 0, _FIXED, 1),
    ("America/New_York", -300, -240, _US, 2007),
    ("America/Toronto", -300, -240, _US, 2007),
    ("America/Detroit", -300, -240, _US, 2007),
    ("America/Chicago", -360, -300, _US, 2007),
    ("America/Winnipeg", -360, -300, _US, 2007),
    ("America/Denver", -420, -360, _US, 2007),
    ("America/Edmonton", -420, -360, _US, 2007),
    ("America/Los_Angeles", -480, -420, _US, 2007),
    ("America/Vancouver", -480, -420, _US, 2007),
    ("America/Anchorage", -540, -480, _US, 2007),
    ("America/Phoenix", -420, -420, _FIXED, 1),
    ("Pacific/Honolulu", -600, -600, _FIXED, 1),
    ("America/Puerto_Rico", -240, -240, _FIXED, 1),
    ("America/Bogota", -300, -300, _FIXED, 1),
    ("America/Lima", -300, -300, _FIXED, 1),
    ("America/Santiago", -240, -180, _CHILE, 2019),
    ("America/Mexico_City", -360, -360, _FIXED, 2023),
    ("America/Sao_Paulo", -180, -180, _FIXED, 2019),
    ("America/Argentina/Buenos_Aires", -180, -180, _FIXED, 2010),
    ("Europe/London", 0, 60, _EU, 2002),
    ("Europe/Dublin", 0, 60, _EU, 2002),
    ("Europe/Lisbon", 0, 60, _EU, 2002),
    ("Europe/Madrid", 60, 120, _EU, 2002),
    ("Europe/Paris", 60, 120, _EU, 2002),
    ("Europe/Berlin", 60, 120, _EU, 2002),
    ("Europe/Amsterdam", 60, 120, _EU, 2002),
    ("Europe/Brussels", 60, 120, _EU, 2002),
    ("Europe/Vienna", 60, 120, _EU, 2002),
    ("Europe/Prague", 60, 120, _EU, 2002),
    ("Europe/Rome", 60, 120, _EU, 2002),
    ("Europe/Warsaw", 60, 120, _EU, 2002),
    ("Europe/Stockholm", 60, 120, _EU, 2002),
    ("Europe/Budapest", 60, 120, _EU, 2002),
    ("Europe/Copenhagen", 60, 120, _EU, 2002),
    ("Europe/Oslo", 60, 120, _EU, 2002),
    ("Europe/Zurich", 60, 120, _EU, 2002),
    ("Europe/Athens", 120, 180, _EU, 2002),
    ("Europe/Helsinki", 120, 180, _EU, 2002),
    ("Europe/Bucharest", 120, 180, _EU, 2002),
    ("Europe/Kyiv", 120, 180, _EU, 2002),
    ("Europe/Istanbul", 180, 180, _FIXED, 2017),
    ("Europe/Moscow", 180, 180, _FIXED, 2015),
    ("Africa/Casablanca", 60, 60, _FIXED, 2019),
    ("Africa/Lagos", 60, 60, _FIXED, 1),
    ("Africa/Johannesburg", 120, 120, _FIXED, 1),
    ("Africa/Nairobi", 180, 180, _FIXED, 1),
    ("Asia/Jerusalem", 120, 180, _ISRAEL, 2014),
    ("Asia/Riyadh", 180, 180, _FIXED, 1),
    ("Asia/Dubai", 240, 240, _FIXED, 1),
    ("Asia/Karachi", 300, 300, _FIXED, 1),
    ("Asia/Kolkata", 330, 330, _FIXED, 1),
    ("Asia/Calcutta", 330, 330, _FIXED, 1),
    ("Asia/Kathmandu", 345, 345, _FIXED, 1),
    ("Asia/Bangkok", 420, 420, _FIXED, 1),
    ("Asia/Jakarta", 420, 420, _FIXED, 1),
    ("Asia/Shanghai", 480, 480, _FIXED, 1),
    ("Asia/Hong_Kong", 480, 480, _FIXED, 1),
    ("Asia/Singapore", 480, 480, _FIXED, 1),
    ("Australia/Perth", 480, 480, _FIXED, 1),
    ("Asia/Tokyo", 540, 540, _FIXED, 1),
    ("Asia/Seoul", 540, 540, _FIXED, 1),
    ("Australia/Brisbane", 600, 600, _FIXED, 1),
    ("Pacific/Auckland", 720, 780, _NZ, 2007),
)

_BY_NAME = {zone[0]: zone for zone in _ZONES}


def is_known(name: str) -> bool:
    """Is `name` a zone of the pinned table?"""
    return name in _BY_NAME


def known_zones():
    """The names of the pinned table, in table order."""
    return [zone[0] for zone in _ZONES]


def _weekday(days: int) -> int:
    """Day of the week of a day count, `0 = Sunday` (1970-01-01 was a Thursday)."""
    return (days + 4) % 7


def _nth_sunday(year: int, month: int, n: int) -> int:
    first = days_from_civil(year, month, 1)
    offset = (0 - _weekday(first)) % 7
    return 1 + offset + 7 * (n - 1)


def _last_sunday(year: int, month: int) -> int:
    if month == 12:
        nxt = days_from_civil(year + 1, 1, 1)
    else:
        nxt = days_from_civil(year, month + 1, 1)
    last = nxt - 1
    return civil_from_days(last - _weekday(last))[2]


def _first_sunday(year: int, month: int) -> int:
    return _nth_sunday(year, month, 1)


def _first_saturday(year: int, month: int) -> int:
    return 1 + (6 - _weekday(days_from_civil(year, month, 1))) % 7


def _friday_on_or_after(year: int, month: int, day: int) -> int:
    return day + (5 - _weekday(days_from_civil(year, month, day))) % 7


def _transitions(zone, year: int):
    _, std_min, dst_min, rule, _ = zone
    if rule == _FIXED:
        return (None, None)
    if rule == _US:
        start_day = _nth_sunday(year, 3, 2)
        end_day = _nth_sunday(year, 11, 1)
        start_local = days_from_civil(year, 3, start_day) * 86_400 + 2 * 3_600
        end_local = days_from_civil(year, 11, end_day) * 86_400 + 2 * 3_600
        return (start_local - std_min * 60, end_local - dst_min * 60)
    if rule == _EU:
        start_day = _last_sunday(year, 3)
        end_day = _last_sunday(year, 10)
        return (
            days_from_civil(year, 3, start_day) * 86_400 + 3_600,
            days_from_civil(year, 10, end_day) * 86_400 + 3_600,
        )
    if rule == _CHILE:
        start_day = _first_saturday(year, 9) + 1
        end_day = _first_saturday(year, 4) + 1
        start_local = days_from_civil(year, 9, start_day) * 86_400
        end_local = days_from_civil(year, 4, end_day) * 86_400
        return (start_local - std_min * 60, end_local - dst_min * 60)
    if rule == _ISRAEL:
        start_day = _friday_on_or_after(year, 3, 26)
        end_day = _last_sunday(year, 10)
        start_local = days_from_civil(year, 3, start_day) * 86_400 + 2 * 3_600
        end_local = days_from_civil(year, 10, end_day) * 86_400 + 2 * 3_600
        return (start_local - std_min * 60, end_local - dst_min * 60)
    # New Zealand.
    start_day = _last_sunday(year, 9)
    end_day = _first_sunday(year, 4)
    start_local = days_from_civil(year, 9, start_day) * 86_400 + 2 * 3_600
    end_local = days_from_civil(year, 4, end_day) * 86_400 + 3 * 3_600
    return (start_local - std_min * 60, end_local - dst_min * 60)


def offset_at_utc(name: str, utc_secs: int) -> int:
    """The offset in force at a UTC instant, in minutes east of UTC."""
    zone = _BY_NAME.get(name)
    if zone is None:
        raise ZoneError("unknown")
    _, std_min, dst_min, rule, since = zone
    year = civil_from_days(utc_secs // 86_400)[0]
    if year < since:
        raise ZoneError("before_rules")
    if rule == _FIXED:
        return std_min
    start, end = _transitions(zone, year)
    if rule in (_CHILE, _NZ):
        daylight = utc_secs >= start or utc_secs < end
    else:
        daylight = start <= utc_secs < end
    return dst_min if daylight else std_min


def resolve_local(name: str, local_secs: int, on_gap: str = OnGap.ERROR, on_fold: str = OnFold.ERROR):
    """The instant and the offset of a local wall-clock time in a zone.

    Returns `(utc_secs, offset_min)`.
    """
    zone = _BY_NAME.get(name)
    if zone is None:
        raise ZoneError("unknown")
    _, std_min, dst_min, rule, since = zone
    year = civil_from_days(local_secs // 86_400)[0]
    if year < since:
        raise ZoneError("before_rules")
    if rule == _FIXED:
        return (local_secs - std_min * 60, std_min)
    candidates = []
    for offset in (dst_min, std_min):
        utc = local_secs - offset * 60
        if offset_at_utc(name, utc) == offset:
            candidates.append((utc, offset))
    candidates = sorted(set(candidates))
    if len(candidates) == 1:
        return candidates[0]
    if not candidates:
        if on_gap == OnGap.SHIFT_FORWARD:
            shifted = local_secs + (dst_min - std_min) * 60
            return resolve_local(name, shifted, OnGap.ERROR, OnFold.ERROR)
        raise ZoneError("gap")
    if on_fold == OnFold.EARLIER:
        return candidates[0]
    if on_fold == OnFold.LATER:
        return candidates[-1]
    raise ZoneError("fold")
