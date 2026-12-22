"""Structural keys (docs/23 §2.1).

``(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item)``

An object key string joins the parts down to its level with ``|``, e.g. an item:
``001|XP301-001-9001|SCR|1|SCR|DM|1|DM|1|AGE``. Sequences are integers.
"""

from __future__ import annotations

KEY_FIELDS = (
    "site", "subject", "event_group", "event_group_seq", "event",
    "form", "form_seq", "item_group", "item_group_seq", "item",
)
SEQ_FIELDS = ("event_group_seq", "form_seq", "item_group_seq")
LEVEL_WIDTH = {"site": 1, "subject": 2, "event_group": 4, "event": 5, "form": 7, "item_group": 9, "item": 10}
LEVELS = tuple(LEVEL_WIDTH)
SEP = "|"


def level_of(parts) -> str:
    n = len(parts)
    for lvl, w in LEVEL_WIDTH.items():
        if w == n:
            return lvl
    raise ValueError(f"no level has {n} key parts")


def make_key(*parts) -> str:
    level_of(parts)
    return SEP.join(str(p) for p in parts)


def parse_key(key: str) -> tuple:
    """Parse an object key string; sequences become ints."""
    parts = key.split(SEP)
    level_of(parts)
    out = []
    for name, p in zip(KEY_FIELDS, parts):
        out.append(int(p) if name in SEQ_FIELDS else p)
    return tuple(out)


def key_dict(parts) -> dict:
    return dict(zip(KEY_FIELDS, parts))


def sort_key(parts):
    """Canonical order: text parts as text, sequences numerically."""
    return tuple((0, p) if isinstance(p, int) else (1, p) for p in parts)
