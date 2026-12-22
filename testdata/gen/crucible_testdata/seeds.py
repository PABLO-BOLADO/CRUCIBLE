"""Seeds and named sub-seed streams (docs/25 §7.2).

Each named stream gets its own ``random.Random`` seeded with the first 8 bytes (big-endian) of
``SHA-256("<master>:<set>:<stream>")``. Adding a stream therefore never shifts another one.

Only ``random()`` and ``getrandbits()`` give output that is guaranteed stable across CPython
versions for a fixed seed (§7.1). The helpers below (``randint``, ``choice``, ``sample``, ...)
are built **only** on those two primitives, so generators must use them instead of the
corresponding ``random.Random`` methods.
"""

from __future__ import annotations

import hashlib
import random
from typing import Sequence, TypeVar

T = TypeVar("T")

MASTER_SEEDS = {
    "V_vault": 2501,
    "A_control": 2502,
    "B_poor": 20250,
    "C_massive": 301301,
    "R_rave": 23260,
    "I_inform": 23261,
}


def derive_seed(master: int, set_name: str, stream: str) -> int:
    """First 8 bytes of SHA-256("<master>:<set>:<stream>") as an unsigned integer."""
    digest = hashlib.sha256(f"{master}:{set_name}:{stream}".encode("utf-8")).digest()
    return int.from_bytes(digest[:8], "big")


class Stream:
    """A deterministic random stream. Use its methods, not ``self.rng``'s convenience methods."""

    def __init__(self, master: int, set_name: str, name: str):
        self.master = master
        self.set_name = set_name
        self.name = name
        self.seed = derive_seed(master, set_name, name)
        self.rng = random.Random(self.seed)

    # --- primitives (stable) -------------------------------------------------------------
    def random(self) -> float:
        return self.rng.random()

    def getrandbits(self, k: int) -> int:
        return self.rng.getrandbits(k)

    # --- helpers built on the primitives -------------------------------------------------
    def below(self, n: int) -> int:
        """Uniform integer in [0, n) by rejection sampling on getrandbits."""
        if n <= 0:
            raise ValueError("n must be > 0")
        k = max(1, n.bit_length())
        while True:
            r = self.rng.getrandbits(k)
            if r < n:
                return r

    def randint(self, a: int, b: int) -> int:
        """Uniform integer in [a, b] (inclusive)."""
        return a + self.below(b - a + 1)

    def uniform(self, a: float, b: float) -> float:
        return a + (b - a) * self.rng.random()

    def chance(self, p: float) -> bool:
        return self.rng.random() < p

    def choice(self, seq: Sequence[T]) -> T:
        return seq[self.below(len(seq))]

    def weighted_choice(self, items: Sequence[T], weights: Sequence[float]) -> T:
        total = float(sum(weights))
        x = self.rng.random() * total
        acc = 0.0
        for item, w in zip(items, weights):
            acc += w
            if x < acc:
                return item
        return items[-1]

    def shuffle(self, items: list) -> None:
        """Fisher-Yates in place."""
        for i in range(len(items) - 1, 0, -1):
            j = self.below(i + 1)
            items[i], items[j] = items[j], items[i]

    def sample(self, seq: Sequence[T], k: int) -> list[T]:
        """k distinct elements, in the order drawn."""
        pool = list(seq)
        if k > len(pool):
            raise ValueError("sample larger than population")
        out = []
        for i in range(k):
            j = i + self.below(len(pool) - i)
            pool[i], pool[j] = pool[j], pool[i]
            out.append(pool[i])
        return out

    def gauss(self, mu: float, sigma: float) -> float:
        """Box-Muller on random(); stable (unlike random.gauss, which caches state)."""
        import math

        u1 = self.rng.random() or 1e-12
        u2 = self.rng.random()
        return mu + sigma * math.sqrt(-2.0 * math.log(u1)) * math.cos(2.0 * math.pi * u2)


class Seeds:
    """Factory of streams for one set: ``Seeds("V_vault").stream("sites")``."""

    def __init__(self, set_name: str, master: int | None = None):
        self.set_name = set_name
        self.master = MASTER_SEEDS[set_name] if master is None else master

    def stream(self, name: str) -> Stream:
        return Stream(self.master, self.set_name, name)

    def faker(self, name: str, locale: str = "en_US"):
        """A Faker instance seeded per stream the same way (§7.2). Faker is pinned exactly."""
        from faker import Faker

        fk = Faker(locale)
        fk.seed_instance(derive_seed(self.master, self.set_name, name))
        return fk

    def seed_json(self) -> dict:
        from . import __version__

        return {
            "set": self.set_name,
            "master_seed": self.master,
            "derivation": "first 8 bytes (big-endian) of SHA-256('<master>:<set>:<stream>')",
            "generator_version": __version__,
        }
