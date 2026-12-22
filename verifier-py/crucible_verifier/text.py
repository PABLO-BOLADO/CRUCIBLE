"""Text helpers: the whitespace set of docs/21 0.3, and the canonical
`cast -> text` forms of docs/21 3.1.
"""

from __future__ import annotations

from .canonical import NAIVE_OFFSET, civil_from_days, nfc
from .decimal import decimal_text

__all__ = [
    "WHITE_SPACE",
    "is_whitespace",
    "is_whitespace_only",
    "trim",
    "NoText",
    "text_of",
    "date_text",
    "instant_text",
    "escape_json",
]

# Exactly the Unicode `White_Space` property of the pinned version: 25 code
# points (docs/21 0.3). The list is embedded, never taken from a library's
# `isspace()`.
WHITE_SPACE = frozenset(
    "\u0009\u000a\u000b\u000c\u000d\u0020\u0085\u00a0"
    "\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007"
    "\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000"
)


def is_whitespace(ch: str) -> bool:
    return ch in WHITE_SPACE


def is_whitespace_only(text: str) -> bool:
    """`true` when every code point of `text` is whitespace and there is one."""
    return bool(text) and all(ch in WHITE_SPACE for ch in text)


def trim(text: str, side: str = "both") -> str:
    """Removes the whitespace code points of one or both edges (docs/21 2)."""
    start = 0
    end = len(text)
    if side in ("left", "both"):
        while start < end and text[start] in WHITE_SPACE:
            start += 1
    if side in ("right", "both"):
        while end > start and text[end - 1] in WHITE_SPACE:
            end -= 1
    return text[start:end]


class NoText(Exception):
    """Why a value has no text form (docs/21 3.1)."""

    def __init__(self, kind: str):
        super().__init__(kind)
        self.kind = kind


def escape_json(text: str) -> str:
    """The minimal JSON escaping of a string, as JCS requires."""
    out = []
    for ch in text:
        if ch == '"':
            out.append('\\"')
        elif ch == "\\":
            out.append("\\\\")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif ch == "\t":
            out.append("\\t")
        elif ord(ch) < 0x20:
            out.append("\\u%04x" % ord(ch))
        else:
            out.append(ch)
    return "".join(out)


def date_text(days: int) -> str:
    """`YYYY-MM-DD`, four-digit year (docs/21 3.1)."""
    year, month, day = civil_from_days(days)
    return "%04d-%02d-%02d" % (year, month, day)


def instant_text(secs: int, nanos: int, offset_min: int) -> str:
    """`YYYY-MM-DDTHH:MM:SS`, the fraction only when it is not zero and without
    trailing zeros, `Z` when the offset is 0, `+-HH:MM` otherwise, and nothing
    when the instant has no zone (docs/21 3.1)."""
    offset_seconds = 0 if offset_min == NAIVE_OFFSET else offset_min * 60
    local = secs + offset_seconds
    days = local // 86_400
    seconds_of_day = local - days * 86_400
    year, month, day = civil_from_days(days)
    hour = seconds_of_day // 3600
    minute = (seconds_of_day % 3600) // 60
    second = seconds_of_day % 60
    out = "%04d-%02d-%02dT%02d:%02d:%02d" % (year, month, day, hour, minute, second)
    if nanos != 0:
        out += "." + ("%09d" % nanos).rstrip("0")
    if offset_min == NAIVE_OFFSET:
        pass
    elif offset_min == 0:
        out += "Z"
    else:
        sign = "-" if offset_min < 0 else "+"
        absolute = abs(offset_min)
        out += "%s%02d:%02d" % (sign, absolute // 60, absolute % 60)
    return out


def text_of(value):
    """The canonical text of a value (docs/21 3.1)."""
    kind = value[0]
    if kind == "null":
        raise NoText("null")
    if kind == "empty":
        raise NoText("empty")
    if kind == "sentinel":
        raise NoText("sentinel")
    if kind == "error":
        raise NoText("error")
    if kind == "whitespace":
        return value[1]
    if kind == "text":
        return nfc(value[1])
    if kind == "integer":
        return str(value[1])
    if kind == "decimal":
        return decimal_text(value[1], value[2])
    if kind == "date":
        return date_text(value[1])
    if kind == "instant":
        return instant_text(value[1], value[2], value[3])
    if kind == "boolean":
        return "true" if value[1] else "false"
    if kind == "list":
        # A JSON array in JCS form, in the list's canonical order.
        normalized = sorted({nfc(item) for item in value[1]}, key=lambda s: s.encode("utf-8"))
        return "[" + ",".join('"%s"' % escape_json(item) for item in normalized) + "]"
    if kind in ("binary", "reference"):
        raise NoText("not_convertible")
    raise ValueError("unknown INTERP kind %r" % (kind,))
