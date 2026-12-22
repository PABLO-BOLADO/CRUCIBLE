"""Natural-key bytes for the oracles' ``assign_sequence`` tie-break (docs/21 §0.6 rule 3, docs/02 §A.9).

``composite_key = u32(n) ‖ (u32(len) ‖ cmp_form)`` per component, in the declared order; the ``cmp_form``
of a ``RAW_TEXT`` is the text as is, of a ``RAW_INT`` its decimal without sign or leading zeros. A
``RAW_FLOAT`` is not comparable and cannot be a natural-key component.
"""

from __future__ import annotations


def cmp_form(v) -> str:
    if isinstance(v, bool) or isinstance(v, float):
        raise TypeError(f"not comparable (docs/02 §A.9): {v!r}")
    return str(v)


def composite_key(parts) -> bytes:
    out = len(parts).to_bytes(4, "big")
    for v in parts:
        b = cmp_form(v).encode("utf-8")
        out += len(b).to_bytes(4, "big") + b
    return out
