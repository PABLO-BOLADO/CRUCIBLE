"""Digests, key domains and the `b3:` textual form (docs/02 A.6-A.7, docs/20 0).

Every **data** digest is keyed with a key derived from the project key `K`;
chain, Merkle and artifact hashes are plain BLAKE3 and are verified without
`K` (docs/20 1.2.1).
"""

from __future__ import annotations

import base64

from . import blake3

__all__ = [
    "DOMAIN_RAW",
    "DOMAIN_INTERP",
    "DOMAIN_KEYMAP",
    "DOMAIN_IDEMPOTENCY",
    "DOMAIN_KEY_CHECK",
    "TEST_KEY",
    "DigestKeys",
    "b3",
    "from_b3",
    "to_hex",
    "short_code",
    "plain",
    "keyed",
]

DOMAIN_RAW = "crucible raw v1"
DOMAIN_INTERP = "crucible interp v1"
DOMAIN_KEYMAP = "crucible keymap v1"
DOMAIN_IDEMPOTENCY = "crucible idempotency v1"
DOMAIN_KEY_CHECK = "crucible key check v1"

# The fixed test key of `tests/vectors/digest.jsonl`: `000102...1f`.
TEST_KEY = bytes(range(32))


def b3(raw: bytes) -> str:
    """`b3:<base64url without padding>` (docs/20 section 0)."""
    return "b3:" + base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def from_b3(text: str) -> bytes:
    """The 32 raw bytes of a `b3:` digest."""
    if not text.startswith("b3:"):
        raise ValueError("a digest is b3:<base64url without padding>")
    body = text[3:]
    pad = "=" * (-len(body) % 4)
    raw = base64.urlsafe_b64decode(body + pad)
    if len(raw) != 32:
        raise ValueError("a digest is 32 bytes")
    return raw


def to_hex(raw: bytes) -> str:
    return raw.hex()


def short_code(raw: bytes) -> str:
    """The 12-character short code of docs/10 section 0."""
    return raw.hex()[:12]


def plain(data: bytes) -> bytes:
    """Plain BLAKE3: chains, Merkle nodes, artifacts."""
    return blake3.hash(data)


def keyed(key: bytes, data: bytes) -> bytes:
    return blake3.keyed_hash(key, data)


class DigestKeys:
    """The four key domains derived from the project key (docs/02 A.7.1)."""

    __slots__ = ("raw", "interp", "keymap", "idempotency")

    def __init__(self, project_key: bytes, domain_key: bytes | None = None):
        if len(project_key) != 32:
            raise ValueError("the project key is 32 bytes")
        self.raw = blake3.derive_key(DOMAIN_RAW, project_key)
        self.interp = blake3.derive_key(DOMAIN_INTERP, project_key)
        self.keymap = blake3.derive_key(DOMAIN_KEYMAP, project_key)
        self.idempotency = (
            domain_key if domain_key is not None
            else blake3.derive_key(DOMAIN_IDEMPOTENCY, project_key)
        )

    @classmethod
    def from_project_key(cls, k: bytes) -> "DigestKeys":
        return cls(k)

    @classmethod
    def from_project_and_domain_key(cls, k: bytes, k_idem: bytes) -> "DigestKeys":
        return cls(k, k_idem)

    def cell_digest_raw(self, canonical_bytes: bytes) -> bytes:
        return keyed(self.raw, canonical_bytes)

    def cell_digest_interp(self, canonical_bytes: bytes) -> bytes:
        return keyed(self.interp, canonical_bytes)

    def row_digest(self, layer: str, cell_digests) -> bytes:
        """`n_cols(u32 BE) || cell_digest(c1) || ...` in `col_ordinal` order."""
        buf = len(cell_digests).to_bytes(4, "big") + b"".join(cell_digests)
        return self._layer(layer, buf)

    def col_block_digest(self, layer: str, cell_digests) -> bytes:
        """`n_rows(u64 BE) || cell_digest(r1,j) || ...` in `row_ordinal` order."""
        buf = len(cell_digests).to_bytes(8, "big") + b"".join(cell_digests)
        return self._layer(layer, buf)

    def key_hash(self, composite_key: bytes) -> bytes:
        return keyed(self.keymap, composite_key)

    def idempotency_digest(self, payload: bytes) -> bytes:
        return keyed(self.idempotency, payload)

    @staticmethod
    def key_check_value(k: bytes) -> bytes:
        """Proves that `K` unwrapped correctly (GATE 0 #5)."""
        return keyed(blake3.derive_key(DOMAIN_KEY_CHECK, k), b"crucible")

    def _layer(self, layer: str, data: bytes) -> bytes:
        if layer == "raw":
            return keyed(self.raw, data)
        if layer == "interp":
            return keyed(self.interp, data)
        raise ValueError("a layer is `raw` or `interp`")
