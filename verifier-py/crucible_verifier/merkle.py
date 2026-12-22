"""The Merkle tree of docs/20 1.2.1 (normative annex H-73).

```text
leaf(x)      = BLAKE3( 0x00 || x )
node(l, r)   = BLAKE3( 0x01 || l || r )
root([])     = BLAKE3( 0x02 )
root([x])    = leaf(x)
root(x1..xn) = pair left to right; an ODD node MOVES UP UNCHANGED
```

No key: the root is verified without `K`. Leaf order is by the bytes of an
identifier, never by arrival; the caller sorts before building the tree.
"""

from __future__ import annotations

from .hashes import plain

__all__ = ["leaf", "node", "empty_root", "root_of_bytes", "root_of_hashes", "proof_of_bytes", "verify"]

LEFT = "left"
RIGHT = "right"


def leaf(x: bytes) -> bytes:
    return plain(b"\x00" + x)


def node(left: bytes, right: bytes) -> bytes:
    return plain(b"\x01" + left + right)


def empty_root() -> bytes:
    return plain(b"\x02")


def root_of_bytes(leaves) -> bytes:
    """Root of the tree over `leaves` (raw byte strings), in the given order."""
    if not leaves:
        return empty_root()
    level = [leaf(x) for x in leaves]
    while len(level) > 1:
        nxt = []
        for index in range(0, len(level) - 1, 2):
            nxt.append(node(level[index], level[index + 1]))
        if len(level) % 2:
            # The odd node moves up unchanged; it is never duplicated.
            nxt.append(level[-1])
        level = nxt
    return level[0]


def root_of_hashes(leaves) -> bytes:
    """Root of the tree over digests (the digests' raw bytes are the leaves)."""
    return root_of_bytes([bytes(h) for h in leaves])


def proof_of_bytes(leaves, index):
    """Inclusion proof of `index`; a level where the node moved up contributes
    no element."""
    if index >= len(leaves):
        return None
    level = [leaf(x) for x in leaves]
    position = index
    steps = []
    while len(level) > 1:
        nxt = []
        for i in range(0, len(level) - 1, 2):
            nxt.append(node(level[i], level[i + 1]))
        odd_moved_up = False
        if len(level) % 2:
            nxt.append(level[-1])
            odd_moved_up = True
        if position % 2 == 0 and not (odd_moved_up and position == len(level) - 1):
            if position + 1 < len(level):
                steps.append((RIGHT, level[position + 1]))
        elif position % 2 == 1:
            steps.append((LEFT, level[position - 1]))
        level = nxt
        position //= 2
    return steps


def verify(root: bytes, value: bytes, steps) -> bool:
    """Verifies an inclusion proof against `root`."""
    current = leaf(value)
    for side, sibling in steps:
        current = node(sibling, current) if side == LEFT else node(current, sibling)
    return current == root
