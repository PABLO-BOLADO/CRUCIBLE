"""Canonical JSON for manifests: RFC 8785 (JCS), as docs/02 Part C specifies.

* No floats: a decimal travels as a string.
* Integers only in `[-(2^53-1), 2^53-1]` (H-145).
* Object keys are ASCII only, sorted by their bytes (the JCS order).
* No whitespace between tokens.
"""

from __future__ import annotations

import re

__all__ = ["jcs", "jcs_string", "JcsError", "MAX_JCS_INTEGER", "MIN_JCS_INTEGER"]

MAX_JCS_INTEGER = (1 << 53) - 1
MIN_JCS_INTEGER = -MAX_JCS_INTEGER


class JcsError(ValueError):
    """Why a document cannot be serialized canonically."""


_ESCAPES = {
    '"': '\\"',
    "\\": "\\\\",
    "\b": "\\b",
    "\t": "\\t",
    "\n": "\\n",
    "\f": "\\f",
    "\r": "\\r",
}


# The characters a canonical JSON string has to escape: the quote, the
# backslash and every control character.
_NEEDS_ESCAPE = re.compile('[\x00-\x1f"\\\\]')


def _write_string(text: str, out: list) -> None:
    if _NEEDS_ESCAPE.search(text) is None:
        out.append('"' + text + '"')
        return
    out.append('"')
    for ch in text:
        escape = _ESCAPES.get(ch)
        if escape is not None:
            out.append(escape)
        elif ord(ch) < 0x20:
            out.append("\\u%04x" % ord(ch))
        else:
            out.append(ch)
    out.append('"')


def _write(value, out: list) -> None:
    if value is None:
        out.append("null")
    elif value is True:
        out.append("true")
    elif value is False:
        out.append("false")
    elif isinstance(value, int):
        if not MIN_JCS_INTEGER <= value <= MAX_JCS_INTEGER:
            raise JcsError("integer outside [-(2^53-1), 2^53-1]: write it as a string")
        out.append(str(value))
    elif isinstance(value, float):
        raise JcsError("floats are forbidden in canonical JSON")
    elif isinstance(value, str):
        _write_string(value, out)
    elif isinstance(value, (list, tuple)):
        out.append("[")
        for index, item in enumerate(value):
            if index:
                out.append(",")
            _write(item, out)
        out.append("]")
    elif isinstance(value, dict):
        keys = []
        for key in value:
            if not isinstance(key, str):
                raise JcsError("object keys must be strings")
            if not key.isascii():
                raise JcsError("object keys must be ASCII")
            keys.append(key)
        # Every key is ASCII here, so the order of the strings is the order of
        # their UTF-8 bytes.
        keys.sort()
        out.append("{")
        for index, key in enumerate(keys):
            if index:
                out.append(",")
            _write_string(key, out)
            out.append(":")
            _write(value[key], out)
        out.append("}")
    else:
        raise JcsError("value could not be serialized: %r" % (type(value).__name__,))


def jcs_string(value) -> str:
    out: list = []
    _write(value, out)
    return "".join(out)


def jcs(value) -> bytes:
    return jcs_string(value).encode("utf-8")
